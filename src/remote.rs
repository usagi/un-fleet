//! Run the same checkout logic at the far end of an authenticated SSH session.
use crate::{
	Action, Outcome,
	config::{self, Project, Rule},
	execute,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
	collections::HashSet,
	io::{self, Read, Write},
	path::Path,
	process::{Command, ExitCode, Stdio},
};

const LIMIT: usize = 16 * 1024 * 1024;
const MARKER: &str = "un-fleet/v1 ";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
	version: String,
	project: Project,
	action: Action,
	files: Vec<Template>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Template {
	name: String,
	key: Option<String>,
	source: String,
}

fn encode(project: &Project, action: &Action, files: &[Rule], checks: &[Vec<String>]) -> Result<Vec<u8>> {
	let mut project = project.clone();
	let is_check = matches!(action, Action::Check);
	project.checks = is_check.then(|| checks.to_vec());
	let files = if is_check {
		vec![]
	} else {
		files
			.iter()
			.map(|r| Template {
				name: r.name.clone(),
				key: r.key.clone(),
				source: r.source.clone(),
			})
			.collect()
	};
	let body = serde_json::to_vec(&Request {
		version: env!("CARGO_PKG_VERSION").into(),
		project,
		action: action.clone(),
		files,
	})?;
	ensure!(body.len() <= LIMIT, "SSH request exceeds 16 MiB");
	Ok(body)
}

pub fn send(
	host: &str,
	config: Option<&Path>,
	project: &Project,
	action: &Action,
	files: &[Rule],
	checks: &[Vec<String>],
) -> Result<Outcome> {
	let body = encode(project, action, files, checks)?;
	let mut cmd = Command::new("ssh");
	if let Some(path) = config {
		cmd.arg("-F").arg(path);
	}
	// Only a validated alias and optional restricted executable path enter the SSH command.
	let worker = project.ssh_worker.as_deref().unwrap_or("un-fleet");
	let mut child = cmd
		.args([
			"-T",
			"-oBatchMode=yes",
			"-oStrictHostKeyChecking=yes",
			"-oForwardAgent=no",
			"-oClearAllForwardings=yes",
			"-oConnectTimeout=10",
			"-oServerAliveInterval=15",
			"-oServerAliveCountMax=3",
			host,
			worker,
			"worker-v1",
		])
		.stdin(Stdio::piped())
		.stdout(Stdio::piped())
		.spawn()
		.context("start OpenSSH client")?;
	let mut stdin = child.stdin.take().unwrap();
	let mut stdout = child.stdout.take().unwrap();
	// Drain stdout concurrently with the write (e.g. a login banner).
	let (sent, reply) = std::thread::scope(|scope| {
		let sender = scope.spawn(move || stdin.write_all(&body));
		let reply = receive(&mut stdout);
		drop(stdout);
		(sender.join().unwrap(), reply)
	});
	let status = child.wait()?;
	ensure!(
		status.success(),
		"SSH worker on {host} failed ({status}). Verify the checkout before retrying an apply"
	);
	sent.context("sending SSH request")?;
	reply
}

// Stream check output, keeping only the last short line as the result.
// An empty successful login or a truncated stream must never count as success.
fn receive(input: &mut impl Read) -> Result<Outcome> {
	receive_into(input, &mut io::stdout().lock())
}

fn receive_into(input: &mut impl Read, out: &mut impl Write) -> Result<Outcome> {
	let mut tail = Vec::new();
	let mut buf = [0u8; 8192];
	loop {
		let n = input.read(&mut buf)?;
		if n == 0 {
			break;
		}
		tail.extend_from_slice(&buf[..n]);
		if tail.len() > 128 {
			let end = tail.len() - 128;
			out.write_all(&tail[..end])?;
			tail.drain(..end);
		}
	}
	let marker = format!("\n{MARKER}");
	let Some(pos) = tail.windows(marker.len()).rposition(|w| w == marker.as_bytes()) else {
		out.write_all(&tail)?;
		if !tail.is_empty() && !tail.ends_with(b"\n") {
			writeln!(out)?;
		}
		anyhow::bail!("no SSH result, verify remote un-fleet and non-interactive PATH");
	};
	out.write_all(&tail[..pos])?;
	serde_json::from_slice(&tail[pos + marker.len()..]).context("invalid SSH result")
}

