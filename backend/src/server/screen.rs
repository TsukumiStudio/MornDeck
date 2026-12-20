use super::*;

pub(super) fn screen_lines(term: &Term<Listener>) -> Vec<String> {
    use alacritty_terminal::index::{Column, Line};
    let g = term.grid();
    (0..g.screen_lines() as i32)
        .map(|l| {
            let row = &g[Line(l)];
            (0..g.columns())
                .map(|c| &row[Column(c)])
                .filter(|c| !c.flags.contains(Flags::WIDE_CHAR_SPACER))
                .map(|c| c.c)
                .collect::<String>()
                .trim_end()
                .into()
        })
        .collect()
}

/// codex の入力欄 (› で始まる行) が出ていて、メニューは出ていない。
/// codex は最初の指示まで SessionStart を送らないので、起動したかはこれで見る
pub(super) fn codex_prompt(lines: &[String]) -> bool {
    // 狭い端末では入力欄の下が 4 行に折り返される。上のほうの › は過去の入力なので除く。
    let bottom = lines
        .iter()
        .rev()
        .filter(|l| !l.trim().is_empty())
        .take(5)
        .any(|l| l.trim_start().starts_with('›'));
    // メニューには選択中の行がある。入力欄の下の行 (モデル名など) や、会話に残った番号付きの箇条書きは数えない
    bottom
        && !parse_options(lines)
            .iter()
            .any(|o| o["numbered"] == true && o["selected"] == true)
}

pub(super) fn failed_stop_prompt(lines: &[String]) -> bool {
    let mut footer = lines.iter().rev().filter(|l| !l.trim().is_empty()).take(16);
    footer.clone().any(|l| l.contains("Hook failed"))
        && !footer.any(|l| l.contains("esc to interrupt"))
        && codex_prompt(lines)
}

/// 画面下側にある「1. ラベル」形式の行の並びを選択肢として返す。番号が 1 に戻ったら新しい並びとみなす。
pub(super) fn screen_options(term: &Term<Listener>) -> Vec<Value> {
    parse_options(&screen_lines(term))
}

pub(super) fn parse_options(lines: &[String]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for l in lines {
        let t = l.trim_start_matches([' ', '│', '┃', '|']);
        let selected = t.starts_with(MARKERS);
        let t = t.trim_start_matches(MARKERS).trim_start();
        let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
        let Some(label) = t[digits.len()..].strip_prefix(". ") else {
            continue;
        };
        let Ok(n) = digits.parse::<u32>() else {
            continue;
        };
        if n == 1 {
            out.clear();
        }
        let label = label.trim_end_matches([' ', '│', '┃', '|']).trim();
        out.push(json!({"n": n, "label": label, "selected": selected, "numbered": true}));
    }
    if out.is_empty() {
        out = unnumbered_options(lines);
    }
    out
}

pub(super) const MARKERS: [char; 4] = ['❯', '›', '>', '▶'];

/// 「❯ 選択中」の行と、その文字位置にそろえて上下に並ぶ行を選択肢とみなす (claude の信頼確認など)。
pub(super) fn unnumbered_options(lines: &[String]) -> Vec<Value> {
    let marker_text_col = |l: &str| -> Option<usize> {
        let lead = l.chars().take_while(|c| *c == ' ').count();
        let rest: String = l.chars().skip(lead).collect();
        let after = rest.strip_prefix(['❯', '›', '▶'])?;
        let gap = after.chars().take_while(|c| *c == ' ').count();
        (gap > 0 && !after.trim().is_empty()).then_some(lead + 1 + gap)
    };
    let sibling = |l: &str, col: usize| {
        let lead = l.chars().take_while(|c| *c == ' ').count();
        let first = l.chars().nth(lead);
        lead == col && first.is_some_and(|c| !('\u{2500}'..='\u{257F}').contains(&c))
    };
    let Some((idx, col)) = lines
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, l)| marker_text_col(l).map(|c| (i, c)))
    else {
        return Vec::new();
    };
    let mut lo = idx;
    while lo > 0 && sibling(&lines[lo - 1], col) {
        lo -= 1;
    }
    let mut hi = idx;
    while hi + 1 < lines.len() && sibling(&lines[hi + 1], col) {
        hi += 1;
    }
    if hi == lo {
        return Vec::new();
    }
    // メニューは画面の下端にあり、後ろには操作の案内が少し続くだけ。送った指示の表示 (❯ で始まり、折り返しが同じ列に並ぶ) は
    // 後ろに回答や入力欄が続くので、メニューとして読まない
    if lines[hi + 1..]
        .iter()
        .filter(|l| !l.trim().is_empty())
        .count()
        > 3
    {
        return Vec::new();
    }
    (lo..=hi)
        .map(|i| {
            let label: String = lines[i].chars().skip(col).collect();
            json!({"n": i - lo + 1, "label": label.trim(), "selected": i == idx, "numbered": false})
        })
        .collect()
}

