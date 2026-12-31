/// 右下に絵文字 + VS16 (alacritty は 1 列、ratatui は 2 列と数える) を背景色付きで出し、次のフレームで普通の文字に変えても
/// 描画が落ちない。ratatui 0.30.2 は前フレームの幅で後ろのセルを読み、画面の外を読んで panic していた
#[test]
fn emoji_vs16_at_bottom_right_does_not_panic() {
    use alacritty_terminal::vte::ansi::Processor;
    let (cols, rows) = (10u16, 2u16);
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut term = alacritty_terminal::Term::new(
        alacritty_terminal::term::Config::default(),
        &alacritty_terminal::term::test::TermSize::new(cols as usize, rows as usize),
        super::Listener(tx),
    );
    let mut parser: Processor = Processor::new();
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(cols, rows)).unwrap();
    let area = ratatui::layout::Rect::new(0, 0, cols, rows);
    parser.advance(&mut term, "\x1b[2;10H\x1b[44m\u{2714}\u{fe0f}".as_bytes());
    t.draw(|f| {
        super::draw_term(f.buffer_mut(), area, &term, true, None, None, None);
    })
    .unwrap();
    parser.advance(&mut term, "\x1b[2;10Ha".as_bytes());
    t.draw(|f| {
        super::draw_term(f.buffer_mut(), area, &term, true, None, None, None);
    })
    .unwrap();
}

/// 背景色付きの全角を消したフレームで、右半分のセルも差分に出す (出さないと外側の端末に右半分の背景が赤く残る)
#[test]
fn erasing_a_wide_char_with_background_redraws_its_right_half() {
    use alacritty_terminal::vte::ansi::Processor;
    let (cols, rows) = (6u16, 1u16);
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut term = alacritty_terminal::Term::new(
        alacritty_terminal::term::Config::default(),
        &alacritty_terminal::term::test::TermSize::new(cols as usize, rows as usize),
        super::Listener(tx),
    );
    let mut parser: Processor = Processor::new();
    let area = ratatui::layout::Rect::new(0, 0, cols, rows);
    let frame = |term: &alacritty_terminal::Term<super::Listener>| {
        let mut b = ratatui::buffer::Buffer::empty(area);
        super::draw_term(&mut b, area, term, true, None, None, None);
        b
    };
    parser.advance(&mut term, "\x1b[41mあ\x1b[0m".as_bytes());
    let before = frame(&term);
    assert_eq!(before[(1, 0)].bg, ratatui::style::Color::Indexed(1));
    parser.advance(&mut term, "\x1b[H\x1b[K".as_bytes());
    let after = frame(&term);
    let xs: Vec<u16> = before.diff(&after).iter().map(|(x, _, _)| *x).collect();
    assert!(xs.contains(&1), "{xs:?}");
}

#[test]
fn fit_keeps_width() {
    use super::fit;
    let w = |s: &str| ratatui::text::Line::from(s).width();
    assert_eq!(fit("short", 10, false), "short");
    let url = "https://example.com/aaaaaaaaaa/bbbbbbbbbb/cccccccccc";
    let m = fit(url, 20, false);
    assert!(
        w(&m) <= 20 && m.starts_with("https://") && m.ends_with("cccc") && m.contains('…'),
        "{m}"
    );
    let t = fit(url, 20, true);
    assert!(
        w(&t) <= 20 && t.starts_with('…') && t.ends_with("cccc"),
        "{t}"
    );
    let j = fit("あいうえおかきくけこ", 9, false);
    assert!(w(&j) <= 9, "{j}");
}

use serde_json::json;

#[test]
fn strip_glyph_drops_only_a_leading_symbol() {
    assert_eq!(super::strip_glyph("✳ 作業名"), "作業名");
    assert_eq!(super::strip_glyph("⠐ task"), "task");
    assert_eq!(super::strip_glyph("~/git"), "~/git");
    assert_eq!(super::strip_glyph("a b"), "a b");
}

#[test]
fn f12_is_never_forwarded_and_closes_what_is_open() {
    let s: super::Shared = Default::default();
    let mut inp = super::Input::default();
    let f12 = super::PREFIX;
    let state = |s: &super::Shared| {
        let st = super::lock(s);
        (st.prefix, st.cursor, st.menu.is_some())
    };
    // タブが無いとカーソルは「+」。上に Exit、その上にコンフィグ
    inp.feed(&s, f12);
    assert_eq!(state(&s), (true, super::CUR_TABS, false));
    inp.feed(&s, f12);
    assert!(!state(&s).0, "F12 F12 は閉じるだけ");
    inp.feed(&s, b"\x1b[24~m");
    assert_eq!(
        state(&s),
        (true, super::CUR_TABS, false),
        "ショートカットは無い"
    );
    inp.feed(&s, b"kk\r");
    assert_eq!(state(&s), (false, super::CUR_CONFIG, true));
    inp.feed(&s, f12);
    assert_eq!(
        (state(&s).0, state(&s).2),
        (false, false),
        "メニューを開いた状態の F12 は閉じる"
    );
    inp.feed(&s, f12);
    assert!(inp.feed(&s, b"k\r"), "Exit で離脱");
    inp.feed(&s, f12);
    assert!(inp.feed(&s, b"e"), "F12 e で離脱しない");
}

// sh・stty・cat を使う
#[cfg(unix)]
#[test]
fn mouse_reports_are_dropped_not_typed_into_the_tab() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-mouse-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("typed.txt");
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        st.cols = 100;
        st.rows = 30;
        st.sidebar = 24;
    }
    // 端末の加工 (エコー・行単位) を切って、届いたバイトをそのまま書く
    let run = format!("stty raw -echo; echo ready; cat > '{}'", out.display());
    super::api(
        &s,
        &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": run}),
    )
    .unwrap();
    // コマンドが動き出してから打つ (シェルの設定の読み込みが遅いと、先に打った文字をシェルが読んでしまう)
    let ready = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        super::screen_lines(&super::lock(&s).tabs[0].term)
            .iter()
            .any(|l| l == "ready")
    });
    assert!(ready);
    std::thread::sleep(std::time::Duration::from_millis(100));
    super::Input::default().feed(&s, b"a\x1b[<0;88;23M\x1b[<0;88;23mb\x1b[M !!c");
    let got = (0..30).find_map(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        std::fs::read(&out).ok().filter(|b| b.ends_with(b"c"))
    });
    assert_eq!(got.as_deref(), Some(&b"abc"[..]));
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn size_follows_the_screen_used_last() {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    let s: super::Shared = Default::default();
    let connect = |cols: u16, rows: u16| {
        let (client, server) = UnixStream::pair().unwrap();
        let s = s.clone();
        let w = server.try_clone().unwrap();
        std::thread::spawn(move || {
            super::attach(
                s,
                std::io::BufReader::new(server),
                w,
                &json!({"cols": cols, "rows": rows}),
            )
        });
        client
    };
    let size = |s: &super::Shared| {
        let st = super::lock(s);
        (st.cols, st.rows)
    };
    let wait = |want: (u16, u16)| {
        (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            size(&s) == want
        })
    };
    let mut half = connect(50, 20);
    assert!(wait((50, 20)));
    let _full = connect(120, 40);
    assert!(wait((120, 40)));
    // 半画面の画面で入力すると、その大きさに戻る
    let mut msg = vec![super::IN_INPUT];
    msg.extend_from_slice(&1u32.to_be_bytes());
    msg.push(b'x');
    half.write_all(&msg).unwrap();
    assert!(
        wait((50, 20)),
        "最後に操作した画面の大きさにならない: {:?}",
        size(&s)
    );
}

#[test]
fn wheel_goes_to_apps_that_ask_for_mouse_reports() {
    use super::TermMode as M;
    assert_eq!(super::mouse_report(M::empty(), 64, 3, 4), None);
    assert_eq!(
        super::mouse_report(M::MOUSE_REPORT_CLICK | M::SGR_MOUSE, 65, 3, 4).unwrap(),
        b"\x1b[<65;3;4M"
    );
    assert_eq!(
        super::mouse_report(M::MOUSE_DRAG, 64, 1, 300).unwrap(),
        [0x1b, b'[', b'M', 96, 33, 255]
    );
}

#[test]
fn base64_matches_rfc4648() {
    for (i, o) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
    ] {
        assert_eq!(super::base64(i.as_bytes()), o);
    }
}

#[test]
fn drag_selects_only_inside_the_terminal() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-select-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        st.cols = 100;
        st.rows = 30;
        st.sidebar = 24;
    }
    super::api(&s, &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": "clear; printf 'hello world'; sleep 5"})).unwrap();
    // hello world が出た行と列 (1 始まりの画面座標にする)
    let (row, col) = (0..50)
        .find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let lines = super::screen_lines(&super::lock(&s).tabs[0].term);
            lines.iter().enumerate().find_map(|(y, l)| {
                l.find("hello world")
                    .map(|x| (y + 1, l[..x].chars().count() + 25))
            })
        })
        .unwrap();
    let at = |btn: u8, x: usize, up: bool| {
        format!("\x1b[<{btn};{x};{row}{}", if up { 'm' } else { 'M' }).into_bytes()
    };
    let selected = |s: &super::Shared| super::lock(s).tabs[0].term.selection_to_string();
    let mut inp = super::Input::default();
    // サイドバーで押しても選ばない
    inp.feed(&s, &at(0, 3, false));
    inp.feed(&s, &at(32, col + 4, false));
    assert_eq!(selected(&s), None, "サイドバーから選び始めた");
    inp.feed(&s, &at(0, 3, true));
    // 端末の中を押してドラッグすると、端末の文字だけが選ばれる (離すとクリップボードへ入るので離さない)
    inp.feed(&s, &at(0, col, false));
    inp.feed(&s, &at(32, col + 4, false));
    assert_eq!(selected(&s).as_deref(), Some("hello"));
    // 右から左へ選ぶと、サイドバーの線のすぐ右 (端末の左端) の文字も入る
    let mut inp = super::Input::default();
    inp.feed(&s, &at(0, col + 5, false));
    inp.feed(&s, &at(32, col, false));
    assert_eq!(selected(&s).as_deref(), Some("hello"));
    // サイドバーへはみ出しても端末の左端で止まる。左端の文字は入り、サイドバーの文字は入らない
    inp.feed(&s, &at(32, 2, false));
    let line = super::screen_lines(&super::lock(&s).tabs[0].term)[row - 1].clone();
    let head: String = line.chars().take(col - 25 + 5).collect();
    assert_eq!(selected(&s), Some(head));
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

// sh・stty・cat を使う
#[cfg(unix)]
#[test]
fn auto_yes_loop_answers_three_way_proceed_but_not_finished_answers() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-autoyes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        st.cols = 100;
        st.rows = 30;
        st.sidebar = 24;
    }
    // claude の「Do you want to proceed?」と同じ 3 択を出し、押されたキーをファイルに書く
    let menu = |name: &str| {
        let out = dir.join(format!("{name}.txt"));
        // done のタブは回答の文中の番号付きの行 (カーソル無し) を出す
        let cursor = if name == "done" { " " } else { "❯" };
        let run = format!(
            "stty raw -echo; printf ' Do you want to proceed?\\r\\n {cursor} 1. Yes\\r\\n   2. Yes, and switch to auto mode · auto mode handles these prompts for you\\r\\n   3. No\\r\\n'; cat > '{}'",
            out.display()
        );
        let id = super::api(
            &s,
            &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": run, "name": name}),
        )
        .unwrap()["tab"]["legacy_id"]
            .as_u64()
            .unwrap() as u32;
        (id, out)
    };
    let (_, busy_out) = menu("busy");
    let (_, done_out) = menu("done");
    let (late, late_out) = menu("late");
    std::thread::sleep(std::time::Duration::from_millis(500));
    // get_answer は、止まっていなくてもカーソル付きのメニューなら選択肢を返し、回答の文中の番号付きの行は返さない
    let answer = |tab: &str| super::api(&s, &json!({"cmd": "get_answer", "tab": tab})).unwrap();
    let drawn = |tab: &str| {
        super::api(&s, &json!({"cmd": "get_screen", "tab": tab})).unwrap()["lines"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l.as_str().unwrap().trim() == "3. No")
    };
    for _ in 0..50 {
        if drawn("busy") && drawn("done") && drawn("late") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(answer("busy")["options"][0]["label"], "Yes");
    assert!(
        answer("done")["options"].is_null(),
        "カーソルの無い行を選択肢として返した"
    );
    {
        let mut st = super::lock(&s);
        for t in st.tabs.iter_mut() {
            t.auto_yes = true;
            // フックが届かずエージェントと分からないタブ (agent が無い) でも答える
            t.agent = None;
            // メインの会話が完了した後 (背景のサブエージェントの確認) でも答える。カーソルの無い「1. Yes」には答えない
            t.state = Some("done");
        }
        // 時間切れで waiting にした直後に、許可の確認が描かれた。
        super::set_state(&s, &mut st, late, Some("waiting"));
    }
    let s2 = s.clone();
    std::thread::spawn(move || super::auto_yes_loop(s2));
    let typed = (0..30).find_map(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        std::fs::read(&busy_out).ok().filter(|b| !b.is_empty())
    });
    assert_eq!(typed.as_deref(), Some(&b"1"[..]), "1. Yes を選ばない");
    let log = std::fs::read_to_string(dir.join("events.log")).unwrap_or_default();
    assert!(
        log.contains("auto_yes") && log.contains("\"pressed\":\"Yes\""),
        "events.log に残らない: {log}"
    );
    std::thread::sleep(std::time::Duration::from_millis(2000));
    assert_eq!(std::fs::read(&late_out).unwrap(), b"1");
    assert_eq!(answer("late")["state"], "working");
    let log = std::fs::read_to_string(dir.join("events.log")).unwrap();
    assert!(!log.contains("\"event\":\"choices\""), "{log}");
    assert_eq!(
        std::fs::read(&busy_out).unwrap(),
        b"1",
        "同じ確認を二度押した"
    );
    assert!(
        std::fs::read(&done_out).unwrap_or_default().is_empty(),
        "カーソルの無い番号付きの行で押した"
    );
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

// sh・stty・cat を使う
#[cfg(unix)]
#[test]
fn background_tab_output_does_not_redraw_but_title_does() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-bg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        st.cols = 100;
        st.rows = 30;
        st.sidebar = 24;
    }
    let cwd = dir.to_str().unwrap();
    super::api(
        &s,
        &json!({"cmd": "open_tab", "cwd": cwd, "run": "sleep 5"}),
    )
    .unwrap();
    // 裏のタブ: 出力を続けたあとタイトルを変える (タイトルの制御文字は落とす)
    super::api(&s, &json!({"cmd": "open_tab", "cwd": cwd, "run": "echo started; sleep 3; for i in 1 2 3 4 5; do printf x; sleep 0.1; done; sleep 1; printf '\\033]0;bgtitle\\007'; sleep 5"})).unwrap();
    // シェルがコマンドを受け取って出力が落ち着いてから見る
    super::lock(&s).active = 0;
    let screen = |s: &super::Shared| super::screen_lines(&super::lock(s).tabs[1].term).join("\n");
    let until = |f: &dyn Fn() -> bool| {
        (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            f()
        })
    };
    // コマンドが動き出したら (打ち込んだ文字の表示ではなく、出力の行で見る。シェルの設定の読み込みが遅いと、
    // 実行前にシェルが付けるタイトルの描き直しが後ろへずれる)、sleep 3 の間に落ち着くのを待つ
    assert!(
        until(&|| super::screen_lines(&super::lock(&s).tabs[1].term)
            .iter()
            .any(|l| l == "started")),
        "{}",
        screen(&s)
    );
    std::thread::sleep(std::time::Duration::from_millis(1000));
    super::lock(&s).dirty = false;
    assert!(until(&|| screen(&s).contains("xxxxx")), "{}", screen(&s));
    assert!(!super::lock(&s).dirty, "裏のタブの出力で描き直した");
    assert!(
        until(&|| super::lock(&s).tabs[1].title == "bgtitle"),
        "{:?}",
        super::lock(&s).tabs[1].title
    );
    assert_eq!(
        super::clean_title("✳ a\x1b[31mb\x07"),
        "a[31mb",
        "タイトルの制御文字を落としていない"
    );
    assert!(
        super::lock(&s).dirty,
        "裏のタブのタイトルが変わっても描き直さない"
    );
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
    kill_tabs(&s);
}

#[test]
fn mouse_hover_highlights_and_clicks_open_and_change_things() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-click-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        st.cols = 120;
        st.rows = 40;
        st.sidebar = 24;
    }
    let cwd = dir.to_str().unwrap();
    for _ in 0..2 {
        super::api(
            &s,
            &json!({"cmd": "open_tab", "cwd": cwd, "run": "sleep 5"}),
        )
        .unwrap();
    }
    // 描いたときに押せる場所が決まる
    let draw = |s: &super::Shared| {
        let st = super::lock(s);
        let mut t =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(st.cols, st.rows)).unwrap();
        t.draw(|f| super::draw(f, &st)).unwrap();
    };
    let mut inp = super::Input::default();
    let ev = |btn: u8, x: u16, y: u16, up: bool| {
        format!(
            "\x1b[<{btn};{};{}{}",
            x + 1,
            y + 1,
            if up { 'm' } else { 'M' }
        )
        .into_bytes()
    };
    let (row_config, _, tabs_top) = super::rows(24);
    draw(&s);
    // サイドバーの行に乗ると明るくなる
    inp.feed(&s, &ev(35, 5, tabs_top + 1, false));
    assert_eq!(super::lock(&s).hover, Some(super::CUR_TABS + 1));
    // 左クリックでタブを選ぶ、右クリックでタブのメニュー
    inp.feed(&s, &ev(0, 5, tabs_top + 1, false));
    assert_eq!(super::lock(&s).active, 1);
    inp.feed(&s, &ev(2, 5, tabs_top, false));
    {
        let st = super::lock(&s);
        assert_eq!(
            st.session.as_ref().map(|p| p.tab),
            Some(st.tabs[0].id),
            "右クリックでタブのメニューが開かない"
        );
    }
    draw(&s);
    // ポップアップの外を押すと閉じる
    inp.feed(&s, &ev(0, 119, 39, false));
    assert!(super::lock(&s).session.is_none(), "外を押しても閉じない");
    // Config を開き、ポップアップの項目に乗ると選ばれ、値の行はクリックで変わる
    draw(&s);
    inp.feed(&s, &ev(0, 5, row_config, false));
    assert!(
        super::lock(&s).menu.is_some(),
        "Config をクリックしても開かない"
    );
    draw(&s);
    let popup = super::menu_sel(&super::lock(&s), |r| *r == super::Row::Popup);
    let (rect, _) = *super::lock(&s)
        .hits
        .borrow()
        .iter()
        .find(|(_, h)| *h == super::Hit::MenuRow(popup))
        .unwrap();
    inp.feed(&s, &ev(35, rect.x + 5, rect.y, false));
    assert_eq!(
        super::lock(&s).menu.as_ref().unwrap().sel,
        popup,
        "乗っても選ばれない"
    );
    assert!(!super::lock(&s).alerts.notify);
    inp.feed(&s, &ev(0, rect.x + 5, rect.y, false));
    assert!(super::lock(&s).alerts.notify, "左クリックで値が変わらない");
    inp.feed(&s, &ev(2, rect.x + 5, rect.y, false));
    assert!(!super::lock(&s).alerts.notify, "右クリックで値が戻らない");
    // Exit のクリックで離脱
    inp.feed(&s, &ev(0, 119, 39, false));
    draw(&s);
    assert!(
        inp.feed(&s, &ev(0, 5, row_config + 1, false)),
        "Exit のクリックで離脱しない"
    );
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn bind_sock_keeps_live_server_and_replaces_stale_socket() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("mdeck-bind-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("t.sock").to_string_lossy().into_owned();
    let live = super::bind_sock(&sock).unwrap();
    assert_eq!(
        super::bind_sock(&sock).unwrap_err().kind(),
        std::io::ErrorKind::AddrInUse
    );
    assert!(
        crate::sys::UnixStream::connect(&sock).is_ok(),
        "生きているソケットが消された"
    );
    drop(live); // ファイルだけ残った死んだソケット
    assert!(super::bind_sock(&sock).is_ok());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn version_parts_compares_numerically() {
    use super::version_parts as v;
    assert!(v("v0.1.10") > v("0.1.9"));
    assert!(v("0.2.0") > v("0.1.15"));
    assert!(v("0.1.15") <= v("0.1.15"));
}

#[test]
fn validate_name_rejects_duplicates_digits_and_spaces() {
    let taken = ["grok", "codex-bot"];
    assert!(super::validate_name("grok2", taken.into_iter()).is_ok());
    assert!(super::validate_name("ぐろっく", taken.into_iter()).is_ok());
    assert!(super::validate_name("grok", taken.into_iter()).is_err());
    assert!(super::validate_name("12", taken.into_iter()).is_err());
    assert!(super::validate_name("a b", taken.into_iter()).is_err());
    assert!(super::validate_name("", taken.into_iter()).is_err());
    assert!(
        super::validate_name("a\x1b[2Jb", taken.into_iter()).is_err(),
        "制御文字の入った名前を通した"
    );
}

#[test]
fn f12_sidebar_opens_config_and_session_settings() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-side-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        st.cols = 100;
        st.rows = 30;
        st.sidebar = 24;
    }
    let cwd = dir.to_str().unwrap();
    let (a, b) = (
        super::new_tab(&s, Some(cwd), None, None, false, None, false).unwrap(),
        super::new_tab(&s, Some(cwd), None, None, false, None, false).unwrap(),
    );
    let mut inp = super::Input::default();
    let f12 = super::PREFIX;
    let ui = |s: &super::Shared| {
        let st = super::lock(s);
        (
            st.prefix,
            st.cursor,
            st.menu.is_some(),
            st.session.as_ref().map(|p| (p.tab, p.sel)),
        )
    };
    let tab0 = super::CUR_TABS;
    // F12 でカーソルは表示中のタブ。上で Config (Exit の上)、Enter で開く
    inp.feed(&s, f12);
    assert_eq!(ui(&s), (true, tab0, false, None));
    // 選んでいるタブの右寄りに ⚙ (メニューの印)。縦線との間は 1 マス空く
    {
        let st = super::lock(&s);
        let mut t =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(st.cols, st.rows)).unwrap();
        t.draw(|f| super::draw(f, &st)).unwrap();
        let y = super::rows(st.sidebar).2 + (tab0 - super::CUR_TABS) as u16;
        assert_eq!(t.backend().buffer()[(st.sidebar - 3, y)].symbol(), "⚙");
        assert_eq!(t.backend().buffer()[(st.sidebar - 2, y)].symbol(), " ");
        // 行のすぐ右と下端の先頭に「→ Menu」の札
        let row = |y: u16, x0: u16| -> String {
            (x0..st.cols)
                .map(|x| t.backend().buffer()[(x, y)].symbol())
                .collect()
        };
        assert!(row(y, st.sidebar).starts_with(" → Menu "));
        assert!(row(st.rows - 1, 0).starts_with(" → Menu   Enter show tab"));
        // 札の下の端末のセルの幅の指定 (ForcedWidth) を消してから書いている (残すと札の文字が端末へ送られない)
        for x in st.sidebar..st.sidebar + 8 {
            assert_eq!(
                t.backend().buffer()[(x, y)].diff_option,
                super::CellDiffOption::None
            );
        }
    }
    inp.feed(&s, b"kk\r");
    assert_eq!(ui(&s), (false, super::CUR_CONFIG, true, None));
    inp.feed(&s, b"\x1b");
    assert_eq!(
        ui(&s),
        (false, super::CUR_CONFIG, true, None),
        "Config の Esc で閉じた"
    );
    // Config は ← で閉じない (閉じるは「閉じる (F12)」の行か F12)
    inp.feed(&s, b"\x1b[D");
    assert_eq!(
        ui(&s),
        (false, super::CUR_CONFIG, true, None),
        "Config の ← で閉じた"
    );
    inp.feed(&s, f12);
    inp.feed(&s, f12);
    inp.feed(&s, b"kk");
    assert_eq!(ui(&s), (true, super::CUR_CONFIG, false, None));
    inp.feed(&s, b"\x1b");
    assert_eq!(
        ui(&s),
        (true, super::CUR_CONFIG, false, None),
        "サイドバーの Esc で閉じた"
    );
    inp.feed(&s, b"\x1b[C");
    assert_eq!(
        ui(&s),
        (false, super::CUR_CONFIG, true, None),
        "→ でもコンフィグを開く"
    );
    inp.feed(&s, f12);
    // F12 c で Config
    inp.feed(&s, f12);
    inp.feed(&s, b"c");
    assert!(ui(&s).2, "F12 c で Config が開かない");
    inp.feed(&s, f12);

    // 下でタブを選ぶとそのタブを表示し、→ でそのタブのメニュー
    inp.feed(&s, f12);
    inp.feed(&s, b"j");
    assert_eq!(super::lock(&s).active, 1);
    inp.feed(&s, b"\x1b[C");
    assert_eq!(
        ui(&s),
        (false, tab0 + 1, false, Some((b, 0))),
        "→ でタブのメニューを開かない"
    );
    inp.feed(&s, b"\x1b[C\x1b[D");
    assert_eq!(
        ui(&s),
        (false, tab0 + 1, false, Some((b, 0))),
        "タブのメニューの ←/→ で閉じた"
    );
    // 見出しにタブ名、選んでいる値だけ ◀ ▶ で挟み、下に説明。下端はサイドバーの案内を出さない
    inp.feed(&s, b"j");
    {
        let st = super::lock(&s);
        let mut t =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(st.cols, st.rows)).unwrap();
        t.draw(|f| super::draw(f, &st)).unwrap();
        let buf = t.backend().buffer();
        let screen: String = (0..st.rows)
            .map(|y| {
                (0..st.cols)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
                    + "\n"
            })
            .collect();
        let title = st.tabs.iter().find(|t| t.id == b).unwrap().title.clone();
        assert!(
            // 長い題 (Windows の powershell.exe のパス) は枠に入るよう途中を … で詰める
            screen.contains(&format!(
                "Settings for {}",
                title.chars().take(10).collect::<String>()
            )),
            "{screen}"
        );
        assert!(screen.contains("Webhook    ◀ none ▶"), "{screen}");
        assert!(screen.contains("AutoYes    off "), "{screen}");
        assert!(
            screen.contains("Gets this tab's notices. Add in Config."),
            "{screen}"
        );
        assert!(screen.contains(" Menu  F12 close"), "{screen}");
        assert!(!screen.contains("Enter OK"), "{screen}");
    }
    inp.feed(&s, b"k");
    // 一番下の「Close」で閉じる
    inp.feed(&s, b"jjjjjj\r");
    assert_eq!(ui(&s).3, None, "「閉じる」で閉じない");
    inp.feed(&s, f12);
    inp.feed(&s, b"\r");
    assert_eq!(
        ui(&s),
        (false, tab0 + 1, false, None),
        "タブの Enter で作業に戻らない"
    );
    inp.feed(&s, f12);
    inp.feed(&s, b"\x1b[C");

    // 名前を変える
    inp.feed(&s, b"\r");
    inp.feed(&s, b"alpha\r");
    assert_eq!(
        super::lock(&s)
            .tabs
            .iter()
            .find(|t| t.id == b)
            .unwrap()
            .name
            .as_deref(),
        Some("alpha")
    );
    inp.feed(&s, f12);
    // Config の通知先で botX を足す (名前 → URL)。入力は Config の中で済ませる
    let open_dest = |s: &super::Shared| {
        let mut inp = super::Input::default();
        inp.feed(s, f12);
        inp.feed(s, b"c");
        let sel = super::menu_sel(&super::lock(s), |r| {
            matches!(r, super::Row::Dest(..) | super::Row::AddDest)
        });
        inp.feed(s, &b"j".repeat(sel));
    };
    open_dest(&s);
    inp.feed(&s, b"\rbotX\rx.example/h\r");
    assert_eq!(
        super::lock(&s).owner_webhooks["botX"][0]["url"],
        "https://x.example/h"
    );
    assert!(super::lock(&s).webhooks.is_empty(), "全体の一覧に入った");
    assert!(
        super::lock(&s)
            .menu
            .as_ref()
            .is_some_and(|m| m.edit.is_none()),
        "Config が閉じたか入力が終わらない"
    );
    // 追加した通知先の行で Enter を押すと URL の編集
    let url = |s: &super::Shared| super::lock(s).owner_webhooks["botX"][0]["url"].clone();
    let editing = |s: &super::Shared| {
        super::lock(s)
            .menu
            .as_ref()
            .and_then(|m| m.edit.as_ref().map(|e| e.line.buf.clone()))
    };
    let row = super::menu_sel(&super::lock(&s), |r| matches!(r, super::Row::Dest(..)));
    super::lock(&s).menu.as_mut().unwrap().sel = row;
    // 入力中の ←/→ はカーソルを動かすだけで閉じない
    inp.feed(&s, b"\r");
    inp.feed(&s, b"\x1b[D\x1b[D\x1b[C");
    inp.feed(&s, b"zz");
    inp.feed(&s, b"\x7f");
    assert_eq!(
        editing(&s).as_deref(),
        Some("https://x.example/zh"),
        "← で閉じたか、カーソルの位置に入らない"
    );
    // Esc は何もしない。編集を続けて 2 を足す
    inp.feed(&s, b"\x1b\x7f");
    assert!(editing(&s).is_some(), "Esc で入力をやめた");
    assert_eq!(url(&s), "https://x.example/h");
    inp.feed(&s, b"\x1b[C2\r");
    assert_eq!(url(&s), "https://x.example/h2", "Enter で保存しない");
    inp.feed(&s, f12);
    // タブのメニューでは通知先を ←/→ で選ぶ (なし ↔ botX)
    inp.feed(&s, f12);
    let c = super::lock(&s).cursor;
    inp.feed(
        &s,
        &if c > tab0 + 1 {
            b"k".repeat(c - tab0 - 1)
        } else {
            b"j".repeat(tab0 + 1 - c)
        },
    );
    inp.feed(&s, b"\x1b[Cj\x1b[C");
    let dest = |s: &super::Shared| {
        super::lock(s)
            .tabs
            .iter()
            .find(|t| t.id == b)
            .unwrap()
            .owner
            .clone()
    };
    assert_eq!(dest(&s).as_deref(), Some("botX"));
    inp.feed(&s, b"\x1b[C");
    assert_eq!(dest(&s), None);
    inp.feed(&s, b"\x1b[D");
    assert_eq!(dest(&s).as_deref(), Some("botX"));
    inp.feed(&s, f12);
    // → → で「Delete」を選ぶと確認になり、既定の「Keep」では消さない
    open_dest(&s);
    inp.feed(&s, b"\x1b[C\x1b[C\r");
    assert!(super::lock(&s).menu.as_ref().unwrap().confirm);
    inp.feed(&s, b"\r");
    assert_eq!(url(&s), "https://x.example/h2", "「削除しない」で消した");
    inp.feed(&s, b"\x1b[C\x1b[C\r\x1b[C\r");
    assert!(!super::lock(&s).owner_webhooks.contains_key("botX"));
    inp.feed(&s, f12);
    // 名前の重複は断る
    inp.feed(&s, f12);
    let c = super::lock(&s).cursor;
    inp.feed(&s, &b"k".repeat(c - tab0));
    inp.feed(&s, b"\x1b[C\r");
    inp.feed(&s, b"alpha\r");
    assert!(
        super::lock(&s)
            .tabs
            .iter()
            .find(|t| t.id == a)
            .unwrap()
            .name
            .is_none()
    );
    inp.feed(&s, f12);
    assert_eq!(ui(&s).3, None);

    // 自動 Yes は Enter で切り替わる
    inp.feed(&s, f12);
    inp.feed(&s, b"\x1b[Cjj\r");
    let auto = |s: &super::Shared| {
        super::lock(s)
            .tabs
            .iter()
            .find(|t| t.id == a)
            .unwrap()
            .auto_yes
    };
    assert!(!auto(&s), "Enter で切り替わった");
    inp.feed(&s, b"\x1b[C");
    assert!(auto(&s));
    inp.feed(&s, b"\x1b[D");
    assert!(!auto(&s));
    // 「タブを削除」(AutoYes のすぐ下) は確認になり、既定の「削除しない」で Enter を重ねても閉じない
    inp.feed(&s, b"j\r");
    assert!(super::lock(&s).session.as_ref().unwrap().confirm_close);
    inp.feed(&s, b"\r");
    assert!(
        !super::lock(&s).session.as_ref().unwrap().confirm_close,
        "「削除しない」で確認が終わらない"
    );
    assert_eq!(super::lock(&s).tabs.len(), 2);
    inp.feed(&s, b"\r\r");
    assert_eq!(super::lock(&s).tabs.len(), 2);
    inp.feed(&s, b"\rj\r");
    assert!(super::lock(&s).session.is_none(), "「削除する」で閉じない");
    // シェルが終わってからタブが消える
    for _ in 0..50 {
        if super::lock(&s).tabs.len() == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(super::lock(&s).tabs.len(), 1);

    // タブの最後尾の「+」で新規タブ
    inp.feed(&s, f12);
    inp.feed(&s, b"j\r");
    assert_eq!(super::lock(&s).tabs.len(), 2);

    // F12 操作中は画面全体に枠
    inp.feed(&s, f12);
    {
        let st = super::lock(&s);
        let mut t =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(st.cols, st.rows)).unwrap();
        t.draw(|f| super::draw(f, &st)).unwrap();
        let b = t.backend().buffer();
        let row = |y: u16| {
            (0..b.area.width)
                .map(|x| b[(x, y)].symbol().to_string())
                .collect::<String>()
        };
        assert!(
            row(0).starts_with('┌') && row(0).replace(" ", "").contains("F12sidebar"),
            "{}",
            row(0)
        );
        assert_eq!(
            (b[(0, 10)].symbol(), b[(b.area.width - 1, 10)].symbol()),
            ("│", "│")
        );
        if std::env::var("MDECK_DUMP").is_ok() {
            (0..b.area.height).for_each(|y| eprintln!("{}", row(y)));
        }
    }
    inp.feed(&s, f12);

    let st = super::lock(&s);
    for t in st.tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    drop(st);
    let _ = std::fs::remove_dir_all(dir);
    kill_tabs(&s);
}

