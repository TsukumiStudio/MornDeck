//! Web Push (返事が来たとき・選択肢が出たとき)。
//!
//! 有料のサービスもアカウントも使わない。VAPID の鍵 (P-256) を手元で作り、ブラウザが返す push の窓口
//! (Apple・Google・Mozilla。どれも無料) へ本文の無い push を送る。本文の暗号化 (RFC 8291) を省くため、
//! Service Worker は push を受けたら `/api/push/notices` を読んで通知を出す。
//! 署名と鍵の生成は `openssl` コマンドで行い、依存を増やさない。openssl が無ければ通知は使えない (画面に出さない)。

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use serde_json::{Value, json};

use crate::sys;

/// 覚えておく通知の数 (Service Worker が読む)
const MAX_NOTICES: usize = 50;
/// VAPID の sub (連絡先)。利用者のメールは送らない
const SUBJECT: &str = "https://github.com/TsukumiStudio/MornDeck";

pub(crate) fn b64url(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..=c.len() {
            out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// openssl が出す DER の ECDSA 署名 (SEQUENCE { INTEGER r, INTEGER s }) を JWT の形 (r と s を 32 バイトずつ) にする
pub(crate) fn der_to_raw(der: &[u8]) -> Option<[u8; 64]> {
    let mut i = 0;
    let mut take = |want: u8| -> Option<&[u8]> {
        if *der.get(i)? != want {
            return None;
        }
        let mut len = usize::from(*der.get(i + 1)?);
        i += 2;
        if len & 0x80 != 0 {
            let n = len & 0x7f;
            len = der
                .get(i..i + n)?
                .iter()
                .fold(0, |a, b| (a << 8) | usize::from(*b));
            i += n;
        }
        let v = der.get(i..i + len)?;
        i += len;
        Some(v)
    };
    let seq = take(0x30)?.to_vec();
    let mut j = 0;
    let mut int = || -> Option<[u8; 32]> {
        if *seq.get(j)? != 0x02 {
            return None;
        }
        let len = usize::from(*seq.get(j + 1)?);
        let v = seq.get(j + 2..j + 2 + len)?;
        j += 2 + len;
        let v: Vec<u8> = v.iter().copied().skip_while(|b| *b == 0).collect();
        if v.len() > 32 {
            return None;
        }
        let mut out = [0u8; 32];
        out[32 - v.len()..].copy_from_slice(&v);
        Some(out)
    };
    let (r, s) = (int()?, int()?);
    let mut out = [0u8; 64];
    out[..32].copy_from_slice(&r);
    out[32..].copy_from_slice(&s);
    Some(out)
}

fn openssl(args: &[&str], input: Option<&[u8]>) -> Option<Vec<u8>> {
    let mut c = Command::new("openssl")
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(i) = input {
        c.stdin.take()?.write_all(i).ok()?;
    }
    let out = c.wait_with_output().ok()?;
    out.status.success().then_some(out.stdout)
}

/// push の窓口は https のホストだけ (ほかのところへ POST させない)
pub(crate) fn valid_endpoint(url: &str) -> bool {
    url.len() < 2048
        && url
            .strip_prefix("https://")
            .and_then(|r| r.split('/').next())
            .is_some_and(|h| {
                !h.is_empty()
                    && h.chars()
                        .all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c))
            })
}

fn origin(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |x| x.1);
    let host = rest.split('/').next().unwrap_or("");
    format!("{}://{host}", url.split("://").next().unwrap_or("https"))
}

pub(crate) struct Push {
    key: PathBuf,
    /// アプリケーションサーバーの公開鍵 (非圧縮の点 65 バイトを base64url)。openssl が無いときは None
    pub public: Option<String>,
    subs_path: PathBuf,
    subs: Mutex<Vec<Value>>,
    notices: Mutex<VecDeque<Value>>,
}

