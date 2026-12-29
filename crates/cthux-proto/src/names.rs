use crate::ProtoError;

pub fn new_session_id() -> String {
    let mut b = [0u8; 4];
    getrandom::getrandom(&mut b).expect("os randomness unavailable");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// `^[A-Za-z0-9][A-Za-z0-9._-]{0,39}$`
pub fn validate_name(name: &str) -> Result<(), ProtoError> {
    let bytes = name.as_bytes();
    let ok = !bytes.is_empty()
        && bytes.len() <= MAX_NAME_LEN
        && bytes[0].is_ascii_alphanumeric()
        && bytes.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'));
    if ok {
        Ok(())
    } else {
        Err(ProtoError::InvalidName(name.to_string()))
    }
}

pub const MAX_NAME_LEN: usize = 40;

/// First free `<base>-<n>` (n >= 2), where `base` is `wanted` cut short
/// enough that the result never exceeds `MAX_NAME_LEN` bytes.
pub fn suggest_name(taken: &[&str], wanted: &str) -> String {
    let mut n: u32 = 2;
    loop {
        let suffix = format!("-{n}");
        let mut end = wanted.len().min(MAX_NAME_LEN.saturating_sub(suffix.len()));
        while !wanted.is_char_boundary(end) {
            end -= 1;
        }
        let cand = format!("{}{suffix}", &wanted[..end]);
        if !taken.contains(&cand.as_str()) {
            return cand;
        }
        n += 1;
    }
}

/// Leaves room for `-2` to `-999`, so that `suggest_name` never cuts into the
/// issue's number.
const MAX_ISSUE_NAME_LEN: usize = MAX_NAME_LEN - 4;

/// The name of a session made for issue `key`: `<workspace>-<number>`, like
/// `web-858`; `issue-858` if the workspace's name has nothing usable. A key
/// like `SHOP-12` names its project itself.
pub fn issue_session_name(workspace: &str, key: &str) -> String {
    let key = slug(key);
    if key.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return key;
    }
    let mut prefix = slug(workspace);
    // All ASCII, so any cut is on a character.
    prefix.truncate(MAX_ISSUE_NAME_LEN.saturating_sub(key.len() + 1));
    let prefix = prefix.trim_end_matches('-');
    format!("{}-{key}", if prefix.is_empty() { "issue" } else { prefix })
}

/// `s` in lowercase ASCII letters and digits, with one dash for each run of
/// anything else, and none at the ends.
fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        match c {
            'a'..='z' | '0'..='9' => out.push(c),
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            _ if !out.is_empty() && !out.ends_with('-') => out.push('-'),
            _ => {}
        }
    }
    out.truncate(out.trim_end_matches('-').len());
    out
}
