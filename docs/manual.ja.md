# MornDeck マニュアル

[English](manual.md) | 日本語

入れ方と使い方は [README](../README.ja.md) にあります。このページは詳しい説明です。

## macOS

`mdeck` という名前のツールはほかにもあります (crates.io・npm・PyPI の Markdown スライドツールなど)。MornDeck とは別物なので、tap 名 (`tsukumistudio/tap`) を付けて入れてください。同じ名前のコマンドは両方は入れられません。

新しい版が出るとサイドバーに出ます。更新は設定の「Check for updates」で行います。サーバーも新しい版で起動し直します。`brew upgrade --cask morndeck` だけで更新したときは、`mdeck restart` を実行するまで古い版のサーバーが動き続けます。どちらの場合もタブは戻り、エージェントは会話を再開します。

### メニューバーでセッションを見る

macOS 13 以降で、リポジトリのルートから `app/menubar/install.sh` を実行します。ビルドには Xcode または Command Line Tools が必要です。

- ログイン中、標準の mdeck サーバーが動いている間だけ、メニューバーに「作業中／全タブ数」が出ます。シェルで実行中のコマンドも作業中に含みます。
- アイコンを押すと、タブ名・エージェント・フォルダで検索できます。「要確認」には回答待ち、起動時の確認、ログインが必要なタブが出ます。
- タブの行を押すと Web でその会話が開きます。見出しの「MornDeck」を押すと一覧が開きます。どちらも標準の localhost のポート 8765 を使います。
- 2 秒間応答がないと警告に変わります。確認に使うのはローカルの `list_tabs` だけです。サーバーを起動したり、タブを既読にしたりしません。
- `app/menubar/install.sh uninstall` で表示とログイン時の起動を解除できます。

## Windows

`mdeck.exe` は Windows でそのまま動き、署名済みです (Azure Artifact Signing)。winget は登録の審査中で、まだ使えません。通ったら `winget install TsukumiStudio.MornDeck` で入れられるようになり、`mdeck` のコマンドが PATH に入ります (新しく開いた端末から)。

- Windows 10 バージョン 1809 (ビルド 17763) 以降か Windows 11 (x64・arm64) で動きます。
- タブでは、PowerShell 7 (`pwsh`) が入っていればそれを、無ければ Windows PowerShell を動かします。別のシェルを使うときは `MDECK_SHELL` を設定します (Windows では `SHELL` は見ません。OpenSSH が ssh のセッションに `cmd.exe` を入れるため)。claude・codex・copilot は Windows に入れてください。
- `mdeck.exe` はパスに空白の無いフォルダに置き、初めて実行する前にそこへ置いてください。フックがそのパスで呼びます。あとで動かしたときは、`mdeck kill`、`mdeck` の順に実行し、設定の「Hooks」の各行で `Enter` を押します。
- PowerShell のプロンプトを包み、今のフォルダを知らせさせます (OSC 7)。プロンプトの見た目は変わりません。このフォルダで codex をタブに結び付け、タブを元のフォルダで開き直します。
- 窓を閉じてもタブは動き続けます。もう一度 `mdeck` を実行すると戻れます。
- ポップアップは「MornDeck」の名前の Windows の通知で出ます。Windows では完了の音は鳴りません。
- 「Check for updates」は、新しいタブで最新のリリースからその PC 用の zip を落とし、動いている `mdeck.exe` を `mdeck.old-<番号>.exe` へ退けて (次の更新で消します) 新しいものを置き、サーバーを起動し直します。タブは戻り、エージェントは会話を再開しますが、画面は少しのあいだ切れてからつながり直します (Windows では動いているサーバーをその場で入れ替えられないため)。
- 0.5.23 までの `mdeck.exe` は、MornDeck を WSL の中で動かしていました。Windows 版はそのタブを引き継ぎません。止めたいときは、先に古い `mdeck.exe` で `mdeck kill` を実行してください。

## Linux

GitHub の各リリース (0.5.0 から) に、`mdeck-<版>-linux-x86_64.tar.gz` と `mdeck-<版>-linux-aarch64.tar.gz` (それぞれ `.sha256` 付き) を置いています。静的リンクなので、ディストリを問わず動きます (x86_64・aarch64)。

- webhook・更新の確認・使用量のゲージに `curl` が要ります。ポップアップは `notify-send` で出します (Debian・Ubuntu では `libnotify-bin`)。無ければポップアップは出ません。完了の音はありません。
- `mdeck` は、最初に起動する前に置き場所を決めてください。フックはそのパスで呼びます。後で移したときは、`mdeck kill`、`mdeck` の順に実行し、設定の「Hooks」の各行で `Enter` を押します。
- 更新は、新しい tar.gz を落とし、導入と同じ `install -D -m 755 …` を実行してから (サーバーが動いている間は `cp` だと「Text file busy」で失敗します)、`mdeck restart` を実行します (タブは戻ります)。新しい版が出るとサイドバーに出ます。
- Windows では Windows 版を使ってください (上を参照)。WSL の中で tar.gz も使えます (エージェントも WSL に入れます) が、WSL が止まるとタブも止まります。
- Linux 版は CI の Ubuntu (x86_64・aarch64) で、サーバー・タブ・フック・API・起動し直しを確かめています。ポップアップ、いろいろな端末やデスクトップでの見た目、ほかのディストリでのエージェントは、まだ実機で確かめていません。

## 基本操作

