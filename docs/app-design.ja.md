# MornDeckApp 設計

mdeck のタブを 1 人ずつのチャットの相手として、Mac・Windows・スマホ (iPhone・iPad・Android) のブラウザから使う。左に相手の一覧、右に吹き出しの会話を出す。

状態: 試作。`mdeck app` は main に入っているが、リリースには入れていない。

## 構成

```
ブラウザ (PWA)  ──HTTPS──▶  tailscale serve  ──HTTP──▶  mdeck app (127.0.0.1:8765)  ──Unix ソケット──▶  mdeck サーバー
                 tailnet の中だけ                         別プロセス。API を中継し、会話を記録する
```

- `mdeck app` は mdeck の同じバイナリのサブコマンド (`src/app.rs`)。画面 (`app/web/`) は `include_str!` で埋め込み、ビルドの道具 (Node など) は要らない。
- サーバーとは別のプロセスにした。既存のソケット API (`list_tabs`・`send`・`choose`・`get_answer`・`list_inputs`・`press_keys`・`subscribe`) だけを使うので、動いているサーバー (0.5.37) を起動し直さずに足せる。
- 依存は増やしていない。HTTP は std の `TcpListener` で、1 接続 1 スレッド、同時に 64 本まで。

### 他の案と比べて

| 案 | 採らなかった理由 |
| --- | --- |
| Tauri・Electron のデスクトップアプリ | スマホは別に作る必要がある。Mac・Windows はブラウザで足りる |
| Flutter | 1 つのコードで全部の OS に出せるが、Dart と各ストアの配布が増える。iOS は TestFlight か App Store が要る |
| サーバー本体に HTTP を入れる | 試すたびに稼働中のサーバーを入れ替える必要がある。ネットワークの口を開けない今の約束 (Unix ソケットだけ) を崩す |
| WebSocket | std だけで書くには手間が増える。イベントは片方向なので、`fetch` で 1 行 1 JSON を読み続ければ足りる |

PWA にしたので、スマホでは「ホーム画面に追加」で全画面のアプリとして開ける。Service Worker は画面の部品だけを持ち、`/api` は毎回取りに行く。

## つなぎ方

- `mdeck app` が待ち受けるのはループバックと Tailscale のアドレス (100.64.0.0/10、fd7a:115c:a1e0::/48) だけ。`0.0.0.0` や LAN のアドレスは起動時に断る。
- スマホや別の PC からは `tailscale serve --bg 8765` で、tailnet の中だけに HTTPS で出す (`https://<マシン名>.<tailnet>.ts.net/`)。Service Worker と PWA には HTTPS が要るので、これを基本にする。Funnel (インターネットへの公開) は使わない。

## 認証

- API (`/api/*`) はすべて `Authorization: Bearer <トークン>` が要る。画面のファイルは秘密を含まないので、トークン無しで返す。
- トークンは 256 bit (16 進 64 文字)。`--token-file`、`MDECK_APP_TOKEN_FILE`、`~/.mdeck/app/token` の順に探し、無ければ本人だけが読めるファイルとして作る。秘密をまとめて置く場所があれば、そこのファイルを `MDECK_APP_TOKEN_FILE` で指す。
- 端末へ渡すには `mdeck app pair <url>` が `<url>#token=…` を出す。`#` の後ろはサーバーへ送られない。画面は読んだら `localStorage` に移し、URL から消す。
- 比べ方は長さ以外の時間が中身によらない。間違ったトークンには 0.3 秒待ってから 401 を返す。
- イベントの流れも `fetch` でヘッダーにトークンを載せる (EventSource はヘッダーを付けられず、URL に載せることになるため使わない)。
- CSP は `default-src 'self'`、インラインのスクリプト無し、`frame-ancestors 'none'`。CORS のヘッダーは返さないので、ほかのサイトから API は呼べない。

トークンを持つ人は、この Mac であなたとして何でも実行できる (`send` がそのまま打ち込むため)。ソケットや MCP と同じ重さとして扱う。

## 会話の記録

画面のスクロールバックは見た目が崩れていて吹き出しに戻せないので使わない。会話は次から組み立てる。

