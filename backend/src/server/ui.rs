use super::*;

// ---------- rendering ----------

pub(super) fn render_loop(s: Shared) {
    let mut term: Option<Terminal<CrosstermBackend<Vec<u8>>>> = None;
    let mut size = (0, 0);
    let mut modes = None;
    loop {
        {
            let mut st = lock(&s);
            while !st.dirty {
                st = s.1.wait(st).unwrap_or_else(|e| e.into_inner());
            }
        }
        std::thread::sleep(Duration::from_millis(4)); // 連続出力をまとめて 1 フレームにする
        let mut st = lock(&s);
        st.dirty = false;
        // 画面がつながっていなければ描かない (つないだときに全面を描く)
        if st.clients.is_empty() {
            st.full_redraw = true;
            continue;
        }
        let active = st.active;
        if !st.clients.is_empty()
            && let Some(t) = st.tabs.get_mut(active)
        {
            t.unread = false;
        }
        let _ = st.refresh_groups();
        // Unread の列が出たり消えたりしたら、タブの端末の幅を合わせ直す
        let want = st.inner_size().0 as usize;
        if st.tabs.first().is_some_and(|t| t.term.columns() != want) {
            relayout(&s, &mut st);
        }
        let full =
            std::mem::take(&mut st.full_redraw) || size != (st.cols, st.rows) || term.is_none();
        let mut out = b"\x1b[?2026h".to_vec();
        if full {
            size = (st.cols, st.rows);
            let t = Terminal::with_options(
                CrosstermBackend::new(Vec::new()),
                TerminalOptions {
                    viewport: Viewport::Fixed(Rect::new(0, 0, size.0, size.1)),
                },
            )
            .expect("vec backend");
            // Terminal::clear は実端末へカーソル位置を問い合わせるため tty の無いサーバでは失敗する。自前で消す
            // マウスはボタンを押していない移動 (ホバー) まで受け取る (1003)。どの版の画面がつないでもここで有効にする
            out.extend_from_slice(b"\x1b[?1003h\x1b[?1006h\x1b[0m\x1b[H\x1b[2J");
            term = Some(t);
            modes = None;
        }
        let t = term.as_mut().unwrap();
        // 描画で panic しても描画スレッドを止めない (止まると画面だけ固まる)。次は全面を描き直す
        let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = t.draw(|f| draw(f, &st));
        }))
        .is_ok();
        if !ok {
            // すぐ描き直すと同じ panic を繰り返すので、次の変化を待つ
            term = None;
            continue;
        }
        let t = term.as_mut().unwrap();
        out.append(t.backend_mut().writer_mut());
        // F12 の操作中は日本語入力の変換候補のためにカーソルを項目へ置くが、文字を入力中でなければ見せない
        if st.prefix
            || st.menu.as_ref().is_some_and(|m| m.edit.is_none())
            || st.session.as_ref().is_some_and(|p| p.name.is_none())
        {
            out.extend_from_slice(b"\x1b[?25l");
        }
        // 外側の端末が送るキー列 (矢印・ペースト) を中のアプリのモードに合わせる
        let m = st
            .tabs
            .get(st.active)
            .map(|t| *t.term.mode())
            .unwrap_or(TermMode::empty());
        let want = (
            m.contains(TermMode::APP_CURSOR),
            m.contains(TermMode::BRACKETED_PASTE),
        );
        if modes != Some(want) {
            out.extend_from_slice(if want.0 { b"\x1b[?1h" } else { b"\x1b[?1l" });
            out.extend_from_slice(if want.1 {
                b"\x1b[?2004h"
            } else {
                b"\x1b[?2004l"
            });
            modes = Some(want);
        }
        out.extend_from_slice(b"\x1b[?2026l");
        st.clients.retain(|(_, c)| c.send(out.clone()).is_ok());
    }
}

pub(super) fn state_glyph(state: Option<&str>) -> (&'static str, Color, &'static str) {
    match state {
        Some("working") => ("●", Color::Yellow, "working"),
        Some("waiting") => ("◆", Color::LightRed, "asking"),
        Some("done") => ("✓", Color::LightGreen, "done"),
        Some("auth_required") => ("!", Color::LightRed, "login"),
        Some(_) => ("○", Color::DarkGray, "idle"),
        None => (" ", Color::Reset, ""),
    }
}