`F12` (fn+F12) でサイドバーのメニューを開きます。`↑` `↓` (または `k` `j`) で選び、`Enter` で決定するのが基本です。開いているものは、もう一度 `F12` で閉じます。

| キー | 動き |
| --- | --- |
| `↑` `↓` | タブを選ぶ (選んでいる間、そのタブが表示される) |
| `Enter` | 選んだタブに戻る。「Config」「Exit」「+」を選んでいれば、それを実行 |
| `c` | 設定 (Config) |
| `e` | 画面を閉じる (Exit。タブとサーバーは動いたまま) |
| `s` | 名前順と実行順を切り替える (設定の「Tab order」と同じ。保存される) |
| `p` | 右の Unread のプレビューを出す・隠す (設定の「Unread preview」と同じ。保存される) |
| `F12` | メニューを閉じる |

`Shift+F12` でサイドバーを隠す・戻すができます。

新しいタブは、タブの一覧の最後の「+」から開きます。マウスでも操作できます (タブのクリックで切り替え、サイドバーの境目のドラッグで幅を変える、タブの中でスクロール)。タブの中をドラッグして選んだ文字は、離すとクリップボードに入ります。エージェント (claude・codex・copilot) のタブでは、エージェントが画面の幅で入れた改行をつないで 1 行にします (空行・箇条書きの前の改行は残します)。

設定では、更新・フックの導入と解除・サイドバーの幅・タブの並び順・使用量のゲージ・クリックできるリンク・補完のプレビュー・Unread のプレビューとその幅・通知音とポップアップ・通知先 (Webhook) を変えられます。「Test sound and popup」は実際にテストの通知を出します。ポップアップは MornDeck の名前で出ます。初回に macOS が MornDeck の通知を許可するか尋ねます (System Settings → Notifications → MornDeck)。ポップアップを押すと、MornDeck を出している端末アプリ (Terminal・iTerm2・Ghostty など) が前に出て、そのタブを表示します。MornDeck が知らない端末ならタブを切り替えるだけ、SSH 越しの画面なら何もしません。Homebrew の MornDeck.app が要ります。手元でビルドしたものや macOS が許可しない Mac では、ポップアップは出ません (理由はイベントのログに残ります)。通知先を選ぶと「Edit」「Test」「Delete」が出るので、`←` `→` で選んで `Enter` を押します。「Test」はその通知先だけにテストを送り、「Delete」は消す前にもう一度確かめます。

Unread のタブ (完了してまだ見ていないもの。表示中のタブは除く) があるあいだ、画面の右に列を取り、タブの名前と画面の最後の数行 (入力欄より上) を並べます。押すとそのタブへ移ります。列の幅は、決めていなければ画面の 1/4 (24〜48 列) です。列の左の境目をドラッグするか、設定の「Unread preview width」の `←` `→` で変えられ、変えた幅は残ります (設定の行で `Enter` を押すと画面に合わせる幅に戻ります)。タブの端末に 40 列を残せない画面では列を縮め、16 列も取れなければ出しません。列が出たり消えたりすると、タブの幅もそれに合わせて変わります。列は設定の「Unread preview」(既定はオン) か、`F12` のサイドバー操作中の `p` で出す・隠すを切り替えられ、切り替えは残ります。

タブは、画面に表示したときか、API (MCP を含む) でそのタブに `send`・`press_keys`・`choose`・`get_answer`・`get_screen` を呼んだときに既読になります。`list_tabs` では既読になりません。

## タブ操作

> **タブの設定を変えるには、`F12` を押してタブを選び、`→` (右矢印) を押します。** タブを選んでいる間は、その行に `⚙`、画面下の帯に `→ Menu` が出ます。`Enter` はそのタブに戻るだけで、メニュー (「Settings for タブ名」) は `→` で開きます。タブの右クリックでも開きます。

メニューでできること:

| 項目 | 変え方 |
| --- | --- |
| 名前 (Name) | `Enter` → 入力 → `Enter` (空にすると外す) |
| Webhook (`owner`) | `←` `→` |
| AutoYes | `←` `→` (AutoYes のタブは、サイドバーで名前の前に `»` が付く) |
| タブを削除 (Delete tab…) | `Enter` → 「Delete」を選ぶ |

### フォルダごとのグループ

タブは、今いるフォルダごとにサイドバーでまとまります。git のリポジトリの中なら、リポジトリのいちばん上のフォルダごとです。タブの中で `cd` すると、1 秒ほどで移った先のグループへ移ります。グループを決めるのはタブのシェルのフォルダなので、エージェント (claude など) のタブは、エージェントの中で `cd` してもグループは変わりません (エージェントを起動したフォルダのまま)。あとから `git init` したフォルダは、10 秒ほどでリポジトリのグループになります。見出しが付くのはタブが 2 つ以上あるフォルダだけです。分けるものが無い (グループが 1 つだけ、または全部 1 つずつ) ときは見出しを出しません。

