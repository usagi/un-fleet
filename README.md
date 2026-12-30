# un-fleet

**Compare project settings. Deliver a reference copy. Leave adoption to the project owner.**

**正本との差を調べ、写しを届ける。取り込みはプロジェクトの担当者が判断する。**

[日本語マニュアル](docs/manual.ja.md) · [English manual](docs/manual.en.md) · [Example](examples/basic/fleet.toml)

## 0.3.0 · Local files and SFTP / ローカルと SFTP

```sh
cargo install un-fleet --version '=0.3.0' --locked
```

Build from this checkout with `cargo build --locked` or install locally with `cargo install --path . --locked`. Only the operator needs the CLI. Remote hosts need an SSH server offering SFTP. No remote worker, shell command, Git repository or Rust installation is required there.

このソースを `cargo build --locked` でビルドするか、手元で `cargo install --path . --locked` を実行する。接続先は既存の SFTP サービスだけでよい。対象の設定ファイル、Git の状態、ツールチェーンには手を加えない。

```sh
un-fleet audit
un-fleet deliver -p alpha
un-fleet deliver -p alpha --apply
un-fleet report --json
```

The example expects a directory called `repos/alpha` next to the inventory. Only the third command writes. It creates a copy under `.local/fleet/<manifest-sha256>/` when the inventory also grants `receive = true`. Exclude that directory from version control and packaging first. The hash identifies content, not authorship. Use trusted inventories, standards, directories and servers.

例では台帳の隣に `repos/alpha` を用意する。書き込むのは3番目の操作だけ。台帳で `receive = true` を指定した対象の `.local/fleet/<マニフェストのSHA256>/` に写しを置く。事前に Git と梱包対象から除外する。ハッシュは内容の識別に使う。台帳、正本、対象ディレクトリ、接続先は信頼できるものを使う。

## From 0.2 / 旧版からの移行

Schema 2 is a deliberate break. Start with a copy, retain file rules, add a version, remove execution settings and leave delivery disabled until reviewed. `audit` compares current files. `deliver` never merges them. The owner reviews the copies, updates the project and runs its own tests. `report` reads the project again. A verified delivery can still show drift.

台帳は schema 2 に変わる。旧台帳のコピーから実行設定を除き、版を指定し、配布許可は一度すべて外す。配布済みでも正本と異なる場合がある。担当者が差分を確認し、必要な設定を統合して試験した後、`report` で再調査する。動作確認や担当者の承認は、設定の一致とは別に管理する。

## Development / 開発

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

[MIT](LICENSE)
