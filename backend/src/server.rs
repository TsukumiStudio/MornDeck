use crate::sys::{UnixListener, UnixStream};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use alacritty_terminal::Term;
use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, TermMode};
use alacritty_terminal::vte::ansi::{Color as AColor, CursorShape, NamedColor, Processor, Rgb};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use ratatui::backend::CrosstermBackend;
use ratatui::buffer::{Buffer, CellDiffOption};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::{Frame, Terminal, TerminalOptions, Viewport};
use serde_json::{Value, json};

use crate::hooks;

const SIDEBAR_MIN: u16 = 12;
/// 右の Unread の列の幅の下限
const PREVIEW_MIN: u16 = 16;
/// 右の Unread の列を出しても、タブの端末に残す列
const PREVIEW_KEEP: u16 = 40;
// F12: control+] は Warp などが横取りし、ssh 越しに届かないことがある
const PREFIX: &[u8] = b"\x1b[24~";
/// Shift+F12。サイドバーを隠す・戻す
const TOGGLE_SIDEBAR: &[u8] = b"\x1b[24;2~";

/// 再起動の直前に画面へ流す印。受け取ったクライアントは切れた後につなぎ直す
pub const RESTART_MARK: &[u8] = b"\x1b]7777;mdeck-restart\x07";

pub const IN_INPUT: u8 = 0;
pub const IN_RESIZE: u8 = 1;

#[derive(Clone)]
struct Listener(Sender<Event>);
impl EventListener for Listener {
    fn send_event(&self, e: Event) {
        let _ = self.0.send(e);
    }
}

