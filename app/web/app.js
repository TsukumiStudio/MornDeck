import { elapsedTime, folderOf, loadTabOrder, newestTabs, saveTabOrder, tabModel, tabState, tabTime, tabTitle, webGroups } from "./tab-list.js";

const $ = (id) => document.getElementById(id);
const WEB_HEADERS = { "X-MornDeck-Web": "1" };
// 画面の言葉。端末の言語が日本語なら日本語、ほかは英語
const LANG = (navigator.languages?.[0] || navigator.language || "en").toLowerCase().startsWith("ja") ? "ja" : "en";
const STRINGS = {
  en: {
    tabs: "Tabs",
    tabOrder: "Tab order",
    byRecent: "Newest",
    byName: "Name",
    byExecution: "Execution",
    terminal: "Open mdeck terminal", connecting: "Connecting…",
    shared: "Shared tab and terminal size", disconnected: "Terminal disconnected",
    usage: "Usage", pace: "Pace", weekly: "Weekly", monthly: "Monthly",
    reset: "Resets {date}", unavailable: "Unavailable", dismiss: "Close",
    usageHelp: "The bar shows usage. The line shows elapsed time. A plus sign means usage is ahead of pace. Claude 5h shows time to reset.",
    search: "Search tabs, agents or folders",
    searchHint: "Search tabs",
    all: "All", running: "Working", attention: "Needs input",
    recent: "Recent tabs", noResults: "No matching tabs",
    denied: "Access denied. Use the server account on this computer or sign in to the same Tailscale account.",
    confirmName: "Type the tab name to confirm",
    back: "Back to tabs",
    message: "Message",
    send: "Send",
    unread: "Unread",
    "state.starting": "Starting",
    "state.blocked": "Needs you",
    "state.idle": "Idle",
    "state.working": "Working",
    "state.waiting": "Needs you",
    "state.done": "Done",
    "state.auth_required": "Login expired",
    "state.shell": "Shell",
    "cannot.working": "Working…",
    "cannot.waiting": "Choose an option above",
    "cannot.starting": "Starting…",
    "cannot.auth_required": "Log in again in the terminal",
    elapsed: "Elapsed",
    previewWaiting: "Waiting for your choice",
    you: "You: {text}",
    noTabs: "No tabs yet.",
    today: "Today",
    noMessages: "No messages yet.",
    viaTerminal: " · terminal",
    viaApi: " · API",
    authNotice: "The agent must log in again. Run /login (claude) or codex login in the terminal.",
    startupPrompt: "Startup prompt",
    needsAnswer: "Needs your answer",
    question: "Question",
    draftChoice: "Choose a reply to add it to your draft, or type your own.",
    replyBelow: "Reply in the message box below.",
    noChoices: "No choices yet. Check the terminal if they do not appear.",
    allowTool: "Allow {tool}?",
    working: "Working",
    stop: "Stop",
    stopTitle: "Press Esc in the tab",
    cannotLoad: "Cannot load the chat.",
    cannotChoose: "Could not choose.",
    cannotSend: "Could not send.",
    reconnecting: "Reconnecting…",

    newTab: "New tab",
    folder: "Folder",
    agent: "Agent",
    shell: "Shell",
    nameOptional: "Name (optional)",
    autoYes: "Answer Yes to permission prompts (AutoYes)",
    autoYesHint: "Also says Yes to deleting files and pushing. Turn it off for tabs you do not trust with that.",
    cancel: "Cancel",
    open: "Open",
    settings: "Tab settings",
    save: "Save",
    closeTab: "Close tab",
    closeTitle: "Close {name}?",
    closeBody: "The agent in this tab stops. This cannot be undone.",
    closeForeign: "This tab belongs to {owner}. Another bot may be using it.",
    otherAnswer: "Or type an answer",
    declineWith: "Or decline with new instructions",
    answer: "Answer",
  },
  ja: {
    tabs: "タブ",
    tabOrder: "タブの並び順",
    byRecent: "新着順",
    byName: "名前順",
    byExecution: "実行順",
    terminal: "mdeck の端末を開く", connecting: "接続中…",
    shared: "本体と選択タブ・画面サイズを共有中", disconnected: "端末の接続が切れました",
    usage: "使用量", pace: "ペース", weekly: "週枠", monthly: "月枠",
    reset: "{date} にリセット", unavailable: "未取得", dismiss: "閉じる",
    usageHelp: "塗りは使用率、縦線は経過時間です。＋は使いすぎ、−は余裕を表します。Claude 5h はリセットまでの残り時間です。",
    search: "タブ名・エージェント・フォルダで検索",
    searchHint: "タブを検索",
    all: "すべて", running: "作業中", attention: "要確認",
    recent: "最近使ったタブ", noResults: "該当するタブはありません",
    denied: "このPCの利用者か、同じ Tailscale アカウントで開いてください。",
    confirmName: "確認のためタブ名を入力してください",
    back: "タブの一覧へ戻る",
    message: "メッセージ",
    send: "送る",
    unread: "未読",
    "state.starting": "起動中",
    "state.blocked": "確認待ち",
    "state.idle": "待機",
    "state.working": "作業中",
    "state.waiting": "確認待ち",
    "state.done": "完了",
    "state.auth_required": "ログイン切れ",
    "state.shell": "シェル",
    "cannot.working": "作業中…",
    "cannot.waiting": "上の選択肢から選んでください",
    "cannot.starting": "起動中…",
    "cannot.auth_required": "端末でログインし直してください",
    elapsed: "経過",
    previewWaiting: "選択を待っています",
    you: "あなた: {text}",
    noTabs: "タブがありません。",
    today: "今日",
    noMessages: "まだ会話がありません。",
    viaTerminal: " · 端末",
    viaApi: " · API",
    authNotice: "エージェントのログインが切れています。端末で /login (claude) か codex login を実行してください。",
    startupPrompt: "起動時の確認",
    needsAnswer: "回答が必要です",
    question: "質問",
    draftChoice: "候補を押すと入力欄に入ります。自由に書いて返信できます。",
    replyBelow: "下の入力欄から返信できます。",
    noChoices: "選択肢を待っています。表示されない場合は端末で確認してください。",
    allowTool: "{tool} を許可しますか？",
    working: "作業中",
    stop: "止める",
    stopTitle: "タブで Esc を押します",
    cannotLoad: "会話を読み込めません。",
    cannotChoose: "選べませんでした。",
    cannotSend: "送れませんでした。",
    reconnecting: "つなぎ直しています…",

    newTab: "新しいタブ",
    folder: "フォルダ",
    agent: "エージェント",
    shell: "シェル",
    nameOptional: "名前 (省略可)",
    autoYes: "許可の確認に Yes と答える (AutoYes)",
    autoYesHint: "ファイルの削除や push の確認にも Yes と答えます。任せられないタブではオフにしてください。",
    cancel: "やめる",
    open: "開く",
    settings: "タブの設定",
    save: "保存",
    closeTab: "タブを閉じる",
    closeTitle: "{name} を閉じますか？",
    closeBody: "このタブのエージェントは止まります。元に戻せません。",
    closeForeign: "このタブは {owner} のものです。ほかの bot が使っているかもしれません。",
    otherAnswer: "または答えを入力",
    declineWith: "断って別の指示を入力",
    answer: "答える",
  },
};
function tr(key, vars) {
  let s = STRINGS[LANG][key] ?? STRINGS.en[key] ?? key;
  for (const [k, v] of Object.entries(vars || {})) s = s.replace(`{${k}}`, v);
  return s;
}
// 送れない状態 (入力欄に理由を出す)
const CANNOT_SEND = { waiting: "cannot.waiting", blocked: "cannot.waiting", starting: "cannot.starting", auth_required: "cannot.auth_required" };

