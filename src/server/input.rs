use super::*;

pub(super) fn attach(
    s: Shared,
    mut rd: BufReader<UnixStream>,
    w: UnixStream,
    req: &Value,
) -> std::io::Result<()> {
    let (tx, rx) = channel::<Vec<u8>>();
    // 画面を出している端末アプリ (SSH 越しなら無い)。最後に操作した画面のものを、通知を押したときに前に出す
    let app = req["terminal"]
        .as_str()
        .filter(|a| valid_app_id(a))
        .map(str::to_string);
    let cid = {
        let mut st = lock(&s);
        st.focus_app = app.clone();
        st.next_client += 1;
        let cid = st.next_client;
        st.clients.push((cid, tx));
        st.full_redraw = true;
        cid
    };
    // 画面が複数つながっているときは、最後に操作した画面の大きさに合わせる
    let mut size = (
        req["cols"].as_u64().unwrap_or(80) as u16,
        req["rows"].as_u64().unwrap_or(24) as u16,
    );
    resize(&s, size.0, size.1);
    mark(&s, &mut lock(&s));
    let mut ww = w.try_clone()?;
    std::thread::spawn(move || {
        for b in rx {
            if ww.write_all(&b).is_err() {
                break;
            }
        }
        let _ = ww.shutdown(std::net::Shutdown::Both);
    });
    let mut input = Input::default();
    let res = (|| -> std::io::Result<()> {
        loop {
            let mut kind = [0u8; 1];
            rd.read_exact(&mut kind)?;
            match kind[0] {
                IN_RESIZE => {
                    let mut b = [0u8; 4];
                    rd.read_exact(&mut b)?;
                    size = (
                        u16::from_be_bytes([b[0], b[1]]),
                        u16::from_be_bytes([b[2], b[3]]),
                    );
                    resize(&s, size.0, size.1);
                }
                _ => {
                    let mut l = [0u8; 4];
                    rd.read_exact(&mut l)?;
                    // 画面のクライアントは 8KB ずつ送る。壊れた長さでメモリを使い切らない
                    let len = u32::from_be_bytes(l) as usize;
                    if len > 4 << 20 {
                        return Err(std::io::Error::other("input too long"));
                    }
                    let mut data = vec![0u8; len];
                    rd.read_exact(&mut data)?;
                    resize(&s, size.0, size.1);
                    {
                        let mut st = lock(&s);
                        if st.focus_app != app {
                            st.focus_app = app.clone();
                        }
                    }
                    if input.feed(&s, &data) {
                        return Ok(()); // detach
                    }
                }
            }
        }
    })();
    lock(&s).clients.retain(|(c, _)| *c != cid);
    let _ = w.shutdown(std::net::Shutdown::Both);
    res
}

