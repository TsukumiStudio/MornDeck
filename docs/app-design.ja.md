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
- スマホや別の PC からは `tailscale serve` で、tailnet の中だけに HTTPS で出す (`https://<マシン名>.<tailnet>.ts.net/mdeck/`)。Service Worker と PWA には HTTPS が要るので、これを基本にする。Funnel (インターネットへの公開) は使わない。
- 既定では下の階層 (`/mdeck`) に出す。`tailscale serve --bg --set-path /mdeck http://127.0.0.1:8765` と `mdeck app` (変えるなら `--base`)。tailscale はパスの頭を外して渡し、`/mdeck` (末尾の `/` 無し) も `/` として渡す (1.102 で確かめた)。サーバーからは区別できないので、画面の参照 (`app.js` など) は `--base` から作った絶対パスにし、API・Service Worker・通知の場所は `app.js` の場所から解く。`/mdeck` で開かれた画面は `/mdeck/` へ移る (Service Worker の範囲に入れるため)。直に `/mdeck/...` で来たものも頭を外して扱う。`pair` は `/mdeck` を `/mdeck/` にしてリンクを作る。

## 認証

- API (`/api/*`) はすべて `Authorization: Bearer <トークン>` が要る。画面のファイルは秘密を含まないので、トークン無しで返す。
- トークンは 256 bit (16 進 64 文字)。`--token-file`、`MDECK_APP_TOKEN_FILE`、`~/.mdeck/app/token` の順に探し、無ければ本人だけが読めるファイルとして作る。秘密をまとめて置く場所があれば、そこのファイルを `MDECK_APP_TOKEN_FILE` で指す。
- 端末へ渡すには `mdeck app pair` が `<URL>#token=…` のリンクと QR を出す。URL は `tailscale serve status --json` から、トークンのファイルとパスは動いている `mdeck app` が書く `~/.mdeck/app/running.json` から取る (トークン自体は書かない)。前は `pair` が環境変数の無いシェルで既定のファイルに別のトークンを作り、端末で「トークンが合いません」になった。出す前に `mdeck app` へ話しかけ、止まっている・トークンが違うことを知らせる。`#` の後ろはサーバーへ送られない。画面は読んだら `localStorage` に移し、URL から消す。
- 比べ方は長さ以外の時間が中身によらない。間違ったトークンには 0.3 秒待ってから 401 を返す。
- イベントの流れも `fetch` でヘッダーにトークンを載せる (EventSource はヘッダーを付けられず、URL に載せることになるため使わない)。
- CSP は `default-src 'self'`、インラインのスクリプト無し、`frame-ancestors 'none'`。CORS のヘッダーは返さないので、ほかのサイトから API は呼べない。

トークンを持つ人は、この Mac であなたとして何でも実行できる (`send` がそのまま打ち込むため)。ソケットや MCP と同じ重さとして扱う。

## 会話の記録

画面のスクロールバックは見た目が崩れていて吹き出しに戻せないので使わない。

### エージェントの記録 (claude・codex)

タブにエージェントの会話があれば、発言と返事は全文をエージェント自身の記録から読む。`mdeck app` が止まっていた間の会話も、アプリを入れる前の会話も出る。

- 会話の id は、サーバーが 2 秒ごとに書く `~/.mdeck/tabs.json` の `session` から取る。サーバーの API は変えていないので、動いているサーバーのままで使える。
- claude は `~/.claude/projects/*/<id>.jsonl` (`CLAUDE_CONFIG_DIR` に従う)、codex は `~/.codex/sessions/**/rollout-*-<id>.jsonl` (`CODEX_HOME` に従う)。読むだけで書き換えない。大きな記録は末尾の 16 MB だけ読み、新しい 400 件を出す。
- 出さないもの: claude のサブエージェント (`isSidechain`)、道具の結果、`isMeta`、人以外が差し込んだ発言 (`origin.kind` が `human` 以外)、`<command-…>` などの仕組みの文、思考。codex は `developer` と `<environment_context>` など。
- 秘密らしい値は入力の記録と同じ規則で `***` にする。改行と字下げは残す。
- 選択肢への答えは記録に無いので、アプリと入力の記録 (`list_inputs`) の `choose` を足す。

### 記録が無いタブ (copilot・シェル・会話の始まる前)

| 発言 | 取り先 |
| --- | --- |
| エージェントの返事 | `subscribe` の `state: done` の `answer`。`mdeck app` が止まっていた間は、会話を開いたときの最後の返事だけ |
| アプリから送った文・選んだ選択肢 | `mdeck app` が送れたときに記録 (全文) |
| 端末で打った行・ほかの API からの send / choose | サーバーの入力の記録 (`list_inputs`、7 日分、200 文字で切り、秘密っぽい値は伏せてある) |

