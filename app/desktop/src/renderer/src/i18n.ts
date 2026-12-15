import type { TabState } from '@api/types'

const en = {
  connectTitle: 'Connect to MornDeck',
  connectHint: 'On the computer that runs MornDeck, run this and enter the URL it shows.',
  url: 'URL',
  connect: 'Connect',
  connecting: 'Connecting…',
  connectNeeds:
    'Both computers need Tailscale, signed in to the same account. Nothing is open to the internet.',
  back: 'Back',
  retry: 'Try again',
  'err.bad_url': 'Enter the address shown by mdeck app, such as https://name.tailnet.ts.net/mdeck.',
  'err.dns': 'That computer was not found. Check that Tailscale is on here, and the spelling.',
  'err.refused':
    'The computer answered, but MornDeck is not on your tailnet. Run mdeck app on there.',
  'err.timeout': 'No answer. The computer may be asleep or offline.',
  'err.tls': 'The secure connection failed. Use the full ….ts.net address.',
  'err.down':
    'The computer answered, but MornDeck is not running there. Open mdeck, then try again.',
  'err.not_morndeck': 'Something else answered at that address. Check the URL with mdeck app.',
  'err.old_server': 'MornDeck on that computer is too old. Update it, then run mdeck restart.',
  'err.old_app': 'This app is too old for that MornDeck. Update MornDeckApp.',
  'err.not_owner':
    'This device uses another Tailscale account. Sign in with the account of that computer.',
  'err.no_identity': 'Tailscale did not say who you are. Tagged devices cannot connect.',
  'err.funnel':
    'That address is open to the internet (Tailscale Funnel), so MornDeck refuses everyone. Turn Funnel off there.',
  'err.wrong_host': 'Use the full ….ts.net address shown by mdeck app.',
  'err.unknown': 'Could not connect.',
  tabs: 'Tabs',
  filter: 'Filter tabs',
  noTabs: 'No tabs yet.',
  noMatch: 'No tab matches “{q}”.',
  loading: 'Loading…',
  select: 'Select a tab to talk to its agent.',
  offline: 'Reconnecting…',
  unread: 'Unread',
  'state.starting': 'Starting',
  'state.blocked': 'Needs you',
  'state.idle': 'Idle',
  'state.working': 'Working',
  'state.waiting': 'Needs you',
  'state.done': 'Done',
  'state.auth_required': 'Login expired',
  'state.shell': 'Shell',
  'cannot.working': 'Working…',
  'cannot.waiting': 'Choose an option above',
  'cannot.starting': 'Starting…',
  'cannot.auth_required': 'Log in again in the terminal',
  previewWorking: 'Working…',
  previewWaiting: 'Waiting for your answer',
  you: 'You: {text}',
  today: 'Today',
  noMessages: 'No messages yet.',
  viaTerminal: 'terminal',
  viaApi: 'API',
  authNotice: 'The agent must log in again. Run /login (claude) or codex login in the terminal.',
  startupPrompt: 'Startup prompt',
  needsAnswer: 'Needs your answer',
  allowTool: 'Allow {tool}?',
  working: 'Working',
  stop: 'Stop',
  stopTitle: 'Press Esc in the tab',
  latest: 'Jump to latest',
  message: 'Message',
  send: 'Send',
  sendHint: 'Enter to send, Shift+Enter for a new line',
  cannotLoad: 'Could not load the chat.',
  cannotSend: 'Could not send.',
  cannotChoose: 'Could not answer.',
  newTab: 'New tab',
  folder: 'Folder',
  agent: 'Agent',
  shell: 'Shell',
  nameOptional: 'Name (optional)',
  autoYes: 'Answer Yes to permission prompts (AutoYes)',
  autoYesHint:
    'Also says Yes to deleting files and pushing. Turn it off for tabs you do not trust with that.',
  cancel: 'Cancel',
  open: 'Open',
  closeTab: 'Close tab',
  closeTitle: 'Close {name}?',
  closeBody: 'The agent in this tab stops. This cannot be undone.',
  closeForeign: 'This tab belongs to {owner}. Another bot may be using it.',
  closeConfirm: 'Type {name} to confirm',
  otherAnswer: 'Or type an answer',
  declineWith: 'Or decline with new instructions',
  answer: 'Answer',
}

export type Key = keyof typeof en

