// Electron と iOS で同じ設定項目を使う。ターミナルの選択位置や入力は共有しない。
export async function openSettings(call, language, mobile = false) {
  const t = (ja, en) => (language === "ja" ? ja : en);
  const el = (tag, text = "", cls = "") => {
    const node = document.createElement(tag);
    node.textContent = text;
    node.className = cls;
    return node;
  };
  function button(title, action, cls = "secondary") {
    const b = el("button", title, cls);
    b.type = "button";
    b.onclick = action;
    return b;
  }
  const dialog = el("dialog", "", "dialog sheet preferences");
  const form = el("form");
  form.onsubmit = (e) => e.preventDefault();
  const title = t("MornDeckApp の設定", "MornDeckApp settings");
  dialog.setAttribute("aria-label", title);
  const status = el("p", "…", "hint");
  status.setAttribute("role", "status");
  const content = el("div");
  const done = button(t("閉じる", "Close"), () => dialog.close());
  const header = el("header");
  header.append(el("h2", title), done);
  form.append(header, status, content);
  dialog.append(form);
  document.body.append(dialog);
  dialog.onclose = () => dialog.remove();
  dialog.showModal();
  status.textContent = mobile
    ? t(
        "この端末でアプリが受信した通知を表示します。アプリの終了中や休止中は届きません。",
        "Notifications are available while the app is connected and running.",
      )
    : t(
        "アプリが手前にないときに、このMacに通知します。",
        "Notify this Mac when MornDeckApp is not in focus.",
      );
  if (mobile) {
    const permission = () => {
      if (!window.mornNotifications) {
        status.textContent = t(
          "端末の通知が許可されていないため、アプリ内に表示します。",
          "Notifications are disabled on this device. Alerts will appear in the app.",
        );
      }
    };
    window.addEventListener("mornPermission", permission);
    dialog.addEventListener("close", () =>
      window.removeEventListener("mornPermission", permission),
    );
  }
  const values = await call();
  for (const [field, title] of [
    ["notifyAsk", t("回答が必要なとき", "When an answer is needed")],
    ["notifyDone", t("作業が完了したとき", "When an agent finishes")],
  ]) {
    const row = el("label", "", "check");
    const box = el("input");
    box.type = "checkbox";
    box.name = field;
    box.checked = values[field];
    box.onchange = async () => {
      box.disabled = true;
      try {
        const result = await call({ field, value: box.checked });
        box.checked = result[field];
      } catch {
        box.checked = !box.checked;
        status.textContent = t(
          "通知設定を保存できませんでした。",
          "Could not save notification settings.",
        );
      } finally {
        box.disabled = false;
      }
    };
    row.append(box, title);
    content.append(row);
  }
}