- アプリの記録は `~/.mdeck/app/chats/<タブの id>.jsonl` (本人だけが読める)。1 ファイル 2 MB を超えたら古い半分を捨てる。閉じたタブのファイルは、最後に書いてから 7 日で消す。
- 返事は `seq` ごとに 1 回だけ残す。アプリから送ったものは入力の記録にも残るので、5 秒以内の同じ種類のものは片方だけ出す。

## API (`mdeck app`)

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

## 画面

- 広い画面: 左に一覧 (名前・状態・最後の発言・時刻・未読の点)、右に会話。
- 一覧の並びは mdeck のサイドバーと同じ。タブが 1 つだけのフォルダのタブを名前の abc 順で先に、そのあとタブが 2 つ以上のフォルダをフォルダの順 (フォルダのすぐ後にその中のフォルダ) に見出しを付けて、中は名前の abc 順。フォルダは `list_tabs` の `group` (git ならリポジトリのいちばん上)、それが無い古い mdeck では `cwd`。並べ替えは画面の側で行い、手では変えられない。
- 720px 以下: 一覧と会話を切り替える。選んだタブは URL の `?tab=` に入り、戻るボタンとブラウザの戻るで一覧へ。
- 状態は色だけでなく形でも分ける (作業中は塗った丸、確認待ちは塗った四角、待機は白抜き)。
- 選択肢はボタンで出し、押すと `choose`。作業中は「Working」と Stop (Esc) を出し、入力欄は理由を出して止める。
- エージェントの返事は Markdown の一部 (段落・見出し・箇条書き・コード・表・太字・http(s) のリンク) を描く。HTML は通さない。
- 確認待ちのカードには、選択肢のほかに自由記述の欄を出す (claude の「Type something」など)。
- 一覧の「+」で新しいタブ (フォルダ・エージェント・名前・AutoYes)。AutoYes は既定でオンで、ファイルの削除や push にも Yes と答えることを欄の下に書く。
- 会話の右上のごみ箱でタブを閉じる。確認のダイアログを出し、ほかの持ち主 (bot) のタブは名前を打たないと閉じられない (サーバー側でも確かめる)。
- 文言は日本語と英語。端末の言語 (`navigator.languages` の先頭) が日本語なら日本語。表示名は MornDeckApp。明るい・暗いはシステムの設定に従う。

## 通知 (Web Push)

返事が来たとき (`state: done`) と選択肢が出たとき (`choices`、AutoYes のタブを除く) に、登録した端末へ知らせる。有料のサービスも新しいアカウントも使わない。

- VAPID の鍵 (P-256) は `mdeck app` が初回に `openssl` で作る (`MDECK_APP_VAPID_KEY_FILE`、無ければ `~/.mdeck/app/vapid.pem`。本人だけが読める)。送り先はブラウザが返す push の窓口 (Apple・Google・Mozilla。無料) で、JWT の `sub` はリポジトリの URL。利用者のメールは送らない。
- push に本文を載せない (RFC 8291 の暗号化を省き、依存を増やさない)。受けた Service Worker が `/api/push/notices` を読んで、タブごとに 1 件の通知を出す。トークンと言語は画面が Cache Storage に置き、Service Worker はそこから読む。
- 署名は `openssl dgst`、送信は `curl`。Authorization は標準入力で渡し、プロセスの一覧に出さない。窓口が 404・410 を返した登録は消す。`openssl` が無い環境 (標準の Windows など) では通知のボタンを出さない。
- iPhone・iPad は、ホーム画面に追加した PWA だけが通知を受け取れる (iOS 16.4 以降)。Safari のタブのままではボタンが出ない。
- 通知を押すと、そのタブの会話を開く。

## iOS 版 (ios/)

スマホは TestFlight で配る。中身は Web 版と同じ画面で、アプリは殻だけ持つ。

