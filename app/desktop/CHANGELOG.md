# MornDeckApp の変更点

Mac 用のアプリの版。MornDeck (`mdeck`) の版は [CHANGELOG.md](../../CHANGELOG.md)。

## 0.1.7

- タブ一覧の上部で名前順と実行順を選べます。実行順では作業中のタブを優先し、フォルダはまとめたまま並び替えます。選んだ順序は次回も残ります。

## 0.1.6

- MornDeck を動かす Mac で専用リンクを開くと、接続先の候補にループバックが含まれている場合に接続できない問題を修正しました。

## 0.1.5

- 同じ Wi-Fi で MornDeck に直接接続できます。接続先の Mac で `mdeck app --copy` を実行して専用リンクを貼り付けると、次回から LAN を優先します。

## 0.1.4

- Check for updates 30 seconds after launch and every hour after that.
- Show progress when you check during a download. If macOS takes time to prepare the update, check for an authorization prompt.
- Offer to restart only after macOS confirms the update is ready.

## 0.1.3

- Set question and completion notifications separately on each device in MornDeckApp settings.
- Manage webhook destinations from Tab settings in a wider dialog. Other server preferences stay in the terminal.
- Save tab changes or confirm closing a tab without typing its name. Use MornDeck 0.5.48 with MornDeckApp 0.1.3 on Mac.

## 0.1.2

- Use the app settings and tab settings directly. The shared terminal has been removed.
- Answer agent questions in chat and collapse folders in the sidebar.
- Use MornDeck 0.5.47 or later. Run `mdeck app` to connect.

## 0.1.1

- Follow shell output and send another message while an agent is working.
- Open Shared terminal from the tab list to use the same terminal and F12 menu as the host. Actions affect all screens connected to that terminal.
- Update the host to MornDeck 0.5.46 for these features.

## 0.1.0

- First version of the Mac app. MornDeck 0.5.44 or later is needed on the computer you connect to.
- Enter the URL from `mdeck app on`. Only your own Tailscale account gets in.
- Read and answer each tab as a chat, pick answers to permission prompts, open and close tabs, and get a notification when an agent needs you.
