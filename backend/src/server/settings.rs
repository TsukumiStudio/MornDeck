use super::*;
use std::hash::{Hash, Hasher};

// URLやヘッダーを画面に渡さず、並びが変わっても同じ登録だけを操作する。
fn key(h: &Value) -> String {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    h["url"].as_str().hash(&mut hash);
    format!("{:016x}", hash.finish())
}

fn snapshot(st: &State) -> Value {
    let a = &st.alerts;
    let mut destinations = vec![];
    for (owner, list) in &st.owner_webhooks {
        for h in list.as_array().into_iter().flatten() {
            destinations.push(
                json!({"owner":owner,"host":mask_url(h["url"].as_str().unwrap_or("")),"id":key(h)}),
            );
        }
    }
    let hooks: Vec<_> = st
        .hooks
        .iter()
        .map(|(name, status)| json!({"name":name,"status":status.label(name)}))
        .collect();
    let now = now_secs();
    let meters:Vec<_>=["Claude","Claude 5h","Codex","Copilot"].into_iter().zip(st.usage).filter_map(|(name,w)|{
 use crate::usage::{fresh,ahead,fmt_ahead,fmt_left};
 let w=fresh(w?,now);
 Some(json!({"name":name,"used":w.used,"pace":fmt_ahead(ahead(w,now)),"left":fmt_left(w,now)}))
 }).collect();
    json!({"ok":true,"version":env!("CARGO_PKG_VERSION"),"update":st.update,"hooks":hooks,"destinations":destinations,"meters":meters,
 "sounds":sounds(),"sound":a.sound,"notify":a.notify,"quiet_hooked":a.quiet_hooked,"links":a.links,"completion":a.completion,"usage":a.usage,"preview":a.preview,"preview_width":a.preview_width,"sidebar":st.sidebar,"hidden":st.hidden})
}

pub(super) fn handle(s: &Shared, r: &Value) -> Result<Value, String> {
    let action = r["action"]
        .as_str()
        .ok_or_else(|| invalid("action required"))?;
    match action {
        "read" => {}
        "check" => {
            let update = check_update()?;
            lock(s).update = update;
        }
        "upgrade" => {
            let version = lock(s)
                .update
                .clone()
                .ok_or_else(|| invalid("check for updates first"))?;
            if r["version"] != version {
                return Err(invalid("version changed"));
            }
            new_tab(
                s,
                None,
                Some(&upgrade_cmd()),
                None,
                false,
                Some("morndeck-app".into()),
                false,
            )?;
        }
        "hook" => {
            let agent = match r["agent"].as_str() {
                Some(a @ ("claude" | "codex" | "copilot")) => a,
                _ => return Err(invalid("agent")),
            };
            let mode = match r["mode"].as_str() {
                Some(m @ ("default" | "remove")) => m,
                Some(m @ ("settings" | "plugin")) if agent == "claude" => m,
                _ => return Err(invalid("mode")),
            };
            let result = ui::change_hook(agent, mode);
            let hooks = hooks::status();
            lock(s).hooks = hooks;
            result.map_err(|_| "failed: hook change failed".to_string())?;
        }
        "alert" => {
            let alerts = lock(s).alerts.clone();
            return Ok(json!({"ok":true,"report":test_alerts(&alerts,"")}));
        }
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
        "set" => {
            let mut st = lock(s);
            let v = &r["value"];
            let flag = || v.as_bool().ok_or_else(|| invalid("boolean required"));
            let width = || {
                v.as_i64()
                    .filter(|n| (1..=10000).contains(n))
                    .map(|n| n as i32)
                    .ok_or_else(|| invalid("width"))
            };
            match r["field"].as_str().unwrap_or("") {
                "hidden" => set_hidden(s, &mut st, flag()?),
                "sidebar" => set_sidebar(s, &mut st, width()?),
                "preview_width" => set_preview_width(
                    s,
                    &mut st,
                    if v.is_null() { None } else { Some(width()?) },
                    false,
                ),
                "usage" => {
                    st.alerts.usage = flag()?;
                    if !st.alerts.usage {
                        st.usage = [None; 4]
                    }
                }
                "links" => st.alerts.links = flag()?,
                "completion" => st.alerts.completion = flag()?,
                "preview" => st.alerts.preview = flag()?,
                "notify" => st.alerts.notify = flag()?,
                "quiet_hooked" => st.alerts.quiet_hooked = flag()?,
                "sound" => {
                    st.alerts.sound = if v.is_null() {
                        None
                    } else {
                        Some(
                            sounds()
                                .into_iter()
                                .find(|n| v == n)
                                .ok_or_else(|| invalid("sound"))?,
                        )
                    }
                }
                _ => return Err(invalid("unknown setting")),
            }
            save_alerts(&st.sock, &st.alerts);
            mark(s, &mut st);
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
    let out = handle(&s, &json!({"action":"set","field":"links","value":false})).unwrap();
    assert_eq!(out["links"], false);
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
