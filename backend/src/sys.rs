//! OS ごとに違うところ (ソケット・権限・プロセス)。Windows ではネイティブで動く

use std::path::Path;
use std::process::Command;

#[cfg(unix)]
pub use std::os::unix::net::{UnixListener, UnixStream};
// Windows 10 1803 以降の AF_UNIX。std には無い
#[cfg(windows)]
pub use uds_windows::{UnixListener, UnixStream};

/// Windows 10 1803 以降は System32 に curl.exe がある
#[cfg(unix)]
pub const CURL: &str = "/usr/bin/curl";
#[cfg(windows)]
pub const CURL: &str = "curl.exe";

#[cfg(unix)]
pub const DEV_NULL: &str = "/dev/null";
#[cfg(windows)]
pub const DEV_NULL: &str = "NUL";

#[cfg(unix)]
pub type Pid = libc::pid_t;
#[cfg(windows)]
pub type Pid = i32;

/// HOME を変えていても変わらない、この利用者のフォルダ
#[cfg(unix)]
pub fn user_home() -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: 返った場所は次の getpwuid まで生きている。すぐに写す
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() {
            return None;
        }
        let dir = std::ffi::CStr::from_ptr((*pw).pw_dir).to_bytes();
        Some(std::ffi::OsStr::from_bytes(dir).into())
    }
}

#[cfg(windows)]
pub fn user_home() -> Option<std::path::PathBuf> {
    std::env::var_os("USERPROFILE").map(Into::into)
}

/// 裏で動かすコマンドの黒い窓を出さない (Windows)
pub fn no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    let _ = cmd;
}

/// 本人だけが入れるフォルダにする。Windows は利用者のフォルダの権限に任せる
pub fn private_dir(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(windows)]
    let _ = dir;
}

/// 本人だけが読める形で作る
pub fn private(o: &mut std::fs::OpenOptions) -> &mut std::fs::OpenOptions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600)
    }
    #[cfg(windows)]
    o
}

pub fn set_private(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
    }
    #[cfg(windows)]
    {
        let _ = path;
        Ok(())
    }
}

/// 元のファイルの権限 (無ければ 0644)
pub fn perms_like(path: &Path) -> Option<std::fs::Permissions> {
    let p = std::fs::metadata(path).map(|m| m.permissions());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(p.unwrap_or_else(|_| std::fs::Permissions::from_mode(0o644)))
    }
    #[cfg(windows)]
    p.ok()
}

pub fn is_socket(path: &str) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        std::fs::metadata(path).is_ok_and(|m| m.file_type().is_socket())
    }
    // Windows の AF_UNIX のソケットは再解析ポイントのファイルで、metadata が読めないことがある
    #[cfg(windows)]
    std::fs::symlink_metadata(path).is_ok()
}

pub fn is_executable(path: &Path) -> bool {
    let m = std::fs::metadata(path);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(windows)]
    m.is_ok_and(|m| m.is_file())
}

/// 起動した端末や ssh セッションが閉じても巻き添えで終了しないよう切り離す
#[cfg(unix)]
fn detach(cmd: &mut Command) {
    // SAFETY: fork の後に呼ぶのは setsid だけ
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
}

/// 切り離して起動する (サーバー)。待たない
#[cfg(unix)]
pub fn spawn_detached(cmd: &mut Command) -> std::io::Result<()> {
    detach(cmd);
    cmd.spawn().map(drop)
}

