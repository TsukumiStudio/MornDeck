use super::*;

// ---------- connections ----------

pub(super) fn handle_conn(s: Shared, conn: UnixStream) -> std::io::Result<()> {
    let mut rd = BufReader::new(conn.try_clone()?);
    let mut line = String::new();
    // 1 行 (1 リクエスト) は 4MB まで。終わらない入力でメモリを使い切らない
    (&mut rd).take(4 << 20).read_line(&mut line)?;
    let mut w = conn;
    let req: Value = match serde_json::from_str(&line)
        .or_else(|e| serde_json::from_str(&quote_bare_ids(&line)).map_err(|_| e))
    {
        Ok(v) => v,
        Err(e) => return writeln!(w, "{}", err_json(&invalid(format!("not valid JSON: {e}")))),
    };
    if req["cmd"] == "attach" {
        return attach(s, rd, w, &req);
    }
    if req["cmd"] == "subscribe" {
        let (tx, rx) = channel();
        lock(&s).subs.push(tx);
        for l in rx {
            if writeln!(w, "{l}").is_err() {
                break;
            }
        }
        return Ok(());
    }
    let resp = api(&s, &req).unwrap_or_else(|e| err_json(&e));
    writeln!(w, "{resp}")
}

pub(super) fn validate_name<'a>(
    name: &str,
    mut taken: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    if name.is_empty()
        || name.chars().count() > 32
        || name.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("a name is 1-32 characters with no whitespace".into());
    }
    if name.chars().all(|c| c.is_ascii_digit()) {
        return Err("a name of digits only would be confused with a tab id".into());
    }
    if taken.any(|t| t == name) {
        return Err(format!("the name is already in use: {name}"));
    }
    Ok(())
}

pub(super) fn timeout(req: &Value, default_ms: u64) -> Duration {
    Duration::from_millis(
        req["timeout_ms"]
            .as_u64()
            .unwrap_or(default_ms)
            .min(1_800_000),
    )
}

pub(super) fn api(s: &Shared, req: &Value) -> Result<Value, String> {
    let sock = lock(s).sock.clone();
    // codex のフックは MornDeck の外の会話からも届く。どのタブのものか決まるまで中身は残さない
    let outside = req["cmd"] == "hook" && req["agent"] == "codex";
    if !outside && req["cmd"] != "app_settings" {
        log_event(&sock, "api", req);
    }
    let r = api_inner(s, req);
    match &r {
        Ok(v) => log_event(
            &sock,
            "api_ok",
            &json!({"cmd": req["cmd"], "ok": v["ok"], "id": v["id"], "state": v["state"], "error": v["error"]}),
        ),
        Err(e) => log_event(&sock, "api_error", &json!({"cmd": req["cmd"], "error": e})),
    }
    r
}

/// エラーの印。API のエラーは「印: 説明」の文字列で作り、返すときに {code, message} にする
pub(super) const ERROR_CODES: [&str; 9] = [
    "invalid",
    "no_such_tab",
    "busy",
    "not_ready",
    "not_found",
    "failed",
    "unknown_cmd",
    "self_tab",
    "tab_waiting",
];

/// 「印: 説明」を {ok: false, error: {code, message}} にする。印の無いものは failed
pub(super) fn err_json(e: &str) -> Value {
    let (code, message) = match e.split_once(": ") {
        Some((c, m)) if ERROR_CODES.contains(&c) => (c, m),
        _ => ("failed", e),
    };
    json!({"ok": false, "error": {"code": code, "message": message}})
}

/// 画面に出すときは印を外す
pub(super) fn err_message(e: &str) -> String {
    err_json(e)["error"]["message"]
        .as_str()
        .unwrap_or(e)
        .to_string()
}

pub(super) fn invalid(e: impl std::fmt::Display) -> String {
    format!("invalid: {e}")
}

/// API で受ける owner。空文字は無し
pub(super) fn owner_arg(req: &Value) -> Result<Option<String>, String> {
    match req["owner"].as_str().filter(|o| !o.is_empty()) {
        Some(o) => validate_name(o, std::iter::empty())
            .map(|_| Some(o.to_string()))
            .map_err(invalid),
        None => Ok(None),
    }
}

// 複数の質問を順番に描くエージェントでは、今表示されている選択肢で問いを特定する。
fn active_question(question: &Value, options: &[Value]) -> Value {
    let Some(questions) = question["input"]["questions"].as_array() else {
        return question.clone();
    };
    let mut result = question.clone();
    if let Some(q) = questions.iter().find(|q| {
        q["options"].as_array().is_some_and(|labels| {
            !labels.is_empty()
                && labels.len() <= options.len()
                && labels.iter().zip(options).all(|(l, o)| {
                    l["label"].as_str().is_some_and(|label| {
                        o["label"]
                            .as_str()
                            .is_some_and(|text| text.starts_with(label))
                    })
                })
        })
    }) {
        result["input"]["questions"] = json!([q]);
    }
    result
}

/// 待つ系 (open_tab / send / choose / wait / get_answer) の返し方。確認画面で止まっても時間切れでも ok:true で、state と timed_out で表す
pub(super) fn turn_json(st: &State, i: usize, timed_out: bool) -> Value {
    let t = &st.tabs[i];
    let state = status(t);
    // 作業中や選択肢の待ちで前回の回答を返すと、今の依頼の回答と取り違えるので本文は出さない
    let answer = if matches!(
        state,
        Some("working" | "starting" | "waiting" | "blocked" | "auth_required")
    ) {
        None
    } else {
        t.answer.clone()
    };
    let mut v = json!({"ok": true, "tab": st.tab_json(i), "state": state, "seq": t.answer_seq, "answer": answer, "timed_out": timed_out});
    if t.interrupted_choices {
        v["hint"] = json!(
            "A server restart interrupted a question. Ask the agent to repeat it before choosing."
        );
    }
    // 止まっているときと、フックでは分からないがカーソル付きのメニューが出ているとき (copilot など) に選択肢を返す。
    // 回答の文中の番号付きの行にはカーソルが付かないので、選択肢と取り違えない
    let options = screen_options(&t.term);
    if matches!(state, Some("waiting" | "blocked" | "auth_required"))
        || options.iter().any(|o| o["selected"] == true)
    {
        v["question"] = active_question(&t.question, &options);
        v["options"] = json!(options);
    }
    v
}

/// 通知先の一覧を書き換えて保存する。owner が無ければ全体の一覧
pub(super) fn store_webhooks(
    st: &mut State,
    owner: Option<&str>,
    hooks: Vec<Value>,
) -> Result<(), String> {
    let mut all = st.owner_webhooks.clone();
    match owner {
        Some(o) if hooks.is_empty() => drop(all.remove(o)),
        Some(o) => drop(all.insert(o.to_string(), json!(hooks))),
        None => {}
    }
    let (path, body) = match owner {
        Some(_) => (owner_webhooks_path(&st.sock), Value::Object(all.clone())),
        None => (webhooks_path(&st.sock), json!(hooks)),
    };
    write_atomic(&path, &body.to_string()).map_err(|e| format!("failed: cannot save: {e}"))?;
    // ヘッダーに送信キーを含むので本人だけが読めるようにする
    let _ = crate::sys::set_private(&path);
    match owner {
        Some(_) => st.owner_webhooks = all,
        None => st.webhooks = hooks,
    }
    Ok(())
}

pub(super) fn webhook_list(st: &State, owner: Option<&str>) -> Vec<Value> {
    match owner {
        Some(o) => st
            .owner_webhooks
            .get(o)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        None => st.webhooks.clone(),
    }
}

/// 一覧の返し方。ヘッダーは名前だけ (値は返さない)
pub(super) fn webhooks_json(st: &State, owner: Option<&str>) -> Value {
    let shown: Vec<Value> = webhook_list(st, owner)
        .iter()
        .map(|w| json!({"url": w["url"], "headers": w["headers"].as_object().map(|h| h.keys().cloned().collect::<Vec<_>>()).unwrap_or_default()}))
        .collect();
    json!({"ok": true, "owner": owner, "webhooks": shown})
}

/// 本体のキャッシュだけを使う。Web 画面の台数や更新頻度で取得回数を増やさない。
pub(super) fn usage_json(st: &State, now: u64) -> Value {
    use crate::usage::{Pace, ahead, elapsed, fmt_ahead, fmt_left, pace, rows};
    if !st.alerts.usage {
        return Value::Null;
    }
    Value::Array(
        rows(st.usage, now)
            .map(|(name, week)| {
                let Some(w) = week else {
                    return json!({"name":name,"used":null});
                };
                let diff = ahead(w, now);
                let status = match pace(w, diff) {
                    Pace::Within => "within",
                    Pace::Ahead => "ahead",
                    Pace::High => "high",
                };
                json!({"name":name, "used":w.used, "elapsed":elapsed(w, now) * 100.0,
               "pace":status, "difference":fmt_ahead(diff), "left":fmt_left(w, now),
               "resets_at":w.resets_at, "window":w.window})
            })
            .collect(),
    )
}

