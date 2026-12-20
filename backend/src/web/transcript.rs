//! エージェント自身の会話の記録 (claude の `~/.claude/projects/*/<会話>.jsonl`、codex の `~/.codex/sessions/**/rollout-*-<会話>.jsonl`) を
//! 読むだけで、利用者の発言とエージェントの返事を取り出す。記録は書き換えない。秘密らしい値は入力の記録と同じ規則で伏せる。

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Value, json};

/// 大きな記録は末尾のこれだけを読む
const TAIL_BYTES: u64 = 16 << 20;
/// 返す発言の上限 (新しいほうから)
pub(crate) const MAX_MESSAGES: usize = 400;

/// 会話の id から記録のパスを探した結果 (codex はフォルダをたどるので覚えておく)
pub(crate) struct Finder {
    claude: PathBuf,
    codex: PathBuf,
    cache: Mutex<HashMap<String, PathBuf>>,
    questions: Mutex<HashMap<String, QuestionTime>>,
}

struct QuestionTime {
    stamp: (std::time::SystemTime, u64),
    time: Option<f64>,
}

fn safe_session(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn claude_path(root: &Path, session: &str) -> Option<PathBuf> {
    std::fs::read_dir(root.join("projects"))
        .ok()?
        .flatten()
        .map(|d| d.path().join(format!("{session}.jsonl")))
        .find(|p| p.is_file())
}

impl Finder {
    pub(crate) fn new(claude: PathBuf, codex: PathBuf) -> Self {
        Finder {
            claude,
            codex,
            cache: Mutex::new(HashMap::new()),
            questions: Mutex::new(HashMap::new()),
        }
    }
    pub(crate) fn find(&self, agent: &str, session: &str) -> Option<PathBuf> {
        if !safe_session(session) {
            return None;
        }
        let key = format!("{agent}/{session}");
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = cache.get(&key).filter(|p| p.is_file()) {
            return Some(p.clone());
        }
        let found = match agent {
            "claude" => claude_path(&self.claude, session),
            "codex" => walk_find(&self.codex.join("sessions"), &format!("-{session}.jsonl")),
            _ => None,
        }?;
        cache.insert(key, found.clone());
        Some(found)
    }

    /// 一覧では作業中の Codex だけを調べる。get_answer は既読にするので使わない。
    /// 同じ記録を毎回解析せず、質問本文はキャッシュしない。
    pub(crate) fn question_time(&self, session: &str) -> Option<f64> {
        let path = self.find("codex", session)?;
        let meta = path.metadata().ok()?;
        let stamp = (meta.modified().ok()?, meta.len());
        let mut questions = self.questions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = questions.get(session).filter(|hit| hit.stamp == stamp) {
            return hit.time;
        }
        drop(questions);
        let body = read_tail(&path, TAIL_BYTES);
        let time = if body.contains("request_user_input_async") {
            let messages = parse("codex", &body);
            messages
                .iter()
                .rev()
                .take_while(|m| m["role"] != "user")
                .find(|m| m["kind"] == "question")
                .and_then(|m| m["time"].as_f64())
        } else {
            None
        };
        questions = self.questions.lock().unwrap_or_else(|e| e.into_inner());
        questions.insert(session.to_string(), QuestionTime { stamp, time });
        time
    }
}

fn walk_find(root: &Path, suffix: &str) -> Option<PathBuf> {
    let mut dirs = vec![root.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.to_string_lossy().ends_with(suffix) {
                return Some(p);
            }
        }
    }
    None
}

/// ISO 8601 (UTC の `Z` か `+hh:mm`) を unix 秒に
pub(crate) fn parse_time(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[10] != b'T' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let mut i = 19;
    let mut frac = 0.0;
    if b.get(i) == Some(&b'.') {
        let start = i;
        i += 1;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        frac = s[start..i].parse::<f64>().unwrap_or(0.0);
    }
    let offset = match b.get(i) {
        Some(b'+' | b'-') => {
            let sign = if b[i] == b'+' { 1 } else { -1 };
            sign * (num(i + 1..i + 3)? * 3600 + num(i + 4..i + 6)? * 60)
        }
        _ => 0,
    };
    // 1970-01-01 からの日数 (proleptic Gregorian)
    let (y2, m2) = if mo <= 2 {
        (y - 1, mo + 9)
    } else {
        (y, mo - 3)
    };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some((days * 86400 + h * 3600 + mi * 60 + sec - offset) as f64 + frac)
}

