//! MornDeckApp 向けの待ち受け (`mdeck app gateway`)。サーバーが自分と一緒に起動し、サーバーが終われば終わる。
//!
//! 待ち受けるのは 127.0.0.1 だけで、ほかの端末からは `tailscale serve` が tailnet の中だけに HTTPS で出す。
//! トークンは使わず、`tailscale serve` が付ける身元 (Tailscale-User-Login) がこのマシンの持ち主と同じものだけを通す。
//! - 身元のヘッダーはこのマシンの中からなら偽れるので、`tailscale serve` の転送先に秘密のパスを入れ、そこを通ったものだけ信じる
//! - 身元は持ち主のブラウザで開いた別のサイトからの送信にも付くので、アプリだけが付けるヘッダーを求め、Origin のあるものは断る
//! - Funnel (インターネットへの公開) が有効なら、すべて断る

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{BASE, DEFAULT_PORT, app_dir, load_or_create_token};

/// アプリが必ず付けるヘッダー。ブラウザの別サイトからは、許可 (CORS) を返さない限り付けられない
const APP_HEADER: &str = "x-morndeck-app";
/// tailscale の状態を読み直す間隔
const EVERY: Duration = Duration::from_secs(60);

/// 待ち受けるポート。試すときは MDECK_APP_PORT で変える
pub(super) fn port() -> u16 {
    env_port().unwrap_or(DEFAULT_PORT)
}

fn env_port() -> Option<u16> {
    std::env::var("MDECK_APP_PORT").ok()?.parse().ok()
}

/// サーバーと一緒に起動するか。試すための別の置き場 (HOME や MDECK_SOCK を変えたもの) が、
/// ふだんのサーバーのポートと tailscale の設定を取らないよう、ポートを決めたときだけ起動する
pub(crate) fn wanted(sock: &str) -> bool {
    env_port().is_some()
        || crate::sys::user_home()
            .is_some_and(|h| h.join(".mdeck/mdeck.sock") == std::path::Path::new(sock))
}

/// 秘密のパス。tailscale serve の設定と、本人だけが読めるファイルにだけある
pub(super) fn secret(sock: &str) -> std::io::Result<String> {
    load_or_create_token(&app_dir(sock).join("serve-path"))
}

#[derive(Default, Clone, Debug, PartialEq)]
pub(crate) struct Who {
    /// このマシンで Tailscale にログインしている人。タグ付きのマシンは持ち主がいないので None (誰も通さない)
    pub owner: Option<String>,
    /// このマシンの名前 (….ts.net)
    pub host: Option<String>,
    pub funnel: bool,
}

/// `tailscale status --json` と `tailscale serve status --json` から読む
pub(super) fn who(status: &Value, serve: &Value) -> Who {
    let me = &status["Self"];
    let tagged = me["Tags"].as_array().is_some_and(|t| !t.is_empty());
    let uid = me["UserID"].as_u64().map(|u| u.to_string());
    let owner = uid
        .filter(|_| !tagged)
        .and_then(|u| status["User"][u.as_str()]["LoginName"].as_str())
        .filter(|l| !l.is_empty())
        .map(str::to_string);
    let host = me["DNSName"]
        .as_str()
        .map(|h| h.trim_end_matches('.').to_ascii_lowercase())
        .filter(|h| !h.is_empty());
    // どのパスの Funnel かは分けない。同じポートなら /mdeck も外に出る
    let funnel = serve["AllowFunnel"].as_object().is_some_and(|m| {
        m.iter()
            .any(|(hp, on)| *on == true && !serve["Web"][hp.as_str()]["Handlers"][BASE].is_null())
    });
    Who {
        owner,
        host,
        funnel,
    }
}

/// tailscale serve の /mdeck が今どうなっているか
#[derive(Debug, PartialEq)]
pub(super) enum Entry {
    Missing,
    /// このポートへ、秘密のパス付きで届く
    Ready,
    /// このポートへ向いているが、秘密のパスが無いか古い
    Stale,
    /// ほかのものに使われている
    Other,
}