pub(super) fn api_inner(s: &Shared, req: &Value) -> Result<Value, String> {
    let cmd = req["cmd"].as_str().unwrap_or("");
    // タブの回答や画面を読む・送るものは、そのタブを使ったことにして既読にする
    if matches!(
        cmd,
        "send" | "press_keys" | "choose" | "get_answer" | "get_screen"
    ) {
        let mut st = lock(s);
        if let Ok(i) = st.find(&req["tab"]) {
            let id = st.tabs[i].id;
            settle_codex(s, &mut st, id);
            st.tabs[i].last_used = now_secs();
            if matches!(cmd, "send" | "press_keys" | "choose") {
                st.tabs[i].typed = Some(std::time::Instant::now());
            }
            if std::mem::take(&mut st.tabs[i].unread) {
                mark(s, &mut st);
            }
        }
    }
    // 呼んだ側のタブ (mdeck api / mcp が MDECK_TAB から付ける)。自分のタブに打ち込んだり閉じたりする事故を防ぐ
    let caller = lock(s).by_env(&req["caller"]);
    if matches!(cmd, "send" | "press_keys" | "choose" | "close_tab")
        && req["force"] != true
        && !req["tab"].is_null()
    {
        let st = lock(s);
        if let Ok(i) = st.find(&req["tab"])
            && Some(st.tabs[i].id) == caller
        {
            return Err(format!(
                "self_tab: tab {} is the tab you are running in. Pick another tab, or pass force: true if you really mean it",
                st.tabs[i].uid
            ));
        }
    }
    match cmd {
        "app_settings" => super::settings::handle(s, req),
        // mdeck doctor が読む、サーバーの版とフックの様子
        "version" => {
            // ロックの外で確かめる (id を起動する)
            let session_lost = crate::sys::session_lost();
            let stale_codex = crate::sys::stale_codex_daemons().0;
            let mut st = lock(s);
            st.session_lost = session_lost;
            st.stale_codex = stale_codex.clone();
            // 呼んだ側が新しいサーバーを起動するとき (restart の handoff) に引き継ぐ設定フォルダの場所
            let env: serde_json::Map<String, Value> = ["CLAUDE_CONFIG_DIR", "CODEX_HOME"]
                .into_iter()
                .filter_map(|k| Some((k.to_string(), json!(std::env::var(k).ok()?))))
                .collect();
            let hooks: Vec<Value> = hooks::status()
                .into_iter()
                .zip(hooks::files())
                .map(|((agent, status), (_, file))| json!({"agent": agent, "status": status.label(agent), "file": file}))
                .collect();
            let silent_tabs: Vec<Value> = st
                .tabs
                .iter()
                .filter_map(|t| Some(json!({"id": t.uid, "name": t.name, "agent": silent(t)?})))
                .collect();
            let policy = hooks::claude_policy()
                .map(|p| json!({"what": p.what, "plugin_helps": p.plugin_helps}));
            Ok(
                json!({"ok": true, "version": env!("CARGO_PKG_VERSION"), "pid": std::process::id(), "exe": std::env::current_exe().ok(),
                      "hooks": hooks, "hooks_received": st.hooks_received, "last_hook_at": st.last_hook, "received": st.received, "tabs": st.tabs.len(),
                      "silent_tabs": silent_tabs, "claude_policy": policy, "session_lost": session_lost, "stale_codex": stale_codex, "env": env}),
            )
        }
        "list_inputs" => {
            let sock = lock(s).sock.clone();
            inputlog::list(&sock, req)
        }
        "list_tabs" => {
            let st = lock(s);
            let tabs: Vec<Value> = (0..st.tabs.len())
                .map(|i| {
                    let mut t = st.tab_json(i);
                    if Some(st.tabs[i].id) == caller {
                        t["self"] = json!(true);
                    }
                    t
                })
                .collect();
            let mut result = json!({"ok": true, "tabs": tabs});
            if req["usage"] == true {
                result["usage"] = usage_json(&st, now_secs());
            }
            Ok(result)
        }
        // agent も run も無ければ claude。シェルだけは run: ""
        "open_tab" => {
            let cwd = req["cwd"].as_str().ok_or_else(|| {
                invalid("cwd (absolute path of the folder to start in) is required")
            })?;
            if !std::path::Path::new(cwd).is_dir() {
                return Err(invalid(format!("no such folder: {cwd}")));
            }
            let run_arg = req["run"].as_str();
            let agent = match req["agent"].as_str() {
                Some(a) if AGENTS.contains(&a) => Some(a),
                Some(a) => {
                    return Err(invalid(format!(
                        "agent must be {}: {a}",
                        AGENTS.join(" / ")
                    )));
                }
                None if run_arg.is_none() => Some("claude"),
                None => None,
            };
            if agent.is_some() && run_arg.is_some() {
                return Err(invalid("pass either agent or run, not both"));
            }
            let args = agent_args(agent, req["yolo"] == true, req["args"].as_str());
            let run = match agent {
                Some(a) => Some(
                    format!("{a} {}", args.as_deref().unwrap_or(""))
                        .trim_end()
                        .to_string(),
                ),
                None => run_arg.filter(|r| !r.is_empty()).map(str::to_string),
            };
            let name = req["name"]
                .as_str()
                .filter(|n| !n.is_empty())
                .map(str::to_string);
            if let Some(n) = &name {
                lock(s).check_name(n, None).map_err(invalid)?;
            }
            let owner = owner_arg(req)?;
            let id = new_tab(
                s,
                Some(cwd),
                run.as_deref(),
                name,
                false,
                owner,
                req["auto_yes"] == true,
            )?;
            if agent.is_some()
                && let Some(t) = lock(s).tab(id)
            {
                t.args = args;
                t.args_agent = agent.map(str::to_string);
                t.starting = true;
            }
            if agent.is_none() || !req["wait"].as_bool().unwrap_or(true) {
                let st = lock(s);
                let i = st.pos(id).ok_or("no_such_tab: no such tab")?;
                return Ok(json!({"ok": true, "tab": st.tab_json(i)}));
            }
            wait_ready(s, id, timeout(req, 60_000))
        }
        "close_tab" => {
            let mut st = lock(s);
            // tab の代わりに owner を渡すと、その owner のタブをまとめて閉じる (置き去りになったタブの片付け)
            if req["tab"].is_null() {
                let owner = owner_arg(req)?.ok_or_else(|| invalid("tab or owner is required"))?;
                let (mut closed, mut skipped) = (Vec::new(), Vec::new());
                for t in st
                    .tabs
                    .iter_mut()
                    .filter(|t| t.owner.as_deref() == Some(owner.as_str()))
                {
                    if Some(t.id) == caller && req["force"] != true {
                        skipped.push(t.uid.clone());
                        continue;
                    }
                    let _ = t.child.kill();
                    closed.push(t.uid.clone());
                }
                let mut v = json!({"ok": true, "closed": closed});
                if !skipped.is_empty() {
                    v["skipped_self"] = json!(skipped);
                }
                return Ok(v);
            }
            let i = st.find(&req["tab"])?;
            let id = st.tabs[i].uid.clone();
            st.tabs[i]
                .child
                .kill()
                .map_err(|e| format!("failed: {e}"))?;
            Ok(json!({"ok": true, "closed": [id]}))
        }
        "update_tab" => {
            let mut st = lock(s);
            let i = st.find(&req["tab"])?;
            let id = st.tabs[i].id;
            let owner = owner_arg(req)?;
            if !req["auto_yes"].is_null() && !req["auto_yes"].is_boolean() {
                return Err(invalid("auto_yes must be true or false"));
            }
            if let Some(n) = req["name"].as_str() {
                if !n.is_empty() {
                    st.check_name(n, Some(id)).map_err(invalid)?;
                }
                st.tabs[i].name = (!n.is_empty()).then(|| n.to_string());
            }
            if req["owner"].is_string() {
                st.tabs[i].owner = owner;
            }
            if let Some(value) = req["auto_yes"].as_bool() {
                st.tabs[i].auto_yes = value;
            }
            mark(s, &mut st);
            Ok(json!({"ok": true, "tab": st.tab_json(i)}))
        }
        // 指示を送る (貼り付けて Enter)。既定は回答か選択肢が出るまで待つ
        "send" => {
            let text = req["text"]
                .as_str()
                .filter(|t| !t.is_empty())
                .ok_or_else(|| invalid("text is required"))?;
            let wait = req["wait"].as_bool().unwrap_or(true);
            let request_id = req["request_id"].as_str().map(str::to_string);
            let (id, expect_seq) = {
                let mut st = lock(s);
                let i = st.find(&req["tab"])?;
                let t = &mut st.tabs[i];
                // 接続が切れて送り直された依頼は打ち込まず、最初の受付結果を返す
                if let Some(rid) = &request_id
                    && let Some((_, seq)) = t.requests.iter().find(|(r, _)| r == rid)
                {
                    let (tid, seq) = (t.id, *seq);
                    if !wait {
                        let i = st.pos(tid).ok_or("no_such_tab: no such tab")?;
                        return Ok(
                            json!({"ok": true, "tab": st.tab_json(i), "expect_seq": seq, "duplicate": true}),
                        );
                    }
                    drop(st);
                    let mut v = wait_turn(s, tid, timeout(req, 600_000))?;
                    v["expect_seq"] = json!(seq);
                    v["duplicate"] = json!(true);
                    return Ok(v);
                }
                // 質問や確認で止まっているタブに打ち込むと、本文と Enter がメニューに入り、選択中の項目が確定してしまう。
                // 今の質問と選択肢を付けて断る (答えるのは choose)。選択肢が画面に出ている間は force でも断る
                let menu = (t.state == Some("waiting") || !t.question.is_null())
                    && !screen_options(&t.term).is_empty();
                let follow = req["follow_up"] == true && t.state == Some("working");
                let menu = menu
                    || (follow
                        && screen_options(&t.term)
                            .iter()
                            .any(|o| o["selected"] == true));
                if t.state == Some("working") && !follow && req["force"] != true && !menu {
                    return Err("busy: the agent is working. Wait with get_answer (with timeout_ms) or pass force: true".into());
                }
                if menu || (t.state == Some("waiting") && req["force"] != true) {
                    let mut v = err_json(
                        "tab_waiting: the agent shows a question with choices, so nothing was typed (force does not override this). Answer it with choose, or close it with Esc (press_keys \"\\u001b\") and then send",
                    );
                    v["state"] = json!("waiting");
                    v["question"] = t.question.clone();
                    v["options"] = json!(screen_options(&t.term));
                    return Ok(v);
                }
                // 確認画面に指示を打ち込まないよう、起動待ちのタブには送らない (選択は choose)
                if t.starting {
                    return Err(format!(
                        "not_ready: the agent has not started (state: {}). Read options from get_answer and answer with choose",
                        status(t).unwrap_or("")
                    ));
                }
                let data = if t.term.mode().contains(TermMode::BRACKETED_PASTE) {
                    format!("\x1b[200~{text}\x1b[201~")
                } else {
                    text.to_string()
                };
                t.write_untracked_input(data.as_bytes())
                    .map_err(|e| format!("failed: {e}"))?;
                if let Some(rid) = request_id {
                    t.requests.push((rid, t.answer_seq + 1));
                    let extra = t.requests.len().saturating_sub(100);
                    t.requests.drain(..extra);
                }
                let r = (t.id, t.answer_seq + 1);
                let hidden = inputlog::no_echo(t);
                inputlog::record(
                    &st,
                    i,
                    "send",
                    hidden,
                    || json!({"text": inputlog::summary(text)}),
                );
                r
            };
            // 本文と同じ書き込みで送ると TUI がペーストの一部として扱い送信しない
            std::thread::sleep(Duration::from_millis(150));
            {
                let mut st = lock(s);
                let t = st.tab(id).ok_or("failed: the tab closed")?;
                if t.agent.is_none() && (!cfg!(unix) || !inputlog::no_echo(t)) {
                    t.shell_chat.begin();
                }
                t.write_untracked_input(b"\r")
                    .map_err(|e| format!("failed: {e}"))?;
                if t.agent.as_deref() == Some("codex") && text.trim() == "/clear" {
                    // /clear は Stop が来ない。新しい入力欄が落ち着くまで起動時と同じように待つ。
                    t.session = None;
                    t.answer = None;
                    t.codex_prompt = None;
                    t.starting = true;
                    set_state(s, &mut st, id, None);
                    mark(s, &mut st);
                } else if t.agent.is_some() {
                    set_state(s, &mut st, id, Some("working"));
                } else {
                    t.updated_at = Some(crate::web::now());
                }
            }
            if !wait {
                let st = lock(s);
                let i = st.pos(id).ok_or("no_such_tab: no such tab")?;
                return Ok(json!({"ok": true, "tab": st.tab_json(i), "expect_seq": expect_seq}));
            }
            let mut v = wait_turn(s, id, timeout(req, 600_000))?;
            v["expect_seq"] = json!(expect_seq);
            Ok(v)
        }
        // キーをそのまま送る (Esc で中断など)。作業中の扱いは変えない
        "press_keys" => {
            let keys = req["keys"]
                .as_str()
                .filter(|k| !k.is_empty())
                .ok_or_else(|| invalid("keys is required"))?;
            let mut st = lock(s);
            let i = st.find(&req["tab"])?;
            st.tabs[i]
                .write_untracked_input(keys.as_bytes())
                .map_err(|e| format!("failed: {e}"))?;
            if keys.contains(['\r', '\n']) {
                st.tabs[i].updated_at = Some(crate::web::now());
            }
            let hidden = inputlog::no_echo(&st.tabs[i]);
            inputlog::record(
                &st,
                i,
                "press_keys",
                hidden,
                || json!({"text": inputlog::keys_summary(keys)}),
            );
            Ok(json!({"ok": true, "tab": st.tab_json(i)}))
        }
        // 提示中の選択肢を番号で選ぶ。既定は次に止まるまで待つ
        "choose" => {
            let n = req["n"]
                .as_u64()
                .ok_or_else(|| invalid("n (option number) is required"))?;
            let id = {
                let mut st = lock(s);
                let i = st.find(&req["tab"])?;
                let t = &mut st.tabs[i];
                let options = screen_options(&t.term);
                let target = options
                    .iter()
                    .position(|o| o["n"] == n)
                    .ok_or_else(|| format!("not_found: no option {n}"))?;
                if req["expected_label"].is_string()
                    && req["expected_label"] != options[target]["label"]
                {
                    return Err(invalid("choices changed; refresh and choose again"));
                }
                // カーソルの印を除いた画面。数字を押した後もこれが同じなら、同じメニューが残っている
                let plain = |term: &Term<Listener>| -> Vec<String> {
                    screen_lines(term)
                        .iter()
                        .map(|l| l.replace(MARKERS, " ").trim_end().to_string())
                        .collect()
                };
                let before = plain(&t.term);
                press_choice(t, &options, target).map_err(|e| format!("failed: {e}"))?;
                t.updated_at = Some(crate::web::now());
                let t = &st.tabs[i];
                let logged = || {
                    json!({
                        "question": inputlog::question_text(&active_question(&t.question,&options)),
                        "choice": options[target]["label"].as_str().map(inputlog::summary),
                    })
                };
                let hidden = inputlog::no_echo(t);
                inputlog::record(&st, i, "choose", hidden, logged);
                let t = &mut st.tabs[i];
                let (id, codex) = (
                    t.id,
                    options[target]["numbered"] == true && cached_fg_agent(t) == Some("codex"),
                );
                let multi = t.question["tool"] == "AskUserQuestion"
                    && t.question["input"]["questions"]
                        .as_array()
                        .is_some_and(|q| q.len() > 1);
                drop(st);
                // claude の複数の問いは、1 問答えると次の問いを (フック無しで) 描く。次の問いなら waiting のまま返す。
                // 最後に答えると確かめの画面 (Submit answers / Cancel) になるので、Submit を押して返事を待つ
                if multi && next_ask_step(s, id, &before, &plain) {
                    let st = lock(s);
                    let i = st.pos(id).ok_or("no_such_tab: no such tab")?;
                    return Ok(turn_json(&st, i, false));
                }
                // codex には、数字ではカーソルが動くだけで確定しないメニューがある。画面がカーソル以外変わらず、
                // 選んだものにカーソルがあれば Enter で確定する (次の確認に描き替わっていたら送らない。claude は数字で確定する)
                if codex {
                    std::thread::sleep(Duration::from_millis(250));
                    let mut st = lock(s);
                    if let Some(t) = st.tab(id) {
                        let now = screen_options(&t.term);
                        if plain(&t.term) == before
                            && now.get(target).is_some_and(|o| o["selected"] == true)
                        {
                            let _ = t.write_untracked_input(b"\r");
                        }
                    }
                }
                id
            };
            if !req["wait"].as_bool().unwrap_or(true) {
                let st = lock(s);
                let i = st.pos(id).ok_or("no_such_tab: no such tab")?;
                return Ok(json!({"ok": true, "tab": st.tab_json(i)}));
            }
            {
                let mut st = lock(s);
                if st.tab(id).is_some_and(|t| t.agent.is_some() && !t.starting) {
                    set_state(s, &mut st, id, Some("working"));
                }
            }
            std::thread::sleep(Duration::from_millis(300));
            let starting = lock(s).tab(id).is_some_and(|t| t.starting);
            if starting {
                return wait_ready(s, id, timeout(req, 60_000));
            }
            wait_turn(s, id, timeout(req, 600_000))
        }
        // 今の回答 (作業中なら answer は null)。timeout_ms を渡すと、回答か選択肢が出るまで待つ
        "get_answer" => {
            let st = lock(s);
            let i = st.find(&req["tab"])?;
            if req["timeout_ms"].is_null() {
                let mut v = turn_json(&st, i, false);
                if req["shell_chat"] == true && st.tabs[i].agent.is_none() {
                    v["shell"] = st.tabs[i].shell_chat.messages();
                }
                return Ok(v);
            }
            let id = st.tabs[i].id;
            drop(st);
            wait_turn(s, id, timeout(req, 0))
        }
        // 内部用: 通知を押したときに、そのタブを画面に出す
        "show_tab" => {
            let mut st = lock(s);
            let i = st.find(&req["tab"])?;
            st.active = i;
            (st.prefix, st.menu, st.session) = (false, None, None);
            mark(s, &mut st);
            Ok(json!({"ok": true, "tab": st.tab_json(i)}))
        }
        "get_screen" => {
            let st = lock(s);
            let i = st.find(&req["tab"])?;
            Ok(json!({"ok": true, "tab": st.tab_json(i), "lines": screen_lines(&st.tabs[i].term)}))
        }
        "list_webhooks" => {
            let owner = owner_arg(req)?;
            Ok(webhooks_json(&lock(s), owner.as_deref()))
        }
        // 同じ URL は置き換える (ヘッダーの更新)
        "add_webhook" => {
            let owner = owner_arg(req)?;
            let hook = parse_webhook(&json!({"url": req["url"], "headers": if req["headers"].is_null() { json!({}) } else { req["headers"].clone() }})).map_err(invalid)?;
            let plain = plain_http(hook["url"].as_str().unwrap_or(""));
            let mut st = lock(s);
            let mut list = webhook_list(&st, owner.as_deref());
            if !list.contains(&hook) {
                list.retain(|w| w["url"] != hook["url"]);
                list.push(hook);
                store_webhooks(&mut st, owner.as_deref(), list)?;
            }
            let mut v = webhooks_json(&st, owner.as_deref());
            if plain {
                v["warning"] = json!(
                    "an http:// webhook receives the reply text and headers unencrypted; use https://"
                );
            }
            Ok(v)
        }
        "remove_webhook" => {
            let owner = owner_arg(req)?;
            let url = req["url"]
                .as_str()
                .ok_or_else(|| invalid("url is required"))?;
            let mut st = lock(s);
            let mut list = webhook_list(&st, owner.as_deref());
            let before = list.len();
            list.retain(|w| w["url"] != url);
            if list.len() == before {
                return Err(format!(
                    "not_found: URL is not registered: {}",
                    mask_url(url)
                ));
            }
            store_webhooks(&mut st, owner.as_deref(), list)?;
            Ok(webhooks_json(&st, owner.as_deref()))
        }
        // 登録した通知先に今すぐテストの通知を送り、届いたか (HTTP ステータス) を返す
        "test_webhooks" => {
            let owner = owner_arg(req)?;
            let (sock, mut list) = {
                let st = lock(s);
                (st.sock.clone(), webhook_list(&st, owner.as_deref()))
            };
            // 一度に全部へは送らない。送る通知先を 1 つ選ばせる
            let url = req["url"].as_str().ok_or_else(|| {
                invalid("url is required: test one webhook at a time (list_webhooks shows them)")
            })?;
            list.retain(|w| w["url"] == url);
            if list.is_empty() {
                return Err(format!(
                    "not_found: URL is not registered: {}",
                    mask_url(url)
                ));
            }
            let body = json!({"event": "test", "owner": owner, "message": "Test notification from MornDeck"});
            let results: Vec<Value> = std::thread::scope(|sc| {
                let hs: Vec<_> = list
                    .iter()
                    .map(|h| sc.spawn(|| post_webhook(&sock, h, &body)))
                    .collect();
                hs.into_iter()
                    .map(|h| h.join().unwrap_or(Value::Null))
                    .collect()
            });
            let failed = results
                .iter()
                .filter(|r| !(200..300).contains(&r["http"].as_u64().unwrap_or(0)))
                .count();
            if failed > 0 {
                let mut v = err_json(&format!("failed: {failed} webhook(s) not delivered"));
                v["results"] = json!(results);
                return Ok(v);
            }
            Ok(json!({"ok": true, "owner": owner, "results": results}))
        }
        // サーバーを止める (mdeck kill)。タブは保存し、次に起動したときに戻す
        "shutdown" => {
            let s = s.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                let mut st = lock(&s);
                let _ = write_atomic(&tabs_path(&st.sock), &snapshot(&st).to_string());
                for t in &mut st.tabs {
                    let _ = t.child.kill();
                }
                let _ = std::fs::remove_file(&st.sock);
                std::process::exit(0);
            });
            Ok(json!({"ok": true}))
        }
        // 内部用: サーバーを起動し直す。exe を渡すとその実行ファイルで起動する (手元のビルドで確かめるとき)
        "restart" => {
            let exe = req["exe"].as_str().map(std::path::PathBuf::from);
            if let Some(e) = &exe
                && !crate::sys::is_executable(e)
            {
                return Err(invalid(format!("not an executable file: {}", e.display())));
            }
            // 除くタブ (更新を打ち込んだタブ)。タブの ID か、移行の間は前の番号
            let except = if req["except"].is_null() {
                None
            } else {
                let st = lock(s);
                st.find(&req["except"]).ok().map(|i| st.tabs[i].uid.clone())
            };
            // handoff: このプロセスは止まるだけで、呼んだ側が新しいサーバーを起動する (終わったログインセッションから移るとき)
            let handoff = req["handoff"] == true;
            let s = s.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                if handoff {
                    hand_off(&s, except);
                } else {
                    restart(&s, except, exe);
                }
            });
            Ok(json!({"ok": true}))
        }
        // 内部用: claude / codex / copilot のフックから届く
        "hook" => {
            // 届いた経路 (settings.json か、プラグイン) と中身。両方に入っていると同じものが 2 回届く
            let via = req["via"].as_str().unwrap_or("settings").to_string();
            // 届いた時刻はロックを待つ前に取る (待っている間に重複の窓を越えないように)
            let arrived = std::time::Instant::now();
            let fingerprint = req["payload"].to_string();
            // v2 のフックはエージェントの JSON を payload のまま送ってくる
            let p = &req["payload"];
            let req = &if p.is_object() {
                // copilot は camelCase でイベント名が無いので、フックのコマンドが event を付けて送る
                let or = |a: &str, b: &str| {
                    if p[a].is_null() {
                        p[b].clone()
                    } else {
                        p[a].clone()
                    }
                };
                let event = if p["hook_event_name"].is_null() {
                    req["event"].clone()
                } else {
                    p["hook_event_name"].clone()
                };
                json!({"tab": req["tab"], "agent": req["agent"], "event": event, "message": p["last_assistant_message"],
                       "tool": or("tool_name", "toolName"), "input": or("tool_input", "toolArgs"), "session": or("session_id", "sessionId"), "reason": p["reason"], "cwd": p["cwd"], "error": p["error"],
                       "model": p["model"], "effort": p["effort"]["level"], "transcript": or("transcript_path", "transcriptPath")})
            } else {
                req.clone()
            };
            let agent = req["agent"].as_str().unwrap_or("agent").to_string();
            let ask = matches!(
                req["tool"].as_str(),
                Some("AskUserQuestion" | "request_user_input")
            );
            let event = req["event"].as_str().unwrap_or("");
            let state = match event {
                "SessionStart" => Some("idle"),
                "PreToolUse" if ask => Some("waiting"),
                "UserPromptSubmit" | "PreToolUse" | "PostToolUse" => Some("working"),
                "PermissionRequest" => Some("waiting"),
                "Stop" => Some("done"),
                // claude の API エラーでのターンの終わり。ログイン切れは auth_required、それ以外 (rate_limit など) は
                // 終わったことだけ知らせる (working のまま固まらないように)。本文はエラーの文 (「Login expired · Please run /login」など)
                "StopFailure" if AUTH_ERRORS.contains(&req["error"].as_str().unwrap_or("")) => {
                    Some("auth_required")
                }
                "StopFailure" => Some("done"),
                "SessionEnd" => None,
                _ => return Ok(json!({"ok": true})),
            };
            // 途中で /model などを変えても追うため、ターンの終わりと会話の始まりに会話の記録を読む (ロックの外で)
            // claude はターンの途中の応答も記録に書くので、道具を使った後にも読む (/model の切り替えをすぐ出す)
            let reads = match agent.as_str() {
                "claude" => matches!(event, "Stop" | "SessionStart" | "PostToolUse"),
                _ => matches!(event, "Stop" | "SessionStart"),
            };
            let (rec_model, rec_effort) = match req["transcript"].as_str() {
                Some(path) if reads => transcript_model(&agent, path),
                _ => (None, None),
            };
            let mut st = lock(s);
            st.hooks_received += 1;
            st.last_hook = now_secs();
            let sid = req["session"].as_str();
            // MDECK_TAB (タブの ID。入れ替える前から動いているエージェントなら前の番号)
            let hinted = st.by_env(&req["tab"]);
            let id = if agent == "codex" {
                match codex_tab(&st, hinted, sid, req["cwd"].as_str(), event) {
                    Some(id) => {
                        log_event(&st.sock, "api", req);
                        id
                    }
                    None => {
                        count_hook(&mut st, &agent, false);
                        return Ok(
                            json!({"ok": true, "ignored": "no tab runs this codex session"}),
                        );
                    }
                }
            } else {
                hinted.ok_or("no_such_tab: no tab has this MDECK_TAB")?
            };
            count_hook(&mut st, &agent, true);
            let t = st.tab(id).ok_or("no_such_tab: no such tab")?;
            t.hooked = true;
            // 同じイベントが別の経路 (settings.json とプラグイン) からもう届いていれば捨てる。同じ経路から続けて届いたものは別のイベント
            let now = arrived;
            t.recent_hooks
                .retain(|(_, _, at)| now.saturating_duration_since(*at) < DUPLICATE_WINDOW);
            if let Some(k) = t
                .recent_hooks
                .iter()
                .position(|(v, f, _)| *v != via && *f == fingerprint)
            {
                t.recent_hooks.remove(k);
                return Ok(json!({"ok": true, "ignored": "duplicate from another hook source"}));
            }
            t.recent_hooks.push((via, fingerprint, now));
            let pgrp = fg_pid(t);
            // タブの会話とは別の会話 (エージェントが中で起動した claude など) のフックは、タブの状態にも回答にも混ぜない。
            // 前面のプロセスが入れ替わった後の SessionStart だけは、起動し直した会話として受け入れる (SessionEnd 無しで落ちた後など)
            if let (Some(cur), Some(x)) = (t.session.as_deref(), sid)
                && cur != x
                // codex のタブは codex_tab が選んでいるので、新しい会話 (/new など) はそのまま受ける
                && !(event == "SessionStart" && (pgrp != t.session_pgrp || agent == "codex"))
            {
                return Ok(json!({"ok": true, "ignored": "another conversation"}));
            }
            // 起動し直しで止めた前のエージェントの SessionEnd (reason: other) は、再開した会話の SessionStart より後に届くことがある。
            // 再開した会話の終了として扱うと会話 ID を忘れ、次の起動し直しで再開できなくなる
            if event == "SessionEnd"
                && matches!(req["reason"].as_str(), None | Some("other"))
                && t.restored
                    .is_some_and(|at| t.starting || at.elapsed() < RESTORE_GRACE)
            {
                return Ok(json!({"ok": true, "ignored": "agent stopped by the previous server"}));
            }
            // /clear は同じエージェントがすぐ次の会話を始めるので、終了扱いにせず次の SessionStart を待つ
            if event == "SessionEnd" && req["reason"] == "clear" {
                t.session = None;
                t.auto_wait = None;
                t.interrupted_choices = false;
                return Ok(json!({"ok": true}));
            }
            // codex の SessionStart は最初の指示を送った後に届く。作業中のまま待つ (idle に戻すと send が待たずに返る)
            let state = if agent == "codex" && event == "SessionStart" && t.state == Some("working")
            {
                Some("working")
            } else {
                state
            };
            if state == Some("done") {
                // 本文の無い完了で前の回答を返さない
                t.answer = req["message"].as_str().map(str::to_string);
                t.answer_seq += 1;
            }
            // 受け入れたフックで、画面の確認から付けた waiting は終わり (捨てるフックでは消さない)
            t.screen_wait = false;
            t.question = if state == Some("waiting") {
                json!({"tool": req["tool"], "input": req["input"]})
            } else if state == Some("auth_required") {
                json!({"error": req["error"], "message": req["message"]})
            } else {
                Value::Null
            };
            if state.is_none() {
                t.session = None;
            } else if let Some(sid) = sid.filter(|x| t.session.as_deref() != Some(x)) {
                t.interrupted_choices = false;
                t.session = Some(sid.to_string());
                t.session_pgrp = pgrp;
            }
            if state.is_none() {
                (t.model, t.effort) = (None, None);
            } else {
                let given = |k: &str| {
                    req[k]
                        .as_str()
                        .filter(|v| !v.is_empty())
                        .map(str::to_string)
                };
                // ターンの終わりは記録のほうが新しい (claude のフックの model は SessionStart だけ)。
                // 会話の始まりはフックのほうが新しい (再開した会話の記録は前のモデルのまま)
                let pick = |rec: Option<String>, k: &str| {
                    if event == "SessionStart" {
                        given(k).or(rec)
                    } else {
                        rec.or_else(|| given(k))
                    }
                };
                if let Some(m) = pick(rec_model, "model") {
                    t.model = Some(m);
                }
                // claude のフックの effort は起動したときのままで、/model で替えても変わらない。記録から分かればそちらだけ
                let effort = if agent == "claude" {
                    rec_effort.or_else(|| t.effort.is_none().then(|| given("effort")).flatten())
                } else {
                    pick(rec_effort, "effort")
                };
                if let Some(e) = effort {
                    t.effort = Some(e);
                }
            }
            // ターンの終わりのフックは、最後の応答を記録に書き終える前に届くことがある。少し後にもう一度読む
            if event == "Stop"
                && let Some(path) = req["transcript"].as_str()
            {
                let (s2, path, who) = (s.clone(), path.to_string(), agent.clone());
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1500));
                    let (m, e) = transcript_model(&who, &path);
                    let mut st = lock(&s2);
                    if let Some(t) = st
                        .tab(id)
                        .filter(|t| t.agent.as_deref() == Some(who.as_str()))
                    {
                        let changed =
                            (m.is_some() && t.model != m) || (e.is_some() && t.effort != e);
                        t.model = m.or(t.model.take());
                        t.effort = e.or(t.effort.take());
                        if changed {
                            mark(&s2, &mut st);
                        }
                    }
                });
            }
            t.shell_chat.cancel();
            t.agent = state.map(|_| agent);
            t.starting = false;
            // 次のフックが届いたら、前の確認の時間切れで waiting に戻さない。
            t.auto_wait = None;
            if state == Some("waiting") && wants_yes(t) {
                t.auto_wait = Some(std::time::Instant::now());
                set_state(s, &mut st, id, Some("working"));
                return Ok(json!({"ok": true}));
            }
            set_state(s, &mut st, id, state);
            Ok(json!({"ok": true}))
        }
        c => Err(format!("unknown_cmd: unknown command: {c}")),
    }
}

