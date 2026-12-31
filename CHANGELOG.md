# Changelog

Releases use the section whose heading is the version number as their notes.

## 0.5.58

- Windows の入力ログは、Enter の前に画面で確認できた手入力だけ本文を残します。確認できない入力は種類だけ残します。
- `events.log` と Web の会話記録でも、秘密らしい値を伏せます。
- Config に「Input log」と「Automatic update checks」を追加しました。どちらも既定はオンです。

## 0.5.57

- AutoYes が答えずに選択待ちになった質問を webhook に送ります。自動回答は引き続き通知しません。
- サーバーの再起動で選択画面が閉じたとき、起動通知とタブ一覧に中断の印を付けます。会話は再開できるので、同じ質問をもう一度出すよう頼んでください。

## 0.5.56

- 作業フォルダの削除で Codex のフックが失敗したとき、会話の完了記録を確認して「作業中」を解除します。
- Codex の会話を再開するときは、フォルダの指定がなければタブの作業フォルダを使います。

## 0.5.55

- Web の端末を開くと接続がすぐに切れる不具合を直しました。
- Web のタブ一覧と会話に、作業中の経過時間を表示します。最終更新の時刻はこれまでどおりです。

## 0.5.54

- Web のタブ一覧と会話で、モデル名に effort を添えます（例 `gpt-6.3-astra(xhigh)`）。
- Web の新着順では既読・未読を問わず、更新の新しい順に並べます。未読は背景色と「未読」で示します。

## 0.5.53

- Web のタブ一覧で、作業中も依頼やエージェントの反応に合わせて日時と新着順を更新します。前日以前のタブにも時刻を表示します。

## 0.5.52

- Web の会話で Codex からの質問と連絡を読めるようにしました。端末の選択肢が届く前にも質問文を表示します。

- Web のタブ一覧では未読を先頭にまとめ、メッセージの新しい順に表示します。名前順・実行順への切り替えと、タブごとのモデル名表示にも対応しました。

- Web の一覧に端末ボタンを追加。ブラウザから本体の画面を開き、F12 メニューやキー入力を使えます。

- Web の下端に本体と同じ使用量ゲージを表示。Claude の Fable 週枠を両方に追加しました。

- タブ操作を PC・スマホ共通の Web 画面に統合。ローカルは localhost、外出先は同じ Tailscale アカウントで接続します。専用クライアントの配布、QR ペアリング、LAN への直接公開を終了します。

## 0.5.51

- `F12` → `s` でタブの名前順と実行順を切り替えられます。実行順では、作業中のエージェントとコマンドを実行中のシェルを優先し、最終利用が新しい順に並べます。フォルダは先頭のタブに合わせて移動します。
- iPhone の MornDeckApp と Web 画面では、タブ一覧の上部で並び順を選べます。選んだ順序は次回も残ります。

## 0.5.50

- 同じ Wi-Fi で MornDeckApp に直接接続できます。iPhone は `mdeck app` の QR、Mac は `mdeck app --copy` の専用リンクで登録します。外出先では引き続き Tailscale を利用できます。

## 0.5.48

- Set question and completion notifications separately on each device in MornDeckApp settings.
- Manage webhook destinations from Tab settings in a wider dialog. Other server preferences stay in the terminal.
- Save tab changes or confirm closing a tab without typing its name. Use MornDeck 0.5.48 with MornDeckApp 0.1.3 on Mac.

## 0.5.47

- Run `mdeck app` for the Mac URL and iPhone QR code. Tailscale Serve is configured automatically. The on, off and pair subcommands have been removed.
- Manage tabs, hooks, webhooks and preferences in the app. The shared terminal and its API have been removed.
- Answer Claude and Codex questions using buttons, including successive questions. Update the Mac app to 0.1.2.

## 0.5.46

- MornDeckApp shows shell results in chat, refreshes the open conversation as output arrives, and accepts follow-up messages during work. Agents launched from a shell appear before the first prompt.
- Open the shared terminal to use F12 and work with the same screen as the computer running MornDeck. This view shows unmasked terminal content.
- `mdeck app pair` sets up Tailscale Serve when needed. Scan the QR code with the iPhone app. Keep the code private.
- Usage gauges show pace to one decimal place and refresh every five minutes.
- Use MornDeckApp 0.1.1 on Mac. On iPhone, reopen the app to load the updated interface.

## 0.5.45

### Fixed

- After sending `/clear` to Codex, MornDeck waits for the new prompt and returns to idle. The next turn can bind to the new session.
- Startup webhook logs now show the recipient owner. Delivery records in `events.log` include the event ID and answer sequence.

## 0.5.44