/// 端末アプリの bundle id として使える文字だけか (open -b に渡す)
pub(super) fn valid_app_id(a: &str) -> bool {
    !a.is_empty()
        && a.len() <= 255
        && a.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// F12 のサイドバー操作。上下で選び (タブは選ぶと表示する)、Enter か → で開く。タブの行は Enter で作業に戻り、→ でメニュー。戻り値は (使ったバイト数, 離脱するか)。
pub(super) fn sidebar_input(s: &Shared, rest: &[u8], fwd: &mut Vec<u8>) -> (usize, bool) {
    let starts = |a: &[u8], b: &[u8]| rest.starts_with(a) || rest.starts_with(b);
    let (up, down) = (starts(b"\x1b[A", b"\x1bOA"), starts(b"\x1b[B", b"\x1bOB"));
    let right = starts(b"\x1b[C", b"\x1bOC");
    let mut st = lock(s);
    if !st.prefix {
        return (0, false);
    }
    let used = if rest[0] == 0x1b { esc_len(rest) } else { 1 };
    let plus = st.plus_row();
    st.cursor = st.cursor.min(plus); // 開いている間にタブが減ったか、グループを閉じたとき
    match rest[0] {
        _ if up => st.cursor = st.cursor.saturating_sub(1),
        _ if down => st.cursor = (st.cursor + 1).min(plus),
        b'k' => st.cursor = st.cursor.saturating_sub(1),
        b'j' => st.cursor = (st.cursor + 1).min(plus),
        b'c' => return (used, activate(s, st, CUR_CONFIG, fwd)),
        b'e' => return (used, activate(s, st, CUR_EXIT, fwd)),
        // 右の Unread のプレビューを出す・隠す (設定の Unread preview と同じ。保存する)
        b'p' => {
            st.alerts.preview = !st.alerts.preview;
            let sock = st.sock.clone();
            save_alerts(&sock, &st.alerts);
            log_event(&sock, "ui", &json!({"preview": st.alerts.preview}));
        }
        // タブの行の Enter はそのタブで作業に戻る (メニューは →)
        b'\r' if matches!(st.cursor_row(), Some(SideRow::Tab(_))) => {
            if let Some(SideRow::Tab(i)) = st.cursor_row() {
                st.active = i;
            }
            st.prefix = false;
        }
        _ if right || rest[0] == b'\r' => {
            let row = st.cursor;
            return (used, activate(s, st, row, fwd));
        }
        _ => {}
    }
    // タブの行に止まったときだけ表示を移す (見出しでは移さない)
    if let Some(SideRow::Tab(i)) = st.cursor_row() {
        st.active = i;
        // 閉じたグループの表示中のタブの行は、表示が移ると消える。カーソルは移った先のタブに付け直す
        st.cursor = st.row_of_tab(i).unwrap_or(st.cursor);
    }
    mark(s, &mut st);
    (used, false)
}

/// サイドバーの項目を開く (Enter / →)。戻り値は離脱するか。
pub(super) fn activate(
    s: &Shared,
    mut st: MutexGuard<'_, State>,
    row: usize,
    fwd: &mut Vec<u8>,
) -> bool {
    let plus = st.plus_row();
    match row {
        CUR_CONFIG => open_menu(&mut st),
        CUR_EXIT => {
            st.prefix = false;
            mark(s, &mut st);
            return true;
        }
        r if r < plus => match st.row_at(r) {
            Some(SideRow::Tab(i)) => open_session(&mut st, i),
            // 見出しは閉じたり開いたりする
            Some(SideRow::Header(g)) => {
                if let Some((key, _)) = st.groups().get(g) {
                    let key = key.clone();
                    st.toggle_group(&key);
                    mark(s, &mut st);
                }
            }
            None => {}
        },
        _ => {
            st.prefix = false;
            drop(st);
            flush(s, fwd);
            let _ = new_tab(s, None, None, None, true, None, false);
            return false;
        }
    }
    mark(s, &mut st);
    false
}

#[derive(Default)]
pub(super) struct Input {
    /// 端末の中をドラッグして文字を選んでいる。値は押した位置
    selecting: Option<Point>,
    /// 押してから動かした (ただのクリックではない)
    dragged: bool,
    /// サイドバーの境界をドラッグしている
    resizing: bool,
    /// 右の Unread の列の境界をドラッグしている
    resizing_preview: bool,
    /// サイドバーのタブをドラッグして並べ替えている。値はそのタブの id
    /// (位置で持つと、ドラッグ中にほかの並べ替えやタブの削除が起きたとき別のタブを引きずる)
    moving: Option<u32>,
}

impl Input {
    /// returns true when the client asked to detach.
    pub(super) fn feed(&mut self, s: &Shared, data: &[u8]) -> bool {
        let mut fwd = Vec::new();
        let mut i = 0;
        while i < data.len() {
            // マウスの報告 (SGR) は選択とホイールに使い、中へは流さない。旧形式 (ESC [ M + 3 バイト) は捨てる
            if data[i..].starts_with(b"\x1b[<")
                && let Some(end) = data[i..].iter().position(|c| *c == b'M' || *c == b'm')
            {
                flush(s, &mut fwd);
                if self.mouse(s, &data[i + 3..i + end], data[i + end] == b'M') {
                    return true; // Exit を押した
                }
                i += end + 1;
                continue;
            }
            if data[i..].starts_with(b"\x1b[M") && data.len() >= i + 6 {
                i += 6;
                continue;
            }
            if data[i..].starts_with(TOGGLE_SIDEBAR) {
                let mut st = lock(s);
                let hidden = !st.hidden;
                set_hidden(s, &mut st, hidden);
                mark(s, &mut st);
                i += TOGGLE_SIDEBAR.len();
                continue;
            }
            if data[i..].starts_with(PREFIX) {
                // F12 は中に送らない。開いているもの (サイドバー操作・Config・タブのメニュー) を閉じ、何も無ければサイドバー操作に入る。
                // サイドバーを隠していれば戻してから
                let mut st = lock(s);
                set_hidden(s, &mut st, false);
                let closed = st.menu.take().is_some() | st.session.take().is_some() | st.prefix;
                st.prefix = !closed;
                st.cursor = st.row_of_tab(st.active).unwrap_or(CUR_TABS);
                mark(s, &mut st);
                i += PREFIX.len();
                continue;
            }
            let used = session_input(s, &data[i..]);
            if used > 0 {
                i += used;
                continue;
            }
            let used = menu_input(s, &data[i..]);
            if used > 0 {
                i += used;
                continue;
            }
            let (used, detach) = sidebar_input(s, &data[i..], &mut fwd);
            if detach {
                flush(s, &mut fwd);
                return true;
            }
            if used > 0 {
                i += used;
                continue;
            }
            fwd.push(data[i]);
            i += 1;
        }
        flush(s, &mut fwd);
        false
    }

    /// マウス。サイドバーとポップアップは乗ると反応し、左クリックで選ぶ・実行、右クリックでタブのメニュー (値の行は 1 つ戻す)。
    /// 端末の中は左ドラッグで文字を選んで離すとクリップボードへ、ホイールでスクロール。戻り値は Exit を押したか
    fn mouse(&mut self, s: &Shared, seq: &[u8], press: bool) -> bool {
        let p: Vec<i32> = std::str::from_utf8(seq)
            .unwrap_or("")
            .split(';')
            .filter_map(|x| x.parse().ok())
            .collect();
        let [btn, x, y] = p[..] else { return false };
        let (x, y) = (x - 1, y - 1);
        let (motion, button, wheel) = (btn & 32 != 0, btn & 3, btn & 64 != 0);
        let mut st = lock(s);
        let at = ratatui::layout::Position::new(x.max(0) as u16, y.max(0) as u16);
        let hit = st
            .hits
            .borrow()
            .iter()
            .find(|(r, _)| r.contains(at))
            .map(|(_, h)| *h);
        let popup = st.menu.is_some() || st.session.is_some();
        // サイドバーを隠しているときは、上端の帯を押すと戻す。端末の中は帯の 1 行分ずらす
        if st.hidden && hit == Some(Hit::TopBar) {
            if press && !motion && button == 0 {
                set_hidden(s, &mut st, false);
                mark(s, &mut st);
            }
            return false;
        }
        let y = y - st.hidden as i32;
        if self.resizing {
            if motion {
                set_sidebar(s, &mut st, x + 1);
            } else if !press {
                self.resizing = false;
            }
            return false;
        }
        // 右の列の境界は左へ引くと広がる。離したときに幅を残す
        if self.resizing_preview {
            if motion {
                let w = st.cols as i32 - x;
                set_preview_width(s, &mut st, Some(w), false);
            } else if !press {
                self.resizing_preview = false;
                let w = st.alerts.preview_width.map(i32::from);
                set_preview_width(s, &mut st, w, true);
            }
            mark(s, &mut st);
            return false;
        }
        // タブのドラッグ。乗った行のタブの位置へ動かす
        if let Some(id) = self.moving {
            if motion && button == 0 {
                // つかんだタブが閉じられていたら、ドラッグをやめる
                let Some(from) = st.tabs.iter().position(|t| t.id == id) else {
                    self.moving = None;
                    return false;
                };
                if let Some(Hit::Side(row)) = hit
                    && let Some(SideRow::Tab(to)) = st.row_at(row)
                    && to != from
                {
                    st.move_tab(from, to);
                    mark(s, &mut st);
                }
                return false;
            }
            if !press {
                self.moving = None;
                return false;
            }
        }
        // ボタンを押していない移動 (ホバー)。サイドバーの行を明るくし、ポップアップの項目は選ぶ
        if motion && button == 3 {
            let hover = match hit {
                Some(Hit::Side(r)) => Some(r),
                _ => None,
            };
            let mut changed = std::mem::replace(&mut st.hover, hover) != hover;
            // 端末の中では、乗っている URL に下線を引く
            let side = st.side() as i32;
            let inner = st.inner_size().0 as i32;
            let th = (st.alerts.links && !popup && x >= side && x < side + inner && y >= 0)
                .then(|| ((x - side) as u16, y as u16));
            changed |= std::mem::replace(&mut st.term_hover, th) != th;
            match hit {
                Some(Hit::MenuRow(k) | Hit::MenuButton(k, _)) => {
                    if let Some(m) = st.menu.as_mut().filter(|m| m.edit.is_none()) {
                        if m.sel != k {
                            (m.sel, m.act, m.confirm) = (k, DEST_EDIT, false);
                            changed = true;
                        }
                        if let Some(Hit::MenuButton(_, act)) = hit
                            && m.act != act
                        {
                            m.act = act;
                            changed = true;
                        }
                    }
                }
                Some(Hit::TabRow(i)) => {
                    if let Some(p) = st
                        .session
                        .as_mut()
                        .filter(|p| p.name.is_none() && p.sel != i)
                    {
                        p.sel = i;
                        changed = true;
                    }
                }
                _ => {}
            }
            if changed {
                mark(s, &mut st);
            }
            return false;
        }
        if wheel && popup {
            drop(st);
            let key: &[u8] = if btn & 1 == 0 { b"k" } else { b"j" };
            if session_input(s, key) == 0 {
                menu_input(s, key);
            }
            return false;
        }
        if press && !motion && !wheel {
            // 値を選ぶ行 (←/→) は、左クリックで次、右クリックで前の値。それ以外は左クリックで Enter
            let key = |value: bool| -> Option<&'static [u8]> {
                match (value, button) {
                    (true, 0) => Some(b"\x1b[C"),
                    (true, 2) => Some(b"\x1b[D"),
                    (false, 0) => Some(b"\r"),
                    _ => None,
                }
            };
            match (button, hit) {
                (0, Some(Hit::Side(row))) => {
                    st.menu = None;
                    st.session = None;
                    // タブは選んで作業に戻る
                    if let Some(SideRow::Tab(i)) = st.row_at(row) {
                        st.active = i;
                        st.prefix = false;
                        self.moving = Some(st.tabs[i].id);
                        mark(s, &mut st);
                        return false;
                    }
                    return activate(s, st, row, &mut Vec::new());
                }
                (2, Some(Hit::Side(row))) if matches!(st.row_at(row), Some(SideRow::Tab(_))) => {
                    let Some(SideRow::Tab(i)) = st.row_at(row) else {
                        return false;
                    };
                    st.menu = None;
                    st.active = i;
                    open_session(&mut st, i);
                    mark(s, &mut st);
                    return false;
                }
                (0, Some(Hit::Border)) => {
                    self.resizing = true;
                    return false;
                }
                (0, Some(Hit::PreviewBorder)) if !popup => {
                    self.resizing_preview = true;
                    return false;
                }
                (_, Some(Hit::MenuRow(k))) => {
                    let Some(m) = st.menu.as_mut().filter(|m| m.edit.is_none()) else {
                        return false;
                    };
                    (m.sel, m.act, m.confirm) = (k, DEST_EDIT, false);
                    let value = matches!(
                        menu_choices(&st).get(k),
                        Some(
                            Row::Sidebar
                                | Row::Usage
                                | Row::Links
                                | Row::Preview
                                | Row::PreviewWidth
                                | Row::Sound
                                | Row::Popup
                                | Row::Quiet
                        )
                    );
                    drop(st);
                    if let Some(k) = key(value) {
                        menu_input(s, k);
                    }
                    return false;
                }
                (0, Some(Hit::MenuButton(k, act))) => {
                    let Some(m) = st.menu.as_mut().filter(|m| m.edit.is_none()) else {
                        return false;
                    };
                    // 確認中でなければ、削除のボタンは確認を出す (確認中の「削除する」で消す)
                    if m.sel != k {
                        m.confirm = false;
                    }
                    (m.sel, m.act) = (k, act);
                    drop(st);
                    menu_input(s, b"\r");
                    return false;
                }
                (_, Some(Hit::TabRow(i))) => {
                    let Some(p) = st.session.as_mut().filter(|p| p.name.is_none()) else {
                        return false;
                    };
                    p.sel = i;
                    let value = matches!(
                        session_items(&st, st.session.as_ref().unwrap())
                            .get(i)
                            .map(|x| &x.0),
                        Some(SessionItem::Dest | SessionItem::AutoYes)
                    );
                    drop(st);
                    if let Some(k) = key(value) {
                        session_input(s, k);
                    }
                    return false;
                }
                // 右の列の Unread のタブは、押すとそのタブへ移る
                (0, Some(Hit::Preview(i))) if !popup && i < st.tabs.len() => {
                    st.active = i;
                    st.prefix = false;
                    mark(s, &mut st);
                    return false;
                }
                (0, None) if popup => {
                    st.menu = None;
                    st.session = None;
                    mark(s, &mut st);
                    return false;
                }
                _ => {}
            }
        }
        if popup {
            return false;
        }
        let side = st.side() as i32;
        let inner = st.inner_size().0 as i32;
        let a = st.active;
        let links_on = st.alerts.links;
        let Some(t) = st.tabs.get_mut(a) else {
            return false;
        };
        if wheel {
            let up = btn & 1 == 0;
            let mode = *t.term.mode();
            if let Some(report) = mouse_report(mode, btn, x - side + 1, y + 1) {
                let _ = t.writer.write_all(&report);
            } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
                let key: &[u8] = match (up, mode.contains(TermMode::APP_CURSOR)) {
                    (true, true) => b"\x1bOA",
                    (true, false) => b"\x1b[A",
                    (false, true) => b"\x1bOB",
                    (false, false) => b"\x1b[B",
                };
                let _ = t.writer.write_all(&key.repeat(3));
            } else {
                t.term
                    .scroll_display(Scroll::Delta(if up { 3 } else { -3 }));
            }
            mark(s, &mut st);
            return false;
        }
        // Ctrl か Option (Alt) か Cmd を押しながらのクリックは、選ばずに URL を開く (Cmd は外側の端末が送ってこない)。
        // Ctrl+クリックを右クリックとして送る端末もあるので、右ボタンでも開く。ただのクリックは離したときに開く
        let modified = btn & (16 | 8) != 0 && matches!(button, 0 | 2);
        if press && !motion && !wheel && (modified || (button == 0 && cmd_down())) {
            if links_on {
                open_link_at(s, &mut st, x - side, y);
            }
            return false;
        }
        if button != 0 {
            return false;
        }
        // 端末の外 (サイドバー) へはみ出しても、端末の端の列で選ぶ
        let g = t.term.grid();
        let col = (x - side).clamp(0, g.columns() as i32 - 1) as usize;
        let pt = Point::new(
            Line(y.clamp(0, g.screen_lines() as i32 - 1) - g.display_offset() as i32),
            Column(col),
        );
        match (self.selecting, motion, press) {
            (None, false, true) if x >= side && x < side + inner => {
                t.term.selection = Some(Selection::new(SelectionType::Simple, pt, Side::Left));
                self.selecting = Some(pt);
                self.dragged = false;
            }
            (Some(start), true, _) => {
                self.dragged = true;
                // 押した位置より前 (左や上) へ戻したときやサイドバーへはみ出したときは、その文字も含める
                let edge = if x < side || pt < start {
                    Side::Left
                } else {
                    Side::Right
                };
                if let Some(sel) = t.term.selection.as_mut() {
                    sel.update(pt, edge);
                }
            }
            // 動かさずに離した (ただのクリック) なら、URL の上では開く
            (Some(_), false, false) if !self.dragged => {
                self.selecting = None;
                t.term.selection = None;
                if links_on {
                    open_link_at(s, &mut st, x - side, y);
                }
            }
            (Some(_), false, false) => {
                self.selecting = None;
                // エージェントは画面の幅で自分で改行を入れるので、その改行をつなぐ
                let agent = t.agent.is_some() || cached_fg_agent(t).is_some();
                let text = if agent {
                    agent_selection(&t.term)
                } else {
                    t.term.selection_to_string()
                }
                .filter(|s| !s.trim().is_empty());
                match text {
                    Some(text) => copy(&mut st, &text),
                    None => t.term.selection = None,
                }
            }
            _ => {}
        }
        mark(s, &mut st);
        false
    }
}

