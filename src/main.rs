mod audit;
mod config;
mod store;
use anyhow::{Result, ensure};
use audit::{Alignment, Delivery, Record};
use clap::{Parser, Subcommand};
use config::{Fleet, digest};
use std::{collections::BTreeMap, path::PathBuf, process::ExitCode};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
	#[arg(short, long, default_value = "fleet.toml", global = true)]
	config: PathBuf,
	#[arg(short, long, global = true)]
	project: Vec<String>,
	/// Emit a single JSON document.
	#[arg(long, global = true)]
	json: bool,
	#[command(subcommand)]
	action: Action,
}

#[derive(Subcommand)]
enum Action {
	/// Compare project files and verify any existing reference delivery.
	Audit,
	/// Preview reference delivery. Requires receive=true and --apply to write.
	Deliver {
		#[arg(long)]
		apply: bool,
	},
	/// Summarize current observations by project without writing.
	Report,
}

async fn run(cli: Cli) -> Result<u8> {
	let f = Fleet::load(&cli.config)?;
	for name in &cli.project {
		ensure!(f.projects.iter().any(|p| p.name == *name), "unknown project: {name:?}");
	}
	let manifest = f.manifest()?;
	let hash = digest(&manifest);
	let mut records = Vec::new();
	let mut counts = BTreeMap::from([("ok", 0usize), ("attention", 0), ("error", 0)]);
	let mut exit = 0;
	for p in &f.projects {
		if !cli.project.is_empty() && !cli.project.contains(&p.name) {
			continue;
		}
		let r = Record::inspect(&f, p, &manifest, matches!(cli.action, Action::Deliver { apply: true })).await;
		let outcome = if r.error.is_some() {
			2
		} else if matches!(cli.action, Action::Deliver { .. }) {
			u8::from(!r.receive || !matches!(r.delivery, Delivery::Verified | Delivery::Delivered))
		} else {
			u8::from(r.alignment >= Alignment::Drift || r.delivery == Delivery::Incomplete)
		};
		exit = exit.max(outcome);
		*counts.entry(["ok", "attention", "error"][outcome as usize]).or_default() += 1;
		records.push(r);
	}
	if cli.json {
		println!(
			"{}",
			serde_json::to_string(
				&serde_json::json!({"schema":1,"version":f.version,"manifest_sha256":hash,"standards":f.files,"projects":records,"summary":counts})
			)?
		);
	} else {
		println!("{}  SHA256 {hash}", f.version);
		for r in records {
			let plan = match cli.action {
				Action::Deliver { .. } if r.error.is_some() => " blocked",
				Action::Deliver { .. } if !r.receive => " disabled",
				Action::Deliver { apply: false } if r.delivery != Delivery::Verified => " planned",
				_ => "",
			};
			println!("[{}] settings={:?} delivery={:?}{}", r.project, r.alignment, r.delivery, plan);
			if !matches!(cli.action, Action::Report) {
				for (name, item) in r.files {
					println!("  {name} {:?} {}", item.state, item.exception.unwrap_or_default());
				}
			}
			if let Some(message) = r.error {
				eprintln!("[{}] {message}", r.project)
			}
		}
		println!("ok={} attention={} error={}", counts["ok"], counts["attention"], counts["error"]);
	}
	Ok(exit)
}
fn main() -> ExitCode {
	let cli = Cli::parse();
	match tokio::runtime::Builder::new_current_thread()
		.enable_all()
		.build()
		.map_err(anyhow::Error::from)
		.and_then(|rt| rt.block_on(run(cli)))
	{
		Ok(code) => ExitCode::from(code),
		Err(e) => {
			eprintln!("{e:#}");
			ExitCode::from(2)
		}
	}
}
