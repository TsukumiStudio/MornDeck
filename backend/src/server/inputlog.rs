//! 全タブへの入力の記録 (logs/inputs-<日本時間の日付>.jsonl)。
//! 画面からの手入力 (Enter で確定した 1 行)・send・choose・press_keys を 1 件ずつ 1 行の JSON で残し、list_inputs で読む。
//! 秘密っぽい値は伏せ、端末が入力を表示しない間 (パスワードの入力など) は中身を残さない。
use super::*;

/// 残す日数 (今日を含む)。これより古い日のファイルは消す
pub(super) const KEEP_DAYS: i64 = 7;
/// 1 日のファイルの上限。超えたらその日はもう書かない
pub(super) const MAX_BYTES: u64 = 4 << 20;
/// 1 件の text の長さの上限 (文字)
const MAX_CHARS: usize = 200;
/// 日付を区切る時差 (日本時間)
const OFFSET: i64 = 9 * 3600;

/// 画面からの手入力を 1 行ずつまとめる。Enter で確定した行を返す
#[derive(Default)]
pub(super) struct LineBuf {
    text: Vec<u8>,
    esc: Seq,
    paste: bool,
    /// この行を打っている間に、端末が入力を表示しない状態だった
    hidden: bool,
    #[cfg(any(windows, test))]
    echo: Echo,
}

#[cfg(any(windows, test))]
#[derive(Default)]
enum Echo {
    #[default]
    Idle,
    Started(EchoFrame),
    Uncertain,
}

#[cfg(any(windows, test))]
struct EchoFrame {
    pos: Point,
    rows: usize,
    alt_screen: bool,
    cells: Vec<char>,
}

#[cfg(any(windows, test))]
impl EchoFrame {
    fn from_term(term: &Term<Listener>) -> Option<Self> {
        let grid = term.grid();
        let pos = grid.cursor.point;
        let mode = term.mode();
        if grid.display_offset() != 0
            || grid.cursor.input_needs_wrap
            || !mode.contains(TermMode::SHOW_CURSOR)
        {
            return None;
        }
        let cells = (0..grid.columns())
            .map(|col| {
                let cell = &grid[Point::new(pos.line, Column(col))];
                if cell
                    .flags
                    .intersects(Flags::HIDDEN | Flags::LEADING_WIDE_CHAR_SPACER)
                    || cell.zerowidth().is_some()
                    || cell.fg == cell.bg
                {
                    '\x01'
                } else if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    '\0'
                } else {
                    cell.c
                }
            })
            .collect();
        Some(Self {
            pos,
            rows: grid.screen_lines(),
            alt_screen: mode.contains(TermMode::ALT_SCREEN),
            cells,
        })
    }
}

/// カーソル位置から空きセルに新しく描かれた文字だけを、Enter を送る前に照合する。
/// 同じ文字が前からあった場合や、別の欄・折り返し・マスク表示・遅れて届く出力は根拠にしない。
#[cfg(any(windows, test))]
fn confirms_echo(text: &str, before: &EchoFrame, after: &EchoFrame) -> bool {
    let (start, end) = (before.pos.column.0, after.pos.column.0);
    if before.pos.line != after.pos.line
        || before.rows != after.rows
        || before.alt_screen != after.alt_screen
        || before.cells.len() != after.cells.len()
        || !(start < end && end < before.cells.len())
        || text.trim().is_empty()
        || text
            .chars()
            .all(|c| matches!(c, ' ' | '*' | '•' | '●' | '＊'))
    {
        return false;
    }
    let shown = after.cells[start..end]
        .iter()
        .copied()
        .filter(|c| *c != '\0');
    before.cells[start..end].iter().all(|c| *c == ' ')
        && before.cells[..start] == after.cells[..start]
        && before.cells[end..] == after.cells[end..]
        && shown.eq(text.chars())
}

#[derive(Default)]
enum Seq {
    #[default]
    None,
    Esc,
    Csi(Vec<u8>),
    Ss3,
    Osc(bool),
}

