use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
	collections::HashSet,
	fs,
	path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fleet {
	schema: u32,
	root: PathBuf,
	standards: PathBuf,
	pub files: Vec<Rule>,
	pub projects: Vec<Project>,
	#[serde(default)]
	pub checks: Vec<Vec<String>>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
	pub name: String,
	path: String,
	#[serde(skip_serializing)]
	pub ssh: Option<String>,
	#[serde(skip_serializing)]
	pub ssh_worker: Option<String>,
	#[serde(default)]
	pub enabled: bool,
	pub branch: Option<String>,
	pub checks: Option<Vec<Vec<String>>>,
	pub rust_targets: Option<Vec<String>>,
	#[serde(default)]
	pub require_lf: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
	pub name: String,
	pub key: Option<String>,
	#[serde(skip)]
	pub source: String,
}

// Keep the portable file set small. A rule can only target a root file.
fn component(s: &str) -> bool {
	let stem = s.split('.').next().unwrap_or_default().to_ascii_lowercase();
	!s.is_empty()
		&& !s.ends_with(['.', ' '])
		&& !s.eq_ignore_ascii_case(".git")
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
impl Project {
	pub fn validate(&self) -> Result<()> {
		ensure!(
			!self.name.trim().is_empty() && !self.name.chars().any(char::is_control),
			"invalid project name"
		);
		ensure!(self.path.split('/').all(component), "unsafe path: {}", self.path);
		if self.enabled {
			ensure!(
				self.branch.as_ref().is_some_and(|b| !b.trim().is_empty()),
				"{} needs an explicit branch",
				self.name
			);
		}
		if let Some(worker) = &self.ssh_worker {
			ensure!(
				self.ssh.is_some()
					&& worker.ends_with("/un-fleet")
					&& worker.split('/').all(|part| component(part)
						&& !part.starts_with('-')
						&& part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))),
				"ssh_worker requires ssh and a safe login-relative path ending in /un-fleet"
			);
		}
		if let Some(host) = &self.ssh {
			ensure!(
				host.starts_with(|c: char| c.is_ascii_alphanumeric())
					&& host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')),
				"invalid SSH alias: {host}"
			);
		}
		Ok(())
	}
}
impl Rule {
	pub fn validate_name(name: &str) -> Result<()> {
		ensure!(component(name), "unsafe file: {name}");
		Ok(())
	}
	pub fn validate_key(&self) -> Result<()> {
		if let Some(key) = &self.key {
			ensure!(
				key.split('.')
					.all(|k| !k.is_empty() && k.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))),
				"invalid TOML key"
			);
			crate::sync::string_value(&self.source, key)?;
		}
		Ok(())
	}
}
impl Fleet {
	pub fn load(path: &Path) -> Result<Self> {
		let path = path.canonicalize().with_context(|| format!("open {}", path.display()))?;
		let base = path.parent().context("missing config directory")?;
		let mut f: Self = toml_edit::de::from_str(&fs::read_to_string(&path)?)?;
		ensure!(
			f.schema == 1 && !f.files.is_empty() && !f.projects.is_empty(),
			"expected schema 1, files and projects"
		);
		f.root = base.join(&f.root);
		f.standards = base.join(&f.standards).canonicalize().context("standards directory")?;
		let mut names = HashSet::new();
		let mut paths = HashSet::new();
		for p in &f.projects {
			p.validate()?;
			ensure!(names.insert(p.name.to_lowercase()), "duplicate project name: {}", p.name);
			ensure!(
				paths.insert((p.ssh.as_deref().unwrap_or_default().to_ascii_lowercase(), p.path.to_lowercase())),
				"duplicate path: {}",
				p.path
			);
		}
		for cmd in f.checks.iter().chain(f.projects.iter().filter_map(|p| p.checks.as_ref()).flatten()) {
			ensure!(cmd.first().is_some_and(|s| !s.trim().is_empty()), "empty command")
		}
		let mut files = HashSet::new();
		for rule in &mut f.files {
			ensure!(files.insert(rule.name.to_lowercase()), "unsafe or duplicate file: {}", rule.name);
			Rule::validate_name(&rule.name)?;
			let file = f.standards.join(&rule.name);
			let meta = file.symlink_metadata().with_context(|| format!("inspect {}", file.display()))?;
			ensure!(plain(&meta) && meta.is_file(), "unsafe source: {}", file.display());
			rule.source = fs::read_to_string(file)?;
			rule.validate_key()?;
		}
		Ok(f)
	}
	pub fn checkout(&self, p: &Project) -> Result<PathBuf> {
		let dir = checkout(self.root.canonicalize().context("project root")?, p)?;
		ensure!(!self.standards.starts_with(&dir), "repository contains the standards source");
		Ok(dir)
	}
}
pub fn checkout(mut dir: PathBuf, p: &Project) -> Result<PathBuf> {
	for segment in p.path.split('/') {
		dir.push(segment);
		let meta = dir.symlink_metadata().with_context(|| format!("inspect {}", dir.display()))?;
		ensure!(plain(&meta) && meta.is_dir(), "not a plain directory: {}", dir.display());
	}
	let git = dir.join(".git").symlink_metadata().context("not a Git checkout")?;
	ensure!(plain(&git) && (git.is_dir() || git.is_file()), "unsafe .git");
	Ok(dir)
}