/// codex の「Field 1/1」形式の確認 (Computer Use の許可など)。PermissionRequest のフックが来ないので画面で見る。
/// 「Field n/m」(未確定なら後ろに「 (1 required unanswered)」) の行の下にカーソル付きの選択肢があり、それが画面の下端にあれば、
/// Field の次の行 (質問) と、選択肢までの行 (App: など) を返す
pub(super) fn field_prompt(lines: &[String]) -> Option<(String, Vec<String>)> {
    let field = |t: &str| {
        t.strip_prefix("Field ")
            .or_else(|| t.strip_prefix("Question "))
            .and_then(|r| r.split_once('/').or_else(|| r.split_once(" of ")))
            .is_some_and(|(a, b)| {
                let b = b.split_once(" (").map_or(b, |(n, _)| n);
                [a, b]
                    .iter()
                    .all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit()))
            })
    };
    let i = lines.iter().rposition(|l| field(l.trim()))?;
    if !parse_options(&lines[i + 1..])
        .iter()
        .any(|o| o["selected"] == true)
    {
        return None;
    }
    let rest: Vec<&str> = lines[i + 1..]
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    let option_line = |l: &str| {
        let t = l.trim_start_matches(MARKERS).trim_start();
        let d = t.chars().take_while(char::is_ascii_digit).count();
        d > 0 && t[d..].starts_with(". ")
    };
    let first = rest.iter().position(|l| option_line(l))?;
    let last = rest.iter().rposition(|l| option_line(l))?;
    // 質問と補足は折り返しても 10 行まで。選択肢の後ろは操作の案内だけ (画面の下端にある確認)
    if first == 0 || first > 10 || rest.len() - last - 1 > 3 {
        return None;
    }
    let details = rest[1..first].iter().map(|l| l.to_string()).collect();
    Some((rest[0].to_string(), details))
}

/// ログイン切れの行の書き出し。行の頭 (行頭の印を除いたところ) に出たものだけ数える (回答の文中で引用したものは数えない)。
/// claude: 会話に残る文 (例「Login expired · Please run /login」) と、CLI に入っている同じ形の文。
/// codex: CLI に入っている「Your access token could not be refreshed …. Please log out and sign in again」
pub(super) const AUTH_PREFIXES: [&str; 4] = [
    "Login expired · ",
    "Not logged in · ",
    "Invalid API key · ",
    "Your access token could not be refreshed",
];

/// 画面の下のほう (入力欄の近く、空でない最後の 12 行) に出ているログイン切れの行。
/// 上に残った古いエラーは、その後にログインし直して返事が届いていることがあるので数えない
pub(super) fn auth_lines(lines: &[String]) -> Vec<String> {
    let mut tail: Vec<&String> = lines
        .iter()
        .rev()
        .filter(|l| !l.trim().is_empty())
        .take(12)
        .collect();
    tail.reverse();
    tail.into_iter()
        .map(|l| l.trim_start_matches([' ', '⎿', '⏺', '●', '■']))
        .filter(|l| AUTH_PREFIXES.iter().any(|p| l.starts_with(p)))
        .map(str::to_string)
        .collect()
}

/// 入力欄に出ている OK の候補 (「続けるには OK と入力してください」に添えて claude が出す候補など)。
/// 画面の下のほう (空でない最後の 8 行) にある、入力欄の印 (❯ › >) の後ろの文を見る。メニューが出ていれば読まない。
/// 候補 (薄い色・灰色でまだ入力されていない文) が単語の OK を含めば、その文を返す (打って Enter で進める)。
/// 打ち込み済みの文は、ぴったり OK のときだけ空の文を返す (Enter だけ送る。打っている途中の文は送らない)
pub(super) fn ok_in_input(term: &Term<Listener>) -> Option<String> {
    use alacritty_terminal::index::{Column, Line};
    let lines = screen_lines(term);
    if !parse_options(&lines).is_empty() {
        return None;
    }
    let (y, text) = lines
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, l)| !l.trim().is_empty())
        .take(8)
        .find_map(|(y, l)| {
            let t = l.trim_matches([' ', '│', '┃']);
            let r = t.strip_prefix(['❯', '›', '>'])?;
            // claude は ❯ の後ろを NBSP にする
            (r.starts_with([' ', '\u{a0}']) && has_ok_word(r.trim()))
                .then(|| (y, r.trim().to_string()))
        })?;
    // 文の最初の文字のセルの色で、候補か打ち込み済みかを見分ける。
    // カーソル (反転) が重なった文字は色が変わっているので、その次の文字で見る
    let g = term.grid();
    let row = &g[Line(y as i32)];
    let mark = (0..g.columns()).find(|c| matches!(row[Column(*c)].c, '❯' | '›' | '>'))?;
    let first = (mark + 1..g.columns())
        .map(|c| &row[Column(c)])
        .filter(|c| !c.c.is_whitespace())
        .find(|c| !c.flags.contains(Flags::INVERSE))?;
    let ghost =
        first.flags.contains(Flags::DIM) || first.fg != AColor::Named(NamedColor::Foreground);
    match (ghost, text.as_str()) {
        (true, _) => Some(text),
        (false, "OK") => Some(String::new()),
        _ => None,
    }
}

/// 単語としての OK を含むか (BOOK・OKAY の中の OK は数えない)
fn has_ok_word(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    (0..c.len().saturating_sub(1)).any(|i| {
        c[i] == 'O'
            && c[i + 1] == 'K'
            && (i == 0 || !c[i - 1].is_ascii_alphanumeric())
            && c.get(i + 2).is_none_or(|n| !n.is_ascii_alphanumeric())
    })
}