impl LineBuf {
    /// 記録設定の切り替えで、打ちかけの本文を引き継がない。
    pub(super) fn discard_text(&mut self) {
        self.text.clear();
        #[cfg(any(windows, test))]
        self.invalidate_echo();
    }

    #[cfg(any(windows, test))]
    pub(super) fn invalidate_echo(&mut self) {
        self.echo = Echo::Uncertain;
    }

    #[cfg(windows)]
    pub(super) fn invalidate_echo_if_started(&mut self) {
        if matches!(self.echo, Echo::Started(_)) {
            self.invalidate_echo();
        }
    }

    #[cfg(any(windows, test))]
    pub(super) fn feed_windows(
        &mut self,
        bytes: &[u8],
        term: &Term<Listener>,
        enabled: bool,
    ) -> Vec<(String, bool)> {
        let enter =
            matches!(bytes, [b'\r' | b'\n']) && !self.paste && matches!(self.esc, Seq::None);
        let visible = if enter {
            match std::mem::take(&mut self.echo) {
                Echo::Started(before) if enabled => {
                    std::str::from_utf8(&self.text).is_ok_and(|text| {
                        EchoFrame::from_term(term)
                            .is_some_and(|after| confirms_echo(text, &before, &after))
                    })
                }
                _ => false,
            }
        } else {
            let printable = !bytes.is_empty()
                && std::str::from_utf8(bytes).is_ok_and(|s| s.chars().all(|c| !c.is_control()));
            if !enabled || !printable || self.text.len() + bytes.len() > 16 << 10 {
                self.invalidate_echo();
            } else if matches!(self.echo, Echo::Idle) {
                self.echo = EchoFrame::from_term(term).map_or(Echo::Uncertain, Echo::Started);
            }
            false
        };
        let mut lines = self.feed(bytes, false);
        for (_, hidden) in &mut lines {
            *hidden = !visible;
        }
        lines
    }

    pub(super) fn clear(&mut self) {
        self.text.clear();
        self.hidden = false;
    }

    /// 打ったバイトを足し、Enter で確定した行を (中身, 表示されない入力だったか) で返す
    pub(super) fn feed(&mut self, bytes: &[u8], hidden: bool) -> Vec<(String, bool)> {
        let mut out = Vec::new();
        if hidden && !bytes.is_empty() {
            self.hidden = true;
        }
        for &b in bytes {
            match std::mem::take(&mut self.esc) {
                Seq::None => self.byte(b, &mut out),
                Seq::Esc => {
                    self.esc = match b {
                        b'[' => Seq::Csi(Vec::new()),
                        b'O' => Seq::Ss3,
                        b']' => Seq::Osc(false),
                        // Alt+キーなど。1 文字分捨てる
                        _ => Seq::None,
                    }
                }
                Seq::Ss3 => {}
                Seq::Osc(seen_esc) => {
                    // BEL か ESC \ で終わる
                    if !(b == 0x07 || (seen_esc && b == b'\\')) {
                        self.esc = Seq::Osc(b == 0x1b);
                    }
                }
                Seq::Csi(mut p) => {
                    if (0x40..=0x7e).contains(&b) {
                        self.csi(&p, b, &mut out);
                    } else if p.len() < 32 {
                        p.push(b);
                        self.esc = Seq::Csi(p);
                    }
                }
            }
        }
        out
    }

    fn byte(&mut self, b: u8, out: &mut Vec<(String, bool)>) {
        match b {
            0x1b => self.esc = Seq::Esc,
            b'\r' | b'\n' if self.paste => self.push(b" "),
            b'\r' | b'\n' => self.commit(out),
            0x7f | 0x08 => self.backspace(),
            // Ctrl+U・Ctrl+C は行を消す
            0x15 | 0x03 => self.clear(),
            // Ctrl+W は前の語を消す
            0x17 => {
                while self.text.last() == Some(&b' ') {
                    self.text.pop();
                }
                while self.text.last().is_some_and(|c| *c != b' ') {
                    self.text.pop();
                }
            }
            b'\t' => self.push(b" "),
            0..=0x1f => {}
            _ => self.push(&[b]),
        }
    }

