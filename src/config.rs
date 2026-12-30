use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
	collections::{BTreeMap, HashSet},
	fs,
	path::{Path, PathBuf},
};

pub const LIMIT: u64 = 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fleet {
	schema: u32,
	pub version: String,
	pub root: PathBuf,
	pub standards: PathBuf,
	#[serde(default)]
	pub hosts: BTreeMap<String, Host>,
	pub files: Vec<Rule>,
	pub projects: Vec<Project>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Host {
	pub address: String,
	pub user: String,
	pub port: Option<u16>,
	pub identity: PathBuf,
	pub known_hosts: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
	pub name: String,
	pub path: String,
	pub host: Option<String>,
	#[serde(default)]
	pub receive: bool,
	#[serde(default)]
	pub exceptions: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
	pub name: String,
	pub key: Option<String>,
	#[serde(skip)]
	pub source: Vec<u8>,
	#[serde(skip_deserializing)]
	pub sha256: String,
}

pub fn digest(bytes: &[u8]) -> String {
	format!("{:x}", Sha256::digest(bytes))
}
pub fn value(bytes: &[u8], key: &str) -> Result<String> {
	let doc = std::str::from_utf8(bytes)?.parse::<toml_edit::Document<String>>()?;
	let mut item = doc.as_item();
	for part in key.split('.') {
		item = item.get(part).context("missing TOML field")?;
	}
	Ok(item.as_str().context("expected a string")?.to_owned())
}

fn component(s: &str) -> bool {
	let stem = s.split('.').next().unwrap_or_default().trim_end().to_ascii_lowercase();
	!s.is_empty()
		&& s.len() <= 200
		&& !s.starts_with(' ')
		&& !s.ends_with(['.', ' '])
		&& ![".git", ".local"].iter().any(|x| s.eq_ignore_ascii_case(x))
		&& !s.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
		&& !s.chars().any(char::is_control)
		&& !matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
		&& !(stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt")) && stem.as_bytes()[3].is_ascii_digit())
}

pub fn plain(meta: &fs::Metadata) -> bool {
	#[cfg(windows)]
	{
		use std::os::windows::fs::MetadataExt;
		if meta.file_attributes() & 0x400 != 0 {
			return false;
		}
	}
	!meta.is_symlink()
}

fn label(s: &str) -> bool {
	!s.trim().is_empty() && s.len() <= 200 && !s.chars().any(char::is_control)
}
fn resolve(base: &Path, path: &Path) -> Result<PathBuf> {
	if let Ok(rest) = path.strip_prefix("~") {
		return Ok(std::env::home_dir().context("no home directory")?.join(rest));
	}
	Ok(base.join(path))
}
impl Fleet {
	pub fn load(path: &Path) -> Result<Self> {
		let path = path.canonicalize().context("cannot locate inventory")?;
		let base = path.parent().context("no inventory directory")?;
		let text = fs::read_to_string(path.as_path())?;
		let doc = text.parse::<toml_edit::Document<String>>()?;
		ensure!(
			doc.get("schema").and_then(|v| v.as_integer()) == Some(2),
			"expected schema 2; migrate a copy of the inventory (see manual)"
		);
		let mut f: Self = toml_edit::de::from_str(&text)?;
		ensure!(
			label(&f.version) && (1..=64).contains(&f.files.len()) && !f.projects.is_empty(),
			"expected version, 1–64 files and projects"
		);
		f.root = base.join(&f.root);
		f.standards = base.join(&f.standards).canonicalize()?;
		for (alias, h) in &mut f.hosts {
			ensure!(
				label(alias) && label(&h.user) && label(&h.address) && h.port != Some(0),
				"invalid host"
			);
			h.identity = resolve(base, &h.identity)?;
			h.known_hosts = resolve(base, &h.known_hosts)?;
		}
		let mut names = HashSet::new();
		f.files.sort_by(|a, b| a.name.cmp(&b.name));
		for rule in &mut f.files {
			ensure!(
				component(&rule.name) && names.insert(rule.name.to_lowercase()),
				"invalid or duplicate file: {:?}",
				rule.name
			);
			let p = f.standards.join(&rule.name);
			rule.source = crate::store::read_local(&p)?.with_context(|| format!("missing standard {}", rule.name))?;
			ensure!(std::str::from_utf8(&rule.source).is_ok(), "expected UTF-8 standard");
			rule.sha256 = digest(&rule.source);
			if let Some(k) = &rule.key {
				ensure!(
					k.split('.')
						.all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')),
					"invalid TOML key"
				);
				ensure!(value(&rule.source, k).is_ok(), "invalid standard or missing string key {k}");
			}
		}
		let mut projects = HashSet::new();
		let mut paths = HashSet::new();
		for p in &f.projects {
			ensure!(
				label(&p.name) && projects.insert(p.name.to_lowercase()),
				"invalid or duplicate project name"
			);
			ensure!(p.path.split('/').all(component), "unsafe project path: {:?}", p.path);
			let endpoint = if let Some(alias) = &p.host {
				let h = f.hosts.get(alias).context("unknown host alias")?;
				Some((h.address.to_lowercase(), h.port.unwrap_or(22), &h.user))
			} else {
				None
			};
			ensure!(paths.insert((endpoint, p.path.to_lowercase())), "duplicate project path");
			ensure!(
				p.exceptions
					.iter()
					.all(|(file, reason)| f.files.iter().any(|rule| rule.name == *file) && label(reason)),
				"invalid exception"
			);
		}
		Ok(f)
	}
	pub fn manifest(&self) -> Result<Vec<u8>> {
		let mut data = serde_json::to_vec_pretty(&serde_json::json!({"schema":self.schema,"version":self.version,"files":self.files}))?;
		data.push(b'\n');
		ensure!(data.len() <= LIMIT as usize, "manifest too large");
		Ok(data)
	}
}
