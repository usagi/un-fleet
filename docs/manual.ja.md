# un-fleet の使い方

1. [例](../examples/basic/fleet.toml)のディレクトリを作業用にコピーする。repos/alpha に自分の 初回コミット済みの Git リポジトリを用意し、台帳のブランチ名を合わせる。
2. コピー先で `un-fleet status` を実行する。`un-fleet sync` でも書き込み前の計画を確認できる。
3. 変更を許可する項目だけ enabled = true にする。作業ツリーがクリーンな状態で `un-fleet sync --apply`、続いて `un-fleet check` を実行し、未追跡の新規ファイルも含めて内容を確認する。

tool.toml がない場合の表示例

```text
[alpha] audit only
  create tool.toml
ok=0 drift=1 skipped=0 failed=0
```

今後、コマンドのオプションや台帳の書式が変わる可能性がある。更新前に変更履歴を確認し、更新後はまず `status` で差分を確かめる。

## コマンド

|操作|動作|
|---|---|
|`doctor`|設定した対象で同期予定の Rust 環境と現在の改行を診断|
|`status`|台帳とファイルの差分を確認。作業中でも利用できる|
|`sync`|有効な対象に差分があれば Git の状態も検査。書き込みはしない|
|`sync --apply`|直前に再検査し、変更後の内容を照合|
|`check`|指定ブランチで台帳の検査コマンドを実行。同期は行わない|

台帳はカレントディレクトリの `fleet.toml`。別の場所なら `-c path/to/fleet.toml` で指定する。全件が監査専用の場合、check は保留になる。同期予定の一覧にはファイル名とキー名を表示し、設定値は表示しない。検査コマンドや構文エラーの出力には作業内容が含まれ得る。

## 同期前の診断（0.2.0）

台帳のコピーで試す。Rust の診断には、非対話 SSH でも接続先の PATH に `rustup` が必要。`ssh_worker` は CLI の場所だけを指定する。0.1.0 は新項目を受け付けない。対象の `[[projects]]` 内に必要な行だけを追加する。

```toml
rust_targets = ["wasm32-wasip1"]
require_lf = true
```

- `un-fleet doctor` は監査専用の対象も調べる。両項目が無効ならスキップする。有効なプロジェクトでは `sync` と `sync --apply` も同じ診断を行う。不足があればその対象の書き込みを保留し、次へ進む。終了コードは全件成功が 0、不足またはスキップが 1、実行エラーが 2。`status` と `check` は従来どおり独立している。
- `rust_targets = []` でもホストと同期後の `rust-toolchain.toml` にある components・targets を rustup の導入済み一覧と照合する。配列には追加ターゲットを書く。`--file` でこのファイルを外すと現行の指定を使う。自動導入はしない。実行ランナー、リンカー、ビルドの成否は別途 `check` で確かめる。
- `require_lf` は現在 Git が追跡する .rs、.toml、Cargo.lock の有効な属性に `eol=lf` があり、インデックスと作業ファイルが LF または改行なしであることを求める。未追跡や新規作成予定のファイルは対象外。改行は変換しない。
- SSH では同じ版の相手側で診断する。`doctor` が送るテンプレートは Rust 診断で選択された rust-toolchain.toml のみ。

## SSH 先を追加する

クライアントに OpenSSH、接続先に Git と同じ版の un-fleet を用意する。通常の SSH でホスト鍵を確認し、対話なしで認証できるようにする。ユーザー、ポート、鍵は OpenSSH の設定で管理する。台帳には次の例のように接続先の別名だけを書く。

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

- 版の確認に失敗したら、非対話 SSH の PATH で un-fleet を実行できるかを確かめる。PATH 外なら projects の同じ項目に `ssh_worker = ".cargo/bin/un-fleet"` を追加できる。ログイン先からの相対パスで、半角英数字・ドット・下線・ハイフンのディレクトリ名と末尾の `/un-fleet` を指定する。検査コマンドの PATH は変わらない。常駐プロセスやリモートの台帳は不要。必要なら `--ssh-config path/to/config` で OpenSSH の設定ファイルを指定できる。
- ssh は半角英数字で始まり、以降は半角英数字とドット、ハイフン、下線のみ。path は SSH 開始ディレクトリからの相対パス。ローカル用の root は適用されない。絶対パス、親参照、リンクは使わない。対象の clone はあらかじめ用意し、同じ場所を複数の別名で登録しない。
- 監査でも選択した雛形の全文が送られる。秘密を含めない。check では対象の検査コマンドが相手のユーザー権限で動く。要求は JSON で最大 16 MiB。信頼する端末間だけで使い、worker-v1 を制限シェルとして公開しない。
- 反映する場合は enabled を true にし、再度 sync を確認してから `un-fleet sync --apply -p demo-linux`、`un-fleet check -p demo-linux` の順で実行する。接続失敗時は終了コード 2。自動再送しない。反映中に切断したら再接続後に status と相手側の git status を確認する。

`sync` は `Cargo.lock` を自動再生成しない。台帳でファイル自体を同期対象に指定した場合は全文置換の対象になる。`check` で実行する Cargo コマンドが暗黙に更新するのを防ぐには `--locked` を指定する。

## よくある質問

- **一部だけ試せる？** `-p alpha --file tool.toml` で絞れる。どちらも複数指定可。check はプロジェクト単位。
- **独自設定は残る？** key を指定した既存ファイルは対象の文字列だけを更新する。引用符が変わることはあるが、値の外側のコメント、空白、改行はそのまま残る。キーの欠落や型違いは停止。ファイル自体がない場合は雛形をコピーする。key 省略時は改行を含め全文を同期する。
- **途中で失敗したら？** 他のリポジトリの処理は継続する。反映済みの変更は残る。status と Git の差分を確認し、必要な変更を整理してから再実行する。

<details><summary>台帳・終了コード・安全上の注意</summary>

schema は 1。root と standards は台帳の位置を基準に解決。path は root 配下の相対パスで区切りは /。files の name は各リポジトリ直下の UTF-8 ファイル名。1ファイルにつき1規則。key は英数字、ハイフン、下線の識別子をドットで連結する。

終了コードは 0 が成功、1 が差分または保留、2 がエラー。check は有効な指定ブランチで checks の引数列を順次実行し、最初の失敗で次のプロジェクトへ進む。プロジェクト側の checks は共通設定を置換する。例の検査は Git 状態の表示のみ。必要なビルドや試験を設定する。

反映はファイル単位で、全体のロールバックはない。同時編集を避ける。未追跡・無視対象の既存ファイル、リンクや別ブランチへの変更は拒否する。check は同期後の未コミット状態でも実行できる。検査対象のコードとコマンドを事前に確認する。

</details>
