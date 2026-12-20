//! シェルの結果はタブのメモリだけに置く。画面全体や制御文字はチャットに流さない。
use alacritty_terminal::vte::{Params, Parser, Perform};
use serde_json::{Value, json};
use std::collections::VecDeque;

const LIMIT: usize = 32 * 1024;

#[derive(Default)]
pub(super) struct Capture {
    parser: Parser,
    output: Output,
}

#[derive(Default)]
struct Output {
    history: VecDeque<Value>,
    start: Option<f64>,
    text: String,
    replace_line: bool,
    marked: bool,
}

impl Capture {
    pub fn started_at(&self) -> Option<f64> {
        self.output.start
    }
    pub fn begin(&mut self) {
        self.output.finish();
        self.output.start = Some(crate::web::now());
    }
    pub fn cancel(&mut self) {
        self.output.start = None;
        self.output.text.clear();
        self.parser = Parser::new();
    }
    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.output, bytes);
    }
    pub fn messages(&self) -> Value {
        let mut rows: Vec<_> = self.output.history.iter().cloned().collect();
        rows.extend(self.output.message());
        Value::Array(rows)
    }
}

impl Output {
    fn message(&self) -> Option<Value> {
        let time = self.start?;
        let text = self.text.trim_end_matches(['\r', '\n', ' ']);
        if text.is_empty() {
            return None;
        }
        let mut text = super::mask_text(text);
        if self.text.len() >= LIMIT {
            text.push_str("\n…");
        }
        Some(json!({"time":time,"role":"agent","kind":"shell","text":text}))
    }
    fn finish(&mut self) {
        if let Some(m) = self.message() {
            if self.history.len() >= 20 {
                self.history.pop_front();
            }
            self.history.push_back(m);
        }
        self.start = None;
        self.text.clear();
        self.replace_line = false;
        self.marked = false;
    }
}

impl Perform for Output {
    fn print(&mut self, c: char) {
        if self.start.is_none() || self.text.len() >= LIMIT {
            return;
        }
        if self.replace_line {
            self.text
                .truncate(self.text.rfind('\n').map_or(0, |i| i + 1));
            self.replace_line = false;
        }
        self.text.push(c);
    }
    fn execute(&mut self, b: u8) {
        if self.start.is_none() {
            return;
        }
        match b {
            b'\r' => self.replace_line = true,
            b'\n' => {
                self.replace_line = false;
                self.print('\n');
            }
            b'\t' => self.print('\t'),
            8 => {
                self.text.pop();
            }
            _ => {}
        }
    }
    fn osc_dispatch(&mut self, fields: &[&[u8]], _: bool) {
        match fields {
            [b"133", b"C", ..] => {
                self.start = Some(crate::web::now());
                self.text.clear();
                self.replace_line = false;
                self.marked = true;
            }
            [b"133", b"D" | b"A", ..] => self.finish(),
            _ => {}
        }
    }
    fn csi_dispatch(&mut self, params: &Params, intermediate: &[u8], _: bool, action: char) {
        if intermediate != b"?" || action != 'h' {
            return;
        }
        match params.iter().next() {
            // 全画面の対話アプリは結果に混ぜない。
            Some([1049] | [1047] | [47]) => {
                self.start = None;
                self.text.clear();
            }
            // bash などは入力欄に戻ると bracketed paste を有効にする。
            Some([2004]) if !self.marked => self.finish(),
            _ => {}
        }
    }
}

#[test]
fn shell_results_are_separate_masked_and_bounded() {
    let mut c = Capture::default();
    c.feed(b"prompt\x1b]133;C\x07\x1b[32mfirst\x1b[0m\r\npassword: abc\x1b]133;");
    c.feed(b"D;0\x07prompt\x1b]133;C\x07next");
    let m = c.messages();
    assert_eq!(m[0]["text"], "first\npassword: ***");
    assert_eq!(m[1]["text"], "next");
    c.feed(b"\x1b[?1049hfullscreen");
    assert_eq!(c.messages().as_array().unwrap().len(), 1);
    c.begin();
    c.feed(&vec![b'x'; LIMIT * 2]);
    assert_eq!(c.output.text.len(), LIMIT);
}