struct Tab {
    id: u32,
    /// 開いたときのフォルダ。今のフォルダを読めない OS (Windows) で代わりに使う
    start_cwd: String,
    term: Term<Listener>,
    parser: Processor,
    shell_chat: shell_chat::Capture,
    output_dirty: bool,
    events: Receiver<Event>,
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    /// タブの ID。重ならない短いランダムな英数字 (英字で始まる)。API・MCP・webhook・MDECK_TAB で使う。
    /// id (u32) はこのサーバーの中だけで使う取っ手で、外には出さない
    uid: String,
    /// 通し番号の ID を使っていた版から移したタブの、前の番号。移行の間は API の tab 指定やフックの MDECK_TAB で通す
    legacy: Option<u32>,
    title: String,
    /// 名前もタイトルも無いときの表示 (tab N)。N は作ったときに使われていなかった一番小さい番号
    base_title: String,
    name: Option<String>,
    agent: Option<String>,
    state: Option<&'static str>,
    answer: Option<String>,
    answer_seq: u64,
    question: Value,
    /// 再起動で前の選択画面が閉じた。新しい質問や作業が始まるまで知らせる。
    interrupted_choices: bool,
    /// 復元時にエージェントの会話を再開するための情報
    session: Option<String>,
    /// session を受け入れたときの前面のプロセス群。別の会話のフックが、起動し直した会話か中で動く別の会話かを見分ける
    session_pgrp: Option<crate::sys::Pid>,
    /// エージェントを起動したときのオプション。付けるのは args_agent のエージェントを再開するときだけ
    args: Option<String>,
    /// args を付けて起動したエージェント。タブの中で別のエージェントに替えても変わらない
    args_agent: Option<String>,
    /// API や復元でエージェントを起動し、まだ SessionStart が届いていない
    starting: bool,
    /// サーバーの起動時に会話を再開したタブの、再開した時刻。前のサーバーが止めたエージェントの SessionEnd を見分ける
    restored: Option<std::time::Instant>,
    /// タブの持ち主 (owner)。まとめて閉じるときに使う
    owner: Option<String>,
    last_used: u64,
    /// タブ作成、依頼の送信、エージェントの反応のうち最新の時刻。閲覧では進めない。
    updated_at: Option<f64>,
    working_since: Option<f64>,
    /// 送り直しを無視するための依頼 ID と、そのとき返した expect_seq
    requests: Vec<(String, u64)>,
    /// 実行の確認 (Yes / No だけの選択肢) に自動で Yes と答える
    auto_yes: bool,
    /// 完了してから、画面でも API (answer / wait / read など) でもまだ見ていない
    unread: bool,
    /// 自動 Yes に回した確認 (PermissionRequest) を受けた時刻。確認が描かれないまま時間が過ぎたら waiting にする
    auto_wait: Option<std::time::Instant>,
    /// 最後に自動で Yes を押したときの画面。画面が変わるまでは押さない (同じ確認を二度押さない)
    auto_pressed: Option<Vec<String>>,
    /// このタブからフックが一度でも届いた (届かないままエージェントが動いていれば「no hooks」と出す)
    hooked: bool,
    /// 前面のエージェントを今のものと見つけた時刻 (cached_fg_agent)。フックが届かないまま少し経ったら「no hooks」と出す
    fg_since: std::cell::Cell<Option<std::time::Instant>>,
    /// 最近届いたフックの (経路, 中身, 時刻)。settings.json とプラグインの両方から同じものが届いたときに 1 回にする
    recent_hooks: Vec<(String, String, std::time::Instant)>,
    /// 最後にこのタブへ打ち込んだ時刻 (画面からの入力と send / press_keys / choose)。codex のフックをどのタブのものか決めるのに使う
    typed: Option<std::time::Instant>,
    /// codex の入力欄を最初に見た時刻とそのときの画面 (settle_codex)
    codex_prompt: Option<(std::time::Instant, Vec<String>)>,
    failed_stop: bool,
    /// codex が前面にいないのを最後に見た時刻 (settle_codex)
    gone: Option<std::time::Instant>,
    /// auto_pressed の画面で、確定の Enter をもう送った
    auto_entered: bool,
    /// 答えなかったメニューの画面 (auto_yes.log に同じ画面を何度も書かない)
    auto_skipped: Option<Vec<String>>,
    /// 自動 OK で入力欄の候補を打った時刻。少し置いてから Enter を送る (同じ書き込みで送るとペーストの一部として扱われ送信されない)
    auto_ok: Option<std::time::Instant>,
    /// シェルが OSC 7 で知らせた今のフォルダ。他のプロセスのフォルダを読めない OS (Windows) で使う
    osc_cwd: Option<String>,
    /// 出力の切れ目で途切れた OSC 7 の頭 (次の出力とつなげて読む)
    osc_tail: Vec<u8>,
    /// 画面から打っている途中の 1 行 (入力の記録用。Enter で確定する)
    line: inputlog::LineBuf,
    /// フックではなく画面の確認 (screen_waits) で waiting にした
    screen_wait: bool,
    /// ログイン切れ (auth_required) をもう知らせた。次に回答が届く (done) まで、同じタブで何度も知らせない
    auth_alerted: bool,
    /// 画面に出ているログイン切れの行の数 (screen_auth)。増えたときだけ新しいログイン切れとみなす
    auth_lines: usize,
    /// 前面で動いているエージェント (フックの無いときのアイコン) と、調べた時刻。描くたびに調べると重いので 1 秒は使い回す
    fg: std::cell::Cell<(Option<&'static str>, Option<std::time::Instant>)>,
    /// サイドバーでまとめるグループのキー (group_key)。調べるまでは "?"
    group: String,
    /// group を最後に調べた時刻 (1 秒は使い回す)
    group_at: Option<std::time::Instant>,
    /// 実行順のときだけ、フォルダと一緒に前面のコマンドを調べる
    shell_busy: bool,
    /// エージェントのモデルとエフォート (フックと会話の記録から。分からなければ None)
    model: Option<String>,
    effort: Option<String>,
}

impl Tab {
    /// API・マウスなどから送るバイトは、手入力の表示の根拠にしない。
    fn write_untracked_input(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        #[cfg(windows)]
        self.line.invalidate_echo();
        self.writer.write_all(bytes)
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Default)]
struct State {
    /// 最後に操作した画面を出している端末アプリ (macOS の bundle id)。アプリが分からなければ "local"、SSH 越しの画面なら None (押しても何もしない)。通知を押したときに前に出す
    focus_app: Option<String>,
    tabs: Vec<Tab>,
    active: usize,
    cols: u16,
    rows: u16,
    next_id: u32,
    /// 次に作るタブの ID と前の番号 (保存したタブを戻すときに restore が入れる)
    next_ident: Option<(String, Option<u32>)>,
    /// テストでは、新しいタブにも内部の番号と同じ前の番号を付け、番号で指せるようにする。true なら付けない (本番と同じ)
    #[cfg(test)]
    no_legacy: bool,
    next_client: u64,
    clients: Vec<(u64, Sender<Vec<u8>>)>,
    subs: Vec<Sender<String>>,
    dirty: bool,
    /// 届いたフックの数と、最後に届いた時刻 (mdeck doctor で、フックが届いているかを見る)
    hooks_received: u64,
    last_hook: u64,
    /// エージェントごとの {n: タブに入った数, ignored: どのタブのものでもなかった数, last: 最後に入った時刻}
    received: serde_json::Map<String, Value>,
    /// タブの状態か画面が変わるたびに進む。待つ側 (wait / auto_yes_loop) が見逃しを見分ける
    changes: u64,
    full_redraw: bool,
    sock: String,
    hooks: Vec<(&'static str, hooks::Status)>,
    menu: Option<Menu>,
    /// F12 でサイドバーを操作中。cursor は CUR_CONFIG / CUR_EXIT / CUR_TABS.. (タブ) / その次が「+」
    prefix: bool,
    cursor: usize,
    session: Option<SessionPop>,
    sidebar: u16,
    webhooks: Vec<Value>,
    /// owner ごとの webhook。その owner のタブの通知だけを送る
    owner_webhooks: serde_json::Map<String, Value>,
    /// 完了したときの音と通知 (Config で切り替え、config.json に残す)
    alerts: Alerts,
    /// 最後に描いた画面の、マウスで押せる場所
    hits: std::cell::RefCell<Vec<(Rect, Hit)>>,
    /// マウスが乗っているサイドバーの行 (CUR_CONFIG / CUR_EXIT / CUR_TABS.. / 「+」)
    hover: Option<usize>,
    /// マウスの乗っている端末の中の位置 (列, 行)。乗っている URL に下線を引く
    term_hover: Option<(u16, u16)>,
    /// クリックで開いた URL と時刻。少しの間、色を反転して見せる
    link_flash: Option<(String, std::time::Instant)>,
    /// Claude 週次・5 時間・Fable 週次・Codex 週次・Copilot 月次
    usage: [Option<crate::usage::Week>; 5],
    /// Shift+F12 でサイドバーを隠している (上端に 1 行の帯だけ出す)
    hidden: bool,
    /// GitHub にある今より新しい版 (起動のあと 1 日ごとに確かめる)。サイドバーの下に控えめに出す
    update: Option<String>,
    /// 自動確認の次の時刻 (オフなら待ち続ける)
    next_update_check: Option<Instant>,
    /// サーバーが終わったログインセッションに取り残されている (macOS で再ログインした後)。サイドバーに警告を出す
    session_lost: bool,
    /// 終わったログインセッションに残っている codex の常駐デーモン (とその子孫) の pid。サイドバーに警告を出す
    stale_codex: Vec<i32>,
    /// サイドバーで閉じているグループのキー (tabs.json に残す)
    collapsed: std::collections::BTreeSet<String>,
    /// 今いるフォルダ → グループのキー (.git を探した結果)
    git_roots: groups::GitRoots,
}

#[derive(Clone, Debug, PartialEq)]
struct Alerts {
    /// 完了の通知音 (/System/Library/Sounds の名前)。None は鳴らさない
    sound: Option<String>,
    notify: bool,
    /// webhook の届くタブでは鳴らさない・出さない
    quiet_hooked: bool,
    /// 名前順から実行順へ切り替える
    execution_order: bool,
    /// 使用量のゲージ。オフならトークンも記録も読まず、使用量の API も呼ばない
    usage: bool,
    /// タブの中の URL を外側の端末で開けるリンク (OSC 8) にして出す
    links: bool,
    /// zsh のタブで、打っている途中に補完の候補を薄く出す (新しく開くタブから)
    completion: bool,
    /// 右の Unread のプレビューの列を出す
    preview: bool,
    /// 右の列の幅。None は画面に合わせる (1/4 で 24〜48 列)
    preview_width: Option<u16>,
    input_log: bool,
    auto_update_check: bool,
}

impl Default for Alerts {
    fn default() -> Self {
        Alerts {
            sound: None,
            notify: false,
            quiet_hooked: true,
            execution_order: false,
            usage: true,
            links: true,
            completion: true,
            preview: true,
            preview_width: None,
            input_log: true,
            auto_update_check: true,
        }
    }
}

const SOUNDS_DIR: &str = "/System/Library/Sounds";

/// 選べる通知音 (mac のシステムの音の名前)
fn sounds() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(SOUNDS_DIR)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
        .collect();
    v.sort();
    v
}

fn play_sound(name: &str) {
    let path = format!("{SOUNDS_DIR}/{name}.aiff");
    let _ = std::process::Command::new("/usr/bin/afplay")
        .arg(path)
        .spawn()
        .map(|mut c| std::thread::spawn(move || c.wait()));
}

fn config_path(sock: &str) -> std::path::PathBuf {
    std::path::Path::new(sock).with_file_name("config.json")
}

fn read_config(sock: &str) -> serde_json::Map<String, Value> {
    std::fs::read_to_string(config_path(sock))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn load_alerts(sock: &str) -> Alerts {
    let v = Value::Object(read_config(sock));
    let d = Alerts::default();
    let b = |k: &str, d: bool| v[k].as_bool().unwrap_or(d);
    // 前の版はオン/オフ (true は Glass)
    let sound = v["sound"]
        .as_str()
        .map(str::to_string)
        .or_else(|| (v["sound"] == true).then(|| "Glass".into()));
    Alerts {
        sound,
        notify: b("notify", d.notify),
        quiet_hooked: b("quiet_hooked", d.quiet_hooked),
        execution_order: b("execution_order", d.execution_order),
        usage: b("usage", d.usage),
        links: b("links", d.links),
        completion: b("completion", d.completion),
        preview: b("preview", d.preview),
        input_log: b("input_log", d.input_log),
        auto_update_check: b("auto_update_check", d.auto_update_check),
        preview_width: v["preview_width"]
            .as_u64()
            .map(|w| (w.min(u16::MAX as u64) as u16).max(PREVIEW_MIN)),
    }
}

fn save_alerts(sock: &str, a: &Alerts) {
    let v = json!({
        "sound": a.sound, "notify": a.notify, "quiet_hooked": a.quiet_hooked,
        "execution_order": a.execution_order, "usage": a.usage, "links": a.links,
        "completion": a.completion, "preview": a.preview, "preview_width": a.preview_width,
        "input_log": a.input_log, "auto_update_check": a.auto_update_check,
    });
    log_event(sock, "config", &v);
    // 別の版で追加した設定は消さない。
    let mut saved = read_config(sock);
    if let Value::Object(updates) = v {
        saved.extend(updates);
    }
    let _ = write_atomic(&config_path(sock), &Value::Object(saved).to_string());
}

/// 完了したタブを見ていないときに、通知音と macOS の通知を出す
/// ログイン切れは、通知の設定 (Popup when done、webhook があれば鳴らさない) にかかわらず必ず知らせる。
/// エージェントが止まったまま誰も気づかないと、そのタブに送った依頼が全部止まるため
fn alert_auth(st: &State, i: usize) {
    #[cfg(test)]
    {
        let _ = (st, i);
        AUTH_ALERTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    #[cfg(not(test))]
    alert_auth_now(st, i);
}

/// テストで alert_auth が呼ばれた回数 (本物の通知は出さない)
#[cfg(test)]
static AUTH_ALERTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(not(test))]
fn alert_auth_now(st: &State, i: usize) {
    if let Some(name) = &st.alerts.sound {
        play_sound(name);
    }
    let t = &st.tabs[i];
    let name = t.name.clone().unwrap_or_else(|| t.title.clone());
    let text: String = t.question["message"]
        .as_str()
        .unwrap_or("The agent needs to log in again (/login)")
        .chars()
        .take(120)
        .collect();
    let sock = st.sock.clone();
    let click = click_key(st, t.id);
    std::thread::spawn(move || {
        let subtitle = format!("{name}: login required");
        if let Err(e) = crate::notify::post(&subtitle, &text, &click) {
            log_event(&sock, "popup", &json!({"error": e}));
        }
    });
}

fn alert(st: &State, i: usize) {
    let a = &st.alerts;
    let t = &st.tabs[i];
    let hooked = !st.webhooks.is_empty()
        || t.owner
            .as_ref()
            .and_then(|o| st.owner_webhooks.get(o))
            .and_then(Value::as_array)
            .is_some_and(|l| !l.is_empty());
    if a.quiet_hooked && hooked {
        return;
    }
    if let Some(name) = &a.sound {
        play_sound(name);
    }
    if a.notify {
        let name = t.name.clone().unwrap_or_else(|| t.title.clone());
        let text: String = t
            .answer
            .as_deref()
            .unwrap_or("done")
            .chars()
            .take(120)
            .collect();
        // 許可を尋ねている間などは待つことがあるので、別のスレッドで出す。
        // 出せないときに osascript で出すと、スクリプトエディタの名前で出て押すとスクリプトエディタが開くので、理由を残すだけにする
        let sock = st.sock.clone();
        let click = click_key(st, t.id);
        std::thread::spawn(move || {
            let subtitle = format!("{name} finished");
            if let Err(e) = crate::notify::post(&subtitle, &text, &click) {
                log_event(&sock, "popup", &json!({"error": e}));
            }
        });
    }
}

/// 通知を押したときに使う「タブの番号|端末アプリ」。押されて起動した mdeck が読めるよう、最後の分を ~/.mdeck/last-alert にも残す
/// (押した知らせを macOS から受け取れなかったときの代わり)
fn click_key(st: &State, tab: u32) -> String {
    let uid = st
        .pos(tab)
        .map(|i| st.tabs[i].uid.clone())
        .unwrap_or_default();
    let key = format!("{uid}|{}", st.focus_app.as_deref().unwrap_or(""));
    let _ = std::fs::write(last_alert_path(&st.sock), format!("mdeck|{key}|"));
    key
}

fn last_alert_path(sock: &str) -> std::path::PathBuf {
    std::path::Path::new(sock).with_file_name("last-alert")
}

/// 通知は MornDeck.app の名前で出す (crate::notify)
#[cfg(target_os = "macos")]
const POPUP_FIX: &str = "System Settings → Notifications → MornDeck";
#[cfg(windows)]
fn popup_fix() -> &'static str {
    "Windows Settings → System → Notifications → MornDeck"
}

#[cfg(all(unix, not(target_os = "macos")))]
fn popup_fix() -> &'static str {
    "install notify-send (libnotify-bin) and run a desktop notification service"
}

#[cfg(target_os = "macos")]
fn popup_fix() -> &'static str {
    POPUP_FIX
}
/// SHELL が無いときにタブで動かすシェル
#[cfg(target_os = "macos")]
const DEFAULT_SHELL: &str = "/bin/zsh";
#[cfg(all(unix, not(target_os = "macos")))]
const DEFAULT_SHELL: &str = "/bin/sh";
#[cfg(windows)]
const DEFAULT_SHELL: &str = "powershell.exe";

/// タブのシェルを決める環境変数。Windows の SHELL は決まりが無く、OpenSSH は ssh のセッションに cmd.exe を入れるので見ない
#[cfg(windows)]
const SHELL_ENV: &str = "MDECK_SHELL";
#[cfg(not(windows))]
const SHELL_ENV: &str = "SHELL";

