// MornDeck のチャット画面。mdeck app の /api を呼ぶ。トークンは localStorage にだけ置き、URL には載せない
"use strict";

const $ = (id) => document.getElementById(id);
const TOKEN_KEY = "morndeck.token";
const STATE_LABEL = {
  starting: "Starting",
  blocked: "Needs you",
  idle: "Idle",
  working: "Working",
  waiting: "Needs you",
  done: "Done",
  auth_required: "Login expired",
};
// 送れない状態と、そのときに入力欄へ出す理由
const CANNOT_SEND = {
  working: "Working…",
  waiting: "Choose an option above",
  blocked: "Choose an option above",
  starting: "Starting…",
  auth_required: "Log in again in the terminal",
};

let token = localStorage.getItem(TOKEN_KEY) || "";
let tabs = [];
let current = new URLSearchParams(location.search).get("tab");
let chat = null; // 開いている会話 (/api/chat の答え)
let sending = false;

// ---------- API ----------

class AuthError extends Error {}

async function api(path, body) {
  const opts = { headers: { Authorization: `Bearer ${token}` } };
  if (body !== undefined) {
    opts.method = "POST";
    opts.headers["Content-Type"] = "application/json";
    opts.body = JSON.stringify(body);
  }
  const r = await fetch(path, opts);
  if (r.status === 401) throw new AuthError();
  const v = await r.json().catch(() => ({ ok: false, error: { code: "bad_reply", message: `HTTP ${r.status}` } }));
  return v;
}

function onError(e) {
  if (e instanceof AuthError) {
    localStorage.removeItem(TOKEN_KEY);
    token = "";
    showSignin("The token was not accepted. Paste it again.");
    return;
  }
  setConn(false);
}

// ---------- sign in ----------

function showSignin(msg) {
  $("app").hidden = true;
  $("signin").hidden = false;
  $("signin-error").hidden = !msg;
  $("signin-error").textContent = msg || "";
  $("token").focus();
}

$("signin-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  token = $("token").value.trim();
  try {
    const v = await api("api/tabs");
    if (!v.ok) throw new Error(v.error?.message || "failed");
    localStorage.setItem(TOKEN_KEY, token);
    $("token").value = "";
    start();
  } catch (err) {
    if (err instanceof AuthError) showSignin("The token was not accepted.");
    else showSignin("Cannot reach mdeck app.");
  }
});

// ---------- tab list ----------

function tabTitle(t) {
  return t.name || t.title || t.id;
}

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

function stateChip(state) {
  const el = document.createElement("span");
  el.className = `state ${state || "none"}`;
  el.textContent = STATE_LABEL[state] || "Shell";
  return el;
}

const timeFmt = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit" });
const dateFmt = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
const dayFmt = new Intl.DateTimeFormat(undefined, { weekday: "short", month: "short", day: "numeric" });

function shortTime(sec) {
  if (!sec) return "";
  const d = new Date(sec * 1000);
  return d.toDateString() === new Date().toDateString() ? timeFmt.format(d) : dateFmt.format(d);
}

function previewOf(t) {
  if (t.state === "working") return "Working…";
  if (t.state === "waiting" || t.state === "blocked") return "Waiting for your choice";
  const m = t.last;
  if (!m) return folderOf(t);
  // 一覧では Markdown の記号を外す
  const text = String(m.text ?? "").replace(/```[^\n]*|[*`]|^#+\s*/gm, "").replace(/\s+/g, " ").trim();
  return m.role === "user" ? `You: ${text}` : text;
}

function folderOf(t) {
  return t.cwd ? t.cwd.split(/[\\/]/).filter(Boolean).pop() : "";
}

