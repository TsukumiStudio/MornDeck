# MornDeckApp の API

MornDeck (`backend/`) が出し、MornDeckApp (`app/`) が使う HTTP の API です。

| メソッドとパス | 中身 |
| --- | --- |
| `GET /api/tabs` | `list_tabs` に、各タブの最後の発言 `last` を足したもの |
| `GET /api/chat?tab=<id>` | 今の状態・質問・選択肢と `messages`。`get_answer` を呼ぶのでタブは既読になる |
| `POST /api/send` `{tab, text}` | `send` (待たない) |
| `POST /api/choose` `{tab, n, label?, question?}` | `choose` (待たない)。`label` と `question` は記録に使う |
| `POST /api/interrupt` `{tab}` | Esc を送る。任意のキーを送る口は開けない |
| `POST /api/answer` `{tab, text, question?}` | 選択肢に自由記述で答える。`press_keys` で文字、続けて Enter。1 行だけ |
| `GET /api/folders` | 新しいタブのフォルダの候補 (開いているタブのフォルダを新しい順) と `home` |
| `POST /api/open` `{cwd, agent, name?, auto_yes?}` | `open_tab` (待たない)。`agent` は `claude`・`codex`・`copilot`・`shell`。`cwd` は絶対パスか `~/` で始まる、あるフォルダ。`owner` は `morndeck-app`、`auto_yes` は既定で `true` |
| `POST /api/close` `{tab, confirm?}` | `close_tab`。`owner` が `morndeck-app` でも空でもないタブ (ほかの bot のもの) は、`confirm` にタブの名前か id が無いと 409 |
| `GET /api/push` | 通知が使えるか (`enabled`)、公開鍵 (`key`)、登録した端末の数 |
| `POST /api/push/subscribe`・`/unsubscribe` `{endpoint}` | 端末の push の窓口を登録・削除する。https だけ |
| `GET /api/push/notices?since=<unix 秒>` | Service Worker が通知に出す中身 (タブ・名前・種類・伏せた要約 140 文字)。直近 50 件 |
| `GET /api/events` | `subscribe` を 1 行 1 JSON で流す。20 秒おきに空行 |

失敗はソケット API と同じ `{"ok": false, "error": {code, message}}`。HTTP の状態は `busy`・`tab_waiting` などが 409、タブが無いと 404、サーバーが止まっていると 503。