fn is_zsh(shell: &str) -> bool {
    std::path::Path::new(shell).file_name() == Some("zsh".as_ref())
}

/// 補完のプレビューの組み込みを、ソケットと同じフォルダの shell/zsh に置く。戻り値は ZDOTDIR に渡すフォルダ
fn write_zsh_preview(sock: &str) -> std::io::Result<std::path::PathBuf> {
    let dir = std::path::Path::new(sock)
        .with_file_name("shell")
        .join("zsh");
    std::fs::create_dir_all(&dir)?;
    for (name, body) in [
        (".zshenv", include_str!("shell/zshenv")),
        ("preview.zsh", include_str!("shell/preview.zsh")),
    ] {
        let path = dir.join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(body) {
            write_atomic(&path, body)?;
        }
    }
    Ok(dir)
}

/// SHELL が無いときのシェル。Windows は PowerShell 7 (pwsh) が入っていればそちら
fn default_shell() -> String {
    #[cfg(windows)]
    if let Some(p) = std::env::var_os("PATH")
        .iter()
        .flat_map(std::env::split_paths)
        .map(|d| d.join("pwsh.exe"))
        .find(|p| crate::sys::is_executable(p))
    {
        return p.to_string_lossy().into_owned();
    }
    DEFAULT_SHELL.into()
}

fn is_powershell(shell: &str) -> bool {
    let name = shell
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    name == "powershell" || name == "pwsh"
}

/// PowerShell は今のフォルダを端末へ知らせない。プロンプトを出すたびに OSC 7 で知らせるよう、
/// 利用者のプロファイルを読んだ後のプロンプトを包む (表示は変えない)。Windows PowerShell 5.1 でも動く書き方にする
const PWSH_OSC7: &str = r#"$global:__mdeck_prompt = $function:prompt; function global:prompt { $l = $executionContext.SessionState.Path.CurrentLocation; if ($l.Provider.Name -eq 'FileSystem') { [Console]::Write([char]27 + ']7;file://' + $env:COMPUTERNAME + '/' + ($l.ProviderPath -replace '\\', '/') + [char]7) }; & $global:__mdeck_prompt }"#;

/// 出力から OSC 7 (ESC ] 7 ; file://host/path BEL か ESC \) を探し、最後に知らせたフォルダを返す。
/// 出力の切れ目で途切れた頭は tail に残し、次の出力とつなげる
fn scan_osc7(tail: &mut Vec<u8>, buf: &[u8]) -> Option<String> {
    const HEAD: &[u8] = b"\x1b]7;";
    let joined: Vec<u8>;
    let data: &[u8] = if tail.is_empty() {
        buf
    } else {
        joined = [tail.as_slice(), buf].concat();
        &joined
    };
    let mut found = None;
    let mut rest = data;
    let mut left: &[u8] = &[];
    while let Some(i) = rest.windows(HEAD.len()).position(|w| w == HEAD) {
        let body = &rest[i + HEAD.len()..];
        let end = body
            .iter()
            .position(|&b| b == 0x07)
            .map(|e| (e, e + 1))
            .into_iter()
            .chain(
                body.windows(2)
                    .position(|w| w == b"\x1b\\")
                    .map(|e| (e, e + 2)),
            )
            .min();
        match end {
            Some((e, next)) => {
                if let Some(d) = osc7_path(&body[..e]) {
                    found = Some(d);
                }
                rest = &body[next..];
            }
            None => {
                left = &rest[i..];
                break;
            }
        }
    }
    // 途切れた頭が無ければ、末尾が ESC ] 7 の途中でないかだけ見る
    if left.is_empty() {
        let keep = (1..HEAD.len())
            .rev()
            .find(|&k| data.ends_with(&HEAD[..k]))
            .unwrap_or(0);
        left = &data[data.len() - keep..];
    }
    // 終わりの来ない長いものは捨てる
    *tail = if left.len() <= 4096 {
        left.to_vec()
    } else {
        Vec::new()
    };
    found
}

/// file://host/path を今のフォルダにする。%XX は戻す。Windows の /C:/x は C:\x にする
fn osc7_path(body: &[u8]) -> Option<String> {
    let url = std::str::from_utf8(body).ok()?.strip_prefix("file://")?;
    let path = &url[url.find('/')?..];
    let mut out = Vec::new();
    let b = path.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = path
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    let p = String::from_utf8(out).ok()?;
    let p = match p.as_bytes() {
        [b'/', d, b':', ..] if d.is_ascii_alphabetic() => p[1..].replace('/', "\\"),
        _ => p,
    };
    (!p.is_empty()).then_some(p)
}

/// 通知音とポップアップを今の設定で実際に出し、1 行ずつ結果を返す (設定の「Test sound and popup」)
fn test_alerts(a: &Alerts, click: &str) -> Vec<String> {
    let run = |c: &mut std::process::Command| match c.output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    };
    let sound =
        match &a.sound {
            None => "Sound: none selected (choose one above)".to_string(),
            Some(name) => match run(std::process::Command::new("/usr/bin/afplay")
                .arg(format!("{SOUNDS_DIR}/{name}.aiff")))
            {
                Ok(()) => format!("Sound: played {name}"),
                Err(e) => format!("Sound: failed: {e}"),
            },
        };
    let off = if a.notify {
        ""
    } else {
        " (\"Popup when done\" is off)"
    };
    let popup = match crate::notify::post("MornDeck test", "Test notification", click) {
        Ok(()) => vec![
            format!("Popup: sent{off}"),
            format!("  No banner? Allow: {}", popup_fix()),
        ],
        Err(e) => vec![
            format!("Popup: not shown: {e}"),
            format!("  Check: {}", popup_fix()),
        ],
    };
    std::iter::once(sound).chain(popup).collect()
}

/// サイドバーでタブを選んで → で開く、そのタブのメニュー
struct SessionPop {
    tab: u32,
    sel: usize,
    name: Option<LineEdit>,
    notice: Option<String>,
    /// 「タブを削除」を選んだ。「削除しない」/「削除する」を選ばせる (エージェントの会話ごと終わるので)
    confirm_close: bool,
}

#[derive(Clone, PartialEq, Debug)]
enum SessionItem {
    Name,
    Dest,
    AutoYes,
    Close,
    Done,
    KeepOpen,
    ConfirmClose,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    /// サイドバーを隠しているときの上端の帯 (押すとサイドバーを戻す)
    TopBar,
    /// サイドバーの行 (CUR_CONFIG / CUR_EXIT / CUR_TABS.. / 「+」)
    Side(usize),
    /// サイドバーの境界 (ドラッグで幅を変える)
    Border,
    /// Config の項目 (選べる行の位置)
    MenuRow(usize),
    /// Config の通知先の行のボタン (DEST_EDIT / DEST_TEST / DEST_DELETE)
    MenuButton(usize, u8),
    /// タブのメニューの項目
    TabRow(usize),
    /// 右の列の Unread のタブ (タブの位置)
    Preview(usize),
    /// 右の列の境界 (ドラッグで幅を変える)
    PreviewBorder,
}

/// 1 行の入力欄。back は入力位置 (末尾から何文字手前か。0 で末尾)
#[derive(Clone, Default, Debug)]
struct LineEdit {
    buf: String,
    back: usize,
}

impl LineEdit {
    fn new(s: impl Into<String>) -> Self {
        LineEdit {
            buf: s.into(),
            back: 0,
        }
    }

    /// キー 1 つ分を処理し、使ったバイト数と Enter だったかを返す。←/→ で入力位置を動かし、BS で消す。
    /// Esc や他のエスケープ列は何もしない (やめるのは F12)
    fn key(&mut self, rest: &[u8]) -> (usize, bool) {
        let starts = |a: &[u8], b: &[u8]| rest.starts_with(a) || rest.starts_with(b);
        let used = if rest[0] == 0x1b { esc_len(rest) } else { 1 };
        let len = self.buf.chars().count();
        self.back = self.back.min(len);
        let at = self
            .buf
            .char_indices()
            .nth(len - self.back)
            .map_or(self.buf.len(), |(i, _)| i);
        match rest[0] {
            _ if starts(b"\x1b[D", b"\x1bOD") => self.back = (self.back + 1).min(len),
            _ if starts(b"\x1b[C", b"\x1bOC") => self.back = self.back.saturating_sub(1),
            b'\r' => return (1, true),
            0x7f | 0x08 => {
                if let Some((i, _)) = self.buf[..at].char_indices().next_back() {
                    self.buf.remove(i);
                }
            }
            c if c < 0x20 || c == 0x1b => {}
            _ => {
                let n = rest
                    .iter()
                    .position(|c| *c < 0x20 || *c == 0x7f)
                    .unwrap_or(rest.len());
                self.buf
                    .insert_str(at, &String::from_utf8_lossy(&rest[..n]));
                return (n, false);
            }
        }
        (used, false)
    }

    /// 入力位置に ▏ を入れた表示
    fn shown(&self) -> String {
        let at = self.buf.chars().count().saturating_sub(self.back);
        format!(
            "{}▏{}",
            self.buf.chars().take(at).collect::<String>(),
            self.buf.chars().skip(at).collect::<String>()
        )
    }
}

/// サイドバー上部の行 (Config, Exit, タブの一覧の先頭)。見出し「MornDeck vX」は入れば 1 行、狭ければ 2 行。「+」はタブの最後尾
fn rows(sidebar: u16) -> (u16, u16, u16) {
    let head = if sidebar as usize >= head_title().chars().count() + 2 {
        1
    } else {
        2
    };
    (head, head + 1, head + 3)
}