/// 選んだ文字。エージェント (claude など) が画面の幅で入れた改行はつなぐ
pub(super) fn agent_selection(term: &Term<Listener>) -> Option<String> {
    let text = term.selection_to_string()?;
    let range = term.selection.as_ref()?.to_range(term)?;
    let g = term.grid();
    let rows: Vec<(String, bool)> = (range.start.line.0..=range.end.line.0)
        .map(|l| {
            let row = &g[Line(l)];
            let full: String = (0..g.columns())
                .map(|c| &row[Column(c)])
                .filter(|c| !c.flags.contains(Flags::WIDE_CHAR_SPACER))
                .map(|c| c.c)
                .collect();
            let soft = row[Column(g.columns() - 1)].flags.contains(Flags::WRAPLINE);
            (full.trim_end().to_string(), soft)
        })
        .collect();
    Some(join_wrapped(&text, &rows, g.columns()))
}

/// 右に空けておく列。claude の差分の表示は 136 列の画面で 129 列までで折り返す
const WRAP_MARGIN: usize = 8;

/// text (選んだ文字。行は rows の端末の折り返しでつないだ論理行) のうち、エージェントが画面の幅で入れた改行をつなぐ。
/// rows は選んだ範囲の各行の全体 (右の空白を除く) と、端末の折り返しで次の行へ続くか。
/// 改行の前の行に次の行の最初の語が入らなかったときだけつなぐ。次の行が空・箇条書き・枠などのときはつながない。
/// 次の行の字下げは外し、差分の表示 (「  103 +…」の続きの「      +…」) は + / - も外して文字のままつなぐ
pub(super) fn join_wrapped(text: &str, rows: &[(String, bool)], cols: usize) -> String {
    use ratatui::text::Line as TLine;
    let width = |s: &str| TLine::from(s).width();
    // 端末の折り返しでつないだ論理行ごとの (最初の行, 最後の行)
    let mut groups: Vec<(&str, &str)> = Vec::new();
    let mut open = false;
    for (full, soft) in rows {
        if open {
            groups.last_mut().unwrap().1 = full;
        } else {
            groups.push((full, full));
        }
        open = *soft;
    }
    // 行の終わりまで選ぶと、最後に改行が付く
    let (body_text, tail) = match text.strip_suffix('\n') {
        Some(t) => (t, "\n"),
        None => (text, ""),
    };
    let lines: Vec<&str> = body_text.split('\n').collect();
    if lines.len() != groups.len() {
        return text.to_string();
    }
    let diff_head = |l: &str| {
        let t = l.trim_start();
        let d = t.chars().take_while(char::is_ascii_digit).count();
        (d > 0 && (t[d..].starts_with(" +") || t[d..].starts_with(" -")))
            .then(|| l.len() - t.len() + d + 1)
    };
    let mut out = lines[0].to_string();
    // 今の論理行の最初の行 (差分の続きかを見る)
    let mut head = groups[0].0;
    for k in 1..lines.len() {
        let (prev, next) = (groups[k - 1].1, groups[k].0);
        let body = next.trim_start();
        let indent = next.len() - body.len();
        // 差分の続き: 前の論理行の + / - と同じ列に + / - がある
        let diff = diff_head(head)
            .is_some_and(|at| indent == at && head[at..].chars().next() == body.chars().next());
        let word = if diff {
            body[1..]
                .chars()
                .next()
                .map(|c| c.to_string())
                .unwrap_or_default()
        } else {
            body.split(' ').next().unwrap_or("").to_string()
        };
        let digits = body.chars().take_while(char::is_ascii_digit).count();
        let list = body.starts_with(['-', '*', '•', '●', '⏺', '⎿', '│', '─', '❯', '>', '#', '+'])
            || (digits > 0 && [". ", ") "].iter().any(|m| body[digits..].starts_with(m)));
        let full = width(prev) + 1 + width(&word) > cols.saturating_sub(WRAP_MARGIN);
        let line = lines[k];
        if body.is_empty() || (!diff && list) || !full {
            out.push('\n');
            out.push_str(line);
            head = next;
            continue;
        }
        // 選んだ部分の字下げ (と差分の印) を外してつなぐ
        let skip = line.len() - line.trim_start().len() + diff as usize;
        let rest = line.get(skip..).unwrap_or("");
        let wide = |c: Option<char>| c.is_some_and(|c| width(&c.to_string()) > 1);
        if !diff && !wide(out.chars().last()) && !wide(rest.chars().next()) {
            out.push(' ');
        }
        out.push_str(rest);
    }
    out + tail
}