function renderTabs() {
  const ul = $("tabs");
  ul.textContent = "";
  for (const t of tabs) {
    const li = document.createElement("li");
    const b = document.createElement("button");
    b.type = "button";
    b.className = "tab";
    b.dataset.id = t.id;
    if (t.id === current) b.setAttribute("aria-current", "true");
    const name = document.createElement("span");
    name.className = "tab-name";
    name.textContent = tabTitle(t);
    const time = document.createElement("span");
    time.className = "tab-time";
    time.textContent = shortTime(t.last?.time || t.last_used);
    const preview = document.createElement("span");
    preview.className = "tab-preview";
    preview.textContent = previewOf(t);
    const meta = document.createElement("span");
    meta.className = "tab-meta";
    meta.append(stateChip(t.state));
    if (t.unread && t.id !== current) {
      const dot = document.createElement("span");
      dot.className = "unread";
      dot.setAttribute("aria-label", "Unread");
      meta.append(dot);
    }
    b.append(avatar(t), name, time, preview, meta);
    b.addEventListener("click", () => openTab(t.id, true));
    li.append(b);
    ul.append(li);
  }
  if (!tabs.length) {
    const li = document.createElement("li");
    li.className = "notice";
    li.textContent = "No tabs. Open one in mdeck.";
    ul.append(li);
  }
}

async function loadTabs() {
  const v = await api("api/tabs");
  if (!v.ok) {
    setConn(false, v.error?.message);
    return;
  }
  tabs = v.tabs || [];
  renderTabs();
}

// ---------- chat ----------

function openTab(id, push) {
  current = id;
  chat = null;
  const url = new URL(location.href);
  url.searchParams.set("tab", id);
  if (push) history.pushState({ tab: id }, "", url);
  $("app").classList.add("in-chat");
  $("empty").hidden = true;
  $("chat").hidden = false;
  $("messages").textContent = "";
  $("input").value = "";
  autoGrow();
  renderTabs();
  renderHead(tabs.find((t) => t.id === id) || { id });
  loadChat(true).catch(onError);
}

function closeChat() {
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
  const av = avatar(t);
  av.id = "chat-avatar";
  $("chat-avatar").replaceWith(av);
  $("chat-name").textContent = tabTitle(t);
  // 狭い画面では後ろが切れるので、フォルダを先に出す。モデルが分かればエージェント名は省く
  const sub = [folderOf(t), t.model || t.agent || "shell"].filter(Boolean).join(" · ");
  $("chat-sub").textContent = sub;
  $("chat-sub").title = t.cwd || "";
  const chip = stateChip(t.state);
  chip.id = "chat-state";
  $("chat-state").replaceWith(chip);
}

async function loadChat(scroll) {
  const id = current;
  const v = await api(`api/chat?tab=${encodeURIComponent(id)}`);
  if (id !== current) return;
  if (!v.ok) {
    if (v.error?.code === "no_such_tab") {
      closeChat();
      return;
    }
    renderNotice(v.error?.message || "Cannot load the chat.", true);
    return;
  }
  const box = $("messages");
  const atBottom = box.scrollHeight - box.scrollTop - box.clientHeight < 80;
  chat = v;
  const t = tabs.find((x) => x.id === id);
  if (t) {
    Object.assign(t, v.tab, { unread: false });
    renderTabs();
  }
  renderHead(v.tab || t || { id });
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
  for (const m of chat.messages) {
    const d = new Date((m.time || 0) * 1000);
    const day = d.toDateString();
    if (day !== lastDay) {
      const el = document.createElement("div");
      el.className = "day";
      el.textContent = day === new Date().toDateString() ? "Today" : dayFmt.format(d);
      box.append(el);
      lastDay = day;
      prev = null;
    }
    const row = document.createElement("div");
    row.className = `row ${m.role === "user" ? "user" : "agent"}`;
    if (prev && prev.role === m.role && m.time - prev.time < 120) row.classList.add("same");
    const bubble = document.createElement("div");
    bubble.className = "bubble";
    if (m.role === "user" && m.kind === "choose") {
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
      bubble.append(renderMarkdown(String(m.text ?? "")));
    }
    const meta = document.createElement("div");
    meta.className = "meta";
    const via = m.source === "terminal" ? " · terminal" : m.source === "api" ? " · API" : "";
    meta.textContent = timeFmt.format(d) + (m.role === "user" ? via : "");
    row.append(bubble, meta);
    box.append(row);
    prev = m;
  }
  if (!chat.messages.length) renderNotice("No messages yet.");
  const state = chat.state;
  const agentRow = (el) => {
    const row = document.createElement("div");
    row.className = "row agent";
    row.append(el);
    box.append(row);
  };
  if ((state === "waiting" || state === "blocked") && chat.options?.length) agentRow(askCard());
  else if (state === "working") agentRow(typing());
  else if (state === "auth_required") renderNotice("The agent must log in again. Run /login (claude) or codex login in the terminal.", true);
  updateComposer();
}

