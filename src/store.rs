use crate::config::{Fleet, Host, LIMIT, Project, plain};
use anyhow::{Context, Result, bail, ensure};
use russh::{
	client,
	keys::{self, PrivateKeyWithHashAlg, PublicKeyOrCertificate},
};
use russh_sftp::{
	client::{SftpSession, error::Error},
	protocol::{OpenFlags, StatusCode},
};
use std::{
	fs,
	io::{ErrorKind, Read, Write},
	path::{Path, PathBuf},
	sync::Arc,
	time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct VerifyHost {
	address: String,
	port: u16,
	known: PathBuf,
}
impl client::Handler for VerifyHost {
	type Error = anyhow::Error;
	async fn check_server_key(&mut self, server: &PublicKeyOrCertificate) -> Result<bool> {
		let PublicKeyOrCertificate::PublicKey { key, .. } = server else {
			bail!("unsupported host certificate")
		};
		ensure!(
			keys::check_known_hosts_path(&self.address, self.port, key, &self.known).context("host key check failed")?,
			"unknown SSH host key"
		);
		Ok(true)
	}
}
async fn connect(h: &Host) -> Result<SftpSession> {
	let port = h.port.unwrap_or(22);
	let handler = VerifyHost {
		address: h.address.clone(),
		port,
		known: h.known_hosts.clone(),
	};
	let mut cfg = client::Config::default();
	cfg.inactivity_timeout = Some(Duration::from_secs(20));
	let mut session = client::connect(Arc::new(cfg), (h.address.as_str(), port), handler).await?;
	let key = keys::load_secret_key(&h.identity, None).map_err(|_| anyhow::anyhow!("cannot load SSH identity"))?;
	let auth = session
		.authenticate_publickey(h.user.clone(), PrivateKeyWithHashAlg::new(Arc::new(key), None))
		.await?;
	ensure!(auth.success(), "SSH public-key authentication failed");
	let channel = session.channel_open_session().await?;
	channel.request_subsystem(true, "sftp").await?;
	let sftp = SftpSession::new(channel.into_stream()).await?;
	sftp.set_timeout(15);
	Ok(sftp)
}

pub fn read_local(path: &Path) -> Result<Option<Vec<u8>>> {
	let meta = match fs::symlink_metadata(path) {
		Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
		m => m?,
	};
	ensure!(
		plain(&meta) && meta.is_file() && meta.len() <= LIMIT,
		"expected a regular file up to 1 MiB"
	);
	let mut data = Vec::new();
	fs::File::open(path)?.take(LIMIT + 1).read_to_end(&mut data)?;
	ensure!(data.len() <= LIMIT as usize, "file too large");
	Ok(Some(data))
}

pub enum Store {
	Local(PathBuf),
	Remote(SftpSession, String),
}

impl Store {
	pub async fn open(f: &Fleet, p: &Project) -> Result<Self> {
		let store = if let Some(host) = &p.host {
			let sftp = tokio::time::timeout(Duration::from_secs(25), connect(&f.hosts[host]))
				.await
				.context("SSH connection timed out")??;
			Self::Remote(sftp, p.path.clone())
		} else {
			let base = f.root.canonicalize()?;
			let path = base.join(&p.path);
			ensure!(!f.standards.starts_with(&path), "project contains the standards");
			Self::Local(path)
		};
		let mut prefix = String::new();
		for part in p.path.split('/') {
			if !prefix.is_empty() {
				prefix.push('/');
			}
			prefix.push_str(part);
			let present = match &store {
				Self::Local(_) => local_dir(&f.root.join(&prefix))?,
				Self::Remote(s, _) => remote_dir(s, &prefix).await?,
			};
			ensure!(present, "missing project directory");
		}
		Ok(store)
	}

	pub async fn directory(&self, path: &str, create: bool) -> Result<bool> {
		match self {
			Self::Local(root) => {
				let dir = root.join(path);
				if local_dir(&dir)? {
					return Ok(true);
				}
				if create {
					fs::create_dir(&dir)?;
					ensure!(local_dir(&dir)?, "directory missing after creation");
				}
			}
			Self::Remote(s, root) => {
				let dir = format!("{root}/{path}");
				if remote_dir(s, &dir).await? {
					return Ok(true);
				}
				if create {
					s.create_dir(dir.as_str()).await?;
					ensure!(remote_dir(s, &dir).await?, "directory missing after creation");
				}
			}
		}
		Ok(create)
	}
	pub async fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
		match self {
			Self::Local(root) => read_local(&root.join(path)),
			Self::Remote(s, root) => {
				let name = format!("{root}/{path}");
				let Some(meta) = metadata(s, &name).await? else { return Ok(None) };
				ensure!(
					meta.file_type().is_file() && meta.size.is_some_and(|n| n <= LIMIT),
					"expected regular SFTP file up to 1 MiB"
				);
				let mut file = s.open(name).await?;
				let mut data = Vec::new();
				(&mut file).take(LIMIT + 1).read_to_end(&mut data).await?;
				file.close().await?;
				ensure!(Some(data.len() as u64) == meta.size, "SFTP size changed");
				Ok(Some(data))
			}
		}
	}
	pub async fn write_new(&self, path: &str, data: &[u8]) -> Result<()> {
		ensure!(
			path.starts_with(".local/fleet/") && !path.split('/').any(|c| c == ".."),
			"outside delivery directory"
		);
		match self {
			Self::Local(root) => {
				let mut file = fs::File::create_new(root.join(path))?;
				file.write_all(data)?;
				file.sync_all()?;
			}
			Self::Remote(s, root) => {
				let mut file = s
					.open_with_flags(format!("{root}/{path}"), OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE)
					.await?;
				file.write_all(data).await?;
				file.close().await?;
			}
		}
		ensure!(self.read(path).await?.as_deref() == Some(data), "verification failed for {path}");
		Ok(())
	}
}

fn local_dir(path: &Path) -> Result<bool> {
	match fs::symlink_metadata(path) {
		Ok(m) => {
			ensure!(plain(&m) && m.is_dir(), "expected a plain directory");
			Ok(true)
		}
		Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
		Err(e) => Err(e.into()),
	}
}
async fn metadata(s: &SftpSession, path: &str) -> Result<Option<russh_sftp::protocol::FileAttributes>> {
	match s.symlink_metadata(path).await {
		Ok(m) => Ok(Some(m)),
		Err(Error::Status(status)) if status.status_code == StatusCode::NoSuchFile => Ok(None),
		Err(e) => Err(e.into()),
	}
}
async fn remote_dir(s: &SftpSession, path: &str) -> Result<bool> {
	let Some(meta) = metadata(s, path).await? else { return Ok(false) };
	ensure!(meta.file_type().is_dir(), "expected a plain SFTP directory");
	Ok(true)
}