/// 今のタブの画面の (col, row) にある URL を開き、一瞬色を反転する。URL でなければ何もしない
fn open_link_at(s: &Shared, st: &mut State, col: i32, row: i32) {
    let a = st.active;
    let Some(t) = st.tabs.get(a) else {
        return;
    };
    let g = t.term.grid();
    let (w, h) = (g.columns(), g.screen_lines());
    if col < 0 || col as usize >= w || row < 0 || row as usize >= h {
        return;
    }
    let cwd = tab_cwd(t);
    let links = link_map(&t.term, w, h, cwd.as_deref());
    let Some(url) = links[row as usize * w + col as usize].as_deref() else {
        return;
    };
    open_url(url);
    st.link_flash = Some((url.to_string(), std::time::Instant::now()));
    mark(s, st);
    let s = s.clone();
    std::thread::spawn(move || {
        std::thread::sleep(LINK_FLASH);
        let mut st = lock(&s);
        mark(&s, &mut st);
    });
}

/// 中のアプリがマウス報告を求めていれば、その形式で送るバイト列 (col, row は 1 始まり)。
/// claude などは自分でスクロールするので、矢印に変えると入力履歴が動いてしまう。
pub(super) fn mouse_report(mode: TermMode, btn: i32, col: i32, row: i32) -> Option<Vec<u8>> {
    if !mode.intersects(TermMode::MOUSE_MODE) {
        return None;
    }
    let (col, row) = (col.max(1), row.max(1));
    if mode.contains(TermMode::SGR_MOUSE) {
        return Some(format!("\x1b[<{btn};{col};{row}M").into_bytes());
    }
    // 旧形式は 1 バイトで表せる 223 までしか送れない
    let byte = |v: i32| (32 + v.min(223)) as u8;
    Some(vec![0x1b, b'[', b'M', byte(btn), byte(col), byte(row)])
}