pub(super) fn draw(f: &mut Frame, st: &State) {
    let area = f.area();
    st.hits.borrow_mut().clear();
    // サイドバーの行が入らない大きさでは何も描かない (画面の外へ書くと panic する)
    if area.height < 6 || area.width < 4 {
        return;
    }
    // サイドバーを隠しているときは、上端の 1 行に名前と戻し方だけ出す
    let side = Rect::new(0, 0, st.side().min(area.width), area.height);
    let top = st.hidden as u16;
    let pw = st.preview().min(area.width - side.width);
    let main = Rect::new(
        side.width,
        top,
        area.width - side.width - pw,
        area.height - top,
    );
    if pw > 0 {
        draw_preview(
            f.buffer_mut(),
            Rect::new(area.width - pw, top, pw, area.height - top),
            st,
        );
    }
    let buf = f.buffer_mut();
    let side_rows = st.side_rows();
    let plus = CUR_TABS + side_rows.len();
    let (row_config, row_exit, tabs_top) = rows(side.width);
    let shown = tab_rows(side_rows.len(), side.height, side.width, footer(st)).0;
    if st.hidden {
        let name = st
            .tabs
            .get(st.active)
            .map(|t| t.name.clone().unwrap_or_else(|| t.title.clone()))
            .unwrap_or_default();
        let bar = Style::default()
            .fg(Color::Indexed(250))
            .bg(Color::Indexed(236));
        buf.set_style(Rect::new(0, 0, area.width, 1), bar);
        let text = format!(" {} · {name} · Shift+F12: sidebar", head_title());
        buf.set_stringn(0, 0, text, area.width as usize, bar);
        st.hits
            .borrow_mut()
            .push((Rect::new(0, 0, area.width, 1), Hit::TopBar));
    }
    if !st.hidden {
        // 背景は塗らない (半透明の端末で透けるように)。端末との境目は右端の縦線で示す
        let bg = Style::default();
        let cursor = |row: usize, base: Style| {
            if st.prefix && st.cursor == row {
                base.patch(cursor_style())
            } else if st.hover == Some(row) {
                base.bg(Color::Indexed(239))
            } else {
                base
            }
        };
        let side_hit = |y: u16, row: usize| {
            st.hits.borrow_mut().push((
                Rect::new(0, y, side.width.saturating_sub(1), 1),
                Hit::Side(row),
            ))
        };
        st.hits.borrow_mut().push((
            Rect::new(side.width.saturating_sub(1), 0, 1, side.height),
            Hit::Border,
        ));
        let (row_config, row_exit, tabs_top) = rows(side.width);
        let ver = format!("v{}", env!("CARGO_PKG_VERSION"));
        let (vx, vy) = if row_config == 1 { (10, 0) } else { (1, 1) };
        buf.set_stringn(
            1,
            0,
            "MornDeck",
            side.width.saturating_sub(1) as usize,
            bg.add_modifier(Modifier::BOLD),
        );
        buf.set_stringn(
            vx,
            vy,
            ver,
            side.width.saturating_sub(vx + 1) as usize,
            bg.fg(Color::Indexed(245)),
        );
        let h = side.height;
        let (shown, plus_y) = tab_rows(side_rows.len(), h, side.width, footer(st));
        let groups = st.groups();
        let labels = group_labels(&groups.iter().map(|g| g.0.clone()).collect::<Vec<_>>());
        for (row, y, icon, label) in [
            (CUR_CONFIG, row_config, "⚙", "Config (c)"),
            (CUR_EXIT, row_exit, "✕", "Exit (e)"),
            (plus, plus_y, "+", ""),
        ] {
            let style = cursor(row, bg);
            side_hit(y, row);
            buf.set_style(Rect::new(0, y, side.width.saturating_sub(1), 1), style);
            buf.set_stringn(1, y, icon, 2, style);
            buf.set_stringn(
                LABEL_X,
                y,
                label,
                side.width.saturating_sub(LABEL_X + 1) as usize,
                style,
            );
        }
        buf.set_stringn(
            0,
            tabs_top - 1,
            "─".repeat(side.width as usize),
            side.width as usize,
            bg.fg(Color::Indexed(240)),
        );
        if st.alerts.execution_order {
            buf.set_stringn(
                1,
                tabs_top - 1,
                " Execution ",
                side.width.saturating_sub(2) as usize,
                bg.fg(Color::Indexed(250)),
            );
        }
        let mut group_end = 0;
        for (r, row) in side_rows.iter().enumerate().take(shown) {
            let y = tabs_top + r as u16;
            side_hit(y, CUR_TABS + r);
            let i = match *row {
                SideRow::Tab(i) => i,
                SideRow::Header(g) => {
                    group_end = groups[g].1.end;
                    draw_header(
                        buf,
                        Rect::new(0, y, side.width, 1),
                        st,
                        g,
                        &labels,
                        cursor(CUR_TABS + r, bg),
                    );
                    continue;
                }
            };
            let t = &st.tabs[i];
            // エージェントが動いているのにフックが届いていないタブは「no hooks」(状態が出ない理由が分かるように)
            let (g, gc, label) = if t.state.is_none() && silent(t).is_some() {
                ("!", Color::Yellow, "no hooks")
            } else if st.alerts.execution_order && t.state.is_none() && t.shell_busy {
                state_glyph(Some("working"))
            } else {
                state_glyph(t.state)
            };
            let base = if i == st.active {
                bg.bg(Color::Indexed(24)).add_modifier(Modifier::BOLD)
            } else {
                bg
            };
            let base = cursor(CUR_TABS + r, base);
            buf.set_style(Rect::new(0, y, side.width.saturating_sub(1), 1), base);
            let (icon, ic) = match t.agent.as_deref().or_else(|| cached_fg_agent(t)) {
                Some("claude") => ("✻", Color::Rgb(217, 119, 87)),
                Some("codex") => ("❖", Color::Rgb(16, 163, 127)),
                Some("copilot") => ("◈", Color::Rgb(137, 87, 229)),
                _ => (" ", Color::Reset),
            };
            // 実行順ではグループの直後にも見出しの無い単独タブが来る
            if st.alerts.execution_order && i < group_end {
                buf.set_string(0, y, "│", base.fg(Color::Indexed(245)));
            }
            buf.set_stringn(1, y, icon, 1, base.fg(ic));
            buf.set_stringn(2, y, g, 1, base.fg(gc));
            // 完了してまだ誰も見ていないタブは「未読」と ● で目立たせる
            let unread = t.unread && t.state == Some("done");
            let (label, base) = if unread {
                (
                    "unread",
                    base.fg(Color::LightGreen).add_modifier(Modifier::BOLD),
                )
            } else {
                (label, base)
            };
            if unread {
                buf.set_stringn(3, y, "●", 1, base);
            }
            let title = t.name.as_ref().unwrap_or(&t.title);
            // ラベルは最大 7 文字 (working)。幅 8 セルに詰めてタイトルの開始位置を揃える
            let pad = " ".repeat(8usize.saturating_sub(label.chars().count()));
            let name = if label.is_empty() {
                title.clone()
            } else {
                format!("{label}{pad} {title}")
            };
            // 右端にモデルとエフォートを灰色で。名前と重なる (サイドバーが狭い) ときは出さない。F12 の ⚙ の場所も空ける
            let info = model_effort(t);
            let w = |s: &str| ratatui::text::Line::from(s).width() as u16;
            let right = side
                .width
                .saturating_sub(if st.prefix && st.cursor == CUR_TABS + r {
                    5
                } else {
                    2
                });
            if !info.is_empty() && LABEL_X + w(&name) + 2 + w(&info) <= right {
                buf.set_string(right - w(&info), y, &info, base.fg(Color::Indexed(245)));
            }
            buf.set_stringn(
                LABEL_X,
                y,
                name,
                side.width.saturating_sub(LABEL_X + 1) as usize,
                base,
            );
            // AutoYes のタブは、状態のラベルと名前の間に » (状態の無いタブはラベルの位置の手前)
            if t.auto_yes {
                let x = if label.is_empty() {
                    LABEL_X - 1
                } else {
                    LABEL_X + 8
                };
                if x + 1 < side.width {
                    buf.set_string(
                        x,
                        y,
                        "»",
                        base.fg(Color::LightMagenta).add_modifier(Modifier::BOLD),
                    );
                }
            }
            // F12 で選んでいるタブは右寄りに ⚙ (→ でメニュー)。縦線との間は 1 マス空ける
            if st.prefix && st.cursor == CUR_TABS + r && side.width > LABEL_X + 5 {
                buf.set_string(side.width - 4, y, " ⚙ ", base);
            }
        }
        draw_usage(buf, side, st, now_secs());
        // メニューの開き方と隠し方
        for (k, hint) in ["F12: menu", "Shift+F12: hide"].into_iter().enumerate() {
            buf.set_stringn(
                1,
                h.saturating_sub(2 - k as u16),
                hint,
                side.width.saturating_sub(2) as usize,
                bg.fg(Color::Indexed(250)),
            );
        }
        // 終わったログインセッションの警告、フックの警告の順。新しい版は、警告が無いときだけ灰色で控えめに出す
        let warn = if st.session_lost {
            Some(("! old login session".to_string(), Color::LightRed))
        } else if !st.stale_codex.is_empty() {
            Some(("! codex in old session".to_string(), Color::LightRed))
        } else if st
            .hooks
            .iter()
            .any(|(_, s)| matches!(s, hooks::Status::Blocked { .. }))
        {
            Some(("! hooks blocked".to_string(), Color::Yellow))
        } else if st
            .hooks
            .iter()
            .any(|(_, s)| matches!(s, hooks::Status::Outdated(_)))
        {
            Some(("! hooks outdated".into(), Color::Yellow))
        } else if st.hooks.iter().any(|(_, s)| *s == hooks::Status::Missing) {
            Some(("! hooks missing".into(), Color::Yellow))
        } else {
            st.update
                .as_ref()
                .map(|v| (format!("↑ v{v} available"), Color::Indexed(245)))
        };
        if let Some((w, color)) = warn {
            let warn = bg.fg(color);
            buf.set_stringn(
                0,
                h.saturating_sub(4),
                &w,
                side.width.saturating_sub(1) as usize,
                warn,
            );
            buf.set_stringn(
                0,
                h.saturating_sub(3),
                if st.session_lost || !st.stale_codex.is_empty() {
                    "  run mdeck restart"
                } else {
                    "  F12 → Config"
                },
                side.width.saturating_sub(1) as usize,
                warn,
            );
        }
        // 行の塗り (選択中・カーソル・ホバー) は境目の線の手前までにし、線の升は背景を塗らない
        if side.width > 0 {
            let line = Style::default().fg(Color::Indexed(240)).bg(Color::Reset);
            for y in 0..h {
                buf.set_string(
                    side.width - 1,
                    y,
                    if y == tabs_top - 1 { "┤" } else { "│" },
                    line,
                );
            }
        }
    }

    // Config / Exit / + を選んでいるときと Config を開いているときは、右側を端末の代わりにその説明かメニューにする
    let panel = st.menu.is_some() || (st.prefix && (st.cursor < CUR_TABS || st.cursor == plus));
    match st.tabs.get(st.active) {
        _ if panel => f.render_widget(ratatui::widgets::Clear, main),
        Some(t) => {
            let flash = st
                .link_flash
                .as_ref()
                .filter(|(_, at)| at.elapsed() < LINK_FLASH)
                .map(|(u, _)| u.as_str());
            let cwd = st.alerts.links.then(|| tab_cwd(t)).flatten();
            let (cur, on_link) = draw_term(
                buf,
                main,
                &t.term,
                st.alerts.links,
                st.term_hover,
                flash,
                cwd.as_deref(),
            );
            // リンクに乗っているときは、開き方を近くに出す
            if let (Some(link), Some((x, y))) = (on_link, st.term_hover) {
                let text = format!(" {} ", link_hint(&link));
                let w = text.chars().count() as u16;
                let y = if y + 1 < main.height {
                    y + 1
                } else {
                    y.saturating_sub(1)
                };
                let x = (main.x + x).min((main.x + main.width).saturating_sub(w));
                let r = Rect::new(x, main.y + y, w.min(main.width), 1);
                for x in r.x..r.x + r.width {
                    buf[(x, r.y)].reset();
                }
                buf.set_string(
                    r.x,
                    r.y,
                    &text,
                    Style::default().fg(Color::Black).bg(LINK_COLOR),
                );
            }
            if let Some(cur) = cur {
                f.set_cursor_position(cur);
            }
        }
        None => {
            buf.set_string(
                main.x + 1,
                0,
                "No tabs. Press + in the sidebar",
                Style::default(),
            );
        }
    }
    // F12 操作中と分かるよう画面全体を黄色い枠で囲む。端末の大きさは変えず端の 1 セルに重ねる (下端はフッター)
    let f12 = st.prefix || st.menu.is_some() || st.session.is_some();
    if f12 {
        let yellow = Style::default().fg(Color::Yellow);
        let title = ratatui::text::Span::styled(
            " F12 sidebar ",
            Style::default()
                .bg(Color::Yellow)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        );
        f.render_widget(
            ratatui::widgets::Block::bordered()
                .border_style(yellow)
                .title(title),
            area,
        );
    }
    // サイドバーやメニューの操作中は、日本語入力の変換候補がコンソールに出ないよう、カーソルを選んでいる項目へ置く
    if let Some(m) = &st.menu {
        let pos = draw_menu(f, main, m, st);
        f.set_cursor_position(pos);
    } else if panel && st.prefix {
        use ratatui::text::Line;
        match st.cursor {
            CUR_CONFIG => {
                draw_menu(
                    f,
                    main,
                    &Menu {
                        notice: Some("Enter / → / c to open".into()),
                        ..Menu::new(usize::MAX)
                    },
                    st,
                );
            }
            CUR_EXIT => {
                draw_box(
                    f,
                    main,
                    " Exit ",
                    vec![
                        Line::from("Close the MornDeck screen."),
                        Line::from("Tabs and the server keep running."),
                        Line::from("Run mdeck to return."),
                        Line::from(""),
                        Line::styled("Enter to close", Style::default().fg(Color::LightGreen)),
                    ],
                );
            }
            _ => {
                draw_box(
                    f,
                    main,
                    " New tab ",
                    vec![
                        Line::from("Open a shell tab in the home folder."),
                        Line::from("Start claude / codex / copilot inside it."),
                        Line::from(""),
                        Line::styled("Enter to open", Style::default().fg(Color::LightGreen)),
                    ],
                );
            }
        }
    }
    if let Some(p) = &st.session {
        let pos = draw_session(f, main, p, st);
        f.set_cursor_position(pos);
    }
    if st.prefix {
        let y = match st.cursor {
            CUR_CONFIG => row_config,
            CUR_EXIT => row_exit,
            c => tabs_top + (c - CUR_TABS).min(shown) as u16,
        };
        f.set_cursor_position((1, y));
    }
    // タブを選んでいるときは「→ でそのタブのメニュー」を、行のすぐ右と下端の先頭に札で出す。Tab キーと紛らわしくないよう Menu と書く
    let on_tab = st.prefix && matches!(st.cursor_row(), Some(SideRow::Tab(_)));
    let chip = Style::default()
        .bg(Color::Yellow)
        .fg(Color::Black)
        .add_modifier(Modifier::BOLD);
    if on_tab && st.cursor - CUR_TABS < shown && main.width > 0 {
        let y = tabs_top + (st.cursor - CUR_TABS) as u16;
        // 端末のセルは全角の幅 (ForcedWidth) を持つので、消してから書く (残すと札の文字が 1 つおきに送られない)
        f.render_widget(
            ratatui::widgets::Clear,
            Rect::new(main.x, y, main.width.min(8), 1),
        );
        f.buffer_mut()
            .set_stringn(main.x, y, " → Menu ", main.width as usize, chip);
    }
    if f12 {
        let text = if on_tab {
            "  Enter show tab  ↑↓/jk  c Config  s Sort  p Preview  e Exit  F12 close"
        } else if st.prefix {
            " ↑↓/jk select  Enter OK  c Config  s Sort  p Preview  e Exit  F12 close"
        } else if st.session.is_some() {
            // キーはタブのメニューの中に出す。ここはサイドバーの案内と食い違わないように閉じ方だけ
            " Menu  F12 close"
        } else {
            " ↑↓/jk select  Enter OK  F12 close"
        };
        let bar = Rect::new(0, area.height.saturating_sub(1), area.width, 1);
        // 下の端末の文字が残らないよう、行を消してから書く
        f.render_widget(ratatui::widgets::Clear, bar);
        let on = Style::default().bg(Color::Yellow).fg(Color::Black);
        f.buffer_mut().set_style(bar, on);
        // 下端の先頭は → の札を黒地で反転させて目立たせる
        let lead = if on_tab { " → Menu " } else { "" };
        let x = f
            .buffer_mut()
            .set_stringn(
                0,
                bar.y,
                lead,
                bar.width as usize,
                Style::default()
                    .bg(Color::Black)
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )
            .0;
        f.buffer_mut()
            .set_stringn(x, bar.y, text, bar.width.saturating_sub(x) as usize, on);
    }
}

