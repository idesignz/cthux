//! The log of messages one session sent another, as cthux saw them: the
//! sender's side (`Seen::Sent`) and the receiver's (`Seen::Received`) of
//! one message are matched into a single entry. Pure logic; the registry
//! owns the log and decides when to save it.

use crate::agent::text::{clean_text, cut, first_line};
use cthux_proto::MessageInfo;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const MAX_MESSAGES: usize = 500;
/// Below `cthux-hook`'s 16 KiB per string: it cuts a sender's text alone,
/// but a receiver's text together with the `<cross-session-message …>`
/// wrapper around it. Capped at this, both ends of a long message keep the
/// same prefix and still match.
pub const MAX_TEXT_BYTES: usize = 15 * 1024;
const MAX_SUMMARY_CHARS: usize = 200;

/// One end of a message, as an agent adapter saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seen {
    Sent { to_name: String, text: String, summary: Option<String> },
    Received { from_name: String, text: String },
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageLog {
    messages: Vec<MessageInfo>,
    next_id: u64,
    /// Ids of messages a receive created before any send matched them
    /// (the receiver's hook can beat the sender's); a late send adopts one.
    #[serde(skip)]
    receive_only: Vec<u64>,
}

/// How long a receive-only message waits for its send.
const ADOPT_WINDOW_MS: u64 = 60_000;
const MAX_RECEIVE_ONLY: usize = 64;