### Added

- MornDeckApp connects by url alone. `mdeck app on` lets your other devices reach MornDeck over Tailscale and shows the url; `mdeck app` shows it again, and `mdeck app off` takes it off. Only your own Tailscale account gets in, and the mdeck server runs the listener by itself.

### Removed

- The chat page for browsers: its sign-in form, Web Push notifications and the options of `mdeck app` that started it by hand (`--port`, `--bind`, `--base`, `--token-file`). Use MornDeckApp. The current iPhone app keeps working with `mdeck app pair`.

## 0.5.43

### Changed

- The source is split into `backend/` (MornDeck) and `app/` (MornDeckApp). Nothing changes in use.

## 0.5.42

### Changed

- `mdeck app` is served under `/mdeck` by default (`--base /` for none). To reach it from other devices, run `tailscale serve --bg --set-path /mdeck http://127.0.0.1:8765` once. Links made for another path must be made again.
- `mdeck app pair` without a URL finds the address of `tailscale serve` and shows a QR code with the link.

### Fixed

- `mdeck app pair` uses the token of the running `mdeck app`. Before, when the app had been started with `MDECK_APP_TOKEN_FILE` and `pair` without it, `pair` made another token and the device said the token was rejected.
- A tab opened with one agent and later used with another resumes the second one after `mdeck restart`. Before, it was started with the first agent's options (such as codex's `--dangerously-bypass-approvals-and-sandbox` on claude), failed, and stayed at a shell prompt. Options are now kept for the agent they were given to. Tabs saved by 0.5.41 or earlier are handled for the permission flags that `yolo` adds.

## 0.5.41

### Changed

- The usage gauge fills in eighths of a character, so a 1% change shows. Before, it moved one character at a time (about 4.5% at the default sidebar width).

## 0.5.40

### Changed

- Completion preview: `Tab` accepts the text shown after the cursor, like `→`. When there is none, or only the list below, `Tab` is zsh's completion as before. It starts in tabs opened after the update, including those restored by `mdeck restart`.

## 0.5.39

### Added

- Completion preview in zsh tabs: while you type, the candidates `Tab` would offer are shown in a dim color after the cursor and on the line below. `→` accepts. "Completion preview" in the settings turns it off. Your zsh files are not changed. It starts in tabs opened after the update, including those restored by `mdeck restart`.

### Changed

- In zsh tabs, `Tab` completion works without `compinit` in your `.zshrc`, and ignores case unless you set a `matcher-list`. Before, a case mismatch such as `cd ~/desk` failed with no visible sign.
- Links written in dim gray keep their color until the mouse is over them.

## 0.5.38

### Added

- `mdeck app` (preview): a chat page for browsers on a Mac, Windows or a phone, with each tab as a chat. It relays the API of the running server, so the server need not restart. It listens only on loopback or a Tailscale address, and its API needs a token. It reads full conversations from the claude and codex session logs (read only), answers options with free text, opens and closes tabs, sends Web Push notifications, and follows the device language (Japanese or English). With `--base` it can be served under a path (such as `/deck` behind `tailscale serve`). Its tab list is ordered and grouped like the sidebar. See the manual.

### Changed

- The sidebar order is fixed: tabs alone in their folder first, by name (A to Z), then the folder groups in folder order, each sorted by name. Renaming a tab moves it to its new place. Move up / Move down, dragging tabs and the Sort tabs setting are removed.
- `list_tabs` lists tabs in the sidebar's order and gives each tab's `group` (the folder of its group).

## 0.5.37

### Added

- Every input to every tab is recorded in `~/.mdeck/logs/inputs-YYYY-MM-DD.jsonl` (one file per day in Japan time, kept for 7 days, at most 4 MB a day): lines typed on the screen (one per Enter), `send`, `choose` (with the question and the option picked) and `press_keys` (as key names). Secret-looking values are masked, and input typed while the terminal hides it (such as a password) is kept without its text.
- `list_inputs` (API and MCP) returns the inputs after a time, narrowed by owner or tab.

## 0.5.36

### Changed

- Webhooks no longer get AutoYes answers (`auto_yes`) or the options shown in AutoYes tabs (`choices`), so a receiver is not woken for prompts nobody needs to answer. `subscribe` still streams them. Replies (`done`), login expiry (`auth_required`) and options in other tabs are sent as before.

## 0.5.35

### Added

- A codex daemon (`~/.codex/packages/app-server-daemon/`) still running from before the current login is detected: codex tabs ask it to run commands and apps, so they could not look up names or reach the GUI even after the server had moved. The sidebar shows `! codex in old session` and `mdeck doctor` shows a `codex` line. `mdeck restart` and `mdeck recover` stop the tabs, then that daemon and its children, and start everything again in the current session.

