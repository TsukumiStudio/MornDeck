# MornDeckApp 設計

mdeck のタブを 1 人ずつのチャットの相手として使うアプリ。左に相手の一覧、右に会話を出す。ブラウザで開くものは作らず、画面はアプリに同梱する。MornDeck は API だけを出す。

## 構成

```
MornDeckApp ──HTTPS──▶ tailscale serve ──HTTP──▶ mdeck app gateway (127.0.0.1:8765) ──Unix ソケット──▶ mdeck サーバー
             自分の端末間だけ                     別プロセス。API を中継し、会話を記録する
```

- 中継は mdeck の同じバイナリ (`backend/src/app.rs`)。既存のソケット API だけを使う。HTTP は std の `TcpListener` で、1 接続 1 スレッド、同時に 64 本まで。依存は増やしていない。
- 知らせは片方向なので WebSocket でなく、1 行 1 JSON を流し続ける。
- アプリは OS ごとのフォルダに分ける。`app/desktop/` (Mac、Electron。Windows は後で足す)、`app/ios/` (今は前の作りのまま)。API の型は `api/types.ts` を共有する。

### 情報は返るのにタブ一覧だけ止まるとき

アプリと同じ認証で `GET /api/info` が成功しても、応答したのは中継まで。`GET /api/tabs` とローカルソケットの `list_tabs` が両方止まるなら、サーバー側を調べる。応答待ちの接続ごとにスレッドが残るため、確認を繰り返さない。

0.5.50 の `send` は全タブ共通のロックを持って端末に書く。タブ側が入力を読まず書き込みが詰まると、ほかのタブの一覧取得や保存も止まる。macOS では、別の HOME とソケットで起動したサーバーで再現できる。入力をしばらく読まないタブに送信し、読み取りの再開前後で一覧取得を比べる。強制終了すると実行中の処理は失われ、最後に保存できたタブのうち会話 ID があるものだけが再開対象になる。

## つなぎ方と認証

利用者は URL を入れるだけにする。トークンとペアリングは使わない (今の iPhone 版を除く)。実装は `backend/src/app/gateway.rs`。

- mdeck サーバーが `mdeck app gateway` を子として起動し、落ちたら 5 秒後に起動し直す。子は標準入力のパイプが閉じると終わるので、サーバーより長生きしない。別プロセスなので、HTTP の側が落ちてもタブは止まらない。
- 待ち受けは `127.0.0.1:8765` だけ。ほかの端末へは `tailscale serve` が `/mdeck` を 自分の端末間だけに HTTPS で出す。出すのは `mdeck app` をしたときだけで、更新しただけで勝手に公開しない。
- 通す条件 (全部要る):
  1. 秘密のパスを通った。`tailscale serve` の転送先は `http://127.0.0.1:8765/<秘密>` で、秘密は `~/.mdeck/app/serve-path` (本人だけが読める) と tailscale の設定にだけある。`tailscale serve` は外から来た身元のヘッダーを消して付け直すが、マシンの中から直に来るものは偽れるため。
  2. `Tailscale-User-Login` が、`tailscale status` の言うこのマシンの持ち主と同じ。このマシン自身から `.ts.net` を開いたときにも付くことを確かめた (1.102)。
  3. `X-MornDeck-App` があり、`Origin` が無い。身元は、持ち主のブラウザで開いた別のサイトからの送信にも付くため (確かめた)。
  4. `Host` がこのマシンの名前。
  5. Funnel でない。60 秒おきに設定も見て、有効ならすべて断る。
- 秘密のパスの無い前の設定 (`http://127.0.0.1:8765`) は、見回りが書き直す。ほかのものに使われている `/mdeck` には触らない。
- 試すとき (HOME や MDECK_SOCK を変えたサーバー) は起動しない。`MDECK_APP_PORT` でポートを決めたときだけ起動する。ふだんのポートと tailscale の設定を取り合わないため。
- 通った人は、このマシンで持ち主として何でも実行できる (`send` がそのまま打ち込むため)。ソケットや MCP と同じ重さとして扱う。

