use super::*;

// ---------- 落ちても戻れるようにタブの情報を保存する ----------

pub(super) fn tabs_path(sock: &str) -> std::path::PathBuf {
    std::path::Path::new(sock).with_file_name("tabs.json")
}

#[cfg(target_os = "linux")]
pub(super) fn proc_cwd(pid: u32) -> Option<String> {
    std::fs::read_link(format!("/proc/{pid}/cwd"))
        .ok()?
        .to_str()
        .map(str::to_string)
        .filter(|p| !p.is_empty())
}

/// Windows では他のプロセスの作業フォルダを読まず、開いたときのフォルダを使う (tab_cwd)
#[cfg(windows)]
pub(super) fn proc_cwd(_: u32) -> Option<String> {
    None
}

#[cfg(target_os = "macos")]
pub(super) fn proc_cwd(pid: u32) -> Option<String> {
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of_val(&info) as i32;
    let n = unsafe {
        libc::proc_pidinfo(
            pid as i32,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            (&raw mut info).cast(),
            size,
        )
    };
    if n != size {
        return None;
    }
    let raw: Vec<u8> = info
        .pvi_cdir
        .vip_path
        .iter()
        .flatten()
        .map(|c| *c as u8)
        .take_while(|c| *c != 0)
        .collect();
    String::from_utf8(raw).ok().filter(|p| !p.is_empty())
}

pub(super) fn tab_cwd(t: &Tab) -> Option<String> {
    t.child
        .process_id()
        .and_then(proc_cwd)
        .or_else(|| t.osc_cwd.clone())
        .or_else(|| cfg!(windows).then(|| t.start_cwd.clone()))
}

pub(super) fn snapshot(st: &State) -> Value {
    let tabs: Vec<Value> = st
        .tabs
        .iter()
        .map(|t| {
            let cwd = tab_cwd(t);
            json!({"id": t.uid, "legacy_id": t.legacy, "name": t.name, "cwd": cwd, "agent": t.agent, "session": t.session, "args": t.args, "args_agent": t.args_agent, "seq": t.answer_seq,
                   "owner": t.owner, "last_used": t.last_used, "updated_at": t.updated_at, "auto_yes": t.auto_yes, "unread": t.unread,
                   "interrupted_choices": t.interrupted_choices || t.state == Some("waiting") || t.auto_wait.is_some(),
                   "model": t.model, "effort": t.effort})
        })
        .collect();
    // 閉じたグループは残さない (起動し直すと全部開く)
    json!({"active": st.active, "sidebar": st.sidebar, "sidebar_hidden": st.hidden, "tabs": tabs})
}

/// 全エージェントの使用量を5分おきに読み直す。
pub(super) fn usage_loop(s: Shared) {
    let home = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let mut claude = [None; 3];
    let mut copilot = None;
    loop {
        // オフの間は何も読まない。オンに戻したら次の回ですぐ読む
        if !lock(&s).alerts.usage {
            claude = [None; 3];
            copilot = None;
            std::thread::sleep(Duration::from_secs(5));
            continue;
        }
        // 取れないときは前の値を出したままにし、理由を events.log に残す
        // 入れていないエージェントのものは読まない (キーチェーンの許可ダイアログを出さない)
        if crate::hooks::agent_dir("claude").is_dir() {
            match crate::usage::claude() {
                Ok(windows) => claude = windows,
                Err(e) => log_event(
                    &lock(&s).sock.clone(),
                    "usage",
                    &json!({"agent": "claude", "error": e}),
                ),
            }
        }
        if home.join(".copilot").is_dir() {
            copilot = crate::usage::copilot(&home).or(copilot);
        }
        let codex_dir = crate::hooks::agent_dir("codex");
        let codex = crate::usage::codex(&codex_dir);
        if codex.is_none() && codex_dir.is_dir() {
            log_event(
                &lock(&s).sock.clone(),
                "usage",
                &json!({"agent": "codex", "error": "no usage (rate_limits) in recent session logs"}),
            );
        }
        {
            let mut st = lock(&s);
            if st.alerts.usage {
                let [week, five_hours, fable] = claude;
                st.usage = [week, five_hours, fable, codex, copilot];
            }
            mark(&s, &mut st);
        }
        // 表示をオフにしたら次の取得を待たずにキャッシュを消す。
        for _ in 0..60 {
            std::thread::sleep(Duration::from_secs(5));
            if !lock(&s).alerts.usage {
                break;
            }
        }
    }
}