## 0.5.34

### Added

- After logging in again on macOS, a server left in the ended login session (where its tabs cannot look up names, open windows or read the keychain) is detected. The sidebar shows `! old login session` and `mdeck doctor` shows `session LOST`, with what to do.
- `mdeck restart` run in the current login session moves such a server there: it saves and stops its tabs, and the new server starts in the caller's session. Agent conversations resume.
- `mdeck recover` waits until no tab is busy (an agent working, or a shell running a command such as a build), then moves a stranded server. `mdeck recover install` adds a LaunchAgent that runs it at each login; `mdeck recover uninstall` and `mdeck uninstall` remove it.
- `list_tabs` reports `busy` for each tab.

## 0.5.33

### Fixed

- The "now" marker in the usage gauge is drawn in black over the colored part of the bar (it was white, which was hard to see on yellow). It stays white over the gray part.

## 0.5.32

### Fixed

- The macOS releases of 0.5.30 and 0.5.31 stopped at signing, so neither was published. 0.5.32 carries the changes listed under 0.5.30.

## 0.5.31

- Not published (see 0.5.32).

## 0.5.30

### Added

- The unread preview on the right can be turned off and on: "Unread preview" in the settings, or `p` while the `F12` sidebar menu is open. It stays on by default, and the choice is saved.
- The width of the unread preview can be changed by dragging its left border or with "Unread preview width" in the settings (`Enter` there goes back to fitting the screen). The width is saved. On a narrow screen the column shrinks so that the tab keeps 40 columns.

### Changed

- The manual describes when a tab becomes read, that a tab closes when its shell exits, that a `cd` inside an agent does not move its tab to another group, and that groups have no command, API or MCP operations. A leftover sentence about Script Editor in the Japanese manual is gone.

## 0.5.29

### Changed

- Tabs have ids instead of running numbers: 8 lowercase letters and digits starting with a letter (such as `k3x9q2ab`), unique among open tabs and kept across restarts. `list_tabs`, events, webhooks and `MDECK_TAB` carry the id in `id`.
- Tabs from earlier versions get an id on the first start and keep their old number as `legacy_id`, with their conversations resumed as before. During the transition the old number still works in `tab`, `caller`, `except` and `MDECK_TAB`, so scripts and agents that use numbers keep working. Switch them to the tab name or id; new tabs have no number.
- Hooks installed by earlier versions, which put `MDECK_TAB` into the JSON without quotes, still reach their tab.
- `mdeck tabs` starts each row with the name and shows the id near the end.

## 0.5.28

### Changed

- Folder groups start expanded, and collapsing is no longer saved: after a restart every group is expanded again. Groups collapsed by earlier versions open too.
- Only folders with two or more tabs get a heading. Tabs alone in their folder are listed together at the top without one.
- A new tab without a name is titled `tab N` with the smallest number not used by an open tab, instead of a number that kept growing.

## 0.5.27

### Fixed

- Collapsing or expanding a folder group above the `F12` cursor, a group heading appearing or disappearing (opening or closing a tab, a tab moving to another folder), no longer moves the cursor to another row. It stays on the same tab, heading or `+`; if its tab is hidden in a collapsed group, it moves to that group's heading.
- Dragging a tab keeps dragging the same tab even if tabs are reordered or closed meanwhile, and stops if the dragged tab closes.
- Headings of folders whose names and parent names are the same (`x/a/app` and `y/a/app`) now differ.
- A folder that becomes a git repository later (`git init`) turns into the repository's group within about 10 seconds instead of after a restart.
- Links from the app inside a tab (OSC 8) that contain Japanese, such as `…/wiki/東京`, are no longer cut. Only full-width punctuation and brackets after the URL are cut off.

## 0.5.26

### Added

- Tabs are grouped by their folder (the top of the git repository when inside one). With two or more groups, the sidebar shows a header for each; click it to collapse or expand the group (a collapsed header shows the unread and waiting marks of its tabs). Collapsed groups stay collapsed after a restart.

### Changed

