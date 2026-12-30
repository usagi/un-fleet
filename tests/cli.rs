use serde_json::Value;
use std::{fs, path::Path, process::Command};
use tempfile::TempDir;
const BASE: &str = include_str!("../examples/basic/fleet.toml");
const TOOL: &str = include_str!("../examples/basic/standards/tool.toml");
const CUSTOM: &str = "[build]\nchannel='demo-2' # private\nextra = 32\n";

fn fixture(cfg: &str) -> TempDir {
	let t = tempfile::tempdir().unwrap();
	let root = t.path();
	fs::write(root.join("fleet.toml"), cfg).unwrap();
	fs::create_dir(root.join("standards")).unwrap();
	fs::write(root.join("standards/tool.toml"), TOOL).unwrap();
	fs::create_dir_all(root.join("repos/alpha")).unwrap();
	t
}
fn invoke(t: &TempDir, args: &[&str], code: i32) -> String {
	let out = Command::new(env!("CARGO_BIN_EXE_un-fleet"))
		.env("PATH", t.path().join("no-programs"))
		.current_dir(t.path())
		.args(args)
		.output()
		.unwrap();
	assert_eq!(out.status.code(), Some(code), "{out:?}");
	String::from_utf8(out.stdout).unwrap()
}
fn json(t: &TempDir, action: &str, code: i32) -> Value {
	let mut args = vec!["--json"];
	args.extend(action.split_whitespace());
	let output = invoke(t, &args, code);
	assert!(!output.contains("private"));
	serde_json::from_str(&output).unwrap()
}
fn copy_path(t: &TempDir, j: &Value) -> std::path::PathBuf {
	t.path()
		.join("repos/alpha/.local/fleet")
		.join(j["manifest_sha256"].as_str().unwrap())
}
fn write_tool(t: &TempDir, b: impl AsRef<[u8]>) {
	fs::write(t.path().join("repos/alpha/tool.toml"), b).unwrap()
}
fn apply(t: &TempDir) -> std::path::PathBuf {
	copy_path(t, &json(t, "deliver --apply", 0))
}

