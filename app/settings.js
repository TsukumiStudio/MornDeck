// Electron と iOS で同じ設定項目を使う。ターミナルの選択位置や入力は共有しない。
export async function openSettings(call, language, mobile = false) {
  const t = (ja, en) => (language === "ja" ? ja : en);
  const { el, dialog, status, content } = popup(
    t("MornDeckApp の設定", "MornDeckApp settings"),
    t,
  );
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
    permission();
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

function popup(title, t) {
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
  return { el, dialog, status, content, button };
}

export function ownerOptions(current, destinations = []) {
  return [
    ...new Set(
      ["morndeck-app", current, ...destinations.map((d) => d.owner)].filter(
        Boolean,
      ),
    ),
  ].sort();
}

export function openWebhooks(call, language, initialOwner, onChange) {
  const t = (ja, en) => (language === "ja" ? ja : en);
  const { el, dialog, status, content, button } = popup(
    t("Webhook の管理", "Manage webhooks"),
    t,
  );
  dialog.classList.add("webhooks");
  let busy = false;
  async function run(action, args = {}, confirmText = "") {
    if (busy) return;
    if (confirmText) {
      const confirm = el("dialog", "", "dialog sheet preferences");
      const message = el("form");
      message.append(
        el("p", confirmText),
        button(t("キャンセル", "Cancel"), () => confirm.close()),
        button(t("実行", "Apply"), () => confirm.close("yes"), "primary"),
      );
      confirm.append(message);
      dialog.append(confirm);
      confirm.showModal();
      await new Promise((resolve) => (confirm.onclose = resolve));
      confirm.remove();
      if (confirm.returnValue !== "yes") return;
    }
    busy = true;
    content.inert = true;
    status.textContent = "…";
    try {
      const v = await call({ action, ...args });
      if (!v.ok)
        throw new Error(
          v.error?.message || t("設定を取得できません", "Settings unavailable"),
        );
      if (v.destinations) {
        onChange?.(v.destinations);
        render(v);
      }
      status.textContent =
        "http" in v
          ? "HTTP " + (v.http || "—")
          : t(
              "登録済みのURLはホスト名まで表示します。変更は本体の通知先にも反映されます。",
              "Saved URLs show the host only. Changes affect the server.",
            );
    } catch (e) {
      status.textContent = e.message;
      content.append(button(t("再読み込み", "Reload"), () => run("read")));
    } finally {
      busy = false;
      content.inert = false;
    }
  }
  function render(v) {
    content.replaceChildren();
    const hooks = content;
    const owner = el("input"),
      url = el("input");
    owner.value = initialOwner;
    owner.placeholder = "owner";
    owner.maxLength = 32;
    url.type = "password";
    url.placeholder = "https://…";
    for (const input of [owner, url]) {
      input.autocomplete = "off";
      input.autocapitalize = "off";
      input.setAttribute("aria-label", input.placeholder);
    }
    const add = button(t("追加", "Add"), () =>
      run(
        "add",
        { owner: owner.value.trim(), url: url.value.trim() },
        t(
          "この通知先に回答を送りますか？",
          "Send replies to this destination?",
        ),
      ),
    );
    const reveal = button(t("入力内容を表示", "Show input"), () => {
      url.type = url.type === "password" ? "text" : "password";
      reveal.textContent =
        url.type === "password"
          ? t("入力内容を表示", "Show input")
          : t("入力内容を隠す", "Hide input");
    });
    hooks.append(owner, url, reveal, add);
    for (const { owner: name, host, id } of v.destinations) {
      const label = name + " · " + host + " · " + id.slice(-6);
      const args = { owner: name, id };
      hooks.append(
        el("p", label),
        button(t("変更", "Edit"), () => {
          owner.value = name;
          owner.disabled = true;
          url.value = "";
          url.focus();
          add.textContent = t("変更を保存", "Save changes");
          add.onclick = () =>
            run(
              "edit",
              { ...args, url: url.value.trim() },
              label +
                t(
                  " を変更します。以前の認証ヘッダーは引き継ぎません。",
                  " Replace URL and clear previous headers?",
                ),
            );
        }),
        button(t("テスト", "Test"), () =>
          run(
            "test",
            args,
            label + t(" にテスト送信しますか？", " Send test?"),
          ),
        ),
        button(t("削除", "Remove"), () =>
          run("remove", args, label + t(" を削除しますか？", " Remove?")),
        ),
      );
    }
  }
  run("read");
}
