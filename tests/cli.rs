use std::{fs, path::Path, process::Command};
use tempfile::TempDir;
const BASE: &str = r#"schema = 1
root = "repos"
standards = "rules"
checks = [["git","rev-parse","--show-toplevel"]]
[[files]]
name = "version.toml"
key = "tool.channel"
[[files]]
name = "style.txt"
[[projects]]
name = "one"
path = "one"
enabled = true
branch = "main"
"#;
const OLD: &str = "[tool]\nchannel = 'v1' # keep\ntargets = ['local']\n";
fn git(dir: &Path, args: &[&str]) {
	let out = Command::new("git")
		.current_dir(dir)
		.args([
			"-c",
			"user.name=Test",
			"-c",
			"user.email=test@example.invalid",
			"-c",
			"commit.gpgsign=false",
			"-c",
			"core.hooksPath=.git/no-hooks",
		])
		.args(args)
		.output()
		.unwrap();
	assert!(out.status.success(), "{:?}", out);
}
fn fixture(cfg: &str) -> TempDir {
	let t = tempfile::tempdir().unwrap();
	let root = t.path();
	fs::write(root.join("fleet.toml"), cfg).unwrap();
	fs::create_dir(root.join("rules")).unwrap();
	fs::write(root.join("rules/version.toml"), "[tool]\nchannel = 'v2'\n").unwrap();
	fs::write(root.join("rules/style.txt"), "shared\n").unwrap();
	for name in ["one", "two"] {
		let p = root.join("repos").join(name);
		fs::create_dir_all(&p).unwrap();
		git(&p, &["init", "-b", "main"]);
		fs::write(p.join("version.toml"), OLD).unwrap();
		fs::write(p.join(".gitignore"), "ignored.txt\n").unwrap();
		git(&p, &["add", "version.toml", ".gitignore"]);
		git(&p, &["commit", "-m", "fixture"]);
	}
	t
}
fn run(t: &TempDir, args: &[&str], code: i32) -> String {
	let r = Command::new(env!("CARGO_BIN_EXE_un-fleet"))
		.current_dir(t.path())
		.args(args)
		.output()
		.unwrap();
	assert_eq!(r.status.code(), Some(code), "{r:?}");
	format!("{}{}", String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr))
}
#[test]
fn preview_apply_and_repeat() {
	let t = fixture(BASE);
	let p = t.path().join("repos/one");
	for cmd in ["status", "sync"] {
		assert!(run(&t, &[cmd], 1).contains("drift=1"));
		assert_eq!(fs::read_to_string(p.join("version.toml")).unwrap(), OLD);
		assert!(!p.join("style.txt").exists());
	}
	run(&t, &["sync", "--apply"], 0);
	assert_eq!(fs::read_to_string(p.join("version.toml")).unwrap(), OLD.replace("'v1'", "\"v2\""));
	assert_eq!(fs::read_to_string(p.join("style.txt")).unwrap(), "shared\n");
	assert!(run(&t, &["sync", "--apply"], 0).contains("aligned"));
	run(&t, &["status"], 0);
}
#[test]
fn disabled_is_read_only() {
	let t = fixture(&BASE.replace("enabled = true", ""));
	run(&t, &["sync", "--apply"], 1);
	assert!(run(&t, &["check"], 1).contains("skipped=1"));
	assert!(!t.path().join("repos/one/style.txt").exists());
}
#[test]
fn multiple_repositories_and_filter() {
	let t = fixture(&format!(
		"{BASE}\n[[projects]]\nname='two'\npath='two'\nenabled=true\nbranch='main'\n"
	));
	run(&t, &["sync", "--apply", "-p", "one", "-p", "absent"], 2);
	assert!(!t.path().join("repos/one/style.txt").exists());
	run(&t, &["sync", "--apply", "-p", "two"], 0);
	assert!(!t.path().join("repos/one/style.txt").exists());
	assert!(t.path().join("repos/two/style.txt").exists());
	run(&t, &["sync", "--apply"], 0);
	run(&t, &["status"], 0);
}
#[test]
fn checks_continue_after_failure() {
	let t = fixture(&format!(
		"{BASE}checks=[['git','rev-parse','--verify','missing']]\n[[projects]]\nname='two'\npath='two'\nenabled=true\nbranch='main'\n"
	));
	assert!(run(&t, &["check"], 2).contains("ok=1 drift=0 skipped=0 failed=1"));
}
#[test]
fn held_on_changes_branch_and_ignored_targets() {
	let t = fixture(BASE);
	let p = t.path().join("repos/one");
	fs::write(p.join("user"), "mine").unwrap();
	assert!(run(&t, &["sync", "--apply"], 2).contains("dirty"));
	git(&p, &["checkout", "-b", "other"]);
	assert!(run(&t, &["check"], 2).contains("unexpected branch"));
	assert!(run(&t, &["sync", "--apply"], 2).contains("unexpected branch"));
	assert_eq!(fs::read_to_string(p.join("version.toml")).unwrap(), OLD);
	let t = fixture(&BASE.replace("style.txt", "ignored.txt"));
	fs::write(t.path().join("rules/ignored.txt"), "new").unwrap();
	run(&t, &["sync", "--apply"], 2);
	assert_eq!(fs::read_to_string(t.path().join("repos/one/version.toml")).unwrap(), OLD);
}
#[test]
fn reject_invalid_rules_and_paths() {
	let t = fixture(BASE);
	for cfg in [
		BASE.replace("style.txt", "../outside"),
		BASE.replace("style.txt", ".git"),
		BASE.replace("tool.channel", "tool.unknown"),
		BASE.replace("path = \"one\"", "path = \"../one\""),
		BASE.replace("enabled", "enable"),
		format!("{BASE}\n[[projects]]\nname='other'\npath='ONE'"),
	] {
		fs::write(t.path().join("fleet.toml"), cfg).unwrap();
		run(&t, &["sync", "--apply"], 2);
	}
	assert!(!t.path().join("repos/one/style.txt").exists());
}
#[cfg(unix)]
#[test]
fn refuse_symlink() {
	let t = fixture(BASE);
	std::os::unix::fs::symlink(t.path().join("rules/style.txt"), t.path().join("repos/one/style.txt")).unwrap();
	assert!(run(&t, &["sync", "--apply"], 2).contains("non-file"));
}
#[test]
fn no_partial_merge_when_key_missing() {
	let t = fixture(BASE);
	fs::write(t.path().join("repos/one/version.toml"), "[other]\n").unwrap();
	let output = run(&t, &["sync", "--apply"], 2);
	assert!(output.contains("missing key"), "{output}");
	assert!(!t.path().join("repos/one/style.txt").exists());
}