pub(super) fn save_loop(s: Shared) {
    let mut last = String::new();
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let (body, path) = {
            let st = lock(&s);
            (snapshot(&st).to_string(), tabs_path(&st.sock))
        };
        if body != last && write_atomic(&path, &body).is_ok() {
            last = body;
        }
    }
}

pub(super) fn write_atomic(path: &std::path::Path, body: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, body).and_then(|_| std::fs::rename(&tmp, path))
}

/// 新しい版のサーバーに入れ替える。タブを保存して閉じ、同じソケットで起動し直す。
/// claude / codex は保存した会話 ID で再開し、画面のクライアントは RESTART_MARK を見てつなぎ直す。
/// 待ち受けソケットの番号。起動し直すときに新しいプロセスへ渡す
#[cfg(unix)]
pub(super) static LISTEN_FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

pub(super) fn restart(s: &Shared, except: Option<String>, exe: Option<std::path::PathBuf>) {
    let Some(_st) = stop_for_restart(s, except, exe.as_deref()) else {
        return;
    };
    let mut cmd = std::process::Command::new(exe.unwrap_or_else(server_exe));
    cmd.arg("server");
    exec_server(cmd)
}

/// タブを保存して止め、ソケットを消して終わる。新しいサーバーは呼んだ側 (`mdeck restart`) が自分のログインセッションで起動する。
/// exec で入れ替えると、終わったログインセッションに取り残されたままになるため。
/// ソケットが無い間は、画面は 20 秒つなぎ直しを試みる。タブの中の MCP やフックは、タブと一緒に止まっている
pub(super) fn hand_off(s: &Shared, except: Option<String>) {
    let Some(st) = stop_for_restart(s, except, None) else {
        return;
    };
    log_event(&st.sock, "hand_off", &json!({}));
    let _ = std::fs::remove_file(&st.sock);
    std::process::exit(0);
}

/// 起動し直す前に、タブの一覧を保存し、画面へ入れ替えの印を送り、タブを止める。保存できなければ None (何もしない)。
/// 返すロックは入れ替わるまで持つ (保存し終わったものを save_loop に上書きさせない)
fn stop_for_restart<'a>(
    s: &'a Shared,
    except: Option<String>,
    exe: Option<&std::path::Path>,
) -> Option<std::sync::MutexGuard<'a, State>> {
    let mut st = lock(s);
    log_event(&st.sock, "restart", &json!({"except": except, "exe": exe}));
    let mut snap = snapshot(&st);
    if let (Some(e), Some(tabs)) = (except, snap["tabs"].as_array_mut()) {
        tabs.retain(|t| t["id"].as_str() != Some(e.as_str()));
    }
    if let Err(e) = write_atomic(&tabs_path(&st.sock), &snap.to_string()) {
        eprintln!("restart: save tabs: {e}");
        return None;
    }
    st.clients
        .retain(|(_, c)| c.send(RESTART_MARK.to_vec()).is_ok());
    std::thread::sleep(Duration::from_millis(300)); // クライアントへ印が届くのを待つ
    for t in &mut st.tabs {
        let _ = t.child.kill();
    }
    // 止めたシェルをできるだけ回収してから入れ替える (exec しても子の親は同じ pid のまま)。間に合わなかったものは新しい版が起動時に回収する (start_reaper)
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    for t in &mut st.tabs {
        while matches!(t.child.try_wait(), Ok(None)) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    Some(st)
}