fn head_title() -> String {
    format!("MornDeck v{}", env!("CARGO_PKG_VERSION"))
}
/// サイドバー下部でタブを描かない行数 (使用量 6 行・フックの警告 2 行・F12 と Shift+F12 の案内 2 行)。
/// Claude の追加枠は 1 枠あたり 2 行。
const FOOTER: u16 = 10;

fn footer(st: &State) -> u16 {
    FOOTER + 2 * st.usage[1..=2].iter().flatten().count() as u16
}
/// 項目の文字の列。タブは 1 列目にエージェント、2 列目に状態を出す
const LABEL_X: u16 = 4;

/// 画面に並べられるタブの数と「+」の行。入りきらないときも「+」の行は残す
fn tab_rows(tabs: usize, height: u16, sidebar: u16, footer: u16) -> (usize, u16) {
    let top = rows(sidebar).2;
    let fit = height.saturating_sub(footer + top + 1) as usize;
    let shown = tabs.min(fit);
    (shown, top + shown as u16)
}
const CUR_CONFIG: usize = 0;
const CUR_EXIT: usize = 1;
const CUR_TABS: usize = 2;

struct Menu {
    sel: usize,
    notice: Option<String>,
    /// 通知テストの結果 (1 行ずつ)。次のキーで消える
    report: Vec<String>,
    /// アップデート確認で見つけた、今より新しい版
    update: Option<String>,
    /// 通知先の入力中
    edit: Option<DestEdit>,
    /// 通知先の行で ←/→ で選ぶ操作 (DEST_EDIT / DEST_TEST / DEST_DELETE。削除の確認中は「削除しない」(EDIT の位置) か「削除する」)
    act: u8,
    /// 通知先の削除を確かめている
    confirm: bool,
}

/// 通知先の行のボタン
const DEST_EDIT: u8 = 0;
const DEST_TEST: u8 = 1;
const DEST_DELETE: u8 = 2;
/// ボタンの (左端からの位置, 幅): " Edit " / " Test " / " Delete "。確認中は " Keep " と " Delete " を同じ位置に出す
const DEST_BUTTONS: [(u16, u16); 3] = [(0, 6), (7, 6), (14, 8)];

impl Menu {
    fn new(sel: usize) -> Self {
        Menu {
            sel,
            notice: None,
            report: Vec::new(),
            update: None,
            edit: None,
            act: DEST_EDIT,
            confirm: false,
        }
    }
}

/// 通知先の入力。追加は名前 → URL の順、編集は URL だけ
struct DestEdit {
    /// 編集する通知先の元の (名前, URL)。None は追加
    target: Option<(String, String)>,
    /// 決めた名前。None なら名前を入力中
    name: Option<String>,
    line: LineEdit,
}

/// new_tab の yolo で付ける、確認もサンドボックスも無しで動かすフラグ
const YOLO: [(&str, &str); 3] = [
    ("claude", "--dangerously-skip-permissions"),
    ("codex", "--dangerously-bypass-approvals-and-sandbox"),
    ("copilot", "--yolo"),
];
const AGENTS: [&str; 3] = ["claude", "codex", "copilot"];

/// Config の行。Head は見出し (選べない)。並びは menu_rows
#[derive(Clone, PartialEq, Debug)]
enum Row {
    Head(&'static str),
    /// 「更新を確認」。新しい版が見つかると「更新を反映」に変わる
    Update,
    AutoUpdateCheck,
    InputLog,
    /// hooks::status() の順 (claude, codex, copilot)
    Hook(usize),
    Sidebar,
    TabOrder,
    /// 使用量のゲージを出すか
    Usage,
    /// URL を外側の端末で開けるリンクにするか
    Links,
    Completion,
    /// 右の Unread のプレビュー
    Preview,
    /// 右の Unread のプレビューの幅
    PreviewWidth,
    Sound,
    Popup,
    Quiet,
    /// 通知先の (名前, URL)。Enter で通知先の一覧を開いて編集する
    Dest(String, String),
    AddDest,
    /// 通知音とポップアップを試す
    TestAlert,
    Close,
}

fn menu_rows(st: &State) -> Vec<Row> {
    let mut v = vec![
        Row::Update,
        Row::AutoUpdateCheck,
        Row::InputLog,
        Row::Head("Hooks"),
    ];
    v.extend((0..st.hooks.len()).map(Row::Hook));
    v.extend([
        Row::Head("Appearance"),
        Row::Sidebar,
        Row::TabOrder,
        Row::Usage,
        Row::Links,
        Row::Completion,
        Row::Preview,
        Row::PreviewWidth,
        Row::Head("Notifications"),
        Row::Sound,
        Row::Popup,
        Row::Quiet,
        Row::TestAlert,
        Row::Head("Webhooks"),
    ]);
    for (name, list) in &st.owner_webhooks {
        for h in list.as_array().into_iter().flatten() {
            v.push(Row::Dest(
                name.clone(),
                h["url"].as_str().unwrap_or("").to_string(),
            ));
        }
    }
    v.extend([Row::AddDest, Row::Close]);
    v
}

/// 選べる行だけの並び (Menu::sel はこの位置)
fn menu_choices(st: &State) -> Vec<Row> {
    menu_rows(st)
        .into_iter()
        .filter(|r| !matches!(r, Row::Head(_)))
        .collect()
}

/// その行の選択位置
#[cfg(test)]
fn menu_sel(st: &State, want: impl Fn(&Row) -> bool) -> usize {
    menu_choices(st).iter().position(want).unwrap_or(0)
}

// API (api.github.com) は未認証だと IP ごとに 1 時間 60 回で尽きるので、リダイレクト先 (.../releases/tag/vX) から読む
const RELEASES_URL: &str = "https://github.com/TsukumiStudio/MornDeck/releases/latest";
// 新しい版を一度起動して初回の検査をここで済ませ、フックや MCP の起動で待たせない。
// 最後にサーバーを新しい版で起動し直す (この更新用のタブは戻さない)。
// brew upgrade の自動 update は間隔 (既定 24 時間) 内だと飛ばされ、tap が古いまま「更新なし」で終わるので先に update する
#[cfg(target_os = "macos")]
const UPGRADE_CMD: &str = r#"brew update --quiet; HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_AUTOREMOVE=1 HOMEBREW_NO_ASK=1 brew upgrade --cask morndeck && mdeck --version && mdeck api "{\"cmd\":\"restart\",\"except\":\"$MDECK_TAB\"}""#;

// Linux (tar.gz で入れたもの) では、入れ替え方を案内する。タブのシェルが fish などでも動くよう、sh に渡す
#[cfg(all(unix, not(target_os = "macos")))]
const UPGRADE_CMD: &str = r#"sh -c 'echo "Download the new mdeck-<version>-linux-$(uname -m).tar.gz from https://github.com/TsukumiStudio/MornDeck/releases/latest, install the mdeck inside it over the current one with: install -m 755 <folder>/mdeck \"$(command -v mdeck)\" (cp fails while the server runs), then run: mdeck restart"'"#;

// ネイティブの Windows 版 (タブのシェルは PowerShell)。動いている exe は上書きできないが名前は変えられるので、
// リリースの zip を落として開き、動いている exe を mdeck.old-*.exe へ退けてから新しいものを置き、新しい版でサーバーを起動し直す。
// 前回退けた exe は、そのサーバーが止まっていれば消せるので消す。Windows PowerShell 5.1 でも動く書き方にする
#[cfg(any(windows, test))]
const UPGRADE_PS: &str = r#"$ErrorActionPreference = 'Stop'; $exe = '{EXE}'; $arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' }; $rel = Invoke-RestMethod -UseBasicParsing https://api.github.com/repos/TsukumiStudio/MornDeck/releases/latest; $asset = $rel.assets | Where-Object { $_.name -like "MornDeck-*-windows-$arch.zip" } | Select-Object -First 1; if (-not $asset) { throw "no Windows $arch zip in $($rel.tag_name)" }; $tmp = Join-Path $env:TEMP "mdeck-update-$PID"; New-Item -ItemType Directory -Force $tmp | Out-Null; Write-Host "Downloading $($asset.name)"; Invoke-WebRequest -UseBasicParsing $asset.browser_download_url -OutFile "$tmp\m.zip"; Expand-Archive -Force "$tmp\m.zip" "$tmp\x"; & "$tmp\x\mdeck.exe" --version; if ($LASTEXITCODE) { throw 'the downloaded mdeck.exe does not run' }; $dir = Split-Path $exe; Get-ChildItem $dir -Filter 'mdeck.old-*.exe' | Remove-Item -ErrorAction SilentlyContinue; Rename-Item $exe "mdeck.old-$PID.exe"; Copy-Item "$tmp\x\mdeck.exe" $exe; Remove-Item -Recurse -Force $tmp; & $exe --version; & $exe api ('{"cmd":"restart","except":"' + $env:MDECK_TAB + '"}')"#;

/// Config の「Install update」で、新しいタブに打ち込む更新のコマンド
#[cfg(not(windows))]
fn upgrade_cmd() -> String {
    UPGRADE_CMD.into()
}

#[cfg(windows)]
fn upgrade_cmd() -> String {
    let exe = std::env::current_exe().unwrap_or_else(|_| persist::server_exe());
    upgrade_ps(&exe.to_string_lossy())
}

/// exe のパスは PowerShell の '…' に入れる (' は 2 つ重ねる)
#[cfg(any(windows, test))]
fn upgrade_ps(exe: &str) -> String {
    UPGRADE_PS.replace("{EXE}", &exe.replace('\'', "''"))
}

/// フックの行。「フック」の見出しの下に 1 段下げて並べる
fn hook_item(hooks: &[(&str, hooks::Status)], i: usize) -> (String, String) {
    let Some((a, s)) = hooks.get(i) else {
        return Default::default();
    };
    let name = match *a {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "copilot" => "GitHub Copilot",
        other => other,
    };
    (format!("  {name}"), s.label(a))
}

/// フックの項目を選んでいるときに Enter で何をするか
fn hook_verb(s: hooks::Status) -> &'static str {
    match s {
        hooks::Status::NoAgent => "↑↓/jk select  F12 close",
        hooks::Status::Missing => "↑↓/jk select  Enter install  F12 close",
        hooks::Status::Outdated(_) => "↑↓/jk select  Enter update  x remove  F12 close",
        hooks::Status::Current => {
            "↑↓/jk select  Enter reinstall  p plugin  s settings.json  x remove  F12 close"
        }
        hooks::Status::Blocked { plugin_helps: true } => {
            "↑↓/jk select  p install as plugin  x remove  F12 close"
        }
        hooks::Status::Blocked {
            plugin_helps: false,
        } => "↑↓/jk select  x remove  F12 close",
        hooks::Status::Plugin => {
            "↑↓/jk select  Enter reinstall  s settings.json  x remove  F12 close"
        }
    }
}

