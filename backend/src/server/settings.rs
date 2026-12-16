use super::*;
use std::hash::{Hash, Hasher};

// URLやヘッダーを画面に渡さず、並びが変わっても同じ登録だけを操作する。
fn key(h: &Value) -> String {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    h["url"].as_str().hash(&mut hash);
    format!("{:016x}", hash.finish())
}

fn snapshot(st: &State) -> Value {
    let mut destinations = vec![];
    for (owner, list) in &st.owner_webhooks {
        for h in list.as_array().into_iter().flatten() {
            destinations.push(
                json!({"owner":owner,"host":mask_url(h["url"].as_str().unwrap_or("")),"id":key(h)}),
            );
        }
    }
    json!({"ok":true,"destinations":destinations})
}

pub(super) fn handle(s: &Shared, r: &Value) -> Result<Value, String> {
    let action = r["action"]
        .as_str()
        .ok_or_else(|| invalid("action required"))?;
    match action {
        "read" => {}
        "add" | "remove" | "test" | "edit" => {
            let owner = owner_arg(r)?.ok_or_else(|| invalid("owner required"))?;
            let mut st = lock(s);
            let mut list = webhook_list(&st, Some(&owner));

            if action != "add" {
                let index = list
                    .iter()
                    .position(|h| r["id"] == key(h))
                    .ok_or_else(|| invalid("unknown destination"))?;
                if action == "test" {
                    let sock = st.sock.clone();
                    let h = list.remove(index);
                    drop(st);
                    let result = post_webhook(
                        &sock,
                        &h,
                        &json!({"event":"test","owner":owner,"message":"Test notification from MornDeck"}),
                    );
                    return Ok(json!({"ok":true,"http":result["http"]}));
                }
                list.remove(index);
            }
            if action != "remove" {
                let hook = parse_webhook(&json!({"url":r["url"]}))
                    .map_err(|_| invalid("invalid webhook URL"))?;
                if list.iter().any(|h| h["url"] == hook["url"]) {
                    return Err(invalid("already registered"));
                }
                list.push(hook);
            }
            store_webhooks(&mut st, Some(&owner), list)?;
        }
        _ => return Err(invalid("unknown action")),
    }
    Ok(snapshot(&lock(s)))
}

#[test]
fn settings_limit_actions_and_hide_secrets() {
    let s: Shared = Default::default();
    let dir = std::env::temp_dir().join(format!("mdeck-settings-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    lock(&s).sock = dir.join("t.sock").to_string_lossy().into_owned();
    assert!(handle(&s, &json!({"action":"shutdown"})).is_err());
    assert!(handle(&s, &json!({"action":"set","field":"links","value":false})).is_err());

    let out = handle(
        &s,
        &json!({"action":"add","owner":"demo","url":"https://example.org/hidden-path"}),
    )
    .unwrap();
    assert!(!out.to_string().contains("hidden-path"));
    let id = &out["destinations"][0]["id"];
    assert!(handle(&s, &json!({"action":"remove","owner":"other","id":id})).is_err());
    let out = handle(&s, &json!({"action":"remove","owner":"demo","id":id})).unwrap();
    assert_eq!(out["destinations"], json!([]));
    std::fs::remove_dir_all(dir).unwrap();
}