#[test]
fn api_errors_are_coded_and_arguments_are_checked() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-apierr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        st.cols = 100;
        st.rows = 30;
        st.sidebar = 24;
    }
    let cwd = dir.to_str().unwrap();
    let api = |req: serde_json::Value| super::api(&s, &req);
    let code = |r: Result<serde_json::Value, String>| {
        super::err_json(&r.unwrap_err())["error"]["code"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(code(api(json!({"cmd": "nope"}))), "unknown_cmd");
    assert_eq!(code(api(json!({"cmd": "open_tab"}))), "invalid");
    assert_eq!(
        code(api(
            json!({"cmd": "open_tab", "cwd": cwd, "agent": "claude", "run": "ls"})
        )),
        "invalid",
        "agent と run を両方通した"
    );
    assert_eq!(
        code(api(json!({"cmd": "open_tab", "cwd": cwd, "agent": "vim"}))),
        "invalid"
    );
    assert!(super::lock(&s).tabs.is_empty(), "断ったのにタブを作った");
    let id = api(json!({"cmd": "open_tab", "cwd": cwd, "run": "", "owner": "botZ", "name": "zz"}))
        .unwrap()["tab"]["legacy_id"]
        .as_u64()
        .unwrap();
    // tab は番号・数字の文字列・名前のどれでもよい
    for tab in [json!(id), json!(id.to_string()), json!("zz")] {
        assert_eq!(
            api(json!({"cmd": "get_screen", "tab": tab})).unwrap()["tab"]["legacy_id"],
            id
        );
    }
    assert_eq!(
        code(api(json!({"cmd": "get_screen", "tab": "nobody"}))),
        "no_such_tab"
    );
    assert_eq!(
        code(api(json!({"cmd": "get_screen", "tab": ""}))),
        "invalid",
        "空の名前が名前の無いタブに当たった"
    );
    assert_eq!(
        code(api(json!({"cmd": "send", "tab": id}))),
        "invalid",
        "text 抜けを通した"
    );
    assert_eq!(code(api(json!({"cmd": "choose", "tab": id}))), "invalid");
    assert_eq!(
        code(api(
            json!({"cmd": "update_tab", "tab": id, "auto_yes": "yes"})
        )),
        "invalid"
    );
    assert_eq!(
        code(api(json!({"cmd": "close_tab"}))),
        "invalid",
        "tab も owner も無しで閉じた"
    );
    assert_eq!(
        code(api(
            json!({"cmd": "remove_webhook", "url": "https://x/none"})
        )),
        "not_found"
    );
    // 通知先は同じ URL・同じヘッダーなら書き直さず、ヘッダーだけ違えば置き換える
    let hook = |k: &str| json!({"cmd": "add_webhook", "owner": "botZ", "url": "https://g/z", "headers": {"Authorization": k}});
    api(hook("a")).unwrap();
    let mtime = || {
        std::fs::metadata(dir.join("owner_webhooks.json"))
            .unwrap()
            .modified()
            .unwrap()
    };
    let before = mtime();
    std::thread::sleep(std::time::Duration::from_millis(20));
    api(hook("a")).unwrap();
    assert_eq!(mtime(), before, "同じ登録で書き直した");
    let r = api(hook("b")).unwrap();
    assert_eq!(
        r["webhooks"],
        json!([{"url": "https://g/z", "headers": ["Authorization"]}]),
        "ヘッダーの値を返した"
    );
    assert_eq!(
        super::lock(&s).owner_webhooks["botZ"][0]["headers"]["Authorization"],
        "b"
    );
    // owner でまとめて閉じる
    // 閉じたタブはタブの ID で返る
    let uid = uid_of(&s, id as u32);
    assert_eq!(
        api(json!({"cmd": "close_tab", "owner": "botZ"})).unwrap()["closed"],
        json!([uid])
    );
    let _ = std::fs::remove_dir_all(dir);
    kill_tabs(&s);
}

#[test]
fn update_tab_owner_routes_done_to_that_webhook() {
    use std::io::Read;
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-setowner-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        st.cols = 100;
        st.rows = 30;
        st.sidebar = 24;
    }
    let api = |req: serde_json::Value| super::api(&s, &req);
    let id = api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""})).unwrap()["tab"]["legacy_id"].as_u64().unwrap();
    let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/h", srv.local_addr().unwrap());
    api(json!({"cmd": "add_webhook", "owner": "botY", "url": url})).unwrap();
    let r = api(json!({"cmd": "update_tab", "tab": id, "owner": "botY"})).unwrap();
    assert_eq!(r["tab"]["owner"], "botY");
    let listed = api(json!({"cmd": "list_tabs"})).unwrap();
    assert_eq!(listed["tabs"][0]["owner"], "botY");
    // done が続いても 2 回目を送る
    {
        let mut st = super::lock(&s);
        super::set_state(&s, &mut st, id as u32, Some("done"));
        super::set_state(&s, &mut st, id as u32, Some("done"));
    }
    let (mut c, _) = srv.accept().unwrap();
    c.set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .unwrap();
    let mut got = String::new();
    let mut buf = [0u8; 4096];
    while !got.contains("\"botY\"") {
        let n = c.read(&mut buf).unwrap();
        assert!(n > 0, "{got}");
        got.push_str(&String::from_utf8_lossy(&buf[..n]));
    }
    assert!(got.contains("\"done\""), "{got}");
    drop(c);
    // 送信結果は webhook.log に残り、URL の ID は全部は出さない
    let log = (0..50)
        .find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            std::fs::read_to_string(dir.join("webhook.log"))
                .ok()
                .filter(|l| l.contains("http="))
        })
        .expect("webhook.log");
    assert!(
        log.contains("owner=\"botY\"") && log.contains("state=\"done\"") && !log.contains("/h\n"),
        "{log}"
    );
    srv.set_nonblocking(true).unwrap();
    let second = (0..50).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        srv.accept().is_ok()
    });
    assert!(second, "2 回目の done を送らない");
    // 長い webhook を編集に入っても箱の幅が変わらない
    let long = format!("https://example.com/{}", "a".repeat(60));
    api(json!({"cmd": "add_webhook", "owner": "botY", "url": long})).unwrap();
    let width = |s: &super::Shared| {
        let st = super::lock(s);
        let mut t =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(st.cols, st.rows)).unwrap();
        t.draw(|f| super::draw(f, &st)).unwrap();
        // ポップアップの枠 (画面の枠より内側の ┌ から ┐ まで)
        let b = t.backend().buffer();
        (0..b.area.height)
            .find_map(|y| {
                let l = (1..b.area.width).find(|&x| b[(x, y)].symbol() == "┌")?;
                (l..b.area.width)
                    .find(|&x| b[(x, y)].symbol() == "┐")
                    .map(|r| r - l + 1)
            })
            .unwrap()
    };
    {
        let mut st = super::lock(&s);
        // 画面幅で頭打ちにならないよう広くする
        st.cols = 200;
        let sel = super::menu_sel(&st, |r| *r == super::Row::Dest("botY".into(), long.clone()));
        st.menu = Some(super::Menu::new(sel));
    }
    // Config の箱の幅は、通知先の行を選んでも (ボタンが出ても) 選ばなくても同じ
    let sel = super::lock(&s).menu.as_ref().unwrap().sel;
    super::lock(&s).menu.as_mut().unwrap().sel = 0;
    let unselected = width(&s);
    super::lock(&s).menu.as_mut().unwrap().sel = sel;
    assert_eq!(width(&s), unselected, "通知先の行を選ぶと箱の幅が変わった");
    // 削除の確認に変わっても、編集に入っても箱の幅が変わらない
    super::lock(&s).menu.as_mut().unwrap().confirm = true;
    assert_eq!(width(&s), unselected, "削除の確認で箱の幅が変わった");
    super::lock(&s).menu.as_mut().unwrap().confirm = false;
    let before = width(&s);
    super::menu_input(&s, b"\r");
    assert!(super::lock(&s).menu.as_ref().unwrap().edit.is_some());
    assert_eq!(width(&s), before, "編集に入ると箱の幅が変わった");
    super::lock(&s).menu = None;
    // 外すと tab の owner は null、不正な名前は断る
    assert!(
        api(json!({"cmd": "update_tab", "tab": id, "owner": ""})).unwrap()["tab"]["owner"]
            .is_null()
    );
    assert!(api(json!({"cmd": "update_tab", "tab": id, "owner": "a b"})).is_err());
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn web_usage_matches_sidebar_and_respects_disabled_gauges() {
    use crate::usage::{FIVE_HOURS, WEEK, Week};
    use serde_json::json;
    let s: super::Shared = Default::default();
    let now = super::now_secs();
    let week = |used, left| {
        Some(Week {
            used,
            resets_at: now + left,
            window: WEEK,
        })
    };
    {
        let mut st = super::lock(&s);
        st.usage = [
            week(25.0, WEEK / 2),
            Some(Week {
                used: 60.0,
                resets_at: now + 2 * 3600 + 13 * 60,
                window: FIVE_HOURS,
            }),
            week(91.0, WEEK / 2),
            None,
            week(87.0, 0),
        ];
        let v = super::usage_json(&st, now);
        assert_eq!(v[0]["difference"], "-1.8d");
        assert_eq!(v[0]["elapsed"], 50.0);
        assert_eq!(v[0]["pace"], "within");
        assert_eq!(v[1]["left"], "2h13m");
        assert_eq!(v[1]["pace"], "ahead");
        assert_eq!(v[2]["name"], "Fable");
        assert_eq!(v[2]["pace"], "high");
        assert_eq!(v[3], json!({"name":"Codex","used":null}));
        assert_eq!(v[4]["used"], 0.0);
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(96, 34)).unwrap();
        st.sidebar = 24;
        term.draw(|f| super::draw(f, &st)).unwrap();
        let buf = term.backend().buffer();
        let row: String = (0..24).map(|x| buf[(x, 24)].symbol()).collect();
        assert!(row.contains("Fable +2.9d"), "{row}");
        st.usage[1] = None;
        assert_eq!(super::usage_json(&st, now)[1]["name"], "Fable");
        st.usage[2] = None;
        assert_eq!(super::usage_json(&st, now).as_array().unwrap().len(), 3);
    }
    let list = |req| super::api_inner(&s, &req).unwrap();
    assert!(list(json!({"cmd":"list_tabs"})).get("usage").is_none());
    assert_eq!(
        list(json!({"cmd":"list_tabs","usage":true}))["usage"][0]["used"],
        25.0
    );
    super::lock(&s).alerts.usage = false;
    assert!(list(json!({"cmd":"list_tabs","usage":true}))["usage"].is_null());
}

#[test]
fn sidebar_shows_weekly_usage_and_one_line_title() {
    use crate::usage::{WEEK, Week};
    let mut st = super::State {
        sidebar: 24,
        ..Default::default()
    };
    let now = super::now_secs();
    // 週の半分で 25% (1.75 日の余裕)、codex は記録なし、copilot は月 (30 日) の半分で 10% (12 日の余裕)
    let month = 30 * 86400;
    st.usage = [
        Some(Week {
            used: 25.0,
            resets_at: now + WEEK / 2,
            window: WEEK,
        }),
        None,
        None,
        None,
        Some(Week {
            used: 10.0,
            resets_at: now + month / 2,
            window: month,
        }),
    ];
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 30)).unwrap();
    t.draw(|f| super::draw(f, &st)).unwrap();
    let b = t.backend().buffer();
    let row = |y: u16| {
        (0..24)
            .map(|x| b[(x, y)].symbol().to_string())
            .collect::<String>()
    };
    if std::env::var("MDECK_DUMP").is_ok() {
        (0..30).for_each(|y| eprintln!("{}", row(y)));
    }
    assert!(
        row(0).starts_with(&format!(" {}", super::head_title())),
        "{}",
        row(0)
    );
    assert!(row(1).contains("Config"), "{}", row(1));
    assert!(row(20).contains("Claude -1.8d"), "{}", row(20));
    assert_eq!(b[(1 + 11, 21)].symbol(), "│", "今の位置");
    assert_eq!(
        b[(1, 21)].bg,
        ratatui::style::Color::LightGreen,
        "使用量の塗り"
    );
    assert!(row(22).contains("Codex —"), "{}", row(22));
    assert!(row(24).contains("Copilot -12.0d"), "{}", row(24));
    // claude の 5 時間の枠があると、claude の週次の下に 2 行足し、タブの行はその分減る
    let tabs_before = super::tab_rows(40, 30, 24, super::footer(&st)).0;
    st.usage[1] = Some(Week {
        used: 42.0,
        resets_at: now + 2 * 3600 + 13 * 60,
        window: crate::usage::FIVE_HOURS,
    });
    t.draw(|f| super::draw(f, &st)).unwrap();
    let b = t.backend().buffer();
    let row = |y: u16| {
        (0..24)
            .map(|x| b[(x, y)].symbol().to_string())
            .collect::<String>()
    };
    assert!(row(18).contains("Claude -1.8d"), "{}", row(18));
    assert!(row(20).contains("Claude 5h 42% 2h13m"), "{}", row(20));
    assert!(row(22).contains("Codex —"), "{}", row(22));
    assert!(row(24).contains("Copilot -12.0d"), "{}", row(24));
    assert_eq!(
        super::tab_rows(40, 30, 24, super::footer(&st)).0,
        tabs_before - 2
    );
    st.usage[1] = None;
    // 狭いと見出しは 2 行
    assert_eq!(super::rows(14).0, 2);
    // F12 で Exit / + / Config を選ぶと、右側は端末の代わりに説明かメニュー
    // Config の行が全部入る高さ (入らないと下の案内が切れる)
    let all = |st: &super::State| {
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 32)).unwrap();
        t.draw(|f| super::draw(f, st)).unwrap();
        let b = t.backend().buffer().clone();
        (0..32)
            .map(|y| {
                (0..80)
                    .map(|x| b[(x, y)].symbol().to_string())
                    .collect::<String>()
                    .replace(' ', "")
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(all(&st).contains("Notabs"));
    st.prefix = true;
    for (cursor, want) in [
        (super::CUR_EXIT, "ClosetheMornDeckscreen"),
        (super::CUR_TABS, "Openashelltabinthehomefolder"),
        (super::CUR_CONFIG, "Enter/→/ctoopen"),
    ] {
        st.cursor = cursor;
        let text = all(&st);
        assert!(
            text.contains(want) && !text.contains("Notabs"),
            "{cursor}: {text}"
        );
    }
    // Config は見出しの下に 1 段下げて並び、設定値の始まりの列が揃う
    let lines = super::menu_lines(&super::Menu::new(0), &st);
    let order: Vec<String> = lines
        .iter()
        .filter(|(r, _)| matches!(r, super::Row::Head(_)))
        .map(|(_, t)| t.clone())
        .collect();
    assert_eq!(order, ["Hooks", "Appearance", "Notifications", "Webhooks"]);
    let text = |want: super::Row| lines.iter().find(|(r, _)| *r == want).unwrap().1.clone();
    let col = |s: &str| {
        let w = |x: &str| ratatui::text::Line::from(x).width();
        let v = s.find("←").unwrap();
        w(&s[..v])
    };
    assert!(text(super::Row::Sidebar).starts_with("  Sidebar width"));
    assert_eq!(
        col(&text(super::Row::Sidebar)),
        col(&text(super::Row::Sound))
    );
    assert_eq!(col(&text(super::Row::Sound)), col(&text(super::Row::Quiet)));
    assert_eq!(text(super::Row::Close), "Close (F12)");
    st.prefix = false;
    let close = super::menu_sel(&st, |row| *row == super::Row::Close);
    st.menu = Some(super::Menu::new(close));
    let drawn = all(&st);
    assert!(drawn.contains("Close(F12)") && drawn.contains("↑↓/jkselectEnterOKF12close"));
}

/// 待つ API は、状態が変わったらすぐ返る (決まった間隔を待たない)
#[test]
fn wait_returns_as_soon_as_the_state_changes() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-wake-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let id = super::api(
        &s,
        &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""}),
    )
    .unwrap()["tab"]["legacy_id"]
        .as_u64()
        .unwrap() as u32;
    {
        let mut st = super::lock(&s);
        super::set_state(&s, &mut st, id, Some("working"));
    }
    let s2 = s.clone();
    let waiter = std::thread::spawn(move || {
        let r = super::api(
            &s2,
            &json!({"cmd": "get_answer", "tab": id, "timeout_ms": 10000}),
        )
        .unwrap();
        (r, std::time::Instant::now())
    });
    // timeout_ms が無ければ待たずに返す
    assert_eq!(
        super::api(&s, &json!({"cmd": "get_answer", "tab": id})).unwrap()["state"],
        "working"
    );
    std::thread::sleep(std::time::Duration::from_millis(300));
    let at = std::time::Instant::now();
    {
        let mut st = super::lock(&s);
        super::set_state(&s, &mut st, id, Some("done"));
    }
    let (r, back) = waiter.join().unwrap();
    assert_eq!(r["state"], "done");
    assert!(
        back - at < std::time::Duration::from_millis(100),
        "変化から返るまで {:?} かかった",
        back - at
    );
    kill_tabs(&s);
}