- 見出しは `▾ フォルダ名` です。同じ名前のフォルダが 2 つあるときは `work/app` のように親の名前も付きます。親の名前も同じなら、区別できるところまでさかのぼります (`x/a/app` と `y/a/app`)。
- 見出しをクリックするか、`F12` で見出しを選んで `Enter` か `→` を押すと、グループを閉じたり開いたりできます。閉じた見出しは `▸ フォルダ名 (タブの数)` になります。
- 閉じたグループの中に Unread のタブがあれば `●`、確認待ちやログイン切れのタブがあればその印が、見出しの右に出ます。表示中のタブは、閉じたグループの中でも見出しの下に出ます。
- `F12` → `s` または Config の「Tab order」で `←` `→` を押すと、並び順を切り替えられます。設定は再起動後も残ります。
- Web では一覧上部で新着順（既定）・名前順・実行順を選べます。選択はブラウザごとに保存します。未読のタブは位置を変えずに強調します。
- 名前順 (Name、既定) は単独のタブを先に、次にフォルダを階層順に並べます。単独のタブ同士と各フォルダ内は、大文字と小文字を区別せず名前順に並べます。名前がなければタイトルを使います。
- 実行順 (Execution) は作業中のエージェントとコマンドを実行中のシェルを優先します。実行中同士、それ以外同士は最終利用時刻 (`last_used`) の新しい順です。入力のほか、API で回答や画面を読むときも更新されます。フォルダは中の先頭タブを基準に単独のタブと一緒に並べます。同順位なら名前順の規則を使います。
- グループは最初は全部開いています。閉じた状態は残さず、`mdeck restart` のあとは全部開きます。
- グループは自動でできるもので、手で作る・消す・名前を変えることはできません。コマンド・API・MCP にもグループの操作はありません (`list_tabs` の各タブの `cwd` が今いるフォルダ、`group` がグループのフォルダです。タブはサイドバーと同じ順に並びます)。

タブの中でシェルを終えると (`exit` など)、そのタブは閉じます。

`mdeck kill` でサーバーとすべてのタブを止めます。タブの一覧は保存され、次に `mdeck` を開くと戻ります。`mdeck restart` はこの 2 つを続けて行います。

会話を再開しても、再起動前の選択画面は戻りません。回答待ちで中断したタブは `mdeck tabs` に表示します。`server_started` の各タブ、`list_tabs`、`get_answer` の `tab` には `interrupted_choices: true` が付きます。次の作業が始まると消えます。

古い選択番号は使わず、同じ会話で質問をもう一度出すよう頼んでください。0.5.56 以前の保存からは、Claude の会話記録の末尾で `AskUserQuestion` が未回答と分かる場合だけ中断を検出します。

### 再ログインの後 (macOS)

ログアウトしてもサーバーとタブは止まらず、終わったログインセッションに取り残されます。そのタブの中では、名前解決 (DNS)・GUI のアプリ (窓を出すもの)・キーチェーンが使えません。このときサイドバーの下に `! old login session` が、`mdeck doctor` に `session LOST` が出ます。

- 今のログインセッションの端末 (Mac の画面のターミナルか、ssh) で `mdeck restart` を実行すると、サーバーがタブを保存して止まり、新しいサーバーが今のセッションで起動します。エージェントの会話は再開し、タブの中で動いていたコマンドは止まります。取り残されたタブの中から実行しても移れません (そのときはそう表示して、今までどおり起動し直すだけです)。
- `mdeck recover install` を一度実行しておくと、ログインのたびに LaunchAgent (`~/Library/LaunchAgents/studio.tsukumi.MornDeck.recover.plist`) が `mdeck recover` を動かします。サーバーが取り残されていれば、作業中のタブ (エージェントが working のタブと、シェルでビルドなどのコマンドが動いているタブ) が無いことを 10 秒おきに 2 回続けて確かめてから移します。待つ時間に上限はありません。取り残されていなければ何もしません。記録は `~/.mdeck/recover.log` に残ります。
- codex の常駐デーモン (`~/.codex/packages/app-server-daemon/` の codex。codex のタブはこれにコマンドや GUI のアプリを起動させます) も、ログアウトの後に残ります。今のログインより前から動いているものが残っていると、サーバーを移した後も codex のタブからは名前解決や GUI が使えません。このときサイドバーに `! codex in old session` が、`mdeck doctor` に `codex` の行が出ます。`mdeck restart` と `mdeck recover` は、タブを止めてからそのデーモン (と子孫) を止め、サーバーとタブを起動し直します。戻った codex のタブは、新しいデーモンを今のセッションで起動します。codex をタブの外 (ChatGPT のアプリなど) でも使っていると、そちらもつなぎ直しになります。
- `mdeck recover` は手で実行しても同じように待ってから移します。`mdeck recover uninstall` (と `mdeck uninstall`) で LaunchAgent を外します。

## フック

状態は各エージェントのフックで受け取ります。設定 (`F12` → `c` → Hooks で各エージェントの行の `Enter`) で入れます。claude はコマンドの `mdeck hooks install` でも入れられます。

Codex の作業フォルダを削除すると、フックのファイルがあっても起動できません。入力欄に戻って `Hook failed` が出たときは、同じ会話の末尾に今回の完了記録があれば回答を復元します。再起動時は `-C` などの指定がなければタブのフォルダで再開します。

| エージェント | 入れる場所 |
| --- | --- |
| claude | Claude Code のプラグイン `mdeck@mdeck` (`~/.mdeck/claude-plugin` から入れる) |
| codex | `~/.codex/hooks.json` (`CODEX_HOME` があれば `$CODEX_HOME/hooks.json`) |
| copilot | `~/.copilot/hooks/mdeck.json` (MornDeck 専用) |