/// 行の項目名と設定値。見出しの下の行は 1 段下げる
fn row_text(row: &Row, m: &Menu, st: &State) -> (String, String) {
    let on = |b: bool| {
        if b {
            "on".to_string()
        } else {
            "off".to_string()
        }
    };
    let sub = |l: &str| format!("  {l}");
    match row {
        Row::Head(h) => (h.to_string(), String::new()),
        Row::Update => match &m.update {
            Some(v) => (
                "Install update".into(),
                format!("v{} → v{v}", env!("CARGO_PKG_VERSION")),
            ),
            None => ("Check for updates".into(), String::new()),
        },
        Row::AutoUpdateCheck => (
            sub("Automatic update checks"),
            format!("← {} →", on(st.alerts.auto_update_check)),
        ),
        Row::InputLog => (sub("Input log"), format!("← {} →", on(st.alerts.input_log))),
        Row::Hook(i) => hook_item(&st.hooks, *i),
        Row::Sidebar => (sub("Sidebar width"), format!("← {} →", st.sidebar)),
        Row::TabOrder => {
            let order = if st.alerts.execution_order {
                "Execution"
            } else {
                "Name"
            };
            (sub("Tab order"), format!("← {order} →"))
        }
        Row::Usage => (sub("Usage gauge"), format!("← {} →", on(st.alerts.usage))),
        Row::Links => (
            sub("Clickable links"),
            format!("← {} →", on(st.alerts.links)),
        ),
        Row::Completion => (
            sub("Completion preview"),
            format!("← {} →", on(st.alerts.completion)),
        ),
        Row::Preview => (
            sub("Unread preview"),
            format!("← {} →", on(st.alerts.preview)),
        ),
        Row::PreviewWidth => (
            sub("Unread preview width"),
            match st.alerts.preview_width {
                Some(w) => format!("← {w} →"),
                None => format!("← auto ({}) →", st.preview_wanted()),
            },
        ),
        Row::Sound => (
            sub("Sound when done"),
            format!("← {} →", st.alerts.sound.as_deref().unwrap_or("none")),
        ),
        Row::Popup => (
            sub("Popup when done"),
            format!("← {} →", on(st.alerts.notify)),
        ),
        Row::Quiet => (
            sub("Mute if webhook"),
            format!("← {} →", on(st.alerts.quiet_hooked)),
        ),
        Row::Dest(name, url) => match &m.edit {
            Some(e) if e.target.as_ref() == Some(&(name.clone(), url.clone())) => {
                (sub(name), format!("URL: {}", e.line.shown()))
            }
            _ => (sub(name), url.clone()),
        },
        Row::AddDest => match &m.edit {
            Some(DestEdit {
                target: None,
                name: None,
                line,
            }) => (sub("Name"), line.shown()),
            Some(DestEdit {
                target: None,
                name: Some(n),
                line,
            }) => (sub(n), format!("URL: {}", line.shown())),
            _ => (sub("+ Add webhook"), String::new()),
        },
        Row::TestAlert => (sub("Test sound and popup"), String::new()),
        Row::Close => ("Close (F12)".into(), String::new()),
    }
}

/// Config の各行の表示。項目名と設定値の 2 列で、設定値の始まりを揃える
fn menu_lines(m: &Menu, st: &State) -> Vec<(Row, String)> {
    let w = |s: &str| ratatui::text::Line::from(s).width();
    let rows = menu_rows(st);
    let texts: Vec<(String, String)> = rows.iter().map(|r| row_text(r, m, st)).collect();
    let col = rows
        .iter()
        .zip(&texts)
        .filter(|(r, _)| !matches!(r, Row::Head(_) | Row::Dest(..)))
        .map(|(_, (l, _))| w(l))
        .max()
        .unwrap_or(0)
        + 2;
    rows.into_iter()
        .zip(texts)
        .map(|(r, (l, v))| {
            let text = if v.is_empty() {
                l
            } else {
                format!("{l}{}{v}", " ".repeat(col.saturating_sub(w(&l)).max(2)))
            };
            (r, text)
        })
        .collect()
}

fn version_parts(v: &str) -> Vec<u32> {
    v.trim_start_matches('v')
        .split('.')
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

/// GitHub の最新リリースの版。新しいものがあれば Some。
fn check_update() -> Result<Option<String>, String> {
    let out = std::process::Command::new(crate::sys::CURL)
        .args([
            "-q",
            "-fsS",
            "-m",
            "10",
            "-o",
            crate::sys::DEV_NULL,
            "-w",
            "%{redirect_url}",
            RELEASES_URL,
        ])
        .output()
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "request failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let url = String::from_utf8_lossy(&out.stdout);
    let tag = url
        .rsplit_once("/tag/")
        .map(|x| x.1.trim())
        .ok_or_else(|| format!("cannot read the version: {url}"))?;
    let latest = tag.trim_start_matches('v').to_string();
    Ok((version_parts(&latest) > version_parts(env!("CARGO_PKG_VERSION"))).then_some(latest))
}

/// タブが作業中か。エージェントが working のときと、シェルの前面でエージェント以外のもの (ビルドなど) が動いているとき。
/// 待っているだけのエージェント (done・waiting など) と、何も動かしていないシェルは作業中ではない (mdeck recover はこれが無くなるまで待つ)
fn busy(t: &Tab) -> bool {
    status(t) == Some("working") || shell_busy(t)
}

fn shell_busy(t: &Tab) -> bool {
    let shell = t.child.process_id().map(|p| p as crate::sys::Pid);
    match fg_pid(t) {
        Some(fg) => Some(fg) != shell && fg_agent(Some(fg)).is_none(),
        None => false,
    }
}

/// 30 秒ごとに、サーバーと codex の常駐デーモンが終わったログインセッションに取り残されていないかを見る
fn session_loop(s: Shared, sock: String, mut last_pruned_day: i64) {
    loop {
        inputlog::prune_new_day(&sock, now_secs() as i64, &mut last_pruned_day);
        let lost = crate::sys::session_lost();
        let codex = crate::sys::stale_codex_daemons().0;
        {
            let mut st = lock(&s);
            if st.session_lost != lost || st.stale_codex != codex {
                log_event(
                    &st.sock,
                    "session",
                    &json!({"lost": lost, "stale_codex": codex}),
                );
                (st.session_lost, st.stale_codex) = (lost, codex);
                mark(&s, &mut st);
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(30));
    }
}

/// 起動の 1 分後と、そのあと 1 日ごと。Config でオフにすると待ち、オンに戻すとすぐ確認する。
fn update_loop(s: Shared) {
    let mut st = lock(&s);
    loop {
        let Some(due) = st.next_update_check else {
            st =
                s.2.wait_while(st, |st| st.next_update_check.is_none())
                    .unwrap_or_else(|e| e.into_inner());
            continue;
        };
        let now = Instant::now();
        if due > now {
            st =
                s.2.wait_timeout_while(st, due - now, |st| st.next_update_check == Some(due))
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            continue;
        }
        let next = Some(now + Duration::from_secs(24 * 60 * 60));
        st.next_update_check = next;
        drop(st);
        let result = check_update();
        st = lock(&s);
        // 確認中にオフにされたら表示は変えない。手動確認にはこの設定を使わない。
        if st.next_update_check == next
            && let Ok(v) = result
            && st.update != v
        {
            st.update = v;
            mark(&s, &mut st);
        }
    }
}

/// .1 は描画スレッドを、.2 は状態や画面の変化を待つスレッド (wait / auto_yes_loop) を起こす
type Shared = Arc<(Mutex<State>, Condvar, Condvar)>;

fn lock(s: &Shared) -> MutexGuard<'_, State> {
    s.0.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    fn inner_size(&self) -> (u16, u16) {
        (
            self.cols
                .saturating_sub(self.side() + self.preview())
                .max(2),
            self.rows.saturating_sub(self.hidden as u16).max(1),
        )
    }
    /// 右の列に出す Unread のタブ (表示中のタブを除く、完了してまだ見ていないもの)
    fn preview_tabs(&self) -> Vec<usize> {
        (0..self.tabs.len())
            .filter(|&i| {
                i != self.active && self.tabs[i].unread && self.tabs[i].state == Some("done")
            })
            .collect()
    }
    /// 右の Unread の列の幅。設定でオンで、Unread のタブがあるときだけ出す (無ければ 0)。
    /// タブの端末に 40 列を残せる分まで縮め、16 列も取れなければ出さない
    fn preview(&self) -> u16 {
        if !self.alerts.preview || self.preview_tabs().is_empty() {
            return 0;
        }
        let room = self.cols.saturating_sub(self.side() + PREVIEW_KEEP);
        // 入りきらなければ縮める。PREVIEW_MIN 列も取れなければ出さない
        let w = self.preview_wanted().min(room);
        if w >= PREVIEW_MIN { w } else { 0 }
    }
    /// 決めてある右の列の幅 (決めていなければ画面の 1/4 で 24〜48 列)
    fn preview_wanted(&self) -> u16 {
        self.alerts
            .preview_width
            .unwrap_or_else(|| (self.cols / 4).clamp(24, 48))
    }
    /// 描いているサイドバーの幅 (隠していれば 0)
    fn side(&self) -> u16 {
        if self.hidden { 0 } else { self.sidebar }
    }
    fn tab(&mut self, id: u32) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }
    fn emit(&mut self, v: Value) {
        log_event(&self.sock, "event", &v);
        let line = v.to_string();
        self.subs.retain(|s| s.send(line.clone()).is_ok());
    }
    fn tab_json(&self, i: usize) -> Value {
        let t = &self.tabs[i];
        let is_busy = busy(t);
        let working_since = if is_busy && t.agent.is_none() {
            t.shell_chat.started_at()
        } else {
            t.working_since
        };
        let mut tab = json!({
            "id": t.uid, "legacy_id": t.legacy, "name": t.name, "title": t.title, "agent": t.agent, "state": status(t), "busy": is_busy, "active": i == self.active,
            "working_since": working_since,
            "owner": t.owner, "cwd": tab_cwd(t), "group": t.group, "last_used": t.last_used, "updated_at": t.updated_at,
            "auto_yes": t.auto_yes, "unread": t.unread, "model": t.model, "effort": t.effort, "yolo": t.args.as_deref().filter(|_| t.agent.is_none() || t.agent == t.args_agent).is_some_and(|a| YOLO.iter().any(|(_, f)| a.contains(f))),
        });
        if t.interrupted_choices {
            tab["interrupted_choices"] = json!(true);
        }
        tab
    }
    /// API の `tab` は番号 (id) でも名前でもよい。
    /// API の tab は番号でも名前でもよい。数字だけの文字列は番号として探す (数字だけの名前は付けられない)
    /// API の tab 指定のタブの位置。タブの ID・名前のほか、移行の間は前の番号 (数字か数字だけの文字列) でも指せる
    fn find(&self, v: &Value) -> Result<usize, String> {
        let legacy = match v {
            Value::Number(n) => n.as_u64(),
            Value::String(t) if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) => {
                t.parse().ok()
            }
            // 空の名前は、名前の無いタブを指さない
            Value::String(t) if !t.is_empty() => None,
            _ => return Err(invalid("tab (id or name) is required")),
        };
        let i = match legacy {
            Some(n) => self
                .tabs
                .iter()
                .position(|t| t.legacy.map(u64::from) == Some(n)),
            None => {
                let v = v.as_str();
                self.tabs
                    .iter()
                    .position(|t| Some(t.uid.as_str()) == v)
                    .or_else(|| self.tabs.iter().position(|t| t.name.as_deref() == v))
            }
        };
        i.ok_or_else(|| format!("no_such_tab: no such tab: {v}"))
    }
    /// MDECK_TAB や caller の値 (タブの ID、移行の間は前の番号) のタブの内部の番号。名前では探さない
    fn by_env(&self, v: &Value) -> Option<u32> {
        let s = match v {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.trim().to_string(),
            _ => return None,
        };
        if s.is_empty() {
            return None;
        }
        self.tabs
            .iter()
            .find(|t| t.uid == s || t.legacy.is_some_and(|n| n.to_string() == s))
            .map(|t| t.id)
    }
    /// 内部の番号のタブの位置
    fn pos(&self, id: u32) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }
    fn check_name(&self, name: &str, except: Option<u32>) -> Result<(), String> {
        validate_name(
            name,
            self.tabs
                .iter()
                .filter(|t| Some(t.id) != except)
                .filter_map(|t| t.name.as_deref()),
        )
    }
    /// subscribe に流し、webhook に送るもの (hooked_event) は全体の webhook と、タブの owner の webhook にも送る
    fn notify(&mut self, v: Value) {
        let owner = v["tab"]["owner"].as_str().map(str::to_string);
        if hooked_event(&v) {
            // 全員向けと owner 向けで同じ識別子にする (post_webhooks は無いときだけ付ける)
            let mut v = v.clone();
            v["event_id"] = json!(event_id());
            post_webhooks(&self.sock, &self.webhooks, &v);
            if let Some(Value::Array(list)) = owner.and_then(|o| self.owner_webhooks.get(&o)) {
                post_webhooks(&self.sock, list, &v);
            }
        }
        self.emit(v);
    }
}