#[test]
fn version_only() {
	let t = fixture(BASE);
	run(&t, &["sync", "--apply", "--file", "typo"], 2);
	run(&t, &["sync", "--apply", "--file", "version.toml"], 0);
	run(&t, &["status", "--file", "version.toml"], 0);
	assert!(!t.path().join("repos/one/style.txt").exists());
	run(&t, &["check"], 0);
}

#[test]
fn replace_without_changing_hard_link_peer() {
	let t = fixture(BASE);
	let p = t.path().join("repos/one");
	let file = p.join("style.txt");
	let peer = t.path().join("peer");
	fs::write(&file, "original\n").unwrap();
	fs::hard_link(&file, &peer).unwrap();
	git(&p, &["add", "style.txt"]);
	git(&p, &["commit", "-m", "old style"]);
	run(&t, &["sync", "--apply", "--file", "style.txt"], 0);
	assert_eq!(fs::read_to_string(peer).unwrap(), "original\n");
	assert_eq!(fs::read_to_string(file).unwrap(), "shared\n");
}

#[test]
fn patch_version_across_two_checkouts() {
	let cfg = format!("{BASE}\n[[projects]]\nname='two'\npath='two'\nenabled=true\nbranch='main'\n")
		.replace("version.toml", "rust-toolchain.toml")
		.replace("tool.channel", "toolchain.channel");
	let t = fixture(&cfg);
	let name = "rust-toolchain.toml";
	fs::write(t.path().join("rules").join(name), "[toolchain]\nchannel = \"1.100.2\"\n").unwrap();
	let local = "[toolchain]\r\nchannel = \"1.100.1\" # pinned\r\ntargets = ['example']\r\ncomponents = ['rustfmt']";
	let p = t.path().join("repos/one");
	fs::write(p.join(name), local).unwrap();
	git(&p, &["add", name]);
	git(&p, &["commit", "-m", "project settings"]);
	run(&t, &["sync", "--apply", "--file", name], 0);
	assert_eq!(fs::read_to_string(p.join(name)).unwrap(), local.replace("1.100.1", "1.100.2"));
	run(&t, &["status", "--file", name], 0);
}

