# MornDeck Privacy Policy

Last updated: 2026-12-31. Applies to MornDeck (`mdeck`) 0.5.58 and later, published by TSUKUMI STUDIO.

MornDeck is a terminal that runs on your computer. TSUKUMI STUDIO runs no server for it and receives none of your data. MornDeck has no accounts, ads, analytics or telemetry. Your data leaves your computer only through the connections listed under [Network connections](#network-connections).

`~` below is your home folder (`%USERPROFILE%` on Windows).

## Data MornDeck accesses

- **Terminal content**: what you type into tabs and what programs print there, including prompts to and replies from AI agents.
- **Tab details**: names, titles, folder paths, the agent, its session ID, launch arguments and model.
- **Agent events**, once you install the hooks: session IDs, folders, prompts, questions, tool requests and replies. The Codex hook also sends events from Codex sessions outside MornDeck to the local server, which neither keeps nor logs those it cannot match to a tab.
- **Agent session logs**: `~/.claude/projects/` and `~/.codex/sessions/`, read to show conversations, models and Codex usage. MornDeck does not change them.
- **Agent settings**: read to install hooks and check their state. When you install hooks or register MCP, MornDeck adds its own entries.
- **Credentials**: the Claude Code and GitHub Copilot sign-in tokens, for the usage gauge only. See [Credentials and usage data](#credentials-and-usage-data).
- **Tailscale status**, if Tailscale is installed: the account and device name of this computer, used to decide who may connect.

## Data stored on your computer

Everything is in `~/.mdeck/`. MornDeck does not encrypt these files.

| File | Contents | Kept |
| --- | --- | --- |
| `tabs.json` | Open tabs: names, folders, agent, session ID, arguments, settings | Until overwritten; closed tabs are dropped |
| `config.json` | Settings, including input logging and automatic update checks | Until you delete it |
| `webhooks.json`, `owner_webhooks.json` | Webhook URLs and header values, in plain text | Until you remove the webhook |
| `logs/inputs-<date>.jsonl` | Input metadata and, when kept, up to 200 characters of text | 7 days, at most 4 MB a day |
| `app/chats/<tab>.jsonl` | Agent replies in full, and messages sent from the web page | While the tab is open (the older half is dropped above 2 MB); after it closes, 7 days from the last entry |
| `events.log` | API calls, agent events, replies and settings changes, up to 300 characters per value | By size: at 10 MB it becomes `events.log.1`, replacing the previous one |
| `webhook.log`, `mcp.log`, `hook.log` | Delivery results, MCP sessions (with the client address over SSH) and hook errors | By size, as above |
| `app/serve-path` | A random secret used for Tailscale access | Until you delete it |

The folder also holds small working files, such as the hook plugin, shell startup files, server error output and the last notification's tab ID.

Expired input logs are deleted at startup and after the date changes, even if input logging is off. Expired chat files are deleted when the web server starts. If you stop using MornDeck, the files stay until you delete them.

Desktop notifications pass the tab name and up to 120 characters of the reply to your operating system. Completion popups are off by default; sign-in alerts are always on.

Shell output shown on the web page is kept in memory only, until the server restarts. The web page stores its display and notification choices in your browser.

### Secrets in logs

- The input log, `events.log` and `app/chats/` mask values that look like secrets. The event and chat records also mask values under keys such as `password` and `token`. Patterns can miss secrets. Existing log entries are not automatically erased when you upgrade.
- On macOS and Linux, the input log omits the text when the terminal uses canonical input with echo disabled. On Windows, it keeps typed text only when it matches newly displayed text on the same row at the original cursor before Enter. It records only metadata for unconfirmed and API inputs. Text sent through the API can still appear in `events.log`, and messages sent from the web page in `app/chats/`.
- Masking saved records does not change what is sent to programs or webhooks. The event log omits webhook header values and keeps webhook URLs only up to the host.

## Credentials and usage data

The usage gauge is on by default. Every 5 minutes, for the agents you have installed, MornDeck:

- reads the Claude Code token (macOS keychain, or `~/.claude/.credentials.json`) and sends it to `api.anthropic.com` to get your usage;
- uses a GitHub token (from `COPILOT_GITHUB_TOKEN`, `GH_TOKEN` or `GITHUB_TOKEN`, the macOS keychain or Windows Credential Manager, or `~/.copilot/config.json`) and sends it to `api.github.com` to get your usage;
- reads Codex usage from its local session logs and sends nothing.

Tokens are sent only to those hosts, over HTTPS. MornDeck does not write them to disk or logs. The Copilot token stays in memory until the server stops. Usage figures are kept in memory only.

To stop all of this, turn off "Usage gauge" in the settings (`F12`, then `c`).

## Network connections

| Destination | Purpose | What is sent | When |
| --- | --- | --- | --- |
| `github.com` | Check for a new version | A plain web request | One minute after startup, then daily while "Automatic update checks" is on (the default); immediately when you turn it back on; and when you choose "Check for updates" |
| `github.com`, `api.github.com` (Homebrew on macOS) | Download an update | A plain web request | When you choose to install an update |
| `api.anthropic.com` | Claude usage | Your Claude Code token | Every 5 minutes while the usage gauge is on |
| `api.github.com` | Copilot usage | Your GitHub token | Every 5 minutes while the usage gauge is on |
| Webhook URLs you add | Notifications | See [Webhooks](#webhooks) | When an event occurs |
| Your own devices over Tailscale | Web access | Terminal and conversation content | Only after you run `mdeck web on` |

Like any web request, these reveal your IP address to the receiver. GitHub and Anthropic handle what they receive under their own privacy policies. So do AI agents and other programs you run in tabs, which make their own connections.

## Webhooks

There are no webhooks until you, or a program you allow to use the API, add one. MornDeck then sends that URL a JSON message when an agent finishes, asks a question or needs to sign in, and when the server starts. A message can contain the full reply, the question and its options, and the tab's name, title, folder path, agent and model, plus any headers you set.

Failed deliveries are retried up to 3 times. A webhook with an owner receives only that owner's tabs. Use `https://` URLs: with `http://`, the content and headers travel unencrypted. You can edit, test or delete webhooks in the settings. Data already delivered is controlled by the receiver.

## Who can access MornDeck

- **Local API and MCP**: these use a local socket in `~/.mdeck/`, not a network port. They have no password. Any program running as you can read tabs and conversations and run commands. MCP is registered with your agents only when you run `mdeck mcp install`. Over SSH, access depends on your SSH keys.
- **Web page**: the server listens on `127.0.0.1:8765` only. On macOS and Linux, it accepts API requests only from the same user of the computer. On Windows, it refuses direct local API requests, so the page works only through Tailscale.
- **Tailscale**: off until you run `mdeck web on`. Requests must come from the Tailscale account this computer uses. Other accounts, tagged devices and public access through Tailscale Funnel are refused. Anyone who passes this check can run commands on your computer.
- **Files**: on macOS and Linux, `~/.mdeck/` is readable only by you. On Windows, it relies on the permissions of your user folder.

## Your controls

| To | Do this |
| --- | --- |
| Stop writing new input logs | Turn off "Input log" in Config (on by default) |
| Stop automatic update checks | Turn off "Automatic update checks" in Config (on by default). "Check for updates" still works |
| Stop reading tokens and usage | Turn off "Usage gauge" in the settings |
| Stop agent events | Press `x` on the agent under "Hooks" in the settings |
| Stop sending to a webhook | Delete it in the settings |
| Stop Tailscale access | `mdeck web off` |
| Remove the MCP registration | `mdeck mcp uninstall` |
| Delete the logs and chats | Run `mdeck kill`, then delete `events.log`, `events.log.1`, `logs/` and `app/chats/` in `~/.mdeck/` |
| Delete everything | Run `mdeck uninstall`, then delete `~/.mdeck/` |

There is no setting to turn off the event log or chat recording. Removing the package, including with `winget uninstall`, does not delete `~/.mdeck/`. Backups of agent settings (`*.mdeck-bak`) and the agents' own logs also stay.

## Changes and contact

Changes to this policy are published at this address, and earlier versions are in the [file history](https://github.com/TsukumiStudio/MornDeck/commits/main/PRIVACY.md).

For questions, open an [issue](https://github.com/TsukumiStudio/MornDeck/issues). Issues are public, so do not include personal data. Report security problems through a [private advisory](https://github.com/TsukumiStudio/MornDeck/security/advisories/new).