let denied = false;
let tabs = [];
let current = new URLSearchParams(location.search).get("tab");
let chat = null; // 開いている会話 (/api/chat の答え)
let sending = false;
const drafts = new Map();

// ---------- API ----------

class AuthError extends Error {}

// /mdeck (末尾の / 無し) でも同じ画面が来る。API の場所は、ページの URL でなくこのファイルの場所から解く
const BASE = new URL(".", import.meta.url);

async function api(path, body) {
  const opts = { mode: "same-origin", headers: { ...WEB_HEADERS } };
  if (body !== undefined) {
    opts.method = "POST";
    opts.headers["Content-Type"] = "application/json";
    opts.body = JSON.stringify(body);
  }
  const r = await fetch(new URL(path, BASE), opts);
  if (r.status === 401 || r.status === 403) throw new AuthError();
  const v = await r.json().catch(() => ({ ok: false, error: { code: "bad_reply", message: `HTTP ${r.status}` } }));
  return v;
}

function onError(e) {
  if (e instanceof AuthError) {
    denied = true;
    $("app").hidden = true;
    $("signin").hidden = false;
    return;
  }
  setConn(false);
}

// ---------- tab list ----------

function agentKind(t) {
  return ["claude", "codex", "copilot"].includes(t.agent) ? t.agent : "shell";
}

function avatar(t) {
  const el = document.createElement("div");
  // 同じエージェントのタブどうしも見分けられるよう、色は名前から決める
  let h = 2166136261;
  for (const ch of tabTitle(t)) h = Math.imul(h ^ ch.codePointAt(0), 16777619) >>> 0;
  el.className = `avatar ${agentKind(t) === "shell" ? "shell" : `c${h % 6}`}`;
  el.textContent = tabTitle(t).slice(0, 1).toUpperCase();
  el.setAttribute("aria-hidden", "true");
  return el;
}

function appendElapsed(el, tab) {
  if (!tab?.working_since || stopped.has(tab.id)) return;
  const timer = document.createElement("span");
  timer.dataset.since = tab.working_since;
  timer.textContent = elapsedTime(tab.working_since);
  el.append(" ", timer);
}

function stateChip(state, tab) {
  const el = document.createElement("span");
  el.className = `state ${state || "none"}`;
  el.textContent = tr(STRINGS.en[`state.${state}`] ? `state.${state}` : "state.shell");
  appendElapsed(el, tab);
  return el;
}

const timeFmt = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit" });
const dateFmt = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
const dayFmt = new Intl.DateTimeFormat(undefined, { weekday: "short", month: "short", day: "numeric" });

function shortTime(sec) {
  if (!sec) return "";
  const d = new Date(sec * 1000);
  return d.toDateString() === new Date().toDateString() ? timeFmt.format(d) : dateFmt.format(d);
}

function previewOf(t) {
  if (t.question_at && t.state === "working") return tr("needsAnswer");
  if (tabState(t) === "working") return tr(t.working_since ? "elapsed" : "working");
  if (t.state === "waiting" || t.state === "blocked") return tr("previewWaiting");
  const m = t.last;
  if (!m) return folderOf(t);
  // 一覧では Markdown の記号を外す。表は区切りの行を捨て、セルを空白でつなぐ
  const text = String(m.text ?? "")
    .replace(/^\s*\|?[\s:|-]*-[\s:|-]*\|?\s*$/gm, "")
    .replace(/```[^\n]*|[*`|]|^#+\s*/gm, "")
    .replace(/\s+/g, " ")
    .trim();
  return m.role === "user" ? tr("you", { text }) : text;
}

const order = $("tab-order");
order.value = loadTabOrder("recent");
order.addEventListener("change", () => {
  saveTabOrder(order.value);
  renderTabs();
});

const folded = new Set();
const filters = {
  all: () => true,
  running: t => t.busy || t.state === "working",
  attention: t => ["blocked", "waiting", "auth_required"].includes(tabState(t)),
};
let filter = "all";
$("search").addEventListener("input", renderTabs);
$("search").addEventListener("keydown", e => {
  if (e.key === "Enter" && !e.isComposing) document.querySelector("#tabs a.tab")?.click();
});
$("create").onclick = () => $("new-tab").click();
for (const button of document.querySelectorAll("[data-filter]")) {
  button.onclick = () => { filter = button.dataset.filter; renderTabs(); };
}