const jp: Record<Key, string> = {
  connectTitle: 'MornDeck につなぐ',
  connectHint: 'MornDeck を動かしているパソコンで次を実行し、出た URL を入れてください。',
  url: 'URL',
  connect: 'つなぐ',
  connecting: 'つないでいます…',
  connectNeeds:
    'どちらのパソコンも、同じアカウントで Tailscale にログインしている必要があります。インターネットには公開しません。',
  back: '戻る',
  retry: 'もう一度',
  'err.bad_url':
    'mdeck app が出した URL を入れてください (例: https://name.tailnet.ts.net/mdeck)。',
  'err.dns':
    'そのパソコンが見つかりません。ここで Tailscale がオンか、つづりが合っているか確かめてください。',
  'err.refused':
    'パソコンには届きましたが、MornDeck が tailnet に出ていません。そちらで mdeck app on を実行してください。',
  'err.timeout': '応答がありません。パソコンがスリープ中かオフラインかもしれません。',
  'err.tls': '安全な接続ができませんでした。….ts.net の完全な名前を使ってください。',
  'err.down':
    'パソコンには届きましたが、MornDeck が動いていません。mdeck を開いてから、もう一度試してください。',
  'err.not_morndeck': 'その URL では別のものが応答しました。mdeck app で URL を確かめてください。',
  'err.old_server':
    'そのパソコンの MornDeck が古すぎます。更新してから mdeck restart を実行してください。',
  'err.old_app': 'このアプリが古すぎます。MornDeckApp を更新してください。',
  'err.not_owner':
    'この端末の Tailscale は別のアカウントです。そのパソコンと同じアカウントでログインしてください。',
  'err.no_identity':
    'Tailscale から、だれの接続か分かりませんでした。タグ付きの端末はつなげません。',
  'err.funnel':
    'その URL はインターネットに公開されている (Tailscale Funnel) ため、MornDeck がすべて断っています。そちらで Funnel をオフにしてください。',
  'err.wrong_host': 'mdeck app が出す ….ts.net の完全な URL を使ってください。',
  'err.unknown': 'つながりませんでした。',
  tabs: 'タブ',
  filter: 'タブを絞り込む',
  noTabs: 'タブがありません。',
  noMatch: '「{q}」に合うタブはありません。',
  loading: '読み込んでいます…',
  select: '話す相手のタブを選んでください。',
  offline: 'つなぎ直しています…',
  unread: '未読',
  'state.starting': '起動中',
  'state.blocked': '確認待ち',
  'state.idle': '待機',
  'state.working': '作業中',
  'state.waiting': '確認待ち',
  'state.done': '完了',
  'state.auth_required': 'ログイン切れ',
  'state.shell': 'シェル',
  'cannot.working': '作業中…',
  'cannot.waiting': '上の選択肢から選んでください',
  'cannot.starting': '起動中…',
  'cannot.auth_required': '端末でログインし直してください',
  previewWorking: '作業中…',
  previewWaiting: '回答を待っています',
  you: 'あなた: {text}',
  today: '今日',
  noMessages: 'まだ会話がありません。',
  viaTerminal: '端末',
  viaApi: 'API',
  authNotice:
    'エージェントのログインが切れています。端末で /login (claude) か codex login を実行してください。',
  startupPrompt: '起動時の確認',
  needsAnswer: '回答が必要です',
  allowTool: '{tool} を許可しますか？',
  working: '作業中',
  stop: '止める',
  stopTitle: 'タブで Esc を押します',
  latest: '最新へ',
  message: 'メッセージ',
  send: '送る',
  sendHint: 'Enter で送信、Shift+Enter で改行',
  cannotLoad: '会話を読み込めませんでした。',
  cannotSend: '送れませんでした。',
  cannotChoose: '答えられませんでした。',
  newTab: '新しいタブ',
  folder: 'フォルダ',
  agent: 'エージェント',
  shell: 'シェル',
  nameOptional: '名前 (省略可)',
  autoYes: '許可の確認に Yes と答える (AutoYes)',
  autoYesHint:
    'ファイルの削除や push の確認にも Yes と答えます。任せられないタブではオフにしてください。',
  cancel: 'やめる',
  open: '開く',
  closeTab: 'タブを閉じる',
  closeTitle: '{name} を閉じますか？',
  closeBody: 'このタブのエージェントは止まります。元に戻せません。',
  closeForeign: 'このタブは {owner} のものです。ほかの bot が使っているかもしれません。',
  closeConfirm: '確かめるため {name} と入力してください',
  otherAnswer: 'または答えを入力',
  declineWith: '断って別の指示を入力',
  answer: '答える',
}

export const lang = window.morndeck?.language === 'ja' ? 'ja' : 'en'

export function tr(key: Key, vars: Record<string, string> = {}): string {
  let s = (lang === 'ja' ? jp : en)[key]
  for (const [k, v] of Object.entries(vars)) s = s.replace(`{${k}}`, () => v)
  return s
}

export function stateText(state: TabState | null | undefined): string {
  const k = `state.${state ?? 'shell'}`
  return tr(k in en ? (k as Key) : 'state.shell')
}