#[test]
fn done_is_unread_until_read_and_alert_settings_persist() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-unread-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("t.sock").to_string_lossy().into_owned();
    super::lock(&s).sock = sock.clone();
    let api = |req: serde_json::Value| super::api(&s, &req);
    let id = api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""})).unwrap()["tab"]["legacy_id"].as_u64().unwrap() as u32;
    let unread = |s: &super::Shared| super::lock(s).tabs[0].unread;
    {
        let mut st = super::lock(&s);
        super::set_state(&s, &mut st, id, Some("done"));
    }
    assert!(unread(&s), "画面も API も見ていない完了が未読にならない");
    api(json!({"cmd": "list_tabs"})).unwrap();
    assert!(unread(&s), "一覧で既読になった");
    api(json!({"cmd": "get_answer", "tab": id})).unwrap();
    assert!(!unread(&s), "answer で既読にならない");
    // Config の切り替えは config.json に残る (既定は音・通知オフ、webhook のあるタブは鳴らさない)
    assert_eq!(
        super::load_alerts(&sock),
        super::Alerts {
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
    );
    for row in [super::Row::Popup, super::Row::Quiet] {
        let sel = super::menu_sel(&super::lock(&s), |r| *r == row);
        super::lock(&s).menu = Some(super::Menu::new(sel));
        super::menu_input(&s, b"\r");
        super::menu_input(&s, b"\x1b[C");
    }
    assert_eq!(
        super::load_alerts(&sock),
        super::Alerts {
            sound: None,
            notify: true,
            quiet_hooked: false,
            execution_order: false,
            usage: true,
            links: true,
            completion: true,
            preview: true,
            preview_width: None,
            input_log: true,
            auto_update_check: true,
        }
    );
    // 前の版の「音: オン」は Glass として読む
    std::fs::write(
        dir.join("config.json"),
        r#"{"sound": true, "notify": false, "quiet_hooked": true}"#,
    )
    .unwrap();
    assert_eq!(super::load_alerts(&sock).sound.as_deref(), Some("Glass"));
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn copilot_hook_payload_is_camel_case_with_event_from_command() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-cophook-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let api = |req: serde_json::Value| super::api(&s, &req);
    let id = api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""})).unwrap()["tab"]["legacy_id"].as_u64().unwrap();
    let hook = |event: &str, payload: serde_json::Value| {
        api(json!({"cmd": "hook", "agent": "copilot", "event": event, "tab": id, "payload": payload})).unwrap()
    };
    hook(
        "UserPromptSubmit",
        json!({"sessionId": "abc-1", "prompt": "x", "cwd": "/"}),
    );
    {
        let st = super::lock(&s);
        assert_eq!(
            (
                st.tabs[0].state,
                st.tabs[0].agent.as_deref(),
                st.tabs[0].session.as_deref()
            ),
            (Some("working"), Some("copilot"), Some("abc-1"))
        );
    }
    hook(
        "Stop",
        json!({"sessionId": "abc-1", "stopReason": "end_turn", "transcriptPath": "/x"}),
    );
    let (state, seq) = {
        let st = super::lock(&s);
        (st.tabs[0].state, st.tabs[0].answer_seq)
    };
    assert_eq!((state, seq), (Some("done"), 1));
    // 再開は copilot --resume
    assert_eq!(
        super::resume_command(Some("copilot"), Some("abc-1"), Some("--yolo"), true).as_deref(),
        Some("copilot --resume abc-1 --yolo")
    );
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_webhooks_posts_now_and_returns_status() {
    use std::io::{Read, Write};
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-whtest-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let api = |req: serde_json::Value| super::api(&s, &req);
    // 一度に全部へは送らない (url が要る)
    assert!(
        api(json!({"cmd": "test_webhooks", "owner": "botT"}))
            .unwrap_err()
            .starts_with("invalid: url is required")
    );
    let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/secret-id", srv.local_addr().unwrap());
    api(json!({"cmd": "add_webhook", "owner": "botT", "url": url, "headers": {"Authorization": "Bearer s3cret"}})).unwrap();
    let reply = |code: &'static str| {
        let srv = srv.try_clone().unwrap();
        std::thread::spawn(move || {
            let (mut c, _) = srv.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            while !String::from_utf8_lossy(&got).contains("Test notification") {
                let n = c.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
            }
            let _ = c.write_all(
                format!("HTTP/1.1 {code}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            );
            String::from_utf8_lossy(&got).into_owned()
        })
    };
    let t = reply("204 No Content");
    let r = api(json!({"cmd": "test_webhooks", "owner": "botT", "url": url})).unwrap();
    // ヘッダーはファイル経由で届き、ファイルは残らない
    assert!(
        t.join().unwrap().contains("Authorization: Bearer s3cret"),
        "ヘッダーが届かない"
    );
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("webhook-curl"))
        .collect();
    assert!(left.is_empty(), "ヘッダーのファイルが残った");
    assert_eq!(
        (r["ok"].as_bool(), r["results"][0]["http"].as_u64()),
        (Some(true), Some(204)),
        "{r}"
    );
    assert!(
        !r.to_string().contains("secret-id"),
        "URL の末尾を伏せていない: {r}"
    );
    let t = reply("401 Unauthorized");
    let r = api(json!({"cmd": "test_webhooks", "owner": "botT", "url": url})).unwrap();
    t.join().unwrap();
    assert_eq!(
        (r["ok"].as_bool(), r["results"][0]["http"].as_u64()),
        (Some(false), Some(401)),
        "{r}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn owner_webhooks_are_separate_from_global_and_other_owners() {
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-owh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("t.sock").to_string_lossy().into_owned();
    std::fs::write(dir.join("webhooks.json"), r#"["https://g/old"]"#).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = sock.clone();
        st.webhooks = super::load_webhooks(&sock);
    }
    let api = |req: serde_json::Value| super::api(&s, &req).unwrap();
    api(json!({"cmd": "add_webhook", "owner": "botA", "url": "https://a/1"}));
    api(
        json!({"cmd": "add_webhook", "owner": "botB", "url": "https://b/1", "headers": {"X-Key": "k"}}),
    );
    // botA の一覧に無い URL は消せず、botB と全体は残る
    assert!(
        super::api(
            &s,
            &json!({"cmd": "remove_webhook", "owner": "botA", "url": "https://b/1"})
        )
        .is_err()
    );
    assert!(
        super::api(
            &s,
            &json!({"cmd": "remove_webhook", "owner": "botA", "url": "https://g/old"})
        )
        .is_err()
    );
    let urls = |r: serde_json::Value| {
        r["webhooks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w["url"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        urls(api(json!({"cmd": "list_webhooks"}))),
        ["https://g/old"],
        "全体の登録が変わった"
    );
    assert_eq!(
        urls(api(json!({"cmd": "list_webhooks", "owner": "botA"}))),
        ["https://a/1"]
    );
    assert_eq!(
        urls(api(json!({"cmd": "list_webhooks", "owner": "botB"}))),
        ["https://b/1"]
    );
    // 全体の webhooks.json は配列のまま、owner 分は別ファイルに残り、再起動で読み戻せる
    let global: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("webhooks.json")).unwrap()).unwrap();
    assert!(global.is_array());
    let owners = super::load_owner_webhooks(&sock);
    assert_eq!(owners["botB"][0]["headers"]["X-Key"], "k");
    api(json!({"cmd": "remove_webhook", "owner": "botA", "url": "https://a/1"}));
    assert!(
        !super::load_owner_webhooks(&sock).contains_key("botA"),
        "空になった owner が残っている"
    );
    assert!(super::api(&s, &json!({"cmd": "list_webhooks", "owner": "a b"})).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn parse_webhook_accepts_url_or_object_and_rejects_injection() {
    use serde_json::json;
    assert_eq!(
        super::parse_webhook(&json!("https://a/x")).unwrap(),
        json!({"url": "https://a/x", "headers": {}})
    );
    assert!(super::parse_webhook(&json!({"url": "https://a", "headers": {"X-Key": "s"}})).is_ok());
    assert!(super::parse_webhook(&json!("ftp://a")).is_err());
    assert!(
        super::parse_webhook(&json!("https://a/\u{1b}[2J")).is_err(),
        "URL の制御文字を通した"
    );
    assert!(
        super::parse_webhook(&json!("https://a/ b")).is_err(),
        "URL の空白を通した"
    );
    // ログではヘッダーの値を伏せ、長い文字列を切る
    let b = super::brief(
        &json!({"add": {"url": "https://a", "headers": {"Authorization": "Bearer s3cret"}}, "text": "x".repeat(1000)}),
    );
    assert_eq!(b["add"]["headers"]["Authorization"], "<hidden>");
    assert!(!b.to_string().contains("s3cret") && b["text"].as_str().unwrap().chars().count() < 400);
    assert!(
        super::parse_webhook(&json!({"url": "https://a", "headers": {"X-Key": "a\r\nEvil: 1"}}))
            .is_err()
    );
    assert!(
        super::parse_webhook(&json!({"url": "https://a", "headers": {"Bad Name": "v"}})).is_err()
    );
}

#[test]
fn resume_command_uses_session_and_rejects_shell_metachars() {
    use super::resume_command as r;
    assert_eq!(
        r(Some("claude"), Some("ab-12"), None, true).as_deref(),
        Some("claude --resume ab-12")
    );
    assert_eq!(
        r(Some("codex"), Some("ab-12"), Some("--yolo"), true).as_deref(),
        Some("codex resume ab-12 -C . --yolo")
    );
    for args in ["-C project", "--cd project", "--cd=project"] {
        assert_eq!(
            r(Some("codex"), Some("ab-12"), Some(args), true).unwrap(),
            format!("codex resume ab-12 {args}")
        );
    }
    assert_eq!(
        r(Some("codex"), Some("ab-12"), None, false).as_deref(),
        Some("codex resume ab-12")
    );
    assert_eq!(r(Some("claude"), Some("x; rm -rf ~"), None, true), None);
    assert_eq!(r(Some("claude"), None, None, true), None);
    assert_eq!(r(None, Some("ab"), None, true), None);
    let a = super::agent_args;
    assert_eq!(
        a(Some("claude"), true, None).as_deref(),
        Some("--dangerously-skip-permissions")
    );
    assert_eq!(
        a(Some("codex"), true, Some("-m x")).as_deref(),
        Some("--dangerously-bypass-approvals-and-sandbox -m x")
    );
    assert_eq!(a(Some("claude"), false, Some("-c")).as_deref(), Some("-c"));
    assert_eq!(a(None, true, None), None);
}

/// 起動のオプションは、それを付けて起動したエージェントのもの。0.5.41 までの保存 (args_agent が無い) は権限フラグで見分ける
#[test]
fn saved_options_belong_to_the_agent_they_started() {
    let of = |v: serde_json::Value| super::args_agent(&v).map(str::to_string);
    let codex = "--dangerously-bypass-approvals-and-sandbox -m x";
    let claude = "--dangerously-skip-permissions";
    for (saved, want) in [
        (
            json!({"agent": "claude", "args": codex, "args_agent": "codex"}),
            "codex",
        ),
        (
            json!({"agent": "claude", "args": "-m x", "args_agent": "codex"}),
            "codex",
        ),
        (json!({"agent": "claude", "args": codex}), "codex"),
        (json!({"agent": "codex", "args": claude}), "claude"),
        (json!({"agent": "claude", "args": "--yolo"}), "copilot"),
        // 自分のものはそのまま
        (json!({"agent": "codex", "args": codex}), "codex"),
        (json!({"agent": "codex", "args": "--yolo"}), "codex"),
        (json!({"agent": "claude", "args": claude}), "claude"),
        (json!({"agent": "claude", "args": "-c"}), "claude"),
    ] {
        assert_eq!(of(saved.clone()).as_deref(), Some(want), "{saved}");
    }
}

/// codex を権限フラグ付きで開いたタブで claude に替えたら、一覧の yolo は消え、保存にも codex 向けと残る
#[cfg(unix)]
#[test]
fn switching_agents_drops_the_options_of_the_old_one() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("switch", &["a"]);
    let set = |agent: &str| {
        let mut st = super::lock(&s);
        st.tabs[0].agent = Some(agent.into());
        st.tabs[0].args = Some("--dangerously-bypass-approvals-and-sandbox".into());
        st.tabs[0].args_agent = Some("codex".into());
        (
            st.tab_json(0)["yolo"].clone(),
            super::snapshot(&st)["tabs"][0]["args_agent"].clone(),
        )
    };
    assert_eq!(set("codex"), (json!(true), json!("codex")));
    assert_eq!(set("claude"), (json!(false), json!("codex")));
    close_group_tabs(&s, &dir);
}

#[test]
fn unnumbered_menu_is_read_but_idle_prompt_is_not() {
    let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let trust = v(&[
        " Security guide",
        " ❯ No, exit",
        "   Yes, I trust this folder",
        " Enter to confirm · Esc to cancel",
    ]);
    let o = super::parse_options(&trust);
    assert_eq!(o.len(), 2);
    assert_eq!(o[1]["label"], "Yes, I trust this folder");
    assert_eq!(o[0]["selected"], true);
    assert_eq!(o[0]["numbered"], false);
    let idle = v(&[
        "────────",
        "❯ 途中まで打った文",
        "────────",
        "  ? for shortcuts",
    ]);
    assert!(super::parse_options(&idle).is_empty());
}

#[test]
fn parse_options_takes_last_numbered_block() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let lines: Vec<String> = [
        "1. 前回の回答中の箇条書き",
        "2. これも無視される",
        " Do you want to proceed?",
        " ❯ 1. Yes",
        "   2. Yes, and don't ask again",
        "   3. No, and tell Claude what to do differently (esc)",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let o = super::parse_options(&lines);
    assert_eq!(o.len(), 3);
    assert_eq!(o[0]["label"], "Yes");
    assert_eq!(o[0]["selected"], true);
    assert_eq!(o[2]["n"], 3);
    assert_eq!(o[1]["selected"], false);
    assert_eq!(super::yes_choice(&o), Some(0));
    // 質問など Yes / No 以外が混じる選択肢は選ばない
    let q: Vec<String> = [" ❯ 1. 赤", "   2. No"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(super::yes_choice(&super::parse_options(&q)), None);
    let codex: Vec<String> = [
        " › 1. Yes, proceed (y)",
        "   2. No, and tell Codex what to do differently (esc)",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(super::yes_choice(&super::parse_options(&codex)), Some(0));
}

/// エージェントが中で起動した別の会話 (claude -p など) のフックは、タブの状態にも回答にも混ぜない。
/// 混ざると、作業中なのに get_answer が待たずに返り、別の会話の回答が完了として通知される
#[test]
fn hooks_from_another_session_in_the_tab_are_ignored() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-nested-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let api = |req: serde_json::Value| super::api(&s, &req);
    let id = api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""})).unwrap()["tab"]["legacy_id"].as_u64().unwrap();
    let hook = |event: &str, session: &str, extra: serde_json::Value| {
        let mut p = json!({"hook_event_name": event, "session_id": session});
        p.as_object_mut()
            .unwrap()
            .extend(extra.as_object().cloned().unwrap_or_default());
        api(json!({"cmd": "hook", "agent": "claude", "tab": id, "payload": p})).unwrap()
    };
    let now = || {
        let st = super::lock(&s);
        let t = &st.tabs[0];
        (
            t.state,
            t.agent.clone(),
            t.answer_seq,
            t.answer.clone(),
            t.session.clone(),
        )
    };
    let main = |state, seq, answer: Option<&str>| {
        (
            state,
            Some("claude".to_string()),
            seq,
            answer.map(str::to_string),
            Some("main".to_string()),
        )
    };
    hook("SessionStart", "main", json!({}));
    hook("UserPromptSubmit", "main", json!({}));
    // 中で起動した会話が始まって答えて終わっても、タブは作業中のまま
    hook("SessionEnd", "other", json!({"reason": "other"}));
    assert_eq!(now(), main(Some("working"), 0, None));
    hook("SessionStart", "nested", json!({}));
    hook("UserPromptSubmit", "nested", json!({}));
    hook(
        "Stop",
        "nested",
        json!({"last_assistant_message": "中の回答"}),
    );
    hook("SessionEnd", "nested", json!({"reason": "other"}));
    assert_eq!(now(), main(Some("working"), 0, None));
    // 待っている get_answer も返らない (時間切れまで待つ)
    let r = api(json!({"cmd": "get_answer", "tab": id, "timeout_ms": 50})).unwrap();
    assert_eq!(
        (r["state"].as_str(), r["timed_out"].as_bool()),
        (Some("working"), Some(true))
    );
    hook(
        "Stop",
        "main",
        json!({"last_assistant_message": "本来の回答"}),
    );
    assert_eq!(now(), main(Some("done"), 1, Some("本来の回答")));
    // /clear は終了扱いにせず、次の会話の SessionStart で idle になる
    hook("SessionEnd", "main", json!({"reason": "clear"}));
    assert_eq!(
        (now().0, now().1.as_deref(), now().4),
        (Some("done"), Some("claude"), None)
    );
    hook("SessionStart", "cleared", json!({"source": "clear"}));
    assert_eq!(
        (now().0, now().4.as_deref()),
        (Some("idle"), Some("cleared"))
    );
    // SessionEnd 無しで落ちた後に起動し直した会話 (前面のプロセスが入れ替わっている) は受け入れる
    super::lock(&s).tabs[0].session_pgrp = Some(-1);
    hook("UserPromptSubmit", "restarted", json!({}));
    assert_eq!(
        now().4.as_deref(),
        Some("cleared"),
        "SessionStart 以外は受け入れない"
    );
    hook("SessionStart", "restarted", json!({}));
    assert_eq!(now().4.as_deref(), Some("restarted"));
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn events_mask_before_cutting_and_keep_ids() {
    let id = "abcd1234-ef56-7890-abcd-0123456789ab";
    let prefix = "あ".repeat(294);
    let secret = "abcdef0123456789".repeat(2);
    let path = std::env::temp_dir().join(format!("mdeck-private-events-{}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    let sock = path.join("t.sock");
    let input = json!({
        "id": id, "tab": {"id": id}, "session": id, "sessionId": id, "event_id": id,
        "seq": 123, "text": format!("{prefix} {secret}"),
        "items": [{"Password": "short", "access_token": ["first", "second"], "passwd": 123},
                  {"body": "Bearer short\nkeep this"}],
    });
    super::log_event(sock.to_str().unwrap(), "test", &input);
    let body = std::fs::read_to_string(path.join("events.log")).unwrap();
    std::fs::remove_dir_all(path).unwrap();
    let saved: serde_json::Value =
        serde_json::from_str(body.splitn(3, ' ').nth(2).unwrap()).unwrap();
    for key in ["id", "session", "sessionId", "event_id"] {
        assert_eq!(saved[key], id);
    }
    assert_eq!(saved["tab"]["id"], id);
    assert_eq!(saved["seq"], 123);
    assert_eq!(saved["text"], format!("{prefix} ***"));
    for key in ["Password", "access_token", "passwd"] {
        assert_eq!(saved["items"][0][key], "***");
    }
    assert_eq!(saved["items"][1]["body"], "Bearer ***\nkeep this");
    assert_eq!(input["items"][0]["Password"], "short");
}

#[cfg(unix)]
#[test]
fn privacy_rows_stop_and_resume_input_recording_without_restart() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("private-inputs", &["work"]);
    let api = |req: serde_json::Value| super::api(&s, &req).unwrap();
    let inputs = || api(json!({"cmd":"list_inputs"}));
    let press = |row| {
        let sel = super::menu_sel(&super::lock(&s), |r| *r == row);
        super::lock(&s).menu = Some(super::Menu::new(sel));
        super::menu_input(&s, b"\x1b[C");
        super::lock(&s).menu = None;
    };
    let typed = || super::input::flush(&s, &mut b"echo hello\r".to_vec());
    let defaults = super::lock(&s).alerts.clone();
    assert!(defaults.input_log && defaults.auto_update_check);
    press(super::Row::InputLog);
    press(super::Row::AutoUpdateCheck);
    let alerts = super::load_alerts(&super::lock(&s).sock);
    assert!(!alerts.input_log && !alerts.auto_update_check);
    assert!(super::lock(&s).next_update_check.is_none());
    typed();
    api(json!({"cmd":"send","tab":"work","text":"echo api","wait":false}));
    api(json!({"cmd":"press_keys","tab":"work","keys":"\u{1b}"}));
    assert!(!dir.join("logs").exists());
    assert_eq!(inputs(), json!({"ok":true,"inputs":[],"more":false}));
    // 書かなくても日付が変われば期限切れを消す。
    let sock = super::lock(&s).sock.clone();
    let log_dir = dir.join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let old = log_dir.join("inputs-2000-01-01.jsonl");
    let mut last_day = super::inputlog::day(0);
    std::fs::write(&old, "").unwrap();
    super::inputlog::prune_new_day(&sock, super::now_secs() as i64, &mut last_day);
    assert!(!old.exists());
    press(super::Row::InputLog);
    press(super::Row::AutoUpdateCheck);
    let alerts = super::load_alerts(&sock);
    assert!(alerts.input_log && alerts.auto_update_check);
    assert!(
        super::lock(&s)
            .next_update_check
            .is_some_and(|n| n <= std::time::Instant::now())
    );
    typed();
    press(super::Row::InputLog);
    typed();
    assert_eq!(inputs()["inputs"].as_array().unwrap().len(), 1);
    close_group_tabs(&s, &dir);
}

#[test]
fn privacy_options_survive_other_config_writes() {
    let dir = std::env::temp_dir().join(format!("mdeck-private-config-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("t.sock");
    let sock = sock.to_str().unwrap();
    let path = dir.join("config.json");
    std::fs::write(
        &path,
        r#"{"input_log":false,"auto_update_check":false,"future":{"mode":1}}"#,
    )
    .unwrap();
    let mut alerts = super::load_alerts(sock);
    alerts.links = false;
    super::save_alerts(sock, &alerts);
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(saved["input_log"], false);
    assert_eq!(saved["auto_update_check"], false);
    assert_eq!(saved["future"], json!({"mode":1}));
    assert_eq!(saved["links"], false);
}

#[test]
fn logs_mask_webhook_urls_and_plain_http_is_flagged() {
    let v = super::brief(
        &json!({"cmd": "add_webhook", "url": "https://example.com/hooks/secret-id-123", "headers": {"Authorization": "Bearer x"}}),
    );
    assert_eq!(
        v,
        json!({"cmd": "add_webhook", "url": "https://example.com/…", "headers": {"Authorization": "<hidden>"}})
    );
    assert_eq!(
        super::mask_url("https://user:pass@api.example.com/bot123:TOKEN/send?key=1"),
        "https://api.example.com/…"
    );
    assert!(super::plain_http("http://example.com/hook"));
    assert!(super::plain_http("http://localhost.example.com/hook"));
    for local in [
        "https://example.com/hook",
        "http://localhost:8080/hook",
        "http://127.0.0.1/hook",
        "http://[::1]:9/x",
        "http://localhost",
    ] {
        assert!(!super::plain_http(local), "{local}");
    }
}

#[test]
fn tiny_screens_draw_nothing_instead_of_panicking() {
    let mut st = super::State {
        sidebar: 24,
        prefix: true,
        ..Default::default()
    };
    st.usage = [Some(crate::usage::Week {
        used: 50.0,
        resets_at: super::now_secs() + 1000,
        window: crate::usage::WEEK,
    }); 5];
    for (cols, rows) in [
        (80, 0),
        (80, 1),
        (80, 3),
        (80, 5),
        (80, 6),
        (80, 9),
        (2, 30),
        (12, 30),
    ] {
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(cols, rows)).unwrap();
        t.draw(|f| super::draw(f, &st)).unwrap();
    }
}

/// 起動し直しで止めた前のエージェントの SessionEnd が、再開した会話の SessionStart の前後どちらに届いても、会話 ID を忘れない
#[test]
fn stale_session_end_after_restart_keeps_the_resumed_session() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-stale-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let api = |req: serde_json::Value| super::api(&s, &req);
    let id = api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""})).unwrap()["tab"]["legacy_id"].as_u64().unwrap();
    let hook = |event: &str, reason: &str| {
        api(json!({"cmd": "hook", "agent": "claude", "tab": id, "payload": {"hook_event_name": event, "session_id": "main", "reason": reason}})).unwrap()
    };
    let now = || {
        let st = super::lock(&s);
        (
            st.tabs[0].session.clone(),
            st.tabs[0].agent.clone(),
            st.tabs[0].starting,
            st.tabs[0].state,
        )
    };
    let kept = |starting, state| {
        (
            Some("main".to_string()),
            Some("claude".to_string()),
            starting,
            state,
        )
    };
    // restore が再開したタブ
    {
        let mut st = super::lock(&s);
        let t = &mut st.tabs[0];
        t.interrupted_choices = true;
        (t.session, t.agent, t.starting, t.restored) = (
            Some("main".into()),
            Some("claude".into()),
            true,
            Some(std::time::Instant::now()),
        );
    }
    hook("SessionEnd", "other");
    assert_eq!(
        now(),
        kept(true, None),
        "再開した会話が始まる前の SessionEnd で忘れた"
    );
    hook("SessionStart", "");
    hook("SessionEnd", "other");
    assert!(super::lock(&s).tabs[0].interrupted_choices);
    assert_eq!(
        now(),
        kept(false, Some("idle")),
        "再開した直後に届いた前のエージェントの SessionEnd で忘れた"
    );
    // しばらく経った後の終了と、利用者が終わらせたものは終了として扱う
    super::lock(&s).tabs[0].restored = std::time::Instant::now()
        .checked_sub(super::RESTORE_GRACE + std::time::Duration::from_secs(1));
    assert!(super::lock(&s).tabs[0].restored.is_some());
    hook("SessionEnd", "other");
    assert_eq!(now(), (None, None, false, None));
    assert!(!super::lock(&s).tabs[0].interrupted_choices);
    {
        let mut st = super::lock(&s);
        let t = &mut st.tabs[0];
        (t.session, t.agent, t.restored) = (
            Some("main".into()),
            Some("claude".into()),
            Some(std::time::Instant::now()),
        );
    }
    hook("SessionEnd", "prompt_input_exit");
    assert_eq!(now(), (None, None, false, None));
    let _ = api(json!({"cmd": "close_tab", "tab": id}));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn webhooks_are_tested_one_at_a_time() {
    use std::io::{Read, Write};
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-testbtn-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    // 何も待ち受けていないポート
    let dead = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let api = |req: serde_json::Value| super::api(&s, &req).unwrap();
    let a_addr = srv.local_addr().unwrap();
    api(json!({"cmd": "add_webhook", "owner": "botA", "url": format!("http://{a_addr}/id-a")}));
    api(json!({"cmd": "add_webhook", "owner": "botB", "url": format!("http://{dead}/id-b")}));
    let t = std::thread::spawn(move || {
        let (mut c, _) = srv.accept().unwrap();
        let mut got = Vec::new();
        let mut buf = [0u8; 4096];
        while !String::from_utf8_lossy(&got).contains("Test notification") {
            let n = c.read(&mut buf).unwrap();
            got.extend_from_slice(&buf[..n]);
        }
        let _ = c.write_all(
            b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        String::from_utf8_lossy(&got).into_owned()
    });
    // 選んだ通知先 (botA) だけに送る。botB には送らない
    let lines = super::test_one_webhook(&s, "botA", &format!("http://{a_addr}/id-a"));
    assert!(
        t.join().unwrap().contains(r#""event":"test""#),
        "event: test で送っていない"
    );
    assert_eq!(lines[0], "Test sent to botA (event: test)");
    assert!(
        lines[1].starts_with("ok  HTTP 204  http://127.0.0.1:"),
        "{lines:?}"
    );
    assert!(!lines.join(" ").contains("id-a"), "URL を伏せていない");
    let lines = super::test_one_webhook(&s, "botB", &format!("http://{dead}/id-b"));
    assert!(
        lines[1].starts_with("failed  ") && lines[1].contains("curl"),
        "{lines:?}"
    );
    // 登録していない URL は送らずに断る。url を渡さない今までの呼び方はそのまま
    let r = super::api(
        &s,
        &json!({"cmd": "test_webhooks", "owner": "botA", "url": "http://127.0.0.1:9/other"}),
    );
    assert!(r.unwrap_err().contains("not_found"));
    // 設定の並び: 通知の下にテストの行がある (通知先のテストは各行のボタン)
    let st = super::lock(&s);
    let rows = super::menu_choices(&st);
    let at = |r: super::Row| rows.iter().position(|x| *x == r).unwrap();
    assert_eq!(at(super::Row::TestAlert), at(super::Row::Quiet) + 1);
    drop(st);
    let _ = std::fs::remove_dir_all(dir);
}

/// codex のフックは環境変数のタブ番号を当てにせず、会話 ID と cwd からタブを決める
#[test]
fn codex_hooks_find_their_tab_by_session_and_cwd() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-codex-{}", std::process::id()));
    super::lock(&s).cols = 100;
    super::lock(&s).rows = 30;
    let (da, db) = (dir.join("a"), dir.join("b"));
    std::fs::create_dir_all(&da).unwrap();
    std::fs::create_dir_all(&db).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let api = |req: serde_json::Value| super::api(&s, &req).unwrap();
    let open = |d: &std::path::Path| {
        api(json!({"cmd": "open_tab", "cwd": d.to_str().unwrap(), "run": ""}))["tab"]["legacy_id"]
            .as_u64()
            .unwrap() as u32
    };
    let (a, b, shell) = (open(&da), open(&db), open(&da));
    // a と b の前面で codex が動いている (shell は同じ cwd だが codex ではない)
    let codex_runs = |ids: &[u32]| {
        let st = super::lock(&s);
        for t in st.tabs.iter().filter(|t| ids.contains(&t.id)) {
            t.fg.set((Some("codex"), Some(std::time::Instant::now())));
        }
        for t in st.tabs.iter().filter(|t| !ids.contains(&t.id)) {
            t.fg.set((None, Some(std::time::Instant::now())));
        }
    };
    let hook = |tab: &str, event: &str, session: &str, cwd: &std::path::Path| {
        codex_runs(&[a, b]);
        api(
            json!({"cmd": "hook", "agent": "codex", "tab": tab, "payload": {"hook_event_name": event, "session_id": session, "cwd": cwd.to_str().unwrap(), "last_assistant_message": "PONG"}}),
        )
    };
    let now = |id: u32| {
        let mut st = super::lock(&s);
        let t = st.tab(id).unwrap();
        (
            t.agent.clone(),
            t.state,
            t.session.clone(),
            t.answer.clone(),
        )
    };
    // 環境変数は別のタブ (a) を指しているが、cwd が b のものなので b に入る
    hook(&a.to_string(), "SessionStart", "s-b", &db);
    assert_eq!(
        now(b),
        (Some("codex".into()), Some("idle"), Some("s-b".into()), None)
    );
    assert_eq!(now(a).0, None, "環境変数のタブ番号を信じた");
    // 最初の指示を送った後に届く SessionStart で、作業中を idle に戻さない
    super::lock(&s).tab(b).unwrap().session = None;
    super::set_state(&s, &mut super::lock(&s), b, Some("working"));
    hook("", "SessionStart", "s-b", &db);
    assert_eq!((now(b).1, now(b).2), (Some("working"), Some("s-b".into())));
    // 番号が空でも、会話 ID で同じタブに入る
    hook("", "Stop", "s-b", &db);
    assert_eq!((now(b).1, now(b).3), (Some("done"), Some("PONG".into())));
    hook("", "SessionStart", "s-a", &da);
    assert_eq!(
        (now(a).2, now(shell).0),
        (Some("s-a".into()), None),
        "codex の動いていないタブに入れた"
    );
    // どのタブにも当たらない会話 (MornDeck の外の codex) は無視する
    let r = hook("", "Stop", "outside", &dir);
    assert!(r["ignored"].is_string(), "{r}");
    // しばらく打ち込んでいないタブには、同じ cwd で始まった外の会話 (デスクトップアプリなど) を結び付けない
    let old = std::time::Instant::now()
        .checked_sub(super::CODEX_BIND + std::time::Duration::from_secs(1));
    assert!(old.is_some());
    super::lock(&s).tab(b).unwrap().typed = old;
    let r = hook("", "SessionStart", "outside-b", &db);
    assert!(
        r["ignored"].is_string() && now(b).2 == Some("s-b".into()),
        "打ち込んでいないタブの会話を外の会話に付け替えた: {r}"
    );
    super::lock(&s).tab(b).unwrap().typed = Some(std::time::Instant::now());
    // 同じタブで始めた新しい会話は SessionStart で入れ替わる
    hook("", "SessionStart", "s-b2", &db);
    assert_eq!(now(b).2, Some("s-b2".into()));
    // 会話の決まっていないタブに、会話の始まり以外 (Stop など) は結び付けない
    let c = open(&db);
    codex_runs(&[a, b, c]);
    let r = api(
        json!({"cmd": "hook", "agent": "codex", "tab": "", "payload": {"hook_event_name": "Stop", "session_id": "outside-c", "cwd": db.to_str().unwrap(), "last_assistant_message": "x"}}),
    );
    assert!(r["ignored"].is_string() && now(c).0.is_none(), "{r}");
    // 同じ cwd の、会話の決まっていない 2 つのタブでは、環境変数の番号 (c) ではなく最後に打ち込んだタブ (d) に入る
    let d = open(&db);
    super::lock(&s).tab(c).unwrap().typed =
        std::time::Instant::now().checked_sub(std::time::Duration::from_secs(5));
    codex_runs(&[a, b, c, d]);
    api(
        json!({"cmd": "hook", "agent": "codex", "tab": c.to_string(), "payload": {"hook_event_name": "SessionStart", "session_id": "s-d", "cwd": db.to_str().unwrap()}}),
    );
    assert_eq!((now(d).2, now(c).2), (Some("s-d".into()), None));
    let v = api(json!({"cmd": "version"}));
    assert!(
        v["received"]["codex"]["n"].as_u64() > Some(0)
            && v["received"]["codex"]["ignored"].as_u64() > Some(0),
        "{v}"
    );
    // /clear 自体に Stop は来ない。入力欄が落ち着いたら次の会話を受け付ける。
    codex_runs(&[a, b]);
    let r = api(json!({"cmd":"send", "tab": b, "text":"/clear", "wait":false}));
    assert_eq!(r["tab"]["state"], "starting");
    {
        let mut st = super::lock(&s);
        let t = st.tab(b).unwrap();
        assert!(t.session.is_none() && t.answer.is_none());
        t.parser
            .advance(&mut t.term, "\x1b[2J\x1b[H› Ask".as_bytes());
        super::settle_codex(&s, &mut st, b);
        st.tab(b).unwrap().codex_prompt.as_mut().unwrap().0 -= std::time::Duration::from_secs(2);
        super::settle_codex(&s, &mut st, b);
    }
    assert_eq!(api(json!({"cmd":"get_answer","tab":b}))["state"], "idle");
    hook("", "UserPromptSubmit", "s-b3", &db);
    hook("", "Stop", "s-b3", &db);
    assert_eq!((now(b).1, now(b).2), (Some("done"), Some("s-b3".into())));
    for id in [a, b, shell, c, d] {
        let _ = api(json!({"cmd": "close_tab", "tab": id}));
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// 送った指示の表示 (❯ で始まり、折り返しが同じ列に並ぶ) を選択肢として読まない。待ちの間は前の回答を返さない
#[test]
fn prompt_echo_is_not_a_menu_and_waiting_hides_the_old_answer() {
    let lines = |s: &str| s.lines().map(str::to_string).collect::<Vec<_>>();
    let echo = lines(
        "❯ Use the AskUserQuestion tool to ask me to pick\n  between the options Apple and Banana, then reply with\n  only the option I picked.\n\n⏺ Banana\n\n────────────\n❯ \n────────────\n  ? for shortcuts",
    );
    assert!(
        super::parse_options(&echo).is_empty(),
        "{:?}",
        super::parse_options(&echo)
    );
    let menu = lines(
        " Quick safety check\n\n ❯ No, exit\n   Yes, I trust this folder\n\n Enter to confirm · Esc to cancel",
    );
    assert_eq!(super::parse_options(&menu).len(), 2);

    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-shape-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let api = |req: serde_json::Value| super::api(&s, &req).unwrap();
    let id = api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""}))["tab"]["legacy_id"]
        .as_u64()
        .unwrap();
    let hook = |event: &str| {
        api(
            json!({"cmd": "hook", "agent": "claude", "tab": id, "payload": {"hook_event_name": event, "session_id": "m", "last_assistant_message": "PONG"}}),
        )
    };
    hook("SessionStart");
    hook("Stop");
    assert_eq!(
        api(json!({"cmd": "get_answer", "tab": id}))["answer"],
        "PONG"
    );
    hook("PermissionRequest");
    let r = api(json!({"cmd": "get_answer", "tab": id}));
    assert_eq!(
        (
            r["state"].as_str(),
            r["answer"].is_null(),
            r["seq"].as_u64()
        ),
        (Some("waiting"), true, Some(1)),
        "{r}"
    );
    // 質問で止まっているタブには force 無しで打ち込まず、今の質問と選択肢を付けて断る
    let r = api(json!({"cmd": "send", "tab": id, "text": "hello", "wait": false}));
    assert_eq!(
        (
            r["ok"].as_bool(),
            r["error"]["code"].as_str(),
            r["state"].as_str()
        ),
        (Some(false), Some("tab_waiting"), Some("waiting")),
        "{r}"
    );
    assert!(r["options"].is_array() && r["question"].is_object(), "{r}");
    assert!(
        !super::screen_lines(&super::lock(&s).tabs[0].term)
            .join(" ")
            .contains("hello"),
        "断ったのに打ち込んだ"
    );
    let r = api(json!({"cmd": "send", "tab": id, "text": "hello", "wait": false, "force": true}));
    assert_eq!(r["ok"], true, "{r}");
    let _ = api(json!({"cmd": "close_tab", "tab": id}));
    let _ = std::fs::remove_dir_all(dir);
}

