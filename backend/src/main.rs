mod app;
mod hooks;
mod mcp;
#[cfg(target_os = "macos")]
mod notify;
#[cfg(all(unix, not(target_os = "macos")))]
#[path = "notify_linux.rs"]
mod notify;
#[cfg(windows)]
#[path = "notify_windows.rs"]
mod notify;
mod recover;
mod server;
mod sys;
mod usage;

use crate::sys::UnixStream;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ratatui::crossterm::terminal;
use serde_json::{Value, json};

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into()))
}

fn sock_path() -> String {
    if let Ok(s) = std::env::var("MDECK_SOCK") {
        return s;
    }
    let dir = home().join(".mdeck");
    let _ = std::fs::create_dir_all(&dir);
    sys::private_dir(&dir);
    dir.join("mdeck.sock").to_string_lossy().into()
}

fn main() {
    // Windows には HOME が無い。~/.mdeck やエージェントの設定 (~/.claude など) は利用者のフォルダに置く
    #[cfg(windows)]
    if std::env::var_os("HOME").is_none()
        && let Some(p) = std::env::var_os("USERPROFILE")
    {
        // SAFETY: スレッドを作る前
        unsafe { std::env::set_var("HOME", p) };
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str);
    // 表示だけのものは ~/.mdeck を作らない
    let sock = if matches!(
        cmd,
        Some("--version" | "-V" | "--help" | "-h" | "--licenses")
    ) {
        String::new()
    } else {
        sock_path()
    };
    let r = match cmd {
        // 通知を押すと macOS が MornDeck.app (引数無しの mdeck) を起動する。押した通知のタブと端末アプリへ戻して終わる
        None if unsafe { libc::isatty(0) } == 0 => {
            #[cfg(target_os = "macos")]
            notification_clicked(&sock);
            eprintln!("mdeck: no terminal on stdin (run mdeck in a terminal; from scripts use mdeck tabs / mdeck api)");
            Ok(())
        }
        None => attach(&sock),
        Some("server") => server::run(&sock),
        Some("--version" | "-V") => {
            println!("mdeck {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help" | "-h") => {
            print!("{HELP}");
            Ok(())
        }
        Some("--licenses") => {
            // less などが先に閉じても panic しない
            let _ = std::io::stdout().write_all(include_str!("../../THIRD_PARTY_LICENSES").as_bytes());
            Ok(())
        }
        Some("api") => api(&sock, args.get(1).map(String::as_str).unwrap_or("")),
        // サーバーが動いていれば、その版を出して 0 で終わる。動いていなければ 1 (起動はしない)。Windows 側の mdeck.exe が使う
        Some("running") => match running_version(&sock) {
            Some(v) => {
                println!("{v}");
                Ok(())
            }
            None => std::process::exit(1),
        },
        Some("mcp") => match args.get(1).map(String::as_str) {
            Some("install") => mcp_clients(true),
            Some("uninstall") => mcp_clients(false),
            _ => mcp::run(&sock),
        },
        Some("hooks") => match args.get(1).map(String::as_str) {
            // 既定 (プラグイン。だめなら settings.json に入れて理由を出す)
            Some("install") => match args.get(2).map(String::as_str) {
                None | Some("claude") => hooks::install_claude().map(|m| println!("{m}")).map_err(std::io::Error::other),
                Some(a @ ("codex" | "copilot")) => install_hooks(a),
                Some(a) => Err(std::io::Error::other(format!("unknown agent: {a} (claude, codex or copilot)"))),
            },
            Some("plugin") => hooks::choose_settings(false)
                .and_then(|_| hooks::install_plugin())
                .map(|_| println!("installed the claude hooks as a plugin. Running claude sessions report again after a restart (mdeck restart restarts every tab) or /reload-plugins"))
                .map_err(std::io::Error::other),
            // settings.json に入れてからプラグインを外す (どちらも無い状態にしない。重なる間は二重に数えない)
            Some("settings") if !hooks::agent_dir("claude").is_dir() => Err(std::io::Error::other(format!("claude is not installed (no {})", hooks::agent_dir("claude").display()))),
            Some("settings") => hooks::choose_settings(true)
                .and_then(|_| hooks::install("claude"))
                .and_then(|_| hooks::uninstall_plugin())
                .map(|_| println!("installed the claude hooks in settings.json and removed the plugin. `mdeck hooks plugin` switches back"))
                .map_err(std::io::Error::other),
            _ => usage(),
        },
        // サーバーが通知を出すときに、open で起動し直した MornDeck.app として呼ばれる (利用者は使わない)
        Some("notify") => {
            let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
            match notify::post_here(arg(1), arg(2), arg(3)) {
                Ok(()) => println!("ok"),
                Err(e) => println!("{e}"),
            }
            Ok(())
        }
        Some("guide") => {
            let _ = std::io::stdout().write_all(include_str!("../../docs/agent-guide.md").as_bytes());
            Ok(())
        }
        Some("tabs") => tabs(&sock),
        Some("app") => app::main(&sock, &args[1..]),
        Some("send") => {
            // --force は、作業中・質問で止まっているタブ・自分のタブにも送る
            let force = args.get(1).is_some_and(|a| a == "--force");
            let rest = &args[if force { 2 } else { 1 }..];
            match rest {
                [tab, text @ ..] if !text.is_empty() => api_value(
                    &sock,
                    json!({"cmd": "send", "tab": tab, "text": text.join(" "), "force": force, "timeout_ms": 1_800_000}),
                ),
                _ => usage(),
            }
        }
        Some("wait") => match args.get(1) {
            Some(tab) => {
                let secs = args
                    .get(2)
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(1800);
                api_value(
                    &sock,
                    json!({"cmd": "get_answer", "tab": tab, "timeout_ms": secs.saturating_mul(1000)}),
                )
            }
            None => usage(),
        },
        Some("kill") => kill(&sock),
        Some("restart") => restart(&sock),
        Some("recover") => match args.get(1).map(String::as_str) {
            None => recover::run(&sock),
            Some("install") => recover::install(&sock),
            Some("uninstall") => recover::uninstall().map(|had| {
                println!("{}", if had { "removed the login agent" } else { "the login agent is not installed" })
            }),
            _ => usage(),
        },
        Some("doctor") => {
            doctor(&sock);
            Ok(())
        }
        Some("uninstall") => {
            let mut failed = false;
            for (agent, r) in hooks::uninstall() {
                match r {
                    Ok(true) => println!("removed hooks: {agent}"),
                    Ok(false) => {}
                    Err(e) => {
                        eprintln!("mdeck: cannot remove the {agent} hooks: {e}");
                        failed = true;
                    }
                }
            }
            app::gateway::forget(&sock);
            let r = kill(&sock);
            match recover::uninstall() {
                Ok(true) => println!("removed the login agent (mdeck recover)"),
                Ok(false) => {}
                Err(e) => {
                    eprintln!("mdeck: cannot remove the login agent: {e}");
                    failed = true;
                }
            }
            if let Err(e) = hooks::uninstall_plugin() {
                eprintln!("mdeck: cannot remove the claude plugin: {e}");
                failed = true;
            }
            // 外の CLI を呼ぶので最後に (固まっても、フックの解除とサーバーの停止は済んでいる)
            let _ = mcp_clients(false);
            if failed {
                std::process::exit(1);
            }
            r
        }
        Some("hook") => {
            hooks::run(args.get(1).map(String::as_str).unwrap_or("agent"));
            Ok(())
        }
        // Linux のフックから呼ばれる (利用者は使わない)
        Some("hook-send") => {
            hooks::send_hook(&args[1..]);
            Ok(())
        }
        Some(_) => usage(),
    };
    if let Err(e) = r {
        eprintln!("mdeck: {e}");
        std::process::exit(1);
    }
}

const HELP: &str = "\
usage: mdeck [command]

  (none)        open the screen (starts the server if needed)
  api '<json>'  call the API, e.g. mdeck api '{\"cmd\":\"list_tabs\"}'
  tabs          list the tabs
  send [--force] <tab> <text>   send text to the agent in a tab and wait for its reply (prints JSON)
  wait <tab> [secs]   wait until the agent in a tab replies or asks (default 1800 s)
  mcp           run as a stdio MCP server
  hooks install install the claude hooks: as a Claude Code plugin, or in settings.json if the plugin cannot be installed
  hooks install codex|copilot   install the hooks of that agent (the same as Enter on its row under Hooks in the settings)
  hooks plugin  install the claude hooks as a Claude Code plugin (the default)
  hooks settings      use settings.json for the claude hooks instead of the plugin
  mcp install   register the MCP server with claude, codex and copilot (mcp uninstall removes it)
  guide         print the guide for AI agents that control mdeck
  app           show the url for MornDeckApp; app on / app off put it on your tailnet (see mdeck app --help)
  kill          stop the server and every tab
  restart       restart the server on the installed version (tabs resume their agents).
                If the server or the codex daemon was left in an ended login session (macOS, after logging in again), this moves them to the current one
  recover       if the server or the codex daemon was left in an ended login session, wait until no tab is busy, then move them (as restart does)
  recover install     run `mdeck recover` at each login (macOS LaunchAgent; recover uninstall removes it)
  doctor        show versions, hook status and whether hooks reach the server
  uninstall     remove the hooks from claude / codex / copilot and stop the server
  --licenses    print third-party licenses
  --version, -V
  --help, -h

https://github.com/TsukumiStudio/MornDeck
";

/// 動いているサーバーを止める (起動はしない)。タブは保存され、次に mdeck を開くと戻る
fn kill(sock: &str) -> std::io::Result<()> {
    let Ok(mut c) = UnixStream::connect(sock) else {
        println!("the server is not running");
        return Ok(());
    };
    writeln!(c, "{}", json!({"cmd": "shutdown"}))?;
    let mut line = String::new();
    BufReader::new(c).read_line(&mut line)?;
    // 0.3.3 までのサーバーは shutdown を知らない
    if serde_json::from_str::<Value>(&line).is_ok_and(|r| r["ok"] != true) {
        return Err(std::io::Error::other(
            "the running server is too old to stop; run `mdeck restart` first",
        ));
    }
    // タブを全部止めてからソケットを消すので、消えるまで待つ
    for _ in 0..600 {
        if !std::path::Path::new(sock).exists() {
            println!("stopped the server");
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(std::io::Error::other("the server did not stop"))
}

fn usage() -> std::io::Result<()> {
    eprint!("{HELP}");
    std::process::exit(2);
}

/// 呼んだ側のタブを付ける。サーバーは、自分のタブへの send や close_tab を force 無しでは断る
pub fn with_caller(mut req: Value) -> Value {
    if req.is_object()
        && req["caller"].is_null()
        && let Some(tab) = std::env::var("MDECK_TAB")
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
    {
        req["caller"] = json!(tab);
    }
    req
}

fn tabs(sock: &str) -> std::io::Result<()> {
    let r = request(sock, &with_caller(json!({"cmd": "list_tabs"})))?;
    // タブは名前で見分ける。ID (API で使う) は後ろに置く
    println!(
        "{:<20} {:<8} {:<13} {:<14} {:<9} cwd",
        "name", "agent", "state", "owner", "id"
    );
    for t in r["tabs"].as_array().into_iter().flatten() {
        let s = |k: &str| t[k].as_str().unwrap_or("-").to_string();
        let me = if t["self"] == true {
            "  <- this tab"
        } else {
            ""
        };
        println!(
            "{:<20} {:<8} {:<13} {:<14} {:<9} {}{me}",
            s("name"),
            s("agent"),
            s("state"),
            s("owner"),
            s("id"),
            s("cwd")
        );
    }
    Ok(())
}

/// 入っているエージェントの CLI に、MCP サーバーとして mdeck を登録する (外す)。各 CLI の `mcp add` / `mcp remove` を呼ぶ
fn mcp_clients(install: bool) -> std::io::Result<()> {
    // brew のリンクを登録する (Caskroom の実体のパスは更新で消える)
    let exe = ["/opt/homebrew/bin/mdeck", "/usr/local/bin/mdeck"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
        .or_else(|| std::env::current_exe().ok())
        .unwrap_or_else(|| "mdeck".into());
    let exe = exe.to_string_lossy();
    for agent in ["claude", "codex", "copilot"] {
        let mut args: Vec<&str> = vec!["mcp", if install { "add" } else { "remove" }];
        if agent == "claude" {
            args.extend(["-s", "user"]);
        }
        args.push("mdeck");
        if install {
            args.extend(["--", &exe, "mcp"]);
        }
        match Command::new(agent)
            .args(&args)
            .stdin(Stdio::null())
            .output()
        {
            Err(_) => println!("{agent}: not found, skipped"),
            Ok(o) if o.status.success() => println!(
                "{agent}: {}",
                if install { "registered" } else { "removed" }
            ),
            Ok(o) => {
                let out = format!(
                    "{}{}",
                    String::from_utf8_lossy(&o.stderr),
                    String::from_utf8_lossy(&o.stdout)
                );
                println!(
                    "{agent}: {}",
                    out.lines()
                        .find(|l| !l.trim().is_empty())
                        .unwrap_or("failed")
                        .trim()
                );
            }
        }
    }
    Ok(())
}

/// 状態が出ないときに見るもの: 版、サーバー、フックの導入状況、フックが届いているか。サーバーは起動しない
fn doctor(sock: &str) {
    let me = env!("CARGO_PKG_VERSION");
    println!(
        "mdeck      {me} ({})",
        std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    );
    println!("socket     {sock}");
    for key in ["CLAUDE_CONFIG_DIR", "CODEX_HOME", "MDECK_TAB"] {
        if let Ok(v) = std::env::var(key) {
            println!("env        {key}={v}");
        }
    }
    let server = UnixStream::connect(sock)
        .ok()
        .and_then(|_| request(sock, &json!({"cmd": "version"})).ok());
    let hooks = |list: Vec<(String, String, String)>| {
        for (agent, status, file) in list {
            println!("hooks      {agent:<8}{status}  ({file})");
        }
    };
    let mine = || {
        hooks::status()
            .into_iter()
            .zip(hooks::files())
            .map(|((a, s), (_, f))| (a.to_string(), s.label(a), f.display().to_string()))
            .collect()
    };
    #[cfg(target_os = "macos")]
    println!(
        "recover    {}",
        if recover::plist_path().is_file() {
            format!(
                "login agent installed ({})",
                recover::plist_path().display()
            )
        } else {
            "login agent not installed (`mdeck recover install` moves the server to the new login session after logging in again)".into()
        }
    );
    match server {
        None => {
            println!("server     not running (run `mdeck` to start it)");
            hooks(mine());
        }
        // 0.4.1 までのサーバーは version を知らない
        Some(v) if v["ok"] != true => {
            println!(
                "server     running, older than 0.4.2. Run `mdeck restart` to switch it to {me}"
            );
            hooks(mine());
        }
        Some(v) => {
            let ver = v["version"].as_str().unwrap_or("?");
            let stale = if ver == me {
                String::new()
            } else {
                format!("  <- differs from mdeck {me}: run `mdeck restart`")
            };
            println!(
                "server     {ver}, pid {}, {} tabs{stale}",
                v["pid"], v["tabs"]
            );
            let (codex, roots) = sys::stale_codex_daemons();
            if !codex.is_empty() {
                println!(
                    "codex      the codex daemon ({}) was left in a login session that has ended: commands and apps that codex tabs start cannot look up names or reach the GUI",
                    sys::describe_daemons(&codex, roots)
                );
                println!(
                    "           run `mdeck restart` in this login session: it stops the tabs, then that daemon, and starts them again (conversations resume)"
                );
            }
            if v["session_lost"] == true {
                println!(
                    "session    LOST: the server was left in a login session that has ended. Its tabs cannot look up names (DNS) or reach the GUI or the keychain"
                );
                println!(
                    "           run `mdeck restart` in a terminal of the current login session (on the Mac's screen, or over ssh). `mdeck recover install` does it at each login"
                );
            }
            // フックの場所はサーバーの環境変数で決まるので、サーバーの見ているものを出す
            hooks(
                v["hooks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|h| {
                        (
                            h["agent"].as_str().unwrap_or("").to_string(),
                            h["status"].as_str().unwrap_or("").to_string(),
                            h["file"].as_str().unwrap_or("").to_string(),
                        )
                    })
                    .collect(),
            );
            let (n, at) = (
                v["hooks_received"].as_u64().unwrap_or(0),
                v["last_hook_at"].as_u64().unwrap_or(0),
            );
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            match n {
                0 => println!("received   {}", no_hook_advice()),
                _ => println!(
                    "received   {n} hooks, the last one {}s ago",
                    now.saturating_sub(at)
                ),
            }
            // フックが一度も届いていないのに、エージェントが動いているタブ
            for t in v["silent_tabs"].as_array().into_iter().flatten() {
                println!(
                    "no hooks   tab {} {} ({}): the agent runs but no hook has arrived from this tab",
                    t["name"].as_str().unwrap_or("-"),
                    t["id"]
                        .as_str()
                        .map(|id| format!("[{id}]"))
                        .unwrap_or_default(),
                    t["agent"].as_str().unwrap_or("?")
                );
            }
            // エージェントごとの内訳 (0.4.2 以降のサーバー)。ignored は、どのタブのものでもなかった codex のフック
            for (agent, r) in v["received"].as_object().into_iter().flatten() {
                println!(
                    "received   {agent:<8}{} matched to a tab, {} ignored",
                    r["n"], r["ignored"]
                );
            }
        }
    }
    // プラグインを入れられなかった理由 (起動時の移し替えや Enter で失敗したもの)
    if let Some(e) =
        hooks::plugin_failure().filter(|_| !hooks::plugin_installed() && !hooks::prefers_settings())
    {
        println!(
            "plugin     claude hooks stay in settings.json: {e}. Retry: mdeck hooks install. Keep settings.json: mdeck hooks settings"
        );
    }
    // 組織の管理設定で claude のフックが止められていないか (サーバーを通さずに、このシェルから見る)
    if let Some(p) = hooks::claude_policy() {
        let fix = match (p.plugin_helps, hooks::plugin_installed()) {
            (true, true) => "settings.json hooks are skipped; the hooks are installed as a plugin",
            (true, false) => {
                "settings.json hooks are skipped; run `mdeck hooks plugin`, then restart claude"
            }
            _ => "Claude Code runs no hooks; MornDeck cannot show claude state",
        };
        println!("policy     {}: {fix}", p.what);
    }
}

/// フックが 1 件も届いていないときの案内。フックの入り方と組織の設定に合わせる
fn no_hook_advice() -> String {
    let claude = hooks::status()
        .into_iter()
        .find(|(a, _)| *a == "claude")
        .map(|(_, s)| s);
    match claude {
        Some(hooks::Status::Blocked { plugin_helps: true }) => "no hook has arrived: an organization policy makes Claude Code skip hooks in settings.json. Run `mdeck hooks plugin`, then restart claude".into(),
        Some(hooks::Status::Blocked { plugin_helps: false }) => "no hook has arrived: an organization policy stops all Claude Code hooks, so mdeck cannot show claude state".into(),
        Some(hooks::Status::Missing | hooks::Status::Outdated(_)) => "no hook has arrived: install the hooks (`mdeck hooks install`, or F12, c, Hooks, Enter), then restart claude".into(),
        _ => "no hook has arrived yet. Hooks load when an agent starts: start or restart claude in a tab (`mdeck restart` restarts every tab)".into(),
    }
}

/// サーバーを今入っている版で起動し直す (brew upgrade の後など)。タブは保存され、エージェントの会話は再開される。
/// 0.3.x のサーバーにも効く。古いサーバーが新しい版を見つけられずに終わったときは、ここで起動する
fn restart(sock: &str) -> std::io::Result<()> {
    if UnixStream::connect(sock).is_err() {
        println!("the server is not running");
        return Ok(());
    }
    // 終わったログインセッションに取り残されたサーバーは、exec で入れ替えても取り残されたまま。
    // 呼んだ側が今のログインセッションにいれば、こちらで新しいサーバーを起動する
    // codex の常駐デーモンが取り残されているときも、タブを止めてからデーモンを止め、ここで新しいサーバーを起動する
    if let Some(v) = ask(sock, &json!({"cmd": "version"})) {
        let here = !sys::session_lost();
        if here && (v["session_lost"] == true || !sys::stale_codex_daemons().0.is_empty()) {
            let n = hand_off(sock, &v)?;
            println!("restarted the server in this login session ({n} tabs)");
            return Ok(());
        }
        if v["session_lost"] == true {
            eprintln!("{SESSION_LOST_HELP}");
        }
    }
    let r = request(sock, &json!({"cmd": "restart"}))?;
    if r["ok"] != true {
        return Err(std::io::Error::other(r["error"].to_string()));
    }
    wait_back(sock).map(|n| println!("restarted the server ({n} tabs)"))
}

const SESSION_LOST_HELP: &str = "mdeck: the server was left in a login session that has ended (after logging in again), so its tabs cannot look up names or reach the GUI or the keychain. This shell is in that session too. Run `mdeck restart` in a terminal of the current login session (on the Mac's screen, or over ssh) to move it, or install `mdeck recover install` to do it at each login";

/// 終わったログインセッションのサーバーを止めさせ (タブは保存して止める)、このプロセスのログインセッションで新しいサーバーを起動する。
/// v は止めるサーバーの version の答え。戻ったタブの数を返す
pub fn hand_off(sock: &str, v: &Value) -> std::io::Result<usize> {
    // 設定フォルダの場所は前のサーバーのものを引き継ぐ (この端末やログインの環境に無くても)
    for key in ["CLAUDE_CONFIG_DIR", "CODEX_HOME"] {
        if let Some(val) = v["env"][key].as_str()
            && std::env::var(key).map_or(true, |x| x.is_empty())
        {
            // SAFETY: このプロセスはまだスレッドを作っていない
            unsafe { std::env::set_var(key, val) };
        }
    }
    let r = ask(sock, &json!({"cmd": "restart", "handoff": true}))
        .ok_or_else(|| std::io::Error::other("the server did not answer"))?;
    if r["ok"] != true {
        return Err(std::io::Error::other(r["error"].to_string()));
    }
    // 前のサーバーが終わってから起動する (ソケットはそのサーバーが消す)
    if let Some(pid) = v["pid"].as_i64() {
        for _ in 0..300 {
            #[cfg(unix)]
            if unsafe { libc::kill(pid as libc::pid_t, 0) } != 0 {
                break;
            }
            #[cfg(not(unix))]
            let _ = pid;
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    // タブ (codex のタブも) が止まってから、終わったログインセッションの codex の常駐デーモンを止める。
    // 戻った codex のタブは、新しいデーモンをこのセッションで起動する
    let (stale, roots) = sys::stale_codex_daemons();
    if !stale.is_empty() {
        sys::stop_processes(&stale);
        println!(
            "stopped the codex daemon left in the ended login session ({})",
            sys::describe_daemons(&stale, roots)
        );
    }
    drop(connect(sock)?);
    wait_back(sock)
}

/// サーバーが戻ってタブの一覧に答えるまで待つ。タブの数を返す
fn wait_back(sock: &str) -> std::io::Result<usize> {
    for _ in 0..120 {
        std::thread::sleep(Duration::from_millis(500));
        // 入れ替わる前のサーバーにつながると、返事の前に切れる
        if let Ok(r) = request(sock, &json!({"cmd": "list_tabs"}))
            && let Some(tabs) = r["tabs"].as_array()
        {
            return Ok(tabs.len());
        }
    }
    Err(std::io::Error::other("the server did not come back"))
}

fn connect(sock: &str) -> std::io::Result<UnixStream> {
    if let Ok(c) = UnixStream::connect(sock) {
        return Ok(c);
    }
    if start_in_gui_session(sock) {
        // 初回の起動は macOS の検査で時間がかかることがあるので長めに待つ
        for _ in 0..200 {
            std::thread::sleep(Duration::from_millis(50));
            if let Ok(c) = UnixStream::connect(sock) {
                return Ok(c);
            }
        }
    }
    let log = std::fs::File::create(std::path::Path::new(sock).with_extension("log"))?;
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg("server")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log);
    sys::spawn_detached(&mut cmd)?;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(50));
        if let Ok(c) = UnixStream::connect(sock) {
            return Ok(c);
        }
    }
    UnixStream::connect(sock)
}

/// ssh から起動したときは、サーバーを Mac の画面側 (ログイン中のセッション) に立てる。
/// ssh のセッションのプロセスはキーチェーンを読めず、claude / copilot の使用量が取れないため。
/// MornDeck.app を open で起動する (LSUIElement なので窓も Dock のアイコンも出ない)。
/// .app の中で動いていない (手元のビルド) か、画面側にログインしていなくて open に失敗したら false
#[cfg(not(target_os = "macos"))]
fn start_in_gui_session(_: &str) -> bool {
    false
}

#[cfg(target_os = "macos")]
fn start_in_gui_session(sock: &str) -> bool {
    if std::env::var_os("SSH_CONNECTION").is_none() {
        return false;
    }
    let Ok(exe) = std::env::current_exe().and_then(|e| e.canonicalize()) else {
        return false;
    };
    // .../MornDeck.app/Contents/MacOS/mdeck
    let Some(app) = exe
        .ancestors()
        .nth(3)
        .filter(|a| a.extension().is_some_and(|e| e == "app"))
    else {
        return false;
    };
    let mut open = Command::new("/usr/bin/open");
    open.args(["-n", "-g", "-a"])
        .arg(app)
        .args(["--env", &format!("MDECK_SOCK={sock}")]);
    // open は環境を引き継がないので、設定フォルダの場所はここで渡す
    for key in ["CLAUDE_CONFIG_DIR", "CODEX_HOME"] {
        if let Some(v) = std::env::var(key).ok().filter(|v| !v.is_empty()) {
            open.args(["--env", &format!("{key}={v}")]);
        }
    }
    open.args(["--args", "server"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

static WINCH: AtomicBool = AtomicBool::new(false);
#[cfg(unix)]
extern "C" fn on_winch(_: libc::c_int) {
    WINCH.store(true, Ordering::Relaxed);
}

fn attach(sock: &str) -> std::io::Result<()> {
    let mut conn = connect(sock)?;
    send_attach(&mut conn)?;
    terminal::enable_raw_mode()?;
    let mut out = std::io::stdout();
    out.write_all(b"\x1b[?1049h\x1b[?1003h\x1b[?1006h")?;
    out.flush()?;

    // 入力と端末サイズは、つなぎ直した後も今の接続へ送る
    let writer = Arc::new(Mutex::new(conn.try_clone()?));
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGWINCH, on_winch as *const () as libc::sighandler_t)
    };
    #[cfg(windows)]
    sys::vt_input();
    let wc = writer.clone();
    std::thread::spawn(move || {
        // Windows には SIGWINCH が無いので、大きさが変わったかを見比べる
        let mut last = terminal::size().ok();
        loop {
            std::thread::sleep(Duration::from_millis(50));
            let size = terminal::size().ok();
            let changed = if cfg!(windows) {
                std::mem::replace(&mut last, size) != size
            } else {
                WINCH.swap(false, Ordering::Relaxed)
            };
            if changed && let Some((c, r)) = size {
                let mut m = vec![server::IN_RESIZE];
                m.extend(c.to_be_bytes());
                m.extend(r.to_be_bytes());
                let _ = lock(&wc).write_all(&m);
            }
        }
    });
    let wi = writer.clone();
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin();
        let mut buf = [0u8; 8192];
        while let Ok(n) = stdin.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut m = vec![server::IN_INPUT];
            m.extend((n as u32).to_be_bytes());
            m.extend(&buf[..n]);
            let _ = lock(&wi).write_all(&m);
        }
    });

    let mut buf = vec![0u8; 65536];
    loop {
        let mut restarting = false;
        while let Ok(n) = conn.read(&mut buf) {
            if n == 0 || out.write_all(&buf[..n]).and_then(|_| out.flush()).is_err() {
                break;
            }
            restarting |= contains(&buf[..n], server::RESTART_MARK);
        }
        // 離脱やサーバーの終了ではなく、サーバーの入れ替えならつなぎ直す
        let Some(mut c) = restarting.then(|| reconnect(sock)).flatten() else {
            break;
        };
        if send_attach(&mut c).is_err() {
            break;
        }
        *lock(&writer) = c.try_clone()?;
        conn = c;
    }
    let _ =
        out.write_all(b"\x1b[?1003l\x1b[?1002l\x1b[?1006l\x1b[?2004l\x1b[?1l\x1b[?25h\x1b[?1049l");
    let _ = out.flush();
    let _ = terminal::disable_raw_mode();
    std::process::exit(0);
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn send_attach(conn: &mut UnixStream) -> std::io::Result<()> {
    let (cols, rows) = terminal::size()?;
    writeln!(
        conn,
        "{}",
        json!({"cmd": "attach", "cols": cols, "rows": rows, "terminal": terminal_app()})
    )
}

/// この画面を出している端末アプリの bundle id (macOS)。通知を押したときに前に出す。
/// SSH 越しの画面は、サーバーの Mac の端末ではないので None
fn terminal_app() -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    terminal_app_from(|k| std::env::var(k).ok())
}

