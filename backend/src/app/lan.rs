//! 同じサブネットだけで待ち受ける。QR で渡した証明書をアプリが照合する。
use super::*;
use rustls::{ServerConfig, ServerConnection, StreamOwned, pki_types::PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};
use std::{fs, io, net::Ipv4Addr};

const PORT: u16 = 8766;

fn networks() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| {
            let if_addrs::IfAddr::V4(v) = i.addr else {
                return None;
            };
            if cfg!(target_os = "macos") && !i.name.starts_with("en") {
                return None;
            }
            (v.ip.is_private() && v.netmask != Ipv4Addr::UNSPECIFIED).then_some((v.ip, v.netmask))
        })
        .collect()
}

fn allowed(ip: Ipv4Addr, mask: Ipv4Addr, peer: Ipv4Addr) -> bool {
    peer.is_private() && (ip & mask) == (peer & mask)
}

fn identity(dir: &Path) -> io::Result<(ServerConfig, String)> {
    let file = dir.join("lan.der");
    if !file.exists() {
        let id = rcgen::generate_simple_self_signed(vec!["morndeck.local".into()])
            .map_err(io::Error::other)?;
        let key = id.key_pair.serialize_der();
        let tmp = dir.join("lan.tmp");
        let mut f = sys::private(
            fs::OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true),
        )
        .open(&tmp)?;
        f.write_all(&(key.len() as u32).to_be_bytes())?;
        f.write_all(&key)?;
        f.write_all(id.cert.der())?;
        fs::rename(tmp, &file)?;
    }
    let data = fs::read(file)?;
    let invalid = || io::Error::other("invalid LAN identity");
    let n = u32::from_be_bytes(data.get(..4).ok_or_else(invalid)?.try_into().unwrap()) as usize;
    let (key, cert) = data[4..].split_at_checked(n).ok_or_else(invalid)?;
    // musl 向けクロスビルドでも使える ring に限定する。
    #[allow(deprecated)]
    let config =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.to_vec().into()],
                PrivatePkcs8KeyDer::from(key.to_vec()).into(),
            )
            .map_err(io::Error::other)?;
    Ok((config, format!("{:x}", Sha256::digest(cert))))
}