pub fn worker() -> Result<ExitCode> {
	let mut body = Vec::new();
	io::stdin().take((LIMIT + 1) as u64).read_to_end(&mut body)?;
	ensure!(body.len() <= LIMIT, "SSH request exceeds 16 MiB");
	let Request {
		version,
		project,
		action,
		files,
	} = serde_json::from_slice(&body).context("invalid SSH request")?;
	ensure!(
		version == env!("CARGO_PKG_VERSION"),
		"un-fleet version mismatch, worker is {}",
		env!("CARGO_PKG_VERSION")
	);
	project.validate()?;
	ensure!(project.ssh.is_none() && project.ssh_worker.is_none(), "nested SSH disabled");
	let checks = project.checks.as_deref().unwrap_or_default();
	if matches!(action, Action::Check) {
		ensure!(
			project.enabled && files.is_empty() && checks.iter().all(|cmd| cmd.first().is_some_and(|s| !s.trim().is_empty())),
			"invalid remote check"
		);
	} else {
		ensure!(
			(matches!(action, Action::Doctor) || !files.is_empty()) && checks.is_empty(),
			"invalid remote file request"
		);
	}
	let mut names = HashSet::new();
	let mut rules = Vec::new();
	for t in files {
		Rule::validate_name(&t.name)?;
		ensure!(names.insert(t.name.to_lowercase()), "duplicate remote file");
		let rule = Rule {
			name: t.name,
			key: t.key,
			source: t.source,
		};
		rule.validate_key()?;
		rules.push(rule);
	}
	let dir = config::checkout(std::env::current_dir()?, &project)?;
	let result = execute(dir, &project, &action, &rules, checks)?;
	println!("\n{MARKER}{}", serde_json::to_string(&result)?);
	Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn payload_is_limited_to_the_operation() {
		let project: Project = serde_json::from_str(
			r#"{"name":"demo","path":"projects/demo","ssh":"only-local","branch":"main","enabled":true,"checks":[["local-default"]]}"#,
		)
		.unwrap();
		let files = [Rule {
			name: "settings".into(),
			key: None,
			source: "template-text".into(),
		}];
		let checks = [vec!["actual-check".to_owned()]];
		for action in [Action::Status, Action::Check] {
			let data = String::from_utf8(encode(&project, &action, &files, &checks).unwrap()).unwrap();
			assert!(!data.contains("only-local") && !data.contains("local-default"));
			assert_eq!(data.contains("actual-check"), matches!(action, Action::Check));
			assert_eq!(data.contains("template-text"), matches!(action, Action::Status));
		}
	}
	#[test]
	fn failed_worker_preserves_diagnostics_and_separates_the_summary() {
		for last in ["", "\n"] {
			let text = format!("{}\nmissing component: rustfmt{last}", "環境".repeat(50));
			let mut output = Vec::new();
			assert!(receive_into(&mut text.as_bytes(), &mut output).is_err());
			assert_eq!(String::from_utf8(output).unwrap(), format!("{}\n", text.trim_end()));
		}
	}
	#[test]
	fn missing_or_incomplete_reply_fails_closed() {
		for text in ["", "hello\n", "\nun-fleet/v1 \"Clean", "\nun-fleet/v1 \"Clean\"\nextra"] {
			assert!(receive_into(&mut text.as_bytes(), &mut Vec::new()).is_err());
		}
		assert!(matches!(receive(&mut &b"\nun-fleet/v1 \"Skipped\"\n"[..]), Ok(Outcome::Skipped)));
	}
}