pub(super) fn entry(serve: &Value, port: u16, secret: &str) -> Entry {
    let Some(h) = serve["Web"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(hp, _)| hp.ends_with(":443"))
        .map(|(_, w)| &w["Handlers"][BASE])
        .find(|h| !h.is_null())
    else {
        return Entry::Missing;
    };
    let to = h["Proxy"].as_str().unwrap_or("");
    let at = format!("http://127.0.0.1:{port}");
    match to.strip_prefix(&at) {
        Some(p) if p.trim_matches('/') == secret => Entry::Ready,
        Some(p) if p.is_empty() || p.starts_with('/') => Entry::Stale,
        _ => Entry::Other,
    }
}

pub(crate) struct Gate {
    pub(super) secret: String,
    state: Mutex<(Who, Option<Instant>)>,
    /// 状態の読み方 (試験では差し替える)
    read: fn() -> Option<Who>,
}

pub(super) type Refusal = (u16, &'static str, &'static str);

impl Gate {
    pub(super) fn new(secret: String, read: fn() -> Option<Who>) -> Self {
        Gate {
            secret,
            state: Mutex::new((Who::default(), None)),
            read,
        }
    }
    /// 読めなかったとき (tailscale が止まっているなど) は、前の持ち主を残さない
    pub(super) fn refresh(&self) -> Who {
        let w = (self.read)().unwrap_or_default();
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = (w.clone(), Some(Instant::now()));
        w
    }
    /// 覚えている状態。古ければ読み直す
    fn current(&self, max_age: Duration) -> Who {
        let (w, at) = self.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match at {
            Some(t) if t.elapsed() < max_age => w,
            _ => self.refresh(),
        }
    }
    /// 秘密のパスを通ってきたリクエストを、持ち主のアプリからのものか確かめる
    pub(super) fn check(&self, headers: &HashMap<String, String>) -> Result<(), Refusal> {
        let get = |k: &str| headers.get(k).map(String::as_str);
        if get("origin").is_some() || get(APP_HEADER).is_none() {
            return Err((403, "app_only", "only MornDeckApp can use this address"));
        }
        let funnel = (
            403,
            "funnel",
            "Tailscale Funnel is on for this address. Turn it off to use MornDeckApp",
        );
        if get("tailscale-funnel-request").is_some() {
            return Err(funnel);
        }
        let Some(login) = get("tailscale-user-login").filter(|l| !l.is_empty()) else {
            return Err((
                403,
                "no_identity",
                "Tailscale did not say who is connecting (a tagged device has no user)",
            ));
        };
        let mut w = self.current(EVERY * 2);
        if w.owner.as_deref() != Some(login) {
            // アカウントを切り替えた直後かもしれない。何度も来ても、読み直すのは 10 秒に 1 回
            w = self.current(Duration::from_secs(10));
        }
        if w.funnel {
            return Err(funnel);
        }
        if w.owner.as_deref() != Some(login) {
            return Err((
                403,
                "not_owner",
                "this Tailscale account is not the one the computer uses",
            ));
        }
        let host = get("host").unwrap_or("").to_ascii_lowercase();
        if w.host.as_deref() != Some(host.trim_end_matches(":443")) {
            return Err((403, "wrong_host", "use the full https://….ts.net address"));
        }
        Ok(())
    }
}