/// 会話の記録 (JSONL) の最後の応答のモデルとエフォート。claude は応答 (assistant) の message.model と effort、
/// codex はターンの始めの turn_context の model と effort。後ろから少しずつ読み、無ければ (None, None)
type ModelEffort = (Option<String>, Option<String>);

/// codex の会話 ID の記録 (sessions/年/月/日/rollout-…-<ID>.jsonl)。フックの来ていない会話のモデルを読むのに使う
pub(super) fn codex_rollout(root: &std::path::Path, session: &str) -> Option<String> {
    let want = format!("-{session}.jsonl");
    let mut dirs = vec![root.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.to_string_lossy().ends_with(&want) {
                return Some(p.to_string_lossy().into_owned());
            }
        }
    }
    None
}

pub(super) fn transcript_model(agent: &str, path: &str) -> ModelEffort {
    use std::io::{Read, Seek, SeekFrom};
    let (key, pick): (&str, fn(&Value) -> ModelEffort) = match agent {
        "claude" => ("\"type\":\"assistant\"", |v| {
            let m = v["message"]["model"]
                .as_str()
                .filter(|m| !m.starts_with('<'));
            (
                m.map(str::to_string),
                v["effort"].as_str().map(str::to_string),
            )
        }),
        "codex" => ("\"type\":\"turn_context\"", |v| {
            let s = |k: &str| v["payload"][k].as_str().map(str::to_string);
            (s("model"), s("effort"))
        }),
        _ => return (None, None),
    };
    let Ok(mut f) = std::fs::File::open(path) else {
        return (None, None);
    };
    let Ok(len) = f.seek(SeekFrom::End(0)) else {
        return (None, None);
    };
    // ponytail: 後ろの 8MB まで。それより前にしか無ければ分からないまま (次のターンで読める)
    const CHUNK: u64 = 256 * 1024;
    let mut end = len;
    let mut tail: Vec<u8> = Vec::new();
    while end > 0 && len - end < 8 * 1024 * 1024 {
        let start = end.saturating_sub(CHUNK);
        let mut buf = vec![0; (end - start) as usize];
        if f.seek(SeekFrom::Start(start)).is_err() || f.read_exact(&mut buf).is_err() {
            return (None, None);
        }
        buf.extend_from_slice(&tail);
        tail = buf;
        end = start;
        // 先頭の行は切れているかもしれないので、ファイルの頭まで読んだとき以外は見ない
        let text = String::from_utf8_lossy(&tail);
        let mut lines: Vec<&str> = text.lines().collect();
        if end > 0 && !lines.is_empty() {
            lines.remove(0);
        }
        for l in lines.iter().rev().filter(|l| l.contains(key)) {
            if let Ok(v) = serde_json::from_str::<Value>(l) {
                let got = pick(&v);
                if got.0.is_some() {
                    return got;
                }
            }
        }
    }
    (None, None)
}