- claude は、mdeck が `claude plugin` を実行してプラグインを入れます。Claude Code はそれを `settings.json` (`enabledPlugins` と、`~/.mdeck/claude-plugin` のパスを書いた `extraKnownMarketplaces`) と `~/.claude/plugins/` に記録し、プラグインは `~/.mdeck/claude-plugin` からその場で読みます。`settings.json` をほかのマシンと同期している場合は `mdeck hooks settings` も検討してください。入れられないとき (`claude` コマンドが無い、組織がマーケットプレイスを制限している、など) は、代わりに `~/.claude/settings.json` (`CLAUDE_CONFIG_DIR` があれば `$CLAUDE_CONFIG_DIR/settings.json`) に書き、理由を表示します。理由は `mdeck doctor` でも表示し、サーバーは起動のたびにやり直しはしません。
- `mdeck hooks settings` (設定の Claude Code の行では `s`) で、プラグインの代わりに `settings.json` を使います。この選択は残ります。`mdeck hooks plugin` (`p`) でプラグインに戻ります。
- 前の版で `settings.json` に入れたフックは、サーバーの起動時にプラグインへ移します。プラグインが有効になったのを確かめてから `settings.json` の分を外すので、プラグインを入れられないときは今のまま残ります。両方に入っていても、mdeck は同じイベントを 1 回として数えます。
- Claude Code はプラグインを起動時に読むので、動いている claude は、起動し直すか (`mdeck restart` で全タブを起動し直せます)、その中で `/reload-plugins` を実行するまで状態を送りません。
- mdeck 自身が `settings.json`・`hooks.json`・`mdeck.json` を書くときは、MornDeck のフックだけを足し、ほかの設定は残します。ファイルは整形し直され、最初に書き換える前の中身を `<ファイル名>.mdeck-bak` に残します。
- フックの形式が変わると、サーバーの起動時に導入済みのフックを新しい形式に書き換えます。プラグインのファイルも、変わったか無くなっていれば書き直します。
- claude と copilot のフックは MornDeck のタブの外では何もしません。codex はフックを常駐のプロセスで動かし、どのタブの会話かをフック側で判別できません。そのため MornDeck のサーバーが動いている間、codex のフックはこの Mac のすべての Codex の会話 (デスクトップアプリを含む) のイベントを手元のソケットへ送ります。サーバーはタブと対応が付いた会話だけを使い、それ以外は保存もログへの記録もしません。
- Codex は、フックを入れたときと変わったときに確認を求めます。Codex 側で信頼する (`/hooks`) まで、フックは実行されず、タブに状態は出ません。
- `CLAUDE_CONFIG_DIR` と `CODEX_HOME` (絶対パス) は、サーバーの環境変数 (最初に `mdeck` を実行したシェルのもの) を読みます。`mdeck hooks` と `mdeck uninstall` は、実行したシェルのものを読みます。claude のゲージは、macOS では `CLAUDE_CONFIG_DIR` に関係なく既定のキーチェーンの項目を、Linux では claude の設定フォルダ (`~/.claude` か `$CLAUDE_CONFIG_DIR`) の `.credentials.json` を読みます。
- 外すには、設定のフックの行で `x` を押すか、`mdeck uninstall` を実行します。導入済みの行の `Enter` は入れ直しです。
- サイドバーに状態が出ないときは `mdeck doctor` を実行します。版・フックの入れ方・フックがサーバーに届いているか (届いていなければ何をすればよいか)・エージェントが動いているのにフックが届いていないタブ (サイドバーでは `no hooks`) を表示します。

### 組織の管理設定 (Claude Team・Enterprise)

組織は、メンバーの Claude Code の設定を管理できます。MornDeck に関係するのは次の 2 つです。

- `strictPluginOnlyCustomization` に `"hooks"` を含む: Claude Code は `settings.json` のフックを実行せず、プラグインのフックは実行します。mdeck の既定のプラグインなら動きます。`settings.json` に入れている場合は、設定画面に「blocked by org policy」と出て、`mdeck doctor` が該当の設定を表示します。`mdeck hooks plugin` で直ります。
- `allowManagedHooksOnly` か `disableAllHooks`: Claude Code はユーザーのフックもプラグインのフックも実行しません。mdeck は claude の状態を出せません。

mdeck がこれらを読むのは、Claude Code がサーバーから受け取った設定のキャッシュ (`~/.claude/remote-settings.json`)・`managed-settings.json`・`settings.json` です。MDM のプロファイルで配られた設定は検出しませんが、プラグインは同じように使えます。

## リンク

タブの中の URL (文字の `http://`・`https://`。折り返した行をまたぐものと、アプリが OSC 8 で出したリンクも) を明るい青で描き、マウスの乗ったものに下線を引きます (薄い灰色の文字は、乗せたときだけ青くします)。乗せると近くに「Open link: Click」も出ます。クリックすると既定のブラウザで開き (WSL では Windows のブラウザ)、リンクの色が一瞬反転します。ドラッグして文字を選んだときは開きません。Cmd+クリック (macOS)・Ctrl+クリック・Option+クリックでも開きます。macOS では、画面に出たファイルやフォルダのパス (絶対パス、`~/`、タブのフォルダからの相対パス。`:12` のような行番号付き、日本語の名前、「動画は/Users/…mp4です」のように文に続けて書いたものも) も、実際にあればリンクにします。乗せると「Show in Finder: Click」が出て、クリックするとファイルは Finder で場所を見せ、フォルダはそのまま開きます (`.app` や実行できるファイルは起動せず、場所を見せるだけです)。設定の「Clickable links」でオフにできます。