/// サイドバー下部に claude / codex の週次・claude の 5 時間・copilot の月次の使用量。名前と枠の経過に対するずれ (使いすぎが +)、
/// claude の 5 時間は使用量とリセットまでの残り。下の行にゲージ。ゲージは塗りが使用量 (1/8 文字刻み)、│ が枠の中の今の位置。
/// claude の 5 時間はプランに無いときは行ごと出さない
pub(super) fn draw_usage(buf: &mut ratatui::buffer::Buffer, side: Rect, st: &State, now: u64) {
    use crate::usage::{Pace, ahead, fmt_ahead, fmt_left, gauge, pace, rows};
    if !st.alerts.usage {
        return;
    }
    let bg = Style::default();
    let width = side.width.saturating_sub(2) as usize;
    for (i, (name, week)) in rows(st.usage, now).enumerate() {
        let y = side.height.saturating_sub(footer(st)) + 2 * i as u16;
        // 低い画面では入らない行を描かない (画面の外へ書くと panic する)
        if y + 1 >= side.height {
            break;
        }
        let Some(w) = week else {
            buf.set_stringn(1, y, format!("{name} —"), width, bg.fg(Color::Indexed(245)));
            continue;
        };
        let a = ahead(w, now);
        // 週なら 1 日、5 時間なら 43 分を超えて使いすぎたら赤
        let color = match pace(w, a) {
            Pace::Within => Color::LightGreen,
            Pace::Ahead => Color::Yellow,
            Pace::High => Color::LightRed,
        };
        let label = if w.window == crate::usage::FIVE_HOURS {
            format!("{name} {}% {}", w.used.round(), fmt_left(w, now))
        } else {
            format!("{name} {}", fmt_ahead(a))
        };
        buf.set_stringn(1, y, label, width, bg.fg(color));
        let (at, used) = gauge(w, now, width);
        for x in 0..width {
            let fill = used.saturating_sub(x * 8).min(8);
            let cell = if fill == 8 {
                bg.bg(color)
            } else {
                bg.bg(Color::Indexed(238))
            };
            // 今の位置の印は、塗りの上 (黄・緑・赤) では黒、塗りの無い灰色の上では白にする (黄の上の白は見えないため)
            let mark = if fill == 8 {
                Color::Black
            } else {
                Color::White
            };
            let (sym, style) = if x == at {
                ("│", cell.fg(mark).add_modifier(Modifier::BOLD))
            } else {
                // 塗りの端のセルは、左から fill/8 だけ塗る
                match fill {
                    1..=7 => (
                        ["▏", "▎", "▍", "▌", "▋", "▊", "▉"][fill - 1],
                        cell.fg(color),
                    ),
                    _ => (" ", cell),
                }
            };
            buf.set_string(1 + x as u16, y + 1, sym, style);
        }
    }
}

/// 枠付きのポップアップを area の中央に出す (枠 + 左右 2 / 上下 1 の余白)。
/// 幅は一番長い行に合わせ (最小 60、最大は画面幅)。画面に入らない行は呼ぶ側が fit で詰めておく
pub(super) fn draw_box(
    f: &mut Frame,
    area: Rect,
    title: &str,
    lines: Vec<ratatui::text::Line>,
) -> Rect {
    use ratatui::widgets::{Block, Clear, Padding, Paragraph};
    let need = lines
        .iter()
        .map(|l| l.width() as u16 + BOX_PAD)
        .max()
        .unwrap_or(0);
    // 周りに黒い余白 (左右 2・上下 1) を残す
    let w = need.max(90).min(area.width.saturating_sub(4));
    let h = (lines.len() as u16 + 2 + 2 * PAD_Y).min(area.height.saturating_sub(2));
    let r = Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    );
    let margin = Rect::new(
        r.x.saturating_sub(2).max(area.x),
        r.y.saturating_sub(1).max(area.y),
        w + 4,
        h + 2,
    )
    .intersection(area);
    f.render_widget(Clear, margin);
    f.render_widget(
        Paragraph::new(lines).block(
            Block::bordered()
                .title(title)
                .padding(Padding::new(PAD_X, PAD_X, PAD_Y, PAD_Y)),
        ),
        r,
    );
    r
}

/// 選んでいる項目の色 (サイドバーとポップアップで同じ)
pub(super) fn cursor_style() -> Style {
    Style::default()
        .bg(Color::Rgb(255, 150, 40))
        .fg(Color::Black)
}

/// ポップアップの中の余白 (左右・上下)
pub(super) const PAD_X: u16 = 4;
pub(super) const PAD_Y: u16 = 2;
/// 枠 2 + 左右の余白
pub(super) const BOX_PAD: u16 = 2 + 2 * PAD_X;

/// ポップアップの 1 行に入る幅
pub(super) fn box_inner(area: Rect) -> usize {
    // draw_box は箱の左右に 2 ずつ余白を残す
    area.width.saturating_sub(BOX_PAD + 4) as usize
}

/// 表示幅 max に収める。はみ出すなら真ん中を … にする (URL の頭と末尾が見えるように)。
/// tail なら頭を … にして末尾を見せる (入力中の行)
pub(super) fn fit(text: &str, max: usize, tail: bool) -> String {
    let w = |s: &str| ratatui::text::Line::from(s).width();
    if w(text) <= max {
        return text.to_string();
    }
    let room = max.saturating_sub(1);
    let take = |it: &mut dyn Iterator<Item = char>, n: usize| {
        let mut out = String::new();
        for c in it {
            if w(&out) + w(c.encode_utf8(&mut [0; 4])) > n {
                break;
            }
            out.push(c);
        }
        out
    };
    let back = |n: usize| {
        take(&mut text.chars().rev(), n)
            .chars()
            .rev()
            .collect::<String>()
    };
    if tail {
        return format!("…{}", back(room));
    }
    let head = take(&mut text.chars(), room - room / 2);
    format!("{head}…{}", back(room / 2))
}

/// タブのメニューの行: (項目, 項目名, 今の値)。値の無い行は操作 (削除・閉じる)
pub(super) fn session_items(st: &State, p: &SessionPop) -> Vec<(SessionItem, String, String)> {
    if p.confirm_close {
        return vec![
            (SessionItem::KeepOpen, "Keep".into(), String::new()),
            (SessionItem::ConfirmClose, "Delete".into(), String::new()),
        ];
    }
    let Some(t) = st.tabs.iter().find(|t| t.id == p.tab) else {
        return Vec::new();
    };
    let name = match &p.name {
        Some(e) => e.shown(),
        None => t.name.clone().unwrap_or_else(|| "(none)".into()),
    };
    let on = if t.auto_yes { "on" } else { "off" };
    vec![
        (SessionItem::Name, "Name".into(), name),
        (
            SessionItem::Dest,
            "Webhook".into(),
            t.owner.clone().unwrap_or_else(|| "none".into()),
        ),
        (SessionItem::AutoYes, "AutoYes".into(), on.into()),
        (SessionItem::Close, "Delete tab…".into(), String::new()),
        (SessionItem::Done, "Close".into(), String::new()),
    ]
}

/// タブのメニューで選んでいる項目の説明。80 桁・既定のサイドバーで切れないよう 42 字以内
pub(super) fn session_help(item: &SessionItem) -> &'static str {
    match item {
        SessionItem::Name => "Shown in the sidebar. mdeck send uses it.",
        SessionItem::Dest => "Gets this tab's notices. Add in Config.",
        SessionItem::AutoYes => "Answers Yes to agent permission prompts.",
        SessionItem::Close => "Ends this tab and its agent session.",
        SessionItem::Done => "Back to the tab.",
        SessionItem::KeepOpen => "Leave the tab as it is.",
        SessionItem::ConfirmClose => "The agent's session in this tab ends.",
    }
}

/// 項目名の幅 (値の始まりを揃える)
const SESSION_LABEL: usize = 11;

/// タブの通知先の候補。なし・登録済みの通知先・今の通知先 (登録が消えていても選べるように)
pub(super) fn dest_choices(st: &State, current: Option<&str>) -> Vec<Option<String>> {
    let mut v: Vec<Option<String>> = std::iter::once(None)
        .chain(st.owner_webhooks.keys().cloned().map(Some))
        .collect();
    if let Some(c) = current.filter(|c| !st.owner_webhooks.contains_key(*c)) {
        v.push(Some(c.to_string()));
    }
    v
}

/// 戻り値は選んでいる項目の位置。入力中なら入力位置。日本語入力の変換候補はカーソルの位置に出るので、そこへ置く
pub(super) fn draw_session(f: &mut Frame, area: Rect, p: &SessionPop, st: &State) -> (u16, u16) {
    use ratatui::text::{Line, Span};
    let items = session_items(st, p);
    let title = st
        .tabs
        .iter()
        .find(|t| t.id == p.tab)
        .map(|t| t.name.clone().unwrap_or_else(|| t.title.clone()))
        .unwrap_or_default();
    let red = Style::default()
        .fg(Color::LightRed)
        .add_modifier(Modifier::BOLD);
    let gray = Style::default().fg(Color::Indexed(245));
    let max = box_inner(area);
    // 見出しは削除の確認だけ
    let mut lines = if p.confirm_close {
        vec![
            Line::styled(fit(&format!("Delete {title}?"), max, false), red),
            Line::from(""),
        ]
    } else {
        Vec::new()
    };
    let (mut cursor_x, mut cursor_y) = (1, 0);
    let mut hit_rows = Vec::new();
    for (i, (item, label, value)) in items.iter().enumerate() {
        // 操作 (タブを削除・閉じる) は設定と分けて 1 行空ける
        if *item == SessionItem::Close {
            lines.push(Line::from(""));
        }
        let selected = i == p.sel;
        let editing = selected && p.name.is_some();
        // 選べる値は、選んでいる行だけ ◀ ▶ で挟む (←/→ で変わる)
        let choice = matches!(item, SessionItem::Dest | SessionItem::AutoYes);
        let value = if choice && selected {
            format!("◀ {value} ▶")
        } else {
            value.clone()
        };
        let pad = " ".repeat(SESSION_LABEL.saturating_sub(label.chars().count()));
        let room = max.saturating_sub(2 + SESSION_LABEL);
        let value = fit(&value, room, editing);
        if selected {
            cursor_y = lines.len() as u16;
            if editing {
                cursor_x = Line::from(format!(
                    " {label}{pad}{}",
                    value.split('▏').next().unwrap_or("")
                ))
                .width() as u16;
            }
        }
        hit_rows.push((lines.len() as u16, i));
        let base = match (item, selected) {
            (SessionItem::ConfirmClose, true) => {
                Style::default().bg(Color::LightRed).fg(Color::Black)
            }
            (SessionItem::ConfirmClose, false) => Style::default().fg(Color::LightRed),
            (_, true) => cursor_style(),
            _ => Style::default(),
        };
        // 選んでいない行の値は色で見分ける (AutoYes の on はサイドバーの » と同じ色、無効は灰色)
        let vstyle = match (item, value.as_str()) {
            _ if selected => base.add_modifier(Modifier::BOLD),
            (SessionItem::AutoYes, "on") => {
                base.fg(Color::LightMagenta).add_modifier(Modifier::BOLD)
            }
            (SessionItem::AutoYes | SessionItem::Dest, "off" | "none") => gray,
            (SessionItem::Name, "(none)") => gray,
            _ => base,
        };
        lines.push(Line::from(vec![
            Span::styled(format!(" {label}{pad}"), base),
            Span::styled(format!("{value} "), vstyle),
        ]));
    }
    let hint = match (&p.name, items.get(p.sel).map(|x| &x.0)) {
        (Some(_), _) => "Enter save  F12 cancel  (empty = no name)",
        (None, Some(SessionItem::Dest | SessionItem::AutoYes)) => {
            "←/→ change  ↑↓/jk move  F12 close"
        }
        (None, Some(SessionItem::Name)) => "Enter rename  ↑↓/jk move  F12 close",
        (None, _) if p.confirm_close => "↑↓/jk choose  Enter OK",
        _ => "Enter OK  ↑↓/jk move  F12 close",
    };
    lines.push(Line::from(""));
    if let Some((item, ..)) = items.get(p.sel) {
        lines.push(Line::styled(fit(session_help(item), max, false), gray));
    }
    lines.push(Line::styled(
        fit(p.notice.as_deref().unwrap_or(hint), max, false),
        Style::default().fg(Color::LightGreen),
    ));
    let r = draw_box(
        f,
        area,
        &fit(&format!(" Settings for {title} "), max, false),
        lines,
    );
    let mut hits = st.hits.borrow_mut();
    for (line, i) in hit_rows {
        hits.push((
            Rect::new(
                r.x + 1,
                r.y + 1 + PAD_Y + line,
                r.width.saturating_sub(2),
                1,
            ),
            Hit::TabRow(i),
        ));
    }
    (r.x + 1 + PAD_X + cursor_x, r.y + 1 + PAD_Y + cursor_y)
}