#[test]
fn preview_rejects_dirty_and_hidden_changes() {
	let t = fixture(BASE);
	let p = t.path().join("repos/one");
	assert!(run(&t, &["sync"], 1).contains("ready (preview only)"));
	git(&p, &["update-index", "--assume-unchanged", "version.toml"]);
	fs::write(p.join("version.toml"), "[tool]\nchannel='mine'\n").unwrap();
	for args in [vec!["sync"], vec!["sync", "--apply"]] {
		assert!(run(&t, &args, 2).contains("not a regular tracked path"));
	}
	assert!(fs::read_to_string(p.join("version.toml")).unwrap().contains("mine"));
	fs::write(p.join("notes"), "work").unwrap();
	assert!(run(&t, &["sync"], 2).contains("dirty working tree"));
}

#[test]
fn edit_only_token_in_inline_table() {
	let t = fixture(BASE);
	let p = t.path().join("repos/one");
	let text = "# 日本語\r\ntool = { channel = 'v1', local = 'v1' } # v1\n\n";
	fs::write(p.join("version.toml"), text).unwrap();
	git(&p, &["add", "version.toml"]);
	git(&p, &["commit", "-m", "inline"]);
	run(&t, &["sync", "--apply"], 0);
	assert_eq!(
		fs::read_to_string(p.join("version.toml")).unwrap(),
		text.replacen("'v1'", "\"v2\"", 1)
	);
}

#[test]
fn detached_head_is_not_a_release_branch() {
	let t = fixture(BASE);
	let p = t.path().join("repos/one");
	git(&p, &["checkout", "--detach"]);
	run(&t, &["sync"], 2);
	run(&t, &["sync", "--apply"], 2);
	run(&t, &["check"], 2);
	assert!(!p.join("style.txt").exists());
}

#[test]
fn preview_matches_shipped_example() {
	let t = fixture(BASE);
	fs::write(t.path().join("fleet.toml"), include_str!("../examples/basic/fleet.toml")).unwrap();
	fs::create_dir(t.path().join("standards")).unwrap();
	fs::write(
		t.path().join("standards/tool.toml"),
		include_str!("../examples/basic/standards/tool.toml"),
	)
	.unwrap();
	fs::rename(t.path().join("repos/one"), t.path().join("repos/alpha")).unwrap();
	let actual = run(&t, &["status"], 1);
	for manual in [include_str!("../docs/manual.ja.md"), include_str!("../docs/manual.en.md")] {
		assert!(manual.replace("\r\n", "\n").contains(&actual), "{actual}");
	}
}

