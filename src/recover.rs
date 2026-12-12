//! 再ログインの後、終わったログインセッションに取り残されたサーバーを、今のログインセッションへ移す (macOS)。
//! `mdeck recover` は作業中のタブが無くなるのを待ってから `mdeck restart` と同じように移す。
//! `mdeck recover install` は、ログインのたびにそれを動かす LaunchAgent を入れる
use serde_json::{Value, json};
use std::time::Duration;

/// 作業中のタブを見る間隔。2 回続けて作業中のタブが無ければ移す (応答の合間に次の指示が届く間を避ける)
const INTERVAL: Duration = Duration::from_secs(10);
const CALM_CHECKS: u32 = 2;

pub fn run(sock: &str) -> std::io::Result<()> {
    if crate::sys::session_lost() {
        say("this process is also in an ended login session; run it in the current login session");
        return Ok(());
    }
    let mut calm = 0;
    let mut last = None;
    loop {
        let Some(v) = crate::ask(sock, &json!({"cmd": "version"})) else {
            say("the server is not running; nothing to do");
            return Ok(());
        };
        let (codex, roots) = crate::sys::stale_codex_daemons();
        let lost = v["session_lost"] == true;
        if !lost && codex.is_empty() {
            say("the server and the codex daemon are in this login session; nothing to do");
            return Ok(());
        }
        let what = if lost {
            "the server is in an ended login session".to_string()
        } else {
            format!(
                "the codex daemon ({}) is in an ended login session",
                crate::sys::describe_daemons(&codex, roots)
            )
        };
        let busy = crate::ask(sock, &json!({"cmd": "list_tabs"}))
            .map(|r| busy_tabs(&r))
            .unwrap_or_else(|| vec!["(no answer)".into()]);
        calm = if busy.is_empty() { calm + 1 } else { 0 };
        if last.as_ref() != Some(&busy) {
            if busy.is_empty() {
                say(&format!("{what} and no tab is busy"));
            } else {
                say(&format!(
                    "{what}; waiting for busy tabs: {}",
                    busy.join(" ")
                ));
            }
            last = Some(busy);
        }
        if calm >= CALM_CHECKS {
            say("stopping the tabs and starting them again in this login session");
            let n = crate::hand_off(sock, &v)?;
            say(&format!(
                "restarted the server in this login session ({n} tabs)"
            ));
            return Ok(());
        }
        std::thread::sleep(INTERVAL);
    }
}

/// 作業中のタブの名前 (名前が無ければ ID)
pub fn busy_tabs(list: &Value) -> Vec<String> {
    list["tabs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["busy"] == true)
        .map(|t| {
            t["name"]
                .as_str()
                .or(t["id"].as_str())
                .unwrap_or("?")
                .to_string()
        })
        .collect()
}

/// LaunchAgent の記録 (~/.mdeck/recover.log) に時刻付きで残す
fn say(msg: &str) {
    println!("{} {msg}", stamp());
}

fn stamp() -> String {
    #[cfg(unix)]
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    }
    #[cfg(not(unix))]
    String::new()
}

#[cfg(target_os = "macos")]
const LABEL: &str = "studio.tsukumi.MornDeck.recover";

#[cfg(target_os = "macos")]
pub fn plist_path() -> std::path::PathBuf {
    std::path::Path::new(&std::env::var("HOME").unwrap_or_default())
        .join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist"))
}

/// ログインのたびに `mdeck recover` を動かす LaunchAgent の中身。
/// ログインシェルを通して起動する (PATH などを、端末で mdeck を起動したときにそろえる。新しいサーバーとタブはこの環境を受け継ぐ)。
/// AbandonProcessGroup が無いと、recover が終わったときに launchd が起動したサーバーも止める
#[cfg(target_os = "macos")]
pub fn plist(exe: &str, shell: &str, sock: Option<&str>, log: &str) -> String {
    let x = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let env = sock.map_or(String::new(), |s| {
        format!(
            "  <key>EnvironmentVariables</key>\n  <dict>\n    <key>MDECK_SOCK</key>\n    <string>{}</string>\n  </dict>\n",
            x(s)
        )
    });
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{shell}</string>
    <string>-lc</string>
    <string>exec "$0" recover</string>
    <string>{exe}</string>
  </array>
{env}  <key>RunAtLoad</key>
  <true/>
  <key>LimitLoadToSessionType</key>
  <string>Aqua</string>
  <key>AbandonProcessGroup</key>
  <true/>
  <key>StandardOutPath</key>
  <string>{log}</string>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#,
        shell = x(shell),
        exe = x(exe),
        log = x(log),
    )
}

/// PATH の中で今の実行ファイルを指している mdeck (Homebrew の /opt/homebrew/bin/mdeck など)。
/// 版ごとのフォルダ (Caskroom/…/0.5.x/) を書くと、更新の後に無くなるため。見つからなければ今の実行ファイル
#[cfg(target_os = "macos")]
fn stable_exe() -> std::io::Result<std::path::PathBuf> {
    let me = std::env::current_exe()?;
    let real = me.canonicalize()?;
    let found = std::env::var_os("PATH").and_then(|p| {
        std::env::split_paths(&p)
            .map(|d| d.join("mdeck"))
            .find(|c| c.canonicalize().is_ok_and(|c| c == real))
    });
    Ok(found.unwrap_or(me))
}

#[cfg(target_os = "macos")]
fn launchctl(args: &[&str]) -> bool {
    std::process::Command::new("/bin/launchctl")
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(target_os = "macos")]
fn domain() -> String {
    format!("gui/{}", unsafe { libc::getuid() })
}

#[cfg(target_os = "macos")]
pub fn install(sock: &str) -> std::io::Result<()> {
    let exe = stable_exe()?;
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| s.starts_with('/'))
        .unwrap_or_else(|| "/bin/zsh".into());
    // 既定の場所なら書かない (MDECK_SOCK を変えたときだけ)
    let custom = std::env::var("MDECK_SOCK").ok().filter(|s| !s.is_empty());
    let log = std::path::Path::new(sock).with_file_name("recover.log");
    let path = plist_path();
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(
        &path,
        plist(
            &exe.to_string_lossy(),
            &shell,
            custom.as_deref().map(|_| sock),
            &log.to_string_lossy(),
        ),
    )?;
    let p = path.to_string_lossy();
    launchctl(&["bootout", &format!("{}/{LABEL}", domain())]);
    if !launchctl(&["bootstrap", &domain(), &p]) {
        return Err(std::io::Error::other(format!(
            "wrote {p}, but launchctl bootstrap failed (run this in the Mac's login session, not over ssh); it takes effect at the next login"
        )));
    }
    println!(
        "installed {p}: at each login, `mdeck recover` moves a server left in the ended login session once no tab is busy (log: {})",
        log.display()
    );
    Ok(())
}

/// 入っていなければ false
#[cfg(target_os = "macos")]
pub fn uninstall() -> std::io::Result<bool> {
    let path = plist_path();
    launchctl(&["bootout", &format!("{}/{LABEL}", domain())]);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(not(target_os = "macos"))]
pub fn install(_: &str) -> std::io::Result<()> {
    Err(std::io::Error::other(
        "mdeck recover install is for macOS only",
    ))
}

#[cfg(not(target_os = "macos"))]
pub fn uninstall() -> std::io::Result<bool> {
    Ok(false)
}