pub(super) fn open_session(st: &mut State, idx: usize) {
    let Some(t) = st.tabs.get(idx) else { return };
    st.session = Some(SessionPop {
        tab: t.id,
        sel: 0,
        name: None,
        notice: None,
        confirm_close: false,
    });
    st.prefix = false;
}

/// サイドバーに出すモデルとエフォート (「opus-5-5 med」)。claude のモデルは頭の claude- を外し、エフォートは頭の 3 文字 (high は hi)
pub(super) fn model_effort(t: &Tab) -> String {
    let model = t
        .model
        .as_deref()
        .map(|m| m.strip_prefix("claude-").unwrap_or(m));
    // high の頭 3 文字 (hig) は読みにくいので hi
    let effort: Option<String> = t.effort.as_deref().map(|e| match e {
        "high" => "hi".into(),
        e => e.chars().take(3).collect(),
    });
    [model, effort.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn open_menu(st: &mut State) {
    st.hooks = hooks::status();
    st.menu = Some(Menu {
        update: st.update.clone(),
        ..Menu::new(0)
    });
    st.prefix = false;
}

pub(super) fn session_input(s: &Shared, rest: &[u8]) -> usize {
    let starts = |a: &[u8], b: &[u8]| rest.starts_with(a) || rest.starts_with(b);
    let (up, down) = (starts(b"\x1b[A", b"\x1bOA"), starts(b"\x1b[B", b"\x1bOB"));
    let (left, right) = (starts(b"\x1b[D", b"\x1bOD"), starts(b"\x1b[C", b"\x1bOC"));
    let mut st = lock(s);
    let Some(mut p) = st.session.take() else {
        return 0;
    };
    let Some(idx) = st.tabs.iter().position(|t| t.id == p.tab) else {
        mark(s, &mut st);
        return 0; // タブが消えたら閉じて、入力はそのまま流す
    };
    if let Some(mut e) = p.name.take() {
        let (used, enter) = e.key(rest);
        if enter {
            let v = e.buf.trim().to_string();
            let r = if v.is_empty() {
                Ok(())
            } else {
                st.check_name(&v, Some(p.tab))
            };
            match r {
                Ok(()) => {
                    st.tabs[idx].name = (!v.is_empty()).then_some(v);
                    log_event(
                        &st.sock,
                        "ui",
                        &json!({"tab": p.tab, "name": st.tabs[idx].name}),
                    );
                    p.notice = Some("saved".into());
                }
                Err(err) => {
                    p.notice = Some(err);
                    p.name = Some(e);
                }
            }
        } else {
            p.name = Some(e);
        }
        st.session = Some(p);
        mark(s, &mut st);
        return used;
    }
    p.notice = None;
    let items = session_items(&st, &p);
    let used = if rest[0] == 0x1b { esc_len(rest) } else { 1 };
    let last = items.len().saturating_sub(1);
    let mut open = true;
    match (rest[0], items.get(p.sel).map(|x| x.0.clone())) {
        _ if up => p.sel = p.sel.saturating_sub(1),
        _ if down => p.sel = (p.sel + 1).min(last),
        (b'k', _) => p.sel = p.sel.saturating_sub(1),
        (b'j', _) => p.sel = (p.sel + 1).min(last),
        // 値は ←/→ で変える。Enter は入力 (タブ名) と操作 (削除・閉じる) だけ
        (_, Some(SessionItem::Dest)) if left || right => {
            let cur = st.tabs[idx].owner.clone();
            let choices = dest_choices(&st, cur.as_deref());
            let at = choices.iter().position(|c| *c == cur).unwrap_or(0) as i64;
            let next = (at + if left { -1 } else { 1 }).rem_euclid(choices.len() as i64) as usize;
            st.tabs[idx].owner = choices[next].clone();
            log_event(
                &st.sock,
                "ui",
                &json!({"tab": p.tab, "owner": st.tabs[idx].owner}),
            );
        }
        (b'\r', Some(SessionItem::Name)) => {
            p.name = Some(LineEdit::new(st.tabs[idx].name.clone().unwrap_or_default()))
        }
        (_, Some(SessionItem::AutoYes)) if left || right => {
            st.tabs[idx].auto_yes = !st.tabs[idx].auto_yes;
            log_event(
                &st.sock,
                "ui",
                &json!({"tab": p.tab, "auto_yes": st.tabs[idx].auto_yes}),
            );
        }
        // 既定は「削除しない」。Enter を続けて押しても消さない
        (b'\r', Some(SessionItem::Close)) => {
            p.confirm_close = true;
            p.sel = 0;
        }
        (b'\r', Some(SessionItem::KeepOpen)) => {
            p.confirm_close = false;
            p.sel = session_items(&st, &p)
                .iter()
                .position(|x| x.0 == SessionItem::Close)
                .unwrap_or(0);
        }
        (b'\r', Some(SessionItem::ConfirmClose)) => {
            log_event(&st.sock, "ui", &json!({"tab": p.tab, "close": true}));
            let _ = st.tabs[idx].child.kill();
            open = false;
        }
        (b'\r', Some(SessionItem::Done)) => open = false,
        _ => {}
    }
    let n = session_items(&st, &p).len();
    p.sel = p.sel.min(n.saturating_sub(1));
    if open {
        st.session = Some(p);
    }
    mark(s, &mut st);
    used
}

/// 矢印などのエスケープ列は丸ごと 1 つとして数える。
pub(super) fn esc_len(rest: &[u8]) -> usize {
    if rest.get(1) == Some(&b'[') || rest.get(1) == Some(&b'O') {
        rest.iter()
            .skip(2)
            .position(|c| c.is_ascii_alphabetic() || *c == b'~')
            .map_or(rest.len(), |p| p + 3)
    } else {
        1
    }
}

pub(super) fn draw_menu(f: &mut Frame, area: Rect, m: &Menu, st: &State) -> (u16, u16) {
    use ratatui::text::{Line, Span};
    let mut lines = Vec::new();
    let (mut k, mut cursor_x, mut cursor_y) = (0, 1, 0);
    let mut selected = None;
    // マウスで押せる行: (行の位置, 選べる行の位置, 通知先の行ならボタンの始まりの列)
    let mut hit_rows: Vec<(u16, usize, Option<u16>)> = Vec::new();
    let max = box_inner(area).saturating_sub(2);
    let dest_w = max;
    // 後ろのボタンの幅 (" Edit " 6、" Test " 6、" Delete " 8、間 1 ずつ。DEST_BUTTONS)
    const BUTTONS: usize = 23;
    for (row, text) in menu_lines(m, st) {
        if let Row::Head(_) = row {
            // 見出しの前は 1 行空ける
            lines.push(Line::from(""));
            lines.push(Line::styled(
                format!(" {text} "),
                Style::default().add_modifier(Modifier::BOLD),
            ));
            continue;
        }
        if row == Row::Close {
            lines.push(Line::from(""));
        }
        let is_sel = k == m.sel;
        let editing = is_sel && m.edit.is_some();
        // 通知先の行は後ろに「編集」「削除」(確認中は「削除しない」「削除する」) の幅を取り、選んでも箱の幅を変えない
        let dest = matches!(row, Row::Dest(..)) && !editing;
        let dest_edit = matches!(row, Row::Dest(..)) && editing;
        let text = fit(
            &text,
            if dest {
                dest_w.saturating_sub(BUTTONS + 1)
            } else if dest_edit {
                dest_w.saturating_sub(1)
            } else {
                max
            },
            editing,
        );
        let color = match &row {
            Row::Hook(i) => match st.hooks.get(*i).map(|h| h.1) {
                Some(hooks::Status::Current | hooks::Status::Plugin) => Color::LightGreen,
                Some(hooks::Status::Blocked { .. }) => Color::LightRed,
                Some(hooks::Status::NoAgent) => Color::DarkGray,
                _ => Color::Yellow,
            },
            _ => Color::Reset,
        };
        let style = if is_sel {
            cursor_style()
        } else {
            Style::default().fg(color)
        };
        if is_sel {
            cursor_y = lines.len() as u16;
            selected = Some(row.clone());
            if editing {
                cursor_x =
                    Line::from(format!(" {}", text.split('▏').next().unwrap_or(""))).width() as u16;
            }
        }
        if dest {
            let w = Line::from(format!(" {text}")).width();
            let pad = " ".repeat(dest_w.saturating_sub(BUTTONS).saturating_sub(w) + 1);
            hit_rows.push((lines.len() as u16, k, Some((w + pad.len()) as u16)));
            let labels = if m.confirm {
                [" Keep ", "      ", " Delete "]
            } else {
                [" Edit ", " Test ", " Delete "]
            };
            let on = |act: u8| match (is_sel && m.act == act, act) {
                (true, DEST_DELETE) => Style::default().bg(Color::LightRed).fg(Color::Black),
                (true, _) => cursor_style(),
                _ => Style::default(),
            };
            let label_style = if is_sel {
                Style::default().add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            let mut spans = vec![
                Span::styled(format!(" {text}"), label_style),
                Span::raw(pad),
            ];
            // ボタンは選んだ行にだけ出すが、どの行もボタンの幅を取っておき、選んでも確認に変わっても箱の幅を変えない
            if is_sel {
                for (i, l) in labels.iter().enumerate() {
                    if i > 0 {
                        spans.push(Span::raw(" "));
                    }
                    spans.push(Span::styled(*l, on(i as u8)));
                }
            } else {
                spans.push(Span::raw(" ".repeat(BUTTONS - 1)));
            }
            lines.push(Line::from(spans));
        } else if dest_edit {
            hit_rows.push((lines.len() as u16, k, None));
            // 編集に入っても、選んだ通知先の行 (「編集」「削除」付き) と同じ幅にする
            let w = Line::from(format!(" {text}")).width();
            lines.push(Line::styled(
                format!(" {text}{}", " ".repeat(dest_w.saturating_sub(w))),
                style,
            ));
        } else {
            hit_rows.push((lines.len() as u16, k, None));
            lines.push(Line::styled(format!(" {text} "), style));
        }
        k += 1;
    }
    let hint = match (&selected, &m.edit) {
        (
            _,
            Some(DestEdit {
                target: None,
                name: None,
                ..
            }),
        ) => "Enter next (URL)  F12 cancel",
        (_, Some(_)) => "Enter OK  F12 cancel",
        (Some(Row::Hook(i)), _) => st.hooks.get(*i).map_or("↑↓/jk select", |h| hook_verb(h.1)),
        (Some(Row::Sidebar), _) => "↑↓/jk select  ←/→ width  F12 close",
        (Some(Row::TabOrder), _) => "↑↓/jk select  ←/→ Name / Execution  F12 close",
        (Some(Row::PreviewWidth), _) => "↑↓/jk select  ←/→ width  Enter auto  F12 close",
        (Some(Row::Sound), _) => "↑↓/jk select  ←/→ sound  F12 close",
        (
            Some(
                Row::Popup
                | Row::Quiet
                | Row::Usage
                | Row::Links
                | Row::Completion
                | Row::Preview
                | Row::InputLog
                | Row::AutoUpdateCheck,
            ),
            _,
        ) => "↑↓/jk select  ←/→ on / off  F12 close",
        (Some(Row::Dest(..)), _) if m.confirm => "←/→ Keep / Delete  Enter OK",
        (Some(Row::Dest(..)), _) => "↑↓/jk select  ←/→ Edit / Test / Delete  Enter OK",
        (Some(Row::AddDest), _) => "↑↓/jk select  Enter add  F12 close",
        (Some(Row::TestAlert), _) => "↑↓/jk select  Enter send test  F12 close",
        _ => "↑↓/jk select  Enter OK  F12 close",
    };
    // 画面に入り切らないときも、選んだ行と下の案内は出す (外側の余白・枠・内側の余白を引く)。
    let room = area.height.saturating_sub(4 + 2 * PAD_Y + 1);
    // 見えていない行も幅の計算に使い、選んだ行で箱の幅が動かないようにする。
    let menu_width = lines.iter().map(Line::width).max().unwrap_or(0);
    let report = m.report.len().min((room / 2).saturating_sub(1) as usize);
    let menu_room = room - if report == 0 { 0 } else { report as u16 + 1 };
    let first = cursor_y.saturating_sub(menu_room.saturating_sub(1));
    if first > 0 {
        lines.drain(..first as usize);
        cursor_y -= first;
    }
    lines.truncate(menu_room as usize);
    if report > 0 {
        lines.push(Line::from(""));
        lines.extend(m.report.iter().take(report).map(|l| {
            Line::from(format!(
                " {}",
                fit(l, box_inner(area).saturating_sub(1), false)
            ))
        }));
    }
    if lines.len() < room as usize {
        lines.push(Line::from(""));
    }
    let mut hint = Line::styled(
        fit(m.notice.as_deref().unwrap_or(hint), box_inner(area), false),
        Style::default().fg(Color::LightGreen),
    );
    hint.spans.push(Span::raw(
        " ".repeat(menu_width.saturating_sub(hint.width())),
    ));
    lines.push(hint);
    let r = draw_box(f, area, " Config ", lines);
    let (x0, y0, w) = (r.x + 1, r.y + 1 + PAD_Y, r.width.saturating_sub(2));
    let mut hits = st.hits.borrow_mut();
    for (line, k, buttons) in hit_rows {
        if line < first || line - first >= menu_room {
            continue;
        }
        let line = line - first;
        // ボタンは行より先に当てる。確認中は真ん中 (Test) の位置にボタンが無い
        if let Some(bx) = buttons {
            let bx = x0 + PAD_X + bx;
            for (act, (off, w)) in DEST_BUTTONS.into_iter().enumerate() {
                if !(m.confirm && act as u8 == DEST_TEST) {
                    hits.push((
                        Rect::new(bx + off, y0 + line, w, 1),
                        Hit::MenuButton(k, act as u8),
                    ));
                }
            }
        }
        hits.push((Rect::new(x0, y0 + line, w, 1), Hit::MenuRow(k)));
    }
    (r.x + 1 + PAD_X + cursor_x, r.y + 1 + PAD_Y + cursor_y)
}

pub(super) fn menu_input(s: &Shared, rest: &[u8]) -> usize {
    let starts = |a: &[u8], b: &[u8]| rest.starts_with(a) || rest.starts_with(b);
    let (up, down) = (starts(b"\x1b[A", b"\x1bOA"), starts(b"\x1b[B", b"\x1bOB"));
    let (left, right) = (starts(b"\x1b[D", b"\x1bOD"), starts(b"\x1b[C", b"\x1bOC"));
    let mut st = lock(s);
    let Some(mut m) = st.menu.take() else {
        return 0;
    };
    if let Some(mut e) = m.edit.take() {
        let (used, enter) = e.line.key(rest);
        if !enter {
            m.edit = Some(e);
        } else {
            let v = e.line.buf.trim().to_string();
            match (&e.target, &e.name) {
                // 名前を決めたら続けて URL を入力する
                (None, None) => match validate_name(&v, std::iter::empty()) {
                    Ok(()) => {
                        e.name = Some(v);
                        e.line = LineEdit::new("https://");
                        m.notice = None;
                        m.edit = Some(e);
                    }
                    Err(err) => {
                        m.notice = Some(err);
                        m.edit = Some(e);
                    }
                },
                // 編集は同じ位置で URL だけ差し替え、ヘッダーは残す
                (target, name) => {
                    let r = match (target, name) {
                        (Some((_, old)), _) if *old == v => Ok(()),
                        (Some((n, old)), _) => match parse_webhook(&json!(v)) {
                            Ok(_) => {
                                let mut list = webhook_list(&st, Some(n));
                                list.iter_mut()
                                    .filter(|h| h["url"] == old.as_str())
                                    .for_each(|h| h["url"] = json!(v));
                                store_webhooks(&mut st, Some(n), list)
                            }
                            Err(err) => Err(err),
                        },
                        (None, Some(n)) => {
                            drop(st);
                            let r = api(s, &json!({"cmd": "add_webhook", "owner": n, "url": v}))
                                .map(|_| ());
                            st = lock(s);
                            r
                        }
                        (None, None) => Ok(()),
                    };
                    match r {
                        Ok(()) => m.notice = Some("saved".into()),
                        Err(err) => {
                            m.notice = Some(err_message(&err));
                            m.edit = Some(e);
                        }
                    }
                }
            }
        }
        st.menu = Some(m);
        mark(s, &mut st);
        return used;
    }
    let used = if rest[0] == 0x1b { esc_len(rest) } else { 1 };
    let mut open = true;
    if up || down || matches!(rest[0], b'j' | b'k') {
        m.act = DEST_EDIT;
        m.confirm = false;
    }
    m.notice = None;
    m.report.clear();
    let choices = menu_choices(&st);
    let last = choices.len().saturating_sub(1);
    m.sel = m.sel.min(last);
    let row = choices[m.sel].clone();
    let (lr, dir) = (
        left || right || matches!(rest[0], b'h' | b'l'),
        if left || rest[0] == b'h' { -1 } else { 1 },
    );
    match (rest[0], &row) {
        _ if up => m.sel = m.sel.saturating_sub(1),
        _ if down => m.sel = (m.sel + 1).min(last),
        (b'k', _) => m.sel = m.sel.saturating_sub(1),
        (b'j', _) => m.sel = (m.sel + 1).min(last),
        (_, Row::Sidebar) if lr => {
            let w = st.sidebar as i32 + 2 * dir;
            set_sidebar(s, &mut st, w);
        }
        (_, Row::TabOrder) if lr => st.toggle_tab_order(),
        (_, Row::PreviewWidth) if lr => {
            let w = st.preview_wanted() as i32 + 2 * dir;
            set_preview_width(s, &mut st, Some(w), true);
        }
        (b'\r', Row::PreviewWidth) => set_preview_width(s, &mut st, None, true),
        // 値は ←/→ で変える (Enter は入力と操作だけ)。通知音は なし → mac の音 … と選び、選んだ音を鳴らす
        (_, Row::Sound) if lr => {
            let list: Vec<Option<String>> = std::iter::once(None)
                .chain(sounds().into_iter().map(Some))
                .collect();
            let at = list.iter().position(|x| *x == st.alerts.sound).unwrap_or(0) as i64;
            let next = list[(at + dir as i64).rem_euclid(list.len() as i64) as usize].clone();
            if let Some(n) = &next {
                play_sound(n);
            }
            st.alerts.sound = next;
            let sock = st.sock.clone();
            save_alerts(&sock, &st.alerts);
        }
        (_, Row::InputLog) if lr => {
            st.alerts.input_log = !st.alerts.input_log;
            for tab in &mut st.tabs {
                tab.line.discard_text();
            }
            save_alerts(&st.sock, &st.alerts);
        }
        (_, Row::AutoUpdateCheck) if lr => {
            st.alerts.auto_update_check = !st.alerts.auto_update_check;
            st.next_update_check = st.alerts.auto_update_check.then(Instant::now);
            save_alerts(&st.sock, &st.alerts);
            s.2.notify_all();
        }
        (_, Row::Popup | Row::Quiet | Row::Usage | Row::Links | Row::Completion | Row::Preview)
            if lr =>
        {
            let a = &mut st.alerts;
            let flag = match row {
                Row::Popup => &mut a.notify,
                Row::Quiet => &mut a.quiet_hooked,
                Row::Links => &mut a.links,
                Row::Completion => &mut a.completion,
                Row::Preview => &mut a.preview,
                _ => &mut a.usage,
            };
            *flag = !*flag;
            if !a.usage {
                st.usage = [None; 5];
            }
            let sock = st.sock.clone();
            save_alerts(&sock, &st.alerts);
        }
        (b'\r', Row::Hook(i)) => {
            if let Some(&(agent, status)) = st.hooks.get(*i) {
                log_event(&st.sock, "ui", &json!({"hook_install": agent}));
                m.notice = Some(match status {
                    hooks::Status::NoAgent => format!(
                        "{agent} is not installed (no {})",
                        hooks::agent_dir(agent).display()
                    ),
                    // claude は既定の方法 (プラグイン。だめなら settings.json) で入れる。CLI を呼ぶので別のスレッドで
                    _ if agent == "claude" => {
                        hook_job(s, "claude", "default");
                        "installing…".into()
                    }
                    _ => match hooks::install(agent) {
                        Ok(()) => format!(
                            "hooks v{} installed. Restart {agent}",
                            hooks::version(agent)
                        ),
                        Err(e) => format!("failed: {e}"),
                    },
                });
                st.hooks = hooks::status();
            }
        }
        // claude のフックをプラグインとして入れる (組織の設定で settings.json のフックが止められているとき)
        (b'p', Row::Hook(i)) => {
            if let Some(&("claude", status)) = st.hooks.get(*i)
                && !matches!(
                    status,
                    hooks::Status::NoAgent
                        | hooks::Status::Blocked {
                            plugin_helps: false
                        }
                )
            {
                log_event(&st.sock, "ui", &json!({"hook_plugin": "claude"}));
                hook_job(s, "claude", "plugin");
                m.notice = Some("installing…".into());
            }
        }
        // claude のフックを settings.json で入れることを選ぶ (プラグインは外す)
        (b's', Row::Hook(i)) => {
            if let Some(&("claude", status)) = st.hooks.get(*i)
                && status != hooks::Status::NoAgent
            {
                log_event(&st.sock, "ui", &json!({"hook_settings": "claude"}));
                hook_job(s, "claude", "settings");
                m.notice = Some("installing…".into());
            }
        }
        // 外すのは x (Enter は入れ直しだけ。更新後に Enter を押して外してしまわないように)
        (b'x', Row::Hook(i)) => {
            if let Some(&(agent, status)) = st.hooks.get(*i)
                && matches!(
                    status,
                    hooks::Status::Current
                        | hooks::Status::Outdated(_)
                        | hooks::Status::Blocked { .. }
                        | hooks::Status::Plugin
                )
            {
                log_event(&st.sock, "ui", &json!({"hook_remove": agent}));
                hook_job(s, agent, "remove");
                m.notice = Some("removing…".into());
            }
        }
        (b'\r', Row::Update) if m.update.is_some() => {
            log_event(&st.sock, "ui", &json!({"update": m.update}));
            // 進み具合と失敗が見えるよう、更新は新しいタブで走らせる
            drop(st);
            let _ = new_tab(s, None, Some(&upgrade_cmd()), None, true, None, false);
            return 1;
        }
        (b'\r', Row::Update) => {
            m.notice = Some("checking…".into());
            let s2 = s.clone();
            std::thread::spawn(move || {
                let r = check_update();
                let mut st = lock(&s2);
                if let Ok(v) = &r {
                    st.update.clone_from(v);
                }
                if let Some(m) = st.menu.as_mut() {
                    m.notice = Some(match &r {
                        Ok(Some(v)) => format!("v{v} available. Enter again to install"),
                        Ok(None) => format!("up to date (v{})", env!("CARGO_PKG_VERSION")),
                        Err(e) => format!("check failed: {e}"),
                    });
                    m.update = r.ok().flatten();
                    mark(&s2, &mut st);
                }
            });
        }
        // 通知先の行は ←/→ で Edit / Test / Delete を選ぶ (確認中は Keep か Delete)
        (_, Row::Dest(..)) if left || right => {
            let acts: &[u8] = if m.confirm {
                &[DEST_EDIT, DEST_DELETE]
            } else {
                &[DEST_EDIT, DEST_TEST, DEST_DELETE]
            };
            let at = acts.iter().position(|a| *a == m.act).unwrap_or(0);
            m.act = acts[if right {
                (at + 1).min(acts.len() - 1)
            } else {
                at.saturating_sub(1)
            }];
        }
        (b'\r', Row::Dest(name, url)) if !m.confirm && m.act == DEST_TEST => {
            log_event(&st.sock, "ui", &json!({"test": "webhook", "owner": name}));
            m.notice = Some("sending…".into());
            let (s2, name, url) = (s.clone(), name.clone(), url.clone());
            std::thread::spawn(move || {
                let report = test_one_webhook(&s2, &name, &url);
                show_report(&s2, report);
            });
        }
        (b'\r', Row::Dest(name, url)) => match (m.confirm, m.act == DEST_DELETE) {
            (true, del) => {
                if del {
                    drop(st);
                    let r = api(
                        s,
                        &json!({"cmd": "remove_webhook", "owner": name, "url": url}),
                    );
                    st = lock(s);
                    m.notice = Some(match r {
                        Ok(_) => "deleted".into(),
                        Err(e) => err_message(&e),
                    });
                }
                m.confirm = false;
                m.act = DEST_EDIT;
            }
            // 削除はいきなりせず確認を挟む (既定は「削除しない」)
            (false, true) => {
                m.confirm = true;
                m.act = DEST_EDIT;
            }
            (false, false) => {
                m.edit = Some(DestEdit {
                    target: Some((name.clone(), url.clone())),
                    name: Some(name.clone()),
                    line: LineEdit::new(url.clone()),
                })
            }
        },
        // 時間がかかるので別のスレッドで行う
        (b'\r', Row::TestAlert) => {
            log_event(&st.sock, "ui", &json!({"test": "alerts"}));
            m.notice = Some("sending…".into());
            let (s2, alerts) = (s.clone(), st.alerts.clone());
            // 押すと、表示中のタブと端末アプリへ戻る
            let click = format!(
                "{}|{}",
                st.tabs
                    .get(st.active)
                    .map(|t| t.uid.clone())
                    .unwrap_or_default(),
                st.focus_app.as_deref().unwrap_or("")
            );
            std::thread::spawn(move || {
                let report = test_alerts(&alerts, &click);
                show_report(&s2, report);
            });
        }
        (b'\r', Row::AddDest) => {
            m.edit = Some(DestEdit {
                target: None,
                name: None,
                line: LineEdit::new(""),
            })
        }
        (b'\r', Row::Close) => open = false,
        _ => {}
    }
    if open {
        st.menu = Some(m);
    }
    mark(s, &mut st);
    used
}

fn show_report(s: &Shared, report: Vec<String>) {
    let mut st = lock(s);
    if let Some(m) = st.menu.as_mut() {
        m.notice = None;
        m.report = report;
        mark(s, &mut st);
    }
}

/// claude の CLI を呼ぶので、ロックを持たずに別のスレッドで行う
fn hook_job(s: &Shared, agent: &'static str, what: &'static str) {
    let s2 = s.clone();
    std::thread::spawn(move || {
        // claude plugin を並べて走らせない (Enter の連打など)
        static JOB: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _job = JOB.lock().unwrap_or_else(|e| e.into_inner());
        let r = match what {
            "plugin" => hooks::choose_settings(false)
                .and_then(|_| hooks::install_plugin())
                .map(|_| "installed as plugin. Running claude tabs report again after a restart (or /reload-plugins)".to_string()),
            "default" => hooks::install_claude(),
            // settings.json に入れてからプラグインを外す (どちらも無い状態にしない)
            "settings" => hooks::choose_settings(true)
                .and_then(|_| hooks::install("claude"))
                .and_then(|_| hooks::uninstall_plugin())
                .map(|_| "installed in settings.json and removed the plugin. Restart claude".to_string()),
            _ => {
                let plugin = if agent == "claude" { hooks::uninstall_plugin().map(|_| ()) } else { Ok(()) };
                // プラグインを外せなくても settings.json の分は外す
                let settings = hooks::uninstall_agent(agent);
                plugin.and(settings).map(|_| format!("removed. Restart {agent} to apply"))
            }
        };
        let mut st = lock(&s2);
        st.hooks = hooks::status();
        if let Some(m) = st.menu.as_mut() {
            m.notice = Some(r.unwrap_or_else(|e| format!("failed: {e}")));
        }
        mark(&s2, &mut st);
    });
}

/// フックが未導入でもアイコンを出せるよう、前面プロセス群の実行ファイル名から判定する。
pub(super) fn cached_fg_agent(t: &Tab) -> Option<&'static str> {
    let (agent, at) = t.fg.get();
    if at.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
        return agent;
    }
    let agent = fg_agent(fg_pid(t));
    if agent != t.fg.get().0 {
        t.fg_since.set(agent.map(|_| std::time::Instant::now()));
    }
    t.fg.set((agent, Some(std::time::Instant::now())));
    agent
}

/// パスの一部 (ユーザー名やフォルダ名の claude-xxx など) ではなく、フォルダ名かファイル名の先頭で見る
/// (native の claude の実体は …/claude/versions/2.x.y、codex は …/codex-aarch64-apple-darwin のことがある)
#[cfg(unix)]
fn agent_of_path(path: &str) -> Option<&'static str> {
    let parts: Vec<&str> = path.split('/').collect();
    let file = parts.last().copied().unwrap_or("");
    AGENTS
        .into_iter()
        .find(|a| file.starts_with(a) || parts.iter().any(|p| p == a))
}