/// claude の StopFailure の error のうち、ログインし直さないと直らないもの
pub(super) const AUTH_ERRORS: [&str; 2] = ["authentication_failed", "oauth_org_not_allowed"];

/// settings.json とプラグインの両方から届く同じフックの、届く時刻の差の上限
pub(super) const DUPLICATE_WINDOW: Duration = Duration::from_secs(5);

/// エージェントが前面で動いているのに、フックが一度も届いていないタブ (開いてから少し待つ)
pub(super) fn silent(t: &Tab) -> Option<&'static str> {
    // codex は最初の指示までフックを送らないので対象にしない (信頼していないときは待ちの時間切れの hint が出る)
    let agent = cached_fg_agent(t).filter(|a| *a != "codex")?;
    (!t.hooked
        && t.fg_since
            .get()
            .is_some_and(|at| at.elapsed() > Duration::from_secs(20)))
    .then_some(agent)
}

/// フックが届かないときの案内。組織の設定で止められていればそれを言う
pub(super) fn no_hooks_hint(agent: &str) -> String {
    match (agent, hooks::claude_policy()) {
        ("claude", Some(p)) if p.plugin_helps && hooks::plugin_installed() => format!(
            "no hook has arrived from this tab: the hooks are installed as a plugin, which Claude Code loads at start. Restart claude in this tab (or run /reload-plugins in it). Policy: {}",
            p.what
        ),
        ("claude", Some(p)) if p.plugin_helps => format!(
            "no hook has arrived from this tab: Claude Code skips hooks in settings.json because of {}. Install them as a plugin: mdeck hooks plugin",
            p.what
        ),
        ("claude", Some(p)) => format!(
            "no hook has arrived from this tab: Claude Code runs no hooks because of {}",
            p.what
        ),
        _ => format!(
            "no hook has arrived from this tab although {agent} is running. Run mdeck doctor"
        ),
    }
}

