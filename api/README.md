# MornDeckApp の API

MornDeck (`backend/`) が出し、MornDeckApp (`app/`) が使う HTTP の API です。型は [types.ts](types.ts)。

## つなぎ方

- Tailscale 経由の土台の URL は `https://<マシン名>.<network>.ts.net/mdeck` (利用者が入れるもの)。その後ろに下の表のパスを付ける。
- Tailscale の身元で通すリクエストには必ず `X-MornDeck-App: 1` を付ける。`Origin` の付いたリクエストは断るので、Electron では画面 (renderer) からでなく main プロセスから呼ぶ。
- 本人の確認は Tailscale に任せる。`tailscale serve` の付ける身元が MornDeck のマシンの持ち主と同じなら通る。アプリは何も送らない。
- 通らないときは 403 で、`error.code` が理由: `app_only` (ヘッダーが無い・Origin がある)、`no_identity` (タグ付きの端末など)、`not_owner` (別のアカウント)、`funnel` (インターネットに公開されている)、`wrong_host` (名前が違う)。
- 最初に `GET /api/info` を呼ぶ。`name` が `MornDeck` なら相手は合っている。`api` は、前のアプリが使えなくなる変え方をしたときに上がる番号 (今は 1)。
- LAN 接続と iPhone 版は `Authorization: Bearer <トークン>` を使う。

LAN では同じサブネットの HTTPS 8766 番ポートに接続し、QR または専用リンクで取得した SHA-256 とサーバー証明書のハッシュを照合してからトークンを送る。Tailscale の身元ヘッダーは使わない。

## 一覧

| メソッドとパス | 中身 |
| --- | --- |
| `GET /api/info` | `name`・`version`・`api` |
| `GET /api/tabs` | `list_tabs` に、各タブの最後の発言 `last` を足したもの |
| `GET /api/chat?tab=<id>` | 今の状態・質問・選択肢と `messages`。`get_answer` を呼ぶのでタブは既読になる |
| `POST /api/send` `{tab, text, follow_up?}` | `send` (待たない)。作業中の追加入力は `follow_up: true`。選択肢が出ていれば断る |
| `POST /api/choose` `{tab, n, label?, question?}` | `choose` (待たない)。`label` と `question` は記録に使う |
| `POST /api/interrupt` `{tab}` | Esc を送る。任意のキーを送る口は開けない |
| `POST /api/answer` `{tab, text, question?}` | 選択肢に自由記述で答える。`press_keys` で文字、続けて Enter。1 行だけ |
| `GET /api/folders` | 新しいタブのフォルダの候補 (開いているタブのフォルダを新しい順) と `home` |
| `POST /api/open` `{cwd, agent, name?, auto_yes?}` | `open_tab` (待たない)。`agent` は `claude`・`codex`・`copilot`・`shell`。`cwd` は絶対パスか `~/` で始まる、あるフォルダ。`owner` は `morndeck-app`、`auto_yes` は既定で `true` |
| `POST /api/close` `{tab, confirm?}` | `close_tab`。`owner` が `morndeck-app` でも空でもないタブ (ほかの bot のもの) は、`confirm` にタブの名前か id が無いと 409 |
| `POST /api/settings` `{action, ...}` | Webhook の一覧・追加・変更・テスト・削除。Webhook の URL はホストまでを返す |
| `POST /api/update` `{tab, name, owner, auto_yes, confirm?}` | タブ設定を更新する。別の owner の場合は元の名前か ID を confirm に指定する |
| `GET /api/events` | `subscribe` を 1 行 1 JSON で流す。20 秒おきに空行 |

失敗はソケット API と同じ `{"ok": false, "error": {code, message}}`。HTTP の状態は `busy`・`tab_waiting` などが 409、タブが無いと 404、サーバーが止まっていると 503。

端末に出力があったときは `{"event":"output","tabs":["…"]}` が届きます。開いているタブが含まれていればチャットを読み直します。シェルの出力は `kind: "shell"` のメッセージとしてプレーンテキストで表示します。