## 補完のプレビュー (zsh)

zsh のタブでは、コマンドを打っている間、Tab で出るのと同じ候補を薄い色で出します。カーソルの後ろに続きの文字、候補が複数あれば下の行に一覧 (入りきらない数は `+12` の形) です。

- `→` か `Tab` で、カーソルの後ろに出ている文字を確定します。行の途中の `→` は今までどおりカーソルが動きます。
- カーソルの後ろに文字が出ていないとき (候補が無い、下の行の一覧だけ) の `Tab` は、zsh の補完 (自分で割り当てたものがあればそれ) のままです。その後は次の字を打つまでプレビューを出さないので、`Tab` を続けて押すと zsh の候補が順に入ります。
- 出ているだけの候補は行に入りません。`Enter` では打った分だけを実行します。
- 補完の定義が無いコマンドの引数と、引用符の中では出ません。

`.zshrc` などは書き換えません。タブの zsh を `ZDOTDIR` で `~/.mdeck/shell/zsh/` から始め、すぐ元に戻して、`.zshrc` を読んだ後に組み込みます。タブの中では、`compinit` を呼んでいない人にも補完を用意し、`matcher-list` を決めていない人には大文字と小文字を区別しない補完 (`cd ~/desk` → `~/Desktop/`) を設定します。候補は打つたびに裏のプロセスで zsh の補完を動かして集めます (次の字を打つと前のものは止めます)。zsh-autosuggestions を使っている人には組み込みません。

設定の「Completion preview」でオフにできます。切り替えは、次に開くタブから効きます。bash・fish・PowerShell のタブには出しません。

## 使用量のゲージ

Claude に Fable 専用の週枠があれば、本体と Web の両方に「Fable」を別の行で表示します。Web では左下、スマホでは画面下のゲージを押すと各枠のリセット日時が分かります。

サイドバーの下に、claude と codex の週の枠、copilot の月の枠の使用量を出します。Claude のプランに 5 時間の枠があれば、週の枠の下に `Claude 5h` のゲージも出し、使った割合とリセットまでの時間を示します (例: `Claude 5h 42% 2h13m`)。このために次を読みます。

| 対象 | 読むもの | 送り先 |
| --- | --- | --- |
| claude | キーチェーンの `Claude Code-credentials` にある OAuth トークン (Linux は `~/.claude/.credentials.json`) | 5 分おきに `api.anthropic.com/api/oauth/usage` |
| copilot | 環境変数 `COPILOT_GITHUB_TOKEN` / `GH_TOKEN` / `GITHUB_TOKEN`、キーチェーンの `copilot-cli`、`~/.copilot/config.json` のいずれかのトークン | 5 分おきに `api.github.com/copilot_internal/user` |
| codex | 5 分おきに `~/.codex/sessions` の記録 (`CODEX_HOME` があれば `$CODEX_HOME/sessions`) | 送らない |

- トークンは上の送り先にだけ送り、保存も記録もしません。
- 設定の「Usage gauge」をオフにすると、トークンも記録も読まず、API も呼びません。

MornDeck が自分から通信するのは、この 2 つと、新しい版の確認 (`github.com`)、登録した通知先だけです。利用状況は送りません。

Config の「Automatic update checks」は既定でオンです。起動の 1 分後、その後は 1 日ごとに確認します。オフでも「Check for updates」で手動確認できます。オンに戻すとすぐに確認します。設定は `~/.mdeck/config.json` に残ります。

## AutoYes

タブのメニューで AutoYes をオンにすると、Yes / No の確認に自動で Yes と答えます。

- ファイルの削除や `git push` の確認にも Yes と答えます。任せてよい作業のタブだけでオンにしてください。
- 答えるのは許可の確認だけです。選択肢がすべて英語の `Yes`・`No`・`Allow`・`Always allow`・`Cancel`・`Deny`・`Decline` のどれかで始まり、断る選択肢があるものです。最初の `Yes` を選び、無ければ今回だけ許可する `Allow` を選びます (codex の Computer Use の確認など)。`Allow for this session` と `Always allow` は選びません。
- claude のフックを入れていれば、質問と計画の承認には答えません。フックが無いときと codex・copilot では見分けられないので、そうした確認のメニューには答えます。
- 完了したタブ (見ているタブも) の入力欄に、単語の `OK` を含む候補 (薄い字。claude が「続けるには OK と入力」などに添えて出すもの) が出ていれば、その文を打って送ります。自分で打った文がちょうど `OK` のときは Enter だけ送ります。`BOOK`・`OKAY` のような語の一部の OK は数えません。
- AutoYes が答えずに選択待ちになった質問は、`choices` として webhook に送ります。自動回答 (`auto_yes`) は `subscribe` にだけ流します。

## API

```bash
mdeck api '{"cmd":"open_tab","name":"work","cwd":"/path/to/repo","agent":"claude"}'
mdeck api '{"cmd":"send","tab":"work","text":"テストを直して"}'
```

`tab` はタブの名前か ID です。`?` の付いた引数は省けます。

タブの ID は、英字で始まる 8 文字の英小文字と数字 (`k3x9q2ab` など) で、開いているタブどうしで重なりません。`mdeck restart` のあとも変わらず、`list_tabs`・webhook・`MDECK_TAB` に入ります。0.5.28 までのタブは通し番号でした。0.5.29 を最初に起動したときに ID が振られ、前の番号は `legacy_id` として残ります (`list_tabs`・イベント・webhook に入ります)。移行の間は `tab`・`caller`・`except`・`MDECK_TAB` に前の番号も使えますが、スクリプトは名前か ID に変えてください。新しいタブに番号はありません。