/// エージェントごとに、タブに入ったフックと、どのタブのものでもなかったフックを数える (mdeck doctor)
fn count_hook(st: &mut State, agent: &str, matched: bool) {
    let now = now_secs();
    let e = st
        .received
        .entry(agent.to_string())
        .or_insert_with(|| json!({"n": 0, "ignored": 0, "last": 0}));
    let key = if matched { "n" } else { "ignored" };
    e[key] = json!(e[key].as_u64().unwrap_or(0) + 1);
    if matched {
        e["last"] = json!(now);
    }
}

/// 打ち込んでから、その会話の最初のフックが届くまでに見込む時間
pub(super) const CODEX_BIND: Duration = Duration::from_secs(60);

/// codex のフックがどのタブのものかを決める。codex は常駐のサーバーがフックを動かすので、フックの環境変数 (hinted) は当てにならず、
/// MornDeck の外の会話 (デスクトップアプリなど) のフックも届く。
/// 会話 ID を覚えているタブがあればそれ。無ければ、会話の始まり (SessionStart / UserPromptSubmit) のときだけ、
/// 前面で codex が動いていて cwd が同じで、直前に打ち込んだタブに結び付ける (打ち込んでいないタブに、外の会話を結び付けない)。
/// まだ会話の決まっていないタブを優先し、複数あれば最後に打ち込んだタブ
pub(super) fn codex_tab(
    st: &State,
    hinted: Option<u32>,
    sid: Option<&str>,
    cwd: Option<&str>,
    event: &str,
) -> Option<u32> {
    if let Some(t) = sid.and_then(|x| st.tabs.iter().find(|t| t.session.as_deref() == Some(x))) {
        return Some(t.id);
    }
    if !matches!(event, "SessionStart" | "UserPromptSubmit") {
        return None;
    }
    let real = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    let cwd = cwd.map(real);
    let same_dir = |t: &Tab| {
        cwd.as_ref()
            .is_none_or(|c| tab_cwd(t).is_some_and(|d| real(&d) == *c))
    };
    let typed = |t: &Tab| {
        t.typed.is_some_and(|at| at.elapsed() < CODEX_BIND)
            || (t.session.is_none() && t.state == Some("working"))
    };
    // ほかのエージェントの会話が動いているタブ (中で codex を呼んだ claude など) は選ばない
    let other = |t: &Tab| t.session.is_some() && t.agent.as_deref().is_some_and(|a| a != "codex");
    let mut found: Vec<&Tab> = st
        .tabs
        .iter()
        .filter(|t| cached_fg_agent(t) == Some("codex") && !other(t) && typed(t) && same_dir(t))
        .collect();
    if found.iter().any(|t| t.session.is_none()) {
        found.retain(|t| t.session.is_none());
    } else if event != "SessionStart" {
        return None;
    }
    found
        .iter()
        .max_by_key(|t| (t.typed, Some(t.id) == hinted))
        .map(|t| t.id)
}