/// Windows では、見えないコンソールを持たせ (DETACHED_PROCESS だとコンソールが無く、そこから起動するものがそのたびに窓を出しうる)、
/// ハンドルを 1 つも引き継がせず、呼んだ側のジョブ (ssh のセッションなど) からも抜けて起動する。
/// std の spawn は継承できるハンドルを全部渡すので、ssh の通信のパイプがサーバーに残り、ssh が終わらなくなる。
/// ジョブから抜けないと、ssh を切ったときにジョブごと止められる。抜けるのを許さないジョブなら抜けずに起動する。
/// 標準入出力は渡せないので、子は見えないコンソールに書く (サーバーの記録は events.log)
#[cfg(windows)]
pub fn spawn_detached(cmd: &mut Command) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW,
        CREATE_UNICODE_ENVIRONMENT, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW,
    };
    let mut line: Vec<u16> = std::iter::once(cmd.get_program())
        .chain(cmd.get_args())
        .map(|a| quote_arg(&a.to_string_lossy()))
        .collect::<Vec<_>>()
        .join(" ")
        .encode_utf16()
        .chain([0])
        .collect();
    // 今の環境に cmd.env の分を重ねる
    let mut env: std::collections::BTreeMap<std::ffi::OsString, std::ffi::OsString> =
        std::env::vars_os().collect();
    for (k, v) in cmd.get_envs() {
        match v {
            Some(v) => env.insert(k.to_os_string(), v.to_os_string()),
            None => env.remove(k),
        };
    }
    let mut block: Vec<u16> = Vec::new();
    for (k, v) in &env {
        block.extend(
            k.encode_wide()
                .chain([b'=' as u16])
                .chain(v.encode_wide())
                .chain([0]),
        );
    }
    block.push(0);
    let cwd: Option<Vec<u16>> = cmd
        .get_current_dir()
        .map(|d| d.as_os_str().encode_wide().chain([0]).collect());
    let base = CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT;
    for flags in [base | CREATE_BREAKAWAY_FROM_JOB, base] {
        // SAFETY: 構造体は大きさを入れてから渡す。文字列と環境は NUL で終わり、呼び出しの間生きている
        unsafe {
            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let ok = CreateProcessW(
                std::ptr::null(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                flags,
                block.as_ptr().cast(),
                cwd.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                &si,
                &mut pi,
            );
            if ok != 0 {
                CloseHandle(pi.hThread);
                CloseHandle(pi.hProcess);
                return Ok(());
            }
        }
    }
    Err(std::io::Error::last_os_error())
}

/// Windows のコマンドラインの 1 つの引数 (MSVC の読み方: " の前の \ は 2 倍にし、" は \" にする)
#[cfg(any(windows, test))]
pub fn quote_arg(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"']) {
        return a.to_string();
    }
    let mut out = String::from('"');
    let mut slashes = 0;
    for c in a.chars() {
        match c {
            '\\' => slashes += 1,
            // 前の \ はもう書いたので、同じ数と " の分の \ を足す
            '"' => {
                out.push_str(&"\\".repeat(slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    out.push_str(&"\\".repeat(slashes));
    out.push('"');
    out
}

/// Windows のプロセス一覧 (pid, 親の pid, 実行ファイル名)
#[cfg(windows)]
pub fn processes() -> Vec<(u32, u32, String)> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    // SAFETY: スナップショットは自分で閉じる。構造体は dwSize を入れてから渡す
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let len = e
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(e.szExeFile.len());
            out.push((
                e.th32ProcessID,
                e.th32ParentProcessID,
                String::from_utf16_lossy(&e.szExeFile[..len]),
            ));
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}

/// Windows のコンソールの入力で、矢印やマウスを端末と同じ文字の並び (VT) で受け取る
#[cfg(windows)]
pub fn vt_input() {
    use windows_sys::Win32::System::Console::{
        ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode,
        GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleMode,
    };
    // SAFETY: 自分のコンソールのハンドルのモードを足すだけ
    unsafe {
        for (which, add) in [
            (STD_INPUT_HANDLE, ENABLE_VIRTUAL_TERMINAL_INPUT),
            (STD_OUTPUT_HANDLE, ENABLE_VIRTUAL_TERMINAL_PROCESSING),
        ] {
            let h = GetStdHandle(which);
            let mut mode = 0;
            if GetConsoleMode(h, &mut mode) != 0 {
                SetConsoleMode(h, mode | add);
            }
        }
    }
}

/// 資格情報マネージャーの汎用の資格情報で、名前が filter (末尾に * で前方一致) に合う最初のものの中身 (UTF-8)。
// ponytail: copilot-cli (keytar) の名前は「サービス/アカウント」と推測して前方一致で拾う。実機で名前を確かめたら絞る
#[cfg(windows)]
pub fn credential(filter: &str) -> Option<String> {
    use windows_sys::Win32::Security::Credentials::{
        CRED_TYPE_GENERIC, CREDENTIALW, CredEnumerateW, CredFree,
    };
    let filter: Vec<u16> = filter.encode_utf16().chain([0]).collect();
    let (mut n, mut list) = (0u32, std::ptr::null_mut::<*mut CREDENTIALW>());
    if unsafe { CredEnumerateW(filter.as_ptr(), 0, &mut n, &mut list) } == 0 {
        return None;
    }
    let found = (0..n as usize).find_map(|i| {
        let c = unsafe { &**list.add(i) };
        (c.Type == CRED_TYPE_GENERIC && c.CredentialBlobSize > 0).then(|| {
            let blob = unsafe {
                std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize)
            };
            String::from_utf8_lossy(blob).trim().to_string()
        })
    });
    unsafe { CredFree(list as *const _) };
    found.filter(|k| !k.is_empty())
}

/// 自分の子プロセスの pid (終わって回収待ちのものも含む)
#[cfg(target_os = "macos")]
pub fn child_pids() -> Vec<Pid> {
    let me = std::process::id() as Pid;
    // 子が増えても取りこぼさないよう、数を聞いてから余裕を持って取る
    let n = unsafe { libc::proc_listchildpids(me, std::ptr::null_mut(), 0) };
    let mut buf: Vec<Pid> = vec![0; n.max(0) as usize + 64];
    let size = (buf.len() * std::mem::size_of::<Pid>()) as libc::c_int;
    let got = unsafe { libc::proc_listchildpids(me, buf.as_mut_ptr().cast(), size) };
    buf.truncate(got.max(0) as usize);
    buf.retain(|p| *p > 0);
    buf
}

#[cfg(target_os = "linux")]
pub fn child_pids() -> Vec<Pid> {
    let me = std::process::id().to_string();
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    dir.flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<Pid>().ok())
        .filter(|pid| {
            // stat の 4 つ目が親の pid。2 つ目のコマンド名は空白や括弧を含みうるので最後の ')' の後ろを読む
            std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|s| {
                    let rest = s.rsplit_once(')')?.1.to_string();
                    rest.split_whitespace().nth(1).map(|p| p == me)
                })
                .unwrap_or(false)
        })
        .collect()
}

