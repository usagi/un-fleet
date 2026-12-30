# un-fleet の使い方

1. [台帳と正本の例](../examples/basic/)を作業用にコピーし、その中に空の `repos/alpha` を作る。以下はそのコピーで実行する。
2. `un-fleet audit` で差分を確認し、`un-fleet deliver -p alpha` で配布を予行する。初回はファイルがないため、どちらも終了コード 1 になる。
3. `un-fleet deliver -p alpha --apply` で写しを作る。担当者が写しを確認し、自分で設定を取り込んだ後に `un-fleet report` を実行する。

配布直後に再調査すると、未反映を次のように確認できる。

```text
[alpha] settings=Drift delivery=Verified
ok=0 attention=1 error=0
```

## よくある質問

- **製品側の設定は変わる？** 変わらない。配布先は対象直下の `.local/fleet/<SHA256>/files/`。既存ファイルは上書きしない。担当者は製品固有の設定を残して必要な差分を取り込み、整形・ビルド・試験を行う。
- **手元と接続先の版を揃える？** 接続先に un-fleet は不要。SSH の SFTP サブシステムを使う。シェル、Git、Cargo は呼び出さない。
- **配布が途中で止まったら？** `audit` で確認する。完了印がなく、既存の写しがすべて一致する場合は再実行で不足分を補える。部分書き込みや内容の衝突は自動修復しない。現状を保全して担当者と調べる。

<details><summary>台帳と旧版からの移行</summary>

`-c path/to/fleet.toml` で台帳を指定する。既定は現在のディレクトリの fleet.toml。`-p NAME` は複数指定できる。

旧版と別の台帳を作り、`schema = 2` と正本の版を表す文字列 `version` を指定する。台帳基準の `root`、`standards` と `[[files]]` の name、任意の key を引き継ぐ。正本は直下の UTF-8 ファイルを1～64件、各1 MiB 以下。key はドット区切りの単純な TOML 文字列キー。比較にだけ使い、写しにはファイル全体が含まれる。秘密を含めない。

`[[projects]]` には name と root からの相対 path を書く。区切りは /。旧 enabled、branch、checks、ssh、ssh_worker、require_lf、rust_targets は削除する。配布先だけ明示的に `receive = true` とする。省略時は調査専用。任意で `exceptions = { "tool.toml" = "組み込み機向けに版を固定" }` のように理由を登録する。対象名の誤り、重複、旧台帳は処理開始前に拒否する。

</details>

<details><summary>SFTP の接続設定</summary>

例の末尾に次の項目を追加し、実際の接続情報に直す。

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

接続先の path は SFTP 開始ディレクトリ基準。鍵と既知ホスト一覧は手元の台帳基準で、~/ は手元のホームを表す。信頼できる経路で照合済みのホスト鍵を使う。address（標準外ポートなら [address]:port）で照合する。鍵が未知・不一致なら停止する。直接接続とパスフレーズなしの Ed25519 鍵を想定する。OpenSSH 設定の自動継承、踏み台、パスワード、鍵の自動登録はない。既存の鍵の保護は弱めない。

</details>

<details><summary>判定・JSON・書き込み範囲</summary>

`audit` はファイル別、`report` は製品別に再調査する。`--json` はどちらも同じ詳細を出す。出力 schema 1 の projects には host、alignment、delivery、receive、files、必要なら error が入る。正本・実ファイルの SHA256 と例外理由は出力する。ファイル本文は含めない。台帳、報告、エラーは内部で扱う。

- exact はバイト一致。custom は指定キーが一致し、他の部分に差がある。コメント・改行だけでも該当する。
- drift は欠落または不一致。登録された差だけなら exception。invalid は TOML 不正・キー欠落・型違い。unknown は未確認。調査エラーを一致と扱わない。
- absent は今回の版の写しなし。incomplete は完了印なし。delivered は今回作成、verified は既存の写しを照合済み。配布済みでも担当者の試験結果は推定しない。
- 調査は正常 0、drift・invalid・incomplete は 1。配布は完了または既に検証済みなら 0、予行で作成が必要または配布無効なら 1。いずれも処理エラーは 2 を優先し、他の対象は続ける。台帳不正時は標準エラーで終了する。

版とファイル名・比較キー・内容ハッシュを含む manifest.json の SHA256 が配布ディレクトリ名になる。各ファイルを排他的に新規作成し、読み戻して最後に manifest.json を置く。古い版は残す。配布前に .local を Git・梱包の対象外にする。信頼するディレクトリだけを使い、リンク、同時配布、処理中のパス差し替えを避ける。トランザクションや電子署名の機能はない。

</details>