- Clicking a MornDeck notification brings the terminal app showing MornDeck (Terminal, iTerm2, Ghostty and others) to the front and shows that tab. For a screen over SSH, clicking does nothing.
- When MornDeck cannot show a notification itself, it no longer falls back to one from Script Editor (clicking that opened Script Editor). The reason goes to the event log.
- The unread preview column has no setting any more: it appears on the right while there are unread tabs (a quarter of the screen, 24 to 48 columns) and only if the terminal keeps at least 40 columns.
- AutoYes now answers the suggestion in a finished tab's input box: when the dimmed suggestion contains the word OK, MornDeck types it and presses Enter, even in the tab you are looking at. Text already typed is sent only when it is exactly OK. It no longer types `OK` into an empty input box.
- Dragging, moving and sorting tabs stays within their group.
- File links also find paths with Japanese names and paths written right after Japanese text. Clicking a folder opens it; `.app` bundles and executable files are only shown in Finder.
- Copying from an agent tab keeps the line break before lines starting with `●` or `1)`.

### Fixed

- A link from the app inside a tab (OSC 8) that ran into the Japanese text after its URL now stops before that text.

## 0.5.25

### Added

- On macOS, paths of files and folders shown in a tab (absolute, `~/`, or relative to the tab's folder, also with a line number such as `:12`) become links when they exist; clicking one shows it in Finder.
- "Unread preview" in the settings adds a column on the right that shows unread tabs with the end of their screens; click one to switch to it. Off by default.
- When an AutoYes tab finishes unread, MornDeck types `OK` into its empty input box and sends it so the agent keeps going (once per answer, at most 3 times in a row until someone types in the tab).

### Changed

- A plain click on a URL opens it. Dragging still selects and copies text, and Cmd/Ctrl/Option+click still opens links.
- Copying text from an agent tab joins the line breaks the agent inserted at the screen width.

### Fixed

- Erasing a full-width character with a background color no longer leaves the right half of its background (such as the red of a deleted line in claude's diffs) on screen.

## 0.5.24

### Changed

- The Windows zip now holds a `mdeck.exe` that runs natively on Windows 10 1809 or later (x64 and arm64); WSL is no longer needed. Tabs run PowerShell 7 (`pwsh`) if installed, otherwise Windows PowerShell; set `MDECK_SHELL` to use another shell. A tab's folder follows `cd` (PowerShell reports it through its prompt). Tabs of the old WSL-based version are not carried over.
- On Windows, Install update downloads the release zip, swaps `mdeck.exe` and restarts the server by itself.
- The release no longer ships a separate Linux build for WSL.

### Added

- `mdeck hooks install codex` and `mdeck hooks install copilot` install that agent's hooks from the command line.

### Fixed

- On Windows, a server started from an ssh session keeps running after ssh disconnects, and the ssh session ends normally.
- On Windows, `mdeck hooks install` installs the Claude Code plugin with `claude.exe` or npm's `claude.cmd` instead of falling back to settings.json.

## 0.5.23

### Fixed

- The server no longer leaves finished processes behind as zombies. A tab's shell is collected even when it exits after the tab is gone, `mdeck restart` collects the shells it stops, the server collects any finished processes it inherits when it starts (including right after `mdeck restart`), and while it runs it collects any finished child that nothing has collected for 30 seconds. Updating with `mdeck restart` clears the zombies an older version left.

## 0.5.22

### Fixed

- The Windows zip, missing from 0.5.21, is published again. It includes the `Claude 5h` gauge from 0.5.21.

## 0.5.21

### Added

- If your Claude plan has a 5-hour limit, the sidebar shows a `Claude 5h` gauge below the weekly one with the share used and the time until it resets (for example `Claude 5h 42% 2h13m`). Plans without it show nothing extra.

## 0.5.20

### Changed

- Webhooks are sent again up to 3 times after the first try (after 5, 15 and 45 seconds) when the URL cannot be reached, times out or answers 5xx; other answers are not retried. Each notification carries an `event_id` that stays the same across tries, and `attempt`, which counts from 1.

## 0.5.19

### Changed

- The sidebar labels a tab waiting on a question or permission `asking` (the API state is still `waiting`).

## 0.5.18

### Fixed

- A tab's model no longer sticks to the previous reply's model when Claude Code writes the last reply after its Stop hook. MornDeck reads the transcript again 1.5 seconds after the hook.

## 0.5.17

### Changed

- `send` refuses with `tab_waiting` while a question's choices are on screen, even with `force: true`. Answer with `choose`, or close the question with Esc and then send. This replaces the 0.5.16 fix.

## 0.5.16

### Fixed

- A tab waiting on a question no longer turns `working` for good after `send` with `force: true` leaves the question on screen. It goes back to `waiting` and sends `choices` again.

## 0.5.15

### Fixed

- A Claude Code tab's effort follows a `/model` change (it stayed at the effort the agent started with).

## 0.5.14

### Changed

- The sidebar hint takes two lines: `F12: menu` and `Shift+F12: hide`.

## 0.5.13

### Changed

- The sidebar shows the effort `high` as `hi`.

## 0.5.12

### Added

- "Sort tabs (A→Z)" in the settings puts the tabs in alphabetical order of their names, ignoring case.
- The bottom of the sidebar shows how to hide it (`F12:menu Shift+F12:hide`).

### Changed

- The sidebar shows the effort cut to three letters (`opus-5-5 med`).

### Fixed

- Codex tabs whose model was not saved (saved by an older version, or no turn yet) read it from the Codex transcript when the server restarts.
- The Windows check in the release waits until its local download server answers.

## 0.5.11

### Added

- `Shift+F12` hides the sidebar, leaving a one-line bar at the top (version, active tab, `Shift+F12: sidebar`). `Shift+F12` again, `F12`, or a click on the bar shows it. MornDeck remembers which way it was.

### Fixed

- A tab's `model` and `effort` survive a server restart. Codex tabs showed none until their next turn, and Claude Code tabs lost the effort; the Claude Code effort is now also read from the transcript.

## 0.5.10

### Added

- Tabs report the agent's `model` and `effort` (reasoning effort) in `list_tabs` and the other `tab` results, `null` when unknown. Claude Code: the effort from each hook, the model at the start and from the transcript at each turn end (so `/model` shows up after the next reply). Codex: from the transcript at each turn end. Copilot CLI: unknown.
- When the sidebar is wide enough, each tab row shows the model and effort in grey at its right end (`opus-5-5 xhigh`).
- Tabs can be reordered: drag a tab up or down the sidebar, or use "Move up" / "Move down" in the tab menu.

### Fixed

- `choose` on a Claude Code question with several parts: after each part but the last it now returns `waiting` at once with the next part's options (it used to wait until `timeout_ms` as `working`). After the last part MornDeck presses "Submit answers" and waits for the reply.

## 0.5.9

### Added

- A new version is shown in grey at the bottom of the sidebar. The server checks GitHub a minute after it starts and then once a day, and stays quiet when it is offline. Opening Config then offers "Install update" without checking again.

### Changed

- Windows: "Check for updates" with an `mdeck.exe` from the zip (not winget) now shows how to update by hand (download the new zip, close the MornDeck screens, replace `mdeck.exe`) instead of a failing `winget upgrade`.

## 0.5.8

### Changed

- Windows: the zip now holds only the signed `mdeck.exe` and the licenses. On first run (and after an update) `mdeck.exe` downloads the matching Linux build (`mdeck-<version>-wsl-<arch>`, now on each release) into WSL with `curl` and checks it against the SHA-256 built into `mdeck.exe` before installing it. If the download fails, the checksum does not match or `curl` is missing, it says what to do and exits non-zero.

## 0.5.7

### Changed

- Windows: `mdeck` with no arguments on a PC without WSL now prints the `wsl --install` guidance and exits 0 (setup is needed, nothing failed). Commands with arguments still exit non-zero.

## 0.5.6

### Fixed

- Selecting text by dragging right to left, or past the sidebar, missed the character in the terminal's first column (just right of the sidebar line).

## 0.5.5

### Added

- **Windows version.** `MornDeck-0.5.5-windows-x64.zip` and `-windows-arm64.zip` are on the release, with a signed `mdeck.exe` (Azure Artifact Signing). MornDeck runs inside WSL 2; `mdeck.exe` installs the matching Linux `mdeck` there and starts the server. `winget install TsukumiStudio.MornDeck` works once the package is accepted into winget.

## 0.5.4

### Added

- **Cmd+click opens links on macOS.** Terminals do not put Cmd in mouse reports, so MornDeck reads whether Cmd is held at the moment of the click from macOS (`CGEventSourceFlagsState`, no permission needed). Ctrl+click and Option+click still work (and are the way over SSH).
- Pointing at a link shows "Open link: Cmd+Click" (Ctrl+Click outside macOS) next to it, and an opened link flashes (blue and white swapped).

### Fixed

- A resumed codex tab still showed `blocked` while waiting for input when a numbered list was left in the conversation on screen; only a menu with a selected item counts now.

## 0.5.3

### Added

- **`server_started` webhook.** When the server starts (first start, `mdeck restart`, first start after an update), the global and per-owner webhooks get `{"event": "server_started", "reason": "first_start" | "updated" | "restart", "version", "previous_version", "owner", "resumed", "tabs"}`. A per-owner webhook gets only that owner's tabs.

### Changed

- **Links open with Ctrl+click or Option+click**, by MornDeck itself, in the default browser. In 0.5.2 they were handed to the terminal as OSC 8 links, which Warp did not open. Links are now drawn in a lighter blue (and underlined under the mouse). Cmd+click cannot be used: terminals do not pass it to the apps inside.

### Fixed

- A tab went `auth_required` again from an old "Login expired" line still on the screen, after the agent had logged in and replied. Only the lines near the bottom count now, and the tab goes back to idle once the error is gone from there.
- A resumed codex tab stayed `blocked` while waiting for input: the lines under its input box were read as options.

## 0.5.2

### Added

- **Clickable links.** URLs in a tab (plain `http://` / `https://` text, also across wrapped lines, and OSC 8 links the app prints) are passed to your terminal as OSC 8 hyperlinks, and the one under the mouse is underlined. Cmd+click opens it in terminals with OSC 8 (iTerm2, Ghostty, WezTerm, kitty, Warp, Windows Terminal); a plain click does not. Before, MornDeck took the mouse and drew plain text, so the terminal could not open them. "Clickable links" in Config (Appearance) turns it off, e.g. in macOS Terminal.app, which has no OSC 8.

## 0.5.1

### Fixed

- **A tab no longer stays `working` when the agent's login expires.** When claude stopped with "Login expired · Please run /login" (or another API error), it sent no `Stop` hook, so the tab stayed `working`, nothing was notified, and every request sent to it waited forever. The tab now gets the new state `auth_required`:
  - claude: from the new `StopFailure` hook (`error: authentication_failed` or `oauth_org_not_allowed`), and from the screen without a hook (`Login expired ·`, `Not logged in ·`, `Invalid API key ·` at the start of a line).
  - codex: from the screen (`Your access token could not be refreshed …`), since codex has no hook for it.
  - copilot: not detected yet.
- `auth_required` is sent once per tab to the webhooks (global and per owner) as `{"event": "state", "state": "auth_required", "tab", "error", "message"}`, and always shows a popup, whatever the popup setting. It is not sent again for the same tab until the agent finishes a reply. `list_tabs`, `mdeck tabs`, the sidebar (`!`) and the waiting calls (`send`, `get_answer`, ...) show it, with the error in `question`.
- Other claude API errors (rate limits and so on) now end the turn as `done`, with the error as the answer, instead of leaving the tab `working`.

### Changed

- The claude hooks are now v3 (with `StopFailure`). The server updates the installed hooks and the Claude Code plugin when it starts; running claude tabs pick them up after `mdeck restart` (or `/reload-plugins`).

## 0.5.0

### Added

- **Linux version.** Each release now has statically linked Linux binaries for x86_64 and aarch64 (`mdeck-<version>-linux-<arch>.tar.gz` with a `.sha256` file). See "Linux" in the README. It is tested in CI on Ubuntu (server, tabs, hooks, API, restarts); popups (through `notify-send`) and other distributions have not been checked on a real machine yet.
- On Linux the hooks run `mdeck hook-send` instead of `nc -U`, because some distributions ship `nc` without `-U`. The macOS hooks are unchanged.
- `mdeck running` prints the version of the running server and exits with 0, or exits with 1 when no server runs. Unlike `mdeck api`, it never starts a server.
- A Windows version (a launcher that runs the Linux version inside WSL, installed with winget) is being prepared and is not part of this release.

### Changed

- THIRD_PARTY_LICENSES now covers the crates of the Linux build and musl libc too.

## 0.4.8

### Fixed

- **Compatibility:** a codex permission prompt in the "Field 1/1" form (such as "Allow Computer Use to use …?") left the tab `working` with no `question`, and no `choices` webhook was sent, because codex sends no `PermissionRequest` hook for it. MornDeck now finds the prompt on the screen, sets the tab to `waiting`, and sends `choices` with `question` (`{"prompt": ..., "details": [...]}`) and `options`. The tab goes back to `working` when the prompt is gone. This covers fields with options; a field that asks for typed text is not detected.
- **Compatibility:** AutoYes did not answer these prompts because their options do not start with `Yes` / `No`. It now chooses `Allow` (this time only) when the options are `Allow` / `Allow for this session` / `Always allow` / `Cancel`; it never chooses the options that remember the permission. AutoYes now also treats `Cancel`, `Deny` and `Decline` as the declining option, so a menu such as `Yes` / `Cancel` is answered too.

## 0.4.7

### Changed

- The tab menu (`F12`, select a tab, `→`) is easier to read. Its heading names the tab ("Settings for docs"), names and values sit in two columns, and only the selected value shows `◀ ▶` (change it with `←` `→`). AutoYes "on" has the same color as the `»` mark; "off" and "none" are gray. A line under the items says what the selected item does, and the key hints match the selected row. "Delete tab" is now "Delete tab…" and "Close (F12)" is "Close".
- While a tab is selected in the sidebar, the row shows `⚙` (one cell away from the vertical line) and a "→ Menu" label appears right of the row and at the start of the bottom bar, so it is clear that `→` opens the menu. The bottom bar says "Enter show tab" there, and only "Menu  F12 close" while the menu is open. The word "Tab" no longer appears where it could be read as the Tab key.

## 0.4.6

### Fixed

- The highlight of the selected tab (and of the cursor and hover rows) in the sidebar crossed the vertical line between the sidebar and the terminal. It now stops before the line.

## 0.4.5

### Changed

- **Compatibility:** the claude hooks are installed as a Claude Code plugin by default (`Enter` on the Claude Code row in the settings, or the new `mdeck hooks install`). Claude Code records the plugin in `settings.json` (`enabledPlugins`, `extraKnownMarketplaces`). If the plugin cannot be installed, mdeck writes the hooks to `settings.json` instead, shows why, and `mdeck doctor` repeats the reason.
- **Compatibility:** claude hooks already in `settings.json` move to the plugin the first time the 0.4.5 server starts (it runs `claude plugin` and may take a few seconds). They are removed from `settings.json` only after the plugin is enabled; if the plugin cannot be installed they stay, and the server does not retry on every start. To keep `settings.json`, run `mdeck hooks settings` after upgrading and before `mdeck restart`. The settings screen and `mdeck doctor` now say "installed in settings.json" or "installed as plugin".
- `mdeck hooks settings` (or `s` on the Claude Code row) keeps using `settings.json`; mdeck remembers that choice. `mdeck hooks plugin` (or `p`) switches back.
- `mdeck doctor` gives advice that fits the case when no hook has arrived: a policy that blocks hooks, hooks that are missing, or agents that need a restart.
- A plugin install or removal that does not finish in 30 seconds is stopped. mdeck runs the `claude` command only from PATH or the usual install folders, never from the current folder.
- **Compatibility:** webhooks are tested one at a time. `test_webhooks` now requires `url` and sends only to that webhook; a call without `url` fails with `invalid` instead of sending to every webhook. In the settings, a selected webhook row shows "Edit", "Test" and "Delete"; the "Test webhooks" row that sent to every webhook is gone. Global webhooks (registered without `owner`) are not listed in the settings; test them with `test_webhooks`.
- Tabs with AutoYes on show `»` between the state and the name in the sidebar.
- The "Popup when done" notification now comes from MornDeck itself instead of Script Editor, so clicking it opens nothing. The first popup asks for macOS permission to show MornDeck notifications; manage it in System Settings → Notifications → MornDeck. After upgrading, run "Test sound and popup" once to answer that question. If MornDeck cannot show it (a build from source, or not allowed), mdeck shows it through Script Editor as before, and the test says why.

## 0.4.4

### Added

- `mdeck hooks plugin` (or `p` on the Claude Code row in the settings) installs the claude hooks as a Claude Code plugin from a local marketplace in `~/.mdeck/claude-plugin`, and removes them from `settings.json`. Use it when an organization policy (`strictPluginOnlyCustomization`) makes Claude Code skip hooks in `settings.json`. `mdeck hooks settings` switches back; `x` on the row and `mdeck uninstall` remove the plugin too. Running claude sessions load the plugin at their next start (or `/reload-plugins`). The default is unchanged.
- The settings screen and `mdeck doctor` detect organization settings that stop Claude Code hooks (`strictPluginOnlyCustomization`, `allowManagedHooksOnly`, `disableAllHooks`) and say whether the plugin helps.
- A tab where claude or copilot has been running for 20 seconds without any hook arriving shows `no hooks` in the sidebar, and `mdeck doctor` lists it. Codex tabs are left out because Codex reports only after the first instruction.
- When `open_tab` or a wait times out on such a tab, the result has a `hint` that names the cause when it is known.

### Fixed

- If the claude hooks are installed both in `settings.json` and as the plugin, each event is counted once: the hook says which source it came from, and the server drops a copy of the same event from the other source that arrives within 5 seconds. Repeated events from the same source still count.

## 0.4.3

### Changed

- **Compatibility:** `send` to a tab whose agent is asking (state `waiting`) is refused with the new error code `tab_waiting`, which carries the `question` and `options`. It used to type the text and Enter into the prompt, which could confirm the selected option. Answer with `choose`, or pass `force: true` (`mdeck send --force`) to type into the prompt anyway.

## 0.4.2

### Added

- Codex tabs report their state again. Codex runs hooks in a background server, so the tab's environment never reached them; the server now finds the tab from the session id and the working folder, and treats a Codex tab as ready once its input prompt has been on screen for a moment. The Codex hooks are updated to v3 when the server starts; Codex then asks you to review the changed hooks, and skips them until you trust them (`/hooks`). The v3 hook reports every Codex session on the Mac to the local server, which ignores the ones that are not in a tab.
- `mdeck doctor` prints the client and server versions, the hook status and whether hooks reach the server.
- `mdeck mcp install` registers the MCP server with Claude Code, Codex CLI and GitHub Copilot CLI (`mdeck mcp uninstall` removes it; `mdeck uninstall` does too).
- `mdeck guide` prints `docs/agent-guide.md`, a guide written for AI agents that control mdeck.
- `mdeck tabs`, `mdeck send <tab> <text>` and `mdeck wait <tab> [seconds]`.
- The tab a call comes from is protected: `list_tabs` marks it with `self: true`, and `send`, `press_keys`, `choose` and `close_tab` on it fail with the new error code `self_tab` unless `force` is true. `close_tab` by owner skips it and reports `skipped_self`.
- "Test sound and popup" and "Test webhooks" in the settings send a real test notification and show the result: whether the sound played, whether macOS blocks the popup and how to allow it, and the HTTP status of each webhook. Webhook tests are sent as `{"event": "test"}`.

### Changed

- `Enter` on an installed hook reinstalls it again (0.4.0 made it remove the hooks, which was easy to do by accident and left the sidebar without any state). Remove hooks with `x`.
- `answer` is null while the state is `waiting` or `blocked`; it used to hold the previous reply.
- `choose` confirms Codex menus that only move the cursor on a number key. AutoYes does the same, so it now answers Codex Yes / No menus it used to leave open.
- Over MCP, `send` and `choose` wait 90 s by default (was 120 s) and `open_tab` 50 s (was 60 s), so the call returns before the client gives up.
- Until the first screen attaches, a new server is 160x50 (was 80x24), so agents do not wrap their output as much.
- MCP tool descriptions explain every state, the `options` fields and `expect_seq`.

### Fixed

- A prompt you sent, wrapped over several lines, could come back as `options` on a `done` result.
- A Codex tab kept its state after Codex exited.

## 0.4.1

### Added

- `mdeck restart` restarts the server on the installed version, for example after `brew upgrade`. It also works against a 0.3.x server.

### Fixed

- After a server restart, a tab could forget its agent conversation and not resume it on the next restart. The hook that reports the old agent process ending could arrive after the resumed conversation started, and was taken as the end of that conversation.
- A resumed conversation is now remembered from the moment the server starts, not only once the agent reports in.

## 0.4.0

### Added

- `mdeck kill` stops the server and every tab. `mdeck uninstall` also removes the hooks.
- Hooks can be removed from the settings (`Enter` on an installed agent).
- "Usage gauge" in the settings turns the usage gauge off; while off, MornDeck reads no token and calls no usage API.
- `mdeck --licenses` prints the licenses of the bundled libraries. The same text ships as `THIRD_PARTY_LICENSES` in the app and the release.
- `mdeck --help`, `-h` and `-V`.
- `CLAUDE_CONFIG_DIR` and `CODEX_HOME` are honored for the hooks and the codex gauge.
- `add_webhook` returns a `warning` for an `http://` URL that is not on this Mac.
- English README.

### Changed

- The screen, the API error messages and the MCP tool descriptions are now in English.
- The `Enter` key on an installed hook now removes it instead of reinstalling it.
- A request that is not valid JSON gets `{"ok": false, "error": {"code": "invalid", ...}}` instead of a string `error`.
- An empty `tab` argument is `invalid`; it used to match the first unnamed tab.
- External commands (`curl`, `security` and others) run by absolute path, and `curl` ignores `~/.curlrc`.
- The claude gauge is read only when the claude config folder exists.

### Fixed

- Installing hooks replaced a symlinked `settings.json` with a regular file and could widen its permissions. The link and the permissions are now kept, and the original content is saved once as `.mdeck-bak`.
- `events.log` recorded webhook URLs in full. They are now logged only up to the host, and curl receives the URL through a private file instead of its arguments.
- A very small terminal made the screen panic in a loop.
- The codex gauge could not read a session log whose last 512 KB started in the middle of a character.
- The usage gauge fill crossed the "now" line while under pace.
- Server panics are now recorded in `events.log`.
- A server started from an ssh session could not restart itself after an update.

## 0.3.3

- Hooks from another conversation inside a tab no longer change the tab's state or reply.
- `/clear` no longer counts as the end of the session.
- Log lines written at the same time no longer mix.

Earlier versions have no notes; see the commit history.