/// Cleaned, and at most `MAX_TEXT_BYTES` (cut at a char boundary, then `…`).
fn capped(s: &str) -> String {
    let s = clean_text(s);
    if s.len() <= MAX_TEXT_BYTES {
        return s;
    }
    let mut end = MAX_TEXT_BYTES;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

/// `&lt; &gt; &amp; &quot; &apos;` decoded (`&amp;` last, so `&amp;lt;` stays `&lt;`).
fn decode_entities(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

impl MessageLog {
    /// Records what session `me_id` (named `me_name`) saw; returns the
    /// message added or changed. `id_of` resolves a session name to its id.
    /// A send to a name no live session has (Claude's own subagents and
    /// teammates use the same tool) records nothing: `None`.
    pub fn record(
        &mut self,
        me_id: &str,
        me_name: &str,
        seen: Seen,
        now_ms: u64,
        id_of: impl Fn(&str) -> Option<String>,
    ) -> Option<MessageInfo> {
        let messages = &self.messages;
        self.receive_only.retain(|id| messages.iter().any(|m| m.id == *id && now_ms.saturating_sub(m.at) <= ADOPT_WINDOW_MS));
        let info = match seen {
            Seen::Sent { to_name, text, summary } => {
                let to = id_of(&to_name)?;
                let text = capped(&text);
                let summary = summary.and_then(|s| first_line(&s)).map(|s| cut(&s, MAX_SUMMARY_CHARS));
                let adopt = self.receive_only.iter().position(|id| {
                    self.messages.iter().any(|m| {
                        m.id == *id
                            && m.from_name == me_name
                            && (m.to.as_deref() == Some(to.as_str()) || m.to_name == to_name)
                            && (m.text.trim() == text.trim() || capped(&decode_entities(&m.text)).trim() == text.trim())
                    })
                });
                if let Some(i) = adopt {
                    let id = self.receive_only.remove(i);
                    if let Some(m) = self.messages.iter_mut().find(|m| m.id == id) {
                        m.from.get_or_insert_with(|| me_id.to_string());
                        m.summary = summary;
                        return Some(m.clone());
                    }
                }
                let m = self.new_message(MessageInfo {
                    id: 0,
                    from: Some(me_id.to_string()),
                    from_name: me_name.to_string(),
                    to: Some(to),
                    to_name,
                    text,
                    summary,
                    at: now_ms,
                    read: false,
                });
                m
            }
            Seen::Received { from_name, text } => {
                let plain = capped(&text);
                let decoded = capped(&decode_entities(&clean_text(&text)));
                let found = self.messages.iter_mut().find(|m| {
                    !m.read
                        && m.from_name == from_name
                        && (m.to.as_deref() == Some(me_id) || (m.to.is_none() && m.to_name == me_name))
                        && (m.text.trim() == plain.trim() || m.text.trim() == decoded.trim())
                });
                if let Some(m) = found {
                    m.read = true;
                    // A send logged with no recipient id (before such sends
                    // were dropped) gets the receiver's.
                    m.to.get_or_insert_with(|| me_id.to_string());
                    return Some(m.clone());
                }
                let m = self.new_message(MessageInfo {
                    id: 0,
                    from: id_of(&from_name),
                    from_name,
                    to: Some(me_id.to_string()),
                    to_name: me_name.to_string(),
                    text: plain,
                    summary: None,
                    at: now_ms,
                    read: true,
                });
                self.receive_only.push(m.id);
                if self.receive_only.len() > MAX_RECEIVE_ONLY {
                    self.receive_only.remove(0);
                }
                m
            }
        };
        Some(info)
    }

    fn new_message(&mut self, mut m: MessageInfo) -> MessageInfo {
        m.id = self.next_id;
        self.next_id += 1;
        self.messages.push(m.clone());
        if self.messages.len() > MAX_MESSAGES {
            let drop = self.messages.len() - MAX_MESSAGES;
            self.messages.drain(..drop);
        }
        m
    }

    pub fn all(&self) -> &[MessageInfo] {
        &self.messages
    }

    /// A missing file gives an empty log. One that can't be read or parsed
    /// is renamed aside (never overwritten), and the log starts empty; the
    /// warning text then says so. If it can't be moved, it stays in place
    /// and the caller must not save over it.
    pub fn load(path: &Path) -> (MessageLog, Option<String>) {
        crate::store::load_or_set_aside(
            path,
            "messages",
            |why, name| format!("The message history couldn't be read ({why}). It was moved to {name}, and the history started empty."),
            |why| format!("The message history couldn't be read ({why}) and was left as it is. New messages aren't saved until cthux restarts."),
        )
    }

    /// Temp file, fsync, rename, fsync the folder.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        crate::store::write_durable(path, &serde_json::to_vec(self).expect("messages serialize"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: &str) -> Option<String> {
        match n {
            "a" => Some("id-a".into()),
            "b" => Some("id-b".into()),
            _ => None,
        }
    }

    fn sent(to: &str, text: &str) -> Seen {
        Seen::Sent { to_name: to.into(), text: text.into(), summary: None }
    }

    fn recv(from: &str, text: &str) -> Seen {
        Seen::Received { from_name: from.into(), text: text.into() }
    }

    #[test]
    fn sent_then_received_is_one_read_message() {
        let mut log = MessageLog::default();
        let m = log.record("id-a", "a", Seen::Sent { to_name: "b".into(), text: "hi".into(), summary: Some("  greet\nmore ".into()) }, 10, names).unwrap();
        assert_eq!((m.id, m.from.as_deref(), m.to.as_deref(), m.read), (0, Some("id-a"), Some("id-b"), false));
        assert_eq!(m.summary.as_deref(), Some("greet"));
        let r = log.record("id-b", "b", recv("a", "hi\n"), 20, names).unwrap();
        assert_eq!((r.id, r.read, r.at), (0, true, 10));
        assert_eq!(log.all().len(), 1);
        assert!(log.all()[0].read);
    }

    #[test]
    fn received_without_send_is_added_read() {
        let mut log = MessageLog::default();
        let m = log.record("id-b", "b", recv("cmux-main", "yo"), 5, names).unwrap();
        assert_eq!((m.from, m.to.as_deref(), m.read, m.summary), (None, Some("id-b"), true, None));
        let m = log.record("id-b", "b", recv("a", "yo"), 6, names).unwrap();
        assert_eq!(m.from.as_deref(), Some("id-a"));
        assert_eq!(log.all().len(), 2);
    }

    #[test]
    fn identical_texts_match_in_order() {
        let mut log = MessageLog::default();
        log.record("id-a", "a", sent("b", "same"), 1, names);
        log.record("id-a", "a", sent("b", "same"), 2, names);
        let r = log.record("id-b", "b", recv("a", "same"), 3, names).unwrap();
        assert_eq!(r.id, 0);
        assert_eq!(log.all().iter().map(|m| m.read).collect::<Vec<_>>(), [true, false]);
    }

    #[test]
    fn entity_decoded_text_matches() {
        let mut log = MessageLog::default();
        log.record("id-a", "a", sent("b", "if a < b && \"c\" > 'd'"), 1, names);
        let r = log.record("id-b", "b", recv("a", "if a &lt; b &amp;&amp; &quot;c&quot; &gt; &apos;d&apos;"), 2, names).unwrap();
        assert_eq!((r.id, r.read), (0, true));
        assert_eq!(log.all().len(), 1);
    }

    #[test]
    fn send_to_an_unknown_recipient_is_not_recorded() {
        // Claude's own subagents and teammates get `SendMessage` too: no
        // cthux session of that name, no message.
        let mut log = MessageLog::default();
        assert_eq!(log.record("id-a", "a", sent("outsider", "x"), 1, names), None);
        assert_eq!(log, MessageLog::default(), "nothing recorded, no id used");
        // Receives from senders cthux does not know still count.
        let r = log.record("id-b", "b", recv("outsider", "y"), 2, names).unwrap();
        assert_eq!((r.id, r.from, r.read), (0, None, true));
    }

    #[test]
    fn an_old_send_to_an_unknown_name_is_still_received() {
        // Logs from before this rule hold sends with no recipient id.
        let dir = std::env::temp_dir().join(format!("rlyehd-msg-old-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("messages.json");
        let old = r#"{"messages":[{"id":4,"from":"id-a","from_name":"a","to":null,"to_name":"outsider","text":"x","summary":null,"at":1,"read":false}],"next_id":5}"#;
        std::fs::write(&path, old).unwrap();
        let mut log = MessageLog::load(&path).0;
        // A session of that name, live now, receives it.
        let r = log.record("id-o", "outsider", recv("a", "x"), 2, names).unwrap();
        assert_eq!((r.id, r.read, r.to.as_deref()), (4, true, Some("id-o")));
        assert_eq!(log.all().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn received_before_sent_is_one_read_message() {
        let mut log = MessageLog::default();
        let r = log.record("id-b", "b", recv("a", "hi"), 1_000, names).unwrap();
        let s = log.record("id-a", "a", Seen::Sent { to_name: "b".into(), text: "hi".into(), summary: Some("greet".into()) }, 1_050, names).unwrap();
        assert_eq!(s.id, r.id);
        assert_eq!(log.all().len(), 1);
        let m = &log.all()[0];
        assert_eq!((m.read, m.from.as_deref(), m.summary.as_deref(), m.at), (true, Some("id-a"), Some("greet"), 1_000));
    }

    #[test]
    fn a_late_send_is_not_adopted() {
        let mut log = MessageLog::default();
        log.record("id-b", "b", recv("a", "hi"), 0, names);
        let s = log.record("id-a", "a", sent("b", "hi"), 61_000, names).unwrap();
        assert_eq!((s.id, s.read), (1, false));
        assert_eq!(log.all().len(), 2);
    }

    #[test]
    fn adopted_once_only() {
        let mut log = MessageLog::default();
        log.record("id-b", "b", recv("a", "hi"), 0, names);
        assert_eq!(log.record("id-a", "a", sent("b", "hi"), 10, names).unwrap().id, 0);
        let second = log.record("id-a", "a", sent("b", "hi"), 20, names).unwrap();
        assert_eq!((second.id, second.read), (1, false));
        assert_eq!(log.all().len(), 2);
    }

    /// claim: messages.limit
    #[test]
    fn keeps_the_newest_500() {
        let mut log = MessageLog::default();
        for i in 0..MAX_MESSAGES + 3 {
            log.record("id-a", "a", sent("b", &format!("m{i}")), i as u64, names);
        }
        assert_eq!(log.all().len(), MAX_MESSAGES);
        assert_eq!(log.all()[0].id, 3);
        assert_eq!(log.all().last().unwrap().id, (MAX_MESSAGES + 2) as u64);
    }

    #[test]
    fn text_capped_at_15k_on_a_char_boundary() {
        let mut log = MessageLog::default();
        // 3-byte chars after two 1-byte ones: the cap falls inside a char.
        let m = log.record("id-a", "a", sent("b", &format!("ab{}", "€".repeat(10_000))), 1, names).unwrap();
        assert!(m.text.ends_with('…'));
        assert_eq!(m.text.len(), 15 * 1024 - 1 + '…'.len_utf8());
        let ok = log.record("id-a", "a", sent("b", "short"), 2, names).unwrap();
        assert_eq!(ok.text, "short");
    }

    /// What `cthux-hook` does to every string in a payload: at most 16 KiB,
    /// cut at a char boundary, then `…`.
    fn hook_cut(s: &str) -> String {
        const MAX_STRING: usize = 16 * 1024;
        if s.len() <= MAX_STRING {
            return s.to_string();
        }
        let mut end = MAX_STRING;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &s[..end])
    }

    /// The body of a receiver's prompt as the hook cut it: the whole
    /// `<cross-session-message …>` prompt is one string, so its end (and
    /// the closing tag) is what goes.
    fn received_body(from: &str, body: &str) -> String {
        let open = format!("<cross-session-message from-name=\"{from}\">\n");
        let prompt = hook_cut(&format!("{open}{body}\n</cross-session-message>"));
        prompt.strip_prefix(&open).unwrap().to_string()
    }

    #[test]
    fn a_long_message_cut_by_the_hook_still_matches() {
        // 20 KiB, with a 3-byte char now and then.
        let body: String = (0..2048).map(|i| if i % 7 == 0 { "€-message" } else { "0123456789" }).collect();
        assert!(body.len() > 20 * 1024 - 1024);
        let (sent_text, recv_text) = (hook_cut(&body), received_body("a", &body));
        assert_ne!(sent_text, recv_text, "the two ends arrive cut differently");
        let mut log = MessageLog::default();
        log.record("id-a", "a", sent("b", &sent_text), 1, names);
        let r = log.record("id-b", "b", recv("a", &recv_text), 2, names).unwrap();
        assert_eq!((r.id, r.read), (0, true));
        assert_eq!(log.all().len(), 1);
        // And when the receive comes first.
        let mut log = MessageLog::default();
        log.record("id-b", "b", recv("a", &recv_text), 1, names);
        let s = log.record("id-a", "a", sent("b", &sent_text), 2, names).unwrap();
        assert_eq!((s.id, s.read), (0, true));
        assert_eq!(log.all().len(), 1);
    }

    #[test]
    fn ids_increase_across_save_and_load() {
        let dir = std::env::temp_dir().join(format!("rlyehd-msg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("messages.json");
        let mut log = MessageLog::default();
        log.record("id-a", "a", sent("b", "one"), 1, names);
        log.save(&path).unwrap();
        let mut loaded = MessageLog::load(&path).0;
        assert_eq!(loaded, log);
        let m = loaded.record("id-a", "a", sent("b", "two"), 2, names).unwrap();
        assert_eq!(m.id, 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn corrupt_messages_file_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("rlyehd-msg-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("messages.json");
        assert_eq!(MessageLog::load(&path), (MessageLog::default(), None));
        std::fs::write(&path, "{oops").unwrap();
        let (log, warning) = MessageLog::load(&path);
        assert_eq!(log, MessageLog::default());
        let warning = warning.expect("a warning");
        assert!(warning.starts_with("The message history couldn't be read ("), "{warning}");
        assert!(warning.contains(". It was moved to messages.json.unreadable-"), "{warning}");
        assert!(warning.ends_with(", and the history started empty."), "{warning}");
        assert!(!path.exists());
        let aside: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("messages.json.unreadable-"))
            .collect();
        assert_eq!(aside.len(), 1);
        assert_eq!(std::fs::read(&aside[0]).unwrap(), b"{oops");
        log.save(&path).unwrap();
        assert_eq!(MessageLog::load(&path), (MessageLog::default(), None));
        assert_eq!(std::fs::read(&aside[0]).unwrap(), b"{oops", "left alone");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn messages_file_that_cannot_be_set_aside_stays() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rlyehd-msg-stuck-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("messages.json");
        std::fs::write(&path, "{oops").unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let (log, warning) = MessageLog::load(&path);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(log, MessageLog::default());
        let warning = warning.expect("a warning");
        assert!(warning.starts_with("The message history couldn't be read ("), "{warning}");
        assert!(warning.ends_with(") and was left as it is. New messages aren't saved until cthux restarts."), "{warning}");
        assert_eq!(std::fs::read(&path).unwrap(), b"{oops");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
