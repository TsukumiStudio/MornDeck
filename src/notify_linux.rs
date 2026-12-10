//! Linux の通知 (notify-send)

pub fn post(subtitle: &str, body: &str, _click: &str) -> Result<(), String> {
    let st = std::process::Command::new("notify-send")
        .args(["--", "MornDeck", &format!("{subtitle}\n{body}")])
        .status()
        .map_err(|e| format!("notify-send: {e}"))?;
    if st.success() {
        Ok(())
    } else {
        Err(format!("notify-send exit code {}", st.code().unwrap_or(-1)))
    }
}

/// mdeck notify (macOS では MornDeck.app として呼ばれる)。ここでは post と同じ
pub fn post_here(subtitle: &str, body: &str, click: &str) -> Result<(), String> {
    post(subtitle, body, click)
}