fn read_tail(path: &Path, limit: u64) -> String {
    let Ok(mut f) = std::fs::File::open(path) else {
        return String::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let skip = len.saturating_sub(limit);
    if skip > 0 && f.seek(SeekFrom::Start(skip)).is_err() {
        return String::new();
    }
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    let mut s = String::from_utf8_lossy(&buf).into_owned();
    // 途中から読んだときは切れた最初の行を捨てる
    if skip > 0 {
        s = s
            .split_once('\n')
            .map(|x| x.1.to_string())
            .unwrap_or_default();
    }
    s
}

/// 選択待ちを保存しなかった版からの移行用。会話の最後が質問のままで、回答がない場合だけ知らせる。
pub(crate) fn claude_question_pending(root: &Path, session: &str) -> bool {
    if !safe_session(session) {
        return false;
    }
    let Some(path) = claude_path(root, session) else {
        return false;
    };
    for line in read_tail(&path, 256 * 1024).lines().rev() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return false;
        };
        if v["isSidechain"] == true || !matches!(v["type"].as_str(), Some("assistant" | "user")) {
            continue;
        }
        return v["type"] == "assistant"
            && v["sessionId"] == session
            && v["message"]["content"].as_array().is_some_and(|blocks| {
                blocks
                    .iter()
                    .any(|b| b["type"] == "tool_use" && b["name"] == "AskUserQuestion")
            });
    }
    false
}

/// Stop が届かなかったときだけ使う。次のターンを過去の回答で終わらせないよう、末尾の 1 件だけを見る。
pub(crate) fn codex_completion(path: &Path, after: f64) -> Option<String> {
    let last = read_tail(path, TAIL_BYTES);
    let event: Value = serde_json::from_str(last.lines().next_back()?).ok()?;
    let payload = &event["payload"];
    if event["type"] != "event_msg"
        || payload["type"] != "task_complete"
        || parse_time(event["timestamp"].as_str()?)? <= after
    {
        return None;
    }
    payload["last_agent_message"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
}

/// エージェントの仕組みが差し込んだ発言 (コマンドの出力・通知・注意書き) は、利用者の発言として出さない
fn injected(text: &str) -> bool {
    let t = text.trim_start();
    [
        "<command-",
        "<local-command",
        "<system-reminder",
        "<task-notification",
        "<environment_context",
        "<user_instructions",
        "<turn_aborted",
        "Caveat:",
        // Esc で止めたときに claude が足す印 ("... for tool use" もある)
        "[Request interrupted by user",
        "# AGENTS.md instructions",
    ]
    .iter()
    .any(|p| t.starts_with(p))
}

fn texts(content: &Value, kind: &str) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter(|b| b["type"] == kind)
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => String::new(),
    }
}

fn message(time: f64, role: &str, text: &str) -> Value {
    json!({"time": time, "role": role, "kind": "send", "text": crate::server::mask_text(text.trim()), "source": "transcript"})
}

