// Electron と iOS で同じ設定項目を使う。ターミナルの選択位置や入力は共有しない。
export function openSettings(call) {
  const t = (ja, en) => (navigator.language.startsWith("ja") ? ja : en);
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
  const title = t("MornDeck の設定", "MornDeck settings");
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
      if (v.version) render(v);
      status.textContent =
        v.report?.join(" ") ||
        ("http" in v
          ? "HTTP " + (v.http || "—")
          : action === "check" && !v.update
            ? t("最新版です", "Up to date")
            : action === "read"
              ? "v" + v.version
              : t("完了", "Done"));
    } catch (e) {
      status.textContent = e.message;
      content.append(button(t("再読み込み", "Reload"), () => run("read")));
    } finally {
      busy = false;
      content.inert = false;
    }
  }
  const expanded = new Set();
  function render(v) {
    content.replaceChildren();
    function section(title) {
      const node = el("details");
      node.open = expanded.has(title);
      node.ontoggle = () => {
        if (node.isConnected)
          node.open ? expanded.add(title) : expanded.delete(title);
      };
      node.append(el("summary", title));
      content.append(node);
      return node;
    }
    const update = v.update
      ? button(t("本体を更新", "Install") + " " + v.update, () =>
          run(
            "upgrade",
            { version: v.update },
            t("新しいタブで更新しますか？", "Install in a new tab?"),
          ),
        )
      : button(t("本体の更新を確認", "Check server version"), () =>
          run("check"),
        );
    content.append(update);
    for (const m of v.meters) {
      const meter = el("progress");
      meter.max = 100;
      meter.value = m.used;
      meter.setAttribute("aria-label", m.name);
      content.append(
        el(
          "p",
          m.name +
            " · " +
            Math.round(m.used) +
            "% · " +
            m.pace +
            " · " +
            m.left,
        ),
        meter,
      );
    }
    const appearance = section(t("表示と入力", "Display and input"));
    const alerts = section(t("通知", "Notifications"));
    const set = (field, value) => run("set", { field, value });
    for (const [key, label] of Object.entries({
      usage: t("使用量", "Usage"),
      links: t("リンク", "Links"),
      completion: t("入力補完", "Completion"),
      preview: t("未読プレビュー", "Unread preview"),
      hidden: t("CUI のサイドバーを隠す", "Hide CUI sidebar"),
      notify: t("ポップアップ", "Pop-up"),
      quiet_hooked: t("Webhook 設定時は通知しない", "Mute tabs with webhooks"),
    })) {
      const row = el("label", "", "check");
      const input = el("input");
      input.type = "checkbox";
      input.checked = !!v[key];
      input.name = key;
      input.onchange = () => set(key, input.checked);
      row.append(input, label);
      (["notify", "quiet_hooked"].includes(key) ? alerts : appearance).append(
        row,
      );
    }
    for (const [key, name] of [
      ["sidebar", t("CUI サイドバー幅", "CUI sidebar width")],
      ["preview_width", t("未読プレビュー幅", "Preview width")],
    ]) {
      const label = el("label", name);
      const input = el("input");
      input.type = "number";
      input.min = 1;
      input.placeholder = t("自動", "Auto");
      input.value = v[key] ?? "";
      input.onchange = () => set(key, input.value ? Number(input.value) : null);
      label.append(input);
      appearance.append(label);
    }
    const sound = el("select");
    sound.setAttribute("aria-label", t("通知音", "Sound"));
    sound.add(new Option(t("通知音なし", "Silent"), ""));
    for (const name of v.sounds) sound.add(new Option(name, name));
    sound.value = v.sound || "";
    sound.onchange = () => set("sound", sound.value || null);
    alerts.append(
      sound,
      button(t("通知テスト", "Test notification"), () => run("alert")),
    );
    const agents = section(t("エージェントのフック", "Agent hooks"));
    for (const { name, status } of v.hooks) {
      agents.append(el("p", name + " · " + status));
      const modes = {
        default: t("インストール", "Install"),
        remove: t("削除", "Remove"),
      };
      if (name === "claude")
        Object.assign(modes, { plugin: "Plugin", settings: "settings.json" });
      for (const [mode, action] of Object.entries(modes))
        agents.append(
          button(action, () =>
            run("hook", { agent: name, mode }, name + " · " + action + "?"),
          ),
        );
    }
    const hooks = section("Webhook");
    const owner = el("input"),
      url = el("input");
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
    hooks.append(owner, url, add);
    for (const { owner: name, host, id } of v.destinations) {
      const label = name + " · " + host;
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
