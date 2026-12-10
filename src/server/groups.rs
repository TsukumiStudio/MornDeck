use super::*;
use std::collections::HashMap;
use std::path::Path;

// ---------- サイドバーのタブを、今いるフォルダ (git ならリポジトリのいちばん上) ごとにまとめる ----------

/// フォルダを調べ直す間隔。描くたびに調べるとシステムコールが重い
const GROUP_TTL: std::time::Duration = std::time::Duration::from_secs(1);

/// 調べたフォルダのグループのキーと、調べた時刻
pub(super) type GitRoots = HashMap<String, (String, std::time::Instant)>;

/// 調べたキーを覚えておく長さ。あとから git init したフォルダも、これだけ経てばリポジトリとしてまとめる
pub(super) const ROOT_TTL: std::time::Duration = std::time::Duration::from_secs(10);

/// タブのグループのキー。上へたどって最初に .git (worktree ではファイル) がある場所。無ければ今いるフォルダ。分からなければ "?"
pub(super) fn group_key(
    cwd: Option<&str>,
    roots: &mut GitRoots,
    now: std::time::Instant,
) -> String {
    let Some(cwd) = cwd else {
        return "?".into();
    };
    if let Some((k, at)) = roots.get(cwd)
        && now.saturating_duration_since(*at) < ROOT_TTL
    {
        return k.clone();
    }
    let key = Path::new(cwd)
        .ancestors()
        .find(|d| d.join(".git").exists())
        .and_then(|d| d.to_str())
        .unwrap_or(cwd)
        .to_string();
    roots.insert(cwd.into(), (key.clone(), now));
    key
}

