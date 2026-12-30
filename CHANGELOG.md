# 0.3.0

- Replace the remote worker and command execution with local filesystem access and native SFTP. Only the operator installs the CLI.
- Replace status, sync, doctor and check with audit, deliver and report. Schema 2 requires a reference version and new opt-in delivery permissions.
- Verify versioned copies independently of project settings. Report exact matches, custom settings, exceptions, differences and inspection errors in JSON.

- リモートワーカーとコマンド実行を廃止。ローカルと SFTP で調査し、手元だけに導入する。
- 操作を audit・deliver・report に変更。台帳は schema 2 で正本の版を指定し、配布許可を改めて設定する。
- 写しと製品側の設定を別々に照合する。完全一致、独自設定、例外、差分、調査エラーを JSON で確認できる。

```sh
cargo install un-fleet --version '=0.3.0' --locked
```

Keep the old inventory. Migrate a copy to schema 2 and start with `audit`. Delivery requires both `receive = true` and `--apply`. [English manual](https://github.com/usagi/un-fleet/blob/0.3.0/docs/manual.en.md)

旧台帳を残し、複製を schema 2 に移行して `audit` から始める。配布には `receive = true` と `--apply` の両方が必要。[日本語マニュアル](https://github.com/usagi/un-fleet/blob/0.3.0/docs/manual.ja.md)

# 0.2.0

Run `un-fleet doctor` before rolling a Rust version out to independent Git repositories. It checks each checkout locally or over SSH.

- Set `rust_targets = []` to check the proposed toolchain, components, host and declared targets. List extra targets such as `wasm32-wasip1` in the array.
- Set `require_lf = true` to verify Git attributes and actual line endings for tracked Rust, TOML and Cargo.lock files.
- Unmet requirements hold back sync for that checkout. Other projects continue. No automatic toolchain installation or line-ending repair.
- Exit codes are 0 for success, 1 for drift, skips or unmet prerequisites, and 2 for errors. Failed SSH workers now retain the last lines of diagnostic output.

## 変更点

複数のリポジトリで Rust の版を揃える前に、`un-fleet doctor` で各作業ツリーの準備状況を確認できる。SSH 先ではそのマシンの環境を調べる。

- `rust_targets = []` で同期予定のツールチェーン、コンポーネント、ホストと宣言済みターゲットを確認する。配列には追加のターゲットも指定できる。
- `require_lf = true` で Git が追跡する Rust・TOML・Cargo.lock の改行指定と実際の改行を確認する。
- 不足のある対象への同期を保留し、他の処理を続ける。自動インストールや改行変換は行わない。
- 終了コードは成功が 0、差分・スキップ・前提不足が 1、エラーが 2。SSH 先で処理が失敗したときに診断出力の末尾が欠ける問題も修正した。

## Upgrade / 更新

```sh
cargo install un-fleet --version 0.2.0 --locked
```

Existing inventories work unchanged. Pause scheduled syncs, upgrade workers and then the client to the same version, and run `doctor` after adding the new keys. Rust diagnostics require `rustup` on the non-interactive PATH. Keep build checks for runners, linkers and dependencies.

既存台帳はそのまま使える。定期同期を止め、SSH 先、手元の順に同じ版に更新してから、新項目を設定して `doctor` で確認する。Rust の診断には非対話環境の PATH に `rustup` が必要。ランナーやリンカー、依存関係は引き続きビルドで検査する。

[English](https://github.com/usagi/un-fleet/blob/0.2.0/docs/manual.en.md) · [日本語](https://github.com/usagi/un-fleet/blob/0.2.0/docs/manual.ja.md)

# 0.1.0

- Inspect independent Git checkouts with a TOML inventory. Preview and apply whole-file or single-key updates.
- Limit changes by project, file and branch. Run checks serially and report failures across repositories.
- Tested on Windows and Linux. Updates are per file. Review earlier changes after a failure.
- Manage local and SSH checkouts from the same inventory using OpenSSH and a matching remote CLI.

## 変更点

- TOML の台帳から複数の Git リポジトリを監査し、設定ファイル全体または文字列キーだけを同期できる。
- 反映対象をプロジェクト、ファイル、ブランチで制限できる。検査は順番に実行し、リポジトリごとの失敗を集計する。
- Windows と Linux で検証。反映はファイル単位のため、失敗時はそれまでの変更を確認する。
- 同じ台帳にローカルと SSH 先を登録し、接続先でも同じ版の CLI で同期と検査を実行できる。


## Install / 導入

```sh
cargo install un-fleet --version 0.1.0 --locked
```

SSH requires the same version at both ends. Use trusted inventories and hosts. Audit mode sends the selected templates. No automatic commits or pushes.

SSH を利用する場合は両側に同じ版を導入する。監査でも選択した雛形を送るため、信頼できる台帳と接続先を使う。コミット、push は自動化しない。

[English](https://github.com/usagi/un-fleet/blob/0.1.0/docs/manual.en.md) · [日本語](https://github.com/usagi/un-fleet/blob/0.1.0/docs/manual.ja.md) · [crates.io](https://crates.io/crates/un-fleet/0.1.0) · MIT