| コマンド | 引数 | 動き |
| --- | --- | --- |
| `list_tabs` | | タブの一覧。`busy` は作業中 (エージェントが working か、シェルでコマンドが動いている) |
| `open_tab` | `cwd`, `name?`, `owner?`, `agent?`, `args?`, `run?`, `yolo?`, `auto_yes?`, `wait?`, `timeout_ms?` | タブを開く。`agent` は `claude` (既定) / `codex` / `copilot`。`run` を渡すとそのコマンドを動かす |
| `close_tab` | `tab` か `owner`, `force?` | タブを閉じる。`owner` を渡すと、その owner のタブをまとめて閉じる |
| `update_tab` | `tab`, `name?`, `owner?`, `auto_yes?` | タブの設定を変える |
| `send` | `tab`, `text`, `wait?`, `request_id?`, `force?`, `timeout_ms?` | 文字を送って Enter を押し、返事を待つ |
| `press_keys` | `tab`, `keys`, `force?` | キーをそのまま送る |
| `choose` | `tab`, `n`, `wait?`, `force?`, `timeout_ms?` | 選択肢を番号で選ぶ |
| `get_answer` | `tab`, `timeout_ms?` | 今の返事と選択肢。`timeout_ms` を渡すと、返事か選択肢が出るまで待つ |
| `get_screen` | `tab` | 画面の文字 |
| `subscribe` | | 起きたこと (タブの開閉・状態の変化・選択肢・AutoYes) を 1 行 1 JSON で流し続ける |
| `list_webhooks` | `owner?` | 通知先の一覧 |
| `add_webhook` | `url`, `owner?`, `headers?` | 通知先を足す |
| `remove_webhook` | `url`, `owner?` | 通知先を消す |
| `test_webhooks` | `url`, `owner?` | 1 つの通知先へ試しに送る |
| `list_inputs` | `since?`, `owner?`, `tab?`, `limit?` | タブへの入力の記録を読む ([入力の記録](#入力の記録)) |

タブにはエージェントの `model` と `effort` があります (分からなければ `null`。copilot は常に分かりません)。

`yolo` を `true` にすると、エージェントを確認もサンドボックスも無しで起動します (`claude --dangerously-skip-permissions` など)。エージェントが何でも実行できるので、壊れてもよい環境だけで使ってください。

待つコマンドは次の形で返します。

```json
{"ok": true, "tab": {...}, "state": "done", "seq": 3, "answer": "直しました。", "timed_out": false}
```

| キー | 中身 |
| --- | --- |
| `state` | `done` なら `answer` が返事。`waiting` なら `question` と `options` を見て `choose` で答える (codex の Computer Use の許可などフックの来ない確認では、`question` は画面から読んだ `{"prompt": ..., "details": [...]}`)。起動時の確認で止まると `blocked`。ログインし直す必要があると `auth_required` (`/login` か `codex login`。`question` にエラー)。ほかは `starting`・`idle`・`working` と、エージェントのいないタブの `null` |
| `seq` | 返事ごとに増える番号。`send` は、その依頼の返事の番号を `expect_seq` で返す |
| `timed_out` | `true` なら、`get_answer` に `timeout_ms` を付けて待ち直す |

失敗すると `{"ok": false, "error": {"code": "...", "message": "..."}}` を返します。`code` は `invalid` (引数が違う)・`no_such_tab`・`busy` (作業中)・`not_ready` (起動中)・`tab_waiting` (質問で止まっている。`choose` で答える)・`not_found`・`self_tab` (呼んだ側のタブ)・`failed`・`unknown_cmd` のどれかです。

0.x の間は、API と MCP の引数や戻り値を変えることがあります。変えたときは [CHANGELOG](../CHANGELOG.md) に書きます。

## AI エージェントから使う

Claude Code・Codex CLI・GitHub Copilot CLI などの MCP クライアントから、タブを開く・中のエージェントに指示を送る・返事を待つ、ができます。

```bash
mdeck mcp install   # 入っているエージェントの CLI に MCP サーバーを登録する
mdeck guide         # エージェント向けのガイドを表示する
```

[agent-guide.md](agent-guide.md) (英語) は、エージェントに読ませるためのガイドです。つなぎ方・基本の流れ・状態の意味・待ち方・エラーの意味をまとめています。シェルを使えるエージェントなら、設定なしで `mdeck tabs`・`mdeck send <tab> <text>`・`mdeck wait <tab>` も使えます。

呼んだ側が動いているタブへの send・choose・close は、`force` を付けないかぎり断ります (エラー `self_tab`)。

## MCP

ツールは API のコマンドと同じです (`subscribe` を除く)。下の設定は `mdeck mcp install` が書き込みます。

```json
{"mcpServers": {"mdeck": {"command": "/opt/homebrew/bin/mdeck", "args": ["mcp"]}}}
```

Intel Mac では `/usr/local/bin/mdeck` です。

別のマシンからは ssh 越しに起動します。

```json
{"mcpServers": {"mdeck": {"command": "ssh", "args": ["<user>@<host>", "/opt/homebrew/bin/mdeck", "mcp"]}}}
```

MCP を使える鍵は、その Mac で何でも実行できます ([セキュリティ](#セキュリティ))。その鍵で `mdeck mcp` しか動かせないようにするには、Mac 側の `~/.ssh/authorized_keys` で鍵の前に `command=` を付けます。

```
restrict,command="/opt/homebrew/bin/mdeck mcp" ssh-ed25519 <公開鍵>
```

## 入力の記録

Config の「Input log」は既定でオンです。全タブの入力を 1 件 1 行の JSON で `~/.mdeck/logs/inputs-YYYY-MM-DD.jsonl` (日本時間、UTC+9) に残します。オフにすると以後は書きません。設定は `~/.mdeck/config.json` に残ります。`list_inputs` は期限まで既存の記録を読めます。

| `kind` | 1 件になるもの | 残すもの |
| --- | --- | --- |
| `typed` | 画面で打った 1 行 (Enter を押したとき。キー 1 つずつは残さず、ペーストはその行に入る) | `text` |
| `send` | `send` | `text` |
| `choose` | `choose` | `question` (分かるときの質問や許可の内容) と `choice` (選んだ選択肢) |
| `press_keys` | `press_keys` | `text`: `Esc`・`Enter`・`Down`・`Ctrl+C` などのキーの名前と、打った文字 |

- 文は 1 行にまとめ、200 文字で切ります。
- 秘密っぽい値は `***` にします。URL のクエリと `#` 以降、URL の `user:pass@`、`Bearer`・`Basic` の次の語、`token=`・`password:`・`API_KEY=` などの値、形の決まったトークン (`sk-`・`ghp_`・`xoxb-` など)、英字と数字の長い塊、PEM の鍵です。
- macOS と Linux では、行単位の入力でエコーが無効な間 (`stty -echo` など) は `hidden: true` で中身を残しません。
- Windows では、Enter の前に、元のカーソル位置から同じ画面行に新しく出た文字が手入力と一致したときだけ本文を残します。伏せ字・折り返し・編集・表示の遅れなどで確認できないときと、`send`・`choose`・`press_keys` は、種類などの情報と `hidden: true` だけ残します。
- 7 日 (今日を含む) より古いファイルは、記録がオフでも起動時と日付が変わったときに消します。1 日のファイルは 4 MB で書くのをやめます。
- AutoYes の答えは残しません。

`list_inputs` (API と MCP) は、`since` (unix 秒。その時刻は含まない) より後の入力を古い順に返します。`owner` と `tab` (id か名前) で絞り、`limit` で件数を抑えます (既定 200、最大 2000)。`time` は重ならないので、`more` が `true` なら最後の `time` を `since` にしてもう一度呼びます。

```json
{"ok": true, "more": false, "inputs": [
  {"time": 1797262879.827, "at": "2026-12-15T00:41:19+09:00", "tab": "k3x9q2ab", "name": "work", "owner": "mytool", "kind": "send", "text": "fix the tests"},
  {"time": 1797262901.512, "at": "2026-12-15T00:41:41+09:00", "tab": "k3x9q2ab", "name": "work", "owner": "mytool", "kind": "choose", "question": "Bash: cargo test", "choice": "Yes"},
  {"time": 1797262950.004, "at": "2026-12-15T00:42:30+09:00", "tab": "k3x9q2ab", "name": "work", "owner": "mytool", "kind": "typed", "text": "export API_KEY=***"},
  {"time": 1797262990.117, "at": "2026-12-15T00:43:10+09:00", "tab": "k3x9q2ab", "name": "work", "owner": "mytool", "kind": "typed", "hidden": true}
]}
```

## Web

- ベルの左の端末ボタンで本体の画面を開きます。手元の端末とタブ選択・入力先・サイズを共有します。下の F12 キーでメニューを開けます。「タブの一覧へ戻る」で接続だけを閉じます。
- このPCでは mdeck を起動して [localhost](http://localhost:8765/) を開きます。macOS・Linux はサーバーと同じ利用者だけが操作できます。
- ほかのPCやスマホでは同じ Tailscale アカウントにログインします。サーバー側で初回に `mdeck web on` を実行し、表示された HTTPS の URL をブラウザで開きます。Windows ホストは手元でもこちらを使います。
- `mdeck web` で接続先を確認できます。`mdeck web off` は VPN 経由の接続だけを解除します。
- ブラウザで操作できる人は、このPCの端末でコマンドを実行できます。Funnel での公開、別アカウント、タグ付き端末には対応しません。
- タブの日時は、依頼を送ったときやエージェントが反応したときに更新されます。新着順では、この日時が新しいタブから並びます。
- 作業中はタブ一覧と会話の見出しに、作業を始めてからの経過時間も表示します。
- タブ名・エージェント・フォルダで検索し、作業中や要確認で絞り込めます。タブのリンクを別のブラウザタブで開けます。書きかけの文はページを開いている間だけタブごとに残ります。
- ベルで質問・完了の通知を設定します。ページを閉じている間やブラウザが停止している間は届きません。
- 新規タブの AutoYes は既定でオフです。別の owner のタブを閉じるときはタブ名を入力します。
- claude と codex のタブの会話は、エージェント自身の会話の記録 (`~/.claude/projects/`・`~/.codex/sessions/`) から全文を読みます (読むだけで書き換えません。秘密らしい値は[入力の記録](#入力の記録)と同じ規則で伏せます)。ほかのタブは `~/.mdeck/app/chats/` に残した分と入力の記録から出します。
- 一覧の「＋」から新しいタブを開けます。シェルの実行結果は会話に表示し、タブごとに直近20件、1件につき約32 KiBまでメモリに保持します。再起動すると消えます。
- Codex の作業中に届いた質問は「要確認」から開けます。候補を押すと入力欄に入ります。自由に書き換えて送信できます。
- 作業中でも追加の指示を送れます。質問や確認が出ているときは選択肢に答えてください。
- タブの設定で名前、Webhook の owner、AutoYes を変更できます。

HTTP の API は [api/README.md](../api/README.md) にあります。

## Webhook

登録した URL へ、次のときに JSON を POST します。つながらないときや 5xx が返ったときは、5 秒・15 秒・45 秒後に最大 3 回送り直します。通知には送り直しても変わらない `event_id` と、何回目かを表す `attempt` が付きます。

| とき | JSON |
| --- | --- |
| 返事を書き終えた | `{"event": "state", "state": "done", "tab": {...}, "answer": "...", "seq": 3}` |
| 選択待ちになった (AutoYes のタブを含む) | `{"event": "choices", "tab": {...}, "question": {...}, "options": [{"n": 1, "label": "Yes", "selected": true}]}` |
| サーバーが起動した (初めての起動、`mdeck restart`、更新後の初めての起動) | `{"event": "server_started", "reason": "restart", "version": "0.5.3", "previous_version": "0.5.2", "owner": null, "resumed": 20, "tabs": [{...}]}` |
| ログインし直す必要がある | `{"event": "state", "state": "auth_required", "tab": {...}, "error": "authentication_failed", "message": "Login expired · Please run /login"}` |

`auth_required` は、そのタブがまた返事を書き終えるまで 1 回だけ送り、ポップアップの設定にかかわらず必ずポップアップを出します。claude のフック (ログインのエラーでの `StopFailure`) と、フックが無くても画面から見つけます。画面で見るのは、claude の `Login expired ·`・`Not logged in ·`・`Invalid API key ·` の行と、codex の `Your access token could not be refreshed` です。数えるのは画面の下のほうの行だけで、その後の返事より上に残った古いエラーは数えません。そこからエラーの行が消えると idle に戻します。claude のほかの API エラー (使用量の上限など) は、エラーの文を返事として `done` にします。

`server_started` の `reason` は、`first_start` (この Mac で初めて動かした)、`updated` (新しい版の初めての起動。`previous_version` は前の版で、0.5.3 より前からの更新では `null`)、`restart` のどれかです。`resumed` はエージェントを再開したタブの数です。オーナー別の webhook には、そのオーナーのタブだけを入れて (`owner` 付きで) 送るので、自分のタブが戻ったかを確かめられます。

```bash
mdeck api '{"cmd":"add_webhook","owner":"mytool","url":"https://example.com/hook","headers":{"Authorization":"Bearer ..."}}'
```

`owner` を付けると、同じ `owner` のタブの通知だけが届きます。`test_webhooks` は `{"event": "test", "owner": ..., "message": ...}` を送ります。

## セキュリティ

- 待ち受けは本人専用の Unix ソケットと [Web](#web) 用の `127.0.0.1:8765` です。
- このソケット・API・MCP を使える人は、その Mac であなたとして何でも実行できます (`open_tab` の `run`、`send`、`press_keys`)。ssh 越しに MCP を使わせる鍵は、シェルを渡すのと同じです。
- Webhook は返事の本文を送り先へ送ります。`http://` の送り先には、本文もヘッダーの鍵も暗号化されずに流れます。
- `~/.mdeck/events.log` に API の呼び出し・返事・フックの内容が残ります。秘密らしい値を伏せてから文字列を 300 文字で切ります。通知先のヘッダーの値は残さず、URL はホストまでです。`mcp.log` には MCP の接続ごとの `SSH_CONNECTION` (接続元のアドレス) が残ります。
- Web の会話記録 (`~/.mdeck/app/chats/`) も秘密らしい値を伏せます。形で判定するため、伏せきれないことがあります。イベントログと会話記録を止める設定はありません。
- `~/.mdeck/logs/` に、タブへの入力を秘密っぽい値を伏せて 7 日分残します ([入力の記録](#入力の記録))。
- 通知先の URL とヘッダーの値は、`~/.mdeck/webhooks.json` と `owner_webhooks.json` に、本人だけが読める平文で保存します。
- サーバーが起動すると (`mdeck api` や `mdeck mcp` が起動したときも)、保存したタブはエージェントの会話を再開します。`yolo` と AutoYes の設定も元のままです。

## アンインストール

`mdeck uninstall` はフック (claude のプラグインとマーケットプレイスの登録も)・MCP の登録・`mdeck recover install` の LaunchAgent を外してサーバーを止めます。`--zap` の前に実行してください。`--zap` は `~/.mdeck/` をゴミ箱へ移します。ログと通知先の鍵が入っているので、消し切るにはゴミ箱を空にしてください。フックを入れる前の設定を残した `.mdeck-bak` は消しません。

## ファイル

設定・タブ・ログは `~/.mdeck/` にあります。

## ソースからビルド

Rust が要ります。rustup が `rust-toolchain.toml` の版を入れます。

```bash
cargo build --release   # target/release/mdeck
zsh build.sh            # dist/MornDeck.app (その場かぎりの署名)
```

配布している版は Developer ID で署名し、Apple の公証を受けています。
