//! mdeck サーバーに同梱する Web 画面と、ローカルソケットへの中継。
//! 同じ端末のブラウザと、Tailscale Serve を通った持ち主だけに応答する。

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::sys::{self, UnixStream};

pub(crate) mod gateway;
mod terminal;
mod transcript;
pub(crate) use transcript::{claude_question_pending, codex_completion};

const DEFAULT_PORT: u16 = 8765;
/// tailscale serve に出すパス
const BASE: &str = "/mdeck";
/// 同時に扱う接続の数。イベントの流れ (1 画面に 1 本) を含む
const MAX_CONNS: usize = 64;
const MAX_HEAD: usize = 16 << 10;
const MAX_BODY: usize = 1 << 20;
/// 1 つのタブの会話の記録の上限。超えたら古い半分を捨てる
const MAX_CHAT_FILE: u64 = 2 << 20;
/// 閉じたタブの会話の記録を消すまでの日数
const KEEP_CLOSED_DAYS: u64 = 7;
/// 入力の記録 (list_inputs) のうち、Web 画面から送ったものと同じとみなす時刻の差 (秒)
const SAME_INPUT_SECS: f64 = 5.0;

const INDEX_HTML: &str = include_str!("../../app/web/index.html");
const APP_JS: &str = include_str!("../../app/web/app.js");
const APP_CSS: &str = include_str!("../../app/web/app.css");
const ICON_SVG: &str = include_str!("../../app/web/icon.svg");

pub const HELP: &str = "\
usage: mdeck web [on | off]

  (none)  show the local address and the private URL if connected
  on      enable the private /mdeck route for your Tailscale account
  off     remove the Tailscale route and keep localhost
";

pub fn main(sock: &str, args: &[String]) -> std::io::Result<()> {
    let port = gateway::port();
    match args {
        [arg] if arg == "gateway" => return run_gateway(sock),
        [arg] if arg == "off" => return gateway::off(sock),
        [arg] if arg == "on" => {
            if !gateway::wanted(sock)
                || !gateway::read_who().is_some_and(|w| w.owner.is_some() && !w.funnel)
            {
                return Err(std::io::Error::other(
                    "Sign in to Tailscale and turn off Funnel first",
                ));
            }
            gateway::ensure_private_route(sock, port)?;
        }
        [] => {}
        [arg] if arg == "-h" || arg == "--help" => {
            print!("{HELP}");
            return Ok(());
        }
        _ => return Err(std::io::Error::other(HELP)),
    }
    println!("http://localhost:{port}/");
    if let Ok(status) = gateway::serve_status()
        && gateway::entry(&status, port, &gateway::secret(sock)?) == gateway::Entry::Ready
        && let Some(w) = gateway::read_who().filter(|w| !w.funnel && w.owner.is_some())
        && let Some(host) = w.host
        && status["TCP"]["443"]["HTTPS"] == true
        && status["Web"][format!("{host}:443")]["Handlers"]
            .get(BASE)
            .is_some()
    {
        println!("https://{host}{BASE}/");
    } else if !args.is_empty() {
        return Err(std::io::Error::other("Tailscale HTTPS is not ready"));
    }
    Ok(())
}

/// 待ち受けが空くまで待って (入れ替えの直後は前のものが残っている)、サーバーが終わるまで動く
fn run_gateway(sock: &str) -> std::io::Result<()> {
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        std::process::exit(0);
    });
    let addr = SocketAddr::from(([127, 0, 0, 1], gateway::port()));
    let gate = Arc::new(gateway::Gate::new(
        gateway::secret(sock)?,
        gateway::read_who,
    ));
    let listener = loop {
        match TcpListener::bind(addr) {
            Ok(l) => break l,
            Err(_) => std::thread::sleep(Duration::from_secs(1)),
        }
    };
    let g = gate.clone();
    std::thread::spawn(move || gateway::watch(&g, addr.port()));
    serve(sock, listener, gate)
}

fn app_dir(sock: &str) -> PathBuf {
    Path::new(sock).with_file_name("app")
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
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| std::io::Error::other("no system randomness"))?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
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