/// 自分の子 pid が終わって回収待ち (ゾンビ) か。回収はしない (WNOWAIT)
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn exited(pid: Pid) -> bool {
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let flags = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
    if unsafe { libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, flags) } != 0 {
        return false;
    }
    #[cfg(target_os = "macos")]
    let got = info.si_pid;
    #[cfg(target_os = "linux")]
    let got = unsafe { info.si_pid() };
    got == pid
}

/// pids のうち終わったものを回収して外す。まだ動いているものは残し、止めない。自分の子でなくなったものも外す
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn reap(pids: &mut Vec<Pid>) {
    pids.retain(|&pid| {
        loop {
            match unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) } {
                0 => return true,
                -1 if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted => {
                }
                _ => return false,
            }
        }
    });
}

/// このプロセスが、終わったログインセッションに取り残されているか (macOS)。
/// ログアウトの後も動き続けたプロセスとその子は、利用者の名前も DNS の設定も引けず、GUI やキーチェーンにもつながらない。
/// そのとき `id -un` は名前の代わりに番号を出す。手元のビルドでは MDECK_TEST_SESSION=lost / ok で決められる (試験用)
pub fn session_lost() -> bool {
    #[cfg(debug_assertions)]
    if let Ok(v) = std::env::var("MDECK_TEST_SESSION") {
        return v == "lost";
    }
    cfg!(target_os = "macos")
        && Command::new("/usr/bin/id")
            .arg("-un")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .is_ok_and(|o| name_is_uid(&o.stdout))
}

/// `id -un` の出力が名前でなく番号だけ (利用者を引けなかった)
pub fn name_is_uid(out: &[u8]) -> bool {
    let s = String::from_utf8_lossy(out);
    let s = s.trim();
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// 今のログイン (Mac の画面へのログイン) の時刻 (unix 秒)。utmpx の console の最後の記録。
/// 手元のビルドでは MDECK_TEST_LOGIN_TIME で決められる (試験用)
#[cfg(target_os = "macos")]
pub fn login_time() -> Option<u64> {
    #[cfg(debug_assertions)]
    if let Some(t) = std::env::var("MDECK_TEST_LOGIN_TIME")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        return Some(t);
    }
    let me = unsafe { libc::getuid() };
    let name = unsafe {
        let pw = libc::getpwuid(me);
        if pw.is_null() {
            return None;
        }
        std::ffi::CStr::from_ptr((*pw).pw_name).to_bytes().to_vec()
    };
    let mut last = None;
    unsafe {
        libc::setutxent();
        loop {
            let u = libc::getutxent();
            if u.is_null() {
                break;
            }
            let u = &*u;
            let field = |f: &[libc::c_char]| {
                f.iter()
                    .take_while(|c| **c != 0)
                    .map(|c| *c as u8)
                    .collect::<Vec<u8>>()
            };
            if u.ut_type == libc::USER_PROCESS
                && field(&u.ut_line) == b"console"
                && field(&u.ut_user) == name
            {
                last = last.max(Some(u.ut_tv.tv_sec as u64));
            }
        }
        libc::endutxent();
    }
    last
}