    /// CSI の列。ペーストの始めと終わり、kitty / modifyOtherKeys のキー (Enter・Backspace・文字) を読む。ほか (矢印など) は捨てる
    fn csi(&mut self, p: &[u8], fin: u8, out: &mut Vec<(String, bool)>) {
        let params = String::from_utf8_lossy(p);
        let nums: Vec<u32> = params
            .split(';')
            .map(|x| x.split(':').next().unwrap_or("").parse().unwrap_or(0))
            .collect();
        let key = match (fin, nums.as_slice()) {
            (b'~', [200]) => {
                self.paste = true;
                return;
            }
            (b'~', [201]) => {
                self.paste = false;
                return;
            }
            (b'u', [code, rest @ ..]) => Some((*code, rest.first().copied().unwrap_or(1))),
            (b'~', [27, m, code]) => Some((*code, *m)),
            _ => None,
        };
        let Some((code, mods)) = key else { return };
        // 修飾キーは 1 + (Shift 1, Alt 2, Ctrl 4 …)。Ctrl・Alt つきは文字として数えない
        let ctrl_alt = mods.saturating_sub(1) & 6 != 0;
        match code {
            13 => self.commit(out),
            127 | 8 => self.backspace(),
            9 | 27 => {}
            c if !ctrl_alt => {
                if let Some(ch) = char::from_u32(c).filter(|c| !c.is_control()) {
                    let mut buf = [0u8; 4];
                    self.push(ch.encode_utf8(&mut buf).as_bytes());
                }
            }
            _ => {}
        }
    }

    fn push(&mut self, b: &[u8]) {
        if self.text.len() < 16 << 10 {
            self.text.extend_from_slice(b);
        }
    }

    fn backspace(&mut self) {
        while self.text.last().is_some_and(|c| c & 0xc0 == 0x80) {
            self.text.pop();
        }
        self.text.pop();
    }

    fn commit(&mut self, out: &mut Vec<(String, bool)>) {
        let line = String::from_utf8_lossy(&self.text).trim().to_string();
        if !line.is_empty() {
            out.push((line, self.hidden));
        }
        self.clear();
    }
}

/// 端末が入力を表示しない状態か (パスワードの入力など)。行単位の入力 (ICANON) で ECHO が切れているとき。
/// エージェントの画面 (raw モード) は自分で描くので ECHO も ICANON も切れていて、これには当たらない
#[cfg(unix)]
pub(super) fn no_echo(t: &Tab) -> bool {
    let Some(fd) = t.master.as_raw_fd() else {
        return false;
    };
    // SAFETY: termios は tcgetattr が埋める。fd はタブが持っている pty
    let mut tio: libc::termios = unsafe { std::mem::zeroed() };
    if unsafe { libc::tcgetattr(fd, &mut tio) } != 0 {
        return false;
    }
    tio.c_lflag & libc::ICANON != 0 && tio.c_lflag & libc::ECHO == 0
}
#[cfg(not(unix))]
pub(super) fn no_echo(_t: &Tab) -> bool {
    // API の入力は表示を照合していない。Windows では種類だけを残す。
    true
}

/// 秘密っぽい値を *** にする: URL のクエリと user:pass@、Bearer / Basic の後、token= / password: などの値、
/// 既知の形のトークン (sk-・ghp_・xoxb- など)、長い英数字の塊、PEM の鍵
pub(super) fn mask(s: &str) -> String {
    if let Some(k) = s.find("-----BEGIN") {
        let head = mask(&s[..k]);
        return if head.is_empty() {
            "***".into()
        } else {
            format!("{head} ***")
        };
    }
    let mut out: Vec<String> = Vec::new();
    let mut after_scheme = false;
    for w in s.split_whitespace() {
        let masked = if after_scheme {
            "***".to_string()
        } else {
            mask_word(w)
        };
        let lw = w.to_ascii_lowercase();
        after_scheme = matches!(
            lw.as_str(),
            "bearer"
                | "basic"
                | "token"
                | "authorization:"
                | "password:"
                | "passwd:"
                | "token:"
                | "secret:"
        );
        out.push(masked);
    }
    out.join(" ")
}

