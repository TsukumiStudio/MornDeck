//! `mdeck app`: ブラウザ (Mac・Windows・スマホ) から、タブを 1 人ずつのチャットの相手として使うための HTTP の窓口。
//!
//! 動いている mdeck サーバーにソケットでつなぎ、API (list_tabs・send・choose・get_answer・list_inputs・subscribe) を中継する。
//! サーバーとは別のプロセスなので、サーバーを起動し直さずに足したり止めたりできる。
//! 待ち受けるのはループバックか Tailscale のアドレスだけ。HTTPS とスマホからの接続は `tailscale serve` に任せる。
//! API はすべて `Authorization: Bearer <トークン>` が要る。トークンはファイル (既定 `~/.mdeck/app/token`、本人だけが読める) に置く。

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::sys::{self, UnixStream};

pub(crate) mod gateway;
mod push;
mod transcript;

const DEFAULT_PORT: u16 = 8765;
/// 画面を出すパス。tailscale serve の --set-path と同じにする
const DEFAULT_BASE: &str = "/mdeck";
/// 同時に扱う接続の数。イベントの流れ (1 画面に 1 本) を含む
const MAX_CONNS: usize = 64;
const MAX_HEAD: usize = 16 << 10;
const MAX_BODY: usize = 1 << 20;
/// 1 つのタブの会話の記録の上限。超えたら古い半分を捨てる
const MAX_CHAT_FILE: u64 = 2 << 20;
/// 閉じたタブの会話の記録を消すまでの日数
const KEEP_CLOSED_DAYS: u64 = 7;
/// 入力の記録 (list_inputs) のうち、アプリから送ったものと同じとみなす時刻の差 (秒)
const SAME_INPUT_SECS: f64 = 5.0;

const INDEX_HTML: &str = include_str!("../ios-web/index.html");
const APP_JS: &str = include_str!("../ios-web/app.js");
const APP_CSS: &str = include_str!("../ios-web/app.css");
const SW_JS: &str = include_str!("../ios-web/sw.js");
const MANIFEST: &str = include_str!("../ios-web/manifest.webmanifest");
const ICON_SVG: &str = include_str!("../ios-web/icon.svg");

pub const HELP: &str = "\
usage: mdeck app [on | off]

  (none)   show the url to enter in MornDeckApp, and whether it can be reached
  on       let your other devices reach MornDeck over Tailscale (runs `tailscale serve` for /mdeck once).
           Only devices signed in to the same Tailscale account as this computer get in; nothing is open to the internet
  off      take it off the tailnet

The mdeck server starts and stops the listener by itself (127.0.0.1:8765).

For the current iPhone app, which still uses a token:
  mdeck app pair [--token-file PATH] [url]   print a link and a QR code to open once on the phone. Do not share it
";

struct Opts {
    addr: SocketAddr,
    token_file: PathBuf,
    base: String,
}

pub fn main(sock: &str, args: &[String]) -> std::io::Result<()> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{HELP}");
        return Ok(());
    }
    match args.first().map(String::as_str) {
        None => return gateway::status(sock),
        Some("on") => return gateway::on(sock),
        Some("off") => return gateway::off(sock),
        Some("pair") => return pair(sock, &args[1..]),
        // サーバーが自分と一緒に起動する (利用者は使わない)
        Some("gateway") => return run_gateway(sock),
        _ => {}
    }
    let opts = parse_opts(sock, args).map_err(std::io::Error::other)?;
    load_or_create_token(&opts.token_file)?;
    let listener = TcpListener::bind(opts.addr)?;
    serve(sock, &opts, listener, None)
}

/// 待ち受けが空くまで待って (入れ替えの直後は前のものが残っている)、サーバーが終わるまで動く
fn run_gateway(sock: &str) -> std::io::Result<()> {
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        std::process::exit(0);
    });
    let opts = Opts {
        addr: SocketAddr::from(([127, 0, 0, 1], gateway::port())),
        token_file: token_file(sock, None),
        base: DEFAULT_BASE.into(),
    };
    let gate = Arc::new(gateway::Gate::new(
        gateway::secret(sock)?,
        gateway::read_who,
    ));
    let listener = loop {
        match TcpListener::bind(opts.addr) {
            Ok(l) => break l,
            Err(_) => std::thread::sleep(Duration::from_secs(1)),
        }
    };
    let (g, port) = (gate.clone(), opts.addr.port());
    std::thread::spawn(move || gateway::watch(&g, port));
    serve(sock, &opts, listener, Some(gate))
}

fn parse_opts(sock: &str, args: &[String]) -> Result<Opts, String> {
    let mut port = DEFAULT_PORT;
    let mut bind: IpAddr = [127, 0, 0, 1].into();
    let mut file = None;
    let mut base = DEFAULT_BASE.to_string();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{a} needs a value"))
        };
        match a.as_str() {
            "--port" => port = val()?.parse().map_err(|_| "--port takes 1-65535")?,
            "--bind" => bind = val()?.parse().map_err(|_| "--bind takes an IP address")?,
            "--token-file" => file = Some(PathBuf::from(val()?)),
            "--base" => base = parse_base(&val()?)?,
            _ => return Err(format!("unknown argument: {a}\n{HELP}")),
        }
    }
    if !allowed_bind(bind) {
        return Err(format!(
            "refusing to listen on {bind}: only loopback or a Tailscale address (100.64.0.0/10, fd7a:115c:a1e0::/48). \
             Use `tailscale serve --bg --set-path {DEFAULT_BASE} http://127.0.0.1:{port}` to reach it from other devices"
        ));
    }
    Ok(Opts {
        addr: SocketAddr::new(bind, port),
        token_file: token_file(sock, file),
        base,
    })
}

/// `--base /mdeck` を `/mdeck` に (`/` だけなら空)。パスの区切りごとに英数字と `-_.~` だけ
fn parse_base(raw: &str) -> Result<String, String> {
    let b = raw.trim_end_matches('/');
    let ok = b.is_empty()
        || b.strip_prefix('/').is_some_and(|rest| {
            rest.split('/').all(|seg| {
                !seg.is_empty()
                    && seg != "."
                    && seg != ".."
                    && seg
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"-_.~".contains(&c))
            })
        });
    if ok {
        Ok(b.to_string())
    } else {
        Err(format!("--base takes a path such as /mdeck, not {raw}"))
    }
}

/// 端末で一度開くリンク。画面は相対の場所を `/` で終わる URL から解くので、`/mdeck` は `/mdeck/` にする
fn pair_link(url: &str, token: &str) -> String {
    let url = url.trim_end_matches('#');
    let host_end = url.find("://").map_or(0, |i| i + 3);
    let path = url[host_end..]
        .find('/')
        .map_or("", |i| &url[host_end + i..]);
    let sep = if path.ends_with('/') || path.ends_with(".html") {
        ""
    } else {
        "/"
    };
    format!("{url}{sep}#token={token}")
}

/// 動いている mdeck app の居場所。pair がトークンの置き場所とパスを同じにするために、起動のたびに書く (トークンは書かない)
#[derive(Debug, PartialEq, Clone)]
struct Running {
    addr: SocketAddr,
    base: String,
    token_file: PathBuf,
}

impl Running {
    fn path(sock: &str) -> PathBuf {
        app_dir(sock).join("running.json")
    }
    fn save(&self, sock: &str) -> std::io::Result<()> {
        let file = std::path::absolute(&self.token_file)?;
        std::fs::create_dir_all(app_dir(sock))?;
        sys::private_dir(&app_dir(sock));
        std::fs::write(
            Self::path(sock),
            json!({"addr": self.addr.to_string(), "base": self.base, "token_file": file.to_string_lossy()}).to_string(),
        )
    }
    fn load(sock: &str) -> Option<Self> {
        let v: Value = serde_json::from_slice(&std::fs::read(Self::path(sock)).ok()?).ok()?;
        Some(Running {
            addr: v["addr"].as_str()?.parse().ok()?,
            base: v["base"].as_str()?.to_string(),
            token_file: v["token_file"].as_str()?.into(),
        })
    }
}

/// mdeck app に token で話しかけた結果
#[derive(Debug, PartialEq)]
enum Probe {
    Down,
    Rejected,
    Accepted,
}

fn probe(addr: SocketAddr, base: &str, token: &str) -> Probe {
    let ask = || -> std::io::Result<String> {
        let mut c = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
        c.set_read_timeout(Some(Duration::from_secs(10)))?;
        write!(
            c,
            "GET {base}/api/tabs HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
        )?;
        let mut line = String::new();
        BufReader::new(c).read_line(&mut line)?;
        Ok(line)
    };
    match ask() {
        Ok(l) if l.split(' ').nth(1) == Some("401") => Probe::Rejected,
        Ok(l) if l.starts_with("HTTP/") => Probe::Accepted,
        _ => Probe::Down,
    }
}

/// 端末で一度開くリンクと QR を出す
fn pair(sock: &str, args: &[String]) -> std::io::Result<()> {
    let (mut url, mut given) = (None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--token-file" => given = it.next().map(PathBuf::from),
            u if u.starts_with("https://") || u.starts_with("http://") => url = Some(u.to_string()),
            _ => {
                eprint!("{HELP}");
                std::process::exit(2);
            }
        }
    }
    let (run, file) = pair_source(Running::load(sock), given, &token_file(sock, None));
    let token = load_or_create_token(&file)?;
    let start = "start it with `mdeck app`";
    match probe(run.addr, &run.base, &token) {
        Probe::Accepted => {}
        Probe::Down => eprintln!(
            "mdeck app is not running on {}; {start} before opening the link",
            run.addr
        ),
        Probe::Rejected => {
            return Err(std::io::Error::other(format!(
                "the mdeck app running on {} uses another token than {}. Stop it and {start} again",
                run.addr,
                file.display()
            )));
        }
    }
    let url = match url {
        Some(u) => u,
        None => {
            let status = gateway::serve_status()?;
            serve_url(&status, run.addr.port(), &run.base).ok_or_else(|| {
                std::io::Error::other(format!(
                    "tailscale serve does not forward {path} to mdeck app. Run this once, then try again:\n  tailscale serve --bg --set-path {path} http://127.0.0.1:{port}",
                    path = if run.base.is_empty() { "/" } else { &run.base },
                    port = run.addr.port()
                ))
            })?
        }
    };
    let link = pair_link(&url, &token);
    use std::io::IsTerminal;
    if std::io::stdout().is_terminal()
        && let Some(qr) = qr_text(&link)
    {
        println!("{qr}");
    }
    println!("{link}");
    Ok(())
}

