use super::*;
use ratatui::crossterm::terminal;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

static WINCH: AtomicBool = AtomicBool::new(false);
#[cfg(unix)]
extern "C" fn on_winch(_: libc::c_int) {
    WINCH.store(true, Ordering::Relaxed);
}

pub(super) fn attach(sock: &str) -> std::io::Result<()> {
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

pub(super) fn terminal_app_from(env: impl Fn(&str) -> Option<String>) -> Option<String> {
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