/// Codex の非同期の質問と連絡だけを取り出す。道具の引数や結果をそのまま Web に送らない。
/// 質問の候補は返信の下書き用。端末の番号付きメニューとは別に扱う。
fn user_messages(call: &Value, time: f64) -> Option<Vec<Value>> {
    let name = call["name"].as_str()?;
    if !matches!(
        name,
        "request_user_input_async" | "send_message_to_user_async"
    ) {
        return None;
    }
    let args: Value = serde_json::from_str(call["arguments"].as_str()?).ok()?;
    fn text(v: &Value) -> Option<&str> {
        v.as_str().map(str::trim).filter(|s| !s.is_empty())
    }
    if name == "send_message_to_user_async" {
        let mut m = message(time, "agent", text(&args["message"])?);
        m["kind"] = json!("notice");
        return Some(vec![m]);
    }
    Some(
        args["questions"]
            .as_array()?
            .iter()
            .filter_map(|q| {
                let mut m = message(time, "agent", text(&q["title"])?);
                m["kind"] = json!("question");
                m["suggestions"] = Value::Array(
                    q["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(text)
                        .map(crate::server::mask_text)
                        .map(Value::String)
                        .collect(),
                );
                Some(m)
            })
            .collect(),
    )
}

/// 1 行 1 JSON の記録から発言を取り出す (古い順、末尾の MAX_MESSAGES 件)
pub(crate) fn parse(agent: &str, body: &str) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut calls = HashMap::new();
    for l in body.lines() {
        let Ok(o) = serde_json::from_str::<Value>(l) else {
            continue;
        };
        let time = o["timestamp"].as_str().and_then(parse_time).unwrap_or(0.0);
        let (role, text) = match agent {
            "claude" => {
                // 中で動いた別のエージェント (サブエージェント)・道具の結果・差し込みは出さない
                if o["isSidechain"] == true || o["isMeta"] == true || !o["toolUseResult"].is_null()
                {
                    continue;
                }
                if o["origin"].is_object() && o["origin"]["kind"] != "human" {
                    continue;
                }
                match o["type"].as_str() {
                    Some("user") => ("user", texts(&o["message"]["content"], "text")),
                    Some("assistant") => ("agent", texts(&o["message"]["content"], "text")),
                    _ => continue,
                }
            }
            "codex" => {
                let p = &o["payload"];
                if o["type"] != "response_item" {
                    continue;
                }
                match p["type"].as_str() {
                    Some("function_call") => {
                        if let Some(id) = p["call_id"].as_str()
                            && let Some(messages) = user_messages(p, time)
                        {
                            calls.insert(id.to_string(), messages);
                        }
                        continue;
                    }
                    Some("function_call_output") => {
                        if let Some(id) = p["call_id"].as_str()
                            && let Some(messages) = calls.remove(id)
                            && let Some(result) = p["output"].as_str()
                            && serde_json::from_str::<Value>(result)
                                .is_ok_and(|v| v["accepted"] == true)
                        {
                            out.extend(messages);
                        }
                        continue;
                    }
                    Some("message") => {}
                    _ => continue,
                }
                match p["role"].as_str() {
                    Some("user") => ("user", texts(&p["content"], "input_text")),
                    Some("assistant") => ("agent", texts(&p["content"], "output_text")),
                    _ => continue,
                }
            }
            _ => return out,
        };
        if text.trim().is_empty() || (role == "user" && injected(&text)) {
            continue;
        }
        // claude は 1 つの返事を内容のかたまりごとに別の行へ書く。続いた返事の文は 1 つの吹き出しにまとめる
        if role == "agent"
            && let Some(last) = out.last_mut()
            && last["role"] == "agent"
            && last["kind"] == "send"
            && time - last["time"].as_f64().unwrap_or(0.0) < 120.0
        {
            let joined = format!(
                "{}\n\n{}",
                last["text"].as_str().unwrap_or(""),
                crate::server::mask_text(text.trim())
            );
            last["text"] = json!(joined);
            continue;
        }
        out.push(message(time, role, &text));
    }
    let skip = out.len().saturating_sub(MAX_MESSAGES);
    out.drain(..skip);
    out
}