function renderRecents() {
  const box = $("recents");
  box.replaceChildren();
  const recent = newestTabs(tabs).slice(0, 5);
  for (const tab of recent) {
    const link = document.createElement("a");
    link.href = "?tab=" + encodeURIComponent(tab.id);
    link.onclick = event => {
      if (event.metaKey || event.ctrlKey || event.shiftKey) return;
      event.preventDefault();
      openTab(tab.id, true);
    };
    const name = document.createElement("strong");
    name.textContent = tabTitle(tab);
    const note = document.createElement("small");
    note.textContent = [tabModel(tab) || agentKind(tab), folderOf(tab)].filter(Boolean).join(" · ");
    link.append(avatar(tab), name, note, tab.unread ? unreadBadge() : stateChip(tabState(tab), tab));
    if (tab.unread) link.classList.add("is-unread");
    box.append(link);
  }
  if (!recent.length) box.textContent = tr("noTabs");
}

function renderTabs() {
  const ul = $("tabs");
  ul.textContent = "";
  const query = $("search").value.toLowerCase().trim();
  const matches = tabs.filter(t => [tabTitle(t), agentKind(t), folderOf(t)].some(v => v.toLowerCase().includes(query)));
  for (const button of document.querySelectorAll("[data-filter]")) {
    const key = button.dataset.filter;
    button.setAttribute("aria-pressed", String(filter === key));
    button.textContent = tr(key) + " " + matches.filter(filters[key]).length;
  }
  if (!current) renderRecents();
  const visible = matches.filter(filters[filter]);
  for (const g of webGroups(visible, order.value)) {
    if (g.label && !query && filter === "all") {
      const h = document.createElement("li");
      h.className = "group-head";
      const toggle = document.createElement("button");
      toggle.className = "group-toggle";
      toggle.type = "button";
      toggle.setAttribute("aria-expanded", String(!folded.has(g.key)));
      const mark = g.tabs.some(t => tabState(t) === "waiting") ? " ?" : "";
      toggle.textContent = g.label + (folded.has(g.key) ? " (" + g.tabs.length + ")" + mark : "");
      toggle.onclick = () => {
        if (folded.has(g.key)) folded.delete(g.key);
        else folded.add(g.key);
        renderTabs();
      };
      h.append(toggle);
      h.title = g.key;
      ul.append(h);
    }
    for (const t of g.tabs) {
      const grouped = g.label && !query && filter === "all";
      if (!grouped || !folded.has(g.key) || t.id === current) {
        renderTab(ul, t, grouped && order.value === "execution");
      }
    }
  }
  if (!visible.length) {
    const li = document.createElement("li");
    li.className = "notice";
    li.textContent = tr(tabs.length ? "noResults" : "noTabs");
    ul.append(li);
  }
}

function unreadBadge() {
  const badge = document.createElement("span");
  badge.className = "unread";
  badge.textContent = tr("unread");
  return badge;
}

function renderTab(ul, t, grouped) {
  const li = document.createElement("li");
  const b = document.createElement("a");
  b.href = "?tab=" + encodeURIComponent(t.id);
  b.className = grouped ? "tab group-member" : "tab";
  b.dataset.id = t.id;
  if (t.id === current) b.setAttribute("aria-current", "true");
  const name = document.createElement("span");
  name.className = "tab-name";
  name.textContent = tabTitle(t);
  const time = document.createElement("span");
  time.className = "tab-time";
  time.textContent = shortTime(tabTime(t));
  const preview = document.createElement("span");
  preview.className = "tab-preview";
  preview.textContent = previewOf(t);
  appendElapsed(preview, t);
  const meta = document.createElement("span");
  meta.className = "tab-meta";
  const unread = t.unread && t.id !== current;
  if (!unread || t.state !== "done") meta.append(stateChip(tabState(t)));
  if (unread) {
    b.classList.add("is-unread");
    meta.append(unreadBadge());
  }
  b.append(avatar(t), name, time, preview, meta);
  if (t.model) {
    const model = document.createElement("span");
    model.className = "tab-model";
    model.textContent = tabModel(t);
    model.title = model.textContent;
    b.append(model);
  }
  b.addEventListener("click", event => {
    if (event.metaKey || event.ctrlKey || event.shiftKey) return;
    event.preventDefault();
    openTab(t.id, true);
  });
  li.append(b);
  ul.append(li);
}

// 止めた (Esc) タブ。claude は中断でフックを送らず、サーバーは作業中のままにするので、次の状態の知らせまで待機として扱う。
// サーバーは作業中のタブへの send を断るので、その間は force を付けて送る (端末で打つのと同じ)
const stopped = new Set();
// Claude は拒否後にフックを送らないことがある。実際に回答した確認だけ記憶する。
const answered = new Map();
function shownState(id, state) {
  return stopped.has(id) && state === "working" ? "idle" : state;
}

function renderUsage(rows) {
  const dialog = $("usage-dialog");
  $("usage").hidden = !rows?.length;
  if (!rows?.length) {
    dialog.close();
    return;
  }
  const gauges = $("gauges");
  const details = $("usage-details");
  gauges.replaceChildren();
  details.replaceChildren();
  function span(parent, cls, text) {
    const el = document.createElement("span");
    el.className = cls;
    el.textContent = text || "";
    parent.append(el);
    return el;
  }
  for (const row of rows) {
    const short = row.name === "Claude 5h";
    const valid = Number.isFinite(row.used);
    const meter = span(gauges, "meter");
    meter.dataset.pace = row.pace || "unknown";
    const name = span(meter, "meter-name", row.name);
    if (short) {
      name.textContent = "";
      span(name, "long-name", "Claude ");
      name.append("5h");
    }
    const track = span(meter, "track");
    if (valid) {
      span(track, "fill").style.width = Math.max(0, Math.min(row.used, 100)) + "%";
      span(track, "tick").style.left = row.elapsed + "%";
    }
    span(meter, "percent", valid ? Math.round(row.used) + "%" : "—");
    span(meter, "delta", short ? row.left : row.difference);
    const detail = span(details, "usage-detail");
    const copy = meter.cloneNode(true);
    if (!short) copy.firstChild.append(" · " + tr(row.name === "Copilot" ? "monthly" : "weekly"));
    detail.append(copy);
    const date = valid && new Date(row.resets_at * 1000).toLocaleString(LANG, {
      month:"short", day:"numeric", hour:"2-digit", minute:"2-digit",
    });
    span(detail, "hint", valid ? tr("reset", { date }) : tr("unavailable"));
  }
}
$("usage").addEventListener("click", () => $("usage-dialog").showModal());
$("terminal").title = tr("terminal");
$("terminal").addEventListener("click", () => {
  const status = $("screen-status");
  status.textContent = tr("connecting");
  status.dataset.shared = tr("shared");
  status.dataset.disconnected = tr("disconnected");
  $("screen").showModal();
  $("desk").src = new URL("terminal.html", BASE);
});
$("screen").addEventListener("cancel", e => e.preventDefault());
$("detach").addEventListener("click", () => $("screen").close());