/// 呼んだ側のタブ (caller) には、force 無しで打ち込まない・閉じない。一覧では self が付く
#[test]
fn caller_tab_is_protected_from_itself() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-self-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let api = |req: serde_json::Value| super::api(&s, &req);
    let open = || {
        api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": "", "owner": "bot"}))
            .unwrap()["tab"]["legacy_id"]
            .as_u64()
            .unwrap()
    };
    let (me, other) = (open(), open());
    let code = |r: Result<serde_json::Value, String>| {
        super::err_json(&r.unwrap_err())["error"]["code"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let tabs = api(json!({"cmd": "list_tabs", "caller": me})).unwrap();
    assert_eq!(
        (
            tabs["tabs"][0]["self"].as_bool(),
            tabs["tabs"][1]["self"].as_bool()
        ),
        (Some(true), None)
    );
    for cmd in [
        json!({"cmd": "send", "text": "x"}),
        json!({"cmd": "press_keys", "keys": "x"}),
        json!({"cmd": "choose", "n": 1}),
        json!({"cmd": "close_tab"}),
    ] {
        let mut req = cmd.clone();
        req["tab"] = json!(me);
        req["caller"] = json!(me);
        assert_eq!(code(api(req)), "self_tab", "{cmd}");
    }
    // caller の無い呼び出し (古いクライアントや人の操作) と、ほかのタブへは今までどおり
    assert!(api(json!({"cmd": "press_keys", "tab": me, "keys": " "})).is_ok());
    assert!(api(json!({"cmd": "press_keys", "tab": other, "keys": " ", "caller": me})).is_ok());
    assert!(
        api(json!({"cmd": "press_keys", "tab": me, "keys": " ", "caller": me, "force": true}))
            .is_ok()
    );
    // owner でまとめて閉じても、自分のタブは残る
    let (u_other, u_me) = (uid_of(&s, other as u32), uid_of(&s, me as u32));
    let r = api(json!({"cmd": "close_tab", "owner": "bot", "caller": me})).unwrap();
    assert_eq!(
        (r["closed"].clone(), r["skipped_self"].clone()),
        (json!([u_other]), json!([u_me]))
    );
    let _ = api(json!({"cmd": "close_tab", "tab": me}));
    let _ = std::fs::remove_dir_all(dir);
}

/// settings.json とプラグインの両方から同じフックが届いても、状態・回答・seq・通知は 1 回。同じ経路から続けて届いたものは別のイベント
#[test]
fn hooks_from_settings_and_plugin_count_once() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-dup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let api = |req: serde_json::Value| super::api(&s, &req).unwrap();
    let id = api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""}))["tab"]["legacy_id"]
        .as_u64()
        .unwrap();
    // 流れたイベント (subscribe と webhook に出るもの) を数える
    let (tx, rx) = std::sync::mpsc::channel();
    super::lock(&s).subs.push(tx);
    let hook = |via: Option<&str>, event: &str, msg: &str| {
        let mut req = json!({"cmd": "hook", "agent": "claude", "tab": id, "payload": {"hook_event_name": event, "session_id": "m", "last_assistant_message": msg}});
        if let Some(v) = via {
            req["via"] = json!(v);
        }
        api(req)
    };
    let seq = || super::lock(&s).tabs[0].answer_seq;
    for via in [None, Some("plugin")] {
        hook(via, "SessionStart", "");
    }
    for via in [None, Some("plugin")] {
        hook(via, "UserPromptSubmit", "");
    }
    // プラグインのほうが先に届いても同じ
    let r = hook(Some("plugin"), "Stop", "PONG");
    assert!(r["ignored"].is_null(), "{r}");
    let r = hook(None, "Stop", "PONG");
    assert_eq!(r["ignored"], "duplicate from another hook source");
    assert_eq!(seq(), 1, "1 回の完了を 2 回数えた");
    let done: Vec<serde_json::Value> = rx
        .try_iter()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(&l).ok())
        .filter(|e| e["event"] == "state" && e["state"] == "done")
        .collect();
    assert_eq!(done.len(), 1, "done の通知が二重: {done:?}");
    // 同じ経路から同じ中身が続けて届いたら、別の完了として数える
    hook(None, "UserPromptSubmit", "");
    hook(None, "Stop", "PONG");
    hook(None, "UserPromptSubmit", "");
    hook(None, "Stop", "PONG");
    assert_eq!(seq(), 3);
    // フックが届いたタブは「no hooks」の対象にならない
    {
        let mut st = super::lock(&s);
        let t = &mut st.tabs[0];
        t.fg_since
            .set(std::time::Instant::now().checked_sub(std::time::Duration::from_secs(60)));
        t.fg.set((Some("claude"), Some(std::time::Instant::now())));
        assert_eq!(super::silent(t), None);
        t.hooked = false;
        assert_eq!(super::silent(t), Some("claude"));
        // codex は最初の指示までフックを送らないので「no hooks」にしない
        t.fg.set((Some("codex"), Some(std::time::Instant::now())));
        assert_eq!(super::silent(t), None);
        t.fg.set((Some("claude"), Some(std::time::Instant::now())));
    }
    let v = api(json!({"cmd": "version"}));
    assert_eq!(v["silent_tabs"][0]["agent"], "claude", "{v}");
    let _ = api(json!({"cmd": "close_tab", "tab": id}));
    let _ = std::fs::remove_dir_all(dir);
}

/// AutoYes のタブには、状態のラベルと名前の間に » が付く (状態の表示とは重ならない)
#[test]
fn auto_yes_tabs_are_marked_in_the_sidebar() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-aymark-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        (st.cols, st.rows, st.sidebar) = (80, 20, 24);
    }
    let api = |req: serde_json::Value| super::api(&s, &req).unwrap();
    let open = |name: &str, yes: bool| {
        api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": "", "name": name, "auto_yes": yes}))["tab"]["legacy_id"].as_u64().unwrap()
    };
    let (a, _b) = (open("auto", true), open("plain", false));
    api(
        json!({"cmd": "hook", "agent": "claude", "tab": a, "payload": {"hook_event_name": "SessionStart", "session_id": "m"}}),
    );
    let rows = || {
        let st = super::lock(&s);
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 20)).unwrap();
        t.draw(|f| super::draw(f, &st)).unwrap();
        let b = t.backend().buffer().clone();
        (0..20)
            .map(|y| {
                (0..24)
                    .map(|x| b[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
    };
    let r = rows();
    let auto = r.iter().find(|l| l.contains("auto")).unwrap();
    let plain = r.iter().find(|l| l.contains("plain")).unwrap();
    assert!(auto.contains("idle    »auto"), "{auto:?}");
    assert!(!plain.contains('»'), "{plain:?}");
    let _ = std::fs::remove_dir_all(dir);
    kill_tabs(&s);
}

/// 選んでいるタブ・カーソル・ホバーの塗りは、サイドバーの境目の線の手前で止まる (幅・AutoYes・状態の有無によらず)
#[test]
fn row_highlight_stops_before_the_sidebar_border() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-border-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let api = |req: serde_json::Value| super::api(&s, &req).unwrap();
    let open = |name: &str, yes: bool| {
        api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": "", "name": name, "auto_yes": yes}))["tab"]["legacy_id"].as_u64().unwrap()
    };
    let a = open("a-very-long-tab-name-here", true);
    open("plain", false);
    api(
        json!({"cmd": "hook", "agent": "claude", "tab": a, "payload": {"hook_event_name": "SessionStart", "session_id": "m"}}),
    );
    for width in [12u16, 24, 40] {
        for (prefix, active) in [(false, 0), (true, 0), (true, 1)] {
            let mut st = super::lock(&s);
            (st.cols, st.rows, st.sidebar, st.active, st.prefix) = (100, 20, width, active, prefix);
            st.cursor = super::CUR_TABS + active;
            st.hover = Some(super::CUR_CONFIG);
            let mut t =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 20)).unwrap();
            t.draw(|f| super::draw(f, &st)).unwrap();
            let b = t.backend().buffer();
            for y in 0..20 {
                let c = &b[(width - 1, y)];
                // F12 の操作中は画面の上下の端に枠 (と黄色の見出し・操作の行) が重なる
                if prefix && !(1..19).contains(&y) {
                    continue;
                }
                assert!(
                    matches!(c.symbol(), "│" | "┤"),
                    "width {width} y {y}: {:?}",
                    c.symbol()
                );
                assert_eq!(
                    c.bg,
                    ratatui::style::Color::Reset,
                    "width {width} prefix {prefix} y {y}: the row fill crosses the border"
                );
                assert!(
                    !c.modifier.contains(ratatui::style::Modifier::BOLD),
                    "width {width} y {y}: the row style reaches the border"
                );
            }
            // 塗りは線の手前の列までは届いている (縮めすぎていない)
            assert_ne!(
                b[(width - 2, super::rows(width).2 + active as u16)].bg,
                ratatui::style::Color::Reset,
                "width {width}: the selected row is not filled"
            );
        }
    }
    let _ = std::fs::remove_dir_all(dir);
    kill_tabs(&s);
}

/// タブのメニューの説明は 80 桁・既定のサイドバー (箱の中 42 桁) で切れない
#[test]
fn session_help_fits_80_columns() {
    use super::SessionItem::*;
    for i in [Name, Dest, AutoYes, Close, Done, KeepOpen, ConfirmClose] {
        let h = super::session_help(&i);
        assert!(h.chars().count() <= 42, "{h}");
    }
}

/// codex の Computer Use の許可 (「Field 1/1」の確認) は PermissionRequest のフックが来ない。
/// 画面で見つけて waiting にし、question と options の付いた choices を出す。自動 Yes のタブでは「1. Allow」(今回だけ) を選ぶ
// sh・stty・cat を使う
#[cfg(unix)]
#[test]
fn codex_field_prompt_waits_and_auto_yes_allows_once() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let screen = [
        "  Field 1/1",
        "  Allow Computer Use to use \"Camo Studio\"?",
        "  App: Camo Studio",
        "  › 1. Allow                   Run the tool and continue",
        "    2. Allow for this session  Run the tool and remember this choice for this session",
        "    3. Always allow            Run the tool and remember this choice for future tool calls",
        "    4. Cancel                  Cancel this tool call",
        "  enter to submit | esc to cancel",
    ];
    let lines: Vec<String> = screen.iter().map(|s| s.to_string()).collect();
    let (q, details) = super::field_prompt(&lines).unwrap();
    assert_eq!(q, "Allow Computer Use to use \"Camo Studio\"?");
    assert_eq!(details, vec!["App: Camo Studio"]);
    let o = super::parse_options(&lines);
    assert_eq!(o.len(), 4);
    assert_eq!(super::yes_choice(&o), Some(0), "1. Allow を選ばない");
    // ↑↓ で動かして未確定になると「Field 1/1 (1 required unanswered)」になる。質問や補足が折り返しても拾う
    let mut moved = lines.clone();
    moved[0] = "  Field 1/1 (1 required unanswered)".into();
    for k in 0..6 {
        moved.insert(3, format!("  wrapped detail {k}"));
    }
    assert_eq!(super::field_prompt(&moved).unwrap().0, q);
    // 選択肢が Field の行より上にあるもの (貼った画面の写しなど) と、後ろに出力が続くものは確認とみなさない
    let mut above = lines[3..7].to_vec();
    above.extend(lines[..3].iter().cloned());
    assert!(super::field_prompt(&above).is_none());
    let mut more = lines.clone();
    more.extend((0..4).map(|k| format!("output {k}")));
    assert!(super::field_prompt(&more).is_none());
    // 覚える許可しか無いなら選ばない。Field の行が無いメニューは field_prompt の対象外
    let remember: Vec<String> = [
        " › 1. Allow for this session  x",
        "   2. Always allow  y",
        "   3. Cancel  z",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(super::yes_choice(&super::parse_options(&remember)), None);
    assert!(super::field_prompt(&remember).is_none());

    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-field-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("codex")).unwrap();
    // 前面のプロセスを codex と見せる (…/codex/cat)
    let cat = dir.join("codex").join("cat");
    std::fs::copy("/bin/cat", &cat).unwrap();
    // macOS では、コピーした系の実行ファイルは署名が合わず止められるので、署名し直す
    #[cfg(target_os = "macos")]
    assert!(
        std::process::Command::new("/usr/bin/codesign")
            .args(["-s", "-", "-f"])
            .arg(&cat)
            .output()
            .unwrap()
            .status
            .success()
    );
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        st.cols = 120;
        st.rows = 30;
        st.sidebar = 24;
    }
    let body: String = screen.iter().map(|l| format!("{l}\\r\\n")).collect();
    let open = |name: &str| {
        let out = dir.join(format!("{name}.txt"));
        let run = format!(
            "stty raw -echo; printf '{}'; exec '{}' > '{}'",
            body,
            cat.display(),
            out.display()
        );
        let id = super::api(
            &s,
            &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": run, "name": name}),
        )
        .unwrap()["tab"]["legacy_id"]
            .as_u64()
            .unwrap() as u32;
        (id, out)
    };
    let (ask, _) = open("ask");
    let (yes, yes_out) = open("yes");
    let ready = |id: u32| {
        let st = super::lock(&s);
        let t = st.tabs.iter().find(|t| t.id == id).unwrap();
        super::cached_fg_agent(t) == Some("codex")
            && super::field_prompt(&super::screen_lines(&t.term)).is_some()
    };
    for _ in 0..50 {
        if ready(ask) && ready(yes) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    {
        let mut st = super::lock(&s);
        for t in st.tabs.iter_mut() {
            t.agent = Some("codex".into());
            t.state = Some("working");
            t.auto_yes = t.id == yes;
        }
    }
    let s2 = s.clone();
    std::thread::spawn(move || super::auto_yes_loop(s2));
    let typed = (0..40).find_map(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        std::fs::read(&yes_out).ok().filter(|b| !b.is_empty())
    });
    assert_eq!(
        typed.as_deref().map(|b| b[0]),
        Some(b'1'),
        "1. Allow を選ばない"
    );
    let answer = super::api(&s, &json!({"cmd": "get_answer", "tab": "ask"})).unwrap();
    assert_eq!(answer["state"], "waiting", "{answer}");
    assert_eq!(
        answer["question"]["prompt"],
        "Allow Computer Use to use \"Camo Studio\"?"
    );
    assert_eq!(answer["options"].as_array().unwrap().len(), 4);
    assert_ne!(
        super::lock(&s)
            .tabs
            .iter()
            .find(|t| t.id == yes)
            .unwrap()
            .state,
        Some("waiting"),
        "自動 Yes のタブを waiting にした"
    );
    // choices の通知 (webhook と同じもの) が question 付きで出る
    let log = (0..20)
        .find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let l = std::fs::read_to_string(dir.join("events.log")).unwrap_or_default();
            l.contains("\"event\":\"choices\"").then_some(l)
        })
        .unwrap_or_default();
    assert!(
        log.lines().any(|l| l.contains("\"event\":\"choices\"")
            && l.contains("Camo Studio")
            && l.contains("Allow for this session")),
        "choices が出ない: {log}"
    );
    // タブの cat は入力を待ち続けるので止める (端末を残すと、並んで走る他のテストが openpty できなくなる)
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Linux で node などが動かしているスクリプトからエージェントを見分ける。関係の無いパスや引数は取り違えない
#[cfg(target_os = "linux")]
#[test]
fn node_scripts_are_matched_by_package_or_file_name() {
    let f = |exe: &str, args: &[&str]| super::agent_of_script(exe, args);
    assert_eq!(
        f(
            "/usr/bin/node",
            &["node", "/usr/lib/node_modules/@github/copilot/index.js"]
        ),
        Some("copilot")
    );
    assert_eq!(
        f(
            "/usr/bin/node",
            &["node", "--no-warnings", "/home/u/.npm/bin/claude"]
        ),
        Some("claude")
    );
    assert_eq!(
        f(
            "/home/u/.nvm/versions/node/v22/bin/node",
            &["node", "/x/lib/node_modules/@openai/codex/bin/codex.js"]
        ),
        Some("codex")
    );
    // node 以外は見ない。node でも関係の無いスクリプトは見ない
    assert_eq!(
        f(
            "/usr/bin/git",
            &["git", "clone", "https://github.com/openai/codex"]
        ),
        None
    );
    assert_eq!(
        f("/usr/bin/vim", &["vim", "/home/u/work/claude/x.md"]),
        None
    );
    assert_eq!(
        f("/usr/bin/node", &["node", "/home/u/claude/server.js"]),
        None
    );
}

/// テストで開いたタブのプロセスを止める。残すと端末 (pty) が尽き、並んで走る他のテストが openpty できなくなる
fn kill_tabs(s: &super::Shared) {
    for t in super::lock(s).tabs.iter() {
        if let Some(pid) = t.child.process_id() {
            let _ = std::process::Command::new("kill")
                .arg(pid.to_string())
                .status();
        }
    }
}

#[test]
fn login_expiry_is_auth_required_and_alerts_once_until_an_answer() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-auth-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let api = |req: serde_json::Value| super::api(&s, &req).unwrap();
    let id = api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""}))["tab"]["legacy_id"]
        .as_u64()
        .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    super::lock(&s).subs.push(tx);
    let hook = |event: &str, error: &str, msg: &str| {
        api(
            json!({"cmd": "hook", "agent": "claude", "tab": id, "payload": {"hook_event_name": event, "session_id": "a", "error": error, "last_assistant_message": msg}}),
        )
    };
    // 流れた auth_required の state イベントの数
    let auth_events = || {
        rx.try_iter()
            .filter(|e| {
                e.contains(r#""state":"auth_required""#) && e.contains(r#""event":"state""#)
            })
            .count()
    };
    let alerts = || super::AUTH_ALERTS.load(std::sync::atomic::Ordering::Relaxed);
    let before = alerts();
    hook("SessionStart", "", "");
    hook("UserPromptSubmit", "", "");
    // claude の実際の文 (ログイン切れの会話に残っていたもの)
    hook(
        "StopFailure",
        "authentication_failed",
        "Login expired · Please run /login",
    );
    let tab = &api(json!({"cmd": "list_tabs"}))["tabs"][0];
    assert_eq!(tab["state"], "auth_required", "{tab}");
    let w = super::turn_json(&super::lock(&s), 0, false);
    assert_eq!(w["state"], "auth_required", "{w}");
    assert_eq!(
        w["question"]["message"], "Login expired · Please run /login",
        "{w}"
    );
    assert!(w["answer"].is_null(), "{w}");
    assert_eq!(auth_events(), 1);
    assert_eq!(alerts() - before, 1);
    // 止まったタブへ依頼が届くたびには知らせない
    hook("UserPromptSubmit", "", "");
    hook(
        "StopFailure",
        "authentication_failed",
        "Login expired · Please run /login",
    );
    assert_eq!(super::lock(&s).tabs[0].state, Some("auth_required"));
    assert_eq!(auth_events(), 0);
    assert_eq!(alerts() - before, 1);
    // 回答が届いた (ログインし直した) 後のログイン切れは、また知らせる
    hook("UserPromptSubmit", "", "");
    hook("Stop", "", "ok");
    hook("UserPromptSubmit", "", "");
    hook(
        "StopFailure",
        "authentication_failed",
        "Not logged in · Please run /login",
    );
    assert_eq!(auth_events(), 1);
    assert_eq!(alerts() - before, 2);
    // ログイン切れ以外の API エラーは working のまま固めず done にする
    hook("UserPromptSubmit", "", "");
    hook("StopFailure", "rate_limit", "API Error: Rate limited");
    {
        let st = super::lock(&s);
        assert_eq!(st.tabs[0].state, Some("done"));
        assert_eq!(
            st.tabs[0].answer.as_deref(),
            Some("API Error: Rate limited")
        );
    }
    // サイドバーの印
    assert_eq!(super::state_glyph(Some("auth_required")).2, "login");
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn login_expiry_on_screen_is_found_once_and_not_in_quotes() {
    let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // claude の会話の表示と、codex のエラーの行
    assert_eq!(
        super::auth_lines(&l(&[
            "> hi",
            "  ⎿  Login expired · Please run /login",
            "■ Your access token could not be refreshed because your refresh token has expired. Please log out and sign in again.",
        ]))
        .len(),
        2
    );
    // 回答の文中や箇条書きで引用したものは数えない
    assert!(
        super::auth_lines(&l(&[
            "⏺ claude は「Login expired · Please run /login」と出す",
            "- `Not logged in · Please run /login`",
            "  \"Invalid API key · \",",
        ]))
        .is_empty()
    );
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-authscr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        st.cols = 160;
        st.rows = 30;
    }
    let id = super::api(
        &s,
        &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""}),
    )
    .unwrap()["tab"]["legacy_id"]
        .as_u64()
        .unwrap() as u32;
    let show = |text: &str| {
        let mut st = super::lock(&s);
        let t = &mut st.tabs[0];
        t.parser.advance(&mut t.term, text.as_bytes());
    };
    let scan = || {
        let mut st = super::lock(&s);
        super::screen_auth(&s, &mut st);
        st.tabs[0].state
    };
    // エージェントの動いていないタブ (シェルでログを見ただけ) は見ない
    show("\x1b[2J\x1b[H■ Your access token could not be refreshed\r\n");
    assert_eq!(scan(), None);
    {
        let mut st = super::lock(&s);
        st.tabs[0].agent = Some("codex".into());
        st.tabs[0].auth_lines = 0;
        super::set_state(&s, &mut st, id, Some("working"));
    }
    assert_eq!(scan(), Some("auth_required"));
    // ログインし直して作業に戻った後も前のエラーは画面に残るが、増えなければ戻さない
    {
        let mut st = super::lock(&s);
        super::set_state(&s, &mut st, id, Some("working"));
    }
    assert_eq!(scan(), Some("working"));
    show("■ Your access token could not be refreshed\r\n");
    assert_eq!(scan(), Some("auth_required"));
    // ログインし直して画面が進み、エラーの行が下のほうから消えたら解除する
    show(&"ok\r\n".repeat(15));
    assert_eq!(scan(), Some("idle"));
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn urls_are_found_without_trailing_punctuation_or_japanese() {
    let f = |s: &str| {
        let v: Vec<char> = s.chars().collect();
        super::find_urls(&v)
            .into_iter()
            .map(|(a, b)| v[a..b].iter().collect::<String>())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        f("see https://a.example/x?y=1."),
        ["https://a.example/x?y=1"]
    );
    assert_eq!(
        f("(https://a.example/wiki/F_(x))"),
        ["https://a.example/wiki/F_(x)"]
    );
    assert_eq!(
        f("https://drop.example/abcを見て"),
        ["https://drop.example/abc"]
    );
    assert_eq!(
        f("<http://b.example> and https:// only"),
        ["http://b.example"]
    );
    assert!(f("no link here").is_empty());
}

/// エージェントが画面の幅で入れた改行だけをつなぐ。地の文は空白で、日本語は空白なしで、差分の続きは + を外して文字のままつなぐ。
/// 短い行の後、空行、箇条書きの前ではつながない
#[test]
fn agent_copy_joins_lines_wrapped_at_the_screen_width() {
    let cols = 40;
    let rows = |v: &[&str]| v.iter().map(|l| (l.to_string(), false)).collect::<Vec<_>>();
    let j = |v: &[&str]| super::join_wrapped(&v.join("\n"), &rows(v), cols);
    // 地の文 (32 列 + 次の語 7 列は 40 - 8 列に入らない)
    assert_eq!(
        j(&[
            "⏺ The quick brown fox jumps over",
            "  lazy dogs and keeps on running.",
            "",
            "  Short line.",
            "  - next item"
        ]),
        "⏺ The quick brown fox jumps over lazy dogs and keeps on running.\n\n  Short line.\n  - next item"
    );
    // 番号付きと ● の行の前ではつながない
    assert_eq!(
        j(&[
            "  1) The quick brown fox jumps over",
            "  2) lazy",
            "  ● the end of the list"
        ]),
        "  1) The quick brown fox jumps over\n  2) lazy\n  ● the end of the list"
    );
    assert_eq!(
        j(&["⏺ あいうえおかきくけこさしすせそたち", "  つてとなにぬねの"]),
        "⏺ あいうえおかきくけこさしすせそたちつてとなにぬねの"
    );
    assert_eq!(
        j(&[
            "  103 +let value = some_function(arg",
            "      +ument);",
            "  104  next"
        ]),
        "  103 +let value = some_function(argument);\n  104  next"
    );
    // 行の終わりまで選んだときの最後の改行は残す。端末の折り返しでつないだ行は 1 行として数える
    assert_eq!(
        super::join_wrapped(
            "⏺ The quick brown fox jumps over\n  lazy\n",
            &rows(&["⏺ The quick brown fox jumps over", "  lazy"]),
            cols
        ),
        "⏺ The quick brown fox jumps over lazy\n"
    );
    assert_eq!(
        super::join_wrapped(
            "aaaabbbb\nshort",
            &[
                ("aaaa".into(), true),
                ("bbbb".into(), false),
                ("short".into(), false)
            ],
            cols
        ),
        "aaaabbbb\nshort"
    );
}

/// エージェントのタブで選んだ文字は、画面の幅で入った改行をつないでコピーする
#[test]
fn agent_selection_joins_wrapped_lines() {
    use alacritty_terminal::index::{Column, Line, Point, Side};
    use alacritty_terminal::selection::{Selection, SelectionType};
    use alacritty_terminal::vte::ansi::Processor;
    let (cols, rows) = (40usize, 3usize);
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut term = alacritty_terminal::Term::new(
        alacritty_terminal::term::Config::default(),
        &alacritty_terminal::term::test::TermSize::new(cols, rows),
        super::Listener(tx),
    );
    let mut parser: Processor = Processor::new();
    parser.advance(
        &mut term,
        "⏺ The quick brown fox jumps over\r\n  lazy dogs.".as_bytes(),
    );
    let mut sel = Selection::new(
        SelectionType::Simple,
        Point::new(Line(0), Column(2)),
        Side::Left,
    );
    sel.update(Point::new(Line(1), Column(11)), Side::Right);
    term.selection = Some(sel);
    assert_eq!(
        super::agent_selection(&term).as_deref(),
        Some("The quick brown fox jumps over lazy dogs.")
    );
    assert_eq!(
        term.selection_to_string().as_deref(),
        Some("The quick brown fox jumps over\n  lazy dogs.")
    );
}

/// macOS では、あるファイルのパス (cwd からの相対、行番号付きも) を file:// のリンクにし、乗せると Finder の案内を出す。
/// 無いパスはリンクにしない。macOS 以外ではリンクにしない
#[cfg(unix)]
#[test]
fn local_files_become_links_on_macos() {
    use alacritty_terminal::vte::ansi::Processor;
    let dir = std::env::temp_dir().join(format!("mdeck-filelink-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/a.rs"), "").unwrap();
    let cwd = dir.to_string_lossy().into_owned();
    let (cols, rows) = (60u16, 2u16);
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut term = alacritty_terminal::Term::new(
        alacritty_terminal::term::Config::default(),
        &alacritty_terminal::term::test::TermSize::new(cols as usize, rows as usize),
        super::Listener(tx),
    );
    let mut parser: Processor = Processor::new();
    parser.advance(&mut term, b"edit src/a.rs:12 not src/b.rs");
    let links = super::link_map(&term, cols as usize, rows as usize, Some(&cwd));
    let want = format!("file://{cwd}/src/a.rs");
    if super::FILE_LINKS {
        assert_eq!(links[5].as_deref(), Some(want.as_str()));
        assert_eq!(links[15].as_deref(), Some(want.as_str()));
        assert_eq!(super::link_hint(&want), super::REVEAL_HINT);
    } else {
        assert!(links.iter().all(Option::is_none));
    }
    assert!(links[25].is_none(), "無いファイル");
    assert_eq!(super::link_hint("https://a.example"), super::OPEN_HINT);
    let _ = std::fs::remove_dir_all(dir);
}

