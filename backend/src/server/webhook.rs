use super::*;

pub(super) fn webhooks_path(sock: &str) -> std::path::PathBuf {
    std::path::Path::new(sock).with_file_name("webhooks.json")
}

/// 全体の webhooks.json は配列のまま残し、owner ごとの分は別ファイルに置く (既存の登録と旧版を壊さない)
pub(super) fn owner_webhooks_path(sock: &str) -> std::path::PathBuf {
    std::path::Path::new(sock).with_file_name("owner_webhooks.json")
}

pub(super) fn load_owner_webhooks(sock: &str) -> serde_json::Map<String, Value> {
    let v: Value = std::fs::read_to_string(owner_webhooks_path(sock))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    v.as_object()
        .into_iter()
        .flatten()
        .filter_map(|(o, list)| {
            let hooks: Vec<Value> = list
                .as_array()?
                .iter()
                .filter_map(|h| parse_webhook(h).ok())
                .collect();
            (!hooks.is_empty()).then(|| (o.clone(), json!(hooks)))
        })
        .collect()
}

/// `"https://..."` か `{"url": "https://...", "headers": {"X-Key": "..."}}`。
pub(super) fn parse_webhook(v: &Value) -> Result<Value, String> {
    let (url, headers) = match v {
        Value::String(u) => (u.as_str(), json!({})),
        Value::Object(o) => (
            o.get("url").and_then(Value::as_str).unwrap_or(""),
            o.get("headers").cloned().unwrap_or(json!({})),
        ),
        _ => return Err(format!("a webhook is a URL or {{url, headers}}: {v}")),
    };
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(format!("not an http(s) URL: {url}"));
    }
    // 画面に出すので、空白と制御文字 (エスケープ列) は入れさせない
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("a URL cannot contain whitespace or control characters".into());
    }
    let Some(h) = headers.as_object() else {
        return Err("headers must be an object".into());
    };
    for (k, val) in h {
        let ok_name = !k.is_empty()
            && k.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        let ok_val = val.as_str().is_some_and(|v| !v.contains(['\r', '\n']));
        if !ok_name || !ok_val {
            return Err(format!("invalid header: {k}"));
        }
    }
    Ok(json!({"url": url, "headers": headers}))
}

pub(super) fn load_webhooks(sock: &str) -> Vec<Value> {
    let list: Vec<Value> = std::fs::read_to_string(webhooks_path(sock))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    list.iter().filter_map(|v| parse_webhook(v).ok()).collect()
}

/// 届いたかを後から追えるよう webhook.log に結果を残す。URL の末尾 (通知先ごとの ID) とヘッダーは残さない
/// 送り直すまでの間 (1 回目の失敗から 5 秒・15 秒・45 秒後)
pub(super) const RETRY_DELAYS: [u64; 3] = [5, 15, 45];

/// 通知ごとの識別子。送り直しても同じなので、受け手は二重に届いたものを見分けられる
pub(super) fn event_id() -> String {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{t:x}-{}-{n}", std::process::id())
}

/// 通知先ごとに別のスレッドで送る (送り直しを待つ間も、ほかの通知やタブは止めない)
pub(super) fn post_webhooks(sock: &str, hooks: &[Value], body: &Value) {
    let mut body = body.clone();
    if body["event_id"].is_null() {
        body["event_id"] = json!(event_id());
    }
    for hook in hooks {
        let (sock, hook, body) = (sock.to_string(), hook.clone(), body.clone());
        std::thread::spawn(move || {
            deliver(&sock, &hook, body, &RETRY_DELAYS.map(Duration::from_secs))
        });
    }
}

/// つながらない・時間切れ (HTTP 0) と 5xx のときだけ、間を空けて送り直す。attempt は何回目か (1 から)
pub(super) fn deliver(sock: &str, hook: &Value, mut body: Value, delays: &[Duration]) -> Value {
    let mut r = Value::Null;
    for attempt in 0..=delays.len() {
        if attempt > 0 {
            std::thread::sleep(delays[attempt - 1]);
        }
        body["attempt"] = json!(attempt + 1);
        r = post_webhook(sock, hook, &body);
        let http = r["http"].as_u64().unwrap_or(0);
        if http != 0 && !(500..600).contains(&http) {
            break;
        }
    }
    r
}