// シェルスクリプトや node 経由の起動では実行名だけでエージェントを識別できない。
#[cfg(unix)]
fn back_at_shell(t: &Tab) -> bool {
    fg_pid(t).is_some_and(|pid| t.child.process_id() == Some(pid as u32))
}

#[cfg(windows)]
fn back_at_shell(t: &Tab) -> bool {
    (t.agent.as_deref() == Some("codex") || !t.hooked) && fg_pid(t).is_none()
}

/// 起動待ちの codex のタブは、入力欄が出ていれば起動したとみなす (SessionStart は最初の指示まで届かない)。
/// 描いている途中の画面 (更新の確認のメニューが出かかっているなど) で決めないよう、画面が 1.5 秒変わらないことを確かめる。
/// 終わった codex (SessionEnd が届かない) のタブは、エージェント無しに戻す
pub(super) fn settle_codex(s: &Shared, st: &mut State, id: u32) {
    let Some(t) = st.tab(id) else { return };
    let front = cached_fg_agent(t);
    // シェルから直接立ち上げたタブも、最初の会話を待たず一覧に知らせる。
    if let Some(agent) = front
        && t.agent.is_none()
        && !t.starting
    {
        t.shell_chat.cancel();
        t.agent = Some(agent.into());
        t.starting = agent == "codex";
        t.gone = None;
        if t.starting {
            let i = st.pos(id).unwrap();
            st.emit(json!({"event":"agent_started","tab":st.tab_json(i)}));
            mark(s, st);
        } else {
            set_state(s, st, id, Some("idle"));
        }
        return;
    }
    let runs = front == Some("codex");
    if t.starting && runs {
        let lines = screen_lines(&t.term);
        if !codex_prompt(&lines) {
            t.codex_prompt = None;
            return;
        }
        match &t.codex_prompt {
            Some((at, seen)) if *seen == lines => {
                if at.elapsed() < Duration::from_millis(1500) {
                    return;
                }
            }
            _ => {
                t.codex_prompt = Some((std::time::Instant::now(), lines));
                return;
            }
        }
        t.codex_prompt = None;
        t.starting = false;
        t.agent = Some("codex".into());
        set_state(s, st, id, Some("idle"));
    } else if front.is_some() || (t.agent.is_some() && !back_at_shell(t)) {
        t.gone = None;
    } else if t.agent.is_some()
        && (!t.starting || t.codex_prompt.is_some())
        && t.restored.is_none_or(|at| at.elapsed() >= RESTORE_GRACE)
        && t.gone.get_or_insert_with(std::time::Instant::now).elapsed() > Duration::from_secs(2)
    {
        t.agent = None;
        t.session = None;
        t.gone = None;
        t.starting = false;
        t.codex_prompt = None;
        t.model = None;
        t.effort = None;
        t.question = Value::Null;
        set_state(s, st, id, None);
    }
}

/// 1 つの通知先にテストの通知 (event: test) を送り、結果を返す (設定の通知先の行の Test)
pub(super) fn test_one_webhook(s: &Shared, owner: &str, url: &str) -> Vec<String> {
    let line = match api(
        s,
        &json!({"cmd": "test_webhooks", "owner": owner, "url": url}),
    ) {
        Err(e) => format!("failed  {}", err_message(&e)),
        Ok(v) => {
            let r = &v["results"][0];
            match (r["error"].as_str(), r["http"].as_u64().unwrap_or(0)) {
                (Some(e), _) => format!("failed  {}  {e}", r["url"].as_str().unwrap_or("")),
                (None, http) if (200..300).contains(&http) => {
                    format!("ok  HTTP {http}  {}", r["url"].as_str().unwrap_or(""))
                }
                (None, http) => format!("failed  HTTP {http}  {}", r["url"].as_str().unwrap_or("")),
            }
        }
    };
    vec![format!("Test sent to {owner} (event: test)"), line]
}

/// 再開した後、前のサーバーが止めたエージェントの SessionEnd が届きうる時間
pub(super) const RESTORE_GRACE: Duration = Duration::from_secs(30);

/// 起動待ちのタブは、確認画面が出ていれば blocked、出ていなければ starting と見せる。
pub(super) fn status(t: &Tab) -> Option<&'static str> {
    if !t.starting {
        return t.state;
    }
    Some(if screen_options(&t.term).is_empty() {
        "starting"
    } else {
        "blocked"
    })
}

pub(super) fn set_state(s: &Shared, st: &mut State, id: u32, state: Option<&'static str>) {
    changed(s, st);
    let Some(i) = st.tabs.iter().position(|t| t.id == id) else {
        return;
    };
    let changed = st.tabs[i].state != state;
    // メニューに打った数字などを次の手入力の行に混ぜない (選択肢が出たときと閉じたときに打ちかけの行を捨てる)
    if changed && (state == Some("waiting") || st.tabs[i].state == Some("waiting")) {
        st.tabs[i].line.clear();
    }
    st.tabs[i].state = state;
    if matches!(state, Some("working" | "waiting" | "done") | None) {
        st.tabs[i].interrupted_choices = false;
    }
    // 作業中の追加入力やツールの実行では working のままでも時刻を進める。
    if matches!(
        state,
        Some("working" | "waiting" | "done" | "auth_required")
    ) {
        st.tabs[i].updated_at = Some(crate::web::now());
    }
    if changed {
        st.tabs[i].failed_stop = false;
        st.tabs[i].working_since = if state == Some("working") {
            st.tabs[i].updated_at
        } else {
            None
        };
    }
    if matches!(state, Some("done" | "idle")) {
        st.tabs[i].auth_alerted = false;
    }
    // ログイン切れは、次に回答が届くまで 1 回だけ知らせる (止まったタブへ依頼が届くたびに鳴らさない)
    if state == Some("auth_required") {
        if !changed || st.tabs[i].auth_alerted {
            mark(s, st);
            return;
        }
        st.tabs[i].auth_alerted = true;
        let ev = json!({"event": "state", "tab": st.tab_json(i), "state": state, "error": st.tabs[i].question["error"], "message": st.tabs[i].question["message"]});
        st.notify(ev);
        alert_auth(st, i);
        mark(s, st);
        return;
    }
    let mut ev = json!({"event": "state", "tab": st.tab_json(i), "state": state});
    if state == Some("done") {
        ev["answer"] = json!(st.tabs[i].answer);
        ev["seq"] = json!(st.tabs[i].answer_seq);
    }
    // done は回答ごとに seq が進むので、done が続いても (UserPromptSubmit の無いターンなど) 毎回送る
    if !changed && state != Some("done") {
        return;
    }
    st.notify(ev);
    if state == Some("done")
        && let Some(i) = st.tabs.iter().position(|t| t.id == id)
    {
        // 画面で表示中のタブは見たことにする
        let seen = i == st.active && !st.clients.is_empty();
        st.tabs[i].unread = !seen;
        if !seen {
            alert(st, i);
        }
    }
    mark(s, st);
    if state == Some("waiting") {
        let s = s.clone();
        std::thread::spawn(move || {
            // フックは選択肢の描画より先に届くので、画面が出揃うのを待ってから読む
            std::thread::sleep(Duration::from_millis(500));
            let mut st = lock(&s);
            let Some(i) = st
                .tabs
                .iter()
                .position(|t| t.id == id && t.state == Some("waiting"))
            else {
                return;
            };
            let t = &st.tabs[i];
            let ev = json!({"event": "choices", "tab": st.tab_json(i), "question": t.question, "options": screen_options(&t.term)});
            st.notify(ev);
        });
    }
}