/// 文字の URL (折り返しをまたぐものも) と中のアプリの OSC 8 のリンクを明るい青で描き、マウスの乗った URL に下線を引く。オフなら何もしない
#[test]
fn urls_in_tabs_are_blue_and_underlined_under_the_mouse() {
    use alacritty_terminal::vte::ansi::Processor;
    use ratatui::style::Modifier;
    let (cols, rows) = (20u16, 3u16);
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut term = alacritty_terminal::Term::new(
        alacritty_terminal::term::Config::default(),
        &alacritty_terminal::term::test::TermSize::new(cols as usize, rows as usize),
        super::Listener(tx),
    );
    let mut parser: Processor = Processor::new();
    parser.advance(
        &mut term,
        "go https://example.com/abcdefgh\r\n\x1b]8;;https://in.example/\x1b\\here\x1b]8;;\x1b\\ x"
            .as_bytes(),
    );
    let draw = |links: bool| {
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(cols, rows)).unwrap();
        let area = ratatui::layout::Rect::new(0, 0, cols, rows);
        t.draw(|f| {
            super::draw_term(f.buffer_mut(), area, &term, links, Some((5, 1)), None, None);
        })
        .unwrap();
        let b = t.backend().buffer().clone();
        let cell = |x: u16, y: u16| {
            let c = &b[(x, y)];
            (
                c.symbol().to_string(),
                c.fg == super::LINK_COLOR,
                c.modifier.contains(Modifier::UNDERLINED),
            )
        };
        // URL の始まり、折り返した続き、中のアプリのリンク、リンクでない文字、URL の前
        [cell(3, 0), cell(0, 1), cell(1, 2), cell(5, 2), cell(2, 0)]
    };
    let s = |x: &str| x.to_string();
    assert_eq!(
        draw(true),
        [
            (s("h"), true, true),
            (s("o"), true, true),
            (s("e"), true, false),
            (s("x"), false, false),
            (s(" "), false, false)
        ]
    );
    assert!(draw(false).iter().all(|(_, blue, under)| !blue && !under));
    let links = super::link_map(&term, cols as usize, rows as usize, None);
    assert_eq!(links[2 * 20 + 1].as_deref(), Some("https://in.example/"));
    assert_eq!(
        links[20 + 5].as_deref(),
        Some("https://example.com/abcdefgh")
    );
}

/// 薄い灰色のリンク (補完のプレビューの候補など) は、マウスが乗ったときだけ青くする
#[test]
fn dim_links_are_blue_only_under_the_mouse() {
    use alacritty_terminal::vte::ansi::Processor;
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut term = alacritty_terminal::Term::new(
        alacritty_terminal::term::Config::default(),
        &alacritty_terminal::term::test::TermSize::new(30, 1),
        super::Listener(tx),
    );
    let mut parser: Processor = Processor::new();
    parser.advance(&mut term, b"\x1b[90mhttps://example.com/".as_slice());
    for (hover, blue) in [(None, false), (Some((2, 0)), true)] {
        let area = ratatui::layout::Rect::new(0, 0, 30, 1);
        let mut buf = ratatui::buffer::Buffer::empty(area);
        super::draw_term(&mut buf, area, &term, true, hover, None, None);
        assert_eq!(buf[(0, 0)].fg == super::LINK_COLOR, blue, "{hover:?}");
    }
}

/// ただのクリックでも、Ctrl か Option を押しながらのクリックでも URL を開く。ドラッグして選んだときは開かない
#[test]
fn a_click_opens_the_url_and_a_drag_selects() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-openurl-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        (st.cols, st.rows, st.sidebar) = (100, 20, 24);
        st.alerts.links = true;
    }
    super::api(
        &s,
        &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""}),
    )
    .unwrap();
    {
        let mut st = super::lock(&s);
        let t = &mut st.tabs[0];
        t.parser
            .advance(&mut t.term, b"\x1b[2J\x1b[Hsee https://example.com/a now");
    }
    let mut inp = super::Input::default();
    // 端末の中の 6 列目 (URL の上)。サイドバーの幅だけ右
    let click = |inp: &mut super::Input, btn: u8| {
        inp.feed(
            &s,
            format!("\x1b[<{btn};{};1M\x1b[<{btn};{};1m", 24 + 7, 24 + 7).as_bytes(),
        );
    };
    super::OPENED.lock().unwrap().clear();
    // URL の上から右へドラッグして離すと、選んでコピーするだけ
    inp.feed(
        &s,
        format!(
            "\x1b[<0;{a};1M\x1b[<32;{b};1M\x1b[<0;{b};1m",
            a = 24 + 7,
            b = 24 + 12
        )
        .as_bytes(),
    );
    assert!(super::OPENED.lock().unwrap().is_empty(), "ドラッグ");
    assert!(super::lock(&s).tabs[0].term.selection.is_some());
    click(&mut inp, 0);
    assert!(super::lock(&s).tabs[0].term.selection.is_none());
    click(&mut inp, 16);
    click(&mut inp, 8);
    click(&mut inp, 18);
    assert_eq!(*super::OPENED.lock().unwrap(), ["https://example.com/a"; 4]);
    // mac では Cmd を押しながらの (端末からはただのクリックに見える) クリックは押した時点で開く
    super::CMD_DOWN.store(true, std::sync::atomic::Ordering::Relaxed);
    click(&mut inp, 0);
    super::CMD_DOWN.store(false, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(super::OPENED.lock().unwrap().len(), 5);
    assert_eq!(
        super::lock(&s).link_flash.as_ref().map(|f| f.0.as_str()),
        Some("https://example.com/a")
    );
    // 乗っているときは開き方を近くに出す。開いた直後は青と白を反転する
    inp.feed(&s, format!("\x1b[<35;{};1M", 24 + 7).as_bytes());
    {
        let st = super::lock(&s);
        let mut t =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(st.cols, st.rows)).unwrap();
        t.draw(|f| super::draw(f, &st)).unwrap();
        let b = t.backend().buffer();
        let row = |y: u16| {
            (0..st.cols)
                .map(|x| b[(x, y)].symbol().to_string())
                .collect::<String>()
        };
        assert!(row(1).contains(super::OPEN_HINT), "{}", row(1));
        assert_eq!(
            (b[(24 + 6, 0)].fg, b[(24 + 6, 0)].bg),
            (ratatui::style::Color::White, super::LINK_COLOR)
        );
    }
    // URL でないところ、オフのときは開かない
    inp.feed(&s, format!("\x1b[<16;{};1M", 24 + 1).as_bytes());
    inp.feed(
        &s,
        format!("\x1b[<0;{0};1M\x1b[<0;{0};1m", 24 + 1).as_bytes(),
    );
    super::lock(&s).alerts.links = false;
    click(&mut inp, 16);
    click(&mut inp, 0);
    assert_eq!(super::OPENED.lock().unwrap().len(), 5);
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// 上のほうに残った古い Login expired は数えない (sns のタブ: ログインし直して返事も届いた後に auth_required にしていた)。
/// codex の入力欄の下の行は選択肢ではない (pckanri-codex のタブ: 入力待ちなのに blocked のままだった)
#[test]
fn stale_login_errors_and_codex_footer_are_not_misread() {
    let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let mut screen = vec![
        "⏺ Login expired · Please run /login",
        "✻ Cooked for 0s · done 土曜日 18:14",
        "❯ continue",
    ];
    let filler: Vec<String> = (0..12).map(|i| format!("⏺ reply {i}")).collect();
    screen.extend(filler.iter().map(String::as_str));
    screen.extend([
        "❯ /login",
        "  ⎿  Login successful",
        "⏺ OK",
        "────",
        "❯",
        "────",
        "  git  Opus 5.5",
    ]);
    assert!(super::auth_lines(&l(&screen)).is_empty());
    assert_eq!(
        super::auth_lines(&l(&[
            "⏺ OK",
            "⏺ Login expired · Please run /login",
            "",
            "✻ Cooked for 0s · done",
            "────",
            "❯",
            "────",
            "  git  Opus 5.5"
        ]))
        .len(),
        1
    );
    let codex = l(&[
        "  1. 先にプロフィールを確かめる",
        "  2. 拡張だけ削除する",
        "  • アンケートは未入力で閉じました。",
        "  Worked for 31s • Nov 15 at 08:42",
        "› Ask Codex to do anything",
        "  GPT-6.1-Sol low Fast · ~/git · 削除する",
        "  ← for agents · ? for shortcuts",
    ]);
    assert!(super::codex_prompt(&codex));
    // 狭い端末では入力欄の下のモデル名とフォルダが折り返される。
    let mut failed = l(&[
        "• Hook failed",
        "  No such file or directory (os error 2)",
        "› Ask Codex to do anything",
        "  GPT-6.3",
        "  ~/git",
        "  project",
        "  ? for shortcuts",
    ]);
    assert!(super::codex_prompt(&failed));
    failed.resize(50, String::new());
    assert!(super::failed_stop_prompt(&failed));
    failed.insert(2, "Working (15s • esc to interrupt)".into());
    assert!(!super::failed_stop_prompt(&failed));
    assert!(!super::failed_stop_prompt(&codex));
    assert!(!super::codex_prompt(&l(&[
        "Update available",
        "› 1. Update now",
        "  2. Skip",
        "  3. Skip until next version"
    ])));
}

/// 起動したことを webhook で知らせる。理由は初めての起動・起動し直し・更新後の初めての起動。オーナー宛はそのオーナーのタブだけ
#[test]
fn server_start_is_announced_with_reason_and_each_owners_tabs() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("mdeck-start-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("t.sock").to_string_lossy().into_owned();
    let v = env!("CARGO_PKG_VERSION").to_string();
    assert_eq!(super::start_reason(&sock), ("first_start", None));
    assert_eq!(super::start_reason(&sock), ("restart", Some(v.clone())));
    std::fs::write(dir.join("version"), "0.0.1\n").unwrap();
    assert_eq!(
        super::start_reason(&sock),
        ("updated", Some("0.0.1".into()))
    );
    // 版を覚える前の版から更新したとき (タブの記録だけある)
    std::fs::remove_file(dir.join("version")).unwrap();
    std::fs::write(super::tabs_path(&sock), "{}").unwrap();
    assert_eq!(super::start_reason(&sock), ("updated", None));

    let s: super::Shared = Default::default();
    {
        let mut st = super::lock(&s);
        st.sock = sock.clone();
        st.owner_webhooks.insert("bot".into(), json!([]));
    }
    for _ in 0..2 {
        super::api(
            &s,
            &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""}),
        )
        .unwrap();
    }
    {
        let mut st = super::lock(&s);
        st.tabs[1].owner = Some("bot".into());
        st.tabs[1].restored = Some(std::time::Instant::now());
    }
    let ev = super::start_events(&super::lock(&s), "updated", Some("0.5.2"));
    assert_eq!(ev.len(), 2);
    let (all, bot) = (&ev[0].1, &ev[1].1);
    assert_eq!(ev[0].0, None);
    assert_eq!(ev[1].0.as_deref(), Some("bot"));
    assert_eq!(
        (
            &all["event"],
            &all["reason"],
            &all["previous_version"],
            &all["resumed"]
        ),
        (
            &json!("server_started"),
            &json!("updated"),
            &json!("0.5.2"),
            &json!(1)
        )
    );
    assert_eq!(all["version"], v.as_str());
    assert_eq!(all["tabs"].as_array().unwrap().len(), 2);
    assert_eq!(bot["tabs"].as_array().unwrap().len(), 1);
    assert_eq!(bot["tabs"][0]["owner"], "bot");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let hook = json!({"url": format!("http://{}/", listener.local_addr().unwrap())});
    drop(listener);
    super::post_webhook(&sock, &hook, bot);
    let log = std::fs::read_to_string(dir.join("webhook.log")).unwrap();
    assert!(log.contains(r#"owner="bot" event="server_started""#));
    let events = std::fs::read_to_string(dir.join("events.log")).unwrap();
    assert!(
        events
            .lines()
            .any(|l| l.contains("server_started") && l.contains(r#""owner":"bot""#))
    );
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sidebar_mentions_a_new_version_quietly_and_config_offers_it() {
    let mut st = super::State {
        sidebar: 24,
        update: Some("9.9.9".into()),
        ..Default::default()
    };
    let text = |st: &super::State| {
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 30)).unwrap();
        t.draw(|f| super::draw(f, st)).unwrap();
        let b = t.backend().buffer().clone();
        (0..30)
            .map(|y| (0..80).map(|x| b[(x, y)].symbol().to_string()).collect())
            .collect::<Vec<String>>()
    };
    let rows = text(&st);
    assert!(rows[26].contains("↑ v9.9.9 available"), "{}", rows[26]);
    // フックの警告があれば、そちらを出す
    st.hooks = vec![("claude", crate::hooks::Status::Missing)];
    assert!(text(&st)[26].contains("! hooks missing"));
    // Config を開くと、確かめ直さずに入れられる
    super::open_menu(&mut st);
    assert_eq!(st.menu.as_ref().unwrap().update.as_deref(), Some("9.9.9"));
}

/// モデルとエフォートは、会話の記録 (claude は応答、codex は turn_context) の最後のものを読む
#[test]
fn reads_the_model_and_effort_from_the_end_of_the_transcript() {
    let dir = std::env::temp_dir().join(format!("mdeck-model-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, lines: &[serde_json::Value], pad: usize| {
        let p = dir.join(name);
        let mut s: String = lines.iter().map(|l| format!("{l}\n")).collect();
        // 記録の後ろに大きな行が続いても (読む単位を越えても) 見つける
        s.push_str(&format!(
            "{}\n",
            json!({"type": "user", "text": "x".repeat(pad)})
        ));
        std::fs::write(&p, s).unwrap();
        p.to_string_lossy().into_owned()
    };
    let claude = write(
        "c.jsonl",
        &[
            json!({"type": "assistant", "message": {"model": "claude-old"}}),
            json!({"type": "assistant", "message": {"model": "claude-new"}, "effort": "xhigh"}),
            json!({"type": "assistant", "message": {"model": "<synthetic>"}}),
        ],
        600 * 1024,
    );
    assert_eq!(
        super::transcript_model("claude", &claude),
        (Some("claude-new".into()), Some("xhigh".into()))
    );
    let codex = write(
        "x.jsonl",
        &[
            json!({"type": "turn_context", "payload": {"model": "gpt-a", "effort": "low"}}),
            json!({"type": "turn_context", "payload": {"model": "gpt-b", "effort": "high"}}),
        ],
        10,
    );
    assert_eq!(
        super::transcript_model("codex", &codex),
        (Some("gpt-b".into()), Some("high".into()))
    );
    assert_eq!(super::transcript_model("copilot", &codex), (None, None));
    assert_eq!(
        super::transcript_model("claude", "/nonexistent"),
        (None, None)
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// claude のフックの effort.level と SessionStart の model がタブに入り、ターンの終わりには記録のモデルに追いつく
#[test]
fn tabs_report_the_agent_model_and_effort() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-tabmodel-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let api = |req: serde_json::Value| super::api(&s, &req).unwrap();
    let id = api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""}))["tab"]["legacy_id"]
        .as_u64()
        .unwrap();
    let tab = || {
        api(json!({"cmd": "list_tabs"}))["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["legacy_id"] == id)
            .unwrap()
            .clone()
    };
    let rec = dir.join("t.jsonl");
    // 再開した会話の記録は前のモデルのまま。会話の始まりはフックの model を使う
    std::fs::write(
        &rec,
        format!(
            "{}\n",
            json!({"type": "assistant", "message": {"model": "claude-old"}})
        ),
    )
    .unwrap();
    let hook = |event: &str, extra: serde_json::Value| {
        let mut p = json!({"hook_event_name": event, "session_id": "m", "transcript_path": rec.to_str().unwrap(), "effort": {"level": "high"}});
        p.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        api(json!({"cmd": "hook", "agent": "claude", "tab": id, "payload": p}));
    };
    hook("SessionStart", json!({"model": "claude-a"}));
    assert_eq!(
        (tab()["model"].clone(), tab()["effort"].clone()),
        (json!("claude-a"), json!("high"))
    );
    // /model で替えた後の応答。claude のフックの effort は起動したときのまま (high) なので、記録のほうを使う
    std::fs::write(
        &rec,
        format!(
            "{}\n",
            json!({"type": "assistant", "message": {"model": "claude-b"}, "effort": "low"})
        ),
    )
    .unwrap();
    hook("UserPromptSubmit", json!({}));
    assert_eq!(
        (tab()["model"].clone(), tab()["effort"].clone()),
        (json!("claude-a"), json!("high")),
        "記録はターンの途中では読まない"
    );
    // 道具を使った後に読む
    hook("PostToolUse", json!({}));
    assert_eq!(
        (tab()["model"].clone(), tab()["effort"].clone()),
        (json!("claude-b"), json!("low"))
    );
    hook("PreToolUse", json!({}));
    assert_eq!(tab()["effort"], "low", "フックの古い effort で戻した");
    hook("Stop", json!({}));
    assert_eq!(tab()["effort"], "low");
    // ターンの終わりのフックの後で、最後の応答が記録に書かれる
    std::fs::write(
        &rec,
        format!(
            "{}\n",
            json!({"type": "assistant", "message": {"model": "claude-c"}, "effort": "max"})
        ),
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2000));
    assert_eq!(
        (tab()["model"].clone(), tab()["effort"].clone()),
        (json!("claude-c"), json!("max")),
        "遅れて書かれた応答を読み直していない"
    );
    // 起動し直しても戻せるよう保存する
    let saved = super::snapshot(&super::lock(&s));
    let t = saved["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["legacy_id"] == id)
        .unwrap()
        .clone();
    assert_eq!(
        (t["model"].clone(), t["effort"].clone()),
        (json!("claude-c"), json!("max"))
    );
    hook("SessionEnd", json!({"reason": "exit"}));
    assert!(
        tab()["model"].is_null() && tab()["effort"].is_null(),
        "{}",
        tab()
    );
    let _ = api(json!({"cmd": "close_tab", "tab": id}));
    let _ = std::fs::remove_dir_all(dir);
}

/// サイドバーが広ければタブの行の右端にモデルとエフォート、狭ければ出さない (名前を優先)
#[test]
fn sidebar_shows_the_model_and_effort_when_wide_enough() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-sidemodel-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        (st.cols, st.rows) = (100, 20);
    }
    let id = super::api(
        &s,
        &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": "", "name": "work"}),
    )
    .unwrap()["tab"]["legacy_id"]
        .as_u64()
        .unwrap();
    {
        let mut st = super::lock(&s);
        let t = st.tab(id as u32).unwrap();
        (t.model, t.effort) = (Some("claude-opus-5-5".into()), Some("xhigh".into()));
    }
    let row = |sidebar: u16| {
        let mut st = super::lock(&s);
        st.sidebar = sidebar;
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 20)).unwrap();
        t.draw(|f| super::draw(f, &st)).unwrap();
        let b = t.backend().buffer().clone();
        let y = (0..20)
            .find(|&y| {
                (0..sidebar)
                    .map(|x| b[(x, y)].symbol())
                    .collect::<String>()
                    .contains("work")
            })
            .unwrap();
        (0..sidebar)
            .map(|x| b[(x, y)].symbol().to_string())
            .collect::<String>()
    };
    let wide = row(40);
    assert!(
        wide.trim_end_matches(['│', ' ']).ends_with("opus-5-5 xhi"),
        "{wide}"
    );
    {
        let mut st = super::lock(&s);
        st.tab(id as u32).unwrap().effort = Some("high".into());
    }
    let hi = row(40);
    assert!(
        hi.trim_end_matches(['│', ' ']).ends_with("opus-5-5 hi"),
        "{hi}"
    );
    let narrow = row(18);
    assert!(
        narrow.contains("work") && !narrow.contains("opus"),
        "{narrow}"
    );
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// claude の複数の問い: 1 問答えると次の問いを waiting のまま返し、最後に答えると確かめの画面で Submit を押す
// sh で偽物の画面を描く
#[cfg(unix)]
#[test]
fn choose_walks_through_a_multi_question_ask_and_submits() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-multiask-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        (st.cols, st.rows, st.sidebar) = (80, 20, 24);
    }
    let keys = dir.join("keys.txt");
    // claude の画面のまね。1 キーずつ読み、問い 1 → 問い 2 → 確かめの画面と描き替える
    let script = dir.join("ask.sh");
    std::fs::write(
        &script,
        format!(
            r#"stty raw -echo
key() {{ k=$(dd bs=1 count=1 2>/dev/null); printf %s "$k" >> '{keys}'; }}
printf '\033[2J\033[H←  ☐ One  ☐ Two  ✔ Submit  →\r\n\r\nFirst?\r\n\r\n❯ 1. Apple\r\n  2. Banana\r\n'; key
printf '\033[2J\033[H←  ☒ One  ☐ Two  ✔ Submit  →\r\n\r\nSecond?\r\n\r\n❯ 1. Red\r\n  2. Blue\r\n'; key
printf '\033[2J\033[HReview your answers\r\n\r\n❯ 1. Submit answers\r\n  2. Cancel\r\n'; key
printf '\033[2J\033[Hsubmitted\r\n'; sleep 30
"#,
            keys = keys.display()
        ),
    )
    .unwrap();
    let api = |req: serde_json::Value| super::api(&s, &req);
    let id = api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": format!("sh {}", script.display())}))
        .unwrap()["tab"]["legacy_id"]
        .as_u64()
        .unwrap();
    // 偽物の画面が描かれるまで待つ (重いときは 1 秒では足りない)
    for _ in 0..50 {
        if !super::screen_options(&super::lock(&s).tabs[0].term).is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let q = json!({"questions": [{"question": "First?", "options": [{"label": "Apple"}, {"label": "Banana"}]},
                                 {"question": "Second?", "options": [{"label": "Red"}, {"label": "Blue"}]}]});
    api(json!({"cmd": "hook", "agent": "claude", "tab": id, "payload": {"hook_event_name": "PreToolUse", "session_id": "m", "tool_name": "AskUserQuestion", "tool_input": q}})).unwrap();
    let started = std::time::Instant::now();
    let r = api(json!({"cmd": "choose", "tab": id, "n": 2, "timeout_ms": 20000})).unwrap();
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "次の問いで待ち切った"
    );
    assert_eq!(r["state"], "waiting", "{r}");
    assert_eq!(r["options"][1]["label"], "Blue", "{r}");
    assert_eq!(
        r["question"]["input"]["questions"][0]["question"],
        "Second?"
    );
    assert!(api(json!({"cmd":"choose","tab":id,"n":1,"expected_label":"Apple"})).is_err());
    // 最後の問い。確かめの画面は mdeck が Submit する (返事は来ないので短く待つ)
    let _ = api(json!({"cmd": "choose", "tab": id, "n": 1, "timeout_ms": 1500}));
    let got = (0..30).find_map(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        std::fs::read_to_string(&keys).ok().filter(|k| k.len() >= 3)
    });
    assert_eq!(got.as_deref(), Some("211"));
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// タブは手で並べ替えられない。サイドバーで引きずっても動かず (押したタブを開くだけ)、タブのメニューに上へ・下へは無い
#[test]
fn tabs_do_not_move_by_drag_or_the_tab_menu() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-movetab-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        (st.cols, st.rows, st.sidebar) = (80, 20, 24);
    }
    for name in ["c", "a", "b"] {
        super::api(
            &s,
            &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": "", "name": name}),
        )
        .unwrap();
    }
    super::lock(&s).refresh_groups();
    let order = || {
        let st = super::lock(&s);
        let names: String = st.tabs.iter().map(|t| t.name.clone().unwrap()).collect();
        (names, st.tabs[st.active].name.clone().unwrap())
    };
    assert_eq!(order().0, "abc", "開いた順でなく abc 順");
    // 当たり判定は描いたときに決まる
    let draw = || {
        let st = super::lock(&s);
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 20)).unwrap();
        t.draw(|f| super::draw(f, &st)).unwrap();
    };
    let top = super::rows(24).2 as i32 + 1; // 1 始まりの行
    let mut inp = super::Input::default();
    draw();
    // a を押して c の行まで引きずり、離す
    inp.feed(&s, format!("\x1b[<0;6;{top}M").as_bytes());
    draw();
    inp.feed(&s, format!("\x1b[<32;6;{}M", top + 1).as_bytes());
    draw();
    inp.feed(&s, format!("\x1b[<32;6;{}M", top + 2).as_bytes());
    inp.feed(&s, format!("\x1b[<0;6;{}m", top + 2).as_bytes());
    assert_eq!(order(), ("abc".into(), "a".into()));
    {
        let mut st = super::lock(&s);
        let i = st.active;
        super::open_session(&mut st, i);
        let items: Vec<_> = super::session_items(&st, st.session.as_ref().unwrap())
            .into_iter()
            .map(|x| x.1)
            .collect();
        assert!(!items.iter().any(|x| x.starts_with("Move")), "{items:?}");
    }
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Shift+F12 でサイドバーを隠すと、上端に名前と戻し方の帯を出し、タブは全幅になる。
/// Shift+F12・F12・帯のクリックで戻る
#[test]
fn shift_f12_hides_the_sidebar_behind_a_top_bar() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-hide-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        (st.cols, st.rows, st.sidebar) = (80, 20, 24);
    }
    super::api(
        &s,
        &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": "", "name": "work"}),
    )
    .unwrap();
    let screen = || {
        let st = super::lock(&s);
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 20)).unwrap();
        t.draw(|f| super::draw(f, &st)).unwrap();
        let b = t.backend().buffer().clone();
        (0..20)
            .map(|y| {
                (0..80)
                    .map(|x| b[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
    };
    let size = || {
        let st = super::lock(&s);
        use alacritty_terminal::grid::Dimensions;
        let g = st.tabs[0].term.grid();
        (g.columns(), g.screen_lines())
    };
    let mut inp = super::Input::default();
    assert_eq!(size(), (56, 20));
    inp.feed(&s, b"\x1b[24;2~");
    let rows = screen();
    assert!(
        rows[0].contains("MornDeck v")
            && rows[0].contains("work")
            && rows[0].contains("Shift+F12: sidebar"),
        "{}",
        rows[0]
    );
    assert!(!rows[2].contains("Config"), "{}", rows[2]);
    assert_eq!(size(), (80, 19));
    assert_eq!(super::snapshot(&super::lock(&s))["sidebar_hidden"], true);
    inp.feed(&s, b"\x1b[24;2~");
    assert_eq!(size(), (56, 20));
    // F12 はサイドバーを戻してから操作に入る
    inp.feed(&s, b"\x1b[24;2~");
    inp.feed(&s, b"\x1b[24~");
    assert!(!super::lock(&s).hidden && super::lock(&s).prefix);
    inp.feed(&s, b"\x1b[24~");
    // 上端の帯を押すと戻る
    inp.feed(&s, b"\x1b[24;2~");
    screen();
    inp.feed(&s, b"\x1b[<0;10;1M\x1b[<0;10;1m");
    assert!(!super::lock(&s).hidden);
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// codex の会話 ID から、日付のフォルダの下にある会話の記録を見つける
#[test]
fn finds_the_codex_rollout_by_session_id() {
    let root = std::env::temp_dir().join(format!("mdeck-rollout-{}", std::process::id()));
    let day = root.join("2026").join("11").join("23");
    std::fs::create_dir_all(&day).unwrap();
    let f = day.join("rollout-2026-11-23T12-00-00-abc-1.jsonl");
    std::fs::write(
        &f,
        format!(
            "{}\n",
            json!({"type": "turn_context", "payload": {"model": "gpt-x", "effort": "high"}})
        ),
    )
    .unwrap();
    std::fs::write(day.join("rollout-2026-11-23T12-00-00-zzz-abc-10.jsonl"), "").unwrap();
    let got = super::codex_rollout(&root, "abc-1").unwrap();
    assert_eq!(got, f.to_string_lossy());
    assert_eq!(
        super::transcript_model("codex", &got),
        (Some("gpt-x".into()), Some("high".into()))
    );
    assert_eq!(super::codex_rollout(&root, "nope"), None);
    let _ = std::fs::remove_dir_all(root);
}

/// タブはいつも名前の abc 順 (大文字小文字は区別しない)。表示中のタブは同じまま。Config に並べ替えの項目は無い。サイドバーの下端の案内
#[test]
fn tabs_are_always_sorted_by_name_and_the_sidebar_tells_how_to_hide() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-sort-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        (st.cols, st.rows, st.sidebar) = (80, 20, 24);
    }
    for name in ["delta", "Bravo", "alpha", "charlie"] {
        super::api(
            &s,
            &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": "", "name": name}),
        )
        .unwrap();
    }
    super::lock(&s).active = 1;
    let mut st = super::lock(&s);
    st.refresh_groups();
    let names: Vec<_> = st.tabs.iter().map(|t| t.name.clone().unwrap()).collect();
    assert_eq!(names, ["alpha", "Bravo", "charlie", "delta"]);
    assert_eq!(st.tabs[st.active].name.as_deref(), Some("Bravo"));
    // 名前を変えると並び直す
    let i = st
        .tabs
        .iter()
        .position(|t| t.name.as_deref() == Some("alpha"))
        .unwrap();
    st.tabs[i].name = Some("echo".into());
    assert!(st.refresh_groups());
    let names: Vec<_> = st.tabs.iter().map(|t| t.name.clone().unwrap()).collect();
    assert_eq!(names, ["Bravo", "charlie", "delta", "echo"]);
    assert_eq!(st.tabs[st.active].name.as_deref(), Some("Bravo"));
    assert!(!st.refresh_groups(), "並びが同じなら何もしない");
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 20)).unwrap();
    t.draw(|f| super::draw(f, &st)).unwrap();
    let last: String = (0..24)
        .map(|x| t.backend().buffer()[(x, 19)].symbol().to_string())
        .collect();
    let menu: String = (0..24)
        .map(|x| t.backend().buffer()[(x, 18)].symbol().to_string())
        .collect();
    assert!(menu.contains("F12: menu"), "{menu}");
    assert!(last.contains("Shift+F12: hide"), "{last}");
    for t in st.tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    drop(st);
    let _ = std::fs::remove_dir_all(dir);
}