fn terminal_app_from(env: impl Fn(&str) -> Option<String>) -> Option<String> {
    if env("SSH_CONNECTION").is_some() || env("SSH_TTY").is_some() {
        return None;
    }
    // LaunchServices から起動したアプリは、子のプロセスにも自分の bundle id を渡す (MornDeck のタブの中から開いたときは MornDeck のもの)
    if let Some(id) = env("__CFBundleIdentifier").filter(|id| !id.is_empty() && id != APP_ID) {
        return Some(id);
    }
    let id = match env("TERM_PROGRAM").unwrap_or_default().as_str() {
        "Apple_Terminal" => "com.apple.Terminal",
        "iTerm.app" => "com.googlecode.iterm2",
        "ghostty" => "com.mitchellh.ghostty",
        "WezTerm" => "com.github.wez.wezterm",
        "vscode" => "com.microsoft.VSCode",
        "WarpTerminal" => "dev.warp.Warp-Stable",
        // この Mac の端末だが、どのアプリか分からない。押したらタブだけ切り替える
        _ => LOCAL,
    };
    Some(id.into())
}

/// この Mac の端末だがアプリが分からないとき
const LOCAL: &str = "local";

/// MornDeck.app の bundle id (build.sh)
const APP_ID: &str = "studio.tsukumi.MornDeck";