/// pair が使う mdeck app とトークンのファイル。動かしたときの記録があればそれに合わせる
fn pair_source(
    run: Option<Running>,
    given: Option<PathBuf>,
    fallback: &Path,
) -> (Running, PathBuf) {
    let run = run.unwrap_or_else(|| Running {
        addr: SocketAddr::from(([127, 0, 0, 1], DEFAULT_PORT)),
        base: DEFAULT_BASE.into(),
        token_file: fallback.into(),
    });
    let file = given.unwrap_or_else(|| run.token_file.clone());
    (run, file)
}

/// tailscale serve の設定から、この mdeck app (手元の port、パスは base) に届く URL を探す
fn serve_url(status: &Value, port: u16, base: &str) -> Option<String> {
    status["Web"].as_object()?.iter().find_map(|(host, web)| {
        web["Handlers"].as_object()?.iter().find(|(path, h)| {
            let to = h["Proxy"].as_str().unwrap_or("");
            let to = to.split_once("://").map_or(to, |(_, r)| r);
            let to = to.split('/').next().unwrap_or("");
            path.trim_end_matches('/') == base
                && to
                    .rsplit_once(':')
                    .is_some_and(|(_, p)| p == port.to_string())
        })?;
        let (name, p) = host.rsplit_once(':')?;
        let https = status["TCP"][p]["HTTPS"] == true;
        let (scheme, usual) = if https {
            ("https", "443")
        } else {
            ("http", "80")
        };
        let port = if p == usual {
            String::new()
        } else {
            format!(":{p}")
        };
        Some(format!("{scheme}://{name}{port}{base}/"))
    })
}

/// 端末に出す QR。半分のブロックで 2 行を 1 行に詰め、端末の配色によらず白地に黒で描く
fn qr_text(link: &str) -> Option<String> {
    let code = qrcode::QrCode::with_error_correction_level(link, qrcode::EcLevel::L).ok()?;
    let (w, dots) = (code.width() as i32, code.to_colors());
    let dark = |x: i32, y: i32| {
        (0..w).contains(&x)
            && (0..w).contains(&y)
            && dots[(y * w + x) as usize] == qrcode::Color::Dark
    };
    // まわりの余白は規格どおり 4 マス
    let rows = (-4..w + 4).step_by(2).map(|y| {
        let line: String = (-4..w + 4)
            .map(|x| match (dark(x, y), dark(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                _ => ' ',
            })
            .collect();
        format!("\x1b[38;2;0;0;0;48;2;255;255;255m{line}\x1b[0m")
    });
    Some(rows.collect::<Vec<_>>().join("\n"))
}

/// インターネットへ直接は出さない。ループバックと Tailscale (CGNAT の 100.64.0.0/10 と、Tailscale の IPv6 の範囲) だけ
pub(crate) fn allowed_bind(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_loopback() || (v.octets()[0] == 100 && v.octets()[1] & 0xc0 == 64),
        IpAddr::V6(v) => {
            let s = v.segments();
            v.is_loopback() || (s[0] == 0xfd7a && s[1] == 0x115c && s[2] == 0xa1e0)
        }
    }
}

fn token_file(sock: &str, given: Option<PathBuf>) -> PathBuf {
    given
        .or_else(|| std::env::var_os("MDECK_APP_TOKEN_FILE").map(PathBuf::from))
        .unwrap_or_else(|| app_dir(sock).join("token"))
}

fn app_dir(sock: &str) -> PathBuf {
    Path::new(sock).with_file_name("app")
}