impl Push {
    /// 鍵が無ければ作る (本人だけが読める)。openssl が無ければ通知を使わない
    pub(crate) fn new(dir: &Path, key: PathBuf) -> Self {
        let subs_path = dir.join("push.json");
        let subs = std::fs::read_to_string(&subs_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
            .unwrap_or_default();
        if !key.is_file() {
            if let Some(d) = key.parent() {
                let _ = std::fs::create_dir_all(d);
                sys::private_dir(d);
            }
            let k = key.to_string_lossy().into_owned();
            if openssl(
                &[
                    "ecparam",
                    "-name",
                    "prime256v1",
                    "-genkey",
                    "-noout",
                    "-out",
                    &k,
                ],
                None,
            )
            .is_some()
            {
                let _ = sys::set_private(&key);
            }
        }
        let public = openssl(
            &[
                "ec",
                "-in",
                &key.to_string_lossy(),
                "-pubout",
                "-outform",
                "DER",
            ],
            None,
        )
        .filter(|der| der.len() >= 65 && der[der.len() - 65] == 4)
        .map(|der| b64url(&der[der.len() - 65..]));
        Push {
            key,
            public,
            subs_path,
            subs: Mutex::new(subs),
            notices: Mutex::new(VecDeque::new()),
        }
    }

    fn save(&self, subs: &[Value]) {
        if let Ok(mut f) = sys::private(
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true),
        )
        .open(&self.subs_path)
        {
            let _ = f.write_all(Value::from(subs.to_vec()).to_string().as_bytes());
        }
    }

    pub(crate) fn subscribe(&self, endpoint: &str) -> bool {
        if !valid_endpoint(endpoint) {
            return false;
        }
        let mut subs = self.subs.lock().unwrap_or_else(|e| e.into_inner());
        if !subs.iter().any(|s| s["endpoint"] == endpoint) {
            subs.push(json!({"endpoint": endpoint, "added": crate::app::now()}));
            self.save(&subs);
        }
        true
    }

    pub(crate) fn unsubscribe(&self, endpoint: &str) {
        let mut subs = self.subs.lock().unwrap_or_else(|e| e.into_inner());
        subs.retain(|s| s["endpoint"] != endpoint);
        self.save(&subs);
    }