#[cfg(unix)]
fn exec_server(mut cmd: std::process::Command) -> ! {
    use std::os::unix::process::CommandExt;
    // 待ち受けソケットを開いたまま新しいプロセスへ渡す (exec で閉じないようにする)
    let fd = LISTEN_FD.load(std::sync::atomic::Ordering::Relaxed);
    if fd >= 0 && unsafe { libc::fcntl(fd, libc::F_SETFD, 0) } == 0 {
        cmd.env(LISTEN_FD_ENV, fd.to_string());
    }
    let e = cmd.exec();
    // exec できなければ終わる。次に画面をつないだときに mdeck が起動し直す
    eprintln!("restart: exec: {e}");
    std::process::exit(1);
}

/// Windows には exec もソケットの引き継ぎも無い。新しいサーバーは、このプロセスが終わってソケットが空くまで bind を待つ
#[cfg(windows)]
fn exec_server(mut cmd: std::process::Command) -> ! {
    cmd.env(RESTARTING_ENV, "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Err(e) = crate::sys::spawn_detached(&mut cmd) {
        eprintln!("restart: spawn: {e}");
    }
    std::process::exit(0);
}

/// upgrade で起動した版の実体は消えるので、起動に使ったパス (brew のリンク) か PATH 上の mdeck を使う。
pub(super) fn server_exe() -> std::path::PathBuf {
    std::env::args()
        .next()
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file())
        .or_else(|| {
            std::env::var_os("PATH").and_then(|p| {
                std::env::split_paths(&p)
                    .map(|d| d.join("mdeck"))
                    .find(|f| f.is_file())
            })
        })
        // 画面側で起動したサーバーの PATH には brew のフォルダが無い
        .or_else(|| {
            ["/opt/homebrew/bin/mdeck", "/usr/local/bin/mdeck"]
                .into_iter()
                .map(std::path::PathBuf::from)
                .find(|f| f.is_file())
        })
        .unwrap_or_else(|| "mdeck".into())
}

/// 保存された会話 ID で再開するコマンド。ID はシェルに打ち込むので英数字と - だけを通す。
pub(super) fn resume_command(
    agent: Option<&str>,
    session: Option<&str>,
    args: Option<&str>,
    has_cwd: bool,
) -> Option<String> {
    let sid = session
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))?;
    let base = match agent? {
        "claude" => format!("claude --resume {sid}"),
        // 会話に残る作業ツリーが削除済みだと Stop も起動できない。再開するタブのフォルダを明示する。
        "codex" => {
            let explicit = args
                .unwrap_or_default()
                .split_whitespace()
                .any(|s| s.starts_with("-C") || s == "--cd" || s.starts_with("--cd="));
            let cd = if has_cwd && !explicit { " -C ." } else { "" };
            format!("codex resume {sid}{cd}")
        }
        "copilot" => format!("copilot --resume {sid}"),
        _ => return None,
    };
    Some(match args.filter(|a| !a.trim().is_empty()) {
        Some(a) => format!("{base} {a}"),
        None => base,
    })
}

/// 保存された args がどのエージェント向けか。0.5.41 までの保存には書いていないので、そのタブのエージェント向けとみなす。
/// ただし別のエージェントの権限フラグが入っていれば、それを付けて起動したエージェント向け (codex は --yolo も受ける)
pub(super) fn args_agent(saved: &Value) -> Option<&str> {
    let agent = saved["agent"].as_str();
    saved["args_agent"].as_str().or_else(|| {
        let has = |flag: &str| {
            saved["args"]
                .as_str()
                .is_some_and(|a| a.split_whitespace().any(|w| w == flag))
        };
        YOLO.iter()
            .find(|(a, flag)| {
                Some(*a) != agent && has(flag) && (agent, *flag) != (Some("codex"), "--yolo")
            })
            .map(|(a, _)| *a)
            .or(agent)
    })
}