/// mask と同じ規則で伏せ、改行と空白はそのまま残す (会話の全文を Markdown のまま見せるため)。
/// PEM の鍵は BEGIN から END の行まで伏せる
pub(crate) fn mask_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(k) = rest.find("-----BEGIN") {
        out.push_str(&mask_text(&rest[..k]));
        out.push_str("***");
        let tail = &rest[k..];
        rest = match tail.find("-----END") {
            Some(e) => {
                let after = &tail[e + 8..];
                // END の行の残り (" PRIVATE KEY-----") まで飛ばす
                after.find('\n').map_or("", |n| &after[n..])
            }
            None => "",
        };
    }
    let mut after_scheme = false;
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String, after: &mut bool| {
        if word.is_empty() {
            return;
        }
        out.push_str(&if *after {
            "***".to_string()
        } else {
            mask_word(word)
        });
        let lw = word.to_ascii_lowercase();
        *after = matches!(
            lw.as_str(),
            "bearer"
                | "basic"
                | "token"
                | "authorization:"
                | "password:"
                | "passwd:"
                | "token:"
                | "secret:"
        );
        word.clear();
    };
    for c in rest.chars() {
        if c.is_whitespace() {
            flush(&mut word, &mut out, &mut after_scheme);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out, &mut after_scheme);
    out
}

/// 保存用の値を作る。構造化された秘密の値は、短い値や配列・オブジェクトでも丸ごと伏せる。
pub(crate) fn mask_json(v: &Value) -> Value {
    mask_json_with(v, |_, s| mask_text(s))
}

pub(super) fn mask_json_with(v: &Value, text: impl Fn(&str, &str) -> String + Copy) -> Value {
    fn visit(v: &Value, key: &str, text: impl Fn(&str, &str) -> String + Copy) -> Value {
        match v {
            Value::String(s) if log_identifier(key, s) => v.clone(),
            Value::String(s) => Value::String(text(key, s)),
            Value::Array(a) => Value::Array(a.iter().map(|x| visit(x, key, text)).collect()),
            Value::Object(o) => Value::Object(
                o.iter()
                    .map(|(k, x)| {
                        let lower = k.to_ascii_lowercase();
                        let value = if lower == "headers" {
                            match x {
                                Value::Object(h) => Value::Object(
                                    h.keys()
                                        .map(|key| (key.clone(), json!("<hidden>")))
                                        .collect(),
                                ),
                                _ => json!("<hidden>"),
                            }
                        } else if secret_key(&lower) {
                            json!("***")
                        } else {
                            visit(x, &lower, text)
                        };
                        (k.clone(), value)
                    })
                    .collect(),
            ),
            _ => v.clone(),
        }
    }
    visit(v, "", text)
}

/// 照合に使う既知の ID は、長いという理由だけでは伏せない。
fn log_identifier(key: &str, value: &str) -> bool {
    matches!(
        key,
        "id" | "tab"
            | "tab_id"
            | "tabid"
            | "session"
            | "session_id"
            | "sessionid"
            | "event_id"
            | "eventid"
            | "request_id"
            | "requestid"
            | "message_id"
            | "messageid"
            | "tool_use_id"
            | "tooluseid"
            | "parent_tool_use_id"
            | "parenttooluseid"
            | "uuid"
            | "parentuuid"
    ) && value.len() <= 300
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && !known_secret(value)
}

fn mask_word(w: &str) -> String {
    if let Some(p) = w.find("://") {
        return mask_url(w, p);
    }
    // key=value / key:value の値
    if let Some(k) = w.find(['=', ':']) {
        let (key, val) = (&w[..k], &w[k + 1..]);
        if !val.is_empty() && secret_key(key) {
            return format!("{}{}***", key, &w[k..=k]);
        }
        if !val.is_empty() && looks_secret(val) {
            return format!("{}***", &w[..=k]);
        }
    }
    let core = w.trim_matches(|c: char| "\"'`()[]{}<>,;".contains(c));
    if looks_secret(core) {
        return w.replacen(core, "***", 1);
    }
    w.to_string()
}

