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
    /// 古くなったタブのグループを調べ直し、決まった順 (sort_groups) に並べ直す。グループか並びが変わったら true。
    /// 名前やタイトルが変わっても並びが変わるので、描くたびと 1 秒ごとに呼ぶ
    pub(super) fn refresh_groups(&mut self) -> bool {
        let now = std::time::Instant::now();
        // 見出しが出たり消えたりするので、変える前のカーソルの指すものを覚える
        let keep = self.keep_place();
        let mut changed = false;
        for t in self.tabs.iter_mut() {
            if t.group_at.is_some_and(|at| now - at < GROUP_TTL) {
                continue;
            }
            t.group_at = Some(now);
            if self.alerts.execution_order {
                let running = shell_busy(t);
                changed |= running != t.shell_busy;
                t.shell_busy = running;
            }
            let key = group_key(tab_cwd(t).as_deref(), &mut self.git_roots, now);
            if key != t.group {
                t.group = key;
                changed = true;
            }
        }
        if self.sort_groups() || changed {
            self.restore_place(keep);
            return true;
        }
        false
    }

    pub(super) fn toggle_tab_order(&mut self) {
        self.alerts.execution_order = !self.alerts.execution_order;
        if self.alerts.execution_order {
            for t in &mut self.tabs {
                t.shell_busy = shell_busy(t);
            }
        }
        self.regroup();
        save_alerts(&self.sock, &self.alerts);
    }

    /// 表示中のタブと F12 のカーソルは同じものを指したまま
    pub(super) fn regroup(&mut self) {
        let keep = self.keep_place();
        self.sort_groups();
        self.restore_place(keep);
    }

    /// 名前順では単独のタブを先に、複数あるフォルダは階層順に並べる。
    /// 実行順ではフォルダ内の先頭タブでフォルダの位置を決め、閉じていても分割しない。
    pub(super) fn sort_groups(&mut self) -> bool {
        use std::cmp::Reverse;
        let active = self.tabs.get(self.active).map(|t| t.id);
        let before: Vec<u32> = self.tabs.iter().map(|t| t.id).collect();
        let rank = |t: &Tab| {
            self.alerts.execution_order.then_some((
                (!t.starting && t.state == Some("working")) || t.shell_busy,
                t.last_used,
            ))
        };
        let mut groups = HashMap::new();
        for t in &self.tabs {
            let (count, best) = groups.entry(t.group.clone()).or_insert((0, None));
            *count += 1;
            *best = (*best).max(rank(t));
        }
        self.tabs.sort_by_cached_key(|t| {
            let (count, best) = groups[&t.group];
            let folder = (count > 1).then(|| {
                let path: Vec<_> = Path::new(&t.group)
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
                    .collect();
                (path, t.group.clone())
            });
            let name = t.name.as_ref().unwrap_or(&t.title).to_lowercase();
            (Reverse(best), folder, Reverse(rank(t)), name, t.id)
        });
        if let Some(i) = active.and_then(|id| self.tabs.iter().position(|t| t.id == id)) {
            self.active = i;
        }
        self.tabs.iter().map(|t| t.id).ne(before)
    }

    /// 表示中のタブと、F12 のカーソルが指すものを覚える。サイドバーの行が変わる前 (並べ替え・グループの開け閉め・タブの追加と削除) に呼ぶ
    pub(super) fn keep_place(&self) -> Place {
        let active = self.tabs.get(self.active).map(|t| t.id);
        let plus = self.plus_row();
        let groups = self.groups();
        let cursor = if self.cursor < CUR_TABS {
            Cursor::Above(self.cursor)
        } else if self.cursor >= plus {
            // 「+」から下は、「+」からの距離で覚える (上に見出しが出ても「+」を指したまま)
            Cursor::Below(self.cursor - plus)
        } else {
            match self.cursor_row() {
                Some(SideRow::Tab(i)) => Cursor::Tab(self.tabs[i].id, self.tabs[i].group.clone()),
                Some(SideRow::Header(g)) => Cursor::Header(groups[g].0.clone()),
                None => Cursor::Above(self.cursor),
            }
        };
        Place { active, cursor }
    }

    /// keep_place で覚えたものを指し直す。指していたタブが消えた・隠れたときは、そのグループの見出しへ
    pub(super) fn restore_place(&mut self, place: Place) {
        if let Some(i) = place
            .active
            .and_then(|id| self.tabs.iter().position(|t| t.id == id))
        {
            self.active = i;
        }
        let rows = self.side_rows();
        let groups = self.groups();
        let header = |key: &str| {
            rows.iter()
                .position(|r| matches!(r, SideRow::Header(g) if groups[*g].0 == key))
        };
        // 見出しが無くなったら、そのグループの最初のタブ
        let first_tab = |key: &str| {
            rows.iter()
                .position(|r| matches!(r, SideRow::Tab(i) if self.tabs[*i].group == key))
        };
        let plus = CUR_TABS + rows.len();
        self.cursor = match place.cursor {
            Cursor::Above(c) => c,
            Cursor::Below(d) => plus + d,
            Cursor::Tab(id, key) => rows
                .iter()
                .position(|r| matches!(r, SideRow::Tab(i) if self.tabs[*i].id == id))
                .or_else(|| header(&key))
                .or_else(|| first_tab(&key))
                .map_or(self.cursor.min(plus), |r| CUR_TABS + r),
            Cursor::Header(key) => header(&key)
                .or_else(|| first_tab(&key))
                .map_or(self.cursor.min(plus), |r| CUR_TABS + r),
        };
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

    /// サイドバーのタブの欄の行。見出しはタブが 2 つ以上のグループにだけ付ける。
    /// 見出しで分けるものが無い (グループが 1 つだけ、または全部 1 つずつ) なら見出しを出さない。閉じたグループのタブは、表示中のタブだけ出す
    pub(super) fn side_rows(&self) -> Vec<SideRow> {
        let groups = self.groups();
        let multi = groups.iter().filter(|(_, r)| r.len() > 1).count();
        if multi == 0 || groups.len() < 2 {
            return (0..self.tabs.len()).map(SideRow::Tab).collect();
        }
        let mut rows = Vec::new();
        for (g, (key, range)) in groups.iter().enumerate() {
            if range.len() < 2 {
                rows.push(SideRow::Tab(range.start));
                continue;
            }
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

    /// グループを閉じる (閉じていれば開く)。F12 のカーソルは同じものを指したまま (上の見出しを閉じても行がずれない)
    pub(super) fn toggle_group(&mut self, key: &str) {
        let keep = self.keep_place();
        if !self.collapsed.remove(key) {
            self.collapsed.insert(key.to_string());
        }
        self.restore_place(keep);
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

/// keep_place で覚えた、表示中のタブ (id) と F12 のカーソルの指すもの
pub(super) struct Place {
    active: Option<u32>,
    cursor: Cursor,
}

/// F12 のカーソルが指すもの
enum Cursor {
    /// タブの欄より上の行 (Config・Exit)
    Above(usize),
    /// タブ (id とグループ)
    Tab(u32, String),
    /// グループの見出し
    Header(String),
    /// 「+」から下 (「+」からの距離)
    Below(usize),
}

/// サイドバーのタブの欄の 1 行。Header はグループの番号 (groups の位置)、Tab は st.tabs の位置
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum SideRow {
    Header(usize),
    Tab(usize),
}
