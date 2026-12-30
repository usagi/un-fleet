# Using un-fleet

1. Copy the [inventory and standards](../examples/basic/) to a scratch directory. Create an empty `repos/alpha` inside it and work from the copy.
2. Run `un-fleet audit`, then `un-fleet deliver -p alpha` to preview. Both initially exit 1 because a file is missing and a copy is planned.
3. Run `un-fleet deliver -p alpha --apply`. Have the owner review and integrate the copy, then run `un-fleet report`.

A report immediately after delivery shows the pending adoption.

```text
[alpha] settings=Drift delivery=Verified
ok=0 attention=1 error=0
```

## FAQ

- **Will the working settings change?** No. Copies go under `.local/fleet/<SHA256>/files/` inside each project. Existing files are never overwritten. The owner merges changes, preserves local settings and runs formatting, builds and tests.
- **Do I need the same version on both hosts?** Install only on the operator's machine. The remote needs an SSH server with SFTP. No shell, Git or Cargo command is invoked.
- **What if delivery stops?** Run `audit`. Retry can fill missing files when there is no manifest and all existing copies match. Preserve partial or conflicting files for review with the owner. They are never repaired automatically.

<details><summary>Inventory and migration</summary>

Use `-c path/to/fleet.toml` to override fleet.toml in the current directory. Repeat `-p NAME` to select projects.

Make a separate inventory. Set `schema = 2` and a string `version` for the standards. Keep inventory-relative `root` and `standards`, plus the name and optional key in each `[[files]]` rule. Use 1–64 top-level UTF-8 standards of up to 1 MiB each. A key is a simple dotted TOML path selecting a string for comparison. The entire file is delivered. Exclude secrets.

Each `[[projects]]` needs a name and a slash-separated path under root. Remove enabled, branch, checks, ssh, ssh_worker, require_lf and rust_targets. Set `receive = true` only for approved recipients. Omission means audit only. Optional `exceptions = { "tool.toml" = "Pinned for embedded target" }` records a reason. Unknown project filters, duplicate names and old inventories fail before processing begins.

</details>

<details><summary>SFTP connection</summary>

Append this to the example and substitute the real connection details.

```toml
[hosts.lab]
address = "lab.example.org"
user = "developer"
port = 22
identity = "~/.ssh/id_ed25519"
known_hosts = "~/.ssh/known_hosts"

[[projects]]
name = "beta"
host = "lab"
path = "projects/beta"
receive = false
```

The path is relative to the starting SFTP directory. The local identity and known_hosts paths are relative to the inventory. ~/ means the local home. Use independently verified host keys matching address or [address]:port for nonstandard ports. Unknown or changed keys fail. Use a direct connection and a suitable unencrypted Ed25519 identity. OpenSSH config, jump hosts, passwords and automatic host key enrollment are unsupported. Keep existing key protections intact.

</details>

<details><summary>Results, JSON and write scope</summary>

`audit` shows individual files. `report` summarizes projects. Both read current state. `--json` gives the same detail for either command. Output schema 1 includes host, alignment, delivery, receive, files and optional error per project. Reports include SHA256 hashes and exception reasons but omit file bodies. Treat inventories, reports and errors as internal data.

- exact means identical bytes. custom means the selected string matches but the bytes differ, even if only in comments or line endings.
- drift means missing or different. exception means only declared differences remain. invalid indicates an invalid TOML document, missing key or wrong type. unknown indicates incomplete inspection.
- absent means no copy for this manifest. incomplete means no completion marker. delivered indicates a new copy and verified indicates a checked existing copy. Neither confirms testing or approval.
- Audit and report exit 0 normally or 1 for drift, invalid or incomplete. Delivery exits 0 for successful or verified copies and 1 for planned changes or disabled recipients. Errors take precedence with 2. Other projects continue after individual errors. Invalid inventories exit with diagnostics on stderr.

The directory name is the SHA256 of manifest.json, which includes the reference version, filenames, comparison keys and content hashes. The tool creates files exclusively, reads them back, then writes the manifest last. Older copies remain. Exclude .local from Git and packaging before delivery. Use trusted directories, avoid links and concurrent delivery, and keep paths stable during inspection. Copies are neither signed nor transactional.

</details>
