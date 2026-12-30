//! Non-mutating checks for the proposed checkout, evaluated on the target host.
use crate::{
	config::Project,
	sync::{self, Change},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{collections::BTreeSet, path::Path};

#[derive(Deserialize)]
struct Pin {
	toolchain: Toolchain,
}

#[derive(Deserialize)]
struct Toolchain {
	channel: String,
	#[serde(default)]
	components: Vec<String>,
	#[serde(default)]
	targets: Vec<String>,
}

fn rust(dir: &Path, changes: &[Change], targets: &[String]) -> Result<bool> {
	let text = sync::proposed_text(dir, changes, "rust-toolchain.toml")?;
	let Pin { toolchain: tool } = toml_edit::de::from_str(&text).context("invalid rust-toolchain.toml")?;
	let channel = tool.channel.as_str();
	ensure!(
		channel.starts_with(|c: char| c.is_ascii_alphanumeric())
			&& channel
				.bytes()
				.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')),
		"expected rustup toolchain name"
	);
	// No --install: even a missing future pin must not cause a download.
	let output = sync::command(dir, "rustup")
		.args(["run", channel, "rustc", "-vV"])
		.output()
		.context("run rustup; check PATH on the checkout host")?;
	if !output.status.success() {
		println!("  rust {channel} unavailable: {}", String::from_utf8_lossy(&output.stderr).trim());
		return Ok(false);
	}
	let info = String::from_utf8(output.stdout)?;
	let host = info.lines().find_map(|l| l.strip_prefix("host: ")).context("missing rustc host")?;
	let components = sync::command(dir, "rustup")
		.args(["component", "list", "--installed", "--toolchain", channel])
		.output()?;
	ensure!(
		components.status.success(),
		"cannot list installed rustup components for {channel}: {}",
		String::from_utf8_lossy(&components.stderr).trim()
	);
	let list = String::from_utf8(components.stdout)?;
	Ok(requirements_met(&tool, targets, host, &list))
}

fn requirements_met(tool: &Toolchain, targets: &[String], host: &str, list: &str) -> bool {
	let channel = &tool.channel;
	let installed: BTreeSet<_> = list.lines().map(str::trim).collect();
	let mut ok = true;
	println!("  rust {channel} ({host})");
	for name in &tool.components {
		if !installed.contains(name.as_str()) && !installed.contains(format!("{name}-{host}").as_str()) {
			println!("  missing component: {name} ({channel})");
			ok = false;
		}
	}
	let required: BTreeSet<_> = targets.iter().chain(&tool.targets).map(String::as_str).chain([host]).collect();
	for target in required {
		if !installed.contains(format!("rust-std-{target}").as_str()) {
			println!("  missing target: {target} ({channel})");
			ok = false;
		} else {
			println!("  installed target: {target}");
		}
	}
	ok
}

fn check_eol(dir: &Path) -> Result<bool> {
	let output = sync::git_command(dir).args(["ls-files", "--eol", "-z"]).output()?;
	ensure!(
		output.status.success(),
		"git ls-files --eol failed: {}",
		String::from_utf8_lossy(&output.stderr).trim()
	);
	let mut count = 0;
	let mut errors = 0;
	for row in output.stdout.split(|b| *b == 0).filter(|r| !r.is_empty()) {
		let line = String::from_utf8_lossy(row);
		let (info, name) = line.split_once('\t').context("unexpected git ls-files --eol format")?;
		if !(name.ends_with(".rs") || name.ends_with(".toml") || name.rsplit('/').next() == Some("Cargo.lock")) {
			continue;
		}
		let mut columns = info.split_whitespace();
		let index = columns.next().context("missing index EOL")?;
		let tree = columns.next().context("missing worktree EOL")?;
		if index == "i/" && tree == "w/" {
			continue;
		}
		count += 1;
		let lf = columns.any(|attr| attr == "eol=lf");
		if !lf || !matches!(index, "i/lf" | "i/none") || !matches!(tree, "w/lf" | "w/none") {
			errors += 1;
			if errors <= 10 {
				println!("  LF issue {name:?}: {}", info.trim());
			}
		}
	}
	println!("  LF: {errors} issue(s) across {count} tracked Rust/TOML/lock files");
	Ok(errors == 0)
}

pub fn inspect(dir: &Path, p: &Project, changes: &[Change]) -> Result<bool> {
	let mut ok = true;
	if p.require_lf {
		ok &= check_eol(dir)?;
	}
	if let Some(targets) = &p.rust_targets {
		ok &= rust(dir, changes, targets)?;
	}
	Ok(ok)
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn requires_pin_and_inventory_targets_on_the_selected_host() {
		let tool = Toolchain {
			channel: "stable".into(),
			components: vec!["rustfmt".into(), "rust-src".into()],
			targets: vec!["wasm32-wasip1".into()],
		};
		let list = "rust-std-host\nrustfmt-host\nrust-src\nrust-std-wasm32-wasip1\n";
		assert!(requirements_met(&tool, &[], "host", list));
		assert!(!requirements_met(&tool, &["wasm32-wasip2".into()], "host", list));
		for missing in list.lines() {
			assert!(!requirements_met(&tool, &[], "host", &list.replace(missing, "")));
		}
	}
}