| 発言 | 取り先 |
| --- | --- |
| エージェントの返事 | `subscribe` の `state: done` の `answer`。`mdeck app` が動いている間に書き終えたもの。止まっていた間の最後の返事は、会話を開いたときの `get_answer` で拾う |
| アプリから送った文・選んだ選択肢 | `mdeck app` が送れたときに記録 (全文) |
| 端末で打った行・ほかの API からの send / choose | サーバーの入力の記録 (`list_inputs`、7 日分、200 文字で切り、秘密っぽい値は伏せてある) |

- 記録は `~/.mdeck/app/chats/<タブの id>.jsonl` (本人だけが読める)。1 ファイル 2 MB を超えたら古い半分を捨てる。閉じたタブのファイルは、最後に書いてから 7 日で消す。
- 返事は `seq` ごとに 1 回だけ残す。アプリから送ったものは入力の記録にも残るので、5 秒以内の同じ種類のものは片方だけ出す。
- `mdeck app` が止まっていた間の、最後以外の返事は残らない。

### 次の段階

- claude はフックが `transcript_path` を送ってくるので、エージェントの会話の記録 (`~/.claude/projects/…/*.jsonl`) から全文を読める。codex は `~/.codex/sessions`。これを使うと、アプリを入れる前の会話も、止まっていた間の返事も出せる。サーバーがタブごとの記録のパスを API で返す必要がある。
- 記録をサーバー側へ移すと、`mdeck app` を常駐させなくても漏れなくなる。サーバーの入れ替えが要る。

## API (`mdeck app`)

| メソッドとパス | 中身 |
| --- | --- |
| `GET /api/tabs` | `list_tabs` に、各タブの最後の発言 `last` を足したもの |
| `GET /api/chat?tab=<id>` | 今の状態・質問・選択肢と `messages`。`get_answer` を呼ぶのでタブは既読になる |
| `POST /api/send` `{tab, text}` | `send` (待たない) |
| `POST /api/choose` `{tab, n, label?, question?}` | `choose` (待たない)。`label` と `question` は記録に使う |
| `POST /api/interrupt` `{tab}` | Esc を送る。任意のキーを送る口は開けない |
| `GET /api/events` | `subscribe` を 1 行 1 JSON で流す。20 秒おきに空行 |

失敗はソケット API と同じ `{"ok": false, "error": {code, message}}`。HTTP の状態は `busy`・`tab_waiting` などが 409、タブが無いと 404、サーバーが止まっていると 503。

## 画面

- 広い画面: 左に一覧 (名前・状態・最後の発言・時刻・未読の点)、右に会話。
- 720px 以下: 一覧と会話を切り替える。選んだタブは URL の `?tab=` に入り、戻るボタンとブラウザの戻るで一覧へ。
- 状態は色だけでなく形でも分ける (作業中は塗った丸、確認待ちは塗った四角、待機は白抜き)。
- 選択肢はボタンで出し、押すと `choose`。作業中は「Working」と Stop (Esc) を出し、入力欄は理由を出して止める。
- エージェントの返事は Markdown の一部 (段落・見出し・箇条書き・コード・表・太字・http(s) のリンク) を描く。HTML は通さない。
- 文言は英語 (MornDeck の画面とそろえる)。明るい・暗いはシステムの設定に従う。

## 試し方

検証は稼働中のサーバーと別の置き場で行う。

```bash
H=$(mktemp -d); mkdir -p $H/.mdeck
HOME=$H MDECK_SOCK=$H/.mdeck/mdeck.sock target/debug/mdeck server &
HOME=$H MDECK_SOCK=$H/.mdeck/mdeck.sock target/debug/mdeck app --port 18765 &
```

- 単体テスト: `cargo test app::` (待ち受け先の制限、トークン、リクエストの上限、記録の重なり、偽のソケットを相手にした中継、HTTP での 401)。
- 画面: claude と同じフックを送る偽のエージェントをタブで動かし、Playwright で Mac 幅 (1280×800) とスマホ幅 (390×844) を撮って確かめた。本物の claude・codex を相手にした確認と、実機のスマホ・Windows での確認はまだ。

## まだのこと

- 本物のエージェントと実機 (iPhone・Android・Windows) での確認
- 新しいタブを開く・閉じる、AskUserQuestion の複数の質問、選択肢への自由記述
- 通知 (Web Push)。iOS はホーム画面に追加した PWA だけが受け取れる
- `mdeck app` の常駐 (LaunchAgent・Windows のタスク)
- 会話の全文をエージェントの記録から読む (上の「次の段階」)