async function loadTabs() {
  const v = await api("api/tabs");
  if (!v.ok) {
    setConn(false, v.error?.message);
    return;
  }
  for (const tab of v.tabs || []) {
    if (!tab.question_at) continue;
    const prev = tabs.find(t => t.id === tab.id);
    if (prev && tab.question_at > (prev.question_at || 0)) notifyApp({ event: "question", tab });
  }
  tabs = (v.tabs || []).map((t) => ({ ...t, state: shownState(t.id, t.state), busy: !stopped.has(t.id) && t.busy }));
  renderUsage(v.usage);
  renderTabs();
}

// ---------- chat ----------

function openTab(id, push) {
  current = id;
  chat = null;
  const url = new URL(location.href);
  url.searchParams.set("tab", id);
  if (push && new URL(location.href).searchParams.get("tab") !== id) history.pushState({ tab: id }, "", url);
  $("app").classList.add("in-chat");
  $("empty").hidden = true;
  $("chat").hidden = false;
  $("messages").textContent = "";
  $("input").value = drafts.get(id) || "";
  autoGrow();
  renderTabs();
  renderHead(tabs.find((t) => t.id === id) || { id });
  loadChat(true).catch(onError);
}

function closeChat() {
  document.title = "MornDeck";
  current = null;
  chat = null;
  $("app").classList.remove("in-chat");
  $("chat").hidden = true;
  $("empty").hidden = false;
  renderTabs();
}

$("back").addEventListener("click", () => {
  if (history.state?.tab) history.back();
  else {
    const url = new URL(location.href);
    url.searchParams.delete("tab");
    history.replaceState(null, "", url);
    closeChat();
  }
});

window.addEventListener("popstate", () => {
  const id = new URLSearchParams(location.search).get("tab");
  if (id) openTab(id, false);
  else closeChat();
});

function renderHead(t) {
  document.title = tabTitle(t) + " · MornDeck";
  const av = avatar(t);
  av.id = "chat-avatar";
  $("chat-avatar").replaceWith(av);
  $("chat-name").textContent = tabTitle(t);
  // 狭い画面では後ろが切れるので、フォルダを先に出す。モデルが分かればエージェント名は省く
  const sub = [folderOf(t), tabModel(t) || t.agent || "shell"].filter(Boolean).join(" · ");
  $("chat-sub").textContent = sub;
  $("chat-sub").title = t.cwd || "";
  const chip = stateChip(shownState(t.id, t.state) ?? tabState(t), t);
  chip.id = "chat-state";
  $("chat-state").replaceWith(chip);
}

let issued = 0;
let rendered = 0;
async function loadChat(scroll) {
  const turn = ++issued;
  const id = current;
  const v = await api(`api/chat?tab=${encodeURIComponent(id)}`);
  if (id !== current || turn < rendered) return;
  rendered = turn;
  if (!v.ok) {
    if (v.error?.code === "no_such_tab") {
      closeChat();
      return;
    }
    renderNotice(v.error?.message || tr("cannotLoad"), true);
    return;
  }
  const box = $("messages");
  const atBottom = box.scrollHeight - box.scrollTop - box.clientHeight < 80;
  const previous = chat;
  chat = v;
  chat.state = shownState(id, v.state);
  // フックは選択肢の描画より先に届く。質問のある確認待ちは解除しない。
  if (chat.state !== "waiting") answered.delete(id);
  const empty = chat.state === "waiting" && !chat.options?.length &&
    (!questionText(chat.question).title || answered.get(id) === JSON.stringify(chat.question));
  chat.force = stopped.has(id) || empty;
  if (empty) chat.state = "idle";
  const t = tabs.find((x) => x.id === id);
  if (t) {
    Object.assign(t, v.tab, { state: chat.state, busy: !stopped.has(id) && v.tab?.busy, unread: false });
    renderTabs();
  }
  renderHead(v.tab || t || { id });
  if (!scroll && JSON.stringify(previous) === JSON.stringify(chat)) return;
  renderMessages();
  if (scroll || atBottom) box.scrollTop = box.scrollHeight;
}

function renderNotice(text, bad) {
  const p = document.createElement("p");
  p.className = bad ? "notice bad" : "notice";
  p.textContent = text;
  $("messages").append(p);
}

