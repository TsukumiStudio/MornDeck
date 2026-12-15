//! アプリの端末モード。実際の CUI と同じ画面・入力を使う。入力と画面を API ログに残さない。
use super::*;
use ratatui::backend::{Backend, TestBackend};

fn color(c: Color) -> i32 {
    match c {
        Color::Reset => -1,
        Color::Indexed(n) => n.into(),
        Color::Rgb(r, g, b) => 256 + i32::from_be_bytes([0, r, g, b]),
        Color::Black => 0,
        Color::Red => 1,
        Color::Green => 2,
        Color::Yellow => 3,
        Color::Blue => 4,
        Color::Magenta => 5,
        Color::Cyan => 6,
        Color::Gray => 7,
        Color::DarkGray => 8,
        Color::LightRed => 9,
        Color::LightGreen => 10,
        Color::LightYellow => 11,
        Color::LightBlue => 12,
        Color::LightMagenta => 13,
        Color::LightCyan => 14,
        Color::White => 15,
    }
}

pub(super) fn frame(s: &Shared, req: &Value) -> std::io::Result<Value> {
    if let Some(keys) = req["keys"].as_str().filter(|k| !k.is_empty()) {
        {
            let st = lock(s);
            if keys.len() > 8192
                || st
                    .tabs
                    .get(st.active)
                    .is_none_or(|t| req["active"] != t.uid)
            {
                return Ok(err_json(
                    "invalid: the active tab changed or input is too long",
                ));
            }
        }
        if input::Input::default().feed(s, keys.as_bytes()) {
            return Ok(json!({"ok":true,"detached":true}));
        }
    }
    let mut st = lock(s);
    let (cols, rows) = (st.cols, st.rows);
    if usize::from(cols) * usize::from(rows) > 100_000 {
        return Ok(err_json("invalid: console is too large"));
    }
    st.refresh_groups();
    let mut term = Terminal::new(TestBackend::new(cols, rows)).unwrap();
    term.draw(|f| draw(f, &st)).unwrap();
    let active = st.tabs.get(st.active).map(|t| t.uid.clone());
    drop(st);
    let cursor = term.backend_mut().get_cursor_position().unwrap();
    let buf = term.backend().buffer();
    let mut runs = Vec::new();
    for y in 0..rows {
        let mut x = 0;
        while x < cols {
            let first = &buf[(x, y)];
            let start = x;
            let mut text = String::new();
            while x < cols {
                let c = &buf[(x, y)];
                if c.style() != first.style() || (x != start && !c.symbol().is_ascii()) {
                    break;
                }
                text.push_str(c.symbol());
                x += 1;
                if !c.symbol().is_ascii() {
                    break;
                }
            }
            let (mut fg, mut bg) = (color(first.fg), color(first.bg));
            if first.modifier.contains(Modifier::REVERSED) {
                if fg == -1 {
                    fg = 7
                }
                if bg == -1 {
                    bg = 0
                }
                std::mem::swap(&mut fg, &mut bg);
            }
            if bg != -1 || !text.trim().is_empty() {
                runs.push(json!([start, y, fg, bg, text]));
            }
        }
    }
    Ok(
        json!({"ok":true,"active":active,"cols":cols,"rows":rows,"runs":runs,"cursor":[cursor.x,cursor.y]}),
    )
}

#[cfg(test)]
#[test]
fn draws_and_drives_the_same_sidebar() {
    let s: Shared = Default::default();
    {
        let mut st = lock(&s);
        (st.cols, st.rows, st.sidebar) = (80, 24, 24);
    }
    let v = frame(&s, &json!({})).unwrap();
    assert_eq!(v["cols"], 80);
    assert!(
        v["runs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r[4].as_str().unwrap().contains("Config"))
    );
    assert_eq!(
        frame(&s, &json!({"active":"gone","keys":"a"})).unwrap()["ok"],
        false
    );
}