#[test]
fn ssh_alias_is_not_a_command_or_an_option() {
	let t = fixture(BASE);
	for alias in ["", "-V", "user@host", "bad host", "lab;echo", "../host"] {
		let cfg = format!("{BASE}ssh='{alias}'\n");
		fs::write(t.path().join("fleet.toml"), cfg).unwrap();
		assert!(run(&t, &["status"], 2).contains("invalid SSH alias"));
	}
}
#[test]
fn host_is_part_of_checkout_identity() {
	let t = fixture(BASE);
	let cfg = format!("{BASE}\n[[projects]]\nname='remote'\nssh='lab'\npath='one'\n");
	fs::write(t.path().join("fleet.toml"), &cfg).unwrap();
	run(&t, &["status", "-p", "one"], 1);
	run(&t, &["check", "-p", "remote"], 1);
	fs::write(
		t.path().join("fleet.toml"),
		format!("{cfg}\n[[projects]]\nname='another'\nssh='LAB'\npath='one'\n"),
	)
	.unwrap();
	assert!(run(&t, &["status", "-p", "one"], 2).contains("duplicate path"));
}

#[test]
fn worker_is_a_relative_executable_path() {
	let t = fixture(BASE);
	for path in [
		"../un-fleet",
		"/bin/un-fleet",
		"-x/un-fleet",
		"bin/sh",
		"bin;id/un-fleet",
		"$(whoami)/un-fleet",
		"a b/un-fleet",
	] {
		fs::write(t.path().join("fleet.toml"), format!("{BASE}ssh='lab'\nssh_worker='{path}'")).unwrap();
		assert!(run(&t, &["status"], 2).contains("ssh_worker"));
	}
	fs::write(
		t.path().join("fleet.toml"),
		format!("{BASE}ssh='lab'\nssh_worker='.cargo/bin/un-fleet'").replace("enabled = true", "enabled = false"),
	)
	.unwrap();
	run(&t, &["check"], 1);
}

#[test]
fn doctor_checks_attributes_and_worktree_before_sync() {
	let t = fixture(BASE);
	assert!(run(&t, &["doctor"], 1).contains("skipped=1"));
	fs::write(t.path().join("fleet.toml"), format!("{BASE}require_lf=true\n")).unwrap();
	let p = t.path().join("repos/one");
	fs::write(p.join(".gitattributes"), "*.toml text eol=crlf\n").unwrap();
	assert!(run(&t, &["doctor"], 1).contains("LF issue"));
	assert!(run(&t, &["sync", "--apply"], 1).contains("blocked"));
	assert!(!p.join("style.txt").exists());
	fs::write(p.join(".gitattributes"), "*.toml text eol=lf\n").unwrap();
	git(&p, &["add", ".gitattributes", "version.toml"]);
	git(&p, &["commit", "-m", "lf"]);
	fs::write(p.join("version.toml"), OLD.replacen('\n', "\r\n", 1)).unwrap();
	assert!(run(&t, &["doctor"], 1).contains("w/mixed"));
	fs::write(p.join("version.toml"), OLD).unwrap();
	run(&t, &["doctor"], 0);
	run(&t, &["sync", "--apply"], 0);
}

#[test]
fn doctor_reads_future_pin_without_installing() {
	let t = fixture(&format!(
		"{}rust_targets=[]\n",
		BASE.replace("version.toml", "rust-toolchain.toml")
			.replace("tool.channel", "toolchain.channel")
	));
	let home = t.path().join("rustup");
	let path = t.path().join("repos/one/rust-toolchain.toml");
	let old = "[toolchain]\nchannel='stable'\n";
	fs::write(&path, old).unwrap();
	fs::write(t.path().join("rules/rust-toolchain.toml"), "[toolchain]\nchannel='1.999.99'\n").unwrap();
	for args in [&["doctor"][..], &["sync", "--apply"]] {
		let r = Command::new(env!("CARGO_BIN_EXE_un-fleet"))
			.current_dir(t.path())
			.env("RUSTUP_HOME", &home)
			.env("RUSTUP_DIST_SERVER", "http://127.0.0.1:1")
			.args(args)
			.output()
			.unwrap();
		assert_eq!(r.status.code(), Some(1), "{r:?}");
		assert!(String::from_utf8_lossy(&r.stdout).contains("rust 1.999.99 unavailable"));
		assert_eq!(fs::read_to_string(&path).unwrap(), old);
		assert!(!home.join("toolchains").exists());
	}
}