fn mask_url(w: &str, p: usize) -> String {
    let (scheme, rest) = w.split_at(p + 3);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, mut tail) = rest.split_at(end);
    let host = match host.rfind('@') {
        Some(at) => format!("***@{}", &host[at + 1..]),
        None => host.to_string(),
    };
    let mut frag = "";
    if let Some(h) = tail.find('#') {
        frag = "#***";
        tail = &tail[..h];
    }
    let (path, query) = match tail.find('?') {
        Some(q) => (&tail[..q], "?***"),
        None => (tail, ""),
    };
    let path: Vec<String> = path
        .split('/')
        .map(|seg| {
            if looks_secret(seg) {
                "***".to_string()
            } else {
                seg.to_string()
            }
        })
        .collect();
    format!("{scheme}{host}{}{query}{frag}", path.join("/"))
}

fn secret_key(key: &str) -> bool {
    let k = key
        .trim_start_matches('-')
        .trim_matches(|c: char| "\"'".contains(c))
        .to_ascii_lowercase();
    [
        "token",
        "secret",
        "passw",
        "pwd",
        "apikey",
        "api_key",
        "api-key",
        "auth",
        "credential",
        "private",
    ]
    .iter()
    .any(|s| k.contains(s))
        || k.ends_with("key")
        || k == "pass"
}

fn known_secret(w: &str) -> bool {
    const PREFIX: [&str; 13] = [
        "sk-",
        "ghp_",
        "gho_",
        "ghs_",
        "ghu_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "xoxa-",
        "glpat-",
        "AKIA",
        "AIza",
        "eyJ",
    ];
    w.len() >= 16 && PREFIX.iter().any(|p| w.starts_with(p))
}

/// トークンらしい語: 既知の頭で始まる 16 文字以上、または英字と数字が混ざった 24 文字以上の塊 (/ や . の無いもの)
fn looks_secret(w: &str) -> bool {
    known_secret(w)
        || (w.len() >= 24
            && w.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_+=".contains(c))
            && w.chars().any(|c| c.is_ascii_digit())
            && w.chars().any(|c| c.is_ascii_alphabetic()))
}

/// 1 行の要約: 改行と空白を 1 つにまとめ、伏せてから MAX_CHARS で切る
pub(super) fn summary(s: &str) -> String {
    let m = mask(s);
    if m.chars().count() <= MAX_CHARS {
        return m;
    }
    let mut cut: String = m.chars().take(MAX_CHARS).collect();
    cut.push('…');
    cut
}

