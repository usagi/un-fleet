# un-fleet

**One toolchain update, many independent repositories.** Preview the affected checkouts, update one TOML key, then run each project's checks. Each repository keeps its own configuration and Git history.

**複数のリポジトリで、Rust の版だけをまとめて更新する。** たとえば Windows 用のターゲットやプロジェクトごとの追加コンポーネントはそのままに、`toolchain.channel` だけを同期できる。任意の UTF-8 設定ファイルを丸ごと揃えることもできる。

[日本語マニュアル](docs/manual.ja.md) · [English manual](docs/manual.en.md) · [Example](examples/basic/fleet.toml)

**New in 0.2.0** · Run `un-fleet doctor` before updating. See which checkouts lack a Rust target or have unexpected line endings.

**0.2.0 の新機能** · 更新前に `un-fleet doctor` を実行すると、Rust のターゲット不足や改行の問題がある作業ツリーを特定できる。

## Install / インストール

```sh
cargo install un-fleet --locked
```

For remote use, install the same version on each machine. If the SSH login PATH omits Cargo's bin directory, add `ssh_worker = ".cargo/bin/un-fleet"` to the remote project.

SSH 先にも同じ版を導入する。非対話 SSH で Cargo のインストール先に PATH が通らない場合は、対象プロジェクトに `ssh_worker = ".cargo/bin/un-fleet"` を指定できる。

## Try it locally / 手元で試す

Git and Rust 1.100.1 or later are required for installation from source. From the source root, use a fresh example directory. The sample works with a local, disposable Git repository.

Git と Rust 1.100.1 以降を使う。取得したソースのルートから、初回のみ以下を実行する。例では専用の空リポジトリを作り、ローカルに空コミットを1件作成する。

```sh
cargo install --path . --locked
cd examples/basic
git init -b main repos/alpha
git -C repos/alpha -c user.name=Example -c user.email=example@example.invalid -c commit.gpgSign=false commit --allow-empty -m initial
un-fleet status
```

```text
[alpha] audit only
  create tool.toml
ok=0 drift=1 skipped=0 failed=0
```

Exit 1 is expected here. Open `fleet.toml`, review the check command and set `enabled = true` for alpha. Preview, apply, verify and inspect the new file.

初回は差分があるため終了コードは 1。例の `fleet.toml` の検査コマンドを確認し、alpha の `enabled = true` に変更する。次のコマンドは一つずつ実行する。プレビューも差分があれば 1 を返す。

```sh
un-fleet sync
un-fleet sync --apply
un-fleet status
un-fleet check
git -C repos/alpha status --short
```

## Rust example / Rust での利用例

```toml
schema = 1
root = "repos"
standards = "standards"
checks = [["cargo", "fmt", "--all", "--", "--check"], ["cargo", "check", "--locked"]]

[[files]]
name = "rust-toolchain.toml"
key = "toolchain.channel"

[[projects]]
name = "demo"
path = "demo"
branch = "main"
enabled = false
```

Put the desired file at `standards/rust-toolchain.toml` next to the inventory. Use `un-fleet sync -p demo --file rust-toolchain.toml` to limit scope. An absent file receives the complete template. A missing key in an existing file is an error.

台帳と同じディレクトリに `standards/rust-toolchain.toml` を用意する。`-p` で対象、`--file` でファイルを選べる。ファイルがない場合は雛形全体を作成する。既存ファイルに指定キーがない場合はエラーになる。

### What changes? / 変更される範囲

With `key`, only the selected string value in an existing TOML file is replaced. Its quotes may change. Comments, spacing and line endings outside that value stay intact. Sync never regenerates `Cargo.lock` automatically. Use `--locked` in Cargo checks to prevent implicit lockfile updates.

`key` を指定すると、既存の TOML では対象の文字列だけを書き換える。引用符は変わることがあるが、値の外側のコメント、空白、改行は保持する。同期時に `Cargo.lock` を自動再生成することはない。検査で Cargo による暗黙の更新も防ぐには `--locked` を指定する。

## Preflight / 同期前の診断

Add `rust_targets = ["wasm32-wasip1"]` or `require_lf = true` under a project, then run `un-fleet doctor`. Enabled projects also run these checks before sync. No toolchain installation or line-ending repair is attempted.

各プロジェクトに `rust_targets = []` を追加すると同期予定の Rust 環境を、`require_lf = true` で Git の改行指定と実際の改行を診断する。`un-fleet doctor` で先に確認できる。不足があるプロジェクトは同期を保留する。0.1.0 用の台帳には新項目を追加しないこと。

## SSH / リモートの作業ツリー

Install the same version on both hosts. Add an OpenSSH host alias to a project. Its path starts at the remote login directory. Keep the inventory and standards on the client. Verify the host key and non-interactive PATH first.

両側に同じ版を導入し、既存の台帳に次の項目を追加する。SSH の接続先は OpenSSH の別名で指定する。リモートのパスはログイン直後のディレクトリを基準にする。監査でも対象の雛形を送るため、信頼できる接続先だけを指定する。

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

See the manuals before enabling remote changes. 反映前にマニュアルの SSH の項目を確認する。

## Trust and recovery / 実行前の注意

Only use trusted inventories, checkouts and tools. Checks execute commands as you. Sync requires a clean branch and writes per file. A failure can leave earlier updates in place. Review Git status, including new files. The CLI does not stage, commit or push.

信頼できる台帳・リポジトリ・ツールを使う。検査コマンドは利用者の権限で動く。同期には指定ブランチのクリーンな作業ツリーが必要。反映はファイル単位で、失敗前の変更は残る。新規ファイルも含めて Git の状態を確認する。CLI はステージ、コミット、push を行わない。

## Development / 開発

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Optional SSH test on Linux with Python 3.10+ and OpenSSH server installed. Run as a regular user. The test starts a temporary loopback-only server with disposable keys.

Linux では一般ユーザーで次の実 SSH 試験も実行できる。専用の一時鍵とループバックのみの一時サーバーを使う。

```sh
cargo build --locked
python3 tests/ssh_loopback.py target/debug/un-fleet
```

[MIT](LICENSE)