/// 質問の選択肢が画面に出ている間は、force を付けた send でも打ち込まずに tab_waiting で断る。
/// 質問のまま working になったタブ (前の版で force で打ち込んだもの) も同じ
// sh で偽物の画面を描く
#[cfg(unix)]
#[test]
fn send_refuses_to_type_into_a_question_even_with_force() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-forceask-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        (st.cols, st.rows, st.sidebar) = (80, 20, 24);
    }
    let api = |req: serde_json::Value| super::api(&s, &req).unwrap();
    let typed = dir.join("typed.txt");
    let script = dir.join("ask.sh");
    std::fs::write(&script, format!("printf '\\033[2J\\033[HPick?\\r\\n\\r\\n❯ 1. Apple\\r\\n  2. Banana\\r\\n'; cat > '{}'\n", typed.display())).unwrap();
    let id = api(json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": format!("sh {}", script.display())}))["tab"]["legacy_id"].as_u64().unwrap();
    for _ in 0..50 {
        if super::lock(&s)
            .tab(id as u32)
            .is_some_and(|t| !super::screen_options(&t.term).is_empty())
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    api(
        json!({"cmd": "hook", "agent": "claude", "tab": id, "payload": {"hook_event_name": "PreToolUse", "session_id": "m", "tool_name": "AskUserQuestion", "tool_input": {"questions": [{"question": "Pick?"}]}}}),
    );
    let r =
        api(json!({"cmd": "send", "tab": id, "text": "next task", "force": true, "wait": false}));
    assert_eq!(r["error"]["code"], "tab_waiting", "{r}");
    assert!(
        r["error"]["message"].as_str().unwrap().contains("choose")
            && r["error"]["message"].as_str().unwrap().contains("Esc"),
        "{r}"
    );
    assert_eq!(r["options"][0]["label"], "Apple", "{r}");
    // スクリプト経由の起動でプロセス名が claude でなくても、前面にいる間は会話を保つ。
    #[cfg(unix)]
    {
        let mut st = super::lock(&s);
        st.tab(id as u32).unwrap().gone =
            std::time::Instant::now().checked_sub(std::time::Duration::from_secs(3));
        super::settle_codex(&s, &mut st, id as u32);
        assert_eq!(st.tab(id as u32).unwrap().session.as_deref(), Some("m"));
    }
    // 質問のまま working になっていても断る
    super::lock(&s).tab(id as u32).unwrap().state = Some("working");
    let r =
        api(json!({"cmd": "send", "tab": id, "text": "next task", "force": true, "wait": false}));
    assert_eq!(r["error"]["code"], "tab_waiting", "{r}");
    super::lock(&s).tab(id as u32).unwrap().question = serde_json::Value::Null;
    let r = api(json!({"cmd":"send","tab":id,"text":"another","follow_up":true,"wait":false}));
    assert_eq!(r["error"]["code"], "tab_waiting");
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(
        std::fs::read_to_string(&typed).unwrap_or_default(),
        "",
        "打ち込んだ"
    );
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// 通知は、つながらないときと 5xx のときだけ送り直す。送り直しても同じ event_id で、attempt が増える
#[test]
fn webhooks_are_retried_on_connection_failures_and_5xx() {
    use std::io::{BufRead, BufReader, Read, Write};
    let dir = std::env::temp_dir().join(format!("mdeck-retry-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("t.sock").to_string_lossy().into_owned();
    // 1 回目は 503、2 回目は 200 を返し、届いた本文を返す
    let serve = |codes: Vec<u16>| {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let mut got = Vec::new();
            for code in codes {
                let (mut c, _) = l.accept().unwrap();
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut len = 0;
                loop {
                    let mut line = String::new();
                    r.read_line(&mut line).unwrap();
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                    if line == "\r\n" {
                        break;
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                got.push(serde_json::from_slice::<serde_json::Value>(&body).unwrap());
                write!(
                    c,
                    "HTTP/1.1 {code} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
            }
            got
        });
        (format!("http://127.0.0.1:{port}/hook"), h)
    };
    let no_wait = [std::time::Duration::ZERO; 3];
    let body = json!({"event": "state", "state": "done", "event_id": "e-1", "tab": {"id": 1}});
    let (url, h) = serve(vec![503, 200]);
    let r = super::deliver(&sock, &json!({"url": url}), body.clone(), &no_wait);
    assert_eq!(r["http"], 200);
    let got = h.join().unwrap();
    assert_eq!(got.len(), 2);
    assert_eq!(
        (got[0]["event_id"].clone(), got[1]["event_id"].clone()),
        (json!("e-1"), json!("e-1"))
    );
    assert_eq!(
        (got[0]["attempt"].clone(), got[1]["attempt"].clone()),
        (json!(1), json!(2))
    );
    // 4xx は送り直さない
    let (url, h) = serve(vec![404]);
    assert_eq!(
        super::deliver(&sock, &json!({"url": url}), body.clone(), &no_wait)["http"],
        404
    );
    assert_eq!(h.join().unwrap().len(), 1);
    // つながらない先は 1 回 + 3 回
    let closed = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let r = super::deliver(
        &sock,
        &json!({"url": format!("http://127.0.0.1:{closed}/")}),
        body,
        &no_wait,
    );
    assert_eq!(r["http"], 0);
    let log = std::fs::read_to_string(dir.join("webhook.log")).unwrap();
    assert_eq!(
        log.lines()
            .filter(|l| l.contains(&format!(":{closed}")))
            .count(),
        4,
        "{log}"
    );
    // 通知ごとに別の識別子
    assert_ne!(super::event_id(), super::event_id());
    let _ = std::fs::remove_dir_all(dir);
}

/// pid のプロセスが回収されて無くなったか。macOS の kill(pid, 0) はゾンビにも ESRCH を返すので ps で見る
#[cfg(unix)]
fn gone(pid: i32) -> bool {
    let out = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().is_empty()
}

/// タブを外した時点でシェルがまだ終わっていなくても、終わったら回収される (ゾンビで残らない)。
/// 読み口が閉じてからシェルが終わるまでの間に外れることがあり、以前は 1 回の try_wait で済ませてゾンビを残していた
#[cfg(unix)]
#[test]
fn removed_tab_shell_is_reaped_when_it_exits_later() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-reap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    super::lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    let id = super::api(
        &s,
        &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""}),
    )
    .unwrap()["tab"]["legacy_id"]
        .as_u64()
        .unwrap() as u32;
    let pid = super::lock(&s).tab(id).unwrap().child.process_id().unwrap() as i32;
    super::remove_tab(&s, id);
    assert!(super::lock(&s).tab(id).is_none());
    unsafe { libc::kill(pid, libc::SIGKILL) };
    let reaped = (0..60).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        gone(pid)
    });
    assert!(reaped, "shell {pid} was left as a zombie");
    let _ = std::fs::remove_dir_all(dir);
}

/// 起動時に引き継いだ子は、終わったものだけ回収し、動いているものは止めずに残す
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn reap_takes_only_exited_children() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let done = std::process::Command::new("sh")
        .args(["-c", "exit 0"])
        .spawn()
        .unwrap();
    let mut running = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let (dp, rp) = (done.id() as i32, running.id() as i32);
    drop(done); // wait しない (前の版が回収しなかった子と同じ)
    let kids = crate::sys::child_pids();
    assert!(
        kids.contains(&dp) && kids.contains(&rp),
        "{dp} {rp} not in {kids:?}"
    );
    let mut pids = vec![dp, rp];
    let reaped = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        crate::sys::reap(&mut pids);
        !pids.contains(&dp)
    });
    assert!(reaped && gone(dp), "exited child {dp} was not reaped");
    assert_eq!(pids, vec![rp]);
    assert!(
        !gone(rp) && running.try_wait().unwrap().is_none(),
        "running child was touched"
    );
    let _ = running.kill();
    let _ = running.wait();
}

/// 稼働中: 誰も wait しない子は、終わって grace を過ぎたら回収される。grace の間は回収せず (起動した側の wait に任せる)、
/// 動いている子には触らない
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn sweep_reaps_unwaited_children_after_grace_only() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let grace = std::time::Duration::from_secs(30);
    #[allow(clippy::zombie_processes)] // わざと wait しない子を作る
    let mut done: Vec<i32> = (0..5)
        .map(|_| {
            let c = std::process::Command::new("sh")
                .args(["-c", "exit 0"])
                .spawn()
                .unwrap();
            c.id() as i32 // wait しないまま捨てる
        })
        .collect();
    let mut running = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let rp = running.id() as i32;
    let mut kids = done.clone();
    kids.push(rp);
    let all_exited = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        done.iter().all(|&p| crate::sys::exited(p))
    });
    assert!(all_exited, "children did not exit");
    assert!(!crate::sys::exited(rp));
    let mut seen = std::collections::HashMap::new();
    let t0 = std::time::Instant::now();
    assert_eq!(super::sweep(kids.clone(), &mut seen, t0, grace), 0);
    assert!(done.iter().all(|&p| !gone(p)), "reaped before the grace");
    assert_eq!(super::sweep(kids.clone(), &mut seen, t0 + grace, grace), 5);
    done.retain(|&p| !gone(p));
    assert!(done.is_empty(), "left as zombies: {done:?}");
    assert!(
        !gone(rp) && running.try_wait().unwrap().is_none(),
        "running child was touched"
    );
    let _ = running.kill();
    let _ = running.wait();
}

/// シェルが OSC 7 で知らせた今のフォルダを読む。出力の切れ目で途切れても、次の出力とつなげて読む
#[test]
fn osc7_reports_the_current_folder_across_chunks() {
    let mut tail = Vec::new();
    let scan = |tail: &mut Vec<u8>, s: &[u8]| super::scan_osc7(tail, s);
    assert_eq!(
        scan(
            &mut tail,
            b"PS> \x1b]7;file://PC/C:/Users/me/My%20Work\x07PS> "
        ),
        Some(r"C:\Users\me\My Work".to_string())
    );
    assert!(tail.is_empty());
    // 2 つあれば後のもの。ESC \ で終わるものも読む
    assert_eq!(
        scan(
            &mut tail,
            b"\x1b]7;file://h/tmp/a\x07x\x1b]7;file://h/tmp/b\x1b\\"
        ),
        Some("/tmp/b".to_string())
    );
    // 途中で切れたもの
    assert_eq!(scan(&mut tail, b"out\x1b]7;file://PC/D:/pro"), None);
    assert_eq!(
        scan(&mut tail, "jects/日本語\x07".as_bytes()),
        Some(r"D:\projects\日本語".to_string())
    );
    // ESC ] 7 の途中で切れたもの
    assert_eq!(scan(&mut tail, b"abc\x1b]"), None);
    assert_eq!(scan(&mut tail, b"7;file://h/x\x07"), Some("/x".to_string()));
    // ほかの OSC やただの出力では変えない
    assert_eq!(scan(&mut tail, b"\x1b]0;title\x07plain text"), None);
    assert!(tail.is_empty());
}

#[test]
fn powershell_gets_the_osc7_prompt_hook() {
    assert!(super::is_powershell(
        r"C:\Program Files\PowerShell\7\pwsh.exe"
    ));
    assert!(super::is_powershell("powershell.exe"));
    assert!(!super::is_powershell("cmd.exe"));
    assert!(!super::is_powershell("/bin/zsh"));
}

/// 更新のコマンドに exe のパスを入れる。' を含むパスでも PowerShell の文字列が閉じない
#[test]
fn windows_upgrade_command_quotes_the_exe_path() {
    let c = super::upgrade_ps(r"C:\Users\o'brien\mdeck\mdeck.exe");
    assert!(
        c.contains(r"$exe = 'C:\Users\o''brien\mdeck\mdeck.exe';"),
        "{c}"
    );
    assert!(!c.contains("{EXE}"));
}

/// Windows の PowerShell が、タブに渡すコマンドと更新のコマンドを構文の誤り無く読める
#[cfg(windows)]
#[test]
fn powershell_parses_the_commands_mdeck_types() {
    for script in [
        super::PWSH_OSC7.to_string(),
        super::upgrade_ps(r"C:\x\mdeck.exe"),
    ] {
        let out = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-Command",
                "$e = $null; [void][System.Management.Automation.Language.Parser]::ParseInput($env:MDECK_TEST_PS, [ref]$null, [ref]$e); if ($e) { $e | ForEach-Object { $_.Message }; exit 1 }",
            ])
            .env("MDECK_TEST_PS", &script)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}\n{script}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
}

/// 包んだプロンプトが、今のフォルダを OSC 7 で知らせ、元のプロンプトも出す
#[cfg(windows)]
#[test]
fn powershell_prompt_reports_the_folder_with_osc7() {
    let dir = std::env::temp_dir();
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-Command"])
        .arg(format!("{}; prompt", super::PWSH_OSC7))
        .current_dir(&dir)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let mut tail = Vec::new();
    let got = super::scan_osc7(&mut tail, &out.stdout).expect(&text);
    // テンプのパスは短い名前 (RUNNER~1) のことがあるので、両方を正規化して比べる
    assert_eq!(
        std::fs::canonicalize(&got).unwrap(),
        std::fs::canonicalize(&dir).unwrap(),
        "{got}"
    );
    assert!(text.contains("PS "), "the original prompt is gone: {text}");
}

/// Windows のコマンドラインの引数の囲み方 (CommandLineToArgvW と同じ読み方で戻る形)
#[test]
fn windows_command_line_quoting() {
    use crate::sys::quote_arg;
    assert_eq!(quote_arg("server"), "server");
    assert_eq!(
        quote_arg(r"C:\Program Files\mdeck.exe"),
        r#""C:\Program Files\mdeck.exe""#
    );
    assert_eq!(quote_arg(""), r#""""#);
    assert_eq!(quote_arg(r#"a"b"#), r#""a\"b""#);
    assert_eq!(quote_arg(r#"a\"b"#), r#""a\\\"b""#);
    assert_eq!(quote_arg(r"C:\dir with space\"), r#""C:\dir with space\\""#);
}

// ---------- サイドバーのフォルダのグループ ----------

/// 名前を付けた sh のタブを開く。グループは group に直接入れて使う
#[cfg(unix)]
fn group_tabs(tag: &str, names: &[&str]) -> (super::Shared, std::path::PathBuf) {
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        (st.cols, st.rows, st.sidebar) = (80, 30, 24);
    }
    for n in names {
        super::api(
            &s,
            &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": "", "name": n}),
        )
        .unwrap();
    }
    (s, dir)
}

#[cfg(unix)]
fn close_group_tabs(s: &super::Shared, dir: &std::path::Path) {
    kill_tabs(s);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn group_key_finds_git_root_and_caches() {
    let dir = std::env::temp_dir().join(format!("mdeck-gkey-{}", std::process::id()));
    let repo = dir.join("repo");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("plain")).unwrap();
    let p = |x: &std::path::Path| x.to_str().unwrap().to_string();
    let mut m = std::collections::HashMap::new();
    let now = std::time::Instant::now();
    let src = p(&repo.join("src"));
    assert_eq!(super::group_key(Some(&src), &mut m, now), p(&repo));
    assert_eq!(
        super::group_key(Some(&p(&dir.join("plain"))), &mut m, now),
        p(&dir.join("plain"))
    );
    assert_eq!(super::group_key(None, &mut m, now), "?");
    assert!(m.contains_key(&src), "調べた結果を覚える");
    // あとから git init したフォルダは、覚えている間は前のまま、ROOT_TTL を過ぎたらリポジトリとしてまとめる
    std::fs::create_dir_all(dir.join("plain/sub")).unwrap();
    let sub = p(&dir.join("plain/sub"));
    assert_eq!(super::group_key(Some(&sub), &mut m, now), sub);
    std::fs::create_dir_all(dir.join("plain/.git")).unwrap();
    assert_eq!(
        super::group_key(Some(&sub), &mut m, now),
        sub,
        "覚えている間"
    );
    let later = now + super::groups::ROOT_TTL;
    assert_eq!(
        super::group_key(Some(&sub), &mut m, later),
        p(&dir.join("plain")),
        "git init のあと"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn group_key_accepts_git_file_for_worktrees() {
    let dir = std::env::temp_dir().join(format!("mdeck-gwt-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("wt/sub")).unwrap();
    std::fs::write(dir.join("wt/.git"), "gitdir: /x\n").unwrap();
    let mut m = std::collections::HashMap::new();
    let sub = dir.join("wt/sub").to_str().unwrap().to_string();
    assert_eq!(
        super::group_key(Some(&sub), &mut m, std::time::Instant::now()),
        dir.join("wt").to_str().unwrap()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn group_labels_disambiguate_same_basename() {
    let k = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        super::group_labels(&k(&["/x/a/app", "/x/b/app", "/x/MornDeck"])),
        k(&["a/app", "b/app", "MornDeck"])
    );
    // 親の名前も同じなら、区別できるところまでさかのぼる
    assert_eq!(
        super::group_labels(&k(&["/x/a/app", "/y/a/app", "/z/b/app", "/app"])),
        k(&["x/a/app", "y/a/app", "b/app", "app"])
    );
    // Windows のテストには HOME が無い (本番は main で USERPROFILE から作る)
    if let Ok(home) = std::env::var("HOME") {
        assert_eq!(super::group_labels(&k(&[&home, "?"])), k(&["~", "?"]));
    }
}

#[cfg(unix)]
#[test]
fn regroup_keeps_active_and_cursor_on_same_tab() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("regroup", &["t0", "t1", "t2", "t3"]);
    {
        let mut st = super::lock(&s);
        for (t, g) in st.tabs.iter_mut().zip(["A", "B", "A", "B"]) {
            t.group = g.into();
        }
        st.active = 3;
        st.cursor = st.row_of_tab(3).unwrap();
        st.regroup();
        let names: Vec<_> = st.tabs.iter().map(|t| t.name.clone().unwrap()).collect();
        assert_eq!(names, ["t0", "t2", "t1", "t3"]);
        assert_eq!(st.tabs[st.active].name.as_deref(), Some("t3"));
        assert_eq!(Some(st.cursor), st.row_of_tab(st.active), "カーソルも t3");
        // 表示中のタブが動くときも追いかける
        st.active = 1; // t2
        for (t, g) in st.tabs.iter_mut().zip(["B", "A", "B", "B"]) {
            t.group = g.into();
        }
        st.regroup();
        let names: Vec<_> = st.tabs.iter().map(|t| t.name.clone().unwrap()).collect();
        // タブが 1 つだけの A (t2) は見出し無しで上へ
        assert_eq!(names, ["t2", "t0", "t1", "t3"]);
        assert_eq!(st.tabs[st.active].name.as_deref(), Some("t2"));
    }
    close_group_tabs(&s, &dir);
}

#[cfg(unix)]
fn set_groups(s: &super::Shared, groups: &[&str]) {
    let mut st = super::lock(s);
    for (t, g) in st.tabs.iter_mut().zip(groups) {
        t.group = g.to_string();
    }
    st.regroup();
}

#[cfg(unix)]
#[test]
fn side_rows_single_group_has_no_headers() {
    use super::SideRow::*;
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("rows1", &["a", "b", "c"]);
    set_groups(&s, &["A", "A", "A"]);
    assert_eq!(super::lock(&s).side_rows(), [Tab(0), Tab(1), Tab(2)]);
    close_group_tabs(&s, &dir);
}

#[cfg(unix)]
#[test]
fn side_rows_two_groups_have_headers() {
    use super::SideRow::*;
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("rows2", &["a", "b", "c", "d"]);
    set_groups(&s, &["A", "A", "B", "B"]);
    let st = super::lock(&s);
    assert_eq!(
        st.side_rows(),
        [Header(0), Tab(0), Tab(1), Header(1), Tab(2), Tab(3)]
    );
    assert_eq!(st.plus_row(), super::CUR_TABS + 6);
    assert_eq!(st.row_of_tab(2), Some(super::CUR_TABS + 4));
    drop(st);
    close_group_tabs(&s, &dir);
}

#[cfg(unix)]
#[test]
fn collapsed_group_still_shows_active_tab() {
    use super::SideRow::*;
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("rows3", &["a", "b", "c", "d"]);
    set_groups(&s, &["A", "A", "B", "B"]);
    {
        let mut st = super::lock(&s);
        st.collapsed.insert("A".into());
        st.active = 1;
        assert_eq!(
            st.side_rows(),
            [Header(0), Tab(1), Header(1), Tab(2), Tab(3)]
        );
        assert_eq!(st.row_of_tab(0), None, "隠れたタブ");
        st.prefix = true;
        st.cursor = super::CUR_TABS;
    }
    let mut fwd = Vec::new();
    super::sidebar_input(&s, b"j", &mut fwd);
    {
        let st = super::lock(&s);
        assert_eq!(st.cursor_row(), Some(Tab(1)));
        assert_eq!(st.active, 1);
    }
    super::sidebar_input(&s, b"j", &mut fwd);
    {
        let st = super::lock(&s);
        assert_eq!(st.cursor_row(), Some(Header(1)));
        assert_eq!(st.active, 1, "見出しでは表示中のタブを変えない");
    }
    // 閉じたグループから出ると、そのタブの行は消える。カーソルは移った先のタブ (c) を指したまま
    super::sidebar_input(&s, b"j", &mut fwd);
    {
        let st = super::lock(&s);
        assert_eq!(st.active, 2);
        assert_eq!(st.cursor_row(), Some(Tab(2)));
    }
    close_group_tabs(&s, &dir);
}

#[cfg(unix)]
#[test]
fn cursor_clamped_when_rows_shrink() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("rows4", &["a", "b", "c"]);
    set_groups(&s, &["A", "B", "B"]);
    {
        let mut st = super::lock(&s);
        st.active = 0;
        st.prefix = true;
        st.cursor = st.plus_row();
        st.collapsed.insert("B".into());
    }
    let mut fwd = Vec::new();
    super::sidebar_input(&s, b"x", &mut fwd);
    let st = super::lock(&s);
    assert!(st.cursor <= st.plus_row());
    drop(st);
    close_group_tabs(&s, &dir);
}

/// サイドバー (左 24 列) の行を描いて返す
#[cfg(unix)]
fn side_text(s: &super::Shared) -> Vec<String> {
    let st = super::lock(s);
    let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 30)).unwrap();
    t.draw(|f| super::draw(f, &st)).unwrap();
    let b = t.backend().buffer().clone();
    (0..30)
        .map(|y| (0..23).map(|x| b[(x, y)].symbol().to_string()).collect())
        .collect()
}

#[cfg(unix)]
#[test]
fn headers_appear_when_second_group_exists() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("hdr1", &["a", "b", "c", "d"]);
    set_groups(&s, &["/x/proj_a", "/x/proj_a", "/x/proj_b", "/x/proj_b"]);
    let text = side_text(&s);
    assert!(
        text.iter().any(|l| l.trim_start().starts_with("▾ proj_a")),
        "{text:#?}"
    );
    assert!(
        text.iter().any(|l| l.trim_start().starts_with("▾ proj_b")),
        "{text:#?}"
    );
    set_groups(&s, &["/x/proj_a", "/x/proj_a", "/x/proj_a", "/x/proj_a"]);
    let text = side_text(&s);
    assert!(!text.iter().any(|l| l.contains('▾')), "{text:#?}");
    close_group_tabs(&s, &dir);
}

#[cfg(unix)]
#[test]
fn collapsed_header_shows_count_and_marks() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("hdr2", &["aaa", "bbb", "ccc", "ddd"]);
    set_groups(&s, &["/x/proj_a", "/x/proj_a", "/x/proj_b", "/x/proj_b"]);
    {
        let mut st = super::lock(&s);
        st.tabs[0].unread = true;
        st.tabs[0].state = Some("done");
        st.tabs[1].state = Some("waiting");
        st.active = 2;
        st.collapsed.insert("/x/proj_a".into());
    }
    let text = side_text(&s);
    let head = text
        .iter()
        .find(|l| l.trim_start().starts_with("▸ proj_a (2)"))
        .unwrap_or_else(|| panic!("{text:#?}"));
    assert!(head.contains('●') && head.contains('◆'), "{head}");
    assert!(
        !text.iter().any(|l| l.contains("aaa") || l.contains("bbb")),
        "{text:#?}"
    );
    close_group_tabs(&s, &dir);
}

#[cfg(unix)]
#[test]
fn clicking_header_toggles_collapse() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("hdr3", &["a", "b", "c", "d"]);
    set_groups(&s, &["/x/proj_a", "/x/proj_a", "/x/proj_b", "/x/proj_b"]);
    let active = super::lock(&s).active;
    let top = super::rows(24).2 as i32 + 1; // 1 始まりの行。最初の見出し
    let mut inp = super::Input::default();
    for want in [true, false] {
        side_text(&s);
        inp.feed(&s, format!("\x1b[<0;6;{top}M").as_bytes());
        inp.feed(&s, format!("\x1b[<0;6;{top}m").as_bytes());
        let st = super::lock(&s);
        assert_eq!(st.collapsed.contains("/x/proj_a"), want);
        assert_eq!(st.active, active);
    }
    close_group_tabs(&s, &dir);
}

#[cfg(unix)]
#[test]
fn f12_enter_on_header_toggles_collapse() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("hdr4", &["a", "b", "c", "d"]);
    set_groups(&s, &["/x/proj_a", "/x/proj_a", "/x/proj_b", "/x/proj_b"]);
    {
        let mut st = super::lock(&s);
        st.prefix = true;
        st.cursor = super::CUR_TABS;
    }
    let mut fwd = Vec::new();
    super::sidebar_input(&s, b"\r", &mut fwd);
    {
        let st = super::lock(&s);
        assert!(st.collapsed.contains("/x/proj_a"));
        assert!(st.prefix, "F12 の操作は続く");
    }
    super::sidebar_input(&s, b"\x1b[C", &mut fwd);
    assert!(
        !super::lock(&s).collapsed.contains("/x/proj_a"),
        "→ でも開く"
    );
    close_group_tabs(&s, &dir);
}

#[cfg(unix)]
fn tab_names(s: &super::Shared) -> String {
    super::lock(s)
        .tabs
        .iter()
        .map(|t| t.name.clone().unwrap())
        .collect()
}

/// 並びはタブが 1 つだけのフォルダ (見出し無し) を名前の abc 順で先に、そのあとグループをフォルダの階層の順 (親のすぐ後に子)、中は名前の abc 順
#[cfg(unix)]
#[test]
fn tabs_sort_by_folder_hierarchy_then_name() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("order", &["f", "e", "d", "c", "b", "a", "z"]);
    set_groups(
        &s,
        &["/x/a-b", "/x/a/c", "/x/a", "/x/a-b", "/x/a/c", "/x/a", "/y"],
    );
    // 1 つだけ: z。/x/a: a d、/x/a/c: b e、/x/a-b: c f ("-" は "/" より前の文字だが、階層の順で /x/a の子が先)
    assert_eq!(tab_names(&s), "zadbecf");
    close_group_tabs(&s, &dir);
}

#[cfg(unix)]
#[test]
fn execution_order_keeps_folders_selection_and_saved_choice() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("tab-order", &["a", "b", "c", "d", "e", "f", "g"]);
    let sock = super::lock(&s).sock.clone();
    assert!(!super::load_alerts(&sock).execution_order);
    {
        let mut st = super::lock(&s);
        for (t, (group, used)) in st.tabs.iter_mut().zip([
            ("A", 90),
            ("A", 30),
            ("B", 50),
            ("B", 40),
            ("E", 20),
            ("F", 80),
            ("G", 80),
        ]) {
            t.group = group.into();
            t.last_used = used;
        }
        st.tabs[1].state = Some("working");
        st.tabs[3].state = Some("working");
        st.tabs[5].state = Some("waiting");
        st.regroup();
        st.active = 3; // a
        st.toggle_group("B");
    }
    assert_eq!(tab_names(&s), "efgabcd");
    let mut inp = super::Input::default();
    inp.feed(&s, b"\x1b[24~s");
    assert!(super::load_alerts(&sock).execution_order);
    assert_eq!(tab_names(&s), "dcbafge");
    {
        let mut st = super::lock(&s);
        assert!(st.prefix);
        assert!(st.collapsed.contains("B"));
        assert!(st.row_of_tab(0).is_none());
        assert_eq!(st.tabs[st.active].name.as_deref(), Some("a"));
        assert_eq!(Some(st.cursor), st.row_of_tab(st.active));
        st.tabs[0].state = Some("done");
        st.regroup();
        assert_eq!(Some(st.cursor), st.row_of_tab(st.active));
        let sel = super::menu_sel(&st, |r| *r == super::Row::TabOrder);
        st.menu = Some(super::Menu::new(sel));
    }
    assert_eq!(tab_names(&s), "bafgcde");
    super::menu_input(&s, b"\x1b[D");
    assert!(!super::load_alerts(&sock).execution_order);
    assert_eq!(tab_names(&s), "efgabcd");
    close_group_tabs(&s, &dir);
}

/// 閉じたグループは保存しない (起動し直すと全部開く)
#[test]
fn snapshot_does_not_save_collapsed_groups() {
    let s: super::Shared = Default::default();
    let mut st = super::lock(&s);
    st.collapsed.insert("/x/a".into());
    assert!(super::snapshot(&st).get("collapsed").is_none());
}

#[cfg(unix)]
#[test]
fn restart_reports_interrupted_choices_without_replaying_them() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (before, dir) = group_tabs("interrupted", &["ask", "other"]);
    let api = |req| super::api(&before, &req).unwrap();
    api(json!({"cmd":"update_tab","tab":"ask","owner":"bot","auto_yes":true}));
    let id = api(json!({"cmd":"list_tabs"}))["tabs"][0]["id"].clone();
    api(
        json!({"cmd":"hook","agent":"claude","tab":id,"event":"PreToolUse",
        "tool":"AskUserQuestion","input":{"questions":[{"question":"Pick a file"}]}}),
    );
    let mut saved = super::snapshot(&super::lock(&before));
    assert_eq!(saved["tabs"][0]["interrupted_choices"], true);
    assert!(!saved.to_string().contains("Pick a file"));
    // もう一方は旧版の保存。実際のエージェントを起動しないよう、どちらも会話 ID は付けない。
    saved["tabs"][1]
        .as_object_mut()
        .unwrap()
        .remove("interrupted_choices");
    kill_tabs(&before);
    let after: super::Shared = Default::default();
    {
        let mut st = super::lock(&after);
        st.sock = dir.join("new.sock").to_string_lossy().into_owned();
        (st.cols, st.rows, st.sidebar) = (80, 30, 24);
        st.owner_webhooks.insert("bot".into(), json!([]));
        super::write_atomic(&super::tabs_path(&st.sock), &saved.to_string()).unwrap();
    }
    super::restore(&after);
    let events = super::start_events(&super::lock(&after), "restart", None);
    assert!(events[0].1["tabs"][1]["interrupted_choices"].is_null());
    assert_eq!(events[1].1["tabs"].as_array().unwrap().len(), 1);
    assert_eq!(events[1].1["tabs"][0]["id"], id);
    assert_eq!(events[1].1["tabs"][0]["interrupted_choices"], true);
    let api = |req| super::api(&after, &req).unwrap();
    let hook = |event| api(json!({"cmd":"hook","agent":"claude","tab":id,"event":event}));
    hook("SessionStart");
    let turn = api(json!({"cmd":"get_answer","tab":id}));
    assert_eq!(turn["state"], "idle");
    assert!(turn["options"].is_null() && turn["question"].is_null());
    assert_eq!(turn["tab"]["interrupted_choices"], true);
    assert!(turn["hint"].as_str().unwrap().contains("restart"));
    assert_eq!(
        super::snapshot(&super::lock(&after))["tabs"][0]["interrupted_choices"],
        true
    );
    hook("UserPromptSubmit");
    assert!(api(json!({"cmd":"list_tabs"}))["tabs"][0]["interrupted_choices"].is_null());
    assert_eq!(
        super::snapshot(&super::lock(&after))["tabs"][0]["interrupted_choices"],
        false
    );
    close_group_tabs(&after, &dir);
}

