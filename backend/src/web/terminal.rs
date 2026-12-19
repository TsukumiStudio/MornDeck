//! 端末クライアントと同じ attach 接続。ブラウザには画面だけを流し、入力は同じ接続へ順に書く。
use super::*;
use crate::server::{IN_INPUT, IN_RESIZE};
use std::io;
use std::net::Shutdown;

type Writer = Arc<Mutex<UnixStream>>;
pub(super) type Connections = Mutex<HashMap<String, Writer>>;

fn size(v: &Value) -> Option<(u16, u16)> {
    let cols = v["cols"].as_u64()?;
    let rows = v["rows"].as_u64()?;
    if !(20..=400).contains(&cols) || !(6..=160).contains(&rows) {
        return None;
    }
    Some((cols as u16, rows as u16))
}

fn frame(v: &Value) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    if v.get("cols").is_some() || v.get("rows").is_some() {
        let (cols, rows) = size(v)?;
        data.push(IN_RESIZE);
        data.extend(cols.to_be_bytes());
        data.extend(rows.to_be_bytes());
    }
    if let Some(text) = v["text"].as_str() {
        if text.len() > 64 * 1024 {
            return None;
        }
        if !text.is_empty() {
            data.push(IN_INPUT);
            data.extend((text.len() as u32).to_be_bytes());
            data.extend(text.as_bytes());
        }
    }
    (!data.is_empty()).then_some(data)
}

pub(super) fn handle(ctx: &Ctx, req: &Request, mut conn: TcpStream) -> io::Result<()> {
    let Ok(v) = body_json(req) else {
        return respond_json(&mut conn, 400, &err("invalid", "expected JSON"));
    };
    if v["action"] == "attach" {
        let Some((cols, rows)) = size(&v) else {
            return respond_json(&mut conn, 400, &err("invalid", "invalid size"));
        };
        let Ok(mut screen) = UnixStream::connect(&ctx.sock) else {
            return respond_json(&mut conn, 503, &err("server_down", "server unavailable"));
        };
        screen.set_read_timeout(Some(Duration::from_secs(10)))?;
        screen.set_write_timeout(Some(Duration::from_secs(3)))?;
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| io::Error::other("no system randomness"))?;
        let id = format!("{:032x}", u128::from_be_bytes(bytes));
        {
            let mut sessions = ctx.terminals.lock().unwrap_or_else(|e| e.into_inner());
            if sessions.len() >= 8 {
                drop(sessions);
                return respond_json(&mut conn, 503, &err("busy", "too many screens"));
            }
            sessions.insert(id.clone(), Arc::new(Mutex::new(screen.try_clone()?)));
        }
        let result = (|| {
            writeln!(
                screen,
                "{}",
                json!({"cmd":"attach","cols":cols,"rows":rows})
            )?;
            stream(&mut screen, &mut conn, &id)
        })();
        ctx.terminals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        let _ = screen.shutdown(Shutdown::Both);
        return result;
    }
    let id = v["id"].as_str().unwrap_or_default();
    let writer = ctx
        .terminals
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .cloned();
    let Some(writer) = writer else {
        return respond_json(&mut conn, 404, &err("not_found", "screen closed"));
    };
    let result = match (v["action"].as_str(), frame(&v)) {
        (Some("detach"), _) => writer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .shutdown(Shutdown::Both),
        (Some("input"), Some(bytes)) => writer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .write_all(&bytes),
        _ => return respond_json(&mut conn, 400, &err("invalid", "invalid terminal input")),
    };
    if result.is_err() {
        return respond_json(&mut conn, 502, &err("failed", "terminal disconnected"));
    }
    respond_json(&mut conn, 200, &json!({"ok":true}))
}

fn stream(screen: &mut UnixStream, conn: &mut TcpStream, id: &str) -> io::Result<()> {
    write!(
        conn,
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nCache-Control: no-store, no-transform\r\n\
        X-MornDeck-Screen: {id}\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n"
    )?;
    let mut buf = [0; 32768];
    loop {
        match screen.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => conn.write_all(&buf[..n])?,
            // 無出力のままブラウザを閉じても、端末が無視する NUL で切断を検知する。
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                conn.write_all(&[0])?
            }
            Err(e) => return Err(e),
        }
    }
}

#[test]
fn terminal_frames_match_the_native_client() {
    assert_eq!(
        frame(&json!({"cols":90,"rows":24,"text":"あ"})).unwrap(),
        [1, 0, 90, 0, 24, 0, 0, 0, 0, 3, 0xe3, 0x81, 0x82]
    );
    assert!(frame(&json!({"cols":65536,"rows":20})).is_none());
    assert!(frame(&json!({"cols":80,"rows":0})).is_none());
    assert!(frame(&json!({"text":"x".repeat(65537)})).is_none());
    assert!(frame(&json!({"cmd":"kill"})).is_none());
}