/// Linux は /proc でプロセスグループの中のプロセスを探す。node で動くもの (npm で入れた copilot など) は、
/// 実行ファイルが node なので、引数のスクリプトのパスでも見る
#[cfg(target_os = "linux")]
pub(super) fn fg_agent(pgrp: Option<libc::pid_t>) -> Option<&'static str> {
    let pgrp = pgrp?;
    std::fs::read_dir("/proc").ok()?.flatten().find_map(|e| {
        let pid = e.file_name().to_str()?.parse::<u32>().ok()?;
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // 「pid (名前) 状態 ppid pgrp …」。名前に空白や括弧が入りうるので最後の ) の後ろから数える
        let rest = &stat[stat.rfind(')')? + 2..];
        if rest.split(' ').nth(2)?.parse::<libc::pid_t>().ok()? != pgrp {
            return None;
        }
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
        let exe = exe.to_str()?;
        agent_of_path(exe).or_else(|| {
            let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
            let args: Vec<&str> = cmd
                .split(|b| *b == 0)
                .filter_map(|a| std::str::from_utf8(a).ok())
                .collect();
            agent_of_script(exe, &args)
        })
    })
}

/// node などで動くエージェント (npm で入れたもの)。実行ファイルが node / bun / deno のときだけ、
/// 動かしているスクリプト (最初の - で始まらない引数) を見る。そのファイル名の頭か、エージェントのパッケージのフォルダで決める
/// (git clone …/openai/codex や vim …/claude/x.md を取り違えない)
#[cfg(target_os = "linux")]
pub(super) fn agent_of_script(exe: &str, args: &[&str]) -> Option<&'static str> {
    let runner = exe.rsplit('/').next().unwrap_or("");
    if !["node", "bun", "deno"]
        .iter()
        .any(|r| runner.starts_with(r))
    {
        return None;
    }
    let script = args.iter().skip(1).find(|a| !a.starts_with('-'))?;
    const PACKAGES: [(&str, &str); 3] = [
        ("/@anthropic-ai/claude-code/", "claude"),
        ("/@openai/codex/", "codex"),
        ("/@github/copilot/", "copilot"),
    ];
    if let Some((_, a)) = PACKAGES.iter().find(|(p, _)| script.contains(p)) {
        return Some(a);
    }
    let file = script.rsplit('/').next().unwrap_or("");
    AGENTS.into_iter().find(|a| file.starts_with(a))
}