function renderMessages() {
  const box = $("messages");
  box.textContent = "";
  let lastDay = "";
  let prev = null;
  const lastReply = chat.messages.findLastIndex(m => m.role === "user");
  for (const [index, m] of chat.messages.entries()) {
    const d = new Date((m.time || 0) * 1000);
    const day = d.toDateString();
    if (day !== lastDay) {
      const el = document.createElement("div");
      el.className = "day";
      el.textContent = day === new Date().toDateString() ? tr("today") : dayFmt.format(d);
      box.append(el);
      lastDay = day;
      prev = null;
    }
    const row = document.createElement("div");
    row.className = `row ${m.role === "user" ? "user" : "agent"}`;
    if (prev && prev.role === m.role && m.time - prev.time < 120) row.classList.add("same");
    const bubble = document.createElement("div");
    bubble.className = "bubble";
    if (m.role === "agent" && m.kind === "question") {
      transcriptQuestion(bubble, m, chat.state === "working" && index > lastReply);
    } else if (m.role === "user" && m.kind === "choose") {
      bubble.classList.add("choice");
      const q = questionText(m.question).title;
      if (q) {
        const qs = document.createElement("span");
        qs.className = "q";
        qs.textContent = q;
        bubble.append(qs);
      }
      bubble.append(document.createTextNode(String(m.text ?? "")));
    } else if (m.role === "user") {
      bubble.textContent = String(m.text ?? "");
    } else {
      if (m.kind === "shell") {
        const pre = document.createElement("pre");
        pre.textContent = m.text;
        bubble.append(pre);
      } else bubble.append(renderMarkdown(String(m.text ?? "")));
    }
    const meta = document.createElement("div");
    meta.className = "meta";
    const via = m.source === "terminal" ? tr("viaTerminal") : m.source === "api" ? tr("viaApi") : "";
    meta.textContent = timeFmt.format(d) + (m.role === "user" ? via : "");
    row.append(bubble, meta);
    box.append(row);
    prev = m;
  }
  const state = chat.state;
  const waiting = state === "waiting" || state === "blocked";
  if (!chat.messages.length && !waiting) renderNotice(tr("noMessages"));
  const agentRow = (el) => {
    const row = document.createElement("div");
    row.className = "row agent";
    row.append(el);
    box.append(row);
  };
  if (waiting) agentRow(askCard());
  else if (state === "working") agentRow(typing());
  else if (state === "auth_required") renderNotice(tr("authNotice"), true);
  updateComposer();
}

// 非同期の質問は、端末で選択する確認と違い、作業中も通常の入力欄で返す。
function transcriptQuestion(card, message, active) {
  card.className = "ask question";
  const label = document.createElement("p");
  label.className = "ask-label";
  label.textContent = tr("question");
  const title = document.createElement("p");
  title.className = "ask-q";
  title.textContent = message.text;
  card.append(label, title);
  const list = document.createElement(active ? "div" : "ul");
  if (active) list.className = "options";
  for (const reply of message.suggestions || []) {
    const item = document.createElement(active ? "button" : "li");
    item.textContent = reply;
    if (active) {
      item.type = "button";
      item.className = "option";
      item.onclick = () => {
        const input = $("input");
        if (input.disabled) return;
        input.value += (input.value ? "\n" : "") + reply;
        input.dispatchEvent(new Event("input"));
        input.focus();
      };
    }
    list.append(item);
  }
  if (list.childElementCount) card.append(list);
  if (active) {
    const hint = document.createElement("p");
    hint.className = "ask-hint";
    hint.textContent = tr(list.childElementCount ? "draftChoice" : "replyBelow");
    card.append(hint);
  }
}

// 質問の中身はエージェントと経路で形が違う (フックの tool と input、画面から読んだ prompt と details)
function questionText(q) {
  if (!q) return { title: "", detail: "" };
  if (typeof q === "string") return { title: q, detail: "" };
  const qs = q.input?.questions ?? q.questions;
  if (Array.isArray(qs) && qs.length) return { title: qs[0]?.question || qs[0]?.title || qs[0]?.header || "", detail: "" };
  if (q.prompt) return { title: q.prompt, detail: (q.details || []).join("\n") };
  if (q.tool === "request_user_input") return { title: q.message || "", detail: "" };
  if (q.tool) {
    const i = q.input || {};
    const detail = i.command || i.file_path || i.plan || i.url || i.description || "";
    return { title: tr("allowTool", { tool: q.tool }), detail: String(detail) };
  }
  if (q.message) return { title: q.message, detail: "" };
  return { title: "", detail: "" };
}

function askCard() {
  const card = document.createElement("div");
  card.className = "ask";
  const label = document.createElement("p");
  label.className = "ask-label";
  label.textContent = chat.state === "blocked" ? tr("startupPrompt") : tr("needsAnswer");
  card.append(label);
  const { title, detail } = questionText(chat.question);
  if (title) {
    const q = document.createElement("p");
    q.className = "ask-q";
    q.textContent = title;
    card.append(q);
  }
  if (detail) {
    const pre = document.createElement("div");
    pre.className = "ask-detail";
    pre.textContent = detail;
    card.append(pre);
  }
  if (!chat.options?.length) {
    const hint = document.createElement("p");
    hint.className = "ask-hint";
    hint.textContent = tr("noChoices");
    card.append(hint);
    return card;
  }
  // AskUserQuestion は「Type something」に打てる。ほかの確認 (許可など) は打っても答えにならないので、断って指示として送る。
  // 起動時の確認は Esc でエージェントが終わるので、自由記述を出さない
  const free = chat.state !== "blocked";
  const ask = ["AskUserQuestion", "request_user_input"].includes(chat.question?.tool);
  const list = document.createElement("div");
  list.className = "options";
  for (const o of chat.options) {
    if (free && ask && /^type something/i.test(o.label)) continue; // 下の欄と同じ
    const b = document.createElement("button");
    b.type = "button";
    b.className = "option";
    const n = document.createElement("span");
    n.className = "n";
    n.textContent = `${o.n}`;
    const l = document.createElement("span");
    l.textContent = o.label;
    b.append(n, l);
    b.addEventListener("click", () => choose(o, title, list));
    list.append(b);
  }
  card.append(list);
  if (!free) return card;
  const form = document.createElement("form");
  form.className = "ask-free";
  const input = document.createElement("input");
  const hint = ask ? tr("otherAnswer") : tr("declineWith");
  input.placeholder = hint;
  input.setAttribute("aria-label", hint);
  input.enterKeyHint = "send";
  const go = document.createElement("button");
  go.type = "submit";
  go.className = "secondary";
  go.textContent = tr("answer");
  form.append(input, go);
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const text = input.value.trim();
    if (!text) return;
    for (const b of card.querySelectorAll("button, input")) b.disabled = true;
    try {
      const tab = current;
      const prompt = JSON.stringify(chat.question);
      const v = await api("api/answer", { tab, text, question: title, decline: !ask });
      if (v.ok) answered.set(tab, prompt);
      if (current !== tab) return;
      if (!v.ok) renderNotice(v.error?.message || tr("cannotChoose"), true);
      await loadChat(true);
      settleLater();
    } catch (err) {
      onError(err);
    }
  });
  card.append(form);
  return card;
}