pub(crate) fn read(agent: &str, path: &Path) -> Vec<Value> {
    parse(agent, &read_tail(path, TAIL_BYTES))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_question_pending_requires_an_unanswered_final_ask() {
        let root = std::env::temp_dir().join(format!("mdeck-ask-{}", std::process::id()));
        let dir = root.join("projects/work");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.jsonl");
        let ask = json!({"type":"assistant","sessionId":"session","message":{"content":[
            {"type":"tool_use","name":"AskUserQuestion","id":"q"}]}});
        let pending = |tail: &str| {
            std::fs::write(&path, format!("{ask}\n{tail}\n")).unwrap();
            claude_question_pending(&root, "session")
        };
        assert!(pending(r#"{"type":"summary"}"#));
        std::fs::write(dir.join("other.jsonl"), ask.to_string()).unwrap();
        assert!(!claude_question_pending(&root, "other"));
        assert!(!pending(
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"q"}]}}"#
        ));
        assert!(!pending(r#"{"type":"assistant","message":{"content":[]}}"#));
        assert!(!pending("{"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn codex_completion_requires_a_fresh_final_event() {
        let file = std::env::temp_dir().join(format!("mdeck-stop-{}", std::process::id()));
        let done = json!({"type":"event_msg","timestamp":"1970-01-01T00:00:10.500Z",
            "payload":{"type":"task_complete","last_agent_message":"修正済み"}});
        std::fs::write(&file, format!("{done}\n")).unwrap();
        assert_eq!(codex_completion(&file, 10.0).as_deref(), Some("修正済み"));
        assert_eq!(codex_completion(&file, 10.5), None);
        for next in [
            r#"{"type":"event_msg","payload":{"type":"task_started"}}"#,
            "{",
        ] {
            std::fs::write(&file, format!("{done}\n{next}")).unwrap();
            assert_eq!(codex_completion(&file, 10.0), None);
        }
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn times() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0.0));
        assert_eq!(parse_time("2026-12-15T00:41:19+09:00"), Some(1797262879.0));
        assert_eq!(parse_time("2026-12-14T15:41:19.500Z"), Some(1797262879.5));
        assert_eq!(parse_time("garbage"), None);
    }

    #[test]
    fn claude_transcript() {
        let lines = [
            json!({"type": "user", "timestamp": "2026-12-14T15:00:00Z", "message": {"role": "user", "content": "テストを流して"}, "origin": {"kind": "human"}}),
            json!({"type": "user", "timestamp": "2026-12-14T15:00:00Z", "isMeta": true, "message": {"role": "user", "content": "meta"}}),
            json!({"type": "user", "timestamp": "2026-12-14T15:00:01Z", "message": {"role": "user", "content": "<command-name>/model</command-name>"}}),
            json!({"type": "user", "timestamp": "2026-12-14T15:00:01Z", "message": {"role": "user", "content": [{"type": "text", "text": "[Request interrupted by user]"}]}}),
            json!({"type": "assistant", "timestamp": "2026-12-14T15:00:02Z", "message": {"role": "assistant", "content": [{"type": "thinking", "thinking": "hidden"}]}}),
            json!({"type": "assistant", "timestamp": "2026-12-14T15:00:03Z", "message": {"role": "assistant", "content": [{"type": "text", "text": "流します。"}]}}),
            json!({"type": "assistant", "timestamp": "2026-12-14T15:00:04Z", "message": {"role": "assistant", "content": [{"type": "tool_use", "name": "Bash"}]}}),
            json!({"type": "user", "timestamp": "2026-12-14T15:00:05Z", "toolUseResult": {}, "message": {"role": "user", "content": [{"type": "tool_result"}]}}),
            json!({"type": "assistant", "timestamp": "2026-12-14T15:00:09Z", "message": {"role": "assistant", "content": [{"type": "text", "text": "通りました。\n```\nexport API_KEY=sk-abcdefghijklmnop123\n```"}]}}),
            json!({"type": "assistant", "isSidechain": true, "timestamp": "2026-12-14T15:00:10Z", "message": {"role": "assistant", "content": [{"type": "text", "text": "sub"}]}}),
            json!({"type": "user", "timestamp": "2026-12-14T15:00:11Z", "origin": {"kind": "task-notification"}, "message": {"role": "user", "content": "done"}}),
        ];
        let body: String = lines.iter().map(|l| format!("{l}\nnot json\n")).collect();
        let m = parse("claude", &body);
        let got: Vec<(&str, &str)> = m
            .iter()
            .map(|x| (x["role"].as_str().unwrap(), x["text"].as_str().unwrap()))
            .collect();
        assert_eq!(
            got,
            [
                ("user", "テストを流して"),
                (
                    "agent",
                    "流します。\n\n通りました。\n```\nexport API_KEY=***\n```"
                )
            ]
        );
        assert_eq!(m[0]["time"], 1797260400.0);
    }

    #[test]
    fn masking_keeps_layout() {
        let t = "見て:\n    token=abcdef\n-----BEGIN PRIVATE KEY-----\nMIIB\n-----END PRIVATE KEY-----\n  ok  ";
        assert_eq!(
            crate::server::mask_text(t),
            "見て:\n    token=***\n***\n  ok  "
        );
    }

    #[test]
    fn codex_publishes_only_user_facing_messages() {
        let call = |name: &str, id: &str, args: Value| json!({"type":"response_item","timestamp":"2026-12-19T10:00:00Z","payload":{"type":"function_call","status":"completed","name":name,"arguments":args.to_string(),"call_id":id}});
        let result = |id: &str, accepted: bool| json!({"type":"response_item","payload":{"type":"function_call_output","call_id":id,"output":json!({"accepted":accepted,"extra":"hidden"}).to_string()}});
        let body = [
            call("exec", "a", json!({"message":"hidden"})),
            result("a", true),
            call("request_user_input_async", "b", json!({"questions":[
                {"title":"表示は？","options":["一覧","詳細","token=abcdef"],"hidden":"hidden"},
                {"title":"API_KEY=abcdef"}, {"title":"  "}, {"options":["hidden"]}
            ]})),
            result("b", true),
            call("send_message_to_user_async", "c", json!({"message":"案内","other":"hidden"})),
            result("c", true),
            call("request_user_input_async", "d", json!({"questions":[{"title":"hidden"}]})),
            result("d", false),
            json!({"type":"response_item","payload":{"type":"function_call","name":"request_user_input_async","arguments":"{"}}),
            json!({"type":"response_item","timestamp":"2026-12-19T10:00:01Z","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"完了"}]}}),
        ].iter().map(|v| format!("{v}\n")).collect::<String>();
        let m = parse("codex", &body);
        assert_eq!(m.len(), 4);
        assert_eq!(m[0]["kind"], "question");
        assert_eq!(m[0]["text"], "表示は？");
        assert_eq!(m[0]["suggestions"], json!(["一覧", "詳細", "token=***"]));
        assert_eq!(m[1]["text"], "API_KEY=***");
        assert_eq!(m[1]["suggestions"], json!([]));
        assert_eq!(m[2]["text"], "案内");
        assert_eq!(m[3]["text"], "完了");
        assert!(!json!(m).to_string().contains("hidden"));
    }

    #[test]
    fn codex_question_clears_after_reply() {
        let d = std::env::temp_dir().join(format!("mdeck-questions-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sessions")).unwrap();
        let path = d.join("sessions/rollout-now-session.jsonl");
        let question = json!({"type":"response_item","timestamp":"2026-12-14T15:00:00Z",
            "payload":{"type":"function_call","name":"request_user_input_async","call_id":"q",
                "arguments":json!({"questions":[{"title":"いつ？"}]}).to_string()}});
        let result = json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"q","output":"{\"accepted\":true}"}});
        let reply = json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"今日"}]}});
        let f = Finder::new(d.join("claude"), d.clone());
        std::fs::write(&path, format!("{question}\n{result}\n")).unwrap();
        assert_eq!(f.question_time("session"), Some(1797260400.0));
        assert_eq!(f.question_time("session"), Some(1797260400.0));
        std::fs::write(&path, format!("{question}\n{result}\n{reply}\n")).unwrap();
        assert_eq!(f.question_time("session"), None);
        assert_eq!(read("codex", &path)[0]["text"], "いつ？");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn codex_transcript() {
        let lines = [
            json!({"type": "session_meta", "timestamp": "2026-12-14T15:00:00Z", "payload": {}}),
            json!({"type": "response_item", "timestamp": "2026-12-14T15:00:00Z", "payload": {"type": "message", "role": "developer", "content": [{"type": "input_text", "text": "rules"}]}}),
            json!({"type": "response_item", "timestamp": "2026-12-14T15:00:00Z", "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "<environment_context>x</environment_context>"}]}}),
            json!({"type": "response_item", "timestamp": "2026-12-14T15:00:01Z", "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "直して"}, {"type": "input_image"}]}}),
            json!({"type": "response_item", "timestamp": "2026-12-14T15:00:05Z", "payload": {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "直しました"}]}}),
        ];
        let body: String = lines.iter().map(|l| format!("{l}\n")).collect();
        let got: Vec<String> = parse("codex", &body)
            .iter()
            .map(|x| {
                format!(
                    "{}:{}",
                    x["role"].as_str().unwrap(),
                    x["text"].as_str().unwrap()
                )
            })
            .collect();
        assert_eq!(got, ["user:直して", "agent:直しました"]);
    }

    #[test]
    fn finds_files_without_writing() {
        let d = std::env::temp_dir().join(format!("mdeck-tr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("claude/projects/-Users-x-repo")).unwrap();
        std::fs::create_dir_all(d.join("codex/sessions/2026/12/14")).unwrap();
        std::fs::write(d.join("claude/projects/-Users-x-repo/abc-123.jsonl"), "").unwrap();
        std::fs::write(
            d.join("codex/sessions/2026/12/14/rollout-2026-12-14T00-00-00-def-456.jsonl"),
            "",
        )
        .unwrap();
        let f = Finder::new(d.join("claude"), d.join("codex"));
        assert!(
            f.find("claude", "abc-123")
                .unwrap()
                .ends_with("abc-123.jsonl")
        );
        assert!(f.find("codex", "def-456").is_some());
        assert!(f.find("claude", "../../etc/passwd").is_none());
        assert!(f.find("claude", "nope").is_none());
        assert!(f.find("copilot", "abc-123").is_none());
    }
}