/// choices は描画を待っても waiting のときだけ届く。自動で答えた件は subscribe にだけ流す。
fn hooked_event(v: &Value) -> bool {
    match v["event"].as_str() {
        Some("choices") => true,
        Some("auto_yes") => false,
        _ => v["state"] == "done" || v["state"] == "auth_required",
    }
}

/// タブの状態か画面が変わったことを、待っているスレッドへ知らせる
fn changed(s: &Shared, st: &mut State) {
    st.changes += 1;
    s.2.notify_all();
}

/// 変化があるまで待つ (長くても limit)。知らせを取りこぼしても limit で見直す
fn wait_change<'a>(
    s: &'a Shared,
    st: MutexGuard<'a, State>,
    limit: Duration,
) -> MutexGuard<'a, State> {
    s.2.wait_timeout(st, limit)
        .unwrap_or_else(|e| e.into_inner())
        .0
}

fn mark(s: &Shared, st: &mut State) {
    st.dirty = true;
    s.1.notify_one();
}

/// 生きているサーバーのソケットは奪わない。応答の無い残骸だけ消して bind する。
fn bind_sock(sock: &str) -> std::io::Result<UnixListener> {
    if UnixStream::connect(sock).is_ok() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AddrInUse,
            format!("server already running on {sock}"),
        ));
    }
    let _ = std::fs::remove_file(sock);
    let l = UnixListener::bind(sock)?;
    // 置き場所 (~/.mdeck) は本人だけのフォルダだが、MDECK_SOCK で別の場所にしたときも本人以外がつなげないようにする
    crate::sys::set_private(std::path::Path::new(sock))?;
    Ok(l)
}

/// 起動し直し (restart) で前のプロセスから引き継いだ待ち受けソケットの番号
#[cfg(unix)]
const LISTEN_FD_ENV: &str = "MDECK_LISTEN_FD";

/// 引き継いだソケットがあればそれを使い、無ければ作る。
/// 起動し直す間もソケットを閉じないので、その隙に MCP や画面が別のサーバーを起動することが無い
/// 起動し直しで前のサーバーが終わるのを待っている (Windows)
#[cfg(windows)]
const RESTARTING_ENV: &str = "MDECK_RESTARTING";

#[cfg(windows)]
fn listen(sock: &str) -> std::io::Result<UnixListener> {
    if std::env::var_os(RESTARTING_ENV).is_some() {
        unsafe { std::env::remove_var(RESTARTING_ENV) };
        for _ in 0..100 {
            match bind_sock(sock) {
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                    std::thread::sleep(Duration::from_millis(100))
                }
                r => return r,
            }
        }
    }
    bind_sock(sock)
}

#[cfg(unix)]
fn listen(sock: &str) -> std::io::Result<UnixListener> {
    use std::os::fd::FromRawFd;
    if let Some(fd) = std::env::var(LISTEN_FD_ENV)
        .ok()
        .and_then(|v| v.parse::<i32>().ok())
    {
        unsafe {
            std::env::remove_var(LISTEN_FD_ENV);
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            return Ok(UnixListener::from_raw_fd(fd));
        }
    }
    bind_sock(sock)
}

pub fn run(sock: &str) -> std::io::Result<()> {
    let listener = listen(sock)?;
    // 画面側で起動したサーバーは stderr が捨てられるので、panic は events.log に残す
    let s = sock.to_string();
    std::panic::set_hook(Box::new(move |p| {
        log_event(&s, "panic", &json!(p.to_string()))
    }));
    log_event(
        sock,
        "server_start",
        &json!({"version": env!("CARGO_PKG_VERSION"), "exe": std::env::current_exe().ok(), "pid": std::process::id()}),
    );
    // restart は exec で同じ pid のまま入れ替わるので、前の版が回収しなかった子を引き継ぐ。何も起動しないうちに拾って回収する
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    start_reaper(sock);
    // hook.log はフックのシェルも直に足すので、起動時にも大きさを見る
    rotate_log(&std::path::Path::new(sock).with_file_name("hook.log"));
    let now = now_secs() as i64;
    inputlog::prune(sock, now);
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        LISTEN_FD.store(listener.as_raw_fd(), std::sync::atomic::Ordering::Relaxed);
    }
    // claude のフックは既定でプラグイン。settings.json に入っていればプラグインへ移す (タブの claude を起動する前に)。
    // 移せなければ settings.json のまま使い、理由を残す
    log_event(sock, "hooks", &json!({"claude": "checking"}));
    match hooks::migrate_claude() {
        Some(Ok(())) => log_event(sock, "hooks", &json!({"claude": "moved to the plugin"})),
        Some(Err(e)) => {
            log_event(
                sock,
                "hooks",
                &json!({"claude": "kept in settings.json", "reason": e}),
            );
            eprintln!("claude hooks stay in settings.json: {e}");
        }
        None => {}
    }
    // 利用者がフックの版を気にしなくて済むよう、入っていて古いものは起動時に入れ替える
    for (agent, status) in hooks::status() {
        // 自分より新しい版のフックは書き戻さない (codex は変わったフックの確認をやり直させる)
        if let hooks::Status::Outdated(v) = status
            && v <= hooks::version(agent)
            && let Err(e) = hooks::install(agent)
        {
            eprintln!("hook update {agent}: {e}");
        }
    }
    let alerts = load_alerts(sock);
    let next_update_check = alerts
        .auto_update_check
        .then(|| Instant::now() + Duration::from_secs(60));
    let shared: Shared = Arc::new((
        Mutex::new(State {
            // 画面をつなぐまでの大きさ。狭いとエージェントの表示が折り返され、選択肢を読み違えやすい
            cols: 160,
            rows: 50,
            next_id: 1,
            sock: sock.into(),
            hooks: hooks::status(),
            sidebar: 24,
            webhooks: load_webhooks(sock),
            owner_webhooks: load_owner_webhooks(sock),
            alerts,
            next_update_check,
            ..Default::default()
        }),
        Condvar::new(),
        Condvar::new(),
    ));
    let reason = start_reason(sock);
    restore(&shared);
    if lock(&shared).tabs.is_empty() {
        new_tab(&shared, None, None, None, true, None, false).map_err(std::io::Error::other)?;
    }
    {
        let st = lock(&shared);
        for (owner, body) in start_events(&st, reason.0, reason.1.as_deref()) {
            let list = match &owner {
                None => st.webhooks.clone(),
                Some(o) => st
                    .owner_webhooks
                    .get(o)
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default(),
            };
            post_webhooks(&st.sock, &list, &body);
        }
    }
    let r = shared.clone();
    std::thread::spawn(move || render_loop(r));
    let r = shared.clone();
    std::thread::spawn(move || save_loop(r));
    let r = shared.clone();
    std::thread::spawn(move || group_loop(r));
    let r = shared.clone();
    std::thread::spawn(move || usage_loop(r));
    let r = shared.clone();
    std::thread::spawn(move || auto_yes_loop(r));
    let r = shared.clone();
    std::thread::spawn(move || update_loop(r));
    let r = shared.clone();
    let prune_sock = sock.to_string();
    std::thread::spawn(move || session_loop(r, prune_sock, inputlog::day(now)));
    if crate::web::gateway::wanted(sock) {
        std::thread::spawn(|| crate::web::gateway::supervise(persist::server_exe));
    }

    for conn in listener.incoming().flatten() {
        let s = shared.clone();
        std::thread::spawn(move || {
            let _ = handle_conn(s, conn);
        });
    }
    Ok(())
}