/// 通知の識別子 (mdeck|タブの番号|端末アプリ|…) を (タブ, 端末アプリ) に読む
#[cfg(any(target_os = "macos", test))]
fn parse_click(id: &str) -> Option<(Option<String>, Option<String>)> {
    let mut p = id.trim().split('|');
    if p.next()? != "mdeck" {
        return None;
    }
    // タブの ID (前の版が出した通知なら番号)
    let tab = p
        .next()
        .filter(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(str::to_string);
    let app = p
        .next()
        .filter(|a| {
            !a.is_empty()
                && a.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        })
        .map(str::to_string);
    Some((tab, app))
}

/// 押された通知のタブを画面に出し、その画面の端末アプリを前に出す。押した知らせが届かなければ、最後に出した通知を使う。
/// 画面が SSH 越し (端末アプリが無い) なら何もしない。サーバーが動いていなければ起動しない
#[cfg(target_os = "macos")]
fn notification_clicked(sock: &str) {
    // スクリプトなどから端末無しで呼ばれた mdeck では何もしない (MornDeck.app として起動されたときだけ)
    if !notify::bundled() {
        return;
    }
    let id = notify::clicked(Duration::from_secs(3)).or_else(|| {
        std::fs::read_to_string(std::path::Path::new(sock).with_file_name("last-alert")).ok()
    });
    let Some((tab, Some(app))) = id.as_deref().and_then(parse_click) else {
        return;
    };
    if let Some(tab) = tab
        && UnixStream::connect(sock).is_ok()
    {
        let _ = request(sock, &json!({"cmd": "show_tab", "tab": tab}));
    }
    if app != LOCAL {
        let _ = Command::new("/usr/bin/open").args(["-b", &app]).status();
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// 入れ替え中のサーバーが同じソケットで起動するのを待つ。自分で起動すると 2 つが同じソケットを取り合うので、
/// しばらくは待つだけにし、それでも出てこなければ起動する。
fn reconnect(sock: &str) -> Option<UnixStream> {
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(100));
        if let Ok(c) = UnixStream::connect(sock) {
            return Some(c);
        }
    }
    connect(sock).ok()
}

fn api_value(sock: &str, req: Value) -> std::io::Result<()> {
    api(sock, &req.to_string())
}

fn api(sock: &str, req: &str) -> std::io::Result<()> {
    let v: Value = match serde_json::from_str(req) {
        Ok(v) => v,
        Err(e) => {
            println!(
                "{}",
                json!({"ok": false, "error": {"code": "invalid", "message": format!("not valid JSON: {e}")}})
            );
            std::process::exit(1);
        }
    };
    let v = with_caller(v);
    let mut c = connect(sock)?;
    writeln!(c, "{v}")?;
    // 終了コードで成否が分かるよう、ok が true でなければ 1 で終わる (subscribe は流れ続ける)
    let mut ok = true;
    for l in BufReader::new(c).lines() {
        let l = l?;
        ok &= serde_json::from_str::<Value>(&l).is_ok_and(|r| r["ok"] != false);
        println!("{l}");
    }
    if !ok {
        std::process::exit(1);
    }
    Ok(())
}

/// fork した子は CLOEXEC が付く前のソケットを引き継ぐことがあるので、ソケットを作るテストと子を起動するテストを並べない。
/// 通知の識別子から、押したときに戻るタブと端末アプリを読む。SSH 越しの画面では端末アプリを持たない
#[cfg(test)]
#[test]
fn notification_clicks_know_the_tab_and_terminal() {
    assert_eq!(
        parse_click("mdeck|k3x9q2ab|com.googlecode.iterm2|345-0"),
        Some((
            Some("k3x9q2ab".into()),
            Some("com.googlecode.iterm2".into())
        ))
    );
    assert_eq!(
        parse_click("mdeck|12||"),
        Some((Some("12".into()), None)),
        "前の版の番号"
    );
    assert_eq!(
        parse_click("mdeck||x y|"),
        Some((None, None)),
        "使えない文字"
    );
    assert_eq!(parse_click("other|1|a|"), None);
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |k: &str| {
            pairs
                .iter()
                .find(|(a, _)| *a == k)
                .map(|(_, v)| v.to_string())
        }
    };
    assert_eq!(
        terminal_app_from(env(&[("__CFBundleIdentifier", "com.mitchellh.ghostty")])).as_deref(),
        Some("com.mitchellh.ghostty")
    );
    assert_eq!(
        terminal_app_from(env(&[
            ("__CFBundleIdentifier", APP_ID),
            ("TERM_PROGRAM", "Apple_Terminal")
        ]))
        .as_deref(),
        Some("com.apple.Terminal"),
        "MornDeck のタブの中から開いた画面"
    );
    assert_eq!(
        terminal_app_from(env(&[
            ("__CFBundleIdentifier", "com.apple.Terminal"),
            ("SSH_CONNECTION", "10.0.0.2 5 10.0.0.1 22")
        ])),
        None,
        "SSH 越し"
    );
    assert_eq!(
        terminal_app_from(env(&[("TERM_PROGRAM", "tmux")])).as_deref(),
        Some(LOCAL),
        "この Mac の、分からない端末"
    );
}