/// 自由な権限のフラグは args に入れ、復元 (resume) でも付くようにする
pub(super) fn agent_args(agent: Option<&str>, yolo: bool, args: Option<&str>) -> Option<String> {
    match YOLO
        .iter()
        .find(|(a, _)| Some(*a) == agent)
        .filter(|_| yolo)
    {
        Some((_, flag)) => Some(
            format!("{flag} {}", args.unwrap_or(""))
                .trim_end()
                .to_string(),
        ),
        None => args.map(str::to_string),
    }
}

/// 選択肢 target を選ぶキーを送る。番号の無い選択肢は矢印で動かして Enter
/// 複数の問いの AskUserQuestion で 1 問答えた後の画面を少し待って見る。次の問いが出ていれば true。
/// 確かめの画面 (Submit answers) なら Submit を押して false (返事を待つ)。どちらでもなければ false
fn next_ask_step(
    s: &Shared,
    id: u32,
    before: &[String],
    plain: &dyn Fn(&Term<Listener>) -> Vec<String>,
) -> bool {
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(100));
        let mut st = lock(s);
        let Some(t) = st.tab(id) else {
            return false;
        };
        if plain(&t.term) == before {
            continue;
        }
        let options = screen_options(&t.term);
        // 描き替えの途中 (選択肢がまだ無い) は待つ
        if options.is_empty() {
            continue;
        }
        if let Some(k) = options.iter().position(|o| o["label"] == "Submit answers") {
            let _ = press_choice(t, &options, k);
            return false;
        }
        return true;
    }
    false
}

pub(super) fn press_choice(t: &mut Tab, options: &[Value], target: usize) -> Result<(), String> {
    let keys = if options[target]["numbered"] == true {
        options[target]["n"].to_string()
    } else {
        let cur = options
            .iter()
            .position(|o| o["selected"] == true)
            .unwrap_or(0) as i64;
        let app = t.term.mode().contains(TermMode::APP_CURSOR);
        let (up, down) = if app {
            ("\x1bOA", "\x1bOB")
        } else {
            ("\x1b[A", "\x1b[B")
        };
        let d = target as i64 - cur;
        format!(
            "{}\r",
            if d < 0 { up } else { down }.repeat(d.unsigned_abs() as usize)
        )
    };
    t.write_untracked_input(keys.as_bytes())
        .map_err(|e| e.to_string())
}

/// 実行の確認なら、今回だけ許可する選択肢の位置 (最初の Yes、無ければ「Allow」)。質問や他の選択肢は None。
/// 確認とみなすのは、どの選択肢も Yes / No / Allow… / Always allow / Cancel / Deny / Decline で始まり、断る選択肢があるもの。
/// 「Allow for this session」「Always allow」は許可を覚えるので選ばない
pub(super) fn yes_choice(options: &[Value]) -> Option<usize> {
    // 選択肢の頭の語。codex は説明を 2 つ以上の空白の後ろに並べる (「Allow   Run the tool and continue」)
    let head = |o: &Value| {
        let l = o["label"].as_str().unwrap_or("").trim();
        l.split("  ").next().unwrap_or("").trim().to_lowercase()
    };
    let starts = |o: &Value, words: &[&str]| words.iter().any(|w| head(o).starts_with(w));
    let yes = |o: &Value| starts(o, &["yes"]);
    let no = |o: &Value| starts(o, &["no", "cancel", "deny", "decline"]);
    let allow = |o: &Value| starts(o, &["allow", "always allow"]);
    if !options.iter().any(no) || !options.iter().all(|o| yes(o) || no(o) || allow(o)) {
        return None;
    }
    options
        .iter()
        .position(yes)
        .or_else(|| options.iter().position(|o| head(o) == "allow"))
}

/// 自動 Yes の対象か。質問 (AskUserQuestion) と計画の承認は自動で答えない
pub(super) fn wants_yes(t: &Tab) -> bool {
    t.auto_yes
        && !matches!(
            t.question["tool"].as_str(),
            Some("AskUserQuestion" | "request_user_input" | "ExitPlanMode")
        )
}

/// 自動 Yes のタブを見張り、実行の確認 (選択肢が全部 Yes / No で始まり、カーソルの付いたメニュー) が描かれたら最初の Yes を選ぶ。
/// フックの直後は確認がまだ描かれていないことがあり、フックの来ない確認もあるので、画面を見て答える。
/// 完了や待機中のタブも見る (メインの会話が終わった後に、背景のサブエージェントが確認を出すことがある)。
/// 回答の文中の番号付きの行にはカーソル (❯) が付かないので、カーソル付きのメニューだけに答える
pub(super) fn auto_yes_loop(s: Shared) {
    let mut seen = 0;
    loop {
        // 出力が続いても 0.3 秒に 1 回だけ見る。何も変わっていなければ、変わるまで眠る
        std::thread::sleep(Duration::from_millis(300));
        let mut st = lock(&s);
        // 時間で見切るもの (auto_wait) があるときと、画面が動かないままオンにされたときのために、長くても 2 秒で見直す
        if st.changes == seen
            && !st
                .tabs
                .iter()
                .any(|t| t.auto_wait.is_some() || t.auto_ok.is_some())
        {
            st = wait_change(&s, st, Duration::from_secs(2));
        }
        seen = st.changes;
        let ids: Vec<u32> = st.tabs.iter().map(|t| t.id).collect();
        for id in ids {
            settle_codex(&s, &mut st, id);
        }
        // 作業中も端末出力の変化だけをまとめて送る。本文は開いている GUI が取りに来る。
        let updates: Vec<_> = st
            .tabs
            .iter_mut()
            .filter_map(|t| std::mem::take(&mut t.output_dirty).then(|| t.uid.clone()))
            .collect();
        if !updates.is_empty() && !st.subs.is_empty() {
            let line = json!({"event":"output","tabs":updates}).to_string();
            st.subs.retain(|sub| sub.send(line.clone()).is_ok());
        }
        screen_waits(&s, &mut st);
        screen_auth(&s, &mut st);
        let now = std::time::Instant::now();
        // 押したときと、カーソル付きのメニューがあるのに答えなかったときを残す (止まったときに理由を追えるように)
        let sock = st.sock.clone();
        for i in 0..st.tabs.len() {
            let t = &mut st.tabs[i];
            // フックが届かずエージェントと分からないタブでも、オンなら答える
            if !wants_yes(t) {
                continue;
            }
            let lines = screen_lines(&t.term);
            // 自動 OK: 完了したタブの入力欄に OK を含む候補が出ていれば (見ているタブでも) その文を打ち、次の回に Enter を送る
            if let Some(at) = t.auto_ok {
                if now.saturating_duration_since(at) >= Duration::from_millis(150) {
                    t.auto_ok = None;
                    let _ = t.write_untracked_input(b"\r");
                    log_event(
                        &sock,
                        "auto_yes",
                        &json!({"tab": t.uid, "name": t.name, "entered": "OK"}),
                    );
                }
                continue;
            }
            if t.state == Some("done")
                && t.auto_pressed.as_ref() != Some(&lines)
                && let Some(text) = ok_in_input(&t.term)
            {
                // 候補の文を打つ (打ち込み済みなら空で、Enter だけ送る)
                let _ = t.write_untracked_input(text.as_bytes());
                t.auto_ok = Some(now);
                t.auto_pressed = Some(lines);
                continue;
            }
            // 押しても画面が変わらない codex のメニューは、Yes にカーソルがあれば Enter で確定する (1 回だけ)
            if t.auto_pressed.as_ref() == Some(&lines)
                && !t.auto_entered
                && cached_fg_agent(t) == Some("codex")
            {
                let options = parse_options(&lines);
                if let Some(k) = yes_choice(&options)
                    .filter(|k| options[*k]["numbered"] == true && options[*k]["selected"] == true)
                {
                    let _ = t.write_untracked_input(b"\r");
                    log_event(
                        &sock,
                        "auto_yes",
                        &json!({"tab": t.uid, "name": t.name, "entered": options[k]["label"]}),
                    );
                }
                t.auto_entered = true;
            }
            if t.auto_pressed.as_ref() == Some(&lines) {
                continue;
            }
            let options = parse_options(&lines);
            let menu = options.iter().any(|o| o["selected"] == true);
            let labels = || {
                options
                    .iter()
                    .map(|o| o["label"].as_str().unwrap_or(""))
                    .collect::<Vec<_>>()
                    .join(" / ")
            };
            match yes_choice(&options).filter(|_| menu) {
                Some(k) if press_choice(t, &options, k).is_ok() => {
                    log_event(
                        &sock,
                        "auto_yes",
                        &json!({"tab": t.uid, "name": t.name, "pressed": options[k]["label"], "options": labels()}),
                    );
                    t.auto_pressed = Some(lines);
                    t.auto_entered = false;
                    t.auto_wait = None;
                    // 時間切れの後で確認が描かれたら、送信待ちの choices も取り消す。
                    if t.state == Some("waiting") {
                        let id = t.id;
                        set_state(&s, &mut st, id, Some("working"));
                    }
                    let ev = json!({"event": "auto_yes", "tab": st.tab_json(i), "label": options[k]["label"], "options": options});
                    st.notify(ev);
                }
                // カーソル付きのメニューだが Yes / No の確認ではない。同じ画面では 1 回だけ残す
                None if menu && t.auto_skipped.as_ref() != Some(&lines) => {
                    log_event(
                        &sock,
                        "auto_yes",
                        &json!({"tab": t.uid, "name": t.name, "skipped": "not a Yes / No prompt", "options": labels()}),
                    );
                    t.auto_skipped = Some(lines);
                }
                _ => {}
            }
        }
        // 描画が続く場合も、答えられなかった確認は入力待ちにする。
        let give_up: Vec<_> = st
            .tabs
            .iter_mut()
            .filter_map(|t| {
                t.auto_wait
                    .take_if(|w| now.duration_since(*w) > Duration::from_secs(3))
                    .map(|_| t.id)
            })
            .collect();
        for id in give_up {
            set_state(&s, &mut st, id, Some("waiting"));
        }
    }
}

