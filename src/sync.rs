use crate::config::{Project, Rule, plain};
use anyhow::{Context, Result, ensure};
use std::{
	fs,
	io::{ErrorKind, Write},
	path::{Path, PathBuf},
	process::Command,
};
use toml_edit::{Document, Item, Value};

pub struct Change {
	path: PathBuf,
	before: Option<String>,
	after: String,
	pub description: String,
}

fn field<'a>(doc: &'a Document<&str>, key: &str) -> Result<&'a Item> {
	let mut node = doc.as_item();
	for k in key.split('.') {
		node = node.get(k).with_context(|| format!("missing key {key}"))?;
	}
	ensure!(node.is_str(), "{key} must be a string");
	Ok(node)
}

pub fn string_value(text: &str, key: &str) -> Result<String> {
	let doc = Document::parse(text)?;
	Ok(field(&doc, key)?.as_str().unwrap().to_owned())
}

pub fn proposed_text(dir: &Path, changes: &[Change], name: &str) -> Result<String> {
	let path = dir.join(name);
	if let Some(change) = changes.iter().find(|c| c.path == path) {
		return Ok(change.after.clone());
	}
	read(&path)?.with_context(|| format!("missing {name}"))
}

fn read(path: &Path) -> Result<Option<String>> {
	match path.symlink_metadata() {
		Ok(m) => {
			ensure!(plain(&m) && m.is_file(), "refusing link or non-file {}", path.display());
			Ok(Some(fs::read_to_string(path)?))
		}
		Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
		Err(e) => Err(e.into()),
	}
}

pub fn plan(dir: &Path, files: &[Rule]) -> Result<Vec<Change>> {
	let mut changes = Vec::new();
	for rule in files {
		let path = dir.join(&rule.name);
		let before = read(&path).with_context(|| format!("read {}", rule.name))?;
		let (after, description) = match (&before, &rule.key) {
			(None, _) => (rule.source.clone(), format!("create {}", rule.name)),
			(Some(text), None) => {
				if text == &rule.source {
					continue;
				}
				(rule.source.clone(), format!("replace {}", rule.name))
			}
			(Some(text), Some(key)) => {
				let desired = string_value(&rule.source, key)?;
				let doc = Document::parse(text.as_str()).with_context(|| rule.name.clone())?;
				let item = field(&doc, key).with_context(|| rule.name.clone())?;
				if item.as_str() == Some(&desired) {
					continue;
				}
				let desc = format!("update {} [{}]", rule.name, key);
				// Splice only the value token. Re-serializing the document can normalize unrelated line endings.
				let span = item.span().context("missing TOML value span")?;
				let mut result = text.clone();
				result.replace_range(span, &Value::from(desired.as_str()).to_string());
				ensure!(string_value(&result, key)? == desired, "invalid TOML replacement");
				(result, desc)
			}
		};
		changes.push(Change {
			path,
			before,
			after,
			description,
		});
	}
	Ok(changes)
}

pub fn command(dir: &Path, program: &str) -> Command {
	let mut cmd = Command::new(program);
	cmd.current_dir(dir);
	for key in [
		"GIT_DIR",
		"GIT_COMMON_DIR",
		"GIT_WORK_TREE",
		"GIT_INDEX_FILE",
		"GIT_OBJECT_DIRECTORY",
		"GIT_PREFIX",
		"GIT_ALTERNATE_OBJECT_DIRECTORIES",
	] {
		cmd.env_remove(key);
	}
	cmd
}

pub fn git_command(dir: &Path) -> Command {
	let mut cmd = command(dir, "git");
	cmd.args(["-c", "core.quotePath=false"]).env("GIT_OPTIONAL_LOCKS", "0");
	cmd
}

fn git(dir: &Path, args: &[&str]) -> Result<String> {
	let output = git_command(dir)
		.env("GIT_LITERAL_PATHSPECS", "1")
		.args(args)
		.output()
		.context("run git")?;
	ensure!(
		output.status.success(),
		"git {} failed: {}",
		args[0],
		String::from_utf8_lossy(&output.stderr).trim()
	);
	Ok(String::from_utf8(output.stdout)?.trim_end().to_owned())
}

fn guard(dir: &Path, p: &Project) -> Result<String> {
	let head = git(dir, &["rev-parse", "--verify", "HEAD"])?;
	verify_branch(dir, p)?;
	ensure!(
		git(
			dir,
			&["status", "--porcelain", "--untracked-files=normal", "--ignore-submodules=none"]
		)?
		.is_empty(),
		"dirty working tree"
	);
	Ok(head)
}
pub fn verify_branch(dir: &Path, p: &Project) -> Result<()> {
	ensure!(git(dir, &["rev-parse", "--show-prefix"])?.is_empty(), "not the checkout root");
	let reference = git(dir, &["symbolic-ref", "HEAD"])?;
	let branch = reference.strip_prefix("refs/heads/").context("expected local branch")?;
	ensure!(Some(branch) == p.branch.as_deref(), "unexpected branch: {branch}");
	Ok(())
}

pub fn preflight(dir: &Path, p: &Project, changes: &[Change]) -> Result<String> {
	let head = guard(dir, p)?;
	for c in changes {
		let name = c.path.file_name().unwrap().to_str().unwrap();
		let tracked = git(dir, &["ls-files", "-v", "--stage", "--", name])?;
		if c.before.is_some() {
			ensure!(
				(tracked.starts_with("H 100644 ") || tracked.starts_with("H 100755 "))
					&& tracked.ends_with(&format!(" 0\t{name}"))
					&& !tracked.contains('\n'),
				"not a regular tracked path: {name}"
			);
		} else {
			ensure!(
				tracked.is_empty() && git(dir, &["ls-files", "--others", "--ignored", "--exclude-standard", "--", name])?.is_empty(),
				"unexpected index entry for {name}"
			);
			let ignore = git_command(dir).args(["check-ignore", "-q", "--", name]).status()?;
			ensure!(ignore.code() == Some(1), "ignored or unverifiable: {name}");
		}
	}
	Ok(head)
}

pub fn apply(dir: &Path, p: &Project, changes: &[Change], head: &str) -> Result<()> {
	ensure!(head == guard(dir, p)?, "HEAD changed");
	for c in changes {
		let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
		tmp.write_all(c.after.as_bytes())?;
		if c.before.is_some() {
			tmp.as_file().set_permissions(c.path.symlink_metadata()?.permissions())?
		}
		tmp.as_file().sync_all()?;
		ensure!(read(&c.path)? == c.before, "changed during sync: {}", c.path.display());
		if c.before.is_some() {
			tmp.persist(&c.path).with_context(|| format!("replace {}", c.path.display()))?;
		} else {
			tmp.persist_noclobber(&c.path)
				.with_context(|| format!("create {}", c.path.display()))?;
		}
	}
	Ok(())
}
