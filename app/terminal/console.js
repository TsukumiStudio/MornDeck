// Shared keyboard and screen for the Mac and iPhone apps.
const palette = [
  "#13161d",
  "#df616b",
  "#64be82",
  "#dfb450",
  "#689bea",
  "#c488de",
  "#64bbcb",
  "#c5cad4",
  "#687084",
  "#ff8089",
  "#89e39c",
  "#ffd479",
  "#8fbaff",
  "#e4a4fa",
  "#83deef",
  "#ffffff",
];
function color(n, fallback) {
  if (n < 0) return fallback;
  if (n < 16) return palette[n];
  if (n >= 256) return "#" + (n - 256).toString(16).padStart(6, "0");
  if (n >= 232) return "hsl(0 0% " + (8 + (n - 232) * 10) / 2.55 + "%)";
  const levels = [0, 95, 135, 175, 215, 255];
  return (
    "rgb(" +
    [36, 6, 1]
      .map((step) => levels[Math.floor((n - 16) / step) % 6])
      .join(",") +
    ")"
  );
}
const keys = {
  F12: "\x1b[24~",
  Escape: "\x1b",
  Tab: "\t",
  Enter: "\r",
  Backspace: "\x7f",
  ArrowUp: "\x1b[A",
  ArrowDown: "\x1b[B",
  ArrowRight: "\x1b[C",
  ArrowLeft: "\x1b[D",
  Home: "\x1b[H",
  End: "\x1b[F",
  PageUp: "\x1b[5~",
  PageDown: "\x1b[6~",
  Delete: "\x1b[3~",
};

export function openConsole(call) {
  if (document.querySelector("dialog.mdeck-console")) return;
  const ja = navigator.language.startsWith("ja");
  const dialog = document.createElement("dialog");
  dialog.className = "mdeck-console";
  const add = (parent, tag, text = "") => {
    const el = document.createElement(tag);
    el.textContent = text;
    parent.append(el);
    return el;
  };
  const header = add(dialog, "header");
  const status = add(header, "strong");
  const title = ja ? "端末 · Mac と画面を共有中" : "Terminal · Shared with Mac";
  status.textContent = title;
  add(header, "button", ja ? "閉じる" : "Close").onclick = () => dialog.close();
  const viewport = add(dialog, "div");
  const canvas = add(viewport, "canvas");
  canvas.tabIndex = 0;
  canvas.setAttribute("aria-label", title);
  const bar = add(dialog, "footer");
  const input = add(dialog, "input");
  input.placeholder = ja
    ? "文字を入力・Return で送信"
    : "Type and press Return";
  input.autocapitalize = "none";
  input.autocomplete = "off";
  input.spellcheck = false;
  const ctx = canvas.getContext("2d");
  let timer,
    active,
    pending = "",
    sending = false;
  const cw = 9,
    ch = 19;
  function draw(v) {
    const scale = Math.min(2, window.devicePixelRatio || 1);
    canvas.width = v.cols * cw * scale;
    canvas.height = v.rows * ch * scale;
    canvas.style.width = v.cols * cw + "px";
    canvas.style.height = v.rows * ch + "px";
    ctx.scale(scale, scale);
    ctx.fillStyle = palette[0];
    ctx.fillRect(0, 0, cw * v.cols, ch * v.rows);
    ctx.font = "15px Menlo, monospace";
    for (const [x, y, fg, bg, text] of v.runs) {
      if (bg >= 0) {
        ctx.fillStyle = color(bg, palette[0]);
        ctx.fillRect(cw * x, ch * y, cw * text.length, ch);
      }
      ctx.fillStyle = color(fg, palette[7]);
      ctx.fillText(text, cw * x, ch * y + 15);
    }
    ctx.fillStyle = palette[15];
    ctx.fillRect(v.cursor[0] * cw, v.cursor[1] * ch + 17, cw, 2);
  }
  async function refresh() {
    clearTimeout(timer);
    if (!dialog.open || sending) return;
    if (document.hidden) {
      timer = setTimeout(refresh, 1000);
      return;
    }
    sending = true;
    const data = pending;
    pending = "";
    try {
      const v = await call({ active, keys: data });
      if (!dialog.open) return;
      if (!v.ok) throw new Error();
      if (v.detached) {
        dialog.close();
        return;
      }
      if (active && active !== v.active) pending = "";
      active = v.active;
      status.textContent = title;
      draw(v);
    } catch {
      pending = "";
      active = null;
      status.textContent = ja
        ? "再接続中 · 入力は再送しません"
        : "Reconnecting · Input not retried";
    } finally {
      sending = false;
      if (dialog.open) timer = setTimeout(refresh, pending ? 0 : 400);
    }
  }
  function send(data) {
    if (!active || !dialog.open) return;
    pending += data;
    void refresh();
  }
  for (const [label, code] of [
    ["F12", keys.F12],
    ["⇧F12", "\x1b[24;2~"],
    ["Esc", keys.Escape],
    ["Tab", "\t"],
    ["←", keys.ArrowLeft],
    ["↑", keys.ArrowUp],
    ["↓", keys.ArrowDown],
    ["→", keys.ArrowRight],
    ["↵", "\r"],
    ["⌫", "\x7f"],
    ["Ctrl+C", "\x03"],
    ["Ctrl+D", "\x04"],
  ]) {
    const b = add(bar, "button", label);
    b.onclick = () => {
      send(code);
      canvas.focus({ preventScroll: true });
    };
  }
  dialog.oncancel = (e) => e.preventDefault();
  dialog.onclose = () => {
    clearTimeout(timer);
    dialog.remove();
  };
  dialog.onkeydown = (e) => {
    if (e.isComposing || e.metaKey) return;
    if (e.target === input && e.key === "Enter") {
      e.preventDefault();
      if (active) {
        send(input.value + "\r");
        input.value = "";
      }
      return;
    }
    if (e.target !== canvas && e.key !== "Escape" && e.key !== "F12") return;
    let code = keys[e.key];
    if (e.shiftKey && e.key === "F12") code = "\x1b[24;2~";
    if (e.ctrlKey && e.key.length === 1)
      code = String.fromCharCode(e.key.toUpperCase().charCodeAt(0) & 31);
    else if (!code && e.key.length === 1) code = e.key;
    if (code) {
      e.preventDefault();
      send(code);
    }
  };
  canvas.onpaste = (e) => {
    e.preventDefault();
    input.value = e.clipboardData.getData("text/plain");
    input.focus();
  };
  canvas.onclick = (e) => {
    canvas.focus({ preventScroll: true });
    const point =
      Math.floor(e.offsetX / cw) + 1 + ";" + (Math.floor(e.offsetY / ch) + 1);
    send("\x1b[<0;" + point + "M\x1b[<0;" + point + "m");
  };
  document.body.append(dialog);
  dialog.showModal();
  canvas.focus();
  void refresh();
}