- SwiftUI と WKWebView。`ios/project.yml` から XcodeGen で `MornDeckApp.xcodeproj` を作る (作ったものもコミットする)。Bundle ID は `com.matsufriends.MornDeckApp`、iOS 17 以上、iPhone と iPad。
- 最初の起動で `mdeck app pair` のリンクを受ける。アプリの中で QR を読む (VisionKit)、貼り付ける、`morndeckapp://pair?link=<リンク>` で開く、のどれか。リンクの URL (`https://<マシン名>.<tailnet>.ts.net/mdeck/`) とトークンは端末のキーチェーン (`AfterFirstUnlockThisDeviceOnly`、iCloud へは同期しない) にだけ置く。
- 画面の読み込みの前に、つないだ先の場所でだけ `localStorage` にトークンを入れる (WKUserScript)。画面がログインの欄を出す (トークンが合わない) と `webkit.messageHandlers.morndeck` で知らせ、アプリはつなぎ直しの画面に戻る。
- /mdeck の外へのリンクは Safari で開く。つながらないときは理由 (Mac の名前が見つからない、届いたが `mdeck app` が止まっている (tailscale serve の 502)、など) を出し、もう一度・つなぎ直しを選べる。
- 通知 (Web Push) は WKWebView では使えない (ベルのボタンは出ない)。iOS 版で通知を出すには APNs が要る: Apple Developer で APNs の鍵 (.p8) を作り、`mdeck app` が端末のトークンを受けて APNs へ送る口を足す。鍵の作成はブラウザでのログインが要るので、まだしていない。
- TestFlight へは MornTestFlight の `upload.sh ios/MornDeckApp.xcodeproj MornDeckApp` で送る (Mac mini の Jenkins が未署名で Archive し、App Store Connect の API キーでクラウド署名する)。その前に App Store Connect でアプリを作る必要がある (API では作れない)。
- シミュレーター (iOS 26.3) で、本物の `mdeck app` に `/deck` を通してつなぎ、会話・作業中・選択肢のカード・返事が出て、知らせで画面が更新されることを確かめた。シミュレーターでは画面を押せなかった (UI テストのランナーがつながらなかった) ので、つなぐのは Debug ビルドだけの環境変数 `MORNDECK_PAIR_LINK`・`MORNDECK_TAB` で行い、選択肢はソケットから答えた。カードを押す・自由記述・QR を読むは実機で確かめる。
- iOS の WebKit は `-apple-system` と `ui-monospace` から日本語へ字体を切り替えず、豆腐 (□) になった (Safari でも同じ)。`app.css` で日本語の範囲だけをヒラギノに受け持たせる字体 `Deck JP` を先頭に置いて直した。

## 試し方

検証は稼働中のサーバーと別の置き場で行う。

```bash
H=$(mktemp -d); mkdir -p $H/.mdeck
HOME=$H MDECK_SOCK=$H/.mdeck/mdeck.sock target/debug/mdeck server &
HOME=$H MDECK_SOCK=$H/.mdeck/mdeck.sock target/debug/mdeck app --port 18765 &
```

- 単体テスト: `cargo test app::` (待ち受け先の制限、トークン、リクエストの上限、記録の重なり、偽のソケットを相手にした中継、HTTP での 401、エージェントの記録の読み方と伏せ方、開く・閉じる・自由記述、VAPID の署名を公開鍵で確かめる、push の送信内容)。
- 画面: claude と同じフックと会話の記録を書く偽のエージェントをタブで動かし、Playwright で日本語と英語、Mac 幅 (1280×800) とスマホ幅 (390×844) を撮って確かめた。`mdeck app` を止めている間の会話が記録から出ることも確かめた。
- 本物の claude (2.1.347) では、本番のサーバー (0.5.37) と `tailscale serve` の `/deck` を通し、使い捨てのフォルダに開いたタブで確かめた。起動時の確認 (フォルダの信頼)・送信・返事 (表を含む)・作業中と止める・AskUserQuestion の選択と自由記述・許可の確認 (Write・Edit・Read) の Yes と No と自由記述・止めていた間の会話の履歴・タブを開く・閉じる。分かったこと:
  - Esc で止めても claude はフックを送らず、サーバーは作業中のままにする。許可の確認で No を選んだときも、確認待ちのまま残る。画面は、止めた後と選択肢の無い確認待ちを待機として扱い、`force` を付けて送る。サーバー側で画面から気づくのは、サーバーを入れ替えるときにする。
  - 許可の確認に文字を打って Enter を押しても答えにならない。確認は残り、打った文は次の発言として待たされる。許可の確認への自由記述は Esc で断ってから指示として送る。AskUserQuestion は打った文がそのまま答えになる。
  - 中断すると記録に `[Request interrupted by user]` が残るので、発言として出さない。
- 通知は、ヘッドレスのブラウザでは push の窓口につなげないため、実際に届くところは確かめていない。署名・送信内容・通知の中身の組み立てはテストで確かめた。

## まだのこと

- 実機 (iPhone・Android・Windows・Fire タブレット) と codex での確認
- iOS 版: App Store Connect でのアプリ作成、TestFlight へのアップロードと内部テスター、APNs での通知
- サーバーが claude の中断と No を画面から見つけて、状態を戻す (サーバーの入れ替えが要る)
- 実機での通知の受け取り
- AskUserQuestion の複数の質問を 1 枚のカードで答える
- `mdeck app` の常駐 (LaunchAgent・Windows のタスク)