/// Stop の失敗が画面に出たら、会話の記録が書き終わるのを待って確認する。ファイルはロックの外で読む。
fn check_failed_stop(s: &Shared, t: &mut Tab, lines: &[String]) {
    let failed = t.state == Some("working") && failed_stop_prompt(lines);
    if failed == t.failed_stop {
        return;
    }
    t.failed_stop = failed;
    if !failed {
        return;
    }
    let (Some(session), Some(updated)) = (t.session.clone(), t.updated_at) else {
        return;
    };
    let id = t.id;
    let s = s.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        let root = crate::hooks::agent_dir("codex").join("sessions");
        let Some(answer) = codex_rollout(&root, &session)
            .and_then(|p| crate::web::codex_completion(p.as_ref(), updated))
        else {
            return;
        };
        let mut st = lock(&s);
        let Some(t) = st.tab(id) else { return };
        if t.state == Some("working")
            && t.session.as_ref() == Some(&session)
            && t.updated_at == Some(updated)
            && failed_stop_prompt(&screen_lines(&t.term))
        {
            t.answer = Some(answer);
            t.answer_seq += 1;
            set_state(&s, &mut st, id, Some("done"));
        }
    });
}

/// codex の「Field n/m」の確認 (Computer Use の許可など) は PermissionRequest のフックが来ないので、画面に出たら waiting にする
/// 自動 Yes で答えられるものは auto_yes_loop に任せる。確認が画面から消えたら working に戻す。
pub(super) fn screen_waits(s: &Shared, st: &mut State) {
    let mut to = Vec::new();
    for t in st.tabs.iter_mut() {
        if cached_fg_agent(t) != Some("codex") {
            continue;
        }
        let lines = screen_lines(&t.term);
        check_failed_stop(s, t, &lines);
        let is_question = lines
            .iter()
            .rev()
            .find(|l| l.trim().starts_with("Field ") || l.trim().starts_with("Question "))
            .is_some_and(|l| l.trim().starts_with("Question "));
        match (t.state, field_prompt(&lines)) {
            // 自動 Yes でも、答えられない確認と、押しても画面が変わらなかった確認は人に回す
            (Some("working" | "waiting"), Some((q, details)))
                if is_question
                    && (t.state == Some("working")
                        || t.screen_wait
                        || t.question["tool"] == "request_user_input") =>
            {
                t.question = json!({"tool":"request_user_input","prompt":q,"details":details});
                t.screen_wait = true;
                if t.state != Some("waiting") {
                    to.push((t.id, "waiting"));
                }
            }
            (Some("working"), Some((q, details)))
                if !wants_yes(t)
                    || yes_choice(&parse_options(&lines)).is_none()
                    || (t.auto_entered && t.auto_pressed.as_ref() == Some(&lines)) =>
            {
                t.question = json!({"prompt": q, "details": details});
                t.screen_wait = true;
                to.push((t.id, "waiting"));
            }
            (Some("waiting"), None) if t.screen_wait => {
                t.question = Value::Null;
                t.screen_wait = false;
                to.push((t.id, "working"));
            }
            // choose などで working に戻った後、古い question を残さない
            (Some("working"), None) if t.screen_wait => {
                t.question = Value::Null;
                t.screen_wait = false;
            }
            _ => {}
        }
    }
    for (id, state) in to {
        set_state(s, st, id, Some(state));
    }
}

/// フックの無いログイン切れ (codex、フックの入っていない claude) を画面で見つけ、auth_required にする。
/// ログイン切れの行が増えたときだけ見る (ログインし直した後も前のエラーは画面に残る)。
/// 起動中と再開の直後は数えるだけにする (再開した会話の履歴に残っている古いエラーで鳴らさない)
pub(super) fn screen_auth(s: &Shared, st: &mut State) {
    let mut to = Vec::new();
    for t in st.tabs.iter_mut() {
        // エージェントの動いていないタブ (シェルでログを表示しただけなど) は見ない
        if t.agent.is_none() && cached_fg_agent(t).is_none() {
            continue;
        }
        let found = auth_lines(&screen_lines(&t.term));
        let grew = found.len() > t.auth_lines;
        t.auth_lines = found.len();
        let settling = t.starting || t.restored.is_some_and(|at| at.elapsed() < RESTORE_GRACE);
        if grew && !settling && t.state != Some("auth_required") {
            t.question = json!({"error": "authentication_failed", "message": found.last()});
            to.push((t.id, "auth_required"));
        } else if found.is_empty() && !settling && t.state == Some("auth_required") {
            // ログインし直して画面が進み、エラーの行が下のほうから消えた
            t.question = Value::Null;
            to.push((t.id, "idle"));
        }
    }
    for (id, state) in to {
        set_state(s, st, id, Some(state));
    }
}

/// エージェントが作業を終える (done / waiting / 終了) まで待つ。
pub(super) fn wait_turn(s: &Shared, id: u32, limit: Duration) -> Result<Value, String> {
    let start = std::time::Instant::now();
    let mut st = lock(s);
    loop {
        {
            let i = st
                .tabs
                .iter()
                .position(|t| t.id == id)
                .ok_or("failed: the tab closed")?;
            let now = status(&st.tabs[i]);
            if now == Some("blocked") {
                return Ok(turn_json(&st, i, false));
            }
            if now != Some("working") && now != Some("starting") {
                let waiting = now == Some("waiting");
                drop(st);
                // フックは選択肢の描画より先に届くので、画面が出揃うのを待ってから読む
                if waiting {
                    std::thread::sleep(Duration::from_millis(500));
                }
                let st = lock(s);
                let i = st
                    .tabs
                    .iter()
                    .position(|t| t.id == id)
                    .ok_or("failed: the tab closed")?;
                return Ok(turn_json(&st, i, false));
            }
            if start.elapsed() > limit {
                let mut v = turn_json(&st, i, true);
                let t = &st.tabs[i];
                if t.agent.as_deref() == Some("codex") && t.session.is_none() {
                    v["hint"] = json!(
                        "no hook has reached mdeck from this Codex session. If get_screen shows a finished reply, the Codex hooks are not installed or not trusted yet (/hooks in Codex); run mdeck doctor"
                    );
                } else if let Some(agent) = cached_fg_agent(t).filter(|_| !t.hooked) {
                    v["hint"] = json!(no_hooks_hint(agent));
                }
                return Ok(v);
            }
        }
        st = wait_change(
            s,
            st,
            Duration::from_secs(1).min(limit.saturating_sub(start.elapsed())),
        );
    }
}

/// エージェントの起動 (フックの SessionStart) を待つ。確認画面で止まれば state: blocked と options を返す
pub(super) fn wait_ready(s: &Shared, id: u32, limit: Duration) -> Result<Value, String> {
    let start = std::time::Instant::now();
    let mut st = lock(s);
    loop {
        settle_codex(s, &mut st, id);
        let i = st
            .tabs
            .iter()
            .position(|t| t.id == id)
            .ok_or("failed: the agent failed to start and the tab closed")?;
        let t = &st.tabs[i];
        if t.agent.is_some() {
            return Ok(turn_json(&st, i, false));
        }
        let blocked =
            start.elapsed() > Duration::from_secs(2) && !screen_options(&t.term).is_empty();
        if blocked {
            return Ok(turn_json(&st, i, false));
        }
        if start.elapsed() > limit {
            let mut v = turn_json(&st, i, true);
            let t = &st.tabs[i];
            if let Some(agent) = cached_fg_agent(t).filter(|_| !t.hooked) {
                v["hint"] = json!(no_hooks_hint(agent));
            } else if st.hooks.iter().any(|(_, h)| {
                matches!(
                    h,
                    hooks::Status::Missing
                        | hooks::Status::Outdated(_)
                        | hooks::Status::Blocked { .. }
                )
            }) {
                v["hint"] = json!(
                    "cannot confirm the agent started; the hooks are missing, outdated or blocked (F12 → Config → Hooks, or mdeck doctor)"
                );
            }
            return Ok(v);
        }
        // 確認画面は「2 秒たっても選択肢が出ている」で見分けるので、変化が無くても 0.3 秒ごとに見直す
        st = wait_change(s, st, Duration::from_millis(300));
    }
}

/// 前の版のフックや更新のコマンドは MDECK_TAB を引用符で囲まずに JSON に入れる ("tab":k3x9q2ab)。
/// 番号のころは正しい JSON だったので、タブの ID になっても読めるよう、tab・caller・except の値の英数字を引用符で囲む
pub(super) fn quote_bare_ids(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + 8);
    let mut rest = line;
    while let Some(k) = ["\"tab\":", "\"caller\":", "\"except\":"]
        .iter()
        .filter_map(|k| rest.find(k).map(|i| (i, k.len())))
        .min()
    {
        let (i, n) = k;
        out.push_str(&rest[..i + n]);
        rest = &rest[i + n..];
        let word: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        if word.starts_with(|c: char| c.is_ascii_alphabetic())
            && !matches!(word.as_str(), "true" | "false" | "null")
        {
            out.push('"');
            out.push_str(&word);
            out.push('"');
            rest = &rest[word.len()..];
        }
    }
    out.push_str(rest);
    out
}