// No を選んだときなどは画面が変わってもフックが来ず、知らせが届かない。少し後に読み直す
function settleLater() {
  const id = current;
  for (const ms of [1500, 4000]) setTimeout(() => current === id && loadChat().catch(onError), ms);
}

async function choose(o, question, list) {
  for (const b of list.querySelectorAll("button")) b.disabled = true;
  try {
    const tab = current;
    const prompt = JSON.stringify(chat.question);
    const v = await api("api/choose", { tab, n: o.n, label: o.label, question });
    if (v.ok) answered.set(tab, prompt);
    if (current !== tab) return;
    if (!v.ok) renderNotice(v.error?.message || tr("cannotChoose"), true);
    await loadChat(true);
    settleLater();
  } catch (e) {
    onError(e);
  }
}

function typing() {
  const el = document.createElement("div");
  el.className = "typing";
  el.setAttribute("role", "status");
  const dots = document.createElement("span");
  dots.className = "dots";
  dots.append(document.createElement("i"), document.createElement("i"), document.createElement("i"));
  const text = document.createElement("span");
  text.textContent = tr("working");
  const stop = document.createElement("button");
  stop.type = "button";
  stop.className = "stop";
  stop.textContent = tr("stop");
  stop.title = tr("stopTitle");
  stop.addEventListener("click", async () => {
    stop.disabled = true;
    try {
      const id = current;
      const v = await api("api/interrupt", { tab: id });
      if (v.ok) {
        stopped.add(id);
        scheduleRefresh(true);
      }
    } catch (e) {
      onError(e);
    }
  });
  el.append(dots, text);
  if (chat.tab?.agent) el.append(stop);
  return el;
}

// ---------- markdown (エージェントの返事) ----------
// HTML は通さない。文字は textContent で入れ、リンクは http(s) だけ