/// 256 bit のトークン (16 進 64 文字)。std の RandomState は OS の乱数を鍵にした SipHash なので、外からは予測できない
fn new_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::with_capacity(64);
    for i in 0..4u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(i);
        h.write_u128(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

fn load_or_create_token(path: &Path) -> std::io::Result<String> {
    match std::fs::read_to_string(path) {
        Ok(s) if s.trim().len() >= 32 => return Ok(s.trim().to_string()),
        Ok(_) => {
            return Err(std::io::Error::other(format!(
                "the token in {} is shorter than 32 characters",
                path.display()
            )));
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        Err(_) => {}
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
        sys::private_dir(dir);
    }
    let token = new_token();
    let mut f =
        sys::private(std::fs::OpenOptions::new().write(true).create_new(true)).open(path)?;
    writeln!(f, "{token}")?;
    Ok(token)
}

/// 長さ以外は、どこで違うかが時間から分からないように比べる
fn same_token(given: &str, want: &str) -> bool {
    let (a, b) = (given.as_bytes(), want.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

// ---------- 会話の記録 ----------

/// アプリが見た会話を、タブごとに 1 行 1 JSON で残す。
/// エージェントの返事は subscribe の done から、利用者の発言はアプリからの送信と、サーバーの入力の記録 (list_inputs) から取る
pub(crate) struct Chats {
    dir: PathBuf,
    /// タブごとに、記録した返事の最後の seq
    last_seq: Mutex<HashMap<String, u64>>,
}

pub(crate) fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

fn valid_tab_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

impl Chats {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Chats {
            dir,
            last_seq: Mutex::new(HashMap::new()),
        }
    }
    fn path(&self, tab: &str) -> Option<PathBuf> {
        valid_tab_id(tab).then(|| self.dir.join(format!("{tab}.jsonl")))
    }
    pub(crate) fn read(&self, tab: &str) -> Vec<Value> {
        let Some(p) = self.path(tab) else {
            return Vec::new();
        };
        std::fs::read_to_string(p)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }
    pub(crate) fn append(&self, tab: &str, msg: &Value) {
        let Some(p) = self.path(tab) else {
            return;
        };
        if std::fs::create_dir_all(&self.dir).is_ok() {
            sys::private_dir(&self.dir);
        }
        if std::fs::metadata(&p).is_ok_and(|m| m.len() > MAX_CHAT_FILE) {
            let keep: Vec<String> = std::fs::read_to_string(&p)
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect();
            let tail = keep[keep.len() / 2..].join("\n") + "\n";
            let _ = std::fs::write(&p, tail);
        }
        if let Ok(mut f) =
            sys::private(std::fs::OpenOptions::new().create(true).append(true)).open(&p)
        {
            let _ = writeln!(f, "{msg}");
        }
    }
    /// エージェントの返事を残す。同じ seq は 1 回だけ (subscribe と get_answer の両方から届く)
    pub(crate) fn record_answer(&self, tab: &str, seq: u64, text: &str) {
        if text.is_empty() || seq == 0 {
            return;
        }
        let mut last = self.last_seq.lock().unwrap_or_else(|e| e.into_inner());
        let known = *last.entry(tab.to_string()).or_insert_with(|| {
            self.read(tab)
                .iter()
                .filter_map(|m| m["seq"].as_u64())
                .max()
                .unwrap_or(0)
        });
        // seq はサーバーを起動し直すと 0 から数え直すので、小さくなったら新しい返事として数え直す
        if seq == known {
            return;
        }
        last.insert(tab.to_string(), seq);
        self.append(
            tab,
            &json!({"time": now(), "role": "agent", "text": text, "seq": seq}),
        );
    }
    /// 閉じたタブの記録を、最後に書いてから KEEP_CLOSED_DAYS 日たったら消す
    pub(crate) fn sweep(&self, open: &[String]) {
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let limit = Duration::from_secs(KEEP_CLOSED_DAYS * 86400);
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_suffix(".jsonl") else {
                continue;
            };
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > limit);
            if old && !open.iter().any(|o| o == id) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// アプリの記録とサーバーの入力の記録を、時刻の順に 1 本にする。
/// アプリから送った send・choose は両方に残るので、入力の記録の側を落とす。press_keys と、中身を伏せた入力は出さない
pub(crate) fn merge_history(own: Vec<Value>, inputs: &[Value]) -> Vec<Value> {
    let mut out = own;
    let mine = |kind: &str, t: f64, out: &[Value]| {
        out.iter().any(|m| {
            m["source"] == "app"
                && m["kind"] == kind
                && (m["time"].as_f64().unwrap_or(0.0) - t).abs() < SAME_INPUT_SECS
        })
    };
    let mut extra = Vec::new();
    for i in inputs {
        let t = i["time"].as_f64().unwrap_or(0.0);
        let kind = i["kind"].as_str().unwrap_or("");
        if i["hidden"] == true {
            continue;
        }
        match kind {
            "typed" | "send" if !mine("send", t, &out) => {
                let text = i["text"].as_str().unwrap_or("").trim();
                if !text.is_empty() {
                    extra.push(json!({"time": t, "role": "user", "kind": "send", "text": text, "source": if kind == "typed" { "terminal" } else { "api" }}));
                }
            }
            "choose" if !mine("choose", t, &out) => {
                extra.push(json!({"time": t, "role": "user", "kind": "choose", "text": i["choice"], "question": i["question"], "source": "api"}));
            }
            _ => {}
        }
    }
    out.extend(extra);
    out.sort_by(|a, b| {
        a["time"]
            .as_f64()
            .unwrap_or(0.0)
            .total_cmp(&b["time"].as_f64().unwrap_or(0.0))
    });
    out
}

// ---------- ソケット ----------

fn call(sock: &str, req: &Value) -> Result<Value, String> {
    let mut c =
        UnixStream::connect(sock).map_err(|_| "the mdeck server is not running".to_string())?;
    let _ = c.set_read_timeout(Some(Duration::from_secs(20)));
    writeln!(c, "{req}").map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(c)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    serde_json::from_str(&line).map_err(|e| format!("bad reply from the server: {e}"))
}

/// subscribe の流れを読み続け、返事を記録する。サーバーが止まったら 2 秒おきにつなぎ直す
fn record_loop(sock: String, chats: Arc<Chats>, push: Arc<push::Push>) {
    loop {
        if let Ok(mut c) = UnixStream::connect(&sock)
            && writeln!(c, "{}", json!({"cmd": "subscribe"})).is_ok()
        {
            sweep_closed(&sock, &chats);
            for l in BufReader::new(c).lines() {
                let Ok(l) = l else { break };
                let Ok(ev) = serde_json::from_str::<Value>(&l) else {
                    continue;
                };
                if push.public.is_some() {
                    // 送るのに時間がかかっても、流れの読み取りは止めない
                    let (push, ev) = (push.clone(), ev.clone());
                    std::thread::spawn(move || push.notify(&ev));
                }
                if ev["event"] == "state" && ev["state"] == "done" {
                    let id = ev["tab"]["id"].as_str().unwrap_or("");
                    chats.record_answer(
                        id,
                        ev["seq"].as_u64().unwrap_or(0),
                        ev["answer"].as_str().unwrap_or(""),
                    );
                }
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// つなぐたびに、閉じたタブの古い記録を消す。
/// つながっていない間に書き終えた返事は、会話を開いたときの get_answer で拾う (ここで get_answer を呼ぶと全部のタブが既読になる)
fn sweep_closed(sock: &str, chats: &Chats) {
    if let Ok(v) = call(sock, &json!({"cmd": "list_tabs"})) {
        let open: Vec<String> = v["tabs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t["id"].as_str().map(str::to_string))
            .collect();
        chats.sweep(&open);
    }
}

// ---------- HTTP ----------

pub(crate) struct Request {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16)
                {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// リクエストを 1 つ読む。頭は MAX_HEAD、本文は MAX_BODY まで
pub(crate) fn read_request(r: &mut impl BufRead) -> Result<Request, (u16, &'static str)> {
    let mut head = Vec::new();
    loop {
        let mut line = Vec::new();
        let n = r
            .by_ref()
            .take((MAX_HEAD + 1 - head.len().min(MAX_HEAD)) as u64)
            .read_until(b'\n', &mut line)
            .map_err(|_| (400, "bad request"))?;
        if n == 0 {
            return Err((400, "bad request"));
        }
        head.extend_from_slice(&line);
        if head.len() > MAX_HEAD {
            return Err((431, "headers too large"));
        }
        if line == b"\r\n" || line == b"\n" {
            break;
        }
    }
    let head = String::from_utf8(head).map_err(|_| (400, "bad request"))?;
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or("").split(' ');
    let method = first.next().unwrap_or("").to_string();
    let target = first.next().unwrap_or("");
    if method.is_empty() || !target.starts_with('/') {
        return Err((400, "bad request"));
    }
    let (path, qs) = target.split_once('?').unwrap_or((target, ""));
    let query = qs
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (pct_decode(k), pct_decode(v))
        })
        .collect();
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let len = match headers.get("content-length") {
        Some(v) => v
            .parse::<usize>()
            .map_err(|_| (400, "bad content-length"))?,
        None => 0,
    };
    if len > MAX_BODY {
        return Err((413, "body too large"));
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body).map_err(|_| (400, "short body"))?;
    Ok(Request {
        method,
        path: path.to_string(),
        query,
        headers,
        body,
    })
}

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; \
manifest-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn respond(
    w: &mut impl Write,
    status: u16,
    ctype: &str,
    body: &[u8],
    cache: bool,
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let cache = if cache { "no-cache" } else { "no-store" };
    write!(
        w,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: {cache}\r\n\
         Content-Security-Policy: {CSP}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\
         X-Frame-Options: DENY\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    w.write_all(body)?;
    w.flush()
}

fn respond_json(w: &mut impl Write, status: u16, v: &Value) -> std::io::Result<()> {
    respond(
        w,
        status,
        "application/json; charset=utf-8",
        v.to_string().as_bytes(),
        false,
    )
}

fn err(code: &str, message: &str) -> Value {
    json!({"ok": false, "error": {"code": code, "message": message}})
}

/// 画面の参照の頭。`--base` があれば絶対パス (末尾が `/` の無い /mdeck で開かれても読めるように)、無ければ相対
fn index_html(base: &str) -> String {
    let prefix = if base.is_empty() {
        String::new()
    } else {
        format!("{base}/")
    };
    INDEX_HTML.replace("{{BASE}}", &prefix)
}

fn static_file(path: &str) -> Option<(&'static str, &'static str)> {
    Some(match path {
        "/" | "/index.html" => ("text/html; charset=utf-8", INDEX_HTML),
        "/app.js" => ("text/javascript; charset=utf-8", APP_JS),
        "/app.css" => ("text/css; charset=utf-8", APP_CSS),
        "/sw.js" => ("text/javascript; charset=utf-8", SW_JS),
        "/manifest.webmanifest" => ("application/manifest+json", MANIFEST),
        "/icon.svg" => ("image/svg+xml", ICON_SVG),
        _ => return None,
    })
}

pub(crate) struct Ctx {
    pub sock: String,
    /// `--base` (`/mdeck` など。無ければ空)
    pub base: String,
    /// 今の iOS アプリが使うトークン。作っていなければ None (トークンでは通さない)
    pub token: Option<String>,
    /// Tailscale の身元で通す (サーバーと一緒に動くとき)
    pub gate: Option<Arc<gateway::Gate>>,
    pub chats: Arc<Chats>,
    pub finder: transcript::Finder,
    pub push: Arc<push::Push>,
}

fn authorized(ctx: &Ctx, req: &Request) -> bool {
    req.headers
        .get("authorization")
        .and_then(|h| h.strip_prefix("Bearer "))
        .zip(ctx.token.as_deref())
        .is_some_and(|(t, want)| same_token(t.trim(), want))
}

fn body_json(req: &Request) -> Result<Value, Value> {
    serde_json::from_slice(&req.body).map_err(|_| err("invalid", "the body is not JSON"))
}

fn tab_arg(v: &Value) -> Result<String, Value> {
    v["tab"]
        .as_str()
        .filter(|t| valid_tab_id(t))
        .map(str::to_string)
        .ok_or_else(|| err("invalid", "tab (the tab id) is required"))
}

/// アプリから開いたタブの owner
pub(crate) const APP_OWNER: &str = "morndeck-app";

/// 新しいタブのフォルダ。`~` を展開し、あるフォルダの絶対パスだけ
fn open_cwd(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    let path = match raw.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            format!("{}{rest}", std::env::var("HOME").unwrap_or_default())
        }
        _ => raw.to_string(),
    };
    let p = Path::new(&path);
    if !p.is_absolute() {
        return Err("cwd must be an absolute path or start with ~/".into());
    }
    if !p.is_dir() {
        return Err(format!("no such folder: {path}"));
    }
    Ok(path)
}

/// サーバーが保存しているタブの情報 (tabs.json、2 秒ごとに書かれる) から会話の id を読み、エージェントの記録を読む
fn agent_transcript(ctx: &Ctx, tab: &str) -> Option<Vec<Value>> {
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(Path::new(&ctx.sock).with_file_name("tabs.json")).ok()?,
    )
    .ok()?;
    let t = saved["tabs"].as_array()?.iter().find(|t| t["id"] == tab)?;
    let agent = t["agent"].as_str()?;
    let path = ctx.finder.find(agent, t["session"].as_str()?)?;
    Some(transcript::read(agent, &path))
}

/// ソケットの答えを HTTP の状態に読み替える
fn status_of(v: &Value) -> u16 {
    if v["ok"] == true {
        return 200;
    }
    match v["error"]["code"].as_str() {
        Some("no_such_tab" | "not_found") => 404,
        Some("busy" | "tab_waiting" | "not_ready" | "self_tab") => 409,
        Some("invalid") => 400,
        _ => 502,
    }
}

/// API を 1 つ処理して (状態, JSON) を返す。イベントの流れ (/api/events) はここでは扱わない
pub(crate) fn handle_api(ctx: &Ctx, req: &Request) -> (u16, Value) {
    let sock = &ctx.sock;
    match (req.method.as_str(), req.path.as_str()) {
        // アプリが URL を確かめるのに使う。api は、前のアプリが使えなくなる変え方をしたときに上げる
        ("GET", "/api/info") => (
            200,
            json!({"ok": true, "name": "MornDeck", "version": env!("CARGO_PKG_VERSION"), "api": 1}),
        ),
        ("GET", "/api/tabs") => relay(call(sock, &json!({"cmd": "list_tabs"})).map(|mut v| {
            if let Some(tabs) = v["tabs"].as_array_mut() {
                for t in tabs {
                    let id = t["id"].as_str().unwrap_or("").to_string();
                    t["last"] = ctx.chats.read(&id).pop().unwrap_or(Value::Null);
                }
            }
            v
        })),
        // 開いた会話。get_answer はタブを既読にする (画面でタブを見たときと同じ)
        ("GET", "/api/chat") => {
            let tab = match req.query.get("tab").filter(|t| valid_tab_id(t)) {
                Some(t) => t.clone(),
                None => return (400, err("invalid", "tab (the tab id) is required")),
            };
            let ans = match call(sock, &json!({"cmd": "get_answer", "tab": tab})) {
                Ok(v) if v["ok"] == true => v,
                Ok(v) => return (status_of(&v), v),
                Err(e) => return (503, err("server_down", &e)),
            };
            if ans["state"] == "done" {
                ctx.chats.record_answer(
                    &tab,
                    ans["seq"].as_u64().unwrap_or(0),
                    ans["answer"].as_str().unwrap_or(""),
                );
            }
            let since = now() - 7.0 * 86400.0;
            let inputs = call(
                sock,
                &json!({"cmd": "list_inputs", "tab": tab, "since": since, "limit": 2000}),
            )
            .ok()
            .filter(|v| v["ok"] == true)
            .and_then(|v| v["inputs"].as_array().cloned())
            .unwrap_or_default();
            let messages = match agent_transcript(ctx, &tab) {
                // エージェントの記録があれば、発言と返事は全文をそこから取る。選択肢への答えは記録に無いので足す
                Some(tr) => {
                    let mut own: Vec<Value> = ctx
                        .chats
                        .read(&tab)
                        .into_iter()
                        .filter(|m| m["kind"] == "choose")
                        .collect();
                    own.extend(tr);
                    let chooses: Vec<Value> = inputs
                        .into_iter()
                        .filter(|i| i["kind"] == "choose")
                        .collect();
                    merge_history(own, &chooses)
                }
                None => merge_history(ctx.chats.read(&tab), &inputs),
            };
            (
                200,
                json!({"ok": true, "tab": ans["tab"], "state": ans["state"], "question": ans["question"], "options": ans["options"], "messages": messages}),
            )
        }
        ("POST", "/api/send") => {
            let v = match body_json(req) {
                Ok(v) => v,
                Err(e) => return (400, e),
            };
            let tab = match tab_arg(&v) {
                Ok(t) => t,
                Err(e) => return (400, e),
            };
            let text = v["text"].as_str().unwrap_or("").trim_end().to_string();
            if text.trim().is_empty() {
                return (400, err("invalid", "text is empty"));
            }
            let t = now();
            let r = call(
                sock,
                // force: 画面で止めた (Esc) 後。サーバーは中断に気づかず作業中のままにしている
                &json!({"cmd": "send", "tab": tab, "text": text, "wait": false, "force": v["force"] == true}),
            );
            if matches!(&r, Ok(v) if v["ok"] == true) {
                ctx.chats.append(
                    &tab,
                    &json!({"time": t, "role": "user", "kind": "send", "text": text, "source": "app"}),
                );
            }
            relay(r)
        }
        ("POST", "/api/choose") => {
            let v = match body_json(req) {
                Ok(v) => v,
                Err(e) => return (400, e),
            };
            let tab = match tab_arg(&v) {
                Ok(t) => t,
                Err(e) => return (400, e),
            };
            let Some(n) = v["n"].as_u64() else {
                return (400, err("invalid", "n (the option number) is required"));
            };
            let t = now();
            let r = call(
                sock,
                &json!({"cmd": "choose", "tab": tab, "n": n, "wait": false}),
            );
            if matches!(&r, Ok(v) if v["ok"] == true) {
                ctx.chats.append(
                    &tab,
                    &json!({"time": t, "role": "user", "kind": "choose", "text": v["label"], "question": v["question"], "source": "app"}),
                );
            }
            relay(r)
        }
        // 作業を止める (Esc)。キーをそのまま送る口は開けない
        ("POST", "/api/interrupt") => {
            let v = match body_json(req) {
                Ok(v) => v,
                Err(e) => return (400, e),
            };
            let tab = match tab_arg(&v) {
                Ok(t) => t,
                Err(e) => return (400, e),
            };
            relay(call(
                sock,
                &json!({"cmd": "press_keys", "tab": tab, "keys": "\u{1b}"}),
            ))
        }
        // 選択肢に自由記述で答える: 文字を打ってから Enter (agent-guide の「free text」と同じ手順)
        ("POST", "/api/answer") => {
            let v = match body_json(req) {
                Ok(v) => v,
                Err(e) => return (400, e),
            };
            let tab = match tab_arg(&v) {
                Ok(t) => t,
                Err(e) => return (400, e),
            };
            let text = v["text"].as_str().unwrap_or("").trim().to_string();
            if text.is_empty() || text.contains(['\r', '\n', '\u{1b}']) {
                return (400, err("invalid", "text must be one line"));
            }
            let t = now();
            if v["decline"] == true {
                return decline_with(ctx, &tab, &text, t);
            }
            let typed = call(
                sock,
                &json!({"cmd": "press_keys", "tab": tab, "keys": text}),
            );
            if !matches!(&typed, Ok(v) if v["ok"] == true) {
                return relay(typed);
            }
            let r = call(
                sock,
                &json!({"cmd": "press_keys", "tab": tab, "keys": "\r"}),
            );
            if matches!(&r, Ok(v) if v["ok"] == true) {
                ctx.chats.append(
                    &tab,
                    &json!({"time": t, "role": "user", "kind": "choose", "text": text, "question": v["question"], "source": "app"}),
                );
            }
            relay(r)
        }
        ("GET", "/api/folders") => relay(call(sock, &json!({"cmd": "list_tabs"})).map(|v| {
            let mut tabs: Vec<&Value> = v["tabs"].as_array().into_iter().flatten().collect();
            tabs.sort_by_key(|t| std::cmp::Reverse(t["last_used"].as_u64().unwrap_or(0)));
            let mut out: Vec<String> = Vec::new();
            for c in tabs.iter().filter_map(|t| t["cwd"].as_str()) {
                if !out.iter().any(|o| o == c) {
                    out.push(c.to_string());
                }
            }
            json!({"ok": true, "folders": out, "home": std::env::var("HOME").ok()})
        })),
        // 新しいタブ。アプリから開いたタブは owner を APP_OWNER にし、AutoYes は既定でオン
        ("POST", "/api/open") => {
            let v = match body_json(req) {
                Ok(v) => v,
                Err(e) => return (400, e),
            };
            let cwd = match open_cwd(v["cwd"].as_str().unwrap_or("")) {
                Ok(c) => c,
                Err(e) => return (400, err("invalid", &e)),
            };
            let mut open = json!({"cmd": "open_tab", "cwd": cwd, "owner": APP_OWNER, "wait": false,
                "auto_yes": v["auto_yes"].as_bool().unwrap_or(true)});
            match v["agent"].as_str().unwrap_or("claude") {
                a @ ("claude" | "codex" | "copilot") => open["agent"] = json!(a),
                "shell" => open["run"] = json!(""),
                _ => {
                    return (
                        400,
                        err("invalid", "agent is claude, codex, copilot or shell"),
                    );
                }
            }
            if let Some(n) = v["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) {
                open["name"] = json!(n);
            }
            relay(call(sock, &open))
        }
        // タブを閉じる。ほかの持ち主 (owner) のタブは、画面で名前を打って確かめたときだけ (confirm に名前か id)
        ("POST", "/api/close") => {
            let v = match body_json(req) {
                Ok(v) => v,
                Err(e) => return (400, e),
            };
            let tab = match tab_arg(&v) {
                Ok(t) => t,
                Err(e) => return (400, e),
            };
            let tabs = match call(sock, &json!({"cmd": "list_tabs"})) {
                Ok(l) => l,
                Err(e) => return (503, err("server_down", &e)),
            };
            let Some(t) = tabs["tabs"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|t| t["id"] == tab.as_str())
            else {
                return (404, err("no_such_tab", "no such tab"));
            };
            let foreign = t["owner"].as_str().is_some_and(|o| o != APP_OWNER);
            let confirmed = v["confirm"]
                .as_str()
                .is_some_and(|c| c == tab || Some(c) == t["name"].as_str());
            if foreign && !confirmed {
                return (
                    409,
                    err(
                        "confirm",
                        "this tab belongs to another owner; confirm with its name",
                    ),
                );
            }
            relay(call(sock, &json!({"cmd": "close_tab", "tab": tab})))
        }
        ("GET", "/api/push") => (
            200,
            json!({"ok": true, "enabled": ctx.push.public.is_some(), "key": ctx.push.public, "devices": ctx.push.count()}),
        ),
        ("POST", "/api/push/subscribe" | "/api/push/unsubscribe") => {
            let v = match body_json(req) {
                Ok(v) => v,
                Err(e) => return (400, e),
            };
            let endpoint = v["endpoint"].as_str().unwrap_or("");
            if req.path.ends_with("unsubscribe") {
                ctx.push.unsubscribe(endpoint);
            } else if ctx.push.public.is_none() || !ctx.push.subscribe(endpoint) {
                return (
                    400,
                    err(
                        "invalid",
                        "notifications are off, or the endpoint is not https",
                    ),
                );
            }
            (200, json!({"ok": true, "devices": ctx.push.count()}))
        }
        ("GET", "/api/push/notices") => {
            let since = req
                .query
                .get("since")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0);
            (200, json!({"ok": true, "notices": ctx.push.notices(since)}))
        }
        (
            _,
            "/api/tabs"
            | "/api/chat"
            | "/api/send"
            | "/api/choose"
            | "/api/interrupt"
            | "/api/answer"
            | "/api/folders"
            | "/api/open"
            | "/api/close"
            | "/api/push"
            | "/api/push/subscribe"
            | "/api/push/unsubscribe"
            | "/api/push/notices",
        ) => (405, err("invalid", "method not allowed")),
        _ => (404, err("not_found", "no such endpoint")),
    }
}

/// subscribe の流れを 1 行 1 JSON のまま流す (fetch で読む。EventSource はヘッダーにトークンを載せられない)。
/// 何も起きなくても 20 秒おきに空の行を送り、切れた接続に気付けるようにする
fn stream_events(sock: &str, w: &mut TcpStream) -> std::io::Result<()> {
    let Ok(mut c) = UnixStream::connect(sock) else {
        return respond_json(
            w,
            503,
            &err("server_down", "the mdeck server is not running"),
        );
    };
    writeln!(c, "{}", json!({"cmd": "subscribe"}))?;
    c.set_read_timeout(Some(Duration::from_secs(20)))?;
    write!(
        w,
        "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson; charset=utf-8\r\nCache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n"
    )?;
    w.write_all(b"{\"event\":\"hello\"}\n")?;
    w.flush()?;
    let mut rd = BufReader::new(c);
    let mut line = String::new();
    loop {
        match rd.read_line(&mut line) {
            Ok(0) => return Ok(()),
            Ok(_) => {
                w.write_all(line.as_bytes())?;
                w.flush()?;
                line.clear();
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                // 読みかけの行は line に残して続きを読む
                w.write_all(b"\n")?;
                w.flush()?;
            }
            Err(e) => return Err(e),
        }
    }
}

fn relay(r: Result<Value, String>) -> (u16, Value) {
    match r {
        Ok(v) => (status_of(&v), v),
        Err(e) => (503, err("server_down", &e)),
    }
}

/// 許可の確認 (claude の Write など) への自由記述。打った文は確認に入らず次の発言として待たされ、確認は残る。
/// Esc で断り、確認が画面から消えたら指示として送る (端末で Esc を押してから打つのと同じ)
fn decline_with(ctx: &Ctx, tab: &str, text: &str, t: f64) -> (u16, Value) {
    let esc = call(
        &ctx.sock,
        &json!({"cmd": "press_keys", "tab": tab, "keys": "\u{1b}"}),
    );
    if !matches!(&esc, Ok(v) if v["ok"] == true) {
        return relay(esc);
    }
    // サーバーは確認が出ている間は force でも送らない (tab_waiting)。Esc が画面に効くまで少し待つ
    let mut r = esc;
    for _ in 0..15 {
        r = call(
            &ctx.sock,
            &json!({"cmd": "send", "tab": tab, "text": text, "wait": false, "force": true}),
        );
        if !matches!(&r, Ok(v) if v["error"]["code"] == "tab_waiting") {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if matches!(&r, Ok(v) if v["ok"] == true) {
        ctx.chats.append(
            tab,
            &json!({"time": t, "role": "user", "kind": "send", "text": text, "source": "app"}),
        );
    }
    relay(r)
}

fn handle_conn(ctx: &Ctx, mut conn: TcpStream) -> std::io::Result<()> {
    conn.set_read_timeout(Some(Duration::from_secs(15)))?;
    conn.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut rd = BufReader::new(conn.try_clone()?);
    let mut req = match read_request(&mut rd) {
        Ok(r) => r,
        Err((status, msg)) => return respond_json(&mut conn, status, &err("invalid", msg)),
    };
    // 秘密のパスは tailscale serve だけが付ける。ここを通ったものだけ、身元のヘッダーを信じる
    let gate = ctx.gate.as_deref().filter(|g| {
        let (head, rest) = match req.path[1..].split_once('/') {
            Some((h, r)) => (h, format!("/{r}")),
            None => (&req.path[1..], "/".into()),
        };
        let through = same_token(head, &g.secret);
        if through {
            req.path = rest;
        }
        through
    });
    // tailscale serve は頭を外して渡す。直に /mdeck/... で来たときも同じに扱う
    if !ctx.base.is_empty() {
        if req.path == ctx.base {
            req.path = "/".into();
        } else if let Some(rest) = req
            .path
            .strip_prefix(&ctx.base)
            .filter(|r| r.starts_with('/'))
        {
            req.path = rest.to_string();
        }
    }
    if let Some((ctype, body)) = static_file(&req.path) {
        if req.method != "GET" && req.method != "HEAD" {
            return respond_json(&mut conn, 405, &err("invalid", "method not allowed"));
        }
        let page;
        let body = if body == INDEX_HTML {
            page = index_html(&ctx.base);
            &page
        } else {
            body
        };
        return respond(&mut conn, 200, ctype, body.as_bytes(), true);
    }
    if !req.path.starts_with("/api/") {
        return respond_json(&mut conn, 404, &err("not_found", "not found"));
    }
    // トークンを付けてくるのは今の iOS アプリ。ほかは Tailscale の身元で通す
    let owner = gate
        .filter(|_| !req.headers.contains_key("authorization"))
        .map(|g| g.check(&req.headers));
    if let Some(Err((status, code, msg))) = owner {
        return respond_json(&mut conn, status, &err(code, msg));
    }
    if owner.is_none() && !authorized(ctx, &req) {
        // 当て推量を遅らせる
        std::thread::sleep(Duration::from_millis(300));
        return respond_json(
            &mut conn,
            401,
            &err("unauthorized", "a valid token is required"),
        );
    }
    if req.path == "/api/events" {
        conn.set_read_timeout(None)?;
        return stream_events(&ctx.sock, &mut conn);
    }
    let (status, v) = handle_api(ctx, &req);
    respond_json(&mut conn, status, &v)
}

fn serve(
    sock: &str,
    opts: &Opts,
    listener: TcpListener,
    gate: Option<Arc<gateway::Gate>>,
) -> std::io::Result<()> {
    let token = if opts.token_file.exists() {
        load_or_create_token(&opts.token_file).ok()
    } else {
        None
    };
    let chats = Arc::new(Chats::new(app_dir(sock).join("chats")));
    let run = Running {
        addr: listener.local_addr()?,
        base: opts.base.clone(),
        token_file: opts.token_file.clone(),
    };
    if let Err(e) = run.save(sock) {
        eprintln!(
            "mdeck app: could not write {}: {e}",
            Running::path(sock).display()
        );
    }
    let vapid = std::env::var_os("MDECK_APP_VAPID_KEY_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| app_dir(sock).join("vapid.pem"));
    let push = Arc::new(push::Push::new(&app_dir(sock), vapid));
    if push.public.is_none() {
        eprintln!(
            "mdeck app: notifications are off (openssl was not found or could not make the key)"
        );
    }
    {
        let (sock, chats, push) = (sock.to_string(), chats.clone(), push.clone());
        std::thread::spawn(move || record_loop(sock, chats, push));
    }
    let ctx = Arc::new(Ctx {
        sock: sock.to_string(),
        base: opts.base.clone(),
        token,
        gate,
        chats,
        push,
        finder: transcript::Finder::new(
            crate::hooks::agent_dir("claude"),
            crate::hooks::agent_dir("codex"),
        ),
    });
    eprintln!(
        "mdeck app: serving on http://{}{}/ (token: {}). Ctrl+C stops it",
        opts.addr,
        opts.base,
        opts.token_file.display()
    );
    let conns = Arc::new(AtomicUsize::new(0));
    for c in listener.incoming() {
        let Ok(c) = c else { continue };
        if conns.load(Ordering::SeqCst) >= MAX_CONNS {
            drop(c);
            continue;
        }
        conns.fetch_add(1, Ordering::SeqCst);
        let (ctx, conns) = (ctx.clone(), conns.clone());
        std::thread::spawn(move || {
            let _ = handle_conn(&ctx, c);
            conns.fetch_sub(1, Ordering::SeqCst);
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mdeck-app-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// インターネットに出るアドレスでは待ち受けない
    #[test]
    fn bind_only_loopback_or_tailscale() {
        for ok in [
            "127.0.0.1",
            "::1",
            "100.64.0.1",
            "100.101.102.103",
            "100.127.255.254",
            "fd7a:115c:a1e0::1",
        ] {
            assert!(allowed_bind(ok.parse().unwrap()), "{ok}");
        }
        for ng in [
            "0.0.0.0",
            "::",
            "192.168.1.10",
            "100.63.255.255",
            "100.128.0.1",
            "8.8.8.8",
            "fd7a:115c:a1e1::1",
        ] {
            assert!(!allowed_bind(ng.parse().unwrap()), "{ng}");
        }
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(parse_opts("/tmp/x.sock", &args(&["--bind", "0.0.0.0"])).is_err());
        let o = parse_opts(
            "/tmp/x.sock",
            &args(&["--port", "9001", "--token-file", "/tmp/t"]),
        )
        .unwrap();
        assert_eq!(o.addr.to_string(), "127.0.0.1:9001");
        assert_eq!(o.token_file, PathBuf::from("/tmp/t"));
    }

    #[test]
    fn token_is_created_private_and_compared_exactly() {
        let d = tmp("token");
        let p = d.join("app/token");
        let t = load_or_create_token(&p).unwrap();
        assert_eq!(t.len(), 64);
        assert!(t.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(load_or_create_token(&p).unwrap(), t);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&p).unwrap().permissions().mode() & 0o077,
                0
            );
        }
        assert_ne!(new_token(), new_token());
        assert!(same_token(&t, &t));
        assert!(!same_token(&t[..63], &t));
        assert!(!same_token(
            &format!("{}0", &t[..63]),
            &format!("{}1", &t[..63])
        ));
        std::fs::write(&p, "short\n").unwrap();
        assert!(load_or_create_token(&p).is_err());
    }

    #[test]
    fn request_parsing_and_limits() {
        let raw = b"POST /api/send?tab=ab%20c&x=1+2 HTTP/1.1\r\nHost: h\r\nAuthorization: Bearer xyz\r\nContent-Length: 4\r\n\r\nbodyEXTRA";
        let r = read_request(&mut &raw[..]).unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", "/api/send"));
        assert_eq!(r.query["tab"], "ab c");
        assert_eq!(r.query["x"], "1 2");
        assert_eq!(r.headers["authorization"], "Bearer xyz");
        assert_eq!(r.body, b"body");
        let big = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(MAX_HEAD));
        assert_eq!(
            read_request(&mut big.as_bytes()).err().map(|e| e.0),
            Some(431)
        );
        let huge = format!(
            "POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY + 1
        );
        assert_eq!(
            read_request(&mut huge.as_bytes()).err().map(|e| e.0),
            Some(413)
        );
        assert!(read_request(&mut &b"GARBAGE\r\n\r\n"[..]).is_err());
        assert_eq!(pct_decode("%E3%81%82%zz%4"), "あ%zz%4");
    }

    /// アプリから送ったものは、サーバーの入力の記録と二重に出さない。端末で打った行は出す。伏せた入力と press_keys は出さない
    #[test]
    fn history_merges_terminal_inputs_without_duplicates() {
        let own = vec![
            json!({"time": 100.0, "role": "user", "kind": "send", "text": "fix it", "source": "app"}),
            json!({"time": 130.0, "role": "agent", "text": "fixed", "seq": 1}),
        ];
        let inputs = vec![
            json!({"time": 100.4, "kind": "send", "text": "fix it"}),
            json!({"time": 200.0, "kind": "typed", "text": "  run tests "}),
            json!({"time": 210.0, "kind": "typed", "hidden": true}),
            json!({"time": 220.0, "kind": "press_keys", "text": "Esc"}),
            json!({"time": 230.0, "kind": "choose", "question": "Bash: ls", "choice": "Yes"}),
            json!({"time": 50.0, "kind": "send", "text": "from a bot"}),
        ];
        let m = merge_history(own, &inputs);
        let texts: Vec<&str> = m.iter().map(|x| x["text"].as_str().unwrap_or("")).collect();
        assert_eq!(texts, ["from a bot", "fix it", "fixed", "run tests", "Yes"]);
        assert_eq!(m[0]["source"], "api");
        assert_eq!(m[3]["source"], "terminal");
        assert_eq!(m[4]["question"], "Bash: ls");
    }

    #[test]
    fn answers_are_recorded_once_per_seq() {
        let d = tmp("chats");
        let c = Chats::new(d.join("chats"));
        c.record_answer("k3x9q2ab", 1, "one");
        c.record_answer("k3x9q2ab", 1, "one");
        c.record_answer("k3x9q2ab", 2, "two");
        c.record_answer("k3x9q2ab", 0, "ignored");
        c.record_answer("../evil", 1, "ignored");
        // 別のプロセス (起動し直したアプリ) でも、記録済みの seq は足さない
        let c2 = Chats::new(d.join("chats"));
        c2.record_answer("k3x9q2ab", 2, "two");
        let got: Vec<String> = c2
            .read("k3x9q2ab")
            .iter()
            .map(|m| m["text"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(got, ["one", "two"]);
        assert!(!d.join("evil.jsonl").exists());
        c2.sweep(&[]);
        assert_eq!(
            c2.read("k3x9q2ab").len(),
            2,
            "a fresh file of a closed tab is kept"
        );
    }

    /// ソケットの代わりに、受けたコマンドを覚えて決まった答えを返すサーバー
    fn fake_server(dir: &Path, reply: fn(&Value) -> Value) -> (String, Arc<Mutex<Vec<Value>>>) {
        let sock = dir.join("mdeck.sock");
        let _ = std::fs::remove_file(&sock);
        let l = crate::sys::UnixListener::bind(&sock).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        std::thread::spawn(move || {
            for c in l.incoming() {
                let Ok(c) = c else { continue };
                let mut line = String::new();
                if BufReader::new(c.try_clone().unwrap())
                    .read_line(&mut line)
                    .is_err()
                {
                    continue;
                }
                let req: Value = serde_json::from_str(&line).unwrap();
                seen2.lock().unwrap().push(req.clone());
                let mut w = c;
                let _ = writeln!(w, "{}", reply(&req));
            }
        });
        (sock.to_string_lossy().into_owned(), seen)
    }

    fn req(method: &str, path: &str, body: Value) -> Request {
        let (path, qs) = path.split_once('?').unwrap_or((path, ""));
        Request {
            method: method.into(),
            path: path.into(),
            query: qs
                .split('&')
                .filter_map(|p| p.split_once('='))
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            headers: HashMap::new(),
            body: if body.is_null() {
                Vec::new()
            } else {
                body.to_string().into_bytes()
            },
        }
    }

    #[test]
    fn api_relays_and_records_the_conversation() {
        let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("api");
        let (sock, seen) = fake_server(&d, |r| match r["cmd"].as_str().unwrap() {
            "list_tabs" => {
                json!({"ok": true, "tabs": [{"id": "k3x9q2ab", "name": "work", "state": "done"}]})
            }
            "get_answer" => {
                json!({"ok": true, "tab": {"id": "k3x9q2ab"}, "state": "done", "seq": 4, "answer": "all green"})
            }
            "list_inputs" => {
                json!({"ok": true, "inputs": [{"time": 1.0, "kind": "typed", "text": "hello"}]})
            }
            "send" if r["text"] == "busy please" => {
                json!({"ok": false, "error": {"code": "busy", "message": "working"}})
            }
            "send" | "choose" | "press_keys" => json!({"ok": true}),
            _ => json!({"ok": false, "error": {"code": "unknown_cmd", "message": "?"}}),
        });
        let ctx = Ctx {
            sock,
            token: Some("t".repeat(64)),
            gate: None,
            chats: Arc::new(Chats::new(d.join("chats"))),
            finder: transcript::Finder::new(d.join("claude"), d.join("codex")),
            push: Arc::new(push::Push::new(&d, d.join("vapid.pem"))),
            base: String::new(),
        };
        let (s, v) = handle_api(
            &ctx,
            &req(
                "POST",
                "/api/send",
                json!({"tab": "k3x9q2ab", "text": "run the tests"}),
            ),
        );
        assert_eq!((s, v["ok"].as_bool()), (200, Some(true)));
        // 返事を待たない (画面は subscribe で更新を知る)
        assert_eq!(seen.lock().unwrap().last().unwrap()["wait"], false);
        assert_eq!(seen.lock().unwrap().last().unwrap()["force"], false);
        // 画面で止めた後は force を付けて送る (サーバーは claude の中断に気づかず作業中のまま)
        handle_api(
            &ctx,
            &req(
                "POST",
                "/api/send",
                json!({"tab": "k3x9q2ab", "text": "do this instead", "force": true}),
            ),
        );
        assert_eq!(seen.lock().unwrap().last().unwrap()["force"], true);
        let (s, _) = handle_api(
            &ctx,
            &req(
                "POST",
                "/api/send",
                json!({"tab": "k3x9q2ab", "text": "busy please"}),
            ),
        );
        assert_eq!(s, 409);
        let (s, _) = handle_api(
            &ctx,
            &req(
                "POST",
                "/api/send",
                json!({"tab": "k3x9q2ab", "text": "  "}),
            ),
        );
        assert_eq!(s, 400);
        let (s, _) = handle_api(
            &ctx,
            &req("POST", "/api/send", json!({"tab": "../x", "text": "a"})),
        );
        assert_eq!(s, 400);
        let (s, _) = handle_api(
            &ctx,
            &req(
                "POST",
                "/api/choose",
                json!({"tab": "k3x9q2ab", "n": 2, "label": "No", "question": "Allow Bash?"}),
            ),
        );
        assert_eq!(s, 200);
        let (s, _) = handle_api(
            &ctx,
            &req("POST", "/api/interrupt", json!({"tab": "k3x9q2ab"})),
        );
        assert_eq!(s, 200);
        assert_eq!(seen.lock().unwrap().last().unwrap()["keys"], "\u{1b}");
        let (s, v) = handle_api(&ctx, &req("GET", "/api/chat?tab=k3x9q2ab", Value::Null));
        assert_eq!(s, 200);
        let texts: Vec<&str> = v["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["text"].as_str().unwrap())
            .collect();
        // 端末で打った行 (time 1) が先頭、失敗した送信は残さない
        assert_eq!(
            texts,
            [
                "hello",
                "run the tests",
                "do this instead",
                "No",
                "all green"
            ]
        );
        let (_, v) = handle_api(&ctx, &req("GET", "/api/tabs", Value::Null));
        assert_eq!(v["tabs"][0]["last"]["text"], "all green");
        assert_eq!(
            handle_api(&ctx, &req("GET", "/api/send", Value::Null)).0,
            405
        );
        assert_eq!(
            handle_api(&ctx, &req("GET", "/api/nope", Value::Null)).0,
            404
        );
    }

    /// タブを開く・閉じる・自由記述で答える。ほかの持ち主のタブは名前で確かめないと閉じない
    #[test]
    fn open_close_and_free_text() {
        static SENDS: AtomicUsize = AtomicUsize::new(0);
        let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("open");
        let (sock, seen) = fake_server(&d, |r| match r["cmd"].as_str().unwrap() {
            "list_tabs" => json!({"ok": true, "tabs": [
                {"id": "mine0001", "name": "a", "owner": APP_OWNER, "cwd": "/x", "last_used": 5},
                {"id": "bot00001", "name": "bot-work", "owner": "otherbot", "cwd": "/y", "last_used": 9},
                {"id": "user0001", "name": "u", "owner": null, "cwd": "/x", "last_used": 1}]}),
            // Esc の直後の 1 回目は、確認がまだ画面に残っている
            "send" if SENDS.fetch_add(1, Ordering::SeqCst) == 0 => {
                json!({"ok": false, "error": {"code": "tab_waiting", "message": "a question is on screen"}})
            }
            _ => json!({"ok": true}),
        });
        let ctx = Ctx {
            sock,
            token: Some("t".repeat(64)),
            gate: None,
            chats: Arc::new(Chats::new(d.join("chats"))),
            finder: transcript::Finder::new(d.join("claude"), d.join("codex")),
            push: Arc::new(push::Push::new(&d, d.join("vapid.pem"))),
            base: String::new(),
        };
        let last = || seen.lock().unwrap().last().unwrap().clone();
        let dir = d.to_string_lossy().into_owned();
        assert_eq!(
            handle_api(
                &ctx,
                &req("POST", "/api/open", json!({"cwd": dir, "agent": "codex"}))
            )
            .0,
            200
        );
        let o = last();
        assert_eq!(
            (
                o["cmd"].as_str(),
                o["agent"].as_str(),
                o["owner"].as_str(),
                o["auto_yes"].as_bool()
            ),
            (Some("open_tab"), Some("codex"), Some(APP_OWNER), Some(true))
        );
        assert_eq!(
            handle_api(
                &ctx,
                &req(
                    "POST",
                    "/api/open",
                    json!({"cwd": dir, "agent": "shell", "auto_yes": false, "name": " w "})
                )
            )
            .0,
            200
        );
        let o = last();
        assert_eq!(
            (
                o["run"].as_str(),
                o["auto_yes"].as_bool(),
                o["name"].as_str(),
                o.get("agent")
            ),
            (Some(""), Some(false), Some("w"), None)
        );
        assert_eq!(
            handle_api(
                &ctx,
                &req("POST", "/api/open", json!({"cwd": "relative/dir"}))
            )
            .0,
            400
        );
        assert_eq!(
            handle_api(
                &ctx,
                &req(
                    "POST",
                    "/api/open",
                    json!({"cwd": format!("{dir}/missing")})
                )
            )
            .0,
            400
        );
        assert_eq!(
            handle_api(
                &ctx,
                &req("POST", "/api/open", json!({"cwd": dir, "agent": "vim"}))
            )
            .0,
            400
        );
        // 閉じる: アプリと持ち主の無いタブはそのまま、ほかの bot のタブは名前で確かめたときだけ
        let n = seen.lock().unwrap().len();
        assert_eq!(
            handle_api(&ctx, &req("POST", "/api/close", json!({"tab": "bot00001"}))).0,
            409
        );
        assert_eq!(
            handle_api(
                &ctx,
                &req(
                    "POST",
                    "/api/close",
                    json!({"tab": "bot00001", "confirm": "wrong"})
                )
            )
            .0,
            409
        );
        assert!(
            seen.lock().unwrap()[n..]
                .iter()
                .all(|r| r["cmd"] != "close_tab")
        );
        assert_eq!(
            handle_api(
                &ctx,
                &req(
                    "POST",
                    "/api/close",
                    json!({"tab": "bot00001", "confirm": "bot-work"})
                )
            )
            .0,
            200
        );
        assert_eq!(last()["cmd"], "close_tab");
        assert_eq!(
            handle_api(&ctx, &req("POST", "/api/close", json!({"tab": "user0001"}))).0,
            200
        );
        assert_eq!(
            handle_api(&ctx, &req("POST", "/api/close", json!({"tab": "mine0001"}))).0,
            200
        );
        assert_eq!(
            handle_api(&ctx, &req("POST", "/api/close", json!({"tab": "gone0001"}))).0,
            404
        );
        // 自由記述: 文字、Enter の順に送り、選んだ答えとして残す
        let n = seen.lock().unwrap().len();
        assert_eq!(
            handle_api(
                &ctx,
                &req(
                    "POST",
                    "/api/answer",
                    json!({"tab": "user0001", "text": "赤にして", "question": "色は？"})
                )
            )
            .0,
            200
        );
        let keys: Vec<Value> = seen.lock().unwrap()[n..]
            .iter()
            .map(|r| r["keys"].clone())
            .collect();
        assert_eq!(keys, [json!("赤にして"), json!("\r")]);
        assert_eq!(ctx.chats.read("user0001")[0]["text"], "赤にして");
        assert_eq!(
            handle_api(
                &ctx,
                &req(
                    "POST",
                    "/api/answer",
                    json!({"tab": "user0001", "text": "a\nb"})
                )
            )
            .0,
            400
        );
        // 許可の確認への自由記述は、Esc で断ってから force で送る。確認が消えるまで (tab_waiting) は送り直す
        let n = seen.lock().unwrap().len();
        let (s, _) = handle_api(
            &ctx,
            &req(
                "POST",
                "/api/answer",
                json!({"tab": "user0001", "text": "memo.txt にして", "decline": true}),
            ),
        );
        assert_eq!(s, 200);
        let sent: Vec<(Value, Value, Value)> = seen.lock().unwrap()[n..]
            .iter()
            .map(|r| (r["cmd"].clone(), r["keys"].clone(), r["force"].clone()))
            .collect();
        assert_eq!(
            sent,
            [
                (json!("press_keys"), json!("\u{1b}"), Value::Null),
                (json!("send"), Value::Null, json!(true)),
                (json!("send"), Value::Null, json!(true)),
            ]
        );
        assert_eq!(ctx.chats.read("user0001")[1]["kind"], "send");
        let (_, f) = handle_api(&ctx, &req("GET", "/api/folders", Value::Null));
        assert_eq!(f["folders"], json!(["/y", "/x"]));
    }

    /// サーバーの tabs.json に会話の id があれば、発言と返事はエージェントの記録から全文を出す。選択肢への答えはアプリの記録から足す
    #[test]
    fn chat_uses_the_agent_transcript() {
        let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("transcript");
        let (sock, _) = fake_server(&d, |r| match r["cmd"].as_str().unwrap() {
            "get_answer" => {
                json!({"ok": true, "tab": {"id": "k3x9q2ab"}, "state": "done", "seq": 9, "answer": "short"})
            }
            "list_inputs" => {
                json!({"ok": true, "inputs": [{"time": 1797260401.0, "kind": "typed", "text": "cut at 200"}]})
            }
            _ => json!({"ok": true}),
        });
        std::fs::write(
            d.join("tabs.json"),
            json!({"tabs": [{"id": "k3x9q2ab", "agent": "claude", "session": "s-1"}]}).to_string(),
        )
        .unwrap();
        std::fs::create_dir_all(d.join("claude/projects/-x")).unwrap();
        let lines = [
            json!({"type": "user", "timestamp": "2026-12-14T15:00:01Z", "message": {"role": "user", "content": "the full prompt"}}),
            json!({"type": "assistant", "timestamp": "2026-12-14T15:00:09Z", "message": {"role": "assistant", "content": [{"type": "text", "text": "the full reply"}]}}),
        ];
        std::fs::write(
            d.join("claude/projects/-x/s-1.jsonl"),
            lines.iter().map(|l| format!("{l}\n")).collect::<String>(),
        )
        .unwrap();
        let ctx = Ctx {
            sock,
            token: Some("t".repeat(64)),
            gate: None,
            chats: Arc::new(Chats::new(d.join("chats"))),
            finder: transcript::Finder::new(d.join("claude"), d.join("codex")),
            push: Arc::new(push::Push::new(&d, d.join("vapid.pem"))),
            base: String::new(),
        };
        ctx.chats.append("k3x9q2ab", &json!({"time": 1797260405.0, "role": "user", "kind": "choose", "text": "Yes", "source": "app"}));
        let (_, v) = handle_api(&ctx, &req("GET", "/api/chat?tab=k3x9q2ab", Value::Null));
        let texts: Vec<&str> = v["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["text"].as_str().unwrap())
            .collect();
        assert_eq!(texts, ["the full prompt", "Yes", "the full reply"]);
        // 記録は書き換えない
        assert_eq!(
            std::fs::read_to_string(d.join("claude/projects/-x/s-1.jsonl"))
                .unwrap()
                .lines()
                .count(),
            2
        );
    }

    #[test]
    fn http_requires_the_token_for_api_but_not_for_the_page() {
        let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("http");
        let (sock, _) = fake_server(&d, |_| json!({"ok": true, "tabs": []}));
        let ctx = Arc::new(Ctx {
            sock,
            token: Some("a".repeat(64)),
            gate: None,
            chats: Arc::new(Chats::new(d.join("chats"))),
            finder: transcript::Finder::new(d.join("claude"), d.join("codex")),
            push: Arc::new(push::Push::new(&d, d.join("vapid.pem"))),
            base: String::new(),
        });
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let ctx = ctx2.clone();
                std::thread::spawn(move || handle_conn(&ctx, c));
            }
        });
        let get = |path: &str, auth: Option<&str>| {
            let mut c = TcpStream::connect(addr).unwrap();
            let auth = auth
                .map(|t| format!("Authorization: Bearer {t}\r\n"))
                .unwrap_or_default();
            write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n{auth}\r\n").unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        let page = get("/", None);
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        assert!(page.contains("Content-Security-Policy: default-src 'self'"));
        assert!(get("/api/tabs", None).starts_with("HTTP/1.1 401"));
        assert!(get("/api/tabs", Some(&"b".repeat(64))).starts_with("HTTP/1.1 401"));
        let ok = get("/api/tabs", Some(&"a".repeat(64)));
        assert!(
            ok.starts_with("HTTP/1.1 200") && ok.contains("Cache-Control: no-store"),
            "{ok}"
        );
        assert!(get("/secret.txt", None).starts_with("HTTP/1.1 404"));
    }

    /// tailscale serve --set-path /mdeck は頭を外して渡す。/mdeck (末尾の / 無し) も / として来る
    #[test]
    fn serves_under_a_base_path() {
        let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(parse_base("/mdeck/").unwrap(), "/mdeck");
        assert_eq!(parse_base("/").unwrap(), "");
        assert_eq!(parse_base("/a/b-c").unwrap(), "/a/b-c");
        for ng in ["deck", "/../x", "/a//b", "/a b", "/a?b"] {
            assert!(parse_base(ng).is_err(), "{ng}");
        }
        let args = ["--base", "/mdeck"].map(String::from);
        assert_eq!(parse_opts("/tmp/s.sock", &args).unwrap().base, "/mdeck");
        assert_eq!(
            pair_link("https://h.ts.net", "ab"),
            "https://h.ts.net/#token=ab"
        );
        assert_eq!(
            pair_link("https://h.ts.net/mdeck", "ab"),
            "https://h.ts.net/mdeck/#token=ab"
        );
        assert_eq!(
            pair_link("https://h.ts.net/mdeck/#", "ab"),
            "https://h.ts.net/mdeck/#token=ab"
        );
        assert_eq!(
            pair_link("http://127.0.0.1:8765/index.html", "ab"),
            "http://127.0.0.1:8765/index.html#token=ab"
        );

        // 画面の参照は /mdeck/ からの絶対パス。相対のままの参照や、置き換え忘れが無い
        let page = index_html("/mdeck");
        assert!(!page.contains("{{BASE}}"));
        for asset in ["app.js", "app.css", "icon.svg", "manifest.webmanifest"] {
            assert!(page.contains(&format!("\"/mdeck/{asset}\"")), "{asset}");
            assert!(!page.contains(&format!("\"{asset}\"")), "{asset}");
        }
        assert!(index_html("").contains("src=\"app.js\""));

        let d = tmp("base");
        let (sock, _) = fake_server(&d, |_| json!({"ok": true, "tabs": []}));
        let ctx = Arc::new(Ctx {
            sock,
            base: "/mdeck".into(),
            token: Some("a".repeat(64)),
            gate: None,
            chats: Arc::new(Chats::new(d.join("chats"))),
            finder: transcript::Finder::new(d.join("claude"), d.join("codex")),
            push: Arc::new(push::Push::new(&d, d.join("vapid.pem"))),
        });
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let ctx = ctx.clone();
                std::thread::spawn(move || handle_conn(&ctx, c));
            }
        });
        let get = |path: &str| {
            let mut c = TcpStream::connect(addr).unwrap();
            let auth = format!("Authorization: Bearer {}\r\n", "a".repeat(64));
            write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n{auth}\r\n").unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        // tailscale から (頭が外れて) 来たときと、直に来たときの両方
        for p in ["/", "/mdeck", "/mdeck/", "/mdeck/index.html"] {
            let r = get(p);
            assert!(
                r.starts_with("HTTP/1.1 200") && r.contains("src=\"/mdeck/app.js\""),
                "{p}"
            );
        }
        for p in [
            "/sw.js",
            "/mdeck/sw.js",
            "/manifest.webmanifest",
            "/mdeck/manifest.webmanifest",
        ] {
            assert!(get(p).starts_with("HTTP/1.1 200"), "{p}");
        }
        for p in ["/api/tabs", "/mdeck/api/tabs", "/mdeck/api/push"] {
            assert!(get(p).starts_with("HTTP/1.1 200"), "{p}");
        }
        assert!(get("/mdeckx/api/tabs").starts_with("HTTP/1.1 404"));
    }

    /// 秘密のパスを通ったものは持ち主のアプリだけ、直に来たものはトークンだけで通す
    #[test]
    fn http_trusts_identity_only_through_the_secret_path() {
        let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("gate");
        let (sock, _) = fake_server(&d, |_| json!({"ok": true, "tabs": []}));
        fn me() -> Option<gateway::Who> {
            Some(gateway::Who {
                owner: Some("me@example.com".into()),
                host: Some("m.t.ts.net".into()),
                funnel: false,
            })
        }
        let ctx = Arc::new(Ctx {
            sock,
            base: "/mdeck".into(),
            token: None,
            gate: Some(Arc::new(gateway::Gate::new("s".repeat(64), me))),
            chats: Arc::new(Chats::new(d.join("chats"))),
            finder: transcript::Finder::new(d.join("claude"), d.join("codex")),
            push: Arc::new(push::Push::new(&d, d.join("vapid.pem"))),
        });
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let ctx = ctx.clone();
                std::thread::spawn(move || handle_conn(&ctx, c));
            }
        });
        let get = |path: &str, extra: &str| {
            let mut c = TcpStream::connect(addr).unwrap();
            write!(c, "GET {path} HTTP/1.1\r\nHost: m.t.ts.net\r\n{extra}\r\n").unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        let app = "X-MornDeck-App: 1\r\nTailscale-User-Login: me@example.com\r\n";
        let through = format!("/{}/api/info", "s".repeat(64));
        let r = get(&through, app);
        assert!(
            r.starts_with("HTTP/1.1 200") && r.contains("\"MornDeck\""),
            "{r}"
        );
        assert!(
            !r.to_lowercase().contains("access-control"),
            "CORS は返さない"
        );
        // 秘密のパスを通らなければ、身元を名乗っても通らない
        for p in ["/api/info", "/mdeck/api/info", "/wrong/api/info"] {
            let r = get(p, app);
            assert!(
                r.starts_with("HTTP/1.1 401") || r.starts_with("HTTP/1.1 404"),
                "{p} {r}"
            );
        }
        let other = app.replace("me@", "you@");
        for h in [
            "",
            other.as_str(),
            &format!("{app}Origin: https://evil.example\r\n"),
        ] {
            assert!(get(&through, h).starts_with("HTTP/1.1 403"), "{h}");
        }
        // トークンを作っていなければ、空のトークンでも通らない
        for p in ["/api/info", through.as_str()] {
            let r = get(p, "Authorization: Bearer \r\n");
            assert!(r.starts_with("HTTP/1.1 401"), "{p} {r}");
        }
    }

    /// pair は、動いている mdeck app が使っているトークンとパスを使う (別の既定のファイルを新しく作らない)
    #[test]
    fn pair_follows_the_running_app() {
        let d = tmp("pair");
        let sock = d.join("mdeck.sock").to_string_lossy().into_owned();
        let default = d.join("app/token");
        assert_eq!(Running::load(&sock), None);
        let (run, file) = pair_source(None, None, &default);
        assert_eq!(
            (run.base.as_str(), file.as_path()),
            ("/mdeck", default.as_path())
        );
        let saved = Running {
            addr: "127.0.0.1:18765".parse().unwrap(),
            base: "/x".into(),
            token_file: d.join("elsewhere/secret"),
        };
        saved.save(&sock).unwrap();
        assert_eq!(Running::load(&sock).as_ref(), Some(&saved));
        let (run, file) = pair_source(Running::load(&sock), None, &default);
        assert_eq!((run, file), (saved.clone(), saved.token_file.clone()));
        let (_, file) = pair_source(Some(saved), Some("/given".into()), &default);
        assert_eq!(file, Path::new("/given"));
    }

    /// 動いていない・トークンが違う・合っている、を見分ける
    #[test]
    fn probe_tells_a_wrong_token_from_a_stopped_app() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let mut rd = BufReader::new(c.try_clone().unwrap());
                let r = read_request(&mut rd);
                let ok = r.is_ok_and(|r| {
                    r.path == "/mdeck/api/tabs"
                        && r.headers
                            .get("authorization")
                            .is_some_and(|a| a == "Bearer good")
                });
                let code = if ok { "200 OK" } else { "401 Unauthorized" };
                let _ = write!(c, "HTTP/1.1 {code}\r\nContent-Length: 0\r\n\r\n");
            }
        });
        assert_eq!(probe(addr, "/mdeck", "good"), Probe::Accepted);
        assert_eq!(probe(addr, "/mdeck", "bad"), Probe::Rejected);
        let closed = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        assert_eq!(probe(closed, "/mdeck", "good"), Probe::Down);
    }

    #[test]
    fn finds_the_tailscale_serve_address() {
        let st = json!({
            "TCP": {"443": {"HTTPS": true}, "8443": {"HTTPS": true}},
            "Web": {
                "m.t.ts.net:443": {"Handlers": {
                    "/": {"Proxy": "http://127.0.0.1:3000"},
                    "/files": {"Path": "/srv"},
                    "/old": {"Proxy": "http://127.0.0.1:8765"},
                    "/mdeck": {"Proxy": "http://127.0.0.1:8765"}}},
                "m.t.ts.net:8443": {"Handlers": {"/": {"Proxy": "http://localhost:9000/"}}}}
        });
        let url = |port, base| serve_url(&st, port, base);
        assert_eq!(
            url(8765, "/mdeck").as_deref(),
            Some("https://m.t.ts.net/mdeck/")
        );
        assert_eq!(url(9000, "").as_deref(), Some("https://m.t.ts.net:8443/"));
        assert_eq!(url(3000, "/mdeck"), None, "別のサービス");
        assert_eq!(url(8765, "/other"), None);
        assert_eq!(serve_url(&json!({}), 8765, "/mdeck"), None);
    }

    /// QR は白地に黒で、四隅のうち 3 つの目印と 4 マスの余白がある
    #[test]
    fn qr_is_square_with_a_quiet_zone() {
        let t = qr_text(&format!(
            "https://m.t.ts.net/mdeck/#token={}",
            "a".repeat(64)
        ))
        .unwrap();
        let rows: Vec<String> = t
            .lines()
            .map(|l| {
                l.split('m')
                    .nth(1)
                    .unwrap()
                    .trim_end_matches("\x1b[0")
                    .to_string()
            })
            .collect();
        let w = rows[0].chars().count();
        assert!(
            w <= 80 && rows.len() == w.div_ceil(2),
            "{w} x {}",
            rows.len()
        );
        assert!(
            rows.iter()
                .all(|r| r.chars().count() == w && r.starts_with("    "))
        );
        assert!(rows[0].trim().is_empty() && rows[1].trim().is_empty());
        assert!(rows[2].starts_with("    █▀▀▀▀▀█") && rows[2].ends_with("█▀▀▀▀▀█    "));
    }
}
