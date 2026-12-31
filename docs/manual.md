# MornDeck manual

English | [日本語](manual.ja.md)

How to install and use MornDeck is in the [README](../README.md). This page has the details.

## macOS

Other tools are also called `mdeck` (Markdown slide tools on crates.io, npm and PyPI). MornDeck is unrelated to them, so install it with the tap name (`tsukumistudio/tap`). Two commands with the same name cannot be installed together.

The sidebar tells you when a new version is out. Update with "Check for updates" in the settings; it also restarts the server on the new version. After a plain `brew upgrade --cask morndeck`, the old server keeps running until you run `mdeck restart`. Either way the tabs come back and the agents resume their conversations.

### Sessions in the menu bar

On macOS 13 or later, run `app/menubar/install.sh` from the repository root. Building the helper requires Xcode or Command Line Tools.

- At login the helper starts watching the default local mdeck server. While the server is running, the menu bar shows working tabs / total tabs. Running shell commands count as work.
- Click the icon to search by tab name, agent or folder. “Needs input” includes questions, startup prompts and sign-in requests.
- Click a row to open that conversation in your browser or click “MornDeck” to open the list. Both links use the default localhost port 8765.
- A warning replaces the count after two seconds without a response. The helper only requests `list_tabs` over the local socket. It never starts the server or marks a tab as read.
- Run `app/menubar/install.sh uninstall` to remove the helper and its login item.

## Windows

`mdeck.exe` runs natively and is signed (Azure Artifact Signing). winget is under review and does not work yet; once it is accepted, `winget install TsukumiStudio.MornDeck` will install it and add the `mdeck` command to PATH (in newly opened terminals).

- It needs Windows 10 version 1809 (build 17763) or later, or Windows 11, on x64 or arm64.
- The tabs run PowerShell 7 (`pwsh`) if it is installed, otherwise Windows PowerShell. Set `MDECK_SHELL` to use another shell (`SHELL` is not used on Windows: OpenSSH sets it to `cmd.exe` in ssh sessions). Install claude, codex and copilot in Windows.
- Keep `mdeck.exe` in a folder with no spaces in its path, and put it there before you first run it: the hooks call it by that path. If you move it later, run `mdeck kill`, then `mdeck`, and press `Enter` on each row under "Hooks" in the settings.
- MornDeck wraps the PowerShell prompt so that it reports the current folder (OSC 7); the prompt looks the same. MornDeck uses that folder to match codex to its tab and to reopen tabs where they were.
- Closing the window keeps the tabs running; run `mdeck` again to come back to them.
- Popups appear as Windows notifications from "MornDeck". There are no completion sounds on Windows.
- "Check for updates" downloads the zip for your PC from the latest release in a new tab, moves the running `mdeck.exe` aside as `mdeck.old-<number>.exe` (removed on the next update), puts the new one in its place and restarts the server. The tabs come back and the agents resume their conversations, but the screen reconnects after a moment (Windows cannot swap a running server in place).
- Until 0.5.23, `mdeck.exe` ran MornDeck inside WSL. The Windows version does not take over those tabs; run `mdeck kill` with the old `mdeck.exe` first if you want to stop them.

## Linux

Each release on GitHub (from 0.5.0) has `mdeck-<version>-linux-x86_64.tar.gz` and `mdeck-<version>-linux-aarch64.tar.gz`, each with a `.sha256` file. The binary is statically linked, so it runs on any distribution (x86_64 or aarch64).

- `curl` is needed for webhooks, update checks and the usage gauge. Popups use `notify-send` (package `libnotify-bin` on Debian and Ubuntu); without it there are no popups. There are no completion sounds.
- Put `mdeck` in its final place before you first run it: the hooks call it by that path. If you move it later, run `mdeck kill`, then `mdeck`, and press `Enter` on each row under "Hooks" in the settings.
- To update, download the new tarball and run the same `install -D -m 755 …` command with it (plain `cp` fails with "Text file busy" while the server runs), then run `mdeck restart` (the tabs come back). The sidebar tells you when there is a new version.
- On Windows, use the Windows version (see above). The tarball also works inside WSL, with the agents installed in WSL, but the tabs stop when WSL shuts down.
- The Linux version is tested on Ubuntu (x86_64 and aarch64) in CI: the server, tabs, hooks, the API and restarts. Popups, the look in different terminals and desktops, and the agents on other distributions have not been checked on a real machine yet.

## Basic controls

Press `F12` (fn+F12) to open the sidebar menu. Choose with `↑` `↓` (or `k` `j`) and press `Enter` to act. `F12` again closes whatever is open.

