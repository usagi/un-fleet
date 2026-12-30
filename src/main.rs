mod config;
mod doctor;
mod remote;
mod sync;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use config::{Fleet, Project};
use std::{
	path::{Path, PathBuf},
	process::ExitCode,
};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
	/// Trusted inventory. Relative paths in it start at its directory.
	#[arg(short, long, default_value = "fleet.toml", global = true)]
	config: PathBuf,
	/// OpenSSH client configuration for remote projects (-F).
	#[arg(long, global = true)]
	ssh_config: Option<PathBuf>,
	/// Limit to named projects. Repeat to select more than one.
	#[arg(short, long, global = true)]
	project: Vec<String>,
	/// Limit status, doctor or sync to specific file names. Repeatable.
	#[arg(long, global = true)]
	file: Vec<String>,
	#[command(subcommand)]
	action: Action,
}

#[derive(Subcommand, Clone, serde::Serialize, serde::Deserialize)]
enum Action {
	#[command(hide = true)]
	#[serde(skip)]
	WorkerV1,
	/// Diagnose configured prerequisites for the proposed files without writing.
	Doctor,
	/// Inspect files without changing them. Drift exits with 1.
	Status,
	/// Preview changes. Only --apply writes to eligible repositories.
	Sync {
		#[arg(long)]
		apply: bool,
	},
	/// Run trusted argument vectors serially in enabled projects.
	Check,
}

fn check(dir: &Path, commands: &[Vec<String>]) -> Result<()> {
	ensure!(!commands.is_empty(), "no checks configured");
	for args in commands {
		println!("  run {}", args[0]);
		let status = sync::command(dir, &args[0])
			.args(&args[1..])
			.status()
			.with_context(|| format!("start {}", args[0]))?;
		ensure!(status.success(), "{} returned {status}", args[0]);
	}
	Ok(())
}

#[derive(PartialEq, serde::Serialize, serde::Deserialize)]
enum Outcome {
	Clean,
	Drift,
	Skipped,
}

fn process(f: &Fleet, p: &Project, action: &Action, ssh_config: Option<&Path>) -> Result<Outcome> {
	println!("[{}] {}", p.name, if p.enabled { "enabled" } else { "audit only" });
	if matches!(action, Action::Check) && !p.enabled {
		return Ok(Outcome::Skipped);
	}
	let files = if matches!(action, Action::Doctor) {
		if p.rust_targets.is_none() && !p.require_lf {
			println!("  no diagnostics configured");
			return Ok(Outcome::Skipped);
		}
		f.files
			.iter()
			.find(|r| p.rust_targets.is_some() && r.name == "rust-toolchain.toml")
			.map(std::slice::from_ref)
			.unwrap_or_default()
	} else {
		&f.files
	};
	let checks = p.checks.as_deref().unwrap_or(&f.checks);
	if let Some(host) = &p.ssh {
		println!("  ssh {host}");
		return remote::send(host, ssh_config, p, action, files, checks);
	}
	execute(f.checkout(p)?, p, action, files, checks)
}
fn execute(dir: PathBuf, p: &Project, action: &Action, files: &[config::Rule], checks: &[Vec<String>]) -> Result<Outcome> {
	if matches!(action, Action::Check) {
		sync::verify_branch(&dir, p)?;
		check(&dir, checks)?;
		return Ok(Outcome::Clean);
	}
	let changes = sync::plan(&dir, files)?;
	let diagnose = matches!(action, Action::Doctor);
	if diagnose || (p.enabled && matches!(action, Action::Sync { .. })) {
		if !doctor::inspect(&dir, p, &changes)? {
			println!("  blocked: prerequisites not met");
			return Ok(Outcome::Drift);
		}
		if diagnose {
			println!("  prerequisites satisfied");
			return Ok(Outcome::Clean);
		}
	}
	if changes.is_empty() {
		println!("  aligned");
		return Ok(Outcome::Clean);
	}
	for c in &changes {
		println!("  {}", c.description)
	}
	if let Action::Sync { apply } = action {
		if !p.enabled {
			return Ok(Outcome::Skipped);
		}
		let head = sync::preflight(&dir, p, &changes)?;
		if !apply {
			println!("  ready (preview only)");
			return Ok(Outcome::Drift);
		}
		sync::apply(&dir, p, &changes, &head).context("apply failed, inspect working tree before retry")?;
		ensure!(sync::plan(&dir, files)?.is_empty(), "verification failed");
		println!("  applied and verified");
		return Ok(Outcome::Clean);
	}
	Ok(Outcome::Drift)
}

fn run(cli: Cli) -> Result<ExitCode> {
	if matches!(cli.action, Action::WorkerV1) {
		return remote::worker();
	}
	let mut fleet = Fleet::load(&cli.config)?;
	if !cli.file.is_empty() {
		ensure!(!matches!(cli.action, Action::Check), "--file cannot filter check");
		for name in &cli.file {
			ensure!(fleet.files.iter().any(|f| f.name == *name), "unknown file: {name}");
		}
		fleet.files.retain(|f| cli.file.contains(&f.name));
	}
	for name in &cli.project {
		ensure!(fleet.projects.iter().any(|p| p.name == *name), "unknown project: {name}")
	}
	let (mut ok, mut drift, mut skipped, mut failed) = (0, 0, 0, 0);
	for p in &fleet.projects {
		if !cli.project.is_empty() && !cli.project.contains(&p.name) {
			continue;
		}
		match process(&fleet, p, &cli.action, cli.ssh_config.as_deref()) {
			Ok(Outcome::Clean) => ok += 1,
			Ok(Outcome::Drift) => drift += 1,
			Ok(Outcome::Skipped) => {
				println!("  skipped");
				skipped += 1
			}
			Err(e) => {
				eprintln!("[{}] {e:#}", p.name);
				failed += 1
			}
		}
	}
	println!("ok={ok} drift={drift} skipped={skipped} failed={failed}");
	Ok(ExitCode::from(if failed > 0 {
		2
	} else if drift + skipped > 0 {
		1
	} else {
		0
	}))
}

fn main() -> ExitCode {
	match run(Cli::parse()) {
		Ok(code) => code,
		Err(e) => {
			eprintln!("{e:#}");
			ExitCode::from(2)
		}
	}
}