/// 1 件 POST して終わるまで待つ。結果 {url (末尾は伏せる), http, error} を返し、webhook.log にも残す
pub(super) fn post_webhook(sock: &str, hook: &Value, body: &Value) -> Value {
    let url = hook["url"].as_str().unwrap_or("");
    let shown = mask_url(url);
    // URL とヘッダー (どちらも鍵のことがある) は引数に書くと ps で見えるので、本人だけが読めるファイルで渡す (curl の -K)
    let quote = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let mut config = format!("url = \"{}\"\n", quote(url));
    for (k, v) in hook["headers"].as_object().into_iter().flatten() {
        config += &format!(
            "header = \"{}: {}\"\n",
            quote(k),
            quote(v.as_str().unwrap_or(""))
        );
    }
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let config_file = std::path::Path::new(sock)
        .with_file_name(format!("webhook-curl-{}-{n}", std::process::id()));
    let written = {
        crate::sys::private(
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true),
        )
        .open(&config_file)
        .and_then(|mut f| f.write_all(config.as_bytes()))
    };
    let out = written.and_then(|_| {
        std::process::Command::new(crate::sys::CURL)
            .args([
                "-q",
                "-sS",
                "-m",
                "10",
                "-o",
                crate::sys::DEV_NULL,
                "-w",
                "%{http_code}",
                "-X",
                "POST",
                "-H",
                "Content-Type: application/json",
                "--data-binary",
                "@-",
                "-K",
            ])
            .arg(&config_file)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .and_then(|mut c| {
                if let Some(mut i) = c.stdin.take() {
                    let _ = i.write_all(body.to_string().as_bytes());
                }
                c.wait_with_output()
            })
    });
    let _ = std::fs::remove_file(&config_file);
    let (http, error) = match out {
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
            (
                String::from_utf8_lossy(&o.stdout)
                    .parse::<u16>()
                    .unwrap_or(0),
                (!o.status.success())
                    .then(|| format!("curl {}: {err}", o.status.code().unwrap_or(-1))),
            )
        }
        Err(e) => (0, Some(format!("curl: {e}"))),
    };
    // server_started はタブを持たず、owner は通知の直下にある。
    let owner = body["tab"].get("owner").unwrap_or(&body["owner"]);
    append_log(
        &std::path::Path::new(sock).with_file_name("webhook.log"),
        &format!(
            "tab={} owner={} event={} state={} seq={} url={shown} http={http} err={}",
            body["tab"]["id"],
            owner,
            body["event"],
            body["state"],
            body["seq"],
            error.as_deref().unwrap_or("")
        ),
    );
    let r = json!({"url": shown, "http": http, "error": error});
    log_event(
        sock,
        "webhook",
        &json!({"tab": body["tab"]["id"], "owner": owner, "event_id": body["event_id"], "seq": body["seq"], "event": body["event"], "state": body["state"], "result": r}),
    );
    r
}

/// URL はホストまでを残して伏せる (パスやクエリ、user:pass@ はそれ自体が鍵のことがある)
pub(super) fn mask_url(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |x| x.1);
    format!("{scheme}://{host}/…")
}

/// 平文で届く通知先 (自分の Mac 以外への http://)。回答の本文とヘッダーの鍵が暗号化されずに流れる
pub(super) fn plain_http(url: &str) -> bool {
    let local = |rest: &str| {
        ["localhost", "127.0.0.1", "[::1]"].iter().any(|h| {
            rest.strip_prefix(h)
                .is_some_and(|after| after.is_empty() || after.starts_with(['/', ':']))
        })
    };
    url.strip_prefix("http://").is_some_and(|rest| !local(rest))
}

/// 何が起きたかを events.log (ソケットと同じフォルダ) に残す。止まったときなどに後から追えるように。
/// API の呼び出しと結果・フック・状態の変化・自動 Yes・webhook・設定の変更・起動し直し。10MB を超えたら events.log.1 へ回す (append_log)
pub(super) fn log_event(sock: &str, what: &str, v: &Value) {
    if sock.is_empty() {
        return;
    }
    append_log(
        &std::path::Path::new(sock).with_file_name("events.log"),
        &format!("{what} {}", brief(v)),
    );
}

/// ログ用に縮める。ヘッダー (Authorization など) の値と URL の末尾は伏せ、長い文字列は切る
pub(super) fn brief(v: &Value) -> Value {
    match v {
        Value::String(s) if s.chars().count() > 300 => Value::String(format!(
            "{}…({} chars)",
            s.chars().take(300).collect::<String>(),
            s.chars().count()
        )),
        Value::Array(a) => Value::Array(a.iter().map(brief).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| {
                    let x = match (k.as_str(), x) {
                        ("headers", Value::Object(h)) => Value::Object(
                            h.keys().map(|k| (k.clone(), json!("<hidden>"))).collect(),
                        ),
                        ("url", Value::String(u)) => json!(mask_url(u)),
                        _ => brief(x),
                    };
                    (k.clone(), x)
                })
                .collect(),
        ),
        _ => v.clone(),
    }
}

pub(super) fn rotate_log(path: &std::path::Path) {
    if path.metadata().is_ok_and(|m| m.len() > 10 << 20) {
        let _ = std::fs::rename(path, path.with_extension("log.1"));
    }
}

/// 時刻を付けて 1 行足す。10MB を超えたら <名前>.log.1 へ回す
pub(crate) fn append_log(path: &std::path::Path, line: &str) {
    rotate_log(path);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        // 1 回で書く (分けて書くと、同時に書いた行が混ざる)
        let _ = f.write_all(format!("{} {line}\n", now_secs()).as_bytes());
    }
}