fn new_tab(
    s: &Shared,
    cwd: Option<&str>,
    run: Option<&str>,
    name: Option<String>,
    focus: bool,
    owner: Option<String>,
    auto_yes: bool,
) -> Result<u32, String> {
    let mut st = lock(s);
    if let Some(n) = &name {
        st.check_name(n, None)?;
    }
    let (cols, rows) = st.inner_size();
    let id = st.next_id;
    st.next_id += 1;
    let (uid, legacy) = match st.next_ident.take() {
        Some(x) => x,
        None => {
            #[cfg(test)]
            let legacy = (!st.no_legacy).then_some(id);
            #[cfg(not(test))]
            let legacy = None;
            (new_uid(&st.tabs), legacy)
        }
    };
    let pair = native_pty_system()
        .openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| e.to_string())?;
    let shell = std::env::var(SHELL_ENV).unwrap_or_else(|_| default_shell());
    let mut cmd = CommandBuilder::new(&shell);
    // ログインシェル (~/.profile の PATH など)。PowerShell には無く、毎回プロファイルを読む
    cmd.arg(if cfg!(windows) { "-NoLogo" } else { "-l" });
    if is_powershell(&shell) {
        cmd.args(["-NoExit", "-Command", PWSH_OSC7]);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
    cmd.cwd(cwd.unwrap_or(&home));
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("MDECK_TAB", &uid);
    cmd.env("MDECK_SOCK", &st.sock);
    if is_zsh(&shell) {
        if !st.alerts.completion {
            cmd.env("MDECK_NO_PREVIEW", "1");
        }
        // 書けなければ、プレビュー無しの普通の zsh で開く
        match write_zsh_preview(&st.sock) {
            Ok(dir) => {
                if let Some(d) = std::env::var_os("ZDOTDIR") {
                    cmd.env("MDECK_ZDOTDIR", d);
                }
                cmd.env("ZDOTDIR", dir);
            }
            Err(e) => log_event(
                &st.sock,
                "zsh_preview_failed",
                &json!({"error": e.to_string()}),
            ),
        }
    }
    // 親 (herdr / Claude Code 内から起動した場合) の識別子を子へ漏らすと、そちらのフックが反応する
    for (k, _) in std::env::vars() {
        if k.starts_with("HERDR_")
            || k.starts_with("CLAUDE_CODE_")
            || k == "CLAUDECODE"
            || k == "TMUX"
        {
            cmd.env_remove(k);
        }
    }
    let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    let mut writer = pair.master.take_writer().map_err(|e| e.to_string())?;
    if let Some(r) = run {
        let _ = writer.write_all(format!("{r}\r").as_bytes());
    }
    let (tx, rx) = channel();
    let term = Term::new(
        Config {
            scrolling_history: 10000,
            ..Default::default()
        },
        &TermSize::new(cols as usize, rows as usize),
        Listener(tx),
    );
    // 見出しが出ることがあるので、F12 のカーソルの指すものを保つ
    let keep = st.keep_place();
    let base_title = free_tab_title(&st.tabs);
    st.tabs.push(Tab {
        id,
        uid,
        legacy,
        term,
        start_cwd: cwd.unwrap_or(&home).to_string(),
        parser: Processor::new(),
        shell_chat: Default::default(),
        output_dirty: false,
        events: rx,
        writer,
        master: pair.master,
        child,
        title: name.clone().unwrap_or_else(|| base_title.clone()),
        base_title,
        name,
        agent: None,
        state: None,
        answer: None,
        answer_seq: 0,
        question: Value::Null,
        interrupted_choices: false,
        session: None,
        session_pgrp: None,
        args: None,
        args_agent: None,
        starting: false,
        restored: None,
        owner,
        last_used: now_secs(),
        updated_at: Some(crate::web::now()),
        working_since: None,
        requests: Vec::new(),
        auto_yes,
        unread: false,
        auto_wait: None,
        auto_pressed: None,
        auto_entered: false,
        typed: Some(std::time::Instant::now()),
        hooked: false,
        fg_since: std::cell::Cell::new(None),
        recent_hooks: Vec::new(),
        codex_prompt: None,
        failed_stop: false,
        gone: None,
        auto_skipped: None,
        auto_ok: None,
        osc_cwd: None,
        osc_tail: Vec::new(),
        line: Default::default(),
        screen_wait: false,
        auth_alerted: false,
        auth_lines: 0,
        fg: std::cell::Cell::new((None, None)),
        group: "?".into(),
        group_at: None,
        shell_busy: false,
        model: None,
        effort: None,
    });
    st.restore_place(keep);
    if focus || st.tabs.len() == 1 {
        st.active = st.tabs.len() - 1;
    }
    let j = st.tab_json(st.tabs.len() - 1);
    st.emit(json!({"event": "tab_opened", "tab": j}));
    mark(s, &mut st);
    drop(st);

    let s2 = s.clone();
    std::thread::spawn(move || {
        let mut buf = vec![0u8; 65536];
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            let mut st = lock(&s2);
            let (cols, rows) = st.inner_size();
            let shown = st.tabs.get(st.active).is_some_and(|t| t.id == id);
            let Some(t) = st.tab(id) else { break };
            let title = t.title.clone();
            if let Some(d) = scan_osc7(&mut t.osc_tail, &buf[..n]) {
                t.osc_cwd = Some(d);
            }
            t.output_dirty = true;
            if t.agent.is_none() && !t.starting {
                t.shell_chat.feed(&buf[..n]);
            }
            t.parser.advance(&mut t.term, &buf[..n]);
            while let Ok(e) = t.events.try_recv() {
                handle_term_event(t, e, cols, rows);
            }
            let redraw = shown || t.title != title;
            changed(&s2, &mut st);
            // 描き直すのは表示中のタブの出力と、サイドバーに出るタイトルが変わったときだけ (裏のタブのスピナーで描き直さない)
            if redraw {
                mark(&s2, &mut st);
            }
        }
        remove_tab(&s2, id);
    });
    // ConPTY は中のプロセスが終わっても読み口を閉じない。終わったのを見てタブを外す (外すと読み口も閉じる)
    #[cfg(windows)]
    {
        let s3 = s.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let exited = match lock(&s3).tab(id) {
                    Some(t) => t.child.try_wait().ok().flatten().is_some(),
                    None => return,
                };
                if exited {
                    return remove_tab(&s3, id);
                }
            }
        });
    }
    Ok(id)
}