#[test]
fn read_only_and_preview_do_not_create_directories() {
	let t = fixture(BASE);
	for a in ["audit", "report", "deliver"] {
		let r = json(&t, a, 1);
		assert_eq!(r["projects"][0]["files"]["tool.toml"]["state"], "missing");
		assert_eq!(r["projects"][0]["delivery"], "absent");
	}
	assert!(!t.path().join("repos/alpha/.local").exists());
}
#[test]
fn delivery_is_not_adoption() {
	let t = fixture(BASE);
	let old = "[build]\nchannel='v1' # private\n";
	write_tool(&t, old);
	let dir = apply(&t);
	assert_eq!(fs::read_to_string(dir.join("files/tool.toml")).unwrap(), TOOL);
	let m = fs::read_to_string(dir.join("manifest.json")).unwrap();
	assert!(!m.contains("private") && !m.contains("alpha"));
	assert_eq!(fs::read_to_string(t.path().join("repos/alpha/tool.toml")).unwrap(), old);
	let r = json(&t, "deliver --apply", 0);
	assert_eq!(r["projects"][0]["delivery"], "verified");
	assert_eq!(json(&t, "audit", 1)["projects"][0]["alignment"], "drift");
	write_tool(&t, CUSTOM);
	assert_eq!(json(&t, "report", 0)["projects"][0]["alignment"], "custom");
	write_tool(&t, TOOL);
	assert_eq!(json(&t, "report", 0)["projects"][0]["alignment"], "exact");
}
#[test]
fn disabled_never_receives() {
	let t = fixture(&BASE.replace("receive = true", ""));
	let j = json(&t, "deliver --apply", 1);
	assert_eq!(j["projects"][0]["receive"], false);
	assert!(!t.path().join("repos/alpha/.local").exists());
}
#[test]
fn explicit_exception_does_not_mask_invalid_toml() {
	let t = fixture(&format!("{BASE}\nexceptions={{'tool.toml'='platform-specific'}}"));
	assert_eq!(json(&t, "report", 0)["projects"][0]["alignment"], "exception");
	for invalid in ["[bad", "[build]\nchannel=42", "[build]\nx=1"] {
		write_tool(&t, invalid);
		assert_eq!(json(&t, "report", 1)["projects"][0]["alignment"], "invalid");
	}
}
#[test]
fn filenames_and_versions_cannot_redirect_delivery() {
	for name in ["../tool.toml", "X:foo", "NUl.txt", ".GIT", ".local", "..", "aux ", "a/b", "a\\\\b"] {
		let t = fixture(&BASE.replace("tool.toml", name));
		invoke(&t, &["deliver", "--apply"], 2);
	}
	for path in ["../alpha", "/.git", "a/../../b", "alpha/.local", "alpha//sub", "C:/Windows"] {
		let t = fixture(&BASE.replace("path = \"alpha\"", &format!("path = '{path}'")));
		invoke(&t, &["deliver", "--apply"], 2);
	}
	let t = fixture(&BASE.replace("demo-2", "../../outside"));
	assert_eq!(apply(&t).file_name().unwrap().len(), 64);
}
#[test]
fn old_schema_and_execution_options_fail_closed() {
	for cfg in [
		BASE.replace("schema = 2", "schema = 1"),
		format!("{BASE}\nchecks=[['echo']]"),
		format!("{BASE}\nenabled=true"),
		format!("{BASE}\nssh_worker='tool'"),
	] {
		let t = fixture(&cfg);
		invoke(&t, &["deliver", "--apply"], 2);
		assert!(!t.path().join("repos/alpha/.local").exists());
	}
	let t = fixture(BASE);
	for cmd in ["sync", "worker-v1", "check", "doctor", "status"] {
		invoke(&t, &[cmd], 2);
	}
}
#[test]
fn refuse_duplicate_or_unknown_targets_before_writing() {
	for extra in [
		"[[projects]]\nname='other'\npath='ALPHA'",
		"[[projects]]\nname='alpha'\npath='other'",
		"[[files]]\nname='TOOL.toml'",
		"host='unknown'",
		"exceptions={'typo'='reason'}",
	] {
		let t = fixture(&format!("{BASE}\n{extra}"));
		invoke(&t, &["deliver", "--apply"], 2);
		assert!(!t.path().join("repos/alpha/.local").exists());
	}
}
#[test]
fn unavailable_project_does_not_mask_other_results() {
	let t = fixture(&format!("{BASE}\n[[projects]]\nname='beta'\npath='missing'"));
	let r = json(&t, "deliver --apply", 2);
	assert_eq!(r["summary"]["error"], 1);
	assert_eq!(r["summary"]["ok"], 1);
	assert_eq!(r["projects"][1]["alignment"], "unknown");
	assert_eq!(json(&t, "deliver -p alpha", 0)["projects"].as_array().unwrap().len(), 1);
	invoke(&t, &["audit", "-p", "absent"], 2);
}
#[test]
fn altered_or_missing_published_files_are_not_repaired() {
	for target in ["files/tool.toml", "manifest.json"] {
		let t = fixture(BASE);
		let path = apply(&t).join(target);
		fs::write(&path, b"local").unwrap();
		json(&t, "deliver --apply", 2);
		assert_eq!(fs::read(path).unwrap(), b"local");
	}
	let t = fixture(BASE);
	let file = apply(&t).join("files/tool.toml");
	fs::remove_file(&file).unwrap();
	json(&t, "deliver --apply", 2);
	assert!(!file.exists());
}
#[test]
fn only_identical_incomplete_delivery_can_resume() {
	let t = fixture(BASE);
	let dir = apply(&t);
	fs::remove_file(dir.join("manifest.json")).unwrap();
	assert_eq!(json(&t, "audit", 1)["projects"][0]["delivery"], "incomplete");
	apply(&t);
	assert!(dir.join("manifest.json").exists());
	fs::remove_file(dir.join("manifest.json")).unwrap();
	fs::write(dir.join("files/tool.toml"), "conflict").unwrap();
	json(&t, "deliver --apply", 2);
	assert!(!dir.join("manifest.json").exists());
}
#[test]
fn version_and_content_both_determine_identity() {
	let t = fixture(BASE);
	let first = apply(&t);
	fs::write(t.path().join("fleet.toml"), BASE.replace("demo-2", "demo-3")).unwrap();
	let second = apply(&t);
	fs::write(t.path().join("standards/tool.toml"), CUSTOM).unwrap();
	let third = apply(&t);
	assert_ne!(first, second);
	assert_ne!(second, third);
	assert_eq!(fs::read_to_string(first.join("files/tool.toml")).unwrap(), TOOL);
}
#[test]
fn oversized_input_is_not_a_missing_file() {
	let t = fixture(BASE);
	write_tool(&t, vec![0; 1024 * 1024 + 1]);
	json(&t, "deliver --apply", 2);
	assert!(!t.path().join("repos/alpha/.local").exists());
}
#[test]
fn no_repository_or_external_binaries_required() {
	let t = fixture(BASE);
	assert!(!Path::new(&t.path().join("repos/alpha/.git")).exists());
	assert!(invoke(&t, &["deliver"], 1).contains("planned"));
	assert!(invoke(&t, &["deliver", "--apply"], 0).contains("Delivered"));
}
#[cfg(unix)]
#[test]
fn no_symlinks_in_delivery_path() {
	use std::os::unix::fs::symlink;
	for suffix in [".local", ".local/fleet", "tool.toml"] {
		let t = fixture(BASE);
		let link = t.path().join("repos/alpha").join(suffix);
		fs::create_dir_all(link.parent().unwrap()).unwrap();
		let dir = t.path().join("outside");
		fs::create_dir(&dir).unwrap();
		symlink(&dir, &link).unwrap();
		json(&t, "deliver --apply", 2);
		assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
	}
}