pub(super) fn start(ctx: Arc<Ctx>) {
    std::thread::spawn(move || {
        let dir = app_dir(&ctx.sock);
        let ready = dir.join("lan-ready");
        let _ = fs::remove_file(&ready);
        while !dir.join("lan-enabled").exists() {
            std::thread::sleep(Duration::from_millis(500))
        }
        let Ok((config, pin)) = identity(&dir) else {
            return;
        };
        let config = Arc::new(config);
        let mut listeners = HashMap::new();
        let active = Arc::new(AtomicUsize::new(0));
        loop {
            let nets = networks();
            listeners.retain(|k, _| nets.contains(k));
            for &(ip, mask) in &nets {
                if listeners.contains_key(&(ip, mask)) {
                    continue;
                }
                if let Ok(l) = TcpListener::bind((ip, PORT))
                    && l.set_nonblocking(true).is_ok()
                {
                    listeners.insert((ip, mask), l);
                }
            }
            if let Some((ip, _)) = nets.iter().find(|n| listeners.contains_key(n)) {
                let value = format!("{ip} {pin}");
                if fs::read_to_string(&ready).ok().as_ref() != Some(&value) {
                    let _ = fs::write(&ready, value);
                }
            } else {
                let _ = fs::remove_file(&ready);
            }
            for _ in 0..30 {
                for (&(ip, mask), l) in &listeners {
                    for _ in 0..16 {
                        let Ok((c, SocketAddr::V4(addr))) = l.accept() else {
                            break;
                        };
                        if !allowed(ip, mask, *addr.ip())
                            || active.load(Ordering::Relaxed) >= MAX_CONNS / 2
                        {
                            continue;
                        }
                        let (ctx, cfg, count) = (ctx.clone(), config.clone(), active.clone());
                        count.fetch_add(1, Ordering::Relaxed);
                        std::thread::spawn(move || {
                            let _ = c.set_nonblocking(false);
                            let _ = c.set_read_timeout(Some(Duration::from_secs(10)));
                            let _ = c.set_write_timeout(Some(Duration::from_secs(30)));
                            if let Ok(server) = ServerConnection::new(cfg) {
                                let mut tls = StreamOwned::new(server, c);
                                let _ = handle_stream(&ctx, &mut tls, true);
                                tls.conn.send_close_notify();
                                let _ = tls.flush();
                            }
                            count.fetch_sub(1, Ordering::Relaxed);
                        });
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    });
}

pub(super) fn endpoint(sock: &str) -> Option<(String, String)> {
    let dir = app_dir(sock);
    fs::write(dir.join("lan-enabled"), []).ok()?;
    for _ in 0..20 {
        if let Ok(value) = fs::read_to_string(dir.join("lan-ready"))
            && let Some((ip, pin)) = value.split_once(' ')
            && pin.len() == 64
        {
            let host = ip.to_owned();
            #[cfg(target_os = "macos")]
            let host = if let Ok(out) = std::process::Command::new("/usr/sbin/scutil")
                .args(["--get", "LocalHostName"])
                .output()
                && out.status.success()
            {
                let name = String::from_utf8_lossy(&out.stdout);
                let name = name.trim();
                if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                {
                    format!("{name}.local").to_ascii_lowercase()
                } else {
                    host
                }
            } else {
                host
            };
            return Some((format!("{host}:{PORT}"), pin.into()));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

#[test]
fn only_same_private_network() {
    let ip = Ipv4Addr::new(192, 168, 1, 2);
    let mask = Ipv4Addr::new(255, 255, 255, 0);
    assert!(allowed(ip, mask, Ipv4Addr::new(192, 168, 1, 8)));
    assert!(!allowed(ip, mask, Ipv4Addr::new(192, 168, 2, 8)));
    assert!(!allowed(ip, mask, Ipv4Addr::LOCALHOST));
}

#[test]
fn certificate_survives_a_restart() {
    let dir = std::env::temp_dir().join(format!("mdeck-cert-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (_, a) = identity(&dir).unwrap();
    let (_, b) = identity(&dir).unwrap();
    assert!(a == b && a.len() == 64);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tls_requires_pairing() {
    use rustls::{ClientConfig, ClientConnection, RootCertStore};
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("mdeck-lan-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (server, _) = identity(&dir).unwrap();
    let server = Arc::new(server);
    let data = fs::read(dir.join("lan.der")).unwrap();
    let n = u32::from_be_bytes(data[..4].try_into().unwrap()) as usize;
    let mut roots = RootCertStore::empty();
    roots.add(data[4 + n..].to_vec().into()).unwrap();
    #[allow(deprecated)]
    let client =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let ctx = Ctx {
        sock: String::new(),
        token: Some("a".repeat(64)),
        gate: None,
        chats: Arc::new(Chats::new(dir.join("chats"))),
        finder: transcript::Finder::new(dir.join("claude"), dir.join("codex")),
    };
    let worker = std::thread::spawn(move || {
        for _ in 0..2 {
            let mut tls = StreamOwned::new(
                ServerConnection::new(server.clone()).unwrap(),
                listener.accept().unwrap().0,
            );
            handle_stream(&ctx, &mut tls, true).unwrap();
            tls.conn.send_close_notify();
            tls.flush().unwrap();
        }
    });
    for (auth, status) in [
        (String::new(), "401"),
        (
            format!("Authorization: Bearer {}\r\n", "a".repeat(64)),
            "200",
        ),
    ] {
        let mut tls = StreamOwned::new(
            ClientConnection::new(
                Arc::new(client.clone()),
                "morndeck.local".try_into().unwrap(),
            )
            .unwrap(),
            TcpStream::connect(addr).unwrap(),
        );
        write!(
            tls,
            "GET /mdeck/api/info HTTP/1.1\r\nHost: morndeck.local\r\n{auth}\r\n"
        )
        .unwrap();
        let mut response = String::new();
        tls.read_to_string(&mut response).unwrap();
        assert!(response.starts_with(&format!("HTTP/1.1 {status}")));
    }
    worker.join().unwrap();
    fs::remove_dir_all(dir).unwrap();
}