/// tailscale のコマンドを動かす。HTTPS の有効化を待って止まることがあるので、20 秒で打ち切る
pub(super) fn tailscale(args: &[&str]) -> std::io::Result<std::process::Output> {
    for exe in [
        "tailscale",
        "/usr/local/bin/tailscale",
        "/opt/homebrew/bin/tailscale",
        // App Store 版の Tailscale は PATH にコマンドを置かない
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
        r"C:\Program Files\Tailscale\tailscale.exe",
    ] {
        let mut cmd = Command::new(exe);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        crate::sys::no_window(&mut cmd);
        let mut child = match cmd.spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            r => r?,
        };
        // 出力が多いとパイプが詰まるので、別のスレッドで読みながら待つ
        let pid = child.id();
        let (tx, rx) = std::sync::mpsc::channel();
        let (out, err) = (child.stdout.take(), child.stderr.take());
        let read = |r: Option<Box<dyn std::io::Read + Send>>| {
            std::thread::spawn(move || {
                let mut b = Vec::new();
                if let Some(mut r) = r {
                    let _ = r.read_to_end(&mut b);
                }
                b
            })
        };
        let out = read(out.map(|o| Box::new(o) as _));
        let err = read(err.map(|e| Box::new(e) as _));
        std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(20);
            let status = loop {
                match child.try_wait() {
                    Ok(None) if Instant::now() < until => {
                        std::thread::sleep(Duration::from_millis(20))
                    }
                    Ok(Some(s)) => break Some(s),
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break None;
                    }
                }
            };
            let _ = tx.send(status);
        });
        let status = rx.recv().ok().flatten();
        let (stdout, stderr) = (
            out.join().unwrap_or_default(),
            err.join().unwrap_or_default(),
        );
        return match status {
            Some(status) => Ok(std::process::Output {
                status,
                stdout,
                stderr,
            }),
            None => Err(std::io::Error::other(format!(
                "tailscale (pid {pid}) did not finish: {}{}",
                String::from_utf8_lossy(&stdout).trim(),
                String::from_utf8_lossy(&stderr).trim()
            ))),
        };
    }
    Err(std::io::Error::other(
        "the tailscale command was not found. Install Tailscale first",
    ))
}