function inline(text, parent) {
  const re = /(`[^`\n]+`)|(\*\*[^*\n]+\*\*)|(https?:\/\/[^\s<>()]+[^\s<>().,;:!?'"、。）])/g;
  let at = 0;
  for (const m of text.matchAll(re)) {
    if (m.index > at) parent.append(text.slice(at, m.index));
    if (m[1]) {
      const c = document.createElement("code");
      c.textContent = m[1].slice(1, -1);
      parent.append(c);
    } else if (m[2]) {
      const s = document.createElement("strong");
      s.textContent = m[2].slice(2, -2);
      parent.append(s);
    } else {
      const a = document.createElement("a");
      a.href = m[3];
      a.textContent = m[3];
      a.target = "_blank";
      a.rel = "noopener noreferrer";
      parent.append(a);
    }
    at = m.index + m[0].length;
  }
  if (at < text.length) parent.append(text.slice(at));
}

function renderMarkdown(src) {
  const frag = document.createDocumentFragment();
  const lines = src.replace(/\r\n/g, "\n").split("\n");
  let i = 0;
  let para = [];
  const flush = () => {
    if (!para.length) return;
    const p = document.createElement("p");
    para.forEach((l, k) => {
      if (k) p.append(document.createElement("br"));
      inline(l, p);
    });
    frag.append(p);
    para = [];
  };
  while (i < lines.length) {
    const line = lines[i];
    if (/^\s*```/.test(line)) {
      flush();
      const pre = document.createElement("pre");
      const code = document.createElement("code");
      const body = [];
      i++;
      while (i < lines.length && !/^\s*```/.test(lines[i])) body.push(lines[i++]);
      i++;
      code.textContent = body.join("\n");
      pre.append(code);
      frag.append(pre);
      continue;
    }
    const h = line.match(/^(#{1,6})\s+(.*)$/);
    if (h) {
      flush();
      const el = document.createElement(h[1].length <= 2 ? "h3" : "h4");
      inline(h[2], el);
      frag.append(el);
      i++;
      continue;
    }
    if (/^\s*\|.*\|\s*$/.test(line) && i + 1 < lines.length && /^\s*\|[\s:|-]+\|\s*$/.test(lines[i + 1])) {
      flush();
      const table = document.createElement("table");
      const cells = (l) => l.trim().replace(/^\||\|$/g, "").split("|").map((c) => c.trim());
      const tr = document.createElement("tr");
      for (const c of cells(line)) {
        const th = document.createElement("th");
        inline(c, th);
        tr.append(th);
      }
      table.append(tr);
      i += 2;
      while (i < lines.length && /^\s*\|.*\|\s*$/.test(lines[i])) {
        const r = document.createElement("tr");
        for (const c of cells(lines[i])) {
          const td = document.createElement("td");
          inline(c, td);
          r.append(td);
        }
        table.append(r);
        i++;
      }
      frag.append(table);
      continue;
    }
    const li = line.match(/^\s*(?:([-*•])|(\d+)[.)])\s+(.*)$/);
    if (li) {
      flush();
      const list = document.createElement(li[1] ? "ul" : "ol");
      while (i < lines.length) {
        const m = lines[i].match(/^\s*(?:([-*•])|(\d+)[.)])\s+(.*)$/);
        if (!m || !!m[1] !== !!li[1]) break;
        const item = document.createElement("li");
        inline(m[3], item);
        list.append(item);
        i++;
      }
      frag.append(list);
      continue;
    }
    if (!line.trim()) flush();
    else para.push(line);
    i++;
  }
  flush();
  return frag;
}

// ---------- composer ----------

function autoGrow() {
  const ta = $("input");
  ta.style.height = "auto";
  ta.style.height = `${Math.min(ta.scrollHeight + 2, window.innerHeight * 0.4)}px`;
}

function updateComposer() {
  const state = chat?.state;
  const why = CANNOT_SEND[state] && tr(CANNOT_SEND[state]);
  const noChoices = (state === "waiting" || state === "blocked") && !chat.options?.length;
  $("input").disabled = !!why || sending;
  $("input").placeholder = noChoices ? tr("state.waiting") : why || tr("message");
  $("send").disabled = !!why || sending || !$("input").value.trim();
}

$("input").addEventListener("input", () => {
  if (current) drafts.set(current, $("input").value);
  autoGrow();
  updateComposer();
});

// パソコンでは Enter で送り、Shift+Enter で改行。スマホの Enter は改行のまま (送るのはボタン)
const finePointer = matchMedia("(hover: hover) and (pointer: fine)");
$("input").addEventListener("keydown", (e) => {
  if (e.key === "Enter" && !e.shiftKey && !e.isComposing && finePointer.matches) {
    e.preventDefault();
    $("composer").requestSubmit();
  }
});

$("composer").addEventListener("submit", async (e) => {
  e.preventDefault();
  const text = $("input").value;
  if (!text.trim() || !current || sending) return;
  const tab = current;
  sending = true;
  updateComposer();
  try {
    const v = await api("api/send", { tab: current, text, follow_up: chat?.state === "working", force: !!chat?.force });
    if (v.ok) drafts.delete(tab);
    if (current !== tab) return;
    if (v.ok) {
      $("input").value = "";
      autoGrow();
    } else {
      renderNotice(v.error?.message || tr("cannotSend"), true);
    }
    sending = false;
    await loadChat(true);
  } catch (err) {
    onError(err);
  } finally {
    sending = false;
    updateComposer();
    if (finePointer.matches) $("input").focus();
  }
});

// ---------- タブを開く・閉じる ----------

for (const b of document.querySelectorAll("dialog [data-close]")) b.addEventListener("click", () => b.closest("dialog").close());



$("new-tab").addEventListener("click", async () => {
  $("open-error").hidden = true;
  $("open-name").value = "";
  $("open-autoyes").checked = false;
  $("open-dialog").showModal();
  try {
    const v = await api("api/folders");
    const list = $("folders");
    list.textContent = "";
    for (const f of v.folders || []) {
      const o = document.createElement("option");
      o.value = f;
      list.append(o);
    }
    const cwd = $("open-cwd");
    if (!cwd.value) cwd.value = v.folders?.[0] || v.home || "";
    // 長いパスは末尾 (フォルダ名) が見えるように
    cwd.scrollLeft = cwd.scrollWidth;
  } catch (e) {
    onError(e);
  }
});

$("open-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const body = {
    cwd: $("open-cwd").value,
    agent: new FormData($("open-form")).get("agent"),
    name: $("open-name").value,
    auto_yes: $("open-autoyes").checked,
  };
  try {
    const v = await api("api/open", body);
    if (!v.ok) {
      $("open-error").textContent = v.error?.message || "";
      $("open-error").hidden = false;
      return;
    }
    $("open-dialog").close();
    await loadTabs();
    if (v.tab?.id) openTab(v.tab.id, true);
  } catch (err) {
    onError(err);
  }
});

function appNotifications(change) {
  if (change) {
    localStorage.setItem("morndeck." + change.field, String(change.value));
    if (change.value && "Notification" in window && Notification.permission === "default") {
      Notification.requestPermission().catch(() => {});
    }
  }
  return Object.fromEntries(["notifyAsk","notifyDone"].map(field => [field, localStorage.getItem("morndeck." + field) === "true"]));
}

function notifyApp(ev) {
  if (!ev.tab || (ev.tab.id === current && !document.hidden)) return;
  const ask = ev.event === "question" ||
    (ev.event === "choices" && (!ev.tab.auto_yes || ["AskUserQuestion", "request_user_input"].includes(ev.question?.tool)));
  if (!ask && !(ev.event === "state" && ev.state === "done")) return;
  const field = ask ? "notifyAsk" : "notifyDone";
  if (!appNotifications()[field]) return;
  if (document.hidden && "Notification" in window && Notification.permission === "granted") {
    try {
      const alert = new Notification("MornDeck", { body: ask ? tr("needsAnswer") : tr("state.done"), tag: ev.tab.id });
      alert.onclick = () => { window.focus(); openTab(ev.tab.id, true); alert.close(); };
      return;
    } catch { /* ブラウザ内の通知に戻す */ }
  }
  document.getElementById("app-notice")?.remove();
  const notice = document.createElement("button");
  notice.id = "app-notice";
  notice.className = "primary";
  notice.textContent = tabTitle(ev.tab) + " · " + (ask ? tr("needsAnswer") : tr("state.done"));
  notice.onclick = () => { notice.remove(); openTab(ev.tab.id, true); };
  document.body.append(notice);
  setTimeout(() => notice.remove(), 6000);
}

$("preferences").setAttribute("aria-label", LANG === "ja" ? "MornDeck の設定" : "MornDeck settings");
$("preferences").addEventListener("click", async () => {
  const { openSettings } = await import("./settings.js");
  openSettings(appNotifications, LANG);
});

$("manage-webhooks").addEventListener("click", async () => {
  const { openWebhooks } = await import("./settings.js");
  openWebhooks(body => api("api/settings", body), LANG, $("edit-owner").value, refreshOwners);
});

let editing;
async function refreshOwners(destinations) {
  const tab = editing;
  const { ownerOptions } = await import("./settings.js");
  const result = destinations || (await api("api/settings", {action:"read"})).destinations;
  if (editing !== tab || !result) return;
  const select = $("edit-owner");
  const value = select.value;
  const options = ownerOptions(tab.owner, result);
  select.replaceChildren(new Option(LANG === "ja" ? "指定なし" : "None",""), ...options.map(o=>new Option(o,o)));
  select.value = !value || options.includes(value) ? value : tab.owner || "";
}
$("edit-tab").addEventListener("click", () => {
  editing = tabs.find(t => t.id === current);
  if (!editing) return;
  $("edit-name").value = editing.name || "";
  $("edit-owner").replaceChildren(new Option(editing.owner || (LANG === "ja" ? "指定なし" : "None"),editing.owner || ""));
  refreshOwners().catch(onError);
  $("edit-auto").checked = !!editing.auto_yes;
  $("edit-error").hidden = true;
  $("edit-dialog").showModal();
});

$("edit-form").addEventListener("submit", async e => {
  e.preventDefault();
  const submit = $("edit-form").querySelector("[type=submit]");
  if (submit.disabled) return;
  submit.disabled = true;
  try {
    const v = await api("api/update", {
      tab: editing.id, name: $("edit-name").value.trim(), owner: $("edit-owner").value.trim(),
      auto_yes: $("edit-auto").checked, confirm: editing.id
    });
    if (!v.ok) {
      $("edit-error").textContent = v.error?.message;
      $("edit-error").hidden = false;
      return;
    }
    $("edit-dialog").close();
    await loadTabs();
    if (current === editing.id) await loadChat(false);
  } catch (err) {
    onError(err);
  } finally {
    submit.disabled = false;
  }
});

let closing = null;
$("close-tab").addEventListener("click", () => {
  const tab = tabs.find((x) => x.id === current);
  if (!tab) return;
  closing = tab;
  const name = tabTitle(tab);
  const foreign = tab.owner && tab.owner !== "morndeck-app";
  $("confirm-label").hidden = $("confirm-name").hidden = !foreign;
  $("confirm-name").value = "";
  $("confirm-name").oninput = () => {
    $("close-form").querySelector("[type=submit]").disabled = foreign && $("confirm-name").value !== name;
  };
  $("confirm-name").oninput();
  $("close-title").textContent = tr("closeTitle", { name });
  $("close-body").textContent = foreign ? tr("closeForeign", { owner: tab.owner }) + (LANG === "ja" ? "" : " ") + tr("closeBody") : tr("closeBody");
  $("close-error").hidden = true;
  $("close-dialog").showModal();
});

$("close-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  if (!closing) return;
  try {
    if (!$("confirm-name").hidden && $("confirm-name").value !== tabTitle(closing)) return;
    const v = await api("api/close", { tab: closing.id, confirm: closing.id });
    if (!v.ok) {
      $("close-error").textContent = v.error?.message || "";
      $("close-error").hidden = false;
      return;
    }
    $("close-dialog").close();
    drafts.delete(closing.id);
    closing = null;
    const url = new URL(location.href);
    url.searchParams.delete("tab");
    history.replaceState(null, "", url);
    closeChat();
    await loadTabs();
  } catch (err) {
    onError(err);
  }
});

// ---------- events ----------

function setConn(ok, msg) {
  const el = $("conn");
  el.textContent = ok ? "" : msg || tr("reconnecting");
  el.classList.toggle("bad", !ok);
}

let refreshTimer = 0;
let refreshChat = false;
function scheduleRefresh(chatToo) {
  refreshChat ||= chatToo;
  if (refreshTimer || document.hidden) return;
  refreshTimer = setTimeout(() => {
    refreshTimer = 0;
    loadTabs().catch(onError);
    if (refreshChat && current && !$("screen").open) loadChat(false).catch(onError);
    refreshChat = false;
  }, 150);
}

let outputTimer = 0;
let lastOutput = 0;
function refreshOutput() {
  outputTimer = 0;
  lastOutput = Date.now();
  if (current && !document.hidden && !$("screen").open) loadChat(false).catch(onError);
}

// subscribe を 1 行 1 JSON で読む。切れたら待ってつなぎ直す
async function listen() {
  let wait = 1000;
  while (!denied) {
    try {
      const r = await fetch(new URL("api/events", BASE), { mode: "same-origin", headers: WEB_HEADERS });
      if (r.status === 401 || r.status === 403) throw new AuthError();
      if (!r.ok || !r.body) throw new Error(`HTTP ${r.status}`);
      setConn(true);
      wait = 1000;
      const reader = r.body.pipeThrough(new TextDecoderStream()).getReader();
      let buf = "";
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        buf += value;
        let nl;
        while ((nl = buf.indexOf("\n")) >= 0) {
          const line = buf.slice(0, nl).trim();
          buf = buf.slice(nl + 1);
          if (!line) continue;
          let ev;
          try {
            ev = JSON.parse(line);
          } catch {
            continue;
          }
          if (ev.event === "output") {
            if (!outputTimer && current && ev.tabs?.includes(current) && !document.hidden)
              outputTimer = setTimeout(refreshOutput, Math.max(0, lastOutput + 1000 - Date.now()));
            continue;
          }
          if (ev.event === "hello") {
            scheduleRefresh(true);
            continue;
          }
          notifyApp(ev);
          if (ev.event === "state" && ev.tab?.id) {
            stopped.delete(ev.tab.id);
            answered.delete(ev.tab.id);
          }
          scheduleRefresh(ev.tab?.id === current);
        }
      }
    } catch (e) {
      if (e instanceof AuthError) {
        onError(e);
        return;
      }
    }
    setConn(false);
    await new Promise((res) => setTimeout(res, wait));
    wait = Math.min(wait * 2, 15000);
  }
}

// 画面に戻ったら最新にする (スマホは裏で接続が切れる)
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible" && !denied) scheduleRefresh(true);
});

// ---------- start ----------

$("screen").addEventListener("close", () => {
  $("desk").removeAttribute("src");
  scheduleRefresh(true);
});

async function start() {
  $("signin").hidden = true;
  $("app").hidden = false;
  try {
    await loadTabs();
  } catch (e) {
    onError(e);
    if (denied) return;
  }
  if (current) openTab(current, false);
  setInterval(() => {
    if (document.hidden) return;
    for (const timer of document.querySelectorAll("[data-since]")) {
      timer.textContent = elapsedTime(timer.dataset.since);
    }
  }, 1000);
  setInterval(() => {
    if (!denied && !document.hidden) scheduleRefresh(true);
  }, 10000);
  listen();
}

function applyStrings() {
  document.documentElement.lang = LANG;
  for (const el of document.querySelectorAll("[data-i18n]")) el.textContent = tr(el.dataset.i18n);
  for (const el of document.querySelectorAll("[data-i18n-label]")) el.setAttribute("aria-label", tr(el.dataset.i18nLabel));
  for (const el of document.querySelectorAll("[data-i18n-placeholder]")) el.placeholder = tr(el.dataset.i18nPlaceholder);
}

(function boot() {
  // /mdeck で開かれたら /mdeck/ へ
  if (location.pathname !== BASE.pathname && `${location.pathname}/` === BASE.pathname) {
    location.replace(BASE.pathname + location.search);
    return;
  }
  applyStrings();
  if (location.hash) history.replaceState(null, "", location.pathname + location.search);
  start();
})();
