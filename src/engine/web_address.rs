//! Web addresses as people type them.

/// Complete what the user has typed or pasted to a web address.
pub fn web_address(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() || t.contains(char::is_whitespace) {
        return None;
    }
    let full = if t.contains("://") {
        t.to_owned()
    } else {
        format!("https://{t}")
    };
    let url = url::Url::parse(&full).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host_str()?.contains('.'))
        .then(|| url.to_string())
}
