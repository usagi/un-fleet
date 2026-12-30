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