/// 前の版が保存した閉じたグループは読まない (全部開いた状態で始まる)
#[test]
fn restore_opens_collapsed_groups() {
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-collapsed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("t.sock").to_string_lossy().into_owned();
    super::lock(&s).sock = sock.clone();
    std::fs::write(
        super::tabs_path(&sock),
        json!({"tabs": [], "collapsed": ["/x/a"]}).to_string(),
    )
    .unwrap();
    super::restore(&s);
    assert!(super::lock(&s).collapsed.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

/// 画面に何も出なくても、1 秒ごとの見回りでグループが変わったタブを並べ直して描き直す (cd のあとシェルが黙っていても見出しが出る)
#[cfg(unix)]
#[test]
fn group_tick_regroups_and_redraws_without_output() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("tick", &["a", "b"]);
    {
        let mut st = super::lock(&s);
        // 古い調べた結果 (別のグループ) が残っている状態
        st.tabs[0].group = "/old".into();
        st.tabs[0].group_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(5));
        st.tabs[1].group_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(5));
        st.dirty = false;
    }
    super::group_tick(&s);
    let st = super::lock(&s);
    assert_eq!(
        st.tabs[0].group, st.tabs[1].group,
        "今いるフォルダで調べ直した"
    );
    assert!(st.dirty, "描き直す");
    drop(st);
    close_group_tabs(&s, &dir);
}

/// 入力欄の OK を、候補 (薄い文字) か打ち込み済みかで見分ける。メニューや OK 以外の入力は読まない
#[test]
fn ok_in_input_tells_suggestion_from_typed_text() {
    use alacritty_terminal::vte::ansi::Processor;
    let screen = |text: &str| {
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut term = alacritty_terminal::Term::new(
            alacritty_terminal::term::Config::default(),
            &alacritty_terminal::term::test::TermSize::new(40, 8),
            super::Listener(tx),
        );
        Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new()
            .advance(&mut term, text.as_bytes());
        super::ok_in_input(&term)
    };
    let rule = "─".repeat(20);
    let input = |body: &str| {
        format!("Type OK to continue\r\n{rule}\r\n❯ {body}\r\n{rule}\r\n  ? for shortcuts")
    };
    // 候補 (薄い・灰色の文字) は打つ文を返す。打ち込み済みの「OK」は空 (Enter だけ送る)
    let some = |t: &str| Some(t.to_string());
    assert_eq!(screen(&input("\x1b[2mOK\x1b[0m")), some("OK"), "薄い文字");
    assert_eq!(
        screen(&input("\x1b[90mOK\x1b[0m")),
        some("OK"),
        "灰色の文字"
    );
    assert_eq!(screen(&input("OK")), some(""), "打ち込み済み");
    // OK を含む候補も、その文を打つ
    assert_eq!(
        screen(&input("\x1b[2mOK、続けて\x1b[0m")),
        some("OK、続けて")
    );
    assert_eq!(
        screen(&input("\x1b[90mLooks good, OK to proceed\x1b[0m")),
        some("Looks good, OK to proceed")
    );
    // 本物の claude は ❯ の後ろを NBSP (\u{a0}) にし、候補の先頭の文字にカーソル (反転) を重ねる
    let real = |body: &str| {
        format!("Type OK to continue\r\n{rule}\r\n❯\u{a0}{body}\r\n{rule}\r\n  ? for shortcuts")
    };
    assert_eq!(
        screen(&real("\x1b[7mO\x1b[0m\x1b[2mK、解決済にして。\x1b[0m")),
        some("OK、解決済にして。"),
        "NBSP と反転のカーソル"
    );
    assert_eq!(screen(&real("\x1b[2mOK\x1b[0m")), some("OK"));
    assert_eq!(screen(&real("OK")), some(""), "NBSP の後ろに打ち込み済み");
    // 単語の一部の OK (BOOK・OKAY) は数えない
    assert_eq!(screen(&input("\x1b[2mBOOK it\x1b[0m")), None);
    assert_eq!(screen(&input("\x1b[2mOKAY\x1b[0m")), None);
    // 自分で打った文は、ぴったり OK のときだけ (打っている途中の文を送らない)
    assert_eq!(screen(&input("OK then")), None);
    assert_eq!(screen(&input("")), None);
    assert_eq!(screen("❯ OK\r\n  Cancel\r\n"), None, "メニューの選択肢");
}

// sh・stty・cat を使う
#[cfg(unix)]
#[test]
fn auto_yes_types_suggested_ok_in_finished_tabs_even_if_seen() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-autook-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        st.cols = 100;
        st.rows = 30;
        st.sidebar = 24;
    }
    // 入力欄に薄い文字で OK の候補を出し、送られたキーをファイルに書く
    let open = |name: &str| {
        let out = dir.join(format!("{name}.txt"));
        let run = format!(
            "stty raw -echo; printf 'Type OK to continue\\r\\n────\\r\\n❯ \\033[2mOK\\033[0m\\r\\n────\\r\\n'; cat > '{}'",
            out.display()
        );
        super::api(
            &s,
            &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": run, "name": name}),
        )
        .unwrap();
        out
    };
    let unread_out = open("unread");
    let seen_out = open("seen");
    let busy_out = open("busy");
    let drawn = |tab: &str| {
        super::api(&s, &json!({"cmd": "get_screen", "tab": tab})).unwrap()["lines"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l.as_str().unwrap().trim() == "❯ OK")
    };
    for _ in 0..50 {
        if ["unread", "seen", "busy"].into_iter().all(drawn) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    {
        let mut st = super::lock(&s);
        for t in st.tabs.iter_mut() {
            t.auto_yes = true;
            t.agent = None;
            let name = t.name.as_deref();
            // 完了したタブは見ていても打つ。動いている途中のタブには打たない
            t.state = Some(if name == Some("busy") {
                "working"
            } else {
                "done"
            });
            t.unread = name == Some("unread");
        }
    }
    let s2 = s.clone();
    std::thread::spawn(move || super::auto_yes_loop(s2));
    let typed = |out: &std::path::Path| {
        (0..40).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            std::fs::read(out).ok().filter(|b| b.ends_with(b"\r"))
        })
    };
    assert_eq!(typed(&unread_out).as_deref(), Some(&b"OK\r"[..]));
    assert_eq!(
        typed(&seen_out).as_deref(),
        Some(&b"OK\r"[..]),
        "見ているタブ"
    );
    let busy = std::fs::read(&busy_out).unwrap_or_default();
    assert!(busy.is_empty(), "動いているタブにも打った: {busy:?}");
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// プレビューには入力欄より上の行だけを出す (入力欄・線・その下の案内と空行は除く)
#[test]
fn preview_lines_drop_the_input_box() {
    let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let screen = l(&[
        "⏺ Done. Tests pass.",
        "",
        "✻ Cooked for 3s",
        "────────────",
        "❯ ",
        "────────────",
        "  ? for shortcuts",
    ]);
    assert_eq!(
        super::preview_lines(&screen),
        l(&["⏺ Done. Tests pass.", "✻ Cooked for 3s"])
    );
    assert_eq!(
        super::preview_lines(&l(&["$ ls", "a b"])),
        l(&["$ ls", "a b"])
    );
}

/// 表示中でない Unread のタブがあると右に列を出して端末を狭め、列を押すとそのタブへ移る
#[test]
fn unread_tabs_are_previewed_on_the_right_and_clicking_switches() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-preview-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        (st.cols, st.rows, st.sidebar) = (120, 20, 24);
    }
    for name in ["main", "api"] {
        super::api(
            &s,
            &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": "", "name": name}),
        )
        .unwrap();
    }
    let full = {
        let mut st = super::lock(&s);
        st.active = 0;
        assert_eq!(st.preview(), 0, "Unread が無ければ列は出さない");
        let full = st.inner_size().0;
        let t = &mut st.tabs[1];
        t.parser
            .advance(&mut t.term, b"\x1b[2J\x1b[Hall tests passed\r\n");
        (t.unread, t.state) = (true, Some("done"));
        full
    };
    let x0 = {
        let st = super::lock(&s);
        let pw = st.preview();
        assert_eq!(pw, 30);
        assert_eq!(st.inner_size().0, full - pw);
        let mut t =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(st.cols, st.rows)).unwrap();
        t.draw(|f| super::draw(f, &st)).unwrap();
        let b = t.backend().buffer();
        let row = |y: u16| {
            ((st.cols - pw)..st.cols)
                .map(|x| b[(x, y)].symbol().to_string())
                .collect::<String>()
        };
        assert!(row(0).contains("● api"), "{}", row(0));
        assert!(row(1).contains("all tests passed"), "{}", row(1));
        st.cols - pw
    };
    let mut inp = super::Input::default();
    inp.feed(
        &s,
        format!("\x1b[<0;{};2M\x1b[<0;{};2m", x0 + 5, x0 + 5).as_bytes(),
    );
    assert_eq!(super::lock(&s).active, 1);
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// 在るファイルのパス (絶対・相対・~/ と :行番号 付き) をリンクにし、無いものや ただの語はリンクにしない
// パスの書き方が / のものだけ見る (Windows の C:\… は扱わない。リンクは macOS だけで作る)
#[cfg(unix)]
#[test]
fn find_paths_links_only_existing_files() {
    let dir = std::env::temp_dir().join(format!("mdeck-paths-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.rs"), "").unwrap();
    std::fs::write(dir.join("README.md"), "").unwrap();
    let cwd = dir.to_str().unwrap();
    let abs = format!("{cwd}/src/main.rs");
    let find = |s: &str| {
        let text: Vec<char> = s.chars().collect();
        super::find_paths(&text, Some(cwd))
            .into_iter()
            .map(|(a, b, p)| (text[a..b].iter().collect::<String>(), p))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        find("see src/main.rs:12:3, and README.md."),
        [
            ("src/main.rs:12:3".to_string(), abs.clone()),
            ("README.md".to_string(), format!("{cwd}/README.md"))
        ]
    );
    assert_eq!(find(&format!("`{abs}`")), [(abs.clone(), abs.clone())]);
    assert!(find("src/nothing.rs and/or 1.5 version").is_empty());
    // 日本語の名前 (全角の後ろ半分の列は \0)、文に続けて書いたもの
    std::fs::write(dir.join("黄色い扉.mp4"), "").unwrap();
    let jp = format!("{cwd}/黄色い扉.mp4");
    let cells = |s: &str| {
        s.chars()
            .flat_map(|c| if c.is_ascii() { vec![c] } else { vec![c, '\0'] })
            .collect::<Vec<char>>()
    };
    let find_cells = |s: &str| {
        let text = cells(s);
        super::find_paths(&text, Some(cwd))
            .into_iter()
            .map(|(a, b, p)| {
                let shown: String = text[a..b].iter().filter(|c| **c != '\0').collect();
                (shown, p)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(find_cells(&jp), [(jp.clone(), jp.clone())]);
    assert_eq!(
        find_cells(&format!("動画は{jp}です")),
        [(jp.clone(), jp.clone())]
    );
    assert_eq!(
        find_cells("README.mdを見て"),
        [("README.md".to_string(), format!("{cwd}/README.md"))]
    );
    let text: Vec<char> = "src/main.rs".chars().collect();
    assert!(
        super::find_paths(&text, None).is_empty(),
        "作業フォルダが分からなければ相対パスは探さない"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// 実行できるファイルは開かず場所を見せるだけにする
#[cfg(unix)]
#[test]
fn runnable_files_are_not_opened() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("mdeck-safe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (doc, script, cmd) = (dir.join("a.txt"), dir.join("run"), dir.join("b.command"));
    for f in [&doc, &script, &cmd] {
        std::fs::write(f, "").unwrap();
    }
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(super::safe_to_open(&doc));
    assert!(super::safe_to_open(&dir), "フォルダは開く");
    assert!(!super::safe_to_open(&script));
    assert!(!super::safe_to_open(&cmd));
    let _ = std::fs::remove_dir_all(dir);
}

/// 中のアプリ (claude) の OSC 8 のリンクが URL の後ろの全角の文 (「）。ウチが…」) まで含んでいても、URL の部分だけを開く。全角の文字はリンクにしない
#[test]
fn osc8_link_stops_before_fullwidth_text() {
    use alacritty_terminal::vte::ansi::Processor;
    let (cols, rows) = (60usize, 2usize);
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut term = alacritty_terminal::Term::new(
        alacritty_terminal::term::Config::default(),
        &alacritty_terminal::term::test::TermSize::new(cols, rows),
        super::Listener(tx),
    );
    let mut parser: Processor = Processor::new();
    parser.advance(
        &mut term,
        "\x1b]8;;https://github.com/o/r/pull/1%EF%BC%89%E3%80%82%E3%82%A6%E3%83%81\x1b\\https://github.com/o/r/pull/1）。ウチ\x1b]8;;\x1b\\\r\n\x1b]8;;https://x.example/a）b\x1b\\https://x.example/a）b\x1b]8;;\x1b\\"
            .as_bytes(),
    );
    let links = super::link_map(&term, cols, rows, None);
    assert_eq!(links[0].as_deref(), Some("https://github.com/o/r/pull/1"));
    // 「https://github.com/o/r/pull/1」は 29 文字。その後ろの「）」はリンクにしない
    assert_eq!(links[28].as_deref(), Some("https://github.com/o/r/pull/1"));
    assert_eq!(links[29], None, "全角の「）」");
    assert_eq!(links[cols].as_deref(), Some("https://x.example/a"));
}

/// 日本語をそのまま (または %XX で) 入れた本物の URL は切らない。切るのは全角の句読点・かっこの手前だけ
#[test]
fn osc8_link_keeps_japanese_in_real_urls() {
    let t = super::trim_link_uri;
    assert_eq!(
        t("https://ja.wikipedia.org/wiki/東京"),
        "https://ja.wikipedia.org/wiki/東京"
    );
    assert_eq!(
        t("https://ja.wikipedia.org/wiki/%E6%9D%B1%E4%BA%AC"),
        "https://ja.wikipedia.org/wiki/%E6%9D%B1%E4%BA%AC"
    );
    assert_eq!(
        t("https://x.example/東京）。次は"),
        "https://x.example/東京"
    );
    assert_eq!(t("https://x.example/a、b"), "https://x.example/a");
    assert_eq!(
        t("https://x.example/ＡＢ１"),
        "https://x.example/ＡＢ１",
        "全角の英数字は切らない"
    );
}

/// 通知を押したときに戻る先: 最後に操作した画面の端末アプリ (SSH 越しの画面なら無し) と、通知を出したタブ。
/// 押されたら show_tab でそのタブを画面に出す
#[cfg(unix)]
#[test]
fn notification_click_returns_to_the_tab_and_terminal() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-click-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        (st.cols, st.rows, st.sidebar) = (100, 20, 24);
    }
    for name in ["a", "b"] {
        super::api(
            &s,
            &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": "", "name": name}),
        )
        .unwrap();
    }
    let id = super::lock(&s).tabs[1].id;
    super::lock(&s).focus_app = Some("com.googlecode.iterm2".into());
    let key = super::click_key(&super::lock(&s), id);
    let uid = super::lock(&s).tabs[1].uid.clone();
    assert_eq!(key, format!("{uid}|com.googlecode.iterm2"));
    assert_eq!(
        std::fs::read_to_string(dir.join("last-alert")).unwrap(),
        format!("mdeck|{key}|")
    );
    super::lock(&s).focus_app = None;
    assert_eq!(super::click_key(&super::lock(&s), id), format!("{uid}|"));
    super::lock(&s).active = 0;
    super::api(&s, &json!({"cmd": "show_tab", "tab": id})).unwrap();
    assert_eq!(super::lock(&s).active, 1);
    assert!(super::valid_app_id("com.mitchellh.ghostty"));
    assert!(!super::valid_app_id("a b") && !super::valid_app_id(""));
    for t in super::lock(&s).tabs.iter() {
        let _ = std::process::Command::new("kill")
            .arg(t.child.process_id().unwrap().to_string())
            .status();
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// F12 の操作中に、カーソルより上のグループの見出しを閉じても開いても、カーソルは同じタブを指したまま。
/// カーソルのタブが閉じたグループに隠れたら、そのグループの見出しへ
#[cfg(unix)]
#[test]
fn collapsing_a_group_above_keeps_the_cursor() {
    use super::SideRow::*;
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("keep1", &["a", "b", "c", "d"]);
    set_groups(&s, &["/x/A", "/x/A", "/x/B", "/x/B"]);
    // 行: 見出し A, a, b, 見出し B, c, d, +
    let top = super::rows(24).2 as i32 + 1;
    {
        let mut st = super::lock(&s);
        st.prefix = true;
        st.active = 2;
        st.cursor = st.row_of_tab(2).unwrap();
    }
    // マウスで見出し A を閉じる
    let mut inp = super::Input::default();
    side_text(&s);
    inp.feed(&s, format!("\x1b[<0;6;{top}M\x1b[<0;6;{top}m").as_bytes());
    assert!(super::lock(&s).collapsed.contains("/x/A"));
    assert_eq!(super::lock(&s).cursor_row(), Some(Tab(2)), "c のまま");
    side_text(&s);
    inp.feed(&s, format!("\x1b[<0;6;{top}M\x1b[<0;6;{top}m").as_bytes());
    assert_eq!(
        super::lock(&s).cursor_row(),
        Some(Tab(2)),
        "開いても c のまま"
    );
    // カーソルの d が、自分のグループを閉じて隠れたら B の見出しへ
    {
        let mut st = super::lock(&s);
        st.cursor = st.row_of_tab(3).unwrap();
        st.toggle_group("/x/B");
        assert_eq!(st.cursor_row(), Some(Header(1)));
    }
    close_group_tabs(&s, &dir);
}

/// タブを開いたり閉じたりして見出しが出たり消えたりしても、F12 のカーソルは同じタブ (や「+」) を指したまま
#[cfg(unix)]
#[test]
fn headers_appearing_keep_the_cursor() {
    use super::SideRow::*;
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("mdeck-keep2-{}", std::process::id()));
    let (p, q) = (dir.join("p"), dir.join("q"));
    std::fs::create_dir_all(&p).unwrap();
    std::fs::create_dir_all(&q).unwrap();
    let s: super::Shared = Default::default();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        (st.cols, st.rows, st.sidebar) = (80, 30, 24);
    }
    let open = |name: &str, cwd: &std::path::Path| {
        super::api(
            &s,
            &json!({"cmd": "open_tab", "cwd": cwd.to_str().unwrap(), "run": "", "name": name}),
        )
        .unwrap()["tab"]["legacy_id"]
            .as_u64()
            .unwrap() as u32
    };
    open("a", &p);
    open("b", &p);
    // グループが 1 つになるまで待つ (見出しは無い)。行: a, b, +
    let settle = |s: &super::Shared| {
        for _ in 0..50 {
            let mut st = super::lock(s);
            for t in st.tabs.iter_mut() {
                t.group_at = None;
            }
            st.refresh_groups();
            if st.tabs.iter().all(|t| t.group != "?") {
                return;
            }
            drop(st);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    settle(&s);
    assert_eq!(super::lock(&s).groups().len(), 1);
    super::lock(&s).cursor = super::CUR_TABS + 1; // b
    // 別のフォルダのタブを開くと見出しが出る。カーソルは b のまま
    let c = open("c", &q);
    let on = |s: &super::Shared| {
        let st = super::lock(s);
        match st.cursor_row() {
            Some(Tab(i)) => st.tabs[i].name.clone(),
            _ => None,
        }
    };
    assert_eq!(on(&s).as_deref(), Some("b"));
    settle(&s);
    assert!(super::lock(&s).groups().len() == 2);
    assert_eq!(on(&s).as_deref(), Some("b"), "グループが決まったあとも b");
    // 「+」にいるときに見出しが消えても「+」のまま
    {
        let mut st = super::lock(&s);
        st.cursor = st.plus_row();
    }
    {
        let mut st = super::lock(&s);
        let i = st.tabs.iter().position(|t| t.id == c).unwrap();
        let _ = st.tabs[i].child.kill();
    }
    super::remove_tab(&s, c);
    {
        let st = super::lock(&s);
        assert_eq!(st.groups().len(), 1);
        assert_eq!(st.cursor, st.plus_row(), "「+」のまま");
    }
    // 「+」にいるときに見出しが出ても「+」のまま
    open("d", &q);
    {
        let st = super::lock(&s);
        assert_eq!(st.cursor, st.plus_row());
    }
    kill_tabs(&s);
    let _ = std::fs::remove_dir_all(dir);
}

/// タブが 1 つだけのフォルダには見出しを付けず、上にまとめて並べる。タブが 2 つ以上のグループにだけ見出しを付ける。
/// 全部 1 つずつなら見出しは出さない。グループのタブが閉じて 1 つになったら見出しを外して上へ
#[cfg(unix)]
#[test]
fn single_tab_folders_have_no_heading() {
    use super::SideRow::*;
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("single", &["c1", "a", "c2", "b"]);
    set_groups(&s, &["/x/C", "/x/A", "/x/C", "/x/B"]);
    assert_eq!(tab_names(&s), "abc1c2");
    assert_eq!(
        super::lock(&s).side_rows(),
        [Tab(0), Tab(1), Header(2), Tab(2), Tab(3)]
    );
    let text = side_text(&s);
    assert_eq!(
        text.iter().filter(|l| l.contains('▾')).count(),
        1,
        "{text:#?}"
    );
    set_groups(&s, &["/x/A", "/x/B", "/x/C", "/x/D"]);
    assert_eq!(
        super::lock(&s).side_rows(),
        [Tab(0), Tab(1), Tab(2), Tab(3)]
    );
    // C が 2 つのところから 1 つ閉じると、見出しが消えて残りは上へ
    set_groups(&s, &["/x/A", "/x/B", "/x/C", "/x/C"]);
    let id = super::lock(&s).tabs[2].id;
    let _ = super::lock(&s).tabs[2].child.kill();
    super::remove_tab(&s, id);
    assert_eq!(super::lock(&s).side_rows(), [Tab(0), Tab(1), Tab(2)]);
    close_group_tabs(&s, &dir);
}

/// 名前の無い新しいタブは「tab N」。N は今あるタブで使われていない一番小さい番号 (作った累計の id ではない)
#[cfg(unix)]
#[test]
fn new_tabs_take_the_smallest_free_number() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("tabno", &[]);
    let open = |s: &super::Shared, name: Option<&str>| {
        let mut req = json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""});
        if let Some(n) = name {
            req["name"] = json!(n);
        }
        super::api(s, &req).unwrap()["tab"]["legacy_id"]
            .as_u64()
            .unwrap() as u32
    };
    let base = |s: &super::Shared| -> Vec<String> {
        super::lock(s)
            .tabs
            .iter()
            .map(|t| t.base_title.clone())
            .collect()
    };
    // 番号を進めるため、先にいくつか開いて閉じておく (id は増える)
    for _ in 0..3 {
        let id = open(&s, Some("x"));
        let _ = super::lock(&s).tabs.last_mut().unwrap().child.kill();
        super::remove_tab(&s, id);
    }
    open(&s, None);
    let second = open(&s, None);
    open(&s, None);
    assert_eq!(base(&s), ["tab 1", "tab 2", "tab 3"]);
    assert!(second > 3, "id は累計のまま");
    {
        let mut st = super::lock(&s);
        let i = st.tabs.iter().position(|t| t.id == second).unwrap();
        let _ = st.tabs[i].child.kill();
    }
    super::remove_tab(&s, second);
    open(&s, None);
    assert_eq!(base(&s)[2], "tab 2", "空いた 2 を使う");
    // タイトル (シェルが付けたもの) で使われている番号も避ける
    super::lock(&s).tabs[0].title = "Tab 4".into();
    open(&s, None);
    open(&s, None);
    let b = base(&s);
    assert_eq!(
        b[b.len() - 2..],
        ["tab 5", "tab 6"],
        "1〜3 は使用中、4 はタイトル"
    );
    close_group_tabs(&s, &dir);
}

/// テストのタブ (前の番号 = 内部の番号) のタブの ID
fn uid_of(s: &super::Shared, legacy: u32) -> String {
    super::lock(s)
        .tabs
        .iter()
        .find(|t| t.legacy == Some(legacy))
        .map(|t| t.uid.clone())
        .unwrap()
}

/// 新しいタブの ID は、英字で始まる重ならない 8 文字。番号は付かず、ID と名前で指せる。数字では指せない。
/// MDECK_TAB にも ID が入る
#[cfg(unix)]
#[test]
fn new_tabs_get_unique_ids_without_numbers() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("uid1", &[]);
    super::lock(&s).no_legacy = true;
    let out = dir.join("env.txt");
    let a = super::api(
        &s,
        &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": format!("echo $MDECK_TAB > {}", out.display()), "name": "alpha"}),
    )
    .unwrap();
    let b = super::api(
        &s,
        &json!({"cmd": "open_tab", "cwd": dir.to_str().unwrap(), "run": ""}),
    )
    .unwrap();
    let (ua, ub) = (
        a["tab"]["id"].as_str().unwrap().to_string(),
        b["tab"]["id"].as_str().unwrap().to_string(),
    );
    for u in [&ua, &ub] {
        assert_eq!(u.len(), 8, "{u}");
        assert!(u.starts_with(|c: char| c.is_ascii_lowercase()), "{u}");
        assert!(
            u.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
            "{u}"
        );
    }
    assert_ne!(ua, ub);
    assert!(a["tab"]["legacy_id"].is_null(), "新しいタブに番号は無い");
    let find = |v: serde_json::Value| super::api(&s, &json!({"cmd": "get_screen", "tab": v}));
    assert_eq!(find(json!(ub)).unwrap()["tab"]["id"], json!(ub));
    assert_eq!(find(json!("alpha")).unwrap()["tab"]["id"], json!(ua));
    let id = super::lock(&s).tabs[0].id;
    assert!(find(json!(id)).is_err(), "内部の番号では指せない");
    for _ in 0..100 {
        if std::fs::read_to_string(&out).is_ok_and(|v| v.trim() == ua) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(
        std::fs::read_to_string(&out).unwrap().trim(),
        ua,
        "MDECK_TAB は ID"
    );
    close_group_tabs(&s, &dir);
}

/// 前の版の tabs.json (ID が番号) は、戻すときに新しい ID を振り、番号は別名として残す。
/// 移行の間は、API の tab 指定・caller・フックの MDECK_TAB で前の番号も通る。保存し直すと ID と番号の両方を残す
#[cfg(unix)]
#[test]
fn old_numbered_tabs_migrate_to_ids_and_keep_their_numbers() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("uid2", &[]);
    super::lock(&s).no_legacy = true;
    let sock = super::lock(&s).sock.clone();
    let d = dir.to_str().unwrap();
    std::fs::write(
        super::tabs_path(&sock),
        json!({"tabs": [
            {"id": 33, "name": "bot33", "cwd": d},
            {"id": 45, "cwd": d}
        ]})
        .to_string(),
    )
    .unwrap();
    super::restore(&s);
    let (u33, u45) = {
        let st = super::lock(&s);
        assert_eq!(st.tabs.len(), 2);
        assert_eq!((st.tabs[0].legacy, st.tabs[1].legacy), (Some(33), Some(45)));
        (st.tabs[0].uid.clone(), st.tabs[1].uid.clone())
    };
    assert_ne!(u33, u45);
    let get = |v: serde_json::Value| super::api(&s, &json!({"cmd": "get_screen", "tab": v}));
    for v in [json!(45), json!("45"), json!(u45)] {
        let t = get(v).unwrap()["tab"].clone();
        assert_eq!(
            (t["id"].clone(), t["legacy_id"].clone()),
            (json!(u45), json!(45))
        );
    }
    assert_eq!(get(json!("bot33")).unwrap()["tab"]["id"], json!(u33));
    // 前の番号を MDECK_TAB に持つフック (入れ替える前から動いていたエージェント) も、そのタブに届く
    super::api(
        &s,
        &json!({"cmd": "hook", "tab": 45, "agent": "claude", "event": "Stop", "session": "s45"}),
    )
    .unwrap();
    assert_eq!(super::lock(&s).tabs[1].session.as_deref(), Some("s45"));
    super::api(
        &s,
        &json!({"cmd": "hook", "tab": u33, "agent": "claude", "event": "Stop", "session": "s33"}),
    )
    .unwrap();
    assert_eq!(super::lock(&s).tabs[0].session.as_deref(), Some("s33"));
    // caller も前の番号で通る (自分のタブへの send を断る)
    let r = super::api(
        &s,
        &json!({"cmd": "send", "tab": "bot33", "text": "x", "caller": 33}),
    );
    assert!(r.unwrap_err().contains("self_tab"));
    // 保存し直すと ID と番号の両方。もう一度戻しても同じ ID
    let snap = super::snapshot(&super::lock(&s));
    assert_eq!(snap["tabs"][1]["id"], json!(u45));
    assert_eq!(snap["tabs"][1]["legacy_id"], json!(45));
    kill_tabs(&s);
    let s2: super::Shared = Default::default();
    {
        let mut st = super::lock(&s2);
        st.sock = sock.clone();
        st.no_legacy = true;
        (st.cols, st.rows, st.sidebar) = (80, 30, 24);
    }
    std::fs::write(super::tabs_path(&sock), snap.to_string()).unwrap();
    super::restore(&s2);
    {
        let st = super::lock(&s2);
        assert_eq!(st.tabs[1].uid, u45);
        assert_eq!(st.tabs[1].legacy, Some(45));
    }
    kill_tabs(&s2);
    let _ = std::fs::remove_dir_all(dir);
}

/// 前の版のフックや更新のコマンドが引用符無しで入れた ID ("tab":k3x9q2ab) を、読む前に引用符で囲む。番号や文字列はそのまま
#[test]
fn bare_ids_from_old_hooks_are_quoted() {
    let q = super::quote_bare_ids;
    assert_eq!(
        q(r#"{"cmd":"hook","agent":"claude","tab":k3x9q2ab,"payload":{"tab":1}}"#),
        r#"{"cmd":"hook","agent":"claude","tab":"k3x9q2ab","payload":{"tab":1}}"#
    );
    assert_eq!(
        q(r#"{"cmd":"restart","except":ab12cd34}"#),
        r#"{"cmd":"restart","except":"ab12cd34"}"#
    );
    for ok in [
        r#"{"tab":12}"#,
        r#"{"tab":"x"}"#,
        r#"{"tab":null}"#,
        r#"{"tab":true}"#,
    ] {
        assert_eq!(q(ok), ok);
    }
}

/// 右の Unread のプレビューは、設定の「Unread preview」(既定はオン) とサイドバー操作中の p で出す・隠す。どちらも config.json に残る
#[cfg(unix)]
#[test]
fn unread_preview_can_be_turned_off_and_on() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("pvset", &["main", "api"]);
    let sock = super::lock(&s).sock.clone();
    assert!(super::load_alerts(&sock).preview, "既定はオン");
    let full = {
        let mut st = super::lock(&s);
        (st.cols, st.rows) = (120, 20);
        st.active = 0;
        let full = st.inner_size().0;
        let t = &mut st.tabs[1];
        (t.unread, t.state) = (true, Some("done"));
        assert!(st.preview() > 0);
        full
    };
    // サイドバー操作中の p で隠す。列が無くなり、タブはその幅を使う
    super::lock(&s).prefix = true;
    let mut fwd = Vec::new();
    super::sidebar_input(&s, b"p", &mut fwd);
    {
        let st = super::lock(&s);
        assert!(!st.alerts.preview);
        assert_eq!(st.preview(), 0);
        assert_eq!(st.inner_size().0, full);
        assert!(st.prefix, "サイドバー操作は続く");
    }
    assert!(fwd.is_empty(), "p はタブへ送らない");
    assert!(!super::load_alerts(&sock).preview, "保存した");
    // 設定の行の ←/→ で戻す
    {
        let mut st = super::lock(&s);
        st.prefix = false;
        let sel = super::menu_sel(&st, |r| *r == super::Row::Preview);
        st.menu = Some(super::Menu::new(sel));
    }
    super::menu_input(&s, b"\x1b[C");
    assert!(super::lock(&s).alerts.preview);
    assert!(super::lock(&s).preview() > 0);
    assert!(super::load_alerts(&sock).preview);
    close_group_tabs(&s, &dir);
}

/// 右の Unread の列の幅は、境界のドラッグと設定の「Unread preview width」(←/→、Enter で画面に合わせる) で変えられ、config.json に残る。
/// 入りきらない画面では、タブに 40 列を残せる分まで縮める
#[cfg(unix)]
#[test]
fn unread_preview_width_follows_drag_and_settings() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("pvwidth", &["main", "api"]);
    let sock = super::lock(&s).sock.clone();
    {
        let mut st = super::lock(&s);
        (st.cols, st.rows) = (120, 20);
        st.active = 0;
        let t = &mut st.tabs[1];
        (t.unread, t.state) = (true, Some("done"));
        assert_eq!(st.preview(), 30, "決めていなければ画面の 1/4");
    }
    let draw = |s: &super::Shared| {
        let st = super::lock(s);
        let mut t =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(st.cols, st.rows)).unwrap();
        t.draw(|f| super::draw(f, &st)).unwrap();
    };
    // 境界 (左から 90 列目) を 10 列左へドラッグすると 40 列。離したときに残す
    draw(&s);
    let mut inp = super::Input::default();
    inp.feed(&s, b"\x1b[<0;91;5M");
    inp.feed(&s, b"\x1b[<32;81;5M");
    assert_eq!(super::lock(&s).preview(), 40);
    assert_eq!(
        super::load_alerts(&sock).preview_width,
        None,
        "ドラッグ中は残さない"
    );
    inp.feed(&s, b"\x1b[<0;81;5m");
    assert_eq!(super::load_alerts(&sock).preview_width, Some(40));
    assert_eq!(super::lock(&s).inner_size().0, 120 - 24 - 40);
    // 設定の ←/→ で 2 列ずつ。Enter で画面に合わせる
    {
        let mut st = super::lock(&s);
        let sel = super::menu_sel(&st, |r| *r == super::Row::PreviewWidth);
        st.menu = Some(super::Menu::new(sel));
    }
    super::menu_input(&s, b"\x1b[D");
    assert_eq!(super::load_alerts(&sock).preview_width, Some(38));
    assert_eq!(super::lock(&s).preview(), 38);
    // 狭い画面では、タブに 40 列を残す分まで縮める
    super::lock(&s).cols = 90;
    assert_eq!(super::lock(&s).preview(), 90 - 24 - 40);
    super::lock(&s).cols = 120;
    super::menu_input(&s, b"\r");
    assert_eq!(super::load_alerts(&sock).preview_width, None);
    assert_eq!(super::lock(&s).preview(), 30);
    close_group_tabs(&s, &dir);
}

