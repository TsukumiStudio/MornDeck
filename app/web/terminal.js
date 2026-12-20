import { Terminal } from "./vendor/xterm.mjs";

const keys = {
  F12: "\x1b[24~", "⇧F12": "\x1b[24;2~", Esc: "\x1b", Tab: "\t", "Ctrl+C": "\x03",
  "↑": "\x1b[A", "↓": "\x1b[B", "←": "\x1b[D", "→": "\x1b[C", Enter: "\r",
};

const host = window.frameElement?.id === "desk" ? window.parent : null;
if (host && host.document.getElementById("screen").open) {
  attach().catch(() => {});
}

async function attach() {
  const url = new URL("api/terminal", import.meta.url);
  const dialog = host.document.getElementById("screen");
  const viewport = document.getElementById("viewport");
  const status = host.document.getElementById("screen-status");
  const term = new Terminal({
    fontFamily: 'Menlo, Consolas, "Noto Sans Mono", monospace',
    fontSize: innerWidth < 600 ? 11 : 14, scrollback: 0,
    theme: { background: "#151719", foreground: "#f2f2f2" },
  });
  const controller = new AbortController();
  const { signal } = controller;
  let id, size, timer;
  let text = "";
  let pending = false;

  function post(body, detach = false) {
    return fetch(url, {
      method: "POST", mode: "same-origin", keepalive: detach, signal: detach ? undefined : signal,
      headers: { "X-MornDeck-Web": "1", "Content-Type": "application/json" }, body: JSON.stringify(body),
    });
  }

  // 送信中の入力をまとめる。切断後の別のタブには再送しない。
  function queue(data = "") {
    text += data;
    if (id && !pending && !timer) timer = setTimeout(flush, 16);
  }
  async function flush() {
    timer = 0;
    if (signal.aborted || (!text && !size)) return;
    pending = true;
    let end = Math.min(text.length, 10000);
    if (end < text.length && /[\uD800-\uDBFF]/.test(text[end - 1])) end--;
    const body = { action: "input", id, ...size, text: text.slice(0, end) };
    text = text.slice(end);
    size = null;
    try {
      const r = await post(body);
      if (!r.ok) throw new Error();
      await r.text();
      pending = false;
      if (text || size) queue();
    } catch {
      controller.abort();
    }
  }

  function measure() {
    const screen = viewport.querySelector(".xterm-screen");
    const cell = screen.getBoundingClientRect();
    if (!cell.width || !cell.height) return;
    const cols = Math.min(400, Math.max(20, Math.floor(viewport.clientWidth * term.cols / cell.width)));
    const rows = Math.min(160, Math.max(6, Math.floor(viewport.clientHeight * term.rows / cell.height)));
    if (cols === term.cols && rows === term.rows) return;
    term.resize(cols, rows);
    size = { cols, rows };
    queue();
  }
  const observer = new ResizeObserver(measure);
  const stop = () => controller.abort();
  dialog.addEventListener("close", stop, { signal });
  window.addEventListener("pagehide", stop, { signal });
  try {
    term.open(viewport);
    measure();
    size = null;
    observer.observe(viewport);
    const response = await post({ action: "attach", cols: term.cols, rows: term.rows });
    id = response.headers.get("X-MornDeck-Screen");
    if (!response.ok || !response.body || !id) throw new Error();
    status.textContent = status.dataset.shared;
    term.onData(queue);
    term.attachCustomKeyEventHandler(event => {
      if (event.key !== "F12") return true;
      event.preventDefault();
      if (event.type === "keydown") queue(keys[event.shiftKey ? "⇧F12" : "F12"]);
      return false;
    });
    host.document.getElementById("keys").addEventListener("click", e => {
      const data = keys[e.target.closest("button")?.textContent];
      if (data) queue(data);
      term.focus();
    }, { signal });
    if (size) queue();
    term.focus();
    const reader = response.body.getReader();
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      await new Promise(resolve => term.write(value, resolve));
    }
  } finally {
    stop();
    clearTimeout(timer);
    observer.disconnect();
    if (id) post({ action: "detach", id }, true).catch(() => {});
    term.dispose();
    viewport.replaceChildren();
    if (dialog.open) status.textContent = status.dataset.disconnected;
  }
}