### 今の iPhone 版 (トークン)

`mdeck app` の出すリンクのトークンと、`app/ios/web/` の画面を使う。iPhone 版が画面を同梱し URL だけでつなぐようになったら、どちらも消す。トークンは `~/.mdeck/app/token` (256 bit) にあり、無ければトークンでは通さない。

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

## API

[api/README.md](../api/README.md) にあります。

## デスクトップ版 (app/desktop/)

Electron・Vue 3 (Composition API)・Vue Router・SCSS・electron-vite。

- 通信は main プロセスだけ (`src/main/client.ts`)。画面 (renderer) からの通信には `Origin` が付いて断られるため。画面は preload が出す `window.morndeck` (`src/shared.ts`) だけを使い、呼べるのは `/api/` だけ。
- 画面は sandbox・contextIsolation・CSP で閉じ、外への移動を止める。http(s) のリンクは既定のブラウザで開く。
- 一覧の並びは mdeck のサイドバーと同じ (`src/renderer/src/tabs.ts`)。状態は色だけでなく形でも分ける。
- 返事は Markdown の一部だけを描き、HTML は文字のまま出す。
- `/api/chat` は既読にするので、窓が見えている間だけ読む。書きかけの文はタブごとに残す。
- つながらない理由を見分けて、直し方を出す (名前が見つからない、届いたが 接続が未設定、MornDeck が止まっている、別のアカウント、Funnel、版が合わない)。
- 通知は OS のもの。回答が必要なときは既定でオン、返事は既定でオフ。通知センターに残るので、出すのはタブの名前と種類だけ。
- 文言は日本語と英語で、OS の言語に従う。明るい・暗いも OS に従う。
- 設定 (URL・窓の位置・通知) は `userData` の `settings.json`。`--user-data-dir` で置き場を変えられる。

### 配り方

- `release.sh build` が universal の `.app` を作り、MornNotary で署名・公証し、配るものそのものに E2E を通す。`publish` が `app-v<版>` の Release・更新の配布口・cask `morndeckapp` を出す。
- GitHub の Latest は `mdeck` が自分の更新の確認に使うので、アプリの Release は Latest にしない。electron-updater は固定のタグ `app-feed` (prerelease) の `latest-mac.yml` を見る。
- 権限 (entitlements) は JIT だけ。Electron の fuse で、Node として動かす・調査口を開く・asar 以外を読むことを止める。このため署名し直す前の `.app` は起動しない。
- Windows 版を足すときは、`electron-builder.yml` に `win` と、`app-feed` に `latest.yml` を足す。検査 (`.github/workflows/desktop.yml`) はもう Windows で動かしている。

## iOS 版 (app/ios/)

TestFlight で配る。まだ前の作りで、`app/ios/web/` の画面を読む殻。デスクトップ版と同じく画面を同梱し URL だけでつなぐ形に変えたら、トークン・`mdeck app`・QR・`app/ios/web/` を消す。この画面は、トークンを作ってあるときだけ出す。