| Key | Action |
| --- | --- |
| `↑` `↓` | Select a tab (the tab shows while you move) |
| `Enter` | Return to the selected tab, or run the selected item ("Config", "Exit", "+") |
| `c` | Settings ("Config") |
| `e` | Close the screen ("Exit"; tabs and the server keep running) |
| `s` | Toggle Name and Execution order (saved as “Tab order” in Config) |
| `p` | Show or hide the unread preview on the right (the same as "Unread preview" in the settings; saved) |
| `F12` | Close the menu |

`Shift+F12` hides and shows the sidebar.

Open a new tab with "+" at the end of the tab list. The mouse works too: click a tab to switch, drag the sidebar border to resize, and scroll in a tab. Text you drag over in a tab is copied to the clipboard when you release. In agent (claude, codex, copilot) tabs, the line breaks the agent inserted at the screen width are joined (breaks before blank lines and list items stay).

The settings cover updates, installing and removing hooks, the sidebar width, tab order, the usage gauge, clickable links, the completion preview, the unread preview and its width, the notification sound and popup, and webhooks. "Test sound and popup" sends a real test. The popup comes from MornDeck: the first one makes macOS ask whether to allow MornDeck notifications (System Settings → Notifications → MornDeck), and clicking a popup brings the terminal app showing MornDeck (Terminal, iTerm2, Ghostty and others) to the front and shows that tab. If the screen is in a terminal MornDeck does not know, only the tab is switched; if it is over SSH, clicking does nothing. It needs the MornDeck.app from Homebrew; a build from source, or a Mac where macOS does not allow it, shows no popup (the reason goes to the event log). Selecting a webhook shows "Edit", "Test" and "Delete"; pick one with `←` `→` and press `Enter`. "Test" sends a test event to that webhook only, and "Delete" asks again before removing it.

While there are unread tabs (finished but not looked at yet, other than the one on screen), a column on the right lists them with their names and the last lines of their screens (above the input box). Clicking one switches to it. Unless you set a width, the column takes a quarter of the screen (24 to 48 columns). Drag its left border, or use `←` `→` on "Unread preview width" in the settings, to change it; the width is saved (`Enter` on that row goes back to fitting the screen). When the tab would be left with fewer than 40 columns, the column shrinks, and it is left out if it cannot get 16 columns. The tabs are resized when the column appears or goes away. Turn the column on or off with "Unread preview" in the settings (on by default) or with `p` while the `F12` sidebar menu is open; the choice is saved.

A tab becomes read when it is shown on screen, or when the API (including MCP) calls `send`, `press_keys`, `choose`, `get_answer` or `get_screen` on it. `list_tabs` does not mark tabs as read.

## Tab settings

> **To change a tab's settings, press `F12`, select the tab, and press `→` (right arrow).** While a tab is selected, the sidebar shows `⚙` on it and the bottom bar shows `→ Menu`. `Enter` only returns to the tab; the menu ("Settings for <tab>") opens with `→`. Right-clicking the tab does the same.

The menu has:

| Item | Change with |
| --- | --- |
| Name | `Enter`, type, `Enter` (empty clears it) |
| Webhook (`owner`) | `←` `→` |
| AutoYes | `←` `→` (the sidebar marks AutoYes tabs with `»` before the name) |
| Delete tab… | `Enter`, then choose "Delete" |

### Folder groups

The sidebar groups tabs by the folder they are in. Inside a git repository, the group is the repository's top folder. After a `cd` in a tab, the tab moves to its new group within about a second. The group follows the folder of the tab's shell, so a `cd` inside an agent (claude and others) does not move the tab: it stays with the folder the agent was started in. A folder that becomes a repository later (`git init`) turns into its group within about 10 seconds. Only folders with two or more tabs get a heading. With nothing to separate (one group, or every tab in its own folder), no headings are shown.