/// 前面のプロセス群。Windows には無いので、シェルの子孫で最初に見つかったエージェントのプロセスで代える
#[cfg(unix)]
pub(super) fn fg_pid(t: &Tab) -> Option<crate::sys::Pid> {
    t.master.process_group_leader()
}

#[cfg(windows)]
pub(super) fn fg_pid(t: &Tab) -> Option<crate::sys::Pid> {
    let root = t.child.process_id()?;
    let procs = crate::sys::processes();
    let mut seen = vec![root];
    let mut i = 0;
    while i < seen.len() {
        let parent = seen[i];
        for (pid, ppid, exe) in &procs {
            if *ppid == parent && !seen.contains(pid) {
                if agent_of_exe(exe).is_some() {
                    return Some(*pid as crate::sys::Pid);
                }
                seen.push(*pid);
            }
        }
        i += 1;
    }
    None
}

/// claude.exe・codex.exe・copilot.exe。npm で入れたもの (node.exe) は見分けない
// ponytail: node で動くエージェントは見分けない。要るならコマンドラインを読む
#[cfg(windows)]
fn agent_of_exe(exe: &str) -> Option<&'static str> {
    let stem = exe.to_ascii_lowercase();
    let stem = stem.strip_suffix(".exe").unwrap_or(&stem).to_string();
    AGENTS.into_iter().find(|a| stem.starts_with(a))
}

#[cfg(windows)]
pub(super) fn fg_agent(pid: Option<crate::sys::Pid>) -> Option<&'static str> {
    let pid = pid? as u32;
    crate::sys::processes()
        .into_iter()
        .find(|(p, _, _)| *p == pid)
        .and_then(|(_, _, exe)| agent_of_exe(&exe))
}