- SwiftUI と WKWebView。`app/ios/project.yml` から XcodeGen で `MornDeckApp.xcodeproj` を作る (作ったものもコミットする)。Bundle ID は `com.matsufriends.MornDeckApp`、iOS 17 以上、iPhone と iPad。
- 最初の起動で `mdeck app` のリンクを受ける。アプリの中で QR を読む (VisionKit)、貼り付ける、`morndeckapp://pair?link=<リンク>` で開く、のどれか。リンクの URL (`https://<マシン名>.<network>.ts.net/mdeck/`) とトークンは端末のキーチェーン (`AfterFirstUnlockThisDeviceOnly`、iCloud へは同期しない) にだけ置く。
- 画面の読み込みの前に、つないだ先の場所でだけ `localStorage` にトークンを入れる (WKUserScript)。画面がログインの欄を出す (トークンが合わない) と `webkit.messageHandlers.morndeck` で知らせ、アプリはつなぎ直しの画面に戻る。
- /mdeck の外へのリンクは Safari で開く。つながらないときは理由 (Mac の名前が見つからない、届いたが `mdeck app` が止まっている (tailscale serve の 502)、など) を出し、もう一度・つなぎ直しを選べる。
- iOS 版で通知を出すには APNs が要る: Apple Developer で APNs の鍵 (.p8) を作り、`mdeck app` が端末のトークンを受けて APNs へ送る口を足す。鍵の作成はブラウザでのログインが要るので、まだしていない。
- TestFlight へは MornTestFlight の `upload.sh app/ios/MornDeckApp.xcodeproj MornDeckApp` で送る (MornTestFlight の CI が未署名で Archive し、App Store Connect の API キーでクラウド署名する)。その前に App Store Connect でアプリを作る必要がある (API では作れない)。
- シミュレーター (iOS 26.3) で、本物の `mdeck app` に `/deck` を通してつなぎ、会話・作業中・選択肢のカード・返事が出て、知らせで画面が更新されることを確かめた。シミュレーターでは画面を押せなかった (UI テストのランナーがつながらなかった) ので、つなぐのは Debug ビルドだけの環境変数 `MORNDECK_PAIR_LINK`・`MORNDECK_TAB` で行い、選択肢はソケットから答えた。カードを押す・自由記述・QR を読むは実機で確かめる。
- iOS の WebKit は `-apple-system` と `ui-monospace` から日本語へ字体を切り替えず、豆腐 (□) になった (Safari でも同じ)。`app.css` で日本語の範囲だけをヒラギノに受け持たせる字体 `Deck JP` を先頭に置いて直した。

## 試し方

検証は稼働中のサーバーと別の置き場で行う。`MDECK_APP_PORT` を決めると、サーバーがそのポートで待ち受ける。

```bash
H=$(mktemp -d); mkdir -p $H/.mdeck
HOME=$H MDECK_SOCK=$H/.mdeck/mdeck.sock MDECK_APP_PORT=18765 target/debug/mdeck server &
```

- デスクトップ版: `app/desktop` で `npm ci`、`npm run dev`。検査は `npm run typecheck`・`lint`・`test` と、見本の MornDeck (`e2e/fake.ts`) を相手にアプリを動かす `npm run e2e`。
- 本物の Tailscale で試すときは `tailscale serve --set-path` に別のパスを使い、終わったら外す。
- 中継: `cargo test app::` と `ci/e2e.sh` (偽の tailscale を使う)。
- 本物の claude (2.1.347) では、本番のサーバー (0.5.37) と `tailscale serve` の `/deck` を通し、使い捨てのフォルダに開いたタブで確かめた。起動時の確認 (フォルダの信頼)・送信・返事 (表を含む)・作業中と止める・AskUserQuestion の選択と自由記述・許可の確認 (Write・Edit・Read) の Yes と No と自由記述・止めていた間の会話の履歴・タブを開く・閉じる。分かったこと:
  - Esc で止めても claude はフックを送らず、サーバーは作業中のままにする。許可の確認で No を選んだときも、確認待ちのまま残る。画面は、止めた後と選択肢の無い確認待ちを待機として扱い、`force` を付けて送る。サーバー側で画面から気づくのは、サーバーを入れ替えるときにする。
  - 許可の確認に文字を打って Enter を押しても答えにならない。確認は残り、打った文は次の発言として待たされる。許可の確認への自由記述は Esc で断ってから指示として送る。AskUserQuestion は打った文がそのまま答えになる。
  - 中断すると記録に `[Request interrupted by user]` が残るので、発言として出さない。

## まだのこと

- Windows 版
- iOS 版: 画面の同梱と URL だけでのつなぎ方、APNs での通知
- サーバーが claude の中断と No を画面から見つけて、状態を戻す
- AskUserQuestion の複数の質問を 1 枚のカードで答える
