//! macOS の通知を MornDeck.app の名前で出す (osascript の通知は「スクリプトエディタ」の名前で出て、押すとスクリプトエディタが開くので使わない)。
//! 通知の識別子に、通知を出したタブと画面を出している端末アプリを入れておく。押すと macOS が MornDeck.app (引数無しの mdeck) を起動するので、
//! その mdeck が識別子を受け取り (clicked)、端末アプリを前に出してそのタブを表示させる

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, define_class, msg_send};
use objc2_foundation::{NSBundle, NSDate, NSError, NSRunLoop, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
    UNNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

/// MornDeck.app の中の mdeck として動いているか (手元のビルドなど、.app の外では通知を出せない)
pub fn bundled() -> bool {
    NSBundle::mainBundle().bundleIdentifier().is_some()
}

/// 通知の許可。初めてなら macOS が許可を尋ねる。許可されていなければ理由、答えが wait のうちに来なければ None
pub fn authorize(wait: Duration) -> Option<Result<(), String>> {
    if !bundled() {
        return Some(Err("not running from MornDeck.app".into()));
    }
    let (tx, rx) = channel();
    let done = RcBlock::new(move |granted: Bool, err: *mut NSError| {
        // SAFETY: 渡されるときは有効な NSError
        let why = unsafe { err.as_ref() }.map(|e| e.localizedDescription().to_string());
        let _ = tx.send(if granted.as_bool() {
            Ok(())
        } else {
            Err(why.unwrap_or_else(|| "notifications are off for MornDeck in macOS".into()))
        });
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &done);
    rx.recv_timeout(wait).ok()
}

fn app_bundle() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    exe.ancestors()
        .nth(3)
        .filter(|a| a.extension().is_some_and(|e| e == "app"))
        .map(Into::into)
}

/// 通知を出す。macOS は、LaunchServices から起動したアプリにしか通知を許さないので、
/// MornDeck.app を open で起動し直して (mdeck notify) 出させ、結果を受け取る。click は押されたときに渡す「タブ|端末アプリ」(click_key)
pub fn post(subtitle: &str, body: &str, click: &str) -> Result<(), String> {
    let app = app_bundle().ok_or("not running from MornDeck.app")?;
    static N: AtomicU64 = AtomicU64::new(0);
    // 結果を受け取るファイルは本人だけのフォルダに置く
    let dir = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".mdeck");
    let out = dir.join(format!(
        "notify-{}-{}.out",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let status = std::process::Command::new("/usr/bin/open")
        .args(["-n", "-g", "-W", "--stdout"])
        .arg(&out)
        .arg("--stderr")
        .arg(&out)
        .arg("-a")
        .arg(&app)
        .args(["--args", "notify", subtitle, body, click])
        .status()
        .map_err(|e| format!("open: {e}"))?;
    let said = std::fs::read_to_string(&out).unwrap_or_default();
    let _ = std::fs::remove_file(&out);
    result(&said, status.success())
}

/// ok の行があれば成功 (ほかの行が混ざっても)。何も無ければ失敗
fn result(said: &str, opened: bool) -> Result<(), String> {
    if said.lines().any(|l| l.trim() == "ok") {
        return Ok(());
    }
    match said.lines().map(str::trim).rfind(|l| !l.is_empty()) {
        Some(e) => Err(e.to_string()),
        None if opened => Err("no answer from MornDeck.app".into()),
        None => Err("could not open MornDeck.app".into()),
    }
}

/// この (LaunchServices から起動された) プロセスで通知を出す。許可が無ければ理由を返す
pub fn post_here(subtitle: &str, body: &str, click: &str) -> Result<(), String> {
    if !bundled() {
        return Err("not running from MornDeck.app".into());
    }
    // 初めてなら、利用者が許可のダイアログに答えるのを待つ
    match authorize(Duration::from_secs(30)) {
        Some(Ok(())) => {}
        Some(Err(e)) => return Err(e),
        None => return Err("waiting for permission: answer the macOS dialog that asks to allow MornDeck notifications".into()),
    }
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str("MornDeck"));
    content.setSubtitle(&NSString::from_str(subtitle));
    content.setBody(&NSString::from_str(body));
    static N: AtomicU64 = AtomicU64::new(0);
    let id = NSString::from_str(&format!(
        "mdeck|{click}|{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);
    let (tx, rx) = channel();
    let done = RcBlock::new(move |err: *mut NSError| {
        // SAFETY: 失敗したときだけ NSError が渡る
        let msg = unsafe { err.as_ref() }.map(|e| e.localizedDescription().to_string());
        let _ = tx.send(msg);
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .addNotificationRequest_withCompletionHandler(&request, Some(&done));
    match rx.recv_timeout(Duration::from_secs(3)) {
        Ok(Some(e)) => Err(e),
        _ => Ok(()),
    }
}

/// 押された通知の識別子 (mdeck|タブ|端末アプリ|…)。押されて起動した MornDeck.app で、macOS が渡すのを wait まで待つ
pub fn clicked(wait: Duration) -> Option<String> {
    if !bundled() {
        return None;
    }
    static CLICKED: Mutex<Option<String>> = Mutex::new(None);
    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "MDeckNotificationDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(
                &self,
                _center: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                done: &block2::DynBlock<dyn Fn()>,
            ) {
                let id = response.notification().request().identifier().to_string();
                *CLICKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
                done.call(());
            }
        }
    );
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    let center = UNUserNotificationCenter::currentNotificationCenter();
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    let end = Instant::now() + wait;
    // 押された知らせは main の run loop に届く
    while Instant::now() < end {
        NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.1));
        if let Some(id) = CLICKED.lock().unwrap_or_else(|e| e.into_inner()).take() {
            return Some(id);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn notify_result_is_read_from_its_output() {
        assert_eq!(super::result("warning\nok\n", true), Ok(()));
        assert!(super::result("", true).is_err());
        assert_eq!(
            super::result("denied by user\n", true),
            Err("denied by user".into())
        );
    }
}