#[cfg(target_os = "macos")]
pub(super) fn fg_agent(pgrp: Option<libc::pid_t>) -> Option<&'static str> {
    let pgrp = pgrp?;
    let mut pids = [0 as libc::pid_t; 64];
    let n = unsafe {
        libc::proc_listpgrppids(
            pgrp,
            pids.as_mut_ptr().cast(),
            std::mem::size_of_val(&pids) as i32,
        )
    };
    pids[..(n.max(0) as usize).min(64)].iter().find_map(|&pid| {
        let mut path = [0u8; 4096];
        let len = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
        let path = std::str::from_utf8(&path[..len.max(0) as usize]).ok()?;
        agent_of_path(path)
    })
}

/// グループの見出しの行。「▾ 名前」、閉じていれば「▸ 名前 (数)」と、右端に中のタブの Unread と手が必要な印
pub(super) fn draw_header(
    buf: &mut Buffer,
    area: Rect,
    st: &State,
    g: usize,
    labels: &[String],
    base: Style,
) {
    let groups = st.groups();
    let Some((key, range)) = groups.get(g) else {
        return;
    };
    let w = area.width.saturating_sub(1); // 右端の列はサイドバーの枠線
    buf.set_style(Rect::new(area.x, area.y, w, 1), base);
    let closed = st.collapsed.contains(key);
    let label = labels.get(g).map(String::as_str).unwrap_or("?");
    let text = if closed {
        format!("▸ {label} ({})", range.len())
    } else {
        format!("▾ {label}")
    };
    let style = base.fg(Color::Indexed(250)).add_modifier(Modifier::BOLD);
    if !closed {
        buf.set_stringn(
            area.x + 1,
            area.y,
            text,
            w.saturating_sub(1) as usize,
            style,
        );
        return;
    }
    let tabs = &st.tabs[range.clone()];
    let mut marks: Vec<(&str, Color)> = Vec::new();
    if tabs.iter().any(|t| t.unread && t.state == Some("done")) {
        marks.push(("●", Color::LightGreen));
    }
    // 手が必要な印は 1 つだけ。確認待ち・ログイン切れ・フックが届かない の順
    let need = ["waiting", "auth_required"]
        .into_iter()
        .find(|s| tabs.iter().any(|t| t.state == Some(*s)))
        .map(|s| {
            let (g, c, _) = state_glyph(Some(s));
            (g, c)
        })
        .or_else(|| {
            tabs.iter()
                .any(|t| t.state.is_none() && silent(t).is_some())
                .then_some(("!", Color::Yellow))
        });
    marks.extend(need);
    let mark_w = (marks.len() * 2) as u16;
    buf.set_stringn(
        area.x + 1,
        area.y,
        text,
        w.saturating_sub(2 + mark_w) as usize,
        style,
    );
    let mut x = w.saturating_sub(mark_w);
    for (m, c) in marks {
        if x > area.x + 1 {
            buf.set_string(x, area.y, m, base.fg(c).add_modifier(Modifier::BOLD));
        }
        x += 2;
    }
}

pub(super) fn draw_term(
    buf: &mut Buffer,
    area: Rect,
    term: &Term<Listener>,
    links: bool,
    hover: Option<(u16, u16)>,
    flash: Option<&str>,
    cwd: Option<&str>,
) -> (Option<(u16, u16)>, Option<std::rc::Rc<str>>) {
    let c = term.renderable_content();
    let off = c.display_offset as i32;
    let sel = c.selection;
    let (w, h) = (area.width as usize, area.height as usize);
    let cells: Vec<_> = c
        .display_iter
        .filter_map(|ind| {
            let row = ind.point.line.0 + off;
            let col = ind.point.column.0;
            (row >= 0 && (row as usize) < h && col < w).then_some((row as usize, col, ind))
        })
        .collect();
    let link = if links {
        link_map(term, w, h, cwd)
    } else {
        Vec::new()
    };
    let hovered = hover
        .and_then(|(x, y)| link.get(y as usize * w + x as usize))
        .and_then(|l| l.clone());
    for (row, col, ind) in cells {
        let cell = &ind.cell;
        let out = &mut buf[(area.x + col as u16, area.y + row as u16)];
        // 列幅は alacritty の決めたものを使わせる。✔ + VS16 などを ratatui は 2 列と数え、ずれると差分の計算が画面の外を読んで落ちる
        let width = if cell.flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };
        out.set_diff_option(CellDiffOption::ForcedWidth(
            std::num::NonZeroU16::new(width).unwrap(),
        ));
        // 全角の右半分も同じ背景で埋める。既定の色のままだと、全角を消したフレームで差分に出ず、
        // 外側の端末に右半分の背景 (claude の削除行の赤など) が残る
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            out.set_symbol(" ");
            out.set_style(Style::default().bg(map_color(cell.bg)));
            continue;
        }
        let mut sym = String::from(if cell.c == '\0' || cell.c == '\t' {
            ' '
        } else {
            cell.c
        });
        if let Some(z) = cell.zerowidth() {
            sym.extend(z);
        }
        out.set_symbol(&sym);
        let mut style = cell_style(cell.fg, cell.bg, cell.flags);
        if sel.is_some_and(|r| r.contains(ind.point)) {
            style = style.add_modifier(Modifier::REVERSED);
        }
        // URL は明るい青、マウスの乗っているものには下線。開いた直後は青と白を反転する
        if let Some(l) = link.get(row * w + col).and_then(|l| l.as_ref()) {
            style = if flash == Some(&**l) {
                style.fg(Color::White).bg(LINK_COLOR)
            } else if map_color(cell.fg) == Color::Indexed(8) && hovered.as_ref() != Some(l) {
                // 薄い灰色の文字 (補完のプレビューなど) は、乗るまでそのまま。青くすると打った字と見分けられない
                style
            } else {
                style.fg(LINK_COLOR)
            };
            if hovered.as_ref() == Some(l) {
                style = style.add_modifier(Modifier::UNDERLINED);
            }
        }
        out.set_style(style);
    }
    if off == 0 && c.mode.contains(TermMode::SHOW_CURSOR) && c.cursor.shape != CursorShape::Hidden {
        let (x, y) = (c.cursor.point.column.0 as u16, c.cursor.point.line.0);
        if y >= 0 && (y as u16) < area.height && x < area.width {
            return (Some((area.x + x, area.y + y as u16)), hovered);
        }
    }
    (None, hovered)
}

pub(super) fn map_color(c: AColor) -> Color {
    match c {
        AColor::Spec(Rgb { r, g, b }) => Color::Rgb(r, g, b),
        AColor::Indexed(i) => Color::Indexed(i),
        AColor::Named(n) => {
            let i = n as usize;
            if i < 16 {
                Color::Indexed(i as u8)
            } else if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&i) {
                Color::Indexed((i - NamedColor::DimBlack as usize) as u8)
            } else {
                Color::Reset
            }
        }
    }
}

pub(super) fn cell_style(fg: AColor, bg: AColor, fl: Flags) -> Style {
    let mut m = Modifier::empty();
    for (f, md) in [
        (Flags::BOLD, Modifier::BOLD),
        (Flags::ITALIC, Modifier::ITALIC),
        (Flags::ALL_UNDERLINES, Modifier::UNDERLINED),
        (Flags::DIM, Modifier::DIM),
        (Flags::INVERSE, Modifier::REVERSED),
        (Flags::HIDDEN, Modifier::HIDDEN),
        (Flags::STRIKEOUT, Modifier::CROSSED_OUT),
    ] {
        if fl.intersects(f) {
            m |= md;
        }
    }
    Style::default()
        .fg(map_color(fg))
        .bg(map_color(bg))
        .add_modifier(m)
}

pub(super) const LINK_COLOR: Color = Color::Rgb(0x6c, 0xb6, 0xff);
pub(super) const LINK_FLASH: Duration = Duration::from_millis(250);
pub(super) const OPEN_HINT: &str = "Open link: Click";
pub(super) const REVEAL_HINT: &str = "Show in Finder: Click";

/// ローカルのファイルのパスもリンクにする (Finder で場所を見せる)。macOS だけ
pub(super) const FILE_LINKS: bool = cfg!(target_os = "macos");

/// リンクに乗ったときに出す開き方
pub(super) fn link_hint(link: &str) -> &'static str {
    if link.starts_with("file://") {
        REVEAL_HINT
    } else {
        OPEN_HINT
    }
}

/// 画面の各セル (行 * w + 列) のリンク。中のアプリが OSC 8 で付けた http(s) のリンクと、文字の URL (折り返した行をつないで探す)。
/// macOS では、あるファイルやフォルダのパス (絶対パス、~/、cwd からの相対パス) も file:// のリンクにする
pub(super) fn link_map(
    term: &Term<Listener>,
    w: usize,
    h: usize,
    cwd: Option<&str>,
) -> Vec<Option<std::rc::Rc<str>>> {
    let c = term.renderable_content();
    let off = c.display_offset as i32;
    let mut link: Vec<Option<std::rc::Rc<str>>> = vec![None; w * h];
    let mut text = vec![' '; w * h];
    let mut wrap = vec![false; h];
    for ind in c.display_iter {
        let row = ind.point.line.0 + off;
        let col = ind.point.column.0;
        if row < 0 || row as usize >= h || col >= w {
            continue;
        }
        let (row, cell) = (row as usize, &ind.cell);
        if let Some(l) = cell.hyperlink().filter(|l| {
            (l.uri().starts_with("https://") || l.uri().starts_with("http://"))
                && !l.uri().chars().any(|c| c.is_control())
        }) {
            let uri = trim_link_uri(l.uri());
            // 後ろの全角の文までリンクにされていたら、その文字はリンクにしない
            if uri.len() == l.uri().len() || cell.c.is_ascii_graphic() {
                link[row * w + col] = Some(uri.into());
            }
        }
        // 全角の後ろ半分は \0 にする (空白にするとパスがそこで切れる)
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            text[row * w + col] = '\0';
        } else {
            text[row * w + col] = cell.c;
        }
        if col == w - 1 && cell.flags.contains(Flags::WRAPLINE) {
            wrap[row] = true;
        }
    }
    let mut start = 0;
    for row in 0..h {
        if wrap[row] && row + 1 < h {
            continue;
        }
        let span = &text[start * w..(row + 1) * w];
        for (a, b) in find_urls(span) {
            let uri: std::rc::Rc<str> = span[a..b].iter().collect::<String>().into();
            for i in a..b {
                link[start * w + i].get_or_insert_with(|| uri.clone());
            }
        }
        if FILE_LINKS {
            for (a, b, path) in find_paths(span, cwd) {
                // URL の中の /… は見ない
                if (a..b).any(|i| link[start * w + i].is_some()) {
                    continue;
                }
                let uri: std::rc::Rc<str> = format!("file://{path}").into();
                for i in a..b {
                    link[start * w + i] = Some(uri.clone());
                }
            }
        }
        start = row + 1;
    }
    link
}