/// 使用量のゲージの今の位置の印 │ は、塗り (黄・緑・赤) の上では黒、塗りの無い灰色の上では白 (黄の上の白は見えない)
#[test]
fn usage_gauge_marker_contrasts_with_its_cell() {
    use ratatui::style::Color;
    let now = 1_000_000_000;
    let day = 86_400;
    let week = |used: f64, left: u64| crate::usage::Week {
        used,
        resets_at: now + left,
        window: 7 * day,
    };
    // 4 割過ぎて 5 割使った (1 日未満の使いすぎで黄)、4 割過ぎて 2 割使った (緑)
    for (w, fill, on_fill) in [
        (week(50.0, 42 * day / 10), Color::Yellow, true),
        (week(20.0, 42 * day / 10), Color::LightGreen, false),
    ] {
        let mut st = super::State::default();
        (st.cols, st.rows) = (80, 24);
        st.usage[0] = Some(w);
        let side = ratatui::layout::Rect::new(0, 0, 24, 24);
        let mut buf = ratatui::buffer::Buffer::empty(side);
        super::draw_usage(&mut buf, side, &st, now);
        let y = (0..side.height)
            .find(|&y| buf[(1, y)].symbol() == "C")
            .expect("Claude の行")
            + 1;
        let x = (1..side.width - 1)
            .find(|&x| buf[(x, y)].symbol() == "│")
            .expect("今の位置の印");
        let c = &buf[(x, y)];
        if on_fill {
            assert_eq!(c.bg, fill);
            assert_eq!(c.fg, Color::Black, "塗りの上は黒");
        } else {
            assert_eq!(c.bg, Color::Indexed(238));
            assert_eq!(c.fg, Color::White, "灰色の上は白");
        }
        assert_eq!(buf[(1, y)].bg, fill);
    }
}

/// 使用量のゲージは 1/8 文字刻みで伸びる (22 セルの幅で、1% の差が見える)
#[test]
fn usage_gauge_fills_in_eighths_of_a_cell() {
    use ratatui::style::Color;
    let now = 1_000_000_000;
    let bar = |used: f64| {
        let mut st = super::State::default();
        (st.cols, st.rows) = (80, 24);
        st.usage[0] = Some(crate::usage::Week {
            used,
            resets_at: now + crate::usage::WEEK / 2,
            window: crate::usage::WEEK,
        });
        let side = ratatui::layout::Rect::new(0, 0, 24, 24);
        let mut buf = ratatui::buffer::Buffer::empty(side);
        super::draw_usage(&mut buf, side, &st, now);
        let y = (0..side.height)
            .find(|&y| buf[(1, y)].symbol() == "C")
            .expect("Claude の行")
            + 1;
        (1..23)
            .map(|x| buf[(x, y)].clone())
            .collect::<Vec<ratatui::buffer::Cell>>()
    };
    // 20% = 4.4 セル: 4 セルは全部、5 つ目は 3/8 (塗りの色の文字と、灰色の地)
    let b = bar(20.0);
    assert!(b[..4].iter().all(|c| c.bg == Color::LightGreen));
    assert_eq!(
        (b[4].symbol(), b[4].fg, b[4].bg),
        ("▍", Color::LightGreen, Color::Indexed(238))
    );
    assert_eq!((b[5].symbol(), b[5].bg), (" ", Color::Indexed(238)));
    // 1% 増えるたびに見た目が変わる
    for u in 0..40 {
        assert_ne!(bar(u as f64), bar(u as f64 + 1.0), "{u}%");
    }
}

/// mdeck recover が待つ「作業中」: エージェントが working のとき、シェルの前面でエージェント以外 (ビルドなど) が動いているとき。
/// 何も動かしていないシェルと、終わって待っているエージェントは作業中ではない
#[cfg(unix)]
#[test]
fn busy_tabs_are_working_agents_and_running_commands() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("busy", &["build", "idle"]);
    // build のタブのシェルに打ち込む
    let _ = super::lock(&s).tabs[0].writer.write_all(b"sleep 30\r");
    let busy = |s: &super::Shared| {
        let v = super::api(s, &json!({"cmd": "list_tabs"})).unwrap();
        crate::recover::busy_tabs(&v)
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while busy(&s) != vec!["build".to_string()] && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(
        busy(&s),
        vec!["build".to_string()],
        "前面で sleep が動いている"
    );
    // 待っているだけのエージェントは作業中でなく、working は作業中
    {
        let mut st = super::lock(&s);
        st.tabs[1].state = Some("done");
    }
    assert_eq!(busy(&s), vec!["build".to_string()]);
    super::lock(&s).tabs[1].state = Some("working");
    assert_eq!(busy(&s), vec!["build".to_string(), "idle".to_string()]);
    close_group_tabs(&s, &dir);
}

/// 終わったログインセッションに取り残されたら、サイドバーの下に警告と直し方を出す (フックの警告より先)
#[test]
fn sidebar_warns_when_the_session_is_lost() {
    let mut st = super::State::default();
    (st.cols, st.rows, st.sidebar) = (100, 30, 24);
    st.session_lost = true;
    let mut t =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(st.cols, st.rows)).unwrap();
    t.draw(|f| super::draw(f, &st)).unwrap();
    let b = t.backend().buffer();
    let text: Vec<String> = (0..st.rows)
        .map(|y| (0..24).map(|x| b[(x, y)].symbol().to_string()).collect())
        .collect();
    let at = text
        .iter()
        .position(|l| l.contains("! old login session"))
        .unwrap_or_else(|| panic!("{text:#?}"));
    assert!(text[at + 1].contains("run mdeck restart"), "{text:#?}");
}

/// codex の常駐デーモンが終わったログインセッションに残っていれば、サイドバーに警告と直し方を出す
#[test]
fn sidebar_warns_when_the_codex_daemon_is_stale() {
    let mut st = super::State::default();
    (st.cols, st.rows, st.sidebar) = (100, 30, 24);
    st.stale_codex = vec![123];
    let mut t =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(st.cols, st.rows)).unwrap();
    t.draw(|f| super::draw(f, &st)).unwrap();
    let b = t.backend().buffer();
    let text: Vec<String> = (0..st.rows)
        .map(|y| (0..24).map(|x| b[(x, y)].symbol().to_string()).collect())
        .collect();
    let at = text
        .iter()
        .position(|l| l.contains("! codex in old session"))
        .unwrap_or_else(|| panic!("{text:#?}"));
    assert!(text[at + 1].contains("run mdeck restart"), "{text:#?}");
}

#[test]
fn auto_yes_webhook_only_sends_choices_left_waiting() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s: super::Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-quiet-ay-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut st = super::lock(&s);
        st.sock = dir.join("t.sock").to_string_lossy().into_owned();
        st.cols = 100;
        st.rows = 30;
        st.sidebar = 24;
    }
    let api = |req: serde_json::Value| super::api(&s, &req);
    let cwd = dir.to_str().unwrap();
    let yes =
        api(json!({"cmd": "open_tab", "cwd": cwd, "run": "", "owner": "botQ", "auto_yes": true}))
            .unwrap()["tab"]["id"]
            .clone();
    let ask = api(json!({"cmd": "open_tab", "cwd": cwd, "run": "", "owner": "botQ"})).unwrap()["tab"]["id"].clone();
    let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    srv.set_nonblocking(true).unwrap();
    let url = format!("http://{}/h", srv.local_addr().unwrap());
    api(json!({"cmd": "add_webhook", "owner": "botQ", "url": url})).unwrap();
    // 届いた通知の中身 (来なければ None)
    let next = || {
        use std::io::{Read, Write};
        for _ in 0..30 {
            if let Ok((mut c, _)) = srv.accept() {
                c.set_nonblocking(false).unwrap();
                c.set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .unwrap();
                let mut got = String::new();
                let mut buf = [0u8; 4096];
                while !got.contains("\"event\"") || !got.trim_end().ends_with('}') {
                    let n = c.read(&mut buf).unwrap();
                    assert!(n > 0, "{got}");
                    got.push_str(&String::from_utf8_lossy(&buf[..n]));
                }
                c.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
                let body = got.split_once("\r\n\r\n").unwrap().1;
                return Some(serde_json::from_str::<serde_json::Value>(body).unwrap());
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        None
    };
    let i = super::lock(&s).find(&yes).unwrap();
    {
        let mut st = super::lock(&s);
        let tab = st.tab_json(i);
        st.notify(json!({"event": "auto_yes", "tab": tab, "label": "Yes", "options": []}));
    }
    assert_eq!(next(), None, "自動 Yes の通知を送った");
    for tab in [&yes, &ask] {
        api(
            json!({"cmd": "hook", "agent": "claude", "tab": tab, "event": "PreToolUse",
            "tool": "AskUserQuestion", "input": {"questions": [{"question": "Which file?"}]}}),
        )
        .unwrap();
        let body = next().expect("回答待ちの質問が届かない");
        assert_eq!(body["event"], "choices");
        assert_eq!(&body["tab"]["id"], tab);
        assert_eq!(body["tab"]["state"], "waiting");
        assert_eq!(
            body["question"]["input"]["questions"][0]["question"],
            "Which file?"
        );
    }
    let permission = json!({"cmd":"hook", "agent":"claude", "tab":yes, "event":"PermissionRequest", "tool":"Bash"});
    api(permission.clone()).unwrap();
    api(json!({"cmd":"hook", "agent":"claude", "tab":yes, "event":"PostToolUse"})).unwrap();
    assert!(super::lock(&s).tabs[i].auto_wait.is_none());
    api(permission).unwrap();
    {
        let mut st = super::lock(&s);
        let wait = st.tabs[i].auto_wait.as_mut().unwrap();
        *wait -= std::time::Duration::from_secs(4);
    }
    let worker = s.clone();
    std::thread::spawn(move || super::auto_yes_loop(worker));
    let got = next().expect("自動 Yes が時間切れになった確認が届かない");
    assert_eq!(got["event"], "choices");
    assert_eq!(got["question"]["tool"], "Bash");
    api(json!({"cmd":"hook", "agent":"claude", "tab":yes, "event":"Stop"})).unwrap();
    let got = next().expect("自動 Yes のタブの done が届かない");
    assert_eq!(got["state"], "done");
    assert_eq!(got["tab"]["id"], yes);
    {
        let mut st = super::lock(&s);
        let tab = st.tab_json(i);
        st.notify(json!({"event": "state", "state": "auth_required", "tab": tab}));
    }
    let got = next().expect("自動 Yes のタブの auth_required が届かない");
    assert_eq!(got["state"], "auth_required");
    kill_tabs(&s);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn tab_updated_at_tracks_submissions_and_work_but_not_reads() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("updated", &["work"]);
    let api = |req: serde_json::Value| super::api(&s, &req).unwrap();
    let tab = || api(json!({"cmd": "list_tabs"}))["tabs"][0].clone();
    let id = tab()["id"].clone();
    let updated = || tab()["updated_at"].as_f64().unwrap();
    let opened = updated();
    super::input::flush(&s, &mut b"echo hi".to_vec());
    assert_eq!(updated(), opened);
    super::input::flush(&s, &mut vec![b'\r']);
    let typed = updated();
    assert!(typed > opened);

    let hook = |event| api(json!({"cmd":"hook","tab":id,"agent":"claude","event":event}));
    hook("SessionStart");
    assert_eq!(updated(), typed);
    assert!(tab()["working_since"].is_null());
    let send = json!({"cmd":"send","tab":id,"text":"echo test","wait":false});
    api(send.clone());
    let sent = updated();
    assert!(sent > typed);
    assert_eq!(tab()["state"], "working");
    assert_eq!(tab()["working_since"], sent);
    for cmd in ["get_answer", "get_screen"] {
        api(json!({"cmd":cmd,"tab":id}));
    }
    assert!(super::api(&s, &send).unwrap_err().starts_with("busy:"));
    assert_eq!(updated(), sent);

    hook("PostToolUse");
    assert_eq!(tab()["state"], "working");
    assert!(updated() > sent);
    assert_eq!(tab()["working_since"], sent);
    hook("Stop");
    assert!(tab()["working_since"].is_null());
    let saved = super::snapshot(&super::lock(&s));
    assert_eq!(saved["tabs"][0]["updated_at"], tab()["updated_at"]);
    hook("UserPromptSubmit");
    assert!(tab()["working_since"].as_f64().unwrap() > sent);
    close_group_tabs(&s, &dir);
}

/// 入力の記録: 画面からの手入力 (Enter で 1 件)・send・press_keys を logs/inputs-<日付>.jsonl に残し、list_inputs で読む。
/// 秘密っぽい値は伏せ、端末が入力を表示しない間 (stty -echo) の手入力は中身を残さない
#[cfg(unix)]
#[test]
fn inputs_are_logged_and_listed() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("inputs", &["work"]);
    let api = |req: serde_json::Value| super::api(&s, &req).unwrap();
    api(json!({"cmd": "update_tab", "tab": "work", "owner": "botI"}));
    api(json!({"cmd": "send", "tab": "work", "text": "echo one --token=abc123", "wait": false}));
    api(json!({"cmd": "press_keys", "tab": "work", "keys": "\u{1b}"}));
    super::input::flush(&s, &mut b"echo tx\x7fwo https://ex.com/p?key=1\r".to_vec());
    // 打ちかけの行は記録しない
    super::input::flush(&s, &mut b"echo half".to_vec());
    super::input::flush(&s, &mut b"\x15".to_vec());
    // 表示しない入力 (cat が stty -echo の端末で読む)
    api(json!({"cmd": "send", "tab": "work", "text": "stty -echo; cat", "wait": false}));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !super::inputlog::no_echo(&super::lock(&s).tabs[0])
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        super::inputlog::no_echo(&super::lock(&s).tabs[0]),
        "stty -echo が効かない"
    );
    super::input::flush(&s, &mut b"hunter2\r".to_vec());
    let v = api(json!({"cmd": "list_inputs", "owner": "botI"}));
    let got: Vec<(String, String)> = v["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            assert_eq!(e["name"], "work");
            let text = if e["hidden"] == true {
                "(hidden)".to_string()
            } else {
                e["text"].as_str().unwrap().to_string()
            };
            (e["kind"].as_str().unwrap().to_string(), text)
        })
        .collect();
    let want = [
        ("send", "echo one --token=***"),
        ("press_keys", "Esc"),
        ("typed", "echo two https://ex.com/p?***"),
        ("send", "stty -echo; cat"),
        ("typed", "(hidden)"),
    ];
    assert_eq!(
        got,
        want.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect::<Vec<_>>()
    );
    assert_eq!(v["more"], false);
    // 日本時間の日付のファイルに、本人だけ読める権限で書く
    let files: Vec<_> = std::fs::read_dir(dir.join("logs"))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(files.len(), 1);
    let name = files[0].file_name().to_string_lossy().into_owned();
    assert!(
        name.starts_with("inputs-20") && name.ends_with(".jsonl"),
        "{name}"
    );
    let body = std::fs::read_to_string(files[0].path()).unwrap();
    assert!(
        !body.contains("abc123") && !body.contains("hunter2") && !body.contains("key=1"),
        "{body}"
    );
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(files[0].metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    // 件数の上限・since・ほかの owner
    let first = api(json!({"cmd": "list_inputs", "limit": 2}));
    assert_eq!(first["inputs"].as_array().unwrap().len(), 2);
    assert_eq!(first["more"], true);
    let next = api(json!({"cmd": "list_inputs", "since": first["inputs"][1]["time"]}));
    assert_eq!(next["inputs"][0]["kind"], "typed");
    assert_eq!(next["inputs"].as_array().unwrap().len(), 3, "{next}");
    assert!(
        api(json!({"cmd": "list_inputs", "owner": "other"}))["inputs"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        api(json!({"cmd": "list_inputs", "tab": "work"}))["inputs"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    close_group_tabs(&s, &dir);
}

/// 残すのは 7 日分 (日本時間の日付で今日を含む)。古い日のファイルは消し、1 日のファイルが上限を超えたらその日はもう書かない
#[cfg(unix)]
#[test]
fn old_input_logs_are_removed_and_size_is_capped() {
    let dir = std::env::temp_dir().join(format!("mdeck-inputs-prune-{}", std::process::id()));
    let logs = dir.join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    let sock = dir.join("t.sock").to_string_lossy().into_owned();
    // 2026-12-15 12:00 (日本時間)
    let now = 1_797_303_600;
    for d in ["2026-12-08", "2026-12-09", "2026-12-15"] {
        std::fs::write(logs.join(format!("inputs-{d}.jsonl")), "").unwrap();
    }
    std::fs::write(logs.join("other.txt"), "").unwrap();
    super::inputlog::prune(&sock, now);
    let mut names: Vec<String> = std::fs::read_dir(&logs)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "inputs-2026-12-09.jsonl",
            "inputs-2026-12-15.jsonl",
            "other.txt"
        ]
    );
    // 上限に近いファイルには足さない
    let today = logs.join("inputs-2026-12-15.jsonl");
    std::fs::write(&today, vec![b'x'; super::inputlog::MAX_BYTES as usize - 10]).unwrap();
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, tabdir) = group_tabs("inputs-cap", &["a"]);
    {
        let mut st = super::lock(&s);
        st.sock = sock.clone();
        super::inputlog::record_at(&st, 0, "send", false, json!({"text": "hello"}), now * 1000);
        assert_eq!(
            std::fs::metadata(&today).unwrap().len(),
            super::inputlog::MAX_BYTES - 10
        );
        super::inputlog::record_at(
            &st,
            0,
            "send",
            false,
            json!({"text": "hello"}),
            (now + 86_400) * 1000,
        );
    }
    let next = std::fs::read_to_string(logs.join("inputs-2026-12-16.jsonl")).unwrap();
    assert!(
        next.contains("\"at\":\"2026-12-16T12:00:00+09:00\""),
        "{next}"
    );
    close_group_tabs(&s, &tabdir);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn shell_detects_agents_before_the_first_turn_and_allows_follow_up() {
    let _fork = crate::FORK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (s, dir) = group_tabs("foreground-chat", &["first", "second"]);
    let (tx, rx) = std::sync::mpsc::channel();
    {
        let mut st = super::lock(&s);
        st.subs.push(tx);
        for (i, agent) in ["codex", "claude"].into_iter().enumerate() {
            let t = &st.tabs[i];
            t.fg.set((Some(agent), Some(std::time::Instant::now())));
            let id = t.id;
            super::settle_codex(&s, &mut st, id);
            assert_eq!(st.tab_json(i)["agent"], agent);
            let event: serde_json::Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
            assert_eq!(event["tab"]["agent"], agent);
        }
        assert_eq!(st.tab_json(0)["state"], "starting");
        assert_eq!(st.tab_json(1)["state"], "idle");
        st.tabs[1].state = Some("working");
    }
    let mut send = json!({"cmd":"send","tab":"second","text":"true","wait":false});
    assert!(super::api(&s, &send).unwrap_err().starts_with("busy:"));
    send["follow_up"] = json!(true);
    assert_eq!(super::api(&s, &send).unwrap()["ok"], true);
    close_group_tabs(&s, &dir);
}

#[test]
fn codex_question_requires_a_selected_menu() {
    for header in ["Question 1/2", "Question 2 of 2"] {
        let mut rows = vec![
            header.to_owned(),
            "Which folder?".into(),
            "› 1. Work".into(),
            "  2. Home".into(),
            "enter to submit".into(),
        ];
        assert_eq!(super::field_prompt(&rows).unwrap().0, "Which folder?");
        rows[2] = "  1. Work".into();
        assert_eq!(super::field_prompt(&rows), None);
    }
}