pub(super) fn restore(s: &Shared) {
    let sock = lock(s).sock.clone();
    let Some(saved) = std::fs::read_to_string(tabs_path(&sock))
        .ok()
        .and_then(|b| serde_json::from_str::<Value>(&b).ok())
    else {
        return;
    };
    for t in saved["tabs"].as_array().into_iter().flatten() {
        // ID が番号のもの (前の版の保存) は、新しい ID を振り、番号は移行の間の別名として残す
        let ident = match (&t["id"], t["legacy_id"].as_u64()) {
            (Value::String(uid), legacy) if !uid.is_empty() => {
                (uid.clone(), legacy.map(|n| n as u32))
            }
            (Value::Number(n), _) => match n.as_u64() {
                Some(n) => (new_uid(&lock(s).tabs), Some(n as u32)),
                None => continue,
            },
            _ => continue,
        };
        let cwd = t["cwd"]
            .as_str()
            .filter(|d| std::path::Path::new(d).is_dir());
        let run = resume_command(
            t["agent"].as_str(),
            t["session"].as_str(),
            t["args"]
                .as_str()
                .filter(|_| args_agent(t) == t["agent"].as_str()),
            cwd.is_some(),
        );
        // 旧版の Claude だけ、再開コマンドが記録を更新する前に調べる。
        let interrupted = t["interrupted_choices"].as_bool().unwrap_or_else(|| {
            run.is_some()
                && t["agent"] == "claude"
                && t["session"].as_str().is_some_and(|sid| {
                    crate::web::claude_question_pending(&crate::hooks::agent_dir("claude"), sid)
                })
        });
        lock(s).next_ident = Some(ident);
        let name = t["name"].as_str().map(str::to_string);
        // 名前が壊れていても他のタブは戻す
        let created = new_tab(s, cwd, run.as_deref(), name, false, None, false).or_else(|_| {
            // 名前で断られたときは ID を使わずに返ってくるので、同じ ID で名前無しで作り直す
            new_tab(s, cwd, run.as_deref(), None, false, None, false)
        });
        lock(s).next_ident = None;
        if let Ok(id) = created
            && let Some(tab) = lock(s).tab(id)
        {
            tab.args = t["args"].as_str().map(str::to_string);
            tab.args_agent = args_agent(t).map(str::to_string);
            tab.answer_seq = t["seq"].as_u64().unwrap_or(0);
            tab.starting = run.is_some();
            // 再開した会話の SessionStart が届く前に起動し直されても再開できるよう、会話は覚えたままにする
            if run.is_some() {
                tab.agent = t["agent"].as_str().map(str::to_string);
                tab.session = t["session"].as_str().map(str::to_string);
                tab.restored = Some(std::time::Instant::now());
                // codex は最初の指示までフックを送らないので、起動し直す前のものを出しておく
                tab.model = t["model"].as_str().map(str::to_string);
                tab.effort = t["effort"].as_str().map(str::to_string);
                // 保存に無ければ (前の版で保存した・まだターンが無かった) codex の会話の記録から読む
                if tab.model.is_none()
                    && tab.agent.as_deref() == Some("codex")
                    && let Some(path) = tab.session.as_deref().and_then(|id| {
                        codex_rollout(&crate::hooks::agent_dir("codex").join("sessions"), id)
                    })
                {
                    (tab.model, tab.effort) = transcript_model("codex", &path);
                }
            }
            tab.owner = t["owner"].as_str().map(str::to_string);
            tab.auto_yes = t["auto_yes"].as_bool().unwrap_or(false);
            tab.interrupted_choices = interrupted;
            tab.unread = t["unread"].as_bool().unwrap_or(false);
            tab.last_used = t["last_used"].as_u64().unwrap_or_else(now_secs);
            tab.updated_at = t["updated_at"].as_f64();
        }
    }
    let mut st = lock(s);
    st.next_id = st.tabs.iter().map(|t| t.id + 1).max().unwrap_or(1);
    st.active =
        (saved["active"].as_u64().unwrap_or(0) as usize).min(st.tabs.len().saturating_sub(1));
    if let Some(w) = saved["sidebar"].as_u64() {
        st.sidebar = (w as u16).max(SIDEBAR_MIN);
    }
    st.hidden = saved["sidebar_hidden"].as_bool().unwrap_or(false);
    // 前の版が残した閉じたグループ (collapsed) は読まない。起動し直すとグループは全部開く
}