/// press_keys のキーの要約。Esc・Enter・矢印などは名前に、文字はそのまま (伏せて) 残す
pub(super) fn keys_summary(keys: &str) -> String {
    const NAMES: [(&str, &str); 12] = [
        ("\x1b[A", "Up"),
        ("\x1b[B", "Down"),
        ("\x1b[C", "Right"),
        ("\x1b[D", "Left"),
        ("\x1b[Z", "Shift+Tab"),
        ("\x1b", "Esc"),
        ("\r\n", "Enter"),
        ("\r", "Enter"),
        ("\n", "Enter"),
        ("\t", "Tab"),
        ("\x7f", "Backspace"),
        ("\x08", "Backspace"),
    ];
    let mut parts: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut rest = keys;
    let flush = |text: &mut String, parts: &mut Vec<String>| {
        if !text.is_empty() {
            parts.push(summary(text));
            text.clear();
        }
    };
    'outer: while let Some(c) = rest.chars().next() {
        for (k, name) in NAMES {
            if let Some(r) = rest.strip_prefix(k) {
                flush(&mut text, &mut parts);
                parts.push(name.to_string());
                rest = r;
                continue 'outer;
            }
        }
        if (c as u32) < 0x20 {
            flush(&mut text, &mut parts);
            parts.push(format!("Ctrl+{}", ((c as u8) + b'@') as char));
        } else {
            text.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    flush(&mut text, &mut parts);
    let s = parts.join(" ");
    if s.chars().count() > MAX_CHARS {
        let mut cut: String = s.chars().take(MAX_CHARS).collect();
        cut.push('…');
        return cut;
    }
    s
}

/// 質問の文 (choose の記録に使う)。AskUserQuestion の問い、codex の確認、許可の確認 (ツールとコマンド) の順に探す
pub(super) fn question_text(q: &Value) -> Option<String> {
    let input = &q["input"];
    let s = if let Some(t) = input["questions"][0]["question"].as_str() {
        t.to_string()
    } else if let Some(t) = q["prompt"].as_str() {
        t.to_string()
    } else if let Some(tool) = q["tool"].as_str() {
        let what = ["command", "file_path", "url", "description"]
            .iter()
            .find_map(|k| input[*k].as_str());
        match what {
            Some(w) => format!("{tool}: {w}"),
            None => tool.to_string(),
        }
    } else {
        q["message"].as_str()?.to_string()
    };
    Some(summary(&s))
}

/// logs フォルダ (ソケットと同じフォルダの logs)
pub(super) fn dir(sock: &str) -> std::path::PathBuf {
    std::path::Path::new(sock).with_file_name("logs")
}

/// 日本時間の日付 (年, 月, 日)
fn date(secs: i64) -> (i64, u32, u32) {
    let days = (secs + OFFSET).div_euclid(86_400);
    civil(days)
}

/// 1970-01-01 からの日数を暦の日付に (Howard Hinnant の days_from_civil の逆)
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn file_name(secs: i64) -> String {
    let (y, m, d) = date(secs);
    format!("inputs-{y:04}-{m:02}-{d:02}.jsonl")
}

/// 日本時間の時刻 (2026-12-15T01:02:03+09:00)
fn local_iso(secs: i64) -> String {
    let (y, m, d) = date(secs);
    let s = (secs + OFFSET).rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+09:00",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 日本時間の日数。入力を記録しない日も、サーバーが動いていれば期限切れを消す。
pub(super) fn day(now: i64) -> i64 {
    (now + OFFSET).div_euclid(86_400)
}

pub(super) fn prune_new_day(sock: &str, now: i64, last_day: &mut i64) {
    let today = day(now);
    if today != *last_day {
        prune(sock, now);
        *last_day = today;
    }
}

/// KEEP_DAYS より古い日のファイルを消す
pub(super) fn prune(sock: &str, now: i64) {
    let keep_from = file_name(now - (KEEP_DAYS - 1) * 86_400);
    let Ok(rd) = std::fs::read_dir(dir(sock)) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("inputs-") && name.ends_with(".jsonl") && name < keep_from {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// 1 件書く。kind は typed / send / choose / press_keys。hidden なら中身 (text・question・choice) は残さない
pub(super) fn record(
    st: &State,
    i: usize,
    kind: &str,
    hidden: bool,
    fields: impl FnOnce() -> Value,
) {
    if !st.alerts.input_log || st.sock.is_empty() {
        return;
    }
    let fields = if hidden { Value::Null } else { fields() };
    // 同じミリ秒に続いた入力も time が重ならないよう、前より 1ms は進める (list_inputs の since で続きを取りこぼさない)
    let now = now_ms();
    let prev = LAST_MS.fetch_max(now, std::sync::atomic::Ordering::Relaxed);
    let ms = if prev >= now {
        LAST_MS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
    } else {
        now
    };
    record_at(st, i, kind, hidden, fields, ms);
}

/// 最後に記録した time (ミリ秒)
static LAST_MS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

pub(super) fn record_at(st: &State, i: usize, kind: &str, hidden: bool, fields: Value, ms: i64) {
    if !st.alerts.input_log || st.sock.is_empty() {
        return;
    }
    let t = &st.tabs[i];
    let secs = ms.div_euclid(1000);
    let mut v = json!({
        "time": ms as f64 / 1000.0, "at": local_iso(secs), "tab": t.uid, "name": t.name, "owner": t.owner, "kind": kind,
    });
    if hidden {
        v["hidden"] = json!(true);
    } else if let Value::Object(m) = fields {
        for (k, x) in m {
            if !x.is_null() {
                v[k] = x;
            }
        }
    }
    let d = dir(&st.sock);
    if std::fs::create_dir_all(&d).is_err() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
    }
    let path = d.join(file_name(secs));
    let line = format!("{v}\n");
    if path
        .metadata()
        .is_ok_and(|m| m.len() + line.len() as u64 > MAX_BYTES)
    {
        return;
    }
    let new = !path.exists();
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        if new {
            let _ = crate::sys::set_private(&path);
        }
        // 1 回で書く (分けて書くと、同時に書いた行が混ざる)
        let _ = f.write_all(line.as_bytes());
    }
}

/// since (unix 秒、含まない) より後の入力を古い順に。owner・tab (id か名前) で絞り、limit 件まで
pub(super) fn list(sock: &str, req: &Value) -> Result<Value, String> {
    let since = match &req["since"] {
        Value::Null => f64::MIN,
        v => v
            .as_f64()
            .ok_or_else(|| "invalid: since must be unix seconds (a number)".to_string())?,
    };
    let limit = match &req["limit"] {
        Value::Null => 200,
        v => v
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or_else(|| "invalid: limit must be a positive integer".to_string())?
            .min(2000) as usize,
    };
    let owner = req["owner"].as_str();
    let tab = match &req["tab"] {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => Some(s.clone()),
        _ => None,
    };
    let mut names: Vec<String> = std::fs::read_dir(dir(sock))
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("inputs-") && n.ends_with(".jsonl"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    // since の日より前のファイルは読まない
    if since > 0.0 {
        let first = file_name(since as i64);
        names.retain(|n| *n >= first);
    }
    let mut inputs = Vec::new();
    let mut more = false;
    'files: for n in names {
        let Ok(body) = std::fs::read_to_string(dir(sock).join(&n)) else {
            continue;
        };
        for line in body.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if v["time"].as_f64().is_none_or(|t| t <= since)
                || owner.is_some_and(|o| v["owner"] != o)
                || tab
                    .as_ref()
                    .is_some_and(|t| v["tab"] != *t && v["name"] != *t)
            {
                continue;
            }
            if inputs.len() == limit {
                more = true;
                break 'files;
            }
            inputs.push(v);
        }
    }
    Ok(json!({"ok": true, "inputs": inputs, "more": more}))
}

#[cfg(test)]
mod t {
    use super::*;

    #[test]
    fn typed_lines_are_committed_on_enter() {
        let mut b = LineBuf::default();
        assert!(b.feed(b"hel", false).is_empty());
        let got = b.feed(b"lo wo\x7frld\r", false);
        assert_eq!(got, vec![("hello wrld".to_string(), false)]);
        // 矢印・Alt・空の Enter は数えず、ペーストの改行は空白に
        let got = b.feed(b"\x1b[A\x1bxa\x1b[200~b\rc\x1b[201~\r\r", false);
        assert_eq!(got, vec![("ab c".to_string(), false)]);
        // Ctrl+U は消す。kitty の Enter と文字
        let got = b.feed(b"zzz\x15\x1b[107u\x1b[13u", false);
        assert_eq!(got, vec![("k".to_string(), false)]);
        // 表示しない入力
        let got = b.feed(b"pw", true);
        assert!(got.is_empty());
        assert_eq!(b.feed(b"\r", false), vec![("pw".to_string(), true)]);
        // 日本語 1 文字の Backspace
        assert_eq!(
            b.feed("あい\x7f\r".as_bytes(), false),
            vec![("あ".to_string(), false)]
        );
    }

    #[test]
    fn windows_logs_only_new_echo_at_the_original_cursor() {
        let mut term = Term::new(
            alacritty_terminal::term::Config::default(),
            &TermSize::new(10, 3),
            Listener(std::sync::mpsc::channel().0),
        );
        let mut parser = Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new();
        for (input, drawn, hidden) in [
            ("hello", "hello", false),
            ("あい", "あい", false),
            ("sample", "", true), // 応答なし・Enter に間に合わない出力
            ("sample", "******", true),
            ("******", "******", true),
            ("hello1234", "hello1234", true), // 折り返し
            ("ok", "o", true),
            ("ok", "\x1b[2;3Hok", true),      // エージェントの別の欄
            ("ok", "\x1b[8mok\x1b[0m", true), // SGR conceal
        ] {
            parser.advance(&mut term, b"\x1b[2J\x1b[H> ");
            let mut b = LineBuf::default();
            assert!(b.feed_windows(input.as_bytes(), &term, true).is_empty());
            parser.advance(&mut term, drawn.as_bytes());
            assert_eq!(
                b.feed_windows(b"\r", &term, true),
                vec![(input.into(), hidden)]
            );
        }
        let mut b = LineBuf::default();
        parser.advance(&mut term, b"\x1b[2J\x1b[Hseen\x1b[H");
        b.feed_windows(b"seen", &term, true);
        parser.advance(&mut term, b"\x1b[5G");
        assert_eq!(
            b.feed_windows(b"\r", &term, true),
            vec![("seen".into(), true)]
        );
        // まとめて届く Enter・編集・非対応の制御列は、同じ文字が後で見えても残さない
        assert_eq!(
            b.feed_windows(b"seen\r", &term, true),
            vec![("seen".into(), true)]
        );
        parser.advance(&mut term, b"\x1b[2J\x1b[H> ");
        b.feed_windows(b"old\x15ok", &term, true);
        parser.advance(&mut term, b"ok");
        assert_eq!(
            b.feed_windows(b"\r", &term, true),
            vec![("ok".into(), true)]
        );
    }

    #[test]
    fn secrets_are_masked() {
        let s =
            mask("curl -H Authorization: Bearer abc.def https://u:p@ex.com/a/b?token=1&x=2#frag");
        assert_eq!(
            s,
            "curl -H Authorization: *** *** https://***@ex.com/a/b?***#***"
        );
        assert_eq!(
            mask("export API_KEY=hunter2 password: x"),
            "export API_KEY=*** password: ***"
        );
        assert_eq!(
            mask("password:hunter2 --token=abc"),
            "password:*** --token=***"
        );
        assert_eq!(mask("use sk-ant-0123456789abcdef now"), "use *** now");
        assert_eq!(
            mask("hook https://discord.com/api/webhooks/123/AbCdEf0123456789AbCdEf0123"),
            "hook https://discord.com/api/webhooks/123/***"
        );
        assert_eq!(mask("key \"ghp_0123456789abcdefABCD\","), "key \"***\",");
        assert_eq!(mask("x -----BEGIN PRIVATE KEY----- abc"), "x ***");
        // ふつうの文とパスはそのまま
        let plain = "src/server/inputlog.rs を直して main に push して";
        assert_eq!(mask(plain), plain);
    }

    #[test]
    fn keys_are_named() {
        assert_eq!(keys_summary("\x1b"), "Esc");
        assert_eq!(keys_summary("yes\r"), "yes Enter");
        assert_eq!(keys_summary("\x1b[B\x1b[B\r\x03"), "Down Down Enter Ctrl+C");
    }

    #[test]
    fn days_follow_japan_time() {
        // 2026-12-14T15:00:00Z は日本時間 12/15 0:00
        let t = 1_797_260_400;
        assert_eq!(file_name(t), "inputs-2026-12-15.jsonl");
        assert_eq!(file_name(t - 1), "inputs-2026-12-14.jsonl");
        assert_eq!(local_iso(t), "2026-12-15T00:00:00+09:00");
        assert_eq!(
            file_name(951_782_400 + 86_400 - OFFSET),
            "inputs-2000-03-01.jsonl"
        );
    }
}
