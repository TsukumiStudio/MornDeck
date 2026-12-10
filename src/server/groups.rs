use super::*;
use std::collections::HashMap;
use std::path::Path;

// ---------- サイドバーのタブを、今いるフォルダ (git ならリポジトリのいちばん上) ごとにまとめる ----------

/// フォルダを調べ直す間隔。描くたびに調べるとシステムコールが重い
const GROUP_TTL: std::time::Duration = std::time::Duration::from_secs(1);

/// タブのグループのキー。上へたどって最初に .git (worktree ではファイル) がある場所。無ければ今いるフォルダ。分からなければ "?"
pub(super) fn group_key(cwd: Option<&str>, roots: &mut HashMap<String, String>) -> String {
    let Some(cwd) = cwd else {
        return "?".into();
    };
    if let Some(k) = roots.get(cwd) {
        return k.clone();
    }
    let key = Path::new(cwd)
        .ancestors()
        .find(|d| d.join(".git").exists())
        .and_then(|d| d.to_str())
        .unwrap_or(cwd)
        .to_string();
    roots.insert(cwd.into(), key.clone());
    key
}

/// 見出しの名前。最後の名前が他のグループと同じときだけ親の名前も付ける。ホームフォルダは ~
#[allow(dead_code)] // 仮: 見出しを描くまで
pub(super) fn group_labels(keys: &[String]) -> Vec<String> {
    let home = std::env::var("HOME").ok();
    let base = |k: &str| {
        Path::new(k)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(k)
            .to_string()
    };
    keys.iter()
        .map(|k| {
            if home.as_deref() == Some(k.as_str()) {
                return "~".into();
            }
            let b = base(k);
            if keys.iter().filter(|o| base(o) == b).count() < 2 {
                return b;
            }
            match Path::new(k).parent().and_then(|p| p.file_name()) {
                Some(p) => format!("{}/{b}", p.to_string_lossy()),
                None => b,
            }
        })
        .collect()
}

impl State {
    /// 古くなったタブのグループを調べ直し、変わっていれば並べ直す
    pub(super) fn refresh_groups(&mut self) {
        let now = std::time::Instant::now();
        let mut changed = false;
        for t in self.tabs.iter_mut() {
            if t.group_at.is_some_and(|at| now - at < GROUP_TTL) {
                continue;
            }
            t.group_at = Some(now);
            let key = group_key(tab_cwd(t).as_deref(), &mut self.git_roots);
            if key != t.group {
                t.group = key;
                changed = true;
            }
        }
        if changed {
            self.regroup();
        }
    }

    /// 同じグループのタブが続けて並ぶように並べ直す。グループは最初に出てくる順、中は今の順。表示中のタブと F12 のカーソルは同じタブのまま
    pub(super) fn regroup(&mut self) {
        let active = self.tabs.get(self.active).map(|t| t.id);
        let cursor = self
            .cursor
            .checked_sub(CUR_TABS)
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.id);
        let mut order: Vec<String> = Vec::new();
        for t in &self.tabs {
            if !order.contains(&t.group) {
                order.push(t.group.clone());
            }
        }
        self.tabs
            .sort_by_key(|t| order.iter().position(|g| *g == t.group));
        let pos = |id: Option<u32>| id.and_then(|id| self.tabs.iter().position(|t| t.id == id));
        if let Some(i) = pos(active) {
            self.active = i;
        }
        if let Some(i) = pos(cursor) {
            self.cursor = CUR_TABS + i;
        }
    }
}