/// URL を既定のブラウザで開く。WSL の中では Windows 側で開く。file:// (macOS のみ作る) は Finder で場所を見せる
pub(super) fn open_url(url: &str) {
    #[cfg(test)]
    {
        OPENED.lock().unwrap().push(url.to_string());
    }
    #[cfg(not(test))]
    {
        let mut cmd = if let Some(path) = url.strip_prefix("file://") {
            if !FILE_LINKS {
                return;
            }
            // ファイルは Finder で場所を見せる。フォルダはそのまま開く (.app などのフォルダは起動せず場所を見せる)
            let p = std::path::Path::new(path);
            let mut c = std::process::Command::new("/usr/bin/open");
            if !p.is_dir() || !safe_to_open(p) {
                c.arg("-R");
            }
            c.arg(path);
            c
        } else if cfg!(target_os = "macos") {
            std::process::Command::new("/usr/bin/open")
        } else if cfg!(windows) || std::env::var_os("WSL_DISTRO_NAME").is_some() {
            let mut c = std::process::Command::new("rundll32.exe");
            c.arg("url.dll,FileProtocolHandler");
            c
        } else {
            std::process::Command::new("xdg-open")
        };
        if !url.starts_with("file://") {
            cmd.arg(url);
        }
        let _ = cmd
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(|mut c| std::thread::spawn(move || c.wait()));
    }
}

#[cfg(test)]
pub(super) static OPENED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// 文字の中の http(s):// の URL の (始まり, 終わり)。URL は ASCII だけとし、日本語や空白で終わる。
/// 終わりの句読点と、対になる ( の無い ) は含めない
pub(super) fn find_urls(text: &[char]) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let scheme = ["https://", "http://"]
            .into_iter()
            .find(|p| rest.len() > p.len() && p.chars().zip(rest).all(|(a, b)| a == *b));
        let Some(p) = scheme else {
            i += 1;
            continue;
        };
        let mut end = i + p.len();
        while end < text.len()
            && text[end].is_ascii_graphic()
            && !matches!(
                text[end],
                '<' | '>' | '"' | '`' | '\'' | '|' | '\\' | '^' | '{' | '}'
            )
        {
            end += 1;
        }
        loop {
            let last = text[end - 1];
            let open = text[i..end].iter().filter(|c| **c == '(').count();
            let close = text[i..end].iter().filter(|c| **c == ')').count();
            if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | ']')
                || (last == ')' && close > open)
            {
                end -= 1;
            } else {
                break;
            }
        }
        if end > i + p.len() {
            v.push((i, end));
        }
        i = end.max(i + 1);
    }
    v
}

/// 文字の中のローカルのファイルのパス (始まり, 終わり, 絶対パス)。/・~/・./・../ で始まるか、/ か . を含む語で、
/// 在るものだけ返す。後ろの :行番号(:列) と句読点はパスに含めない (リンクの範囲には :行番号 も含める)。
/// 日本語の名前も読む。文に続けて書いたもの (「a.rs を」「は/Users/…」) は、英数字と日本語の境目で前後を削って探す。
/// text の \0 は全角文字の後ろ半分の列で、パスの文字としては数えない
pub(super) fn find_paths(text: &[char], cwd: Option<&str>) -> Vec<(usize, usize, String)> {
    let path_char = |c: char| c == '\0' || c.is_alphanumeric() || "/._-~+@%=:#,".contains(c);
    let home = std::env::var("HOME").ok();
    let resolve = |a: usize, b: usize| -> Option<(usize, String)> {
        let mut end = b;
        // 終わりの句読点を落とす
        while end > a && matches!(text[end - 1], '.' | ',' | ':' | '#') {
            end -= 1;
        }
        let token: String = text[a..end].iter().filter(|c| **c != '\0').collect();
        // :行番号 と :行番号:列 はパスに含めない
        let mut file = token.as_str();
        for _ in 0..2 {
            if let Some((head, tail)) = file.rsplit_once(':')
                && !tail.is_empty()
                && tail.chars().all(|c| c.is_ascii_digit())
            {
                file = head;
            }
        }
        let looks = !file.contains("://")
            && file.len() <= 1024
            && (file.contains('/') || file.contains('.'))
            && file.chars().any(|c| c.is_alphanumeric());
        let abs = match file {
            _ if !looks => None,
            f if f.starts_with('/') => Some(f.to_string()),
            "~" => home.clone(),
            f if f.starts_with("~/") => home.as_ref().map(|h| format!("{h}{}", &f[1..])),
            f => cwd.map(|c| format!("{}/{f}", c.trim_end_matches('/'))),
        };
        abs.filter(|p| exists_cached(p)).map(|p| (end, p))
    };
    let mut v = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if !path_char(text[i]) || (i > 0 && path_char(text[i - 1])) {
            i += 1;
            continue;
        }
        let mut next = i;
        while next < text.len() && path_char(text[next]) {
            next += 1;
        }
        // 英数字と日本語の境目。長い候補から順に試す (始まりは前から、終わりは後ろから)
        let wide = |k: usize| text[k] == '\0' || !text[k].is_ascii();
        let starts: Vec<usize> = std::iter::once(i)
            .chain((i + 1..next).filter(|&k| !wide(k) && wide(k - 1)))
            .collect();
        let ends: Vec<usize> = std::iter::once(next)
            .chain((i + 1..next).rev().filter(|&k| !wide(k - 1) && wide(k)))
            .collect();
        let found = starts
            .iter()
            .take(8)
            .flat_map(|&a| {
                ends.iter()
                    .take(8)
                    .filter(move |&&b| b > a)
                    .map(move |&b| (a, b))
            })
            .find_map(|(a, b)| resolve(a, b).map(|(e, p)| (a, e, p)));
        if let Some(hit) = found {
            v.push(hit);
        }
        i = next.max(i + 1);
    }
    v
}

/// ローカルのファイルを開いても安全か。実行できるもの (実行の権限・.app・.command など) は開かず、場所を見せるだけにする
// Windows のテストのビルドでは使う所が無い (テストは unix だけ、本番は open_url)
#[cfg_attr(all(test, not(unix)), allow(dead_code))]
pub(super) fn safe_to_open(path: &std::path::Path) -> bool {
    const RUNNABLE: [&str; 12] = [
        "app",
        "command",
        "tool",
        "terminal",
        "pkg",
        "mpkg",
        "workflow",
        "scpt",
        "applescript",
        "jar",
        "action",
        "prefpane",
    ];
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    if RUNNABLE.contains(&ext.as_str()) {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(m) = std::fs::metadata(path)
            && m.is_file()
            && m.permissions().mode() & 0o111 != 0
        {
            return false;
        }
    }
    true
}

/// パスがあるか。描くたびに調べるので、結果はしばらく覚えておく
fn exists_cached(path: &str) -> bool {
    use std::collections::HashMap;
    use std::time::Instant;
    static CACHE: Mutex<Option<HashMap<String, (bool, Instant)>>> = Mutex::new(None);
    const KEEP: Duration = Duration::from_secs(5);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = c.get_or_insert_with(HashMap::new);
    if let Some((yes, at)) = map.get(path)
        && at.elapsed() < KEEP
    {
        return *yes;
    }
    if map.len() > 4096 {
        map.clear();
    }
    let yes = std::path::Path::new(path).exists();
    map.insert(path.to_string(), (yes, Instant::now()));
    yes
}

pub(super) fn draw_preview(buf: &mut Buffer, area: Rect, st: &State) {
    if area.width < 4 || area.height < 3 {
        return;
    }
    let line = Style::default().fg(Color::Indexed(240));
    for y in area.top()..area.bottom() {
        buf.set_stringn(area.x, y, "│", 1, line);
    }
    // 境界の線はドラッグで幅を変える (タブを押す所より先に置く)
    st.hits.borrow_mut().push((
        Rect::new(area.x, area.y, 1, area.height),
        Hit::PreviewBorder,
    ));
    let tabs = st.preview_tabs();
    let x = area.x + 2;
    let w = (area.width - 3) as usize;
    // 1 つのタブに最低 4 行 (名前と 3 行)。入りきらないタブは出さない
    let per = (area.height / tabs.len().max(1) as u16).max(4);
    let mut y = area.y;
    for i in tabs {
        if y + 2 > area.bottom() {
            break;
        }
        let h = per.min(area.bottom() - y);
        let t = &st.tabs[i];
        let name = t.name.as_ref().unwrap_or(&t.title);
        let head = Style::default()
            .fg(Color::LightGreen)
            .add_modifier(Modifier::BOLD);
        buf.set_stringn(x, y, format!("● {name}"), w, head);
        let body = preview_lines(&screen_lines(&t.term));
        let n = (h as usize).saturating_sub(2);
        let start = body.len().saturating_sub(n);
        for (k, l) in body[start..].iter().enumerate() {
            buf.set_stringn(
                x,
                y + 1 + k as u16,
                l,
                w,
                Style::default().fg(Color::Indexed(250)),
            );
        }
        st.hits
            .borrow_mut()
            .push((Rect::new(area.x, y, area.width, h), Hit::Preview(i)));
        y += h;
    }
}

/// プレビューに出す行。下端の入力欄 (❯ › > の行と、それを挟む ─ の線) とその下の案内を除き、空行を詰める
pub(super) fn preview_lines(lines: &[String]) -> Vec<String> {
    let rule = |l: &str| !l.trim().is_empty() && l.trim().chars().all(|c| c == '─' || c == '━');
    let bottom = lines.len().saturating_sub(8);
    let end = lines
        .iter()
        .enumerate()
        .skip(bottom)
        .rev()
        .find(|(_, l)| {
            let t = l.trim_start_matches([' ', '│']);
            t.starts_with(['❯', '›', '>'])
        })
        .map(|(i, _)| i)
        .map(|i| {
            if i > 0 && rule(&lines[i - 1]) {
                i - 1
            } else {
                i
            }
        })
        .unwrap_or(lines.len());
    lines[..end]
        .iter()
        .filter(|l| !l.trim().is_empty() && !rule(l))
        .map(|l| l.trim_end().to_string())
        .collect()
}

/// 中のアプリのリンク (OSC 8) の URL を、全角の句読点・かっこ (生でも %XX でも) の手前で切る。
/// claude は「…/pull/1）。ウチが…」のように URL の後ろの文までリンクに含めることがある。
/// 日本語の名前の入った本物の URL (…/wiki/東京) は、句読点やかっこが無いので切らない
pub(super) fn trim_link_uri(uri: &str) -> &str {
    let b = uri.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii() {
            let c = uri[i..].chars().next().unwrap_or(' ');
            if fullwidth_punct(c) {
                return &uri[..i];
            }
            i += c.len_utf8();
            continue;
        }
        // %XX で書かれた UTF-8 を 1 文字ぶん読む
        if b[i] == b'%' {
            let mut bytes = Vec::new();
            let mut j = i;
            while j + 2 < b.len() && b[j] == b'%' {
                let (Some(h), Some(l)) = (hex(b[j + 1]), hex(b[j + 2])) else {
                    break;
                };
                bytes.push(h << 4 | l);
                j += 3;
                if let Ok(s) = std::str::from_utf8(&bytes) {
                    let c = s.chars().next().unwrap_or(' ');
                    if fullwidth_punct(c) {
                        return &uri[..i];
                    }
                    break;
                }
                if bytes.len() >= 4 {
                    break;
                }
            }
            i = j.max(i + 1);
            continue;
        }
        i += 1;
    }
    uri
}

/// 全角の句読点・かっこ・記号 (URL の後ろの文の始まりとみなす)
fn fullwidth_punct(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{303f}' | '\u{ff00}'..='\u{ff0f}' | '\u{ff1a}'..='\u{ff20}' | '\u{ff3b}'..='\u{ff40}' | '\u{ff5b}'..='\u{ff65}')
}
