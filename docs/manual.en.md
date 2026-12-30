# Using un-fleet

1. Copy the [example directory](../examples/basic/fleet.toml) outside the source tree. Supply a Git checkout with an initial commit in repos/alpha and set the expected branch.
2. Run `un-fleet status` from the copy. Preview the same plan with `un-fleet sync`.
3. Set enabled = true for approved projects only. With clean checkouts, run `un-fleet sync --apply`, then `un-fleet check`. Review changes including untracked files.

Example with no tool.toml

```text
[alpha] audit only
  create tool.toml
ok=0 drift=1 skipped=0 failed=0
```

CLI options and the inventory format may change. Read the changelog before upgrading and run `status` first after an upgrade.

## Commands

|Command|Effect|
|---|---|
|`doctor`|Check the proposed Rust pin and current line endings where configured|
|`status`|Compare text even on a dirty checkout|
|`sync`|Preview changes and check Git eligibility for enabled projects with drift|
|`sync --apply`|Recheck, write and verify the selected files|
|`check`|Run configured commands on the specified branch without syncing|

The default inventory is `fleet.toml` in the current directory. Override it with `-c path/to/fleet.toml`. With only audit projects, all checks are skipped. Plans list file and key names without values. Command output and parse diagnostics may include private content.

## Preflight (0.2.0)

Try this on a copy of your inventory. Rust checks require `rustup` on the checkout host’s PATH, including in non-interactive SSH sessions. `ssh_worker` locates only the CLI. Version 0.1.0 rejects these keys. Add either or both lines to the relevant `[[projects]]` entry.

```toml
rust_targets = ["wasm32-wasip1"]
require_lf = true
```

- `un-fleet doctor` includes audit-only projects and skips entries with both checks disabled. On enabled projects, `sync` and `sync --apply` also run the checks. Unmet requirements block writes to that checkout and processing continues. Exit codes are 0 for success, 1 for unmet requirements or skips, and 2 for errors. `status` and `check` remain independent.
- Even `rust_targets = []` checks the host and the proposed rust-toolchain.toml components and targets against installed rustup components. List extra targets in the array. Excluding the pin with `--file` selects the current pin. No installation is attempted. Use `check` separately to test runners, linkers and builds.
- `require_lf` checks current Git attributes for explicit `eol=lf` and requires LF or no line breaks in both the index and checkout for tracked .rs, .toml and Cargo.lock files. Untracked and planned new files are excluded. It never converts line endings.
- Over SSH, the same version runs checks on the checkout host. The only template sent by `doctor` is rust-toolchain.toml when selected for a Rust check.

## Add an SSH checkout

Install OpenSSH on the client and Git plus the same un-fleet version on the remote. Verify the host key and configure non-interactive authentication first. Keep usernames, ports and identities in OpenSSH configuration.

```toml
[[projects]]
name = "demo-linux"
ssh = "lab"
path = "projects/demo"
branch = "main"
enabled = false
```

```sh
ssh lab un-fleet --version
un-fleet status -p demo-linux
un-fleet sync -p demo-linux
```

- Check that un-fleet is on the non-interactive PATH. If needed, add `ssh_worker = ".cargo/bin/un-fleet"` to that project. Use a login-relative path ending in `/un-fleet` with ASCII letters, digits, dots, underscores and hyphens in directory names. This does not adjust PATH for checks. No daemon or remote inventory is required. Use `--ssh-config path/to/config` to supply a client configuration.
- Use a host alias beginning with an ASCII letter or digit. Remaining characters may also include dots, hyphens and underscores. Paths start at the SSH login directory, independent of the local root. Pre-clone the checkout. Avoid absolute paths, parent traversal, links and duplicate aliases for the same checkout.
- Even status sends complete selected templates. Keep secrets out. Check sends the selected commands to run as the remote user. Requests are limited to 16 MiB of JSON. Use trusted endpoints only. Never expose worker-v1 as a restricted shell.
- To enable writes set enabled to true, preview again, then run `un-fleet sync --apply -p demo-linux` and `un-fleet check -p demo-linux`. SSH errors exit 2 without automatic retry. After an interrupted apply, inspect status and remote Git changes before retrying.

`sync` never regenerates `Cargo.lock` automatically. If you explicitly list it as a whole-file rule, sync can replace it. Use `--locked` in Cargo commands run by `check` to prevent implicit lockfile updates.

## FAQ

- **Can I limit scope?** Use `-p alpha --file tool.toml`. Both flags repeat. Checks accept project filters only.
- **Are local settings preserved?** A key updates one existing TOML string. Its quotes may change. Comments, spacing and line endings outside that value stay intact. A missing key or wrong type fails. Missing files receive the full template. Omitting key synchronizes the entire text including line endings.
- **What if a project fails?** Other projects continue. Inspect status and Git changes before retrying. Writes already completed remain in place.

<details><summary>Inventory, exit codes and safety</summary>

Use schema 1. root and standards resolve relative to the inventory. Project paths use / under root. Each rule covers one UTF-8 file at the repository root. Use one rule per file. Keys are dot-separated names using ASCII letters, digits, underscores and hyphens.

Exit 0 means success, 1 drift or skipped work, 2 error. On the configured branch, check runs argument vectors sequentially until a failure, then continues with the next enabled checkout. Per-project checks replace shared checks. The sample only shows Git status. Configure real builds and tests as needed.

Writes are per file without a global rollback. Avoid concurrent edits. Existing untracked or ignored targets, links and unexpected branches block updates. Checks allow uncommitted changes after a sync. Review commands and checkout code before running checks.

</details>