/// 見出しの名前。最後の名前が他のグループと同じときは、ほかと区別できるまで親の名前を前に足す
/// (x/a/app と y/a/app は x/a/app と y/a/app、b/app はそのまま b/app)。ホームフォルダは ~
pub(super) fn group_labels(keys: &[String]) -> Vec<String> {
    let home = std::env::var("HOME").ok();
    let names = |k: &str| -> Vec<String> {
        Path::new(k)
            .components()
            .filter_map(|c| match c {
                std::path::Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect()
    };
    // 後ろから d 個の名前
    let tail = |n: &[String], d: usize| n[n.len().saturating_sub(d)..].join("/");
    let all: Vec<Vec<String>> = keys.iter().map(|k| names(k)).collect();
    keys.iter()
        .zip(&all)
        .enumerate()
        .map(|(i, (k, n))| {
            if home.as_deref() == Some(k.as_str()) {
                return "~".into();
            }
            if n.is_empty() {
                return k.clone();
            }
            let unique = |d: usize| {
                all.iter()
                    .enumerate()
                    .all(|(j, o)| j == i || tail(o, d) != tail(n, d))
            };
            let d = (1..=n.len()).find(|&d| unique(d)).unwrap_or(n.len());
            tail(n, d)
        })
        .collect()
}

/// 1 回分の見回り。描くときにも調べるが、cd のあとシェルが黙っていると描かれないので、ここで拾って描き直す
pub(super) fn group_tick(s: &Shared) {
    let mut st = lock(s);
    if st.refresh_groups() {
        mark(s, &mut st);
    }
}

/// グループの見回りを 1 秒ごとに回す
pub(super) fn group_loop(s: Shared) {
    loop {
        std::thread::sleep(GROUP_TTL);
        group_tick(&s);
    }
}

impl State {
    /// 古くなったタブのグループを調べ直し、変わっていれば並べ直す。並べ直したら true
    pub(super) fn refresh_groups(&mut self) -> bool {
        let now = std::time::Instant::now();
        let mut changed = false;
        for t in self.tabs.iter_mut() {
            if t.group_at.is_some_and(|at| now - at < GROUP_TTL) {
                continue;
            }
            t.group_at = Some(now);
            let key = group_key(tab_cwd(t).as_deref(), &mut self.git_roots, now);
            if key != t.group {
                t.group = key;
                changed = true;
            }
        }
        if changed {
            self.regroup();
        }
        changed
    }

    /// 同じグループのタブが続けて並ぶように並べ直す。グループは最初に出てくる順、中は今の順。表示中のタブと F12 のカーソルは同じものを指したまま
    pub(super) fn regroup(&mut self) {
        let keep = self.keep_place();
        let mut order: Vec<String> = Vec::new();
        for t in &self.tabs {
            if !order.contains(&t.group) {
                order.push(t.group.clone());
            }
        }
        self.tabs
            .sort_by_key(|t| order.iter().position(|g| *g == t.group));
        self.restore_place(keep);
    }

    /// 表示中のタブと、F12 のカーソルが指すもの (タブの id か見出しのキー) を覚える。並びを変える前に呼ぶ
    pub(super) fn keep_place(&self) -> (Option<u32>, Option<Result<u32, String>>) {
        let active = self.tabs.get(self.active).map(|t| t.id);
        let groups = self.groups();
        let cursor = self.cursor_row().map(|r| match r {
            SideRow::Tab(i) => Ok(self.tabs[i].id),
            SideRow::Header(g) => Err(groups[g].0.clone()),
        });
        (active, cursor)
    }

    /// keep_place で覚えたものを指し直す
    pub(super) fn restore_place(
        &mut self,
        (active, cursor): (Option<u32>, Option<Result<u32, String>>),
    ) {
        if let Some(i) = active.and_then(|id| self.tabs.iter().position(|t| t.id == id)) {
            self.active = i;
        }
        let rows = self.side_rows();
        let groups = self.groups();
        let row = cursor.and_then(|c| {
            rows.iter().position(|r| match (r, &c) {
                (SideRow::Tab(i), Ok(id)) => self.tabs[*i].id == *id,
                (SideRow::Header(g), Err(key)) => groups[*g].0 == *key,
                _ => false,
            })
        });
        if let Some(r) = row {
            self.cursor = CUR_TABS + r;
        }
    }

    /// グループのキーと、st.tabs の中の範囲 (regroup のあとは続けて並んでいる)
    pub(super) fn groups(&self) -> Vec<(String, std::ops::Range<usize>)> {
        let mut out: Vec<(String, std::ops::Range<usize>)> = Vec::new();
        for (i, t) in self.tabs.iter().enumerate() {
            match out.last_mut() {
                Some((k, r)) if *k == t.group => r.end = i + 1,
                _ => out.push((t.group.clone(), i..i + 1)),
            }
        }
        out
    }

    /// サイドバーのタブの欄の行。グループが 1 つなら見出しを出さない。閉じたグループのタブは、表示中のタブだけ出す
    pub(super) fn side_rows(&self) -> Vec<SideRow> {
        let groups = self.groups();
        if groups.len() < 2 {
            return (0..self.tabs.len()).map(SideRow::Tab).collect();
        }
        let mut rows = Vec::new();
        for (g, (key, range)) in groups.iter().enumerate() {
            rows.push(SideRow::Header(g));
            let closed = self.collapsed.contains(key);
            rows.extend(
                range
                    .clone()
                    .filter(|i| !closed || *i == self.active)
                    .map(SideRow::Tab),
            );
        }
        rows
    }

    /// グループを閉じる (閉じていれば開く)
    pub(super) fn toggle_group(&mut self, key: &str) {
        if !self.collapsed.remove(key) {
            self.collapsed.insert(key.to_string());
        }
    }

    /// サイドバーの「+」の行番号
    pub(super) fn plus_row(&self) -> usize {
        CUR_TABS + self.side_rows().len()
    }

    /// 行番号 (CUR_TABS から) の行
    pub(super) fn row_at(&self, row: usize) -> Option<SideRow> {
        row.checked_sub(CUR_TABS)
            .and_then(|r| self.side_rows().get(r).copied())
    }

    /// F12 のカーソルが指す行
    pub(super) fn cursor_row(&self) -> Option<SideRow> {
        self.row_at(self.cursor)
    }

    /// タブ i の行番号。隠れていれば None
    pub(super) fn row_of_tab(&self, i: usize) -> Option<usize> {
        self.side_rows()
            .iter()
            .position(|r| *r == SideRow::Tab(i))
            .map(|r| CUR_TABS + r)
    }
}

/// サイドバーのタブの欄の 1 行。Header はグループの番号 (groups の位置)、Tab は st.tabs の位置
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum SideRow {
    Header(usize),
    Tab(usize),
}