/// Web 画面が見た会話を、タブごとに 1 行 1 JSON で残す。
/// エージェントの返事は subscribe の done から、利用者の発言はWeb 画面からの送信と、サーバーの入力の記録 (list_inputs) から取る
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
            // 古い版で残した行も、詰め直すときに伏せる。
            let tail: String = keep[keep.len() / 2..]
                .iter()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .map(|value| format!("{}\n", crate::server::mask_json(&value)))
                .collect();
            let _ = std::fs::write(&p, tail);
        }
        if let Ok(mut f) =
            sys::private(std::fs::OpenOptions::new().create(true).append(true)).open(&p)
        {
            let _ = writeln!(f, "{}", crate::server::mask_json(msg));
        }
    }
    /// エージェントの返事を残す。同じ seq は 1 回だけ (subscribe と get_answer の両方から届く)
    fn record_answer(&self, event: &Value) {
        let Some(tab) = event["tab"]["id"].as_str() else {
            return;
        };
        let seq = event["seq"].as_u64().unwrap_or(0);
        let text = event["answer"].as_str().unwrap_or("");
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
        let time = event["tab"]["updated_at"].as_f64().unwrap_or_else(now);
        self.append(
            tab,
            &json!({"time": time, "role": "agent", "text": text, "seq": seq}),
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

/// Web 画面の記録とサーバーの入力の記録を、時刻の順に 1 本にする。
/// Web 画面から送った send・choose は両方に残るので、入力の記録の側を落とす。press_keys と、中身を伏せた入力は出さない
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
fn record_loop(sock: String, chats: Arc<Chats>) {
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
                if ev["event"] == "state" && ev["state"] == "done" {
                    chats.record_answer(&ev);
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
    let mut headers = HashMap::new();
    for line in lines.filter(|l| !l.is_empty()) {
        let Some((key, value)) = line.split_once(':') else {
            return Err((400, "bad header"));
        };
        let key = key.to_ascii_lowercase();
        if key.trim() != key
            || key == "transfer-encoding"
            || headers.insert(key, value.trim().to_string()).is_some()
        {
            return Err((400, "unsupported or duplicate header"));
        }
    }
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
base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn respond(
    w: &mut impl Write,
    status: u16,
    ctype: &str,
    body: &[u8],
    asset: Option<&str>,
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
    // 端末だけが文字ごとに色と幅を指定する。会話画面の制約は緩めない。
    let (policy, frame) = if asset == Some("/terminal.html") {
        (
            "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'",
            "SAMEORIGIN",
        )
    } else {
        (CSP, "DENY")
    };
    let cache = if asset.is_some() {
        "no-cache"
    } else {
        "no-store"
    };
    write!(
        w,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: {cache}\r\n\
         Content-Security-Policy: {policy}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\
         X-Frame-Options: {frame}\r\nConnection: close\r\n\r\n",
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
        None,
    )
}

fn err(code: &str, message: &str) -> Value {
    json!({"ok": false, "error": {"code": code, "message": message}})
}

fn static_file(path: &str) -> Option<(&'static str, &'static str)> {
    Some(match path {
        "/" | "/index.html" => ("text/html; charset=utf-8", INDEX_HTML),
        "/settings.css" => (
            "text/css; charset=utf-8",
            include_str!("../../app/web/settings.css"),
        ),
        "/settings.js" => (
            "text/javascript; charset=utf-8",
            include_str!("../../app/web/settings.js"),
        ),
        "/terminal.html" => (
            "text/html; charset=utf-8",
            include_str!("../../app/web/terminal.html"),
        ),
        "/terminal.js" => (
            "text/javascript; charset=utf-8",
            include_str!("../../app/web/terminal.js"),
        ),
        "/vendor/xterm.mjs" => (
            "text/javascript; charset=utf-8",
            include_str!("../../app/web/vendor/xterm.mjs"),
        ),
        "/vendor/xterm.css" => (
            "text/css; charset=utf-8",
            include_str!("../../app/web/vendor/xterm.css"),
        ),
        "/tab-list.js" => (
            "text/javascript; charset=utf-8",
            include_str!("../../app/web/tab-list.js"),
        ),
        "/app.js" => ("text/javascript; charset=utf-8", APP_JS),
        "/app.css" => ("text/css; charset=utf-8", APP_CSS),
        "/icon.svg" => ("image/svg+xml", ICON_SVG),
        _ => return None,
    })
}

pub(crate) struct Ctx {
    pub sock: String,
    /// Tailscale の身元で通す (サーバーと一緒に動くとき)
    pub gate: Option<Arc<gateway::Gate>>,
    terminals: terminal::Connections,
    pub chats: Arc<Chats>,
    pub finder: transcript::Finder,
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

/// Web 画面から開いたタブの owner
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

/// 会話の id はサーバーが 2 秒ごとに保存する tabs.json から取る
fn saved_tabs(ctx: &Ctx) -> Option<Vec<Value>> {
    let mut saved: Value = serde_json::from_str(
        &std::fs::read_to_string(Path::new(&ctx.sock).with_file_name("tabs.json")).ok()?,
    )
    .ok()?;
    saved["tabs"].as_array_mut().map(std::mem::take)
}

fn agent_transcript(ctx: &Ctx, tab: &str) -> Option<Vec<Value>> {
    let saved = saved_tabs(ctx)?;
    let t = saved.iter().find(|t| t["id"] == tab)?;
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
        // 旧クライアントの認証方式は受け付けない。
        ("GET", "/api/info") => (
            200,
            json!({"ok": true, "name": "MornDeck", "version": env!("CARGO_PKG_VERSION"), "api": 2}),
        ),
        ("POST", "/api/settings") => {
            let mut v = match body_json(req) {
                Ok(v) if v.is_object() => v,
                _ => return (400, err("invalid", "expected settings object")),
            };
            v["cmd"] = json!("app_settings");
            relay(call(sock, &v))
        }
        ("GET", "/api/tabs") => relay(call(sock, &json!({"cmd": "list_tabs", "usage": true})).map(
            |mut v| {
                if let Some(tabs) = v["tabs"].as_array_mut() {
                    let mut saved = None;
                    for t in tabs {
                        let id = t["id"].as_str().unwrap_or("").to_string();
                        t["last"] = ctx.chats.read(&id).pop().unwrap_or(Value::Null);
                        // 非同期の質問中も作業は続く。端末の確認待ち (waiting) に変えない。
                        if t["state"] == "working"
                            && t["agent"] == "codex"
                            && let Some(row) = saved
                                .get_or_insert_with(|| saved_tabs(ctx).unwrap_or_default())
                                .iter()
                                .find(|row| row["id"] == id && row["agent"] == "codex")
                            && let Some(session) = row["session"].as_str()
                            && let Some(time) = ctx.finder.question_time(session)
                        {
                            t["question_at"] = json!(time);
                        }
                    }
                }
                v
            },
        )),
        // 開いた会話。get_answer はタブを既読にする (画面でタブを見たときと同じ)
        ("GET", "/api/chat") => {
            let tab = match req.query.get("tab").filter(|t| valid_tab_id(t)) {
                Some(t) => t.clone(),
                None => return (400, err("invalid", "tab (the tab id) is required")),
            };
            let ans = match call(
                sock,
                &json!({"cmd": "get_answer", "tab": tab, "shell_chat": true}),
            ) {
                Ok(v) if v["ok"] == true => v,
                Ok(v) => return (status_of(&v), v),
                Err(e) => return (503, err("server_down", &e)),
            };
            // フックのない質問でも、選択中の番号付きメニューならGUIから回答できる。
            let mut ans = ans;
            if ans["state"] == "working"
                && ans["tab"]["agent"].is_string()
                && ans["options"].as_array().is_some_and(|opts| {
                    opts.len() >= 2
                        && opts
                            .iter()
                            .any(|o| o["selected"] == true && o["numbered"] == true)
                })
            {
                ans["state"] = json!("waiting");
                ans["tab"]["state"] = json!("waiting");
                if ans["question"].is_null() {
                    ans["question"] = json!({"tool":"request_user_input"});
                }
            }
            if ans["state"] == "done" {
                ctx.chats.record_answer(&ans);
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
            let messages = if let Some(shell) = ans["shell"].as_array() {
                let mut own = ctx.chats.read(&tab);
                own.extend_from_slice(shell);
                merge_history(own, &inputs)
            } else {
                match agent_transcript(ctx, &tab) {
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
                }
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
                &json!({"cmd": "send", "tab": tab, "text": text, "wait": false, "follow_up": v["follow_up"] == true, "force": v["force"] == true}),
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
                &json!({"cmd": "choose", "tab": tab, "n": n, "expected_label": v["label"], "wait": false}),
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
        // 新しいタブ。Web 画面から開いたタブは owner を APP_OWNER にし、AutoYes は明示されたときだけ有効にする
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
                "auto_yes": v["auto_yes"].as_bool().unwrap_or(false)});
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
        ("POST", action @ ("/api/close" | "/api/update")) => {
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
            if action == "/api/update" {
                let (Some(name), Some(owner), Some(auto_yes)) = (
                    v["name"].as_str(),
                    v["owner"].as_str(),
                    v["auto_yes"].as_bool(),
                ) else {
                    return (400, err("invalid", "name, owner and auto_yes are required"));
                };
                return relay(call(
                    sock,
                    &json!({"cmd":"update_tab","tab":tab,"name":name.trim(),"owner":owner.trim(),"auto_yes":auto_yes}),
                ));
            }
            relay(call(sock, &json!({"cmd": "close_tab", "tab": tab})))
        }
        (
            _,
            "/api/tabs" | "/api/chat" | "/api/send" | "/api/choose" | "/api/interrupt"
            | "/api/answer" | "/api/folders" | "/api/open" | "/api/close" | "/api/update",
        ) => (405, err("invalid", "method not allowed")),
        _ => (404, err("not_found", "no such endpoint")),
    }
}

/// subscribe を 1 行 1 JSON で流す。
/// 何も起きなくても 20 秒おきに空の行を送り、切れた接続に気付けるようにする
fn stream_events(sock: &str, w: &mut impl Write) -> std::io::Result<()> {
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

/// 同じマシンの別ユーザーに端末操作を許さない。接続中のブラウザ側のソケットを照合する。
#[cfg(target_os = "macos")]
fn local_owner(peer: SocketAddr, local: SocketAddr) -> bool {
    // SAFETY: getuid に引数は無い。
    let uid = unsafe { libc::getuid() };
    let endpoint = format!("n{peer}->{local}");
    std::process::Command::new("/usr/sbin/lsof")
        .args([
            "-nP",
            "-a",
            "-u",
            &uid.to_string(),
            &format!("-iTCP:{}", peer.port()),
            "-sTCP:ESTABLISHED",
            "-Fn",
        ])
        .output()
        .is_ok_and(|out| {
            out.status.success()
                && String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .any(|line| line == endpoint)
        })
}

#[cfg(target_os = "linux")]
fn local_owner(peer: SocketAddr, local: SocketAddr) -> bool {
    let endpoint = |addr: SocketAddr| format!("0100007F:{:04X}", addr.port());
    // SAFETY: getuid に引数は無い。
    let uid = unsafe { libc::getuid() }.to_string();
    std::fs::read_to_string("/proc/net/tcp").is_ok_and(|table| {
        table.lines().any(|line| {
            let cols: Vec<_> = line.split_whitespace().collect();
            cols.len() > 7
                && cols[1] == endpoint(peer)
                && cols[2] == endpoint(local)
                && cols[7] == uid
        })
    })
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn local_owner(_: SocketAddr, _: SocketAddr) -> bool {
    // 利用者を照合できない環境は Tailscale の本人確認を使う。
    false
}

fn handle_conn(ctx: &Ctx, mut conn: TcpStream) -> std::io::Result<()> {
    conn.set_read_timeout(Some(Duration::from_secs(15)))?;
    conn.set_write_timeout(Some(Duration::from_secs(30)))?;
    let local = conn.local_addr()?;
    let mut req = match read_request(&mut BufReader::new(&conn)) {
        Ok(r) => r,
        Err((status, msg)) => return respond_json(&mut conn, status, &err("invalid", msg)),
    };
    let forwarded = ctx.gate.as_deref().filter(|g| {
        let (head, rest) = req.path[1..]
            .split_once('/')
            .unwrap_or((&req.path[1..], ""));
        if !same_token(head, &g.secret) {
            return false;
        }
        req.path = format!("/{rest}");
        true
    });
    let header = |k: &str| req.headers.get(k).map(String::as_str);
    let host = header("host").unwrap_or("").to_ascii_lowercase();
    let origin = if let Some(gate) = forwarded {
        if let Err((status, code, msg)) = gate.check(&req.headers) {
            return respond_json(&mut conn, status, &err(code, msg));
        }
        format!("https://{}", host.strip_suffix(":443").unwrap_or(&host))
    } else {
        if (host != format!("localhost:{}", local.port()) && host != local.to_string())
            || req
                .headers
                .keys()
                .any(|k| k.starts_with("tailscale-") || k.starts_with("x-forwarded-"))
        {
            return respond_json(
                &mut conn,
                403,
                &err("wrong_host", "use localhost or the private Tailscale URL"),
            );
        }
        format!("http://{host}")
    };
    // tailscale serve は頭を外して渡す。直に /mdeck/... で来たときも同じに扱う
    if req.path == BASE {
        req.path = "/".into();
    } else if let Some(rest) = req.path.strip_prefix(BASE).filter(|r| r.starts_with('/')) {
        req.path = rest.to_string();
    }
    if let Some((ctype, body)) = static_file(&req.path) {
        if req.method != "GET" && req.method != "HEAD" {
            return respond_json(&mut conn, 405, &err("invalid", "method not allowed"));
        }
        // 末尾が / の無い /mdeck で開かれても読めるよう、画面の参照は絶対パスにする
        let body = body.replace("{{BASE}}", &format!("{BASE}/"));
        return respond(&mut conn, 200, ctype, body.as_bytes(), Some(&req.path));
    }
    if !req.path.starts_with("/api/") {
        return respond_json(&mut conn, 404, &err("not_found", "not found"));
    }
    // ページの表示には不要なヘッダーを API には必須とする。CORS は許可しない。
    if header("x-morndeck-web") != Some("1")
        || header("authorization").is_some()
        || header("sec-fetch-site").is_some_and(|site| site != "same-origin")
        || header("origin").is_some_and(|value| value != origin)
        || (req.method == "POST"
            && (header("origin") != Some(origin.as_str())
                || header("content-type").and_then(|h| h.split(';').next())
                    != Some("application/json")))
    {
        return respond_json(
            &mut conn,
            403,
            &err("wrong_origin", "open the MornDeck page directly"),
        );
    }
    if forwarded.is_none() && !local_owner(conn.peer_addr()?, local) {
        return respond_json(
            &mut conn,
            403,
            &err("not_owner", "open as the server user or use Tailscale"),
        );
    }
    if req.method == "POST" && req.path == "/api/terminal" {
        return terminal::handle(ctx, &req, conn);
    }
    if req.path == "/api/events" && req.method == "GET" {
        return stream_events(&ctx.sock, &mut conn);
    }
    let (status, v) = handle_api(ctx, &req);
    respond_json(&mut conn, status, &v)
}

fn serve(sock: &str, listener: TcpListener, gate: Arc<gateway::Gate>) -> std::io::Result<()> {
    let chats = Arc::new(Chats::new(app_dir(sock).join("chats")));
    {
        let (sock, chats) = (sock.to_string(), chats.clone());
        std::thread::spawn(move || record_loop(sock, chats));
    }
    let ctx = Arc::new(Ctx {
        terminals: Default::default(),
        sock: sock.to_string(),
        gate: Some(gate),
        chats,
        finder: transcript::Finder::new(
            crate::hooks::agent_dir("claude"),
            crate::hooks::agent_dir("codex"),
        ),
    });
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
        let d = std::env::temp_dir().join(format!("mdeck-web-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn token_is_created_private_and_compared_exactly() {
        let d = tmp("token");
        let p = d.join("app/serve-path");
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
        assert_ne!(load_or_create_token(&d.join("second")).unwrap(), t);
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

    /// Web 画面から送ったものは、サーバーの入力の記録と二重に出さない。端末で打った行は出す。伏せた入力と press_keys は出さない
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
    fn chat_masks_saved_copy_without_changing_history_deduplication() {
        let d = tmp("private-chats");
        let c = Chats::new(d.join("chats"));
        let tab = "k3x9q2ab";
        let text = "password: sample\nKeep this.";
        let msg = json!({"time":100.0,"source":"app","role":"user","kind":"send","text":text,
                         "extra":{"token":"short"},"session":"abcd1234-ef56-7890-abcd-0123456789ab"});
        c.append(tab, &msg);
        let event = json!({"tab":{"id":tab,"updated_at":200.0},"seq":1,"answer":"Bearer sample"});
        c.record_answer(&event);
        Chats::new(d.join("chats")).record_answer(&event);
        let own = c.read(tab);
        std::fs::remove_dir_all(d).unwrap();
        assert_eq!(own.len(), 2);
        assert_eq!(own[0]["text"], "password: ***\nKeep this.");
        assert_eq!(own[0]["extra"]["token"], "***");
        assert_eq!(own[0]["session"], msg["session"]);
        assert_eq!(own[1]["text"], "Bearer ***");
        assert_eq!(own[1]["seq"], 1);
        assert_eq!(msg["text"], text);
        assert_eq!(event["answer"], "Bearer sample");
        assert_eq!(merge_history(own.clone(), &[]), own);
        let inputs = [json!({"time":100.4,"kind":"send","text":"password: *** Keep this."})];
        assert_eq!(merge_history(own.clone(), &inputs), own);
    }

    #[test]
    fn chat_compaction_masks_the_old_rows_it_rewrites() {
        let dir = tmp("chat-compact");
        let c = Chats::new(dir.clone());
        let tab = "k3x9q2ab";
        let old = json!({"seq":17,"text":"password: old"});
        let filler = json!({"text":"あ".repeat(MAX_CHAT_FILE as usize / 3 + 1)});
        std::fs::write(c.path(tab).unwrap(), format!("{filler}\n{old}\n")).unwrap();
        c.append(tab, &json!({"seq":18,"text":"new"}));
        let saved = c.read(tab);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(
            saved,
            [
                json!({"seq":17,"text":"password: ***"}),
                json!({"seq":18,"text":"new"})
            ]
        );
    }

    #[test]
    fn answers_are_recorded_once_per_seq() {
        let d = tmp("chats");
        let c = Chats::new(d.join("chats"));
        let answer = |id, seq, text| json!({"tab":{"id":id},"seq":seq,"answer":text});
        c.record_answer(&answer("k3x9q2ab", 1, "one"));
        c.record_answer(&answer("k3x9q2ab", 1, "one"));
        c.record_answer(&answer("k3x9q2ab", 2, "two"));
        c.record_answer(&answer("k3x9q2ab", 0, "ignored"));
        c.record_answer(&answer("../evil", 1, "ignored"));
        // 別のプロセス (起動し直したWeb 画面) でも、記録済みの seq は足さない
        let c2 = Chats::new(d.join("chats"));
        c2.record_answer(&answer("k3x9q2ab", 2, "two"));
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
                json!({"ok": true, "tabs": [{"id": "k3x9q2ab", "name": "work", "state": "done"}],
                    "usage": if r["usage"] == true {json!([{"name":"Codex","used":29}])} else {Value::Null}})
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
            terminals: Default::default(),
            sock,
            gate: None,
            chats: Arc::new(Chats::new(d.join("chats"))),
            finder: transcript::Finder::new(d.join("claude"), d.join("codex")),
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
        assert_eq!(v["usage"][0]["used"], 29);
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
            terminals: Default::default(),
            sock,
            gate: None,
            chats: Arc::new(Chats::new(d.join("chats"))),
            finder: transcript::Finder::new(d.join("claude"), d.join("codex")),
        };
        let last = || seen.lock().unwrap().last().unwrap().clone();
        assert_eq!(
            handle_api(&ctx, &req("POST", "/api/console", json!({}))).0,
            404
        );
        let mut change = json!({"tab":"bot00001","name":"new","owner":"work","auto_yes":false});
        assert_eq!(
            handle_api(&ctx, &req("POST", "/api/update", change.clone())).0,
            409
        );
        change["confirm"] = json!("bot-work");
        assert_eq!(handle_api(&ctx, &req("POST", "/api/update", change)).0, 200);
        assert_eq!(
            last(),
            json!({"cmd":"update_tab","tab":"bot00001","name":"new","owner":"work","auto_yes":false})
        );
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
            (
                Some("open_tab"),
                Some("codex"),
                Some(APP_OWNER),
                Some(false)
            )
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
        // 閉じる: Web 画面と持ち主の無いタブはそのまま、ほかの bot のタブは名前で確かめたときだけ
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

    /// サーバーの tabs.json に会話の id があれば、発言と返事はエージェントの記録から全文を出す。選択肢への答えはWeb 画面の記録から足す
    #[test]
    fn web_exposes_async_questions_without_selecting_or_blocking_the_tab() {
        let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("async");
        let (sock, seen) = fake_server(&d, |r| match r["cmd"].as_str().unwrap() {
            "list_tabs" => {
                json!({"ok":true,"tabs":[{"id":"ab12","agent":"codex","state":"working"}]})
            }
            "get_answer" => json!({"ok":true,"tab":{"id":"ab12"},"state":"working"}),
            "list_inputs" => json!({"ok":true,"inputs":[]}),
            _ => json!({"ok":false}),
        });
        std::fs::write(
            d.join("tabs.json"),
            json!({"tabs":[{"id":"ab12","agent":"codex","session":"demo"}]}).to_string(),
        )
        .unwrap();
        let dir = d.join("codex/sessions");
        std::fs::create_dir_all(&dir).unwrap();
        let q = json!({"type":"response_item","timestamp":"2026-12-14T15:00:00Z","payload":{
            "type":"function_call","name":"request_user_input_async","call_id":"call",
            "arguments":json!({"questions":[{"title":"どちら？","options":["赤","青"]}]}).to_string()}});
        let ack = json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"call","output":"{\"accepted\":true}"}});
        std::fs::write(dir.join("rollout-now-demo.jsonl"), format!("{q}\n{ack}\n")).unwrap();
        let ctx = Ctx {
            terminals: Default::default(),
            sock,
            gate: None,
            chats: Arc::new(Chats::new(d.join("chats"))),
            finder: transcript::Finder::new(d.join("claude"), d.join("codex")),
        };
        let (_, tabs) = handle_api(&ctx, &req("GET", "/api/tabs", Value::Null));
        assert_eq!(tabs["tabs"][0]["question_at"], 1797260400.0);
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (_, chat) = handle_api(&ctx, &req("GET", "/api/chat?tab=ab12", Value::Null));
        assert_eq!(chat["state"], "working");
        assert!(chat["options"].is_null());
        assert_eq!(chat["messages"][0]["text"], "どちら？");
        assert_eq!(chat["messages"][0]["suggestions"], json!(["赤", "青"]));
    }

    #[test]
    fn chat_uses_the_agent_transcript() {
        let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("transcript");
        let (sock, _) = fake_server(&d, |r| match r["cmd"].as_str().unwrap() {
            "get_answer" => {
                json!({"ok": true, "tab": {"id": "k3x9q2ab", "updated_at": 1797260410.0}, "state": "done", "seq": 9, "answer": "short"})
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
            terminals: Default::default(),
            sock,
            gate: None,
            chats: Arc::new(Chats::new(d.join("chats"))),
            finder: transcript::Finder::new(d.join("claude"), d.join("codex")),
        };
        ctx.chats.append("k3x9q2ab", &json!({"time": 1797260405.0, "role": "user", "kind": "choose", "text": "Yes", "source": "app"}));
        let (_, v) = handle_api(&ctx, &req("GET", "/api/chat?tab=k3x9q2ab", Value::Null));
        // 中継が見逃した回答も、会話を開いた時刻ではなく完了時刻で記録する。
        assert_eq!(ctx.chats.read("k3x9q2ab")[1]["time"], 1797260410.0);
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
    fn web_checks_host_origin_identity_and_browser_requests() {
        let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let d = tmp("browser");
        let (sock, seen) = fake_server(&d, |_| json!({"ok":true,"tabs":[]}));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let ctx = Ctx {
            terminals: Default::default(),
            sock,
            gate: Some(Arc::new(gateway::Gate::new("forward".into(), || {
                Some(gateway::Who {
                    owner: Some("owner".into()),
                    host: Some("pc.t.ts.net".into()),
                    funnel: false,
                })
            }))),
            chats: Arc::new(Chats::new(d.join("chats"))),
            finder: transcript::Finder::new(d.join("claude"), d.join("codex")),
        };
        let local = format!("localhost:{}", addr.port());
        let probe = |method: &str, path: &str, host: &str, extra: &str, expected: u16| {
            let mut browser = TcpStream::connect(addr).unwrap();
            let (server, _) = listener.accept().unwrap();
            write!(
                browser,
                "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{extra}\r\n"
            )
            .unwrap();
            handle_conn(&ctx, server).unwrap();
            let mut response = String::new();
            browser.read_to_string(&mut response).unwrap();
            assert!(
                response.starts_with(&format!("HTTP/1.1 {expected} ")),
                "{method} {path} expected {expected}"
            );
            assert!(
                !response
                    .to_lowercase()
                    .contains("access-control-allow-origin")
            );
            response
        };
        let web = "X-MornDeck-Web: 1\r\n";
        let owner = "Tailscale-User-Login: owner\r\n";
        let remote = "pc.t.ts.net";
        let via = format!("{web}{owner}");
        for path in ["/", "/mdeck", "/mdeck/", "/mdeck/index.html"] {
            let page = probe("GET", path, &local, "", 200);
            assert!(
                page.contains("src=\"/mdeck/app.js\"") && page.contains("frame-ancestors 'none'")
            );
        }
        for file in [
            "app.js",
            "tab-list.js",
            "app.css",
            "terminal.js",
            "settings.js",
            "settings.css",
            "icon.svg",
        ] {
            probe("GET", &format!("/mdeck/{file}"), &local, "", 200);
        }
        let terminal = probe("GET", "/mdeck/terminal.html", &local, "", 200);
        assert!(terminal.contains("frame-ancestors 'self'"));
        assert!(terminal.contains("script-src 'self';"));
        probe("POST", "/forward/api/terminal", remote, &via, 403);
        probe(
            "POST",
            "/forward/api/terminal",
            remote,
            &format!("{via}Origin: https://other.test\r\nContent-Type: application/json\r\n"),
            403,
        );
        probe(
            "POST",
            "/forward/api/terminal",
            remote,
            &format!("{via}Origin: https://{remote}\r\nContent-Type: application/json\r\n"),
            400,
        );
        probe("GET", "/mdeck/api/tabs", "evil.test", web, 403);
        probe("GET", "/api/tabs", &local, "", 403);
        probe(
            "GET",
            "/api/tabs",
            &local,
            &format!("{web}Authorization: Bearer old\r\n"),
            403,
        );
        probe("GET", "/api/tabs", &local, &via, 403);
        probe("GET", "/api/tabs", remote, &via, 403);
        probe("GET", "/forward/", remote, "", 403);
        probe("GET", "/forward/", remote, owner, 200);
        probe(
            "GET",
            "/forward/api/tabs",
            remote,
            &format!("{web}Tailscale-User-Login: other\r\n"),
            403,
        );
        probe(
            "GET",
            "/forward/api/events",
            remote,
            &format!("{via}Origin: null\r\n"),
            403,
        );
        probe(
            "GET",
            "/forward/api/tabs",
            remote,
            &format!("{via}Sec-Fetch-Site: cross-site\r\n"),
            403,
        );
        probe("OPTIONS", "/api/send", &local, "", 403);
        for origin in ["", "Origin: null\r\n", "Origin: https://other.test\r\n"] {
            probe(
                "POST",
                "/forward/api/send",
                remote,
                &format!("{via}{origin}Content-Type: application/json\r\n"),
                403,
            );
        }
        probe(
            "POST",
            "/forward/api/send",
            remote,
            &format!("{via}Origin: https://{remote}\r\nContent-Type: text/plain\r\n"),
            403,
        );
        assert!(seen.lock().unwrap().is_empty());
        probe("GET", "/forward/api/tabs", remote, &via, 200);
        probe(
            "POST",
            "/forward/api/send",
            remote,
            &format!("{via}Origin: https://{remote}\r\nContent-Type: application/json\r\n"),
            400,
        );
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        probe("GET", "/mdeck/api/tabs", &local, web, 200);
    }
}