    pub(crate) fn count(&self) -> usize {
        self.subs.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// since (unix 秒) より後の通知
    pub(crate) fn notices(&self, since: f64) -> Vec<Value> {
        let n = self.notices.lock().unwrap_or_else(|e| e.into_inner());
        n.iter()
            .filter(|x| x["time"].as_f64().unwrap_or(0.0) > since)
            .cloned()
            .collect()
    }

    /// VAPID の JWT (ES256)
    pub(crate) fn jwt(&self, aud: &str, now: u64) -> Option<String> {
        let head = b64url(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = b64url(
            json!({"aud": aud, "exp": now + 12 * 3600, "sub": SUBJECT})
                .to_string()
                .as_bytes(),
        );
        let input = format!("{head}.{claims}");
        let der = openssl(
            &["dgst", "-sha256", "-sign", &self.key.to_string_lossy()],
            Some(input.as_bytes()),
        )?;
        Some(format!("{input}.{}", b64url(&der_to_raw(&der)?)))
    }

    /// 本文の無い push を 1 つ送り、HTTP の状態を返す。ヘッダーは標準入力から渡し、プロセスの一覧に出さない
    pub(crate) fn send_one(&self, endpoint: &str) -> Option<u16> {
        let public = self.public.as_ref()?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs();
        let jwt = self.jwt(&origin(endpoint), now)?;
        let headers = format!(
            "Authorization: vapid t={jwt}, k={public}\nTTL: 3600\nUrgency: high\nContent-Length: 0\n"
        );
        let mut c = Command::new("curl")
            .args([
                "-sS",
                "-o",
                "/dev/null",
                "-w",
                "%{http_code}",
                "--max-time",
                "15",
                "-X",
                "POST",
                "-H",
                "@-",
                "--data-binary",
                "",
                endpoint,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        c.stdin.take()?.write_all(headers.as_bytes()).ok()?;
        let out = c.wait_with_output().ok()?;
        String::from_utf8_lossy(&out.stdout).trim().parse().ok()
    }

    /// 返事・選択肢のイベントを通知にし、登録した全部の端末へ push する。窓口が 404・410 を返した登録は消す
    pub(crate) fn notify(&self, ev: &Value) {
        let tab = &ev["tab"];
        let kind = match (ev["event"].as_str(), ev["state"].as_str()) {
            (Some("state"), Some("done")) => "done",
            // AutoYes のタブの選択肢は自分で答えるので知らせない (webhook と同じ)
            (Some("choices"), _) if tab["auto_yes"] != true => "choices",
            _ => return,
        };
        let text = match kind {
            "done" => ev["answer"].as_str().unwrap_or(""),
            _ => ev["question"]["prompt"]
                .as_str()
                .or(ev["question"]["tool"].as_str())
                .unwrap_or(""),
        };
        let mut preview: String = crate::server::mask_text(text)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if preview.chars().count() > 140 {
            preview = preview.chars().take(140).collect::<String>() + "…";
        }
        let notice = json!({"time": crate::app::now(), "tab": tab["id"], "name": tab["name"].as_str().or(tab["title"].as_str()), "kind": kind, "text": preview});
        {
            let mut n = self.notices.lock().unwrap_or_else(|e| e.into_inner());
            n.push_back(notice);
            while n.len() > MAX_NOTICES {
                n.pop_front();
            }
        }
        let subs: Vec<String> = self
            .subs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter_map(|s| s["endpoint"].as_str().map(str::to_string))
            .collect();
        for e in subs {
            match self.send_one(&e) {
                Some(404 | 410) => self.unsubscribe(&e),
                Some(s) if s >= 300 => {
                    eprintln!("mdeck app: push to {} failed: HTTP {s}", origin(&e))
                }
                None => eprintln!("mdeck app: push to {} failed", origin(&e)),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url() {
        assert_eq!(b64url(b""), "");
        assert_eq!(b64url(b"f"), "Zg");
        assert_eq!(b64url(b"fo"), "Zm8");
        assert_eq!(b64url(b"foo"), "Zm9v");
        assert_eq!(b64url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn der_signature() {
        // r は先頭が 0 で 33 バイト、s は 31 バイト
        let mut der = vec![0x30, 0x44, 0x02, 0x21, 0x00];
        der.extend([0x80; 32]);
        der.extend([0x02, 0x1f]);
        der.extend([0x11; 31]);
        der[1] = (der.len() - 2) as u8;
        let raw = der_to_raw(&der).unwrap();
        assert_eq!(raw[..32], [0x80; 32]);
        assert_eq!(raw[32], 0);
        assert_eq!(raw[33..], [0x11; 31]);
        assert!(der_to_raw(&[0x31, 0x00]).is_none());
        assert!(der_to_raw(&[0x30, 0x10, 0x02]).is_none());
    }

    #[test]
    fn endpoints() {
        assert!(valid_endpoint(
            "https://web.push.apple.com/QGx…".split('…').next().unwrap()
        ));
        assert!(valid_endpoint("https://fcm.googleapis.com/fcm/send/abc"));
        assert!(!valid_endpoint("http://fcm.googleapis.com/x"));
        assert!(!valid_endpoint("https://"));
        assert!(!valid_endpoint("https://a b/x"));
        assert!(!valid_endpoint("file:///etc/passwd"));
        assert_eq!(
            origin("https://fcm.googleapis.com/fcm/send/abc"),
            "https://fcm.googleapis.com"
        );
    }

    /// openssl がある環境だけ: 作った鍵で JWT に署名し、公開鍵で確かめられる。通知を覚え、登録を消せる
    #[test]
    fn vapid_jwt_verifies() {
        if openssl(&["version"], None).is_none() {
            return;
        }
        let d = std::env::temp_dir().join(format!("mdeck-push-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = Push::new(&d, d.join("keys/vapid.pem"));
        let public = p.public.clone().expect("public key");
        assert_eq!(public.len(), 87);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(d.join("keys/vapid.pem"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o077,
                0
            );
        }
        let jwt = p.jwt("https://fcm.googleapis.com", 1_000).unwrap();
        let (input, sig) = jwt.rsplit_once('.').unwrap();
        assert_eq!(sig.len(), 86);
        // raw の署名を DER に戻し、公開鍵で確かめる
        let raw: Vec<u8> = {
            let mut v = Vec::new();
            let mut buf = 0u32;
            let mut bits = 0;
            for c in sig.bytes() {
                let x = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
                    .iter()
                    .position(|y| *y == c)
                    .unwrap() as u32;
                buf = (buf << 6) | x;
                bits += 6;
                if bits >= 8 {
                    bits -= 8;
                    v.push((buf >> bits) as u8);
                }
            }
            v
        };
        let int = |b: &[u8]| {
            let mut b: Vec<u8> = b.iter().copied().skip_while(|x| *x == 0).collect();
            if b.first().is_some_and(|x| x & 0x80 != 0) {
                b.insert(0, 0);
            }
            let mut out = vec![0x02, b.len() as u8];
            out.extend(b);
            out
        };
        let mut body = int(&raw[..32]);
        body.extend(int(&raw[32..]));
        let mut der = vec![0x30, body.len() as u8];
        der.extend(body);
        std::fs::write(d.join("sig.der"), der).unwrap();
        std::fs::write(d.join("in.txt"), input).unwrap();
        let pubpem = openssl(
            &[
                "ec",
                "-in",
                &d.join("keys/vapid.pem").to_string_lossy(),
                "-pubout",
            ],
            None,
        )
        .unwrap();
        std::fs::write(d.join("pub.pem"), pubpem).unwrap();
        let ok = openssl(
            &[
                "dgst",
                "-sha256",
                "-verify",
                &d.join("pub.pem").to_string_lossy(),
                "-signature",
                &d.join("sig.der").to_string_lossy(),
                &d.join("in.txt").to_string_lossy(),
            ],
            None,
        );
        assert!(ok.is_some(), "signature does not verify");
        // 通知と登録
        assert!(!p.subscribe("http://insecure.example/x"));
        p.notify(&json!({"event": "state", "state": "done", "tab": {"id": "k3x9q2ab", "name": "work"}, "answer": "token=abc done"}));
        p.notify(&json!({"event": "choices", "tab": {"id": "k3x9q2ab", "auto_yes": true}, "question": {}}));
        p.notify(&json!({"event": "state", "state": "working", "tab": {"id": "k3x9q2ab"}}));
        let n = p.notices(0.0);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0]["text"], "token=*** done");
        assert!(p.subscribe("https://push.example.invalid/abc"));
        assert_eq!(Push::new(&d, d.join("keys/vapid.pem")).count(), 1);
        p.unsubscribe("https://push.example.invalid/abc");
        assert_eq!(p.count(), 0);
        // 送る中身: 本文無しの POST に VAPID の Authorization と TTL を付ける
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let got = std::thread::spawn(move || {
            use std::io::{BufRead, BufReader};
            let (c, _) = l.accept().unwrap();
            let mut head = Vec::new();
            for line in BufReader::new(c.try_clone().unwrap()).lines() {
                let line = line.unwrap();
                if line.is_empty() {
                    break;
                }
                head.push(line);
            }
            let mut w = c;
            let _ = w.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n");
            head
        });
        assert_eq!(p.send_one(&format!("http://{addr}/push/abc")), Some(201));
        let head = got.join().unwrap();
        assert!(head[0].starts_with("POST /push/abc "), "{head:?}");
        let auth = head
            .iter()
            .find(|h| h.starts_with("Authorization: vapid t="))
            .expect("vapid header");
        assert!(auth.ends_with(&format!(", k={public}")));
        assert!(head.iter().any(|h| h == "TTL: 3600"));
    }
}