// 質問の中身はエージェントと経路で形が違う (フックの tool と input、画面から読んだ prompt と details)
function questionText(q) {
  if (!q) return { title: "", detail: "" };
  if (typeof q === "string") return { title: q, detail: "" };
  const qs = q.input?.questions;
  if (Array.isArray(qs) && qs.length) return { title: qs[0].question || qs[0].header || "", detail: "" };
  if (q.prompt) return { title: q.prompt, detail: (q.details || []).join("\n") };
  if (q.tool) {
    const i = q.input || {};
    const detail = i.command || i.file_path || i.plan || i.url || i.description || "";
    return { title: `Allow ${q.tool}?`, detail: String(detail) };
  }
  if (q.message) return { title: q.message, detail: "" };
  return { title: "", detail: "" };
}

function askCard() {
  const card = document.createElement("div");
  card.className = "ask";
  const label = document.createElement("p");
  label.className = "ask-label";
  label.textContent = chat.state === "blocked" ? "Startup prompt" : "Needs your answer";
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
  const list = document.createElement("div");
  list.className = "options";
  for (const o of chat.options) {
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
  return card;
}

async function choose(o, question, list) {
  for (const b of list.querySelectorAll("button")) b.disabled = true;
  try {
    const v = await api("api/choose", { tab: current, n: o.n, label: o.label, question });
    if (!v.ok) renderNotice(v.error?.message || "Could not choose.", true);
    await loadChat(true);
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
  text.textContent = "Working";
  const stop = document.createElement("button");
  stop.type = "button";
  stop.className = "stop";
  stop.textContent = "Stop";
  stop.title = "Press Esc in the tab";
  stop.addEventListener("click", async () => {
    stop.disabled = true;
    try {
      await api("api/interrupt", { tab: current });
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
  const why = CANNOT_SEND[state];
  $("input").disabled = !!why || sending;
  $("input").placeholder = why || "Message";
  $("send").disabled = !!why || sending || !$("input").value.trim();
}

$("input").addEventListener("input", () => {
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
  sending = true;
  updateComposer();
  try {
    const v = await api("api/send", { tab: current, text });
    if (v.ok) {
      $("input").value = "";
      autoGrow();
    } else {
      renderNotice(v.error?.message || "Could not send.", true);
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

// ---------- events ----------

function setConn(ok, msg) {
  const el = $("conn");
  el.textContent = ok ? "" : msg || "Reconnecting…";
  el.classList.toggle("bad", !ok);
}

let refreshTimer = 0;
function scheduleRefresh(chatToo) {
  clearTimeout(refreshTimer);
  refreshTimer = setTimeout(() => {
    loadTabs().catch(onError);
    if (chatToo && current) loadChat(false).catch(onError);
  }, 150);
}

// subscribe を 1 行 1 JSON で読む。切れたら待ってつなぎ直す
async function listen() {
  let wait = 1000;
  while (token) {
    try {
      const r = await fetch("api/events", { headers: { Authorization: `Bearer ${token}` } });
      if (r.status === 401) throw new AuthError();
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
          if (ev.event === "hello") {
            scheduleRefresh(true);
            continue;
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
  if (document.visibilityState === "visible" && token) scheduleRefresh(true);
});

// ---------- start ----------

async function start() {
  $("signin").hidden = true;
  $("app").hidden = false;
  try {
    await loadTabs();
  } catch (e) {
    onError(e);
    if (!token) return;
  }
  if (current) openTab(current, false);
  listen();
}

(function boot() {
  // mdeck app pair が出すリンクの #token=... を読んで、URL から消す
  const m = location.hash.match(/token=([0-9a-fA-F]+)/);
  if (m) {
    token = m[1];
    localStorage.setItem(TOKEN_KEY, token);
    history.replaceState(null, "", location.pathname + location.search);
  }
  if ("serviceWorker" in navigator && window.isSecureContext) navigator.serviceWorker.register("sw.js").catch(() => {});
  if (token) start();
  else showSignin();
})();