#[cfg(test)]
pub static FORK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// codex と copilot のフックを入れ、入ったかを確かめる (エージェントが無ければ何も書かない)
fn install_hooks(agent: &str) -> std::io::Result<()> {
    hooks::install(agent).map_err(std::io::Error::other)?;
    match hooks::status().into_iter().find(|(a, _)| *a == agent) {
        Some((_, hooks::Status::Current)) => {
            println!(
                "installed the {agent} hooks. Running {agent} sessions load them after a restart (mdeck restart restarts every tab)"
            );
            Ok(())
        }
        Some((_, hooks::Status::NoAgent)) => {
            Err(std::io::Error::other(format!("{agent} is not installed")))
        }
        _ => Err(std::io::Error::other(format!(
            "the {agent} hooks did not install; see mdeck doctor"
        ))),
    }
}

/// つながらなければ None (connect と違ってサーバーを起動しない)
/// 動いているサーバーに聞く。動いていなければ None (起動しない)
pub fn ask(sock: &str, req: &Value) -> Option<Value> {
    let mut c = UnixStream::connect(sock).ok()?;
    let _ = c.set_read_timeout(Some(Duration::from_secs(10)));
    writeln!(c, "{req}").ok()?;
    let mut line = String::new();
    BufReader::new(c).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

fn running_version(sock: &str) -> Option<String> {
    let mut c = UnixStream::connect(sock).ok()?;
    let _ = c.set_read_timeout(Some(Duration::from_secs(5)));
    writeln!(c, "{}", json!({"cmd": "version"})).ok()?;
    let mut line = String::new();
    BufReader::new(c).read_line(&mut line).ok()?;
    let v: Value = serde_json::from_str(&line).ok()?;
    // 0.4.1 までのサーバーは version を知らない
    Some(v["version"].as_str().unwrap_or("?").to_string())
}

pub fn request(sock: &str, req: &Value) -> std::io::Result<Value> {
    let mut c = connect(sock)?;
    writeln!(c, "{req}")?;
    let mut line = String::new();
    BufReader::new(c).read_line(&mut line)?;
    serde_json::from_str(&line).map_err(std::io::Error::other)
}

/// 利用者を引けないときの `id -un` は番号を出す (終わったログインセッション)
#[test]
fn user_lookup_failure_means_the_session_is_lost() {
    assert!(sys::name_is_uid(b"501\n"));
    assert!(!sys::name_is_uid(b"user\n"));
    assert!(!sys::name_is_uid(b"user1\n"));
    assert!(!sys::name_is_uid(b""));
}

/// ログインのたびに mdeck recover を動かす LaunchAgent。plutil が読めて、版ごとのフォルダでなく PATH の mdeck を使い、
/// recover が終わってもサーバーを止めさせない (AbandonProcessGroup)
#[cfg(target_os = "macos")]
#[test]
fn recover_login_agent_is_a_valid_plist() {
    let dir = std::env::temp_dir().join(format!("mdeck-plist-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for sock in [None, Some("/tmp/a&b/t.sock")] {
        let p = dir.join("a.plist");
        std::fs::write(
            &p,
            recover::plist("/opt/homebrew/bin/mdeck", "/bin/zsh", sock, "/tmp/r.log"),
        )
        .unwrap();
        let ok = Command::new("/usr/bin/plutil")
            .arg("-lint")
            .arg(&p)
            .output()
            .unwrap();
        assert!(
            ok.status.success(),
            "{}",
            String::from_utf8_lossy(&ok.stdout)
        );
        let json = Command::new("/usr/bin/plutil")
            .args(["-convert", "json", "-o", "-"])
            .arg(&p)
            .output()
            .unwrap();
        let v: Value = serde_json::from_slice(&json.stdout).unwrap();
        assert_eq!(
            v["ProgramArguments"],
            json!([
                "/bin/zsh",
                "-lc",
                "exec \"$0\" recover",
                "/opt/homebrew/bin/mdeck"
            ])
        );
        assert_eq!(v["RunAtLoad"], true);
        assert_eq!(v["AbandonProcessGroup"], true);
        assert_eq!(v["LimitLoadToSessionType"], "Aqua");
        assert_eq!(v["EnvironmentVariables"]["MDECK_SOCK"].as_str(), sock);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 古い codex の常駐デーモン: 今のログインより前に起動し、親が launchd で、自分のもの。子孫も一緒に止める (デーモンが先)
#[test]
fn stale_codex_daemons_are_found_with_their_children() {
    let d = "/Users/u/.codex/packages/app-server-daemon/releases/1/bin/codex";
    let procs = vec![
        (10, 1, 501, 100, d.to_string()), // ログイン (200) より前: 古い
        (11, 10, 501, 105, "/usr/bin/python3".into()), // その子
        (12, 11, 501, 106, "/bin/zsh".into()), // 孫
        (20, 1, 501, 300, d.to_string()), // ログインの後: 新しい
        (30, 1, 502, 100, d.to_string()), // ほかの利用者
        (40, 7, 501, 100, d.to_string()), // タブの codex の子 (親が launchd でない)
        (50, 1, 501, 100, "/opt/x/codex".into()), // 常駐デーモンではない
    ];
    let (pids, roots) = sys::stale_daemons(&procs, 200, 501, "/.codex/packages/app-server-daemon/");
    assert_eq!((pids.clone(), roots), (vec![10, 11, 12], 1));
    assert_eq!(
        sys::describe_daemons(&pids, roots),
        "pid [10] and 2 child processes"
    );
    assert_eq!(sys::describe_daemons(&[10], 1), "pid [10]");
}