/// 子を回収する仕組み。子を起動した側が wait するのが基本で、これは取りこぼしを拾う。
/// - 起動時: 既にいる子は前の版から引き継いだもの (restart は exec で同じ pid のまま) なので、終わっていれば全部回収する
/// - 稼働中: REAP_GRACE より長くゾンビのままの子を回収する。起動した側の wait は終わった直後に回収するので、
///   それを横取りしない (終了の状態を読めなくしない) よう、すぐには回収しない
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn start_reaper(sock: &str) {
    let mut inherited = crate::sys::child_pids();
    let found = inherited.len();
    crate::sys::reap(&mut inherited);
    if found > 0 {
        log_event(
            sock,
            "reap",
            &json!({"inherited": found, "running": inherited.len()}),
        );
    }
    std::thread::spawn(move || {
        let mut seen = std::collections::HashMap::new();
        loop {
            std::thread::sleep(REAP_EVERY);
            // 引き継いだ子はほかに待つ者がいないので、終わったらすぐ回収する
            crate::sys::reap(&mut inherited);
            sweep(
                crate::sys::child_pids(),
                &mut seen,
                std::time::Instant::now(),
                REAP_GRACE,
            );
        }
    });
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
const REAP_EVERY: std::time::Duration = std::time::Duration::from_secs(10);
/// 子を起動した側は wait か 0.1 秒おきの try_wait で待つので、これだけ残っていれば誰も待っていない
#[cfg(any(target_os = "macos", target_os = "linux"))]
const REAP_GRACE: std::time::Duration = std::time::Duration::from_secs(30);

/// kids のうち grace より長くゾンビのものを回収し、回収した数を返す。seen はゾンビになったのを最初に見た時刻
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn sweep(
    kids: Vec<crate::sys::Pid>,
    seen: &mut std::collections::HashMap<crate::sys::Pid, std::time::Instant>,
    now: std::time::Instant,
    grace: std::time::Duration,
) -> usize {
    let zombies: Vec<crate::sys::Pid> = kids
        .into_iter()
        .filter(|&p| crate::sys::exited(p))
        .collect();
    // 回収された pid は使い回されうるので、ゾンビでなくなったものの時刻は捨てる
    seen.retain(|p, _| zombies.contains(p));
    let mut old: Vec<crate::sys::Pid> = zombies
        .into_iter()
        .filter(|p| now.duration_since(*seen.entry(*p).or_insert(now)) >= grace)
        .collect();
    let n = old.len();
    crate::sys::reap(&mut old);
    n - old.len()
}

/// 新しいタブの ID。英字で始まる 8 文字の英小文字と数字で、今あるタブと重ならないもの
/// (英字で始まるので、前の番号や数字だけの指定と取り違えない)
fn new_uid(tabs: &[Tab]) -> String {
    use std::hash::{BuildHasher, Hasher};
    const ALPHA: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
    const ALNUM: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    loop {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(N.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        );
        h.write_u32(std::process::id());
        let mut x = h.finish();
        let mut s = String::with_capacity(8);
        s.push(ALPHA[(x % 26) as usize] as char);
        x /= 26;
        for _ in 0..7 {
            s.push(ALNUM[(x % 36) as usize] as char);
            x /= 36;
        }
        if !tabs.iter().any(|t| t.uid == s) {
            return s;
        }
    }
}

/// 新しいタブの既定のタイトル「tab N」。N は、今あるタブの名前・タイトルで使われていない一番小さい番号 (1 から)。
/// タブの id (作った累計) を使うと、長く使うほど大きな番号になる
fn free_tab_title(tabs: &[Tab]) -> String {
    let used: std::collections::HashSet<u64> = tabs
        .iter()
        .flat_map(|t| {
            [
                Some(t.title.as_str()),
                Some(t.base_title.as_str()),
                t.name.as_deref(),
            ]
        })
        .flatten()
        .filter_map(|s| {
            let s = s.trim().to_ascii_lowercase();
            s.strip_prefix("tab ")?.trim().parse().ok()
        })
        .collect();
    let n = (1..).find(|n| !used.contains(n)).unwrap_or(1);
    format!("tab {n}")
}

/// 終わったタブを外して tab_closed を出す
fn remove_tab(s: &Shared, id: u32) {
    let mut st = lock(s);
    changed(s, &mut st);
    if let Some(i) = st.tabs.iter().position(|t| t.id == id) {
        let j = st.tab_json(i);
        // 見出しが消えることがあるので、F12 のカーソルの指すものを保つ (閉じたタブを指していたらそのグループの見出しへ)
        let keep = st.keep_place();
        let t = st.tabs.remove(i);
        // 読み口が閉じた時点ではシェルがまだ終わっていないことがある。1 回の try_wait で済ませるとゾンビが残る
        let mut child = t.child;
        std::thread::spawn(move || child.wait());
        if st.active > i || st.active >= st.tabs.len() {
            st.active = st.active.saturating_sub(1);
        }
        // タブが 1 つになったグループの見出しを外して並べ直す
        st.sort_groups();
        // 表示中のタブが閉じたときは、上で選び直したタブのまま (覚えた id がもう無いので restore_place は変えない)
        st.restore_place(keep);
        st.emit(json!({"event": "tab_closed", "tab": j}));
        mark(s, &mut st);
    }
}

/// タブのタイトル。状態記号を落とし、制御文字 (エスケープ列) は外側の端末へそのまま出ないよう落とす
fn clean_title(s: &str) -> String {
    strip_glyph(s).chars().filter(|c| !c.is_control()).collect()
}

/// Claude Code はタイトル先頭に状態記号 (✳ や点字スピナー) を付ける。状態は別に出しているので落とす
fn strip_glyph(s: &str) -> &str {
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), Some(' ')) if !c.is_alphanumeric() => it.as_str(),
        _ => s,
    }
}

fn handle_term_event(t: &mut Tab, e: Event, cols: u16, rows: u16) {
    match e {
        Event::PtyWrite(s) => {
            let _ = t.writer.write_all(s.as_bytes());
        }
        Event::Title(s) => t.title = clean_title(&s),
        Event::ResetTitle => t.title = t.name.clone().unwrap_or_else(|| t.base_title.clone()),
        Event::TextAreaSizeRequest(f) => {
            let ws = WindowSize {
                num_lines: rows,
                num_cols: cols,
                cell_width: 8,
                cell_height: 16,
            };
            let _ = t.writer.write_all(f(ws).as_bytes());
        }
        // ponytail: 実際のクライアント配色は分からないので暗背景を固定で答える
        Event::ColorRequest(i, f) => {
            let c = if i == 257 {
                Rgb { r: 0, g: 0, b: 0 }
            } else {
                Rgb {
                    r: 0xd0,
                    g: 0xd0,
                    b: 0xd0,
                }
            };
            let _ = t.writer.write_all(f(c).as_bytes());
        }
        _ => {}
    }
}

fn resize(s: &Shared, cols: u16, rows: u16) {
    let mut st = lock(s);
    if (st.cols, st.rows) == (cols, rows) {
        return;
    }
    st.cols = cols;
    st.rows = rows;
    relayout(s, &mut st);
}

fn set_sidebar(s: &Shared, st: &mut State, w: i32) {
    let w = w.clamp(
        SIDEBAR_MIN as i32,
        (st.cols as i32 - 20).max(SIDEBAR_MIN as i32),
    ) as u16;
    if w != st.sidebar {
        st.sidebar = w;
        log_event(&st.sock, "config", &json!({"sidebar": w}));
        relayout(s, st);
    }
}

/// 右の Unread の列の幅を決める (None は画面に合わせる)。save なら config.json に残す (ドラッグ中は離したときだけ残す)
fn set_preview_width(s: &Shared, st: &mut State, w: Option<i32>, save: bool) {
    let max = st
        .cols
        .saturating_sub(st.side() + PREVIEW_KEEP)
        .max(PREVIEW_MIN) as i32;
    let w = w.map(|w| w.clamp(PREVIEW_MIN as i32, max) as u16);
    if w != st.alerts.preview_width {
        st.alerts.preview_width = w;
        relayout(s, st);
    }
    if save {
        let sock = st.sock.clone();
        save_alerts(&sock, &st.alerts);
    }
}

/// サイドバーを隠す・戻す。開いているメニューは閉じる
fn set_hidden(s: &Shared, st: &mut State, hidden: bool) {
    if st.hidden != hidden {
        st.hidden = hidden;
        (st.menu, st.session, st.prefix) = (None, None, false);
        log_event(&st.sock, "config", &json!({"sidebar_hidden": hidden}));
        relayout(s, st);
    }
}

fn relayout(s: &Shared, st: &mut State) {
    let (c, r) = st.inner_size();
    for t in &mut st.tabs {
        #[cfg(windows)]
        if (t.term.columns(), t.term.screen_lines()) != (c as usize, r as usize) {
            t.line.invalidate_echo_if_started();
        }
        t.term.resize(TermSize::new(c as usize, r as usize));
        let _ = t.master.resize(PtySize {
            rows: r,
            cols: c,
            pixel_width: 0,
            pixel_height: 0,
        });
    }
    st.full_redraw = true;
    mark(s, st);
}

mod api;
mod groups;
mod input;
mod inputlog;
mod persist;
mod screen;
mod settings;
mod shell_chat;
#[cfg(test)]
mod tests;
mod ui;
mod webhook;

use api::*;
use groups::*;
use input::*;
pub(crate) use inputlog::{mask_json, mask_text};
use persist::*;
use screen::*;
use ui::*;
pub(crate) use webhook::append_log;
use webhook::*;

/// 起動した理由 (初めての起動 / 更新後の初めての起動 / 起動し直し) と前の版。今の版を覚えておく
fn start_reason(sock: &str) -> (&'static str, Option<String>) {
    let path = std::path::Path::new(sock).with_file_name("version");
    let prev = std::fs::read_to_string(&path)
        .ok()
        .map(|v| v.trim().to_string());
    let reason = match prev.as_deref() {
        None if !tabs_path(sock).exists() => "first_start",
        Some(env!("CARGO_PKG_VERSION")) => "restart",
        _ => "updated",
    };
    let _ = write_atomic(&path, env!("CARGO_PKG_VERSION"));
    (reason, prev)
}

/// サーバーの起動を知らせる webhook の (オーナー, 中身)。None は全体の webhook で、全部のタブを入れる。
/// オーナー別の webhook には、そのオーナーのタブだけを入れる (自分のタブが戻ったかを見られる)
fn start_events(st: &State, reason: &str, previous: Option<&str>) -> Vec<(Option<String>, Value)> {
    let body = |owner: Option<&str>| {
        let idx: Vec<usize> = (0..st.tabs.len())
            .filter(|&i| owner.is_none() || st.tabs[i].owner.as_deref() == owner)
            .collect();
        json!({
            "event": "server_started",
            "reason": reason,
            "version": env!("CARGO_PKG_VERSION"),
            "previous_version": previous,
            "owner": owner,
            "resumed": idx.iter().filter(|&&i| st.tabs[i].restored.is_some()).count(),
            "tabs": idx.iter().map(|&i| st.tab_json(i)).collect::<Vec<_>>(),
        })
    };
    let mut v = vec![(None, body(None))];
    v.extend(
        st.owner_webhooks
            .keys()
            .map(|o| (Some(o.clone()), body(Some(o)))),
    );
    v
}