/// 終わったログインセッションに残っている codex の常駐デーモン (app-server-daemon) と、その子孫の pid。
/// codex のタブは、すでに動いている常駐デーモンにつないでコマンドや GUI のアプリを起動させるので、
/// 再ログインの前から動いているデーモンが残ると、新しいサーバーのタブからでも名前解決や GUI が使えない。
/// 今のログインより前に起動し、親が launchd (1) のものを古いとみなす
/// 返すのは (pid の一覧, そのうち先頭のいくつがデーモン本体か)。残りは子孫
#[cfg(target_os = "macos")]
pub fn stale_codex_daemons() -> (Vec<i32>, usize) {
    let Some(login) = login_time() else {
        return (Vec::new(), 0);
    };
    // 手元のビルドの試験では、本物のデーモンに触れないよう、MDECK_TEST_DAEMON_PATH を含むものだけを選ぶ
    #[cfg(debug_assertions)]
    let marker =
        std::env::var("MDECK_TEST_DAEMON_PATH").unwrap_or_else(|_| CODEX_DAEMON.to_string());
    #[cfg(not(debug_assertions))]
    let marker = CODEX_DAEMON.to_string();
    stale_daemons(&all_processes(), login, unsafe { libc::getuid() }, &marker)
}

/// codex の常駐デーモンの実行ファイルのパスに含まれるもの
#[cfg(target_os = "macos")]
const CODEX_DAEMON: &str = "/.codex/packages/app-server-daemon/";

#[cfg(not(target_os = "macos"))]
pub fn stale_codex_daemons() -> (Vec<i32>, usize) {
    (Vec::new(), 0)
}

/// プロセス一覧 (pid, 親, uid, 起動した時刻, 実行ファイル) から、古い常駐デーモン (先頭) とその子孫を選ぶ
#[cfg(any(target_os = "macos", test))]
pub fn stale_daemons(
    procs: &[(i32, i32, u32, u64, String)],
    login: u64,
    uid: u32,
    marker: &str,
) -> (Vec<i32>, usize) {
    let mut out: Vec<i32> = procs
        .iter()
        .filter(|(_, ppid, u, start, exe)| {
            *ppid == 1 && *u == uid && *start < login && exe.contains(marker)
        })
        .map(|p| p.0)
        .collect();
    let roots = out.len();
    let mut i = 0;
    while i < out.len() {
        let parent = out[i];
        out.extend(
            procs
                .iter()
                .filter(|p| p.1 == parent && !out.contains(&p.0))
                .map(|p| p.0)
                .collect::<Vec<_>>(),
        );
        i += 1;
    }
    (out, roots)
}

#[cfg(target_os = "macos")]
fn all_processes() -> Vec<(i32, i32, u32, u64, String)> {
    let mut pids = vec![0 as libc::pid_t; 8192];
    let n = unsafe {
        libc::proc_listallpids(
            pids.as_mut_ptr().cast(),
            (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int,
        )
    };
    pids.truncate(n.max(0) as usize);
    pids.into_iter()
        .filter(|p| *p > 0)
        .filter_map(|pid| {
            let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
            let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
            let got = unsafe {
                libc::proc_pidinfo(
                    pid,
                    libc::PROC_PIDTBSDINFO,
                    0,
                    (&mut info as *mut libc::proc_bsdinfo).cast(),
                    size,
                )
            };
            if got != size {
                return None;
            }
            let mut path = [0u8; 4096];
            let len =
                unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
            let exe = String::from_utf8_lossy(&path[..len.max(0) as usize]).into_owned();
            Some((
                pid,
                info.pbi_ppid as i32,
                info.pbi_uid,
                info.pbi_start_tvsec,
                exe,
            ))
        })
        .collect()
}

/// 止めるプロセスの説明 (デーモンの pid と子孫の数)
pub fn describe_daemons(pids: &[i32], roots: usize) -> String {
    let (r, rest) = pids.split_at(roots.min(pids.len()));
    if rest.is_empty() {
        format!("pid {r:?}")
    } else {
        format!("pid {r:?} and {} child processes", rest.len())
    }
}

/// 古い常駐デーモンを止める (TERM、5 秒で止まらなければ KILL)。止めた数を返す
pub fn stop_processes(pids: &[i32]) -> usize {
    #[cfg(unix)]
    {
        let alive = |p: i32| unsafe { libc::kill(p, 0) } == 0;
        for p in pids {
            unsafe { libc::kill(*p, libc::SIGTERM) };
        }
        for _ in 0..50 {
            if !pids.iter().any(|p| alive(*p)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        for p in pids.iter().filter(|p| alive(**p)) {
            unsafe { libc::kill(*p, libc::SIGKILL) };
        }
        pids.len()
    }
    #[cfg(not(unix))]
    {
        let _ = pids;
        0
    }
}