/// サーバーと同じ Mac の画面なら pbcopy、ssh 越しの端末には OSC 52 で渡す。
pub(super) fn copy(st: &mut State, text: &str) {
    if let Ok(mut c) = std::process::Command::new("/usr/bin/pbcopy")
        .stdin(std::process::Stdio::piped())
        .spawn()
    {
        if let Some(mut i) = c.stdin.take() {
            let _ = i.write_all(text.as_bytes());
        }
        std::thread::spawn(move || c.wait());
    }
    let osc = format!("\x1b]52;c;{}\x07", base64(text.as_bytes())).into_bytes();
    st.clients.retain(|(_, c)| c.send(osc.clone()).is_ok());
}

pub(super) fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            out.push(if k <= c.len() {
                T[(n >> (18 - 6 * k) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

pub(super) fn flush(s: &Shared, fwd: &mut Vec<u8>) {
    if fwd.is_empty() {
        return;
    }
    let mut st = lock(s);
    let a = st.active;
    if let Some(t) = st.tabs.get_mut(a) {
        let _ = t.writer.write_all(fwd);
        let hidden = super::inputlog::no_echo(t);
        let lines = t.line.feed(fwd, hidden);
        for (text, hidden) in lines {
            super::inputlog::record(
                &st,
                a,
                "typed",
                hidden,
                json!({"text": super::inputlog::summary(&text)}),
            );
        }
        let Some(t) = st.tabs.get_mut(a) else {
            fwd.clear();
            return;
        };
        t.last_used = now_secs();
        t.typed = Some(std::time::Instant::now());
        let changed = t.term.selection.take().is_some() || t.term.grid().display_offset() != 0;
        t.term.scroll_display(Scroll::Bottom);
        if changed {
            mark(s, &mut st);
        }
    }
    fwd.clear();
}

/// Cmd を押しているか。端末は Cmd+クリックをマウスの報告に入れないので、mac ではキーボードの今の状態を読む
/// (CGEventSourceFlagsState は修飾キーの状態だけを返し、アクセシビリティや入力監視の許可は要らない)
#[cfg(all(target_os = "macos", not(test)))]
fn cmd_down() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceFlagsState(state: i32) -> u64;
    }
    // kCGEventSourceStateCombinedSessionState と kCGEventFlagMaskCommand
    unsafe { CGEventSourceFlagsState(0) & 0x10_0000 != 0 }
}
#[cfg(all(not(target_os = "macos"), not(test)))]
fn cmd_down() -> bool {
    false
}
#[cfg(test)]
pub(super) static CMD_DOWN: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
fn cmd_down() -> bool {
    CMD_DOWN.load(std::sync::atomic::Ordering::Relaxed)
}