fn tailscale_json(args: &[&str]) -> std::io::Result<Value> {
    let out = tailscale(args)?;
    if !out.status.success() {
        return Err(std::io::Error::other(format!(
            "tailscale {} failed: {}",
            args[0],
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(serde_json::from_slice(&out.stdout).unwrap_or(Value::Null))
}

pub(super) fn serve_status() -> std::io::Result<Value> {
    tailscale_json(&["serve", "status", "--json"])
}

pub(super) fn read_who() -> Option<Who> {
    let status = tailscale_json(&["status", "--json"]).ok()?;
    // serve の状態が読めないときは Funnel かどうか分からないので、通さない
    Some(who(&status, &serve_status().ok()?))
}

fn set_entry(port: u16, secret: &str) -> std::io::Result<()> {
    let to = format!("http://127.0.0.1:{port}/{secret}");
    let out = tailscale(&["serve", "--bg", "--set-path", BASE, &to])?;
    if out.status.success() {
        return Ok(());
    }
    let msg = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Err(std::io::Error::other(format!(
        "tailscale serve failed: {}",
        msg.replace(secret, "…").trim()
    )))
}

/// 定期の見回り: 持ち主と Funnel を読み直し、古い /mdeck の設定 (秘密のパスの無いもの) を直す。
/// 設定が無いときは足さない。on または pair で設定する。
pub(super) fn watch(gate: &Gate, port: u16) {
    loop {
        gate.refresh();
        if serve_status().is_ok_and(|s| entry(&s, port, &gate.secret) == Entry::Stale)
            && let Err(e) = set_entry(port, &gate.secret)
        {
            eprintln!("mdeck app: {e}");
        }
        std::thread::sleep(EVERY);
    }
}

/// `mdeck app on`: tailnet に出す
pub(super) fn on(sock: &str) -> std::io::Result<()> {
    ensure_private_route(sock, port())?;
    status(sock)
}

fn check_route(serve: &Value, port: u16, secret: &str) -> std::io::Result<Entry> {
    if serve["AllowFunnel"].as_object().is_some_and(|m| {
        m.iter()
            .any(|(host, on)| host.ends_with(":443") && on == true)
    }) {
        return Err(std::io::Error::other(
            "Tailscale Funnel is enabled on port 443",
        ));
    }
    Ok(entry(serve, port, secret))
}

pub(super) fn ensure_private_route(sock: &str, port: u16) -> std::io::Result<()> {
    let secret = secret(sock)?;
    match check_route(&serve_status()?, port, &secret)? {
        Entry::Ready => {}
        Entry::Missing | Entry::Stale => set_entry(port, &secret)?,
        Entry::Other => {
            return Err(std::io::Error::other(format!(
                "tailscale serve already uses {BASE} for something else. Free it with `tailscale serve --set-path {BASE} off`, then try again"
            )));
        }
    }
    Ok(())
}

/// `mdeck app off`: tailnet から下げる。ほかのものが使っていれば触らない
pub(super) fn off(sock: &str) -> std::io::Result<()> {
    match entry(&serve_status()?, port(), &secret(sock)?) {
        Entry::Missing | Entry::Other => println!("MornDeck is not on the tailnet"),
        Entry::Ready | Entry::Stale => {
            let out = tailscale(&["serve", "--set-path", BASE, "off"])?;
            if !out.status.success() {
                return Err(std::io::Error::other(format!(
                    "tailscale serve failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                )));
            }
            println!("taken off the tailnet");
        }
    }
    Ok(())
}

/// `mdeck uninstall`: tailnet に出していれば下げる。tailscale が無ければ何もしない
pub(crate) fn forget(sock: &str) {
    let Ok(secret) = secret(sock) else { return };
    if serve_status().is_ok_and(|s| entry(&s, port(), &secret) == Entry::Ready)
        && let Err(e) = off(sock)
    {
        eprintln!("mdeck: cannot take MornDeck off the tailnet: {e}");
    }
}

/// `mdeck app`: アプリに入れる URL と、つながらないときの理由を出す
pub(super) fn status(sock: &str) -> std::io::Result<()> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port()));
    if std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(2)).is_err() {
        println!(
            "listening  no (it starts with the mdeck server; run `mdeck restart` after an update)"
        );
    } else {
        println!("listening  http://{addr} (this computer only)");
    }
    let serve = serve_status()?;
    let w = read_who().unwrap_or_default();
    match entry(&serve, port(), &secret(sock)?) {
        _ if w.funnel => println!(
            "tailnet    refused: Tailscale Funnel is on for this address. Turn it off with `tailscale funnel --https=443 off`"
        ),
        Entry::Ready => match (&w.host, &w.owner) {
            (Some(h), Some(_)) => println!(
                "tailnet    on, for your own Tailscale account only\nurl        https://{h}{BASE}\n\nEnter the url in MornDeckApp."
            ),
            _ => println!(
                "tailnet    refused: this computer has no Tailscale user (signed out, or a tagged device)"
            ),
        },
        Entry::Missing | Entry::Stale => println!("tailnet    off. Run `mdeck app on`"),
        Entry::Other => {
            println!("tailnet    off: tailscale serve uses {BASE} for something else")
        }
    }
    Ok(())
}

/// サーバーから呼ぶ: `mdeck app gateway` を動かし続ける。標準入力のパイプが閉じる (サーバーが終わる) と子も終わる
pub(crate) fn supervise(exe: fn() -> PathBuf) {
    loop {
        let mut cmd = Command::new(exe());
        cmd.args(["app", "gateway"])
            .env_remove("MDECK_TAB")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        crate::sys::no_window(&mut cmd);
        if let Ok(mut c) = cmd.spawn() {
            // wait は stdin を先に閉じてしまうので、取り出して持っておく
            let hold = c.stdin.take();
            let _ = c.wait();
            drop(hold);
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tailnet() -> (Value, Value) {
        (
            json!({"Self": {"UserID": 7, "DNSName": "Mac.t.ts.net."}, "User": {"7": {"LoginName": "me@example.com"}, "8": {"LoginName": "x@example.com"}}}),
            json!({"Web": {"mac.t.ts.net:443": {"Handlers": {"/mdeck": {"Proxy": "http://127.0.0.1:8765/s3"}}}}}),
        )
    }

    #[test]
    fn pairing_never_adds_routes_on_a_public_port() {
        let mut serve = json!({"AllowFunnel":{"host:443":true}});
        assert!(check_route(&serve, 8765, "s").is_err());
        serve["AllowFunnel"] = json!({"host:8443":true});
        assert_eq!(check_route(&serve, 8765, "s").unwrap(), Entry::Missing);
    }

    #[test]
    fn reads_the_owner_and_funnel() {
        let (st, mut sv) = tailnet();
        let w = who(&st, &sv);
        assert_eq!(w.owner.as_deref(), Some("me@example.com"));
        assert_eq!(w.host.as_deref(), Some("mac.t.ts.net"));
        assert!(!w.funnel);
        sv["AllowFunnel"] = json!({"mac.t.ts.net:443": true});
        assert!(who(&st, &sv).funnel);
        sv["AllowFunnel"] = json!({"mac.t.ts.net:8443": true});
        assert!(!who(&st, &sv).funnel, "別のポートの Funnel");
        let mut tagged = st.clone();
        tagged["Self"]["Tags"] = json!(["tag:server"]);
        assert_eq!(who(&tagged, &sv).owner, None);
        assert_eq!(who(&Value::Null, &Value::Null), Who::default());
    }

    #[test]
    fn touches_only_its_own_serve_entry() {
        let sv = |to: &str| json!({"Web": {"m.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:3000"}, "/mdeck": {"Proxy": to}}}}});
        let e = |to| entry(&sv(to), 8765, "s3");
        assert_eq!(e("http://127.0.0.1:8765/s3"), Entry::Ready);
        assert_eq!(e("http://127.0.0.1:8765/s3/"), Entry::Ready);
        assert_eq!(e("http://127.0.0.1:8765"), Entry::Stale);
        assert_eq!(e("http://127.0.0.1:8765/old"), Entry::Stale);
        assert_eq!(e("http://127.0.0.1:87650/s3"), Entry::Other);
        assert_eq!(e("http://127.0.0.1:9000"), Entry::Other);
        assert_eq!(entry(&json!({}), 8765, "s3"), Entry::Missing);
        assert_eq!(entry(&Value::Null, 8765, "s3"), Entry::Missing);
    }

    #[test]
    fn lets_only_the_owners_app_in() {
        fn me() -> Option<Who> {
            let (a, b) = tailnet();
            Some(who(&a, &b))
        }
        fn funneled() -> Option<Who> {
            me().map(|w| Who { funnel: true, ..w })
        }
        let ok = [
            ("x-morndeck-app", "1"),
            ("tailscale-user-login", "me@example.com"),
            ("host", "mac.t.ts.net"),
        ];
        let run = |read: fn() -> Option<Who>, change: &[(&str, Option<&str>)]| {
            let mut h: HashMap<String, String> = ok
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            for (k, v) in change {
                match v {
                    Some(v) => h.insert(k.to_string(), v.to_string()),
                    None => h.remove(*k),
                };
            }
            Gate::new("s3".into(), read)
                .check(&h)
                .map_err(|(_, code, _)| code)
        };
        assert_eq!(run(me, &[]), Ok(()));
        assert_eq!(run(me, &[("host", Some("MAC.t.ts.net:443"))]), Ok(()));
        for (change, code) in [
            (("x-morndeck-app", None), "app_only"),
            (("origin", Some("https://evil.example")), "app_only"),
            (("origin", Some("null")), "app_only"),
            (("tailscale-user-login", None), "no_identity"),
            (("tailscale-user-login", Some("")), "no_identity"),
            (("tailscale-user-login", Some("x@example.com")), "not_owner"),
            (("tailscale-funnel-request", Some("?1")), "funnel"),
            (("host", Some("evil.example")), "wrong_host"),
            (("host", None), "wrong_host"),
        ] {
            assert_eq!(run(me, &[change]), Err(code), "{change:?}");
        }
        assert_eq!(run(funneled, &[]), Err("funnel"));
        assert_eq!(run(|| None, &[]), Err("not_owner"), "tailscale が読めない");
    }
}