- A heading reads `▾ folder-name`. When two folders share a name, the parent is added, as in `work/app`; if the parents match too, more of the path is added until the headings differ (`x/a/app` and `y/a/app`).
- Click a heading, or select it with `F12` and press `Enter` or `→`, to collapse or expand the group. A collapsed heading reads `▸ folder-name (number of tabs)`.
- A collapsed heading shows `●` when a tab inside is Unread, and the tab's mark when one is asking for approval or needs a login. The tab on screen stays visible under its heading even when the group is collapsed.
- Press `F12` then `s`, or use `←` and `→` on “Tab order” in Config. The choice survives a restart.
- On the Web, select Newest (default), Name or Execution above the tab list. The browser remembers your choice. Unread tabs are highlighted in place. The time updates when you send a request or the agent responds. While work is in progress, the list and chat header also show elapsed time.
- Name (default) lists single tabs first, followed by groups in folder hierarchy order. Single tabs and tabs within each group sort by name, ignoring case. Unnamed tabs use their title.
- Execution puts working agents and shells running commands first. Within each set, the most recently used tabs come first. Input and API reads of answers or screens update `last_used`. Each folder stays together and ranks alongside single tabs by its first tab. Ties use the Name rules.
- Groups start expanded. Collapsing is not saved, so all groups are expanded again after `mdeck restart`.
- Groups are made automatically; you cannot create, remove or rename them. The commands, the API and MCP have no group operations either (in `list_tabs`, each tab's `cwd` is the folder it is in and `group` is its group's folder; tabs are listed in the sidebar's order).

When the shell in a tab ends (`exit` and so on), the tab closes.

`mdeck kill` stops the server and every tab. The tab list is saved and comes back the next time you run `mdeck`. `mdeck restart` does both at once.

Resuming a conversation does not restore an open choice menu. `mdeck tabs` marks interrupted questions. The tab in `server_started`, `list_tabs` and `get_answer` carries `interrupted_choices: true` until work resumes.

Ask the agent to repeat the question in the same conversation before choosing. Discard old option numbers. For tabs saved by 0.5.56 and earlier, MornDeck can only detect an unanswered `AskUserQuestion` at the end of a Claude transcript.

### After logging in again (macOS)

Logging out does not stop the server and its tabs: they are left in the login session that has ended. Inside those tabs, name lookups (DNS), GUI apps (anything that opens a window) and the keychain do not work. The bottom of the sidebar then shows `! old login session`, and `mdeck doctor` shows `session LOST`.

- Run `mdeck restart` in a terminal of the current login session (on the Mac's screen, or over ssh): the server saves its tabs and stops, and a new server starts in the current session. Agent conversations resume; commands running in tabs stop. Running it from inside one of the stranded tabs cannot move the server (it says so and restarts the server as before).
- Run `mdeck recover install` once, and at each login a LaunchAgent (`~/Library/LaunchAgents/studio.tsukumi.MornDeck.recover.plist`) runs `mdeck recover`. If the server was left behind, it checks every 10 seconds and moves the server once it has seen no busy tab twice in a row (busy: an agent that is working, or a shell running a command such as a build). It waits as long as that takes. If the server was not left behind, it does nothing. It logs to `~/.mdeck/recover.log`.
- The codex daemon (the codex under `~/.codex/packages/app-server-daemon/`, which codex tabs ask to run commands and GUI apps) also outlives the logout. While one started before the current login is still running, codex tabs cannot look up names or reach the GUI even after the server has moved. The sidebar then shows `! codex in old session`, and `mdeck doctor` shows a `codex` line. `mdeck restart` and `mdeck recover` stop the tabs, then that daemon (and its children), and start the server and tabs again; the codex tabs that come back start a new daemon in the current session. Codex used outside the tabs (the ChatGPT app and so on) has to reconnect too.
- `mdeck recover` run by hand waits and moves the server the same way. `mdeck recover uninstall` (and `mdeck uninstall`) removes the LaunchAgent.

## Hooks

MornDeck learns each agent's state through its hooks. Install them from the settings (`F12`, `c`, Hooks, `Enter` on each agent). `mdeck hooks install` does the same for claude from the command line.

Deleting the working directory can prevent Codex from starting a hook. If the prompt returns with `Hook failed`, MornDeck recovers the reply only when the session log ends with a completion for the current turn. On restart, Codex uses the tab's directory unless you specified one with `-C` or `--cd`.

| Agent | Where |
| --- | --- |
| claude | a Claude Code plugin, `mdeck@mdeck`, installed from `~/.mdeck/claude-plugin` |
| codex | `~/.codex/hooks.json` (`$CODEX_HOME/hooks.json` if set) |
| copilot | `~/.copilot/hooks/mdeck.json` (used only by MornDeck) |

- For claude, mdeck runs `claude plugin` to add the plugin. Claude Code then records it in `settings.json` (`enabledPlugins`, and `extraKnownMarketplaces` with the path of `~/.mdeck/claude-plugin`) and under `~/.claude/plugins/`, and reads the plugin in place from `~/.mdeck/claude-plugin`. If you sync `settings.json` to other machines, consider `mdeck hooks settings`. If that fails (no `claude` command, an organization that limits marketplaces), it writes the hooks to `~/.claude/settings.json` (`$CLAUDE_CONFIG_DIR/settings.json` if set) instead and shows why; `mdeck doctor` repeats the reason, and the server does not retry on every start.
- `mdeck hooks settings` (or `s` on the Claude Code row) uses `settings.json` instead of the plugin, and mdeck keeps that choice. `mdeck hooks plugin` (or `p`) goes back to the plugin.
- Hooks already in `settings.json` from an earlier version move to the plugin when the server starts. mdeck removes them from `settings.json` only after the plugin is enabled; if the plugin cannot be installed they stay where they are. If both end up installed, mdeck counts each event once.
- Claude Code loads plugins when it starts, so a running claude session reports again only after a restart (`mdeck restart` restarts every tab) or `/reload-plugins` in it.
- When mdeck itself writes `settings.json`, `hooks.json` or `mdeck.json`, it adds only MornDeck's hooks; other settings are kept. The file is reformatted, and the content from before the first change is kept as `<file name>.mdeck-bak`.
- When the hook format changes, the server rewrites installed hooks to the new format when it starts, and rewrites the plugin files if they changed or went missing.
- The claude and copilot hooks do nothing outside a MornDeck tab. Codex runs hooks in a background process that cannot tell which tab a session is in, so while the MornDeck server runs, the codex hook sends the hook events of every Codex session on this Mac (including the Codex desktop app) to the local socket. The server uses the sessions it can match to a tab, and neither keeps nor logs the rest.
- Codex asks you to review hooks when they are installed or changed. Until you trust them in Codex (`/hooks`), Codex skips them and the tab shows no state.
- `CLAUDE_CONFIG_DIR` and `CODEX_HOME` (absolute paths) are read from the environment of the server, that is, of the shell that first ran `mdeck`. `mdeck hooks` and `mdeck uninstall` read them from the shell they run in. On macOS the claude gauge always reads the default keychain item, whatever `CLAUDE_CONFIG_DIR` says; on Linux it reads `.credentials.json` in the claude settings folder (`~/.claude`, or `$CLAUDE_CONFIG_DIR`).
- To remove the hooks, press `x` on the agent's row in the settings, or run `mdeck uninstall`. `Enter` on an installed row reinstalls them.
- If the sidebar shows no state, run `mdeck doctor`: it prints the versions, how the hooks are installed, whether any hook has reached the server and what to do if none has, and the tabs where an agent runs but no hook has arrived (the sidebar marks those `no hooks`).

### Organization settings (Claude Team and Enterprise)

An organization can manage Claude Code settings for its members. Two of them affect MornDeck:

- `strictPluginOnlyCustomization` with `"hooks"`: Claude Code skips hooks in `settings.json` but runs hooks from plugins. The plugin, mdeck's default, works. If the hooks are in `settings.json`, the settings screen shows "blocked by org policy" and `mdeck doctor` names the setting; `mdeck hooks plugin` fixes it.
- `allowManagedHooksOnly` or `disableAllHooks`: Claude Code runs no hooks from users or plugins. mdeck cannot show claude state.

mdeck reads these from Claude Code's cached server-managed settings (`~/.claude/remote-settings.json`), `managed-settings.json` and `settings.json`. A policy delivered as an MDM profile is not detected, but the plugin works the same way.

## Links

URLs in a tab (plain `http://` / `https://` text, also across wrapped lines, and the links apps print with OSC 8) are drawn in light blue, and the one under the mouse is underlined (dim gray text turns blue only under the mouse). Pointing at one also shows "Open link: Click" next to it. Clicking it opens it in the default browser (on WSL, the Windows one), and the link flashes. Dragging to select text does not open it. Cmd+click (on macOS), Ctrl+click and Option+click open it too. On macOS, paths of files and folders on the screen (absolute, `~/`, or relative to the tab's folder, also with a line number such as `:12`, with Japanese names, or written right next to Japanese text) become links too when they exist. Pointing at one shows "Show in Finder: Click"; clicking a file shows it in Finder, and clicking a folder opens it (`.app` bundles and executable files are only shown, never launched). "Clickable links" in the settings turns this off.

## Completion preview (zsh)

In zsh tabs, the candidates `Tab` would offer are shown in a dim color while you type: the rest of the word after the cursor and, when there are several, a list on the line below (`+12` counts the ones that do not fit).

- `→` or `Tab` accepts the text shown after the cursor. In the middle of a line `→` moves the cursor as before.
- When no text is shown after the cursor (nothing to offer, or only the list below), `Tab` is zsh's own completion, or whatever you bound to it. After that the preview stays away until you type the next character, so pressing `Tab` again goes through zsh's candidates.
- A candidate that is only shown is not part of the line: `Enter` runs just what you typed.
- Nothing is shown for arguments of commands without a completion definition, or inside quotes.

Your `.zshrc` and other files are not changed. The tab's zsh starts from `~/.mdeck/shell/zsh/` through `ZDOTDIR`, which is put back at once, and the preview loads after your `.zshrc`. Inside tabs, completion is set up even if you never call `compinit`, and it ignores case (`cd ~/desk` → `~/Desktop/`) unless you set a `matcher-list` yourself. On each key, zsh's completion runs in a background process to collect the candidates; the next key stops the previous one. If you use zsh-autosuggestions, the preview is not loaded.

"Completion preview" in the settings turns it off, from the next tab you open. Tabs running bash, fish or PowerShell do not show it.

## Usage gauge

If Claude reports a separate Fable weekly allowance, both the terminal and Web show it in a Fable row. Click the gauges at the bottom left, or tap the bottom strip on a phone, to see reset times.

The bottom of the sidebar shows how much of the weekly limit (claude, codex) and the monthly limit (copilot) you have used. If your Claude plan has a 5-hour limit, a `Claude 5h` gauge below the weekly one shows the share used and the time until it resets (for example `Claude 5h 42% 2h13m`). For this, MornDeck reads:

| Agent | What it reads | Where it is sent |
| --- | --- | --- |
| claude | The OAuth token in the keychain item `Claude Code-credentials` (Linux: `~/.claude/.credentials.json`) | `api.anthropic.com/api/oauth/usage`, every 5 minutes |
| copilot | A token from `COPILOT_GITHUB_TOKEN` / `GH_TOKEN` / `GITHUB_TOKEN`, the keychain item `copilot-cli`, or `~/.copilot/config.json` | `api.github.com/copilot_internal/user`, every 5 minutes |
| codex | Every 5 minutes, the session logs in `~/.codex/sessions` (`$CODEX_HOME/sessions` if set) | Nowhere |

- Tokens go only to the hosts above. They are not stored or logged.
- Turn off "Usage gauge" in the settings and MornDeck reads no token or log and calls neither API.

Apart from these two, MornDeck connects out only to check for a new version (`github.com`) and to webhooks you register. It sends no usage data.

"Automatic update checks" in Config is on by default: MornDeck checks one minute after the server starts and then daily. Turn it off to stop automatic checks; "Check for updates" still works. Turning it back on checks right away. The setting is saved in `~/.mdeck/config.json`.

## AutoYes

Turn on AutoYes in a tab's menu and MornDeck answers Yes to Yes / No permission prompts.

- It also answers Yes to prompts for deleting files or running `git push`. Turn it on only in tabs whose work you trust.
- It answers only permission prompts: every option starts with `Yes`, `No`, `Allow`, `Always allow`, `Cancel`, `Deny` or `Decline` (in English), and one of them declines. It picks the first `Yes`, or else `Allow` (this time only, as in codex's Computer Use prompt). It never picks `Allow for this session` or `Always allow`.
- With the claude hooks installed, it leaves questions and plan approvals to you. Without hooks, or with codex and copilot, it cannot tell them apart and answers any such menu.
- When a tab has finished (also one on screen) and its input box shows a suggestion (dim text, such as the one claude adds to "type OK to continue") containing the word `OK`, MornDeck types that suggestion and sends it. When the text you typed yourself is exactly `OK`, it only presses Enter. An OK inside a word (`BOOK`, `OKAY`) does not count.
- Webhooks receive `choices` when AutoYes leaves a question for you. Automatic answers (`auto_yes`) go only to `subscribe`.

## API

```bash
mdeck api '{"cmd":"open_tab","name":"work","cwd":"/path/to/repo","agent":"claude"}'
mdeck api '{"cmd":"send","tab":"work","text":"fix the tests"}'
```

`tab` is a tab name or id. Arguments marked `?` are optional.

Each tab has an id: 8 lowercase letters and digits starting with a letter, such as `k3x9q2ab`. It is unique among open tabs, stays the same across `mdeck restart`, and is what `list_tabs`, webhooks and `MDECK_TAB` carry. Tabs from versions before 0.5.29 used numbers. They get an id on the first start of 0.5.29, and keep their old number as `legacy_id` (in `list_tabs`, events and webhooks). During the transition, `tab`, `caller`, `except` and `MDECK_TAB` still accept that number; switch scripts to the name or the id. New tabs have no number.

| Command | Arguments | Action |
| --- | --- | --- |
| `list_tabs` | | List tabs. `busy` is true while the tab is at work (its agent is working, or its shell is running a command) |
| `open_tab` | `cwd`, `name?`, `owner?`, `agent?`, `args?`, `run?`, `yolo?`, `auto_yes?`, `wait?`, `timeout_ms?` | Open a tab. `agent` is `claude` (default), `codex` or `copilot`. With `run`, runs that command instead |
| `close_tab` | `tab` or `owner`, `force?` | Close a tab. With `owner`, closes every tab of that owner |
| `update_tab` | `tab`, `name?`, `owner?`, `auto_yes?` | Change a tab's settings |
| `send` | `tab`, `text`, `wait?`, `request_id?`, `force?`, `timeout_ms?` | Type the text, press Enter and wait for the reply |
| `press_keys` | `tab`, `keys`, `force?` | Send raw keys |
| `choose` | `tab`, `n`, `wait?`, `force?`, `timeout_ms?` | Pick an option by number |
| `get_answer` | `tab`, `timeout_ms?` | The current reply and options. With `timeout_ms`, waits until a reply or options appear |
| `get_screen` | `tab` | The text on the screen |
| `subscribe` | | Stream events (tabs opened and closed, state changes, options, AutoYes), one JSON object per line |
| `list_webhooks` | `owner?` | List webhooks |
| `add_webhook` | `url`, `owner?`, `headers?` | Add a webhook |
| `remove_webhook` | `url`, `owner?` | Remove a webhook |
| `test_webhooks` | `url`, `owner?` | Send a test event to one webhook |
| `list_inputs` | `since?`, `owner?`, `tab?`, `limit?` | What was typed into the tabs (see [Input log](#input-log)) |

Tabs carry the agent's `model` and `effort` (`null` when unknown; Copilot CLI is always unknown).

`yolo: true` starts the agent with no permission prompts and no sandbox (`claude --dangerously-skip-permissions` and the like). The agent can then run anything, so use it only where damage does not matter.

Commands that wait return this shape:

```json
{"ok": true, "tab": {...}, "state": "done", "seq": 3, "answer": "Fixed.", "timed_out": false}
```

| Key | Meaning |
| --- | --- |
| `state` | `done`: `answer` is the reply. `waiting`: read `question` and `options`, then answer with `choose` (for codex prompts that send no hook, such as the Computer Use permission, `question` is `{"prompt": ..., "details": [...]}` read from the screen). `blocked`: a startup prompt stopped the agent. `auth_required`: the agent needs `/login` (or `codex login`); `question` holds the error. Otherwise `starting`, `idle`, `working`, or `null` when no agent runs in the tab |
| `seq` | A number that goes up with each reply. `send` returns the number its reply will have as `expect_seq` |
| `timed_out` | `true`: call `get_answer` with `timeout_ms` to keep waiting |

On failure a command returns `{"ok": false, "error": {"code": "...", "message": "..."}}`. `code` is one of `invalid` (bad arguments), `no_such_tab`, `busy` (the agent is working), `not_ready` (the agent is starting), `tab_waiting` (the agent is asking; answer with `choose`), `not_found`, `self_tab` (the tab the caller runs in), `failed`, `unknown_cmd`.

While the version is 0.x, the arguments and results of the API and MCP may change. Changes are listed in the [CHANGELOG](../CHANGELOG.md).

## Using it from AI agents

Claude Code, Codex CLI, GitHub Copilot CLI and other MCP clients can open tabs, send instructions to the agents in them and wait for the replies.

```bash
mdeck mcp install   # register the MCP server with the agent CLIs that are installed
mdeck guide         # print the guide for agents
```

[agent-guide.md](agent-guide.md) is written for the agent to read: how to connect, the basic flow, what each state means, how to wait, and what each error means. An agent with a shell can also use `mdeck tabs`, `mdeck send <tab> <text>` and `mdeck wait <tab>` without any setup.

mdeck refuses to send to, choose in or close the tab the caller runs in (error `self_tab`) unless `force` is true.

## MCP

The tools are the API commands (except `subscribe`). `mdeck mcp install` writes the configuration below.

```json
{"mcpServers": {"mdeck": {"command": "/opt/homebrew/bin/mdeck", "args": ["mcp"]}}}
```

On an Intel Mac the path is `/usr/local/bin/mdeck`.

From another machine, start it over ssh:

```json
{"mcpServers": {"mdeck": {"command": "ssh", "args": ["<user>@<host>", "/opt/homebrew/bin/mdeck", "mcp"]}}}
```

A key that can use MCP can run anything on that Mac (see [Security](#security)). To limit the key to `mdeck mcp`, prefix it with `command=` in `~/.ssh/authorized_keys` on the Mac:

```
restrict,command="/opt/homebrew/bin/mdeck mcp" ssh-ed25519 <public key>
```

## Input log

"Input log" in Config is on by default. MornDeck records inputs from all tabs as JSON lines in `~/.mdeck/logs/inputs-YYYY-MM-DD.jsonl` (Japan time, UTC+9). Turn it off to stop writing immediately. The setting is saved in `~/.mdeck/config.json`. `list_inputs` can still read existing entries until they expire.

| `kind` | What counts as one input | Kept |
| --- | --- | --- |
| `typed` | A line typed on the screen, when Enter is pressed (single keys are not recorded; pastes count as part of the line) | `text` |
| `send` | `send` | `text` |
| `choose` | `choose` | `question` (the question or the permission asked, when known) and `choice` (the option picked) |
| `press_keys` | `press_keys` | `text`: key names such as `Esc`, `Enter`, `Down`, `Ctrl+C`, and typed characters |

- Text is one line, cut at 200 characters.
- Values that look secret become `***`: URL queries and fragments, `user:pass@` in URLs, the word after `Bearer` or `Basic`, the value of `token=`, `password:`, `API_KEY=` and the like, tokens of known shapes (`sk-`, `ghp_`, `xoxb-` and others), long runs of letters and digits, and PEM keys.
- On macOS and Linux, input in canonical mode with echo disabled (for example, `stty -echo`) is recorded with `hidden: true` and no text.
- On Windows, text is kept only for a typed line that matches new text at the original cursor on the same screen row before Enter. Masked text, wrapping, editing and late redraws can leave only `hidden: true`. `send`, `choose` and `press_keys` also record only metadata and `hidden: true` on Windows.
- Files older than 7 days (counting today) are removed at startup and when a new day begins, even with logging off. A day's file stops growing at 4 MB.
- AutoYes answers are not recorded.

`list_inputs` (API and MCP) returns the inputs after `since` (unix seconds, not included), oldest first. `owner` and `tab` (id or name) narrow the list, and `limit` caps it (default 200, at most 2000). Each `time` is unique, so when `more` is `true`, call again with `since` set to the last `time`.

```json
{"ok": true, "more": false, "inputs": [
  {"time": 1797262879.827, "at": "2026-12-15T00:41:19+09:00", "tab": "k3x9q2ab", "name": "work", "owner": "mytool", "kind": "send", "text": "fix the tests"},
  {"time": 1797262901.512, "at": "2026-12-15T00:41:41+09:00", "tab": "k3x9q2ab", "name": "work", "owner": "mytool", "kind": "choose", "question": "Bash: cargo test", "choice": "Yes"},
  {"time": 1797262950.004, "at": "2026-12-15T00:42:30+09:00", "tab": "k3x9q2ab", "name": "work", "owner": "mytool", "kind": "typed", "text": "export API_KEY=***"},
  {"time": 1797262990.117, "at": "2026-12-15T00:43:10+09:00", "tab": "k3x9q2ab", "name": "work", "owner": "mytool", "kind": "typed", "hidden": true}
]}
```

## Web

- Click the terminal icon next to the bell to open the mdeck screen. This shares the active tab, input and size with other attached terminals. Use F12 for the menu. Back to tabs disconnects the screen and leaves the tabs running.
- Start mdeck and open [localhost](http://localhost:8765/) as the server user on macOS or Linux.
- On another computer or phone, sign in to the same Tailscale account. Run `mdeck web on` once on the host and open the HTTPS address in a browser. On a Windows host use this route locally too.
- Run `mdeck web` to see the addresses or `mdeck web off` to remove only the VPN route.
- Browser access lets you run commands on the host. The gateway refuses Funnel, tagged devices and other accounts.
- Search for a tab, agent or folder. Filter by activity or pending questions. Each tab has its own link. Drafts stay in memory while the page is open.
- Click the bell to choose question and completion alerts. Notifications require the page to stay open and running.
- New tabs default to AutoYes off. Type the tab name to close another owner's tab.
- For claude and codex tabs, the full conversation is read from the agent's own session log (`~/.claude/projects/`, `~/.codex/sessions/`). It is only read, never written, and secret-looking values are masked as in the [input log](#input-log). Other tabs show what `~/.mdeck/app/chats/` and the input log hold.
- Use + to open a tab. Shell output appears in chat. Each tab holds up to 20 results of about 32 KiB each in memory until restart.
- Codex can ask questions while it works. Find them under “Needs input”. Tap a suggestion to add it to your draft, edit it or write your own reply, then press Send.
- You can send follow-ups while an agent works. Answer any visible choices first.
- In Tab settings, edit the name, webhook owner and AutoYes.

The HTTP API is described in [api/README.md](../api/README.md) (Japanese).

## Webhook

MornDeck POSTs JSON to the registered URLs at these moments. When the URL cannot be reached or answers 5xx, it sends again up to 3 times (after 5, 15 and 45 seconds). Each notification has an `event_id` that stays the same when sent again, and `attempt` counts the tries.

| When | JSON |
| --- | --- |
| The agent finished a reply | `{"event": "state", "state": "done", "tab": {...}, "answer": "...", "seq": 3}` |
| The agent is waiting for a choice (including AutoYes tabs) | `{"event": "choices", "tab": {...}, "question": {...}, "options": [{"n": 1, "label": "Yes", "selected": true}]}` |
| The server started (first start, `mdeck restart`, first start after an update) | `{"event": "server_started", "reason": "restart", "version": "0.5.3", "previous_version": "0.5.2", "owner": null, "resumed": 20, "tabs": [{...}]}` |
| The agent needs to log in again | `{"event": "state", "state": "auth_required", "tab": {...}, "error": "authentication_failed", "message": "Login expired · Please run /login"}` |

`auth_required` is sent once per tab until the agent finishes a reply again, and it always shows a popup (whatever the popup setting). MornDeck finds it from the claude hook (`StopFailure` with a login error) and, without a hook, from the screen: claude's `Login expired ·`, `Not logged in ·` and `Invalid API key ·` lines and codex's `Your access token could not be refreshed`. Only the lines near the bottom of the screen count, so an old error left above a later reply does not; when the error is gone from there, the tab goes back to idle. Other claude API errors (rate limits and so on) end the turn as `done` with the error as the answer.

`server_started` has `reason` `first_start` (MornDeck never ran on this Mac), `updated` (first start of a new version; `previous_version` is the old one, or `null` before 0.5.3) or `restart`. `resumed` counts the tabs whose agent was resumed. A per-owner webhook gets only that owner's tabs (with `owner` set), so a tool can check that its tabs came back.

```bash
mdeck api '{"cmd":"add_webhook","owner":"mytool","url":"https://example.com/hook","headers":{"Authorization":"Bearer ..."}}'
```

With `owner`, the webhook receives only the events of tabs with the same `owner`. `test_webhooks` sends `{"event": "test", "owner": ..., "message": ...}`.

## Security

- MornDeck listens on a private Unix socket and on `127.0.0.1:8765` for [Web](#web) access.
- Anyone who can use this socket, the API or MCP can run anything on the Mac as you (`run` in `open_tab`, `send`, `press_keys`). An ssh key that may use MCP is as powerful as a shell.
- Webhooks send the reply text to the receiver. To an `http://` URL, the text and the header secrets travel unencrypted.
- `~/.mdeck/events.log` records API calls, replies and hook payloads. It masks secret-looking values before cutting strings at 300 characters. Webhook header values are not logged, and webhook URLs are logged only up to the host. `mcp.log` records the `SSH_CONNECTION` (client address) of each MCP session.
- Web chat files in `~/.mdeck/app/chats/` also mask secret-looking values. Masking uses patterns and can miss secrets. Neither the event log nor chat recording has an off switch.
- `~/.mdeck/logs/` keeps what was typed into the tabs for 7 days, with secret-looking values masked (see [Input log](#input-log)).
- Webhook URLs and header values are stored as plain text in `~/.mdeck/webhooks.json` and `owner_webhooks.json`, readable only by you.
- When the server starts, including when `mdeck api` or `mdeck mcp` starts it, saved tabs resume their agent conversations with the same `yolo` and AutoYes settings.

## Uninstall

`mdeck uninstall` removes the hooks (the claude plugin and its marketplace entry too), the MCP registration and the `mdeck recover install` LaunchAgent, and stops the server. Run it before `--zap`. `--zap` moves `~/.mdeck/` to the Trash; it holds the logs and webhook secrets, so empty the Trash to erase them. The `.mdeck-bak` copies of your settings from before the hooks are kept.

## Files

Settings, tabs and logs are in `~/.mdeck/`.

## Build from source

Requires Rust; rustup installs the version pinned in `rust-toolchain.toml`.

```bash
cargo build --release   # target/release/mdeck
zsh build.sh            # dist/MornDeck.app (ad-hoc signed)
```

Released builds are signed with a Developer ID and notarized by Apple.
