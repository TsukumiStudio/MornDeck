# MornDeck Web API

`backend/src/web.rs` が配信し、`app/web/` が使う HTTP API。型は [types.ts](types.ts)。API バージョンは 2。

## 接続

- `/mdeck/` を基準に、下の表のパスを連結する。ローカルのトップページも同じ API を使う。
- ページと同じオリジンから `X-MornDeck-Web: 1` を付けて呼ぶ。POST には一致する Origin と `Content-Type: application/json` が必要。CORS、Bearer 認証、別サイトからの操作は受け付けない。
- ローカルでは接続元の利用者を照合する。Tailscale Serve 経由では、専用の転送パス・ホスト名・アカウントが一致し、Funnel が無効であることを確認する。
- 403 の理由は `error.code` に入る。`wrong_origin`、`wrong_host`、`no_identity`、`not_owner`、`funnel` を区別する。

## 非同期の質問

- Codex の作業中に質問が届くと、タブの `question_at` に質問時刻（Unix 秒）が入る。次のユーザー発言か作業の終了で消える。`state` は `working` のまま。
- 会話の `messages` に `kind: "question"`（本文 `text`、返信候補 `suggestions`）と `kind: "notice"`（利用者への連絡）が入る。返信は通常の `/api/send` で、作業中は `follow_up: true` を付ける。`/api/choose` は端末の選択肢専用。

## 一覧

タブの `updated_at` は作成・入力の確定・エージェントの反応のうち最新の時刻（Unix 秒）。作業中もツールの実行や質問で進む。`last_used` と違い、回答や画面を読んでも変わらない。旧版から復元したタブでは最初の更新まで `null`。

`working_since` は今回 `working` になった時刻、または実行中のシェルコマンドの開始時刻（Unix 秒）。ツールの実行や追加入力では変わらない。作業中以外と開始時刻が不明なときは `null`。

| メソッドとパス | 中身 |
| --- | --- |
| `GET /api/info` | `name`・`version`・`api` |
| `GET /api/tabs` | `list_tabs` に、Web が記録した各タブの最後の発言 `last` と本体の `usage` を追加。ゲージ無効時は `usage: null`、未取得は `used: null`。使用量と経過は百分率、期間とリセット時刻は秒 |
| `GET /api/chat?tab=<id>` | 今の状態・質問・選択肢と `messages`。`get_answer` を呼ぶのでタブは既読になる |
| `POST /api/send` `{tab, text, follow_up?}` | `send` (待たない)。作業中の追加入力は `follow_up: true`。選択肢が出ていれば断る |
| `POST /api/choose` `{tab, n, label?, question?}` | `choose` (待たない)。`label` と `question` は記録に使う |
| `POST /api/interrupt` `{tab}` | 会話のタブへ Esc を送る |
| `POST /api/answer` `{tab, text, question?}` | 選択肢に自由記述で答える。`press_keys` で文字、続けて Enter。1 行だけ |
| `GET /api/folders` | 新しいタブのフォルダの候補 (開いているタブのフォルダを新しい順) と `home` |
| `POST /api/open` `{cwd, agent, name?, auto_yes?}` | `open_tab` (待たない)。`agent` は `claude`・`codex`・`copilot`・`shell`。`cwd` は絶対パスか `~/` で始まる、あるフォルダ。`owner` は `morndeck-app`、`auto_yes` は既定で `false` |
| `POST /api/close` `{tab, confirm?}` | `close_tab`。`owner` が `morndeck-app` でも空でもないタブ (ほかの bot のもの) は、`confirm` にタブの名前か id が無いと 409 |
| `POST /api/settings` `{action, ...}` | Webhook の一覧・追加・変更・テスト・削除。Webhook の URL はホストまでを返す |
| `POST /api/update` `{tab, name, owner, auto_yes, confirm?}` | タブ設定を更新する。別の owner の場合は元の名前か ID を confirm に指定する |
| `POST /api/terminal` | `{action:"attach",cols,rows}` で端末のバイト列を受け取る。接続 ID は `X-MornDeck-Screen`。入力とサイズ変更は `{action:"input",id,text?,cols?,rows?}`、切断は `{action:"detach",id}`。同時に 8 画面まで |
| `GET /api/events` | `subscribe` を 1 行 1 JSON で流す。20 秒おきに空行 |

失敗はソケット API と同じ `{"ok": false, "error": {code, message}}`。HTTP の状態は `busy`・`tab_waiting` などが 409、タブが無いと 404、サーバーが止まっていると 503。

端末に出力があったときは `{"event":"output","tabs":["…"]}` が届きます。開いているタブが含まれていればチャットを読み直します。シェルの出力は `kind: "shell"` のメッセージとしてプレーンテキストで表示します。
