//! Which session leads which, and the file that tells each one: the nearest
//! orchestrator above a session leads it, and decides for it if the user has
//! ticked that. Who is above is worked out
//! from the parents each time, never saved. The texts are the agent
//! adapter's.

use crate::agent::adapter_for;
use crate::registry::{Registry, Service, NOT_CLAUDE};
use crate::spawn;
use crate::store::{write_durable_private, StoredSession};
use cthux_proto::{build_id, validate_name, Agent, SessionInfo, Told};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::sync::Mutex;

/// Longest instructions, in characters (not bytes).
pub const MAX_INSTRUCTIONS_CHARS: usize = 8_000;

/// The length of a `hash`.
const HASH_LEN: usize = 8;

/// A session, as far as it matters for who decides.
#[derive(Debug, Clone, Copy)]
pub struct Node<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub parent: Option<&'a str>,
    pub orchestrator: bool,
    pub answers: bool,
    pub instructions: Option<&'a str>,
    pub instructions_hash: Option<&'a str>,
}

impl<'a> From<&'a SessionInfo> for Node<'a> {
    fn from(s: &'a SessionInfo) -> Self {
        Node {
            id: &s.id,
            name: &s.name,
            parent: s.parent.as_deref(),
            orchestrator: s.orchestrator,
            answers: s.answers,
            instructions: s.instructions.as_deref(),
            instructions_hash: s.instructions_hash.as_deref(),
        }
    }
}

impl<'a> Node<'a> {
    /// A saved session, with the `hash` of its instructions.
    pub fn of_saved(s: &'a StoredSession, instructions_hash: Option<&'a str>) -> Self {
        Node {
            id: &s.id,
            name: &s.name,
            parent: s.parent.as_deref(),
            orchestrator: s.orchestrator,
            answers: s.answers,
            instructions: s.instructions.as_deref(),
            instructions_hash,
        }
    }
}

/// What a session is told about who decides.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Authority {
    pub orchestrator: bool,
    /// As an orchestrator, it decides for those `below`.
    pub answers: bool,
    /// Id and name of its orchestrator.
    pub above: Option<(String, String)>,
    /// `above` decides for it.
    pub above_decides: bool,
    /// The names of those whose orchestrator it is.
    pub below: Vec<String>,
    /// An orchestrator's own; `None`: the prefilled ones.
    pub instructions: Option<String>,
    pub instructions_hash: Option<String>,
}

/// The nearest orchestrator up the parents of `id`.
fn above<'a>(id: &str, nodes: &[Node<'a>]) -> Option<Node<'a>> {
    let find = |id: &str| nodes.iter().find(|n| n.id == id).copied();
    let mut at = find(id)?;
    // Each step goes one up: more steps than sessions is a loop.
    for _ in 0..nodes.len() {
        at = find(at.parent?)?;
        if at.id == id {
            return None;
        }
        if at.orchestrator {
            return Some(at);
        }
    }
    None
}

/// Whether `id` is anywhere below `top`, whoever decides for it.
pub fn is_below(id: &str, top: &str, nodes: &[Node]) -> bool {
    let parent = |id: &str| nodes.iter().find(|n| n.id == id).and_then(|n| n.parent);
    // No more steps than sessions: there may be a loop.
    id != top && std::iter::successors(parent(id), |&p| parent(p)).take(nodes.len()).any(|p| p == top)
}

/// What session `id` is told, given all of them.
pub fn of(id: &str, nodes: &[Node]) -> Authority {
    let lead = above(id, nodes);
    let above_decides = lead.is_some_and(|n| n.answers);
    let above_it = lead.map(|n| (n.id.to_string(), n.name.to_string()));
    let Some(me) = nodes.iter().find(|n| n.id == id && n.orchestrator) else {
        return Authority { above: above_it, above_decides, ..Authority::default() };
    };
    let below = nodes.iter().filter(|n| above(n.id, nodes).is_some_and(|a| a.id == id));
    Authority {
        orchestrator: true,
        answers: me.answers,
        above: above_it,
        above_decides,
        below: below.map(|n| n.name.to_string()).collect(),
        instructions: me.instructions.map(Into::into),
        instructions_hash: me.instructions_hash.map(Into::into),
    }
}

/// The first line of the file: what a restart could change, in a form that
/// comes back from the running agent (see `told`). The sessions below aren't
/// in it: a change there asks for no restart.
pub fn key(a: &Authority) -> String {
    let (id, name) = a.above.as_ref().map_or(("-", "-"), |(id, name)| (id, name));
    let hash = a.instructions_hash.as_deref().unwrap_or("-");
    format!("{} {id} {name} {hash} {}{}", u8::from(a.orchestrator), u8::from(a.answers), u8::from(a.above_decides))
}

/// What a `key` says; `None` for anything else. One without the last part is
/// from before there was a choice: every orchestrator decided.
pub fn told(key: &str) -> Option<Told> {
    let parts: Vec<&str> = key.split(' ').collect();
    let (flag, id, name, hash, decides) = match parts[..] {
        [flag, id, name, hash] => (flag, id, name, hash, None),
        [flag, id, name, hash, decides] => (flag, id, name, hash, Some(decides)),
        _ => return None,
    };
    let orchestrator = match flag {
        "0" => false,
        "1" => true,
        _ => return None,
    };
    let (by, by_name) = match (id, name) {
        ("-", "-") => (None, None),
        _ if spawn::valid_id(id) && id != "-" && validate_name(name).is_ok() => (Some(id.into()), Some(name.into())),
        _ => return None,
    };
    let instructions = match hash {
        "-" => None,
        _ if hash.len() == HASH_LEN && hash.bytes().all(|b| b.is_ascii_hexdigit()) => Some(hash.into()),
        _ => return None,
    };
    let (answers, by_decides) = match decides {
        None => (orchestrator, by.is_some()),
        Some("00") => (false, false),
        Some("01") => (false, true),
        Some("10") => (true, false),
        Some("11") => (true, true),
        Some(_) => return None,
    };
    if (answers && !orchestrator) || (by_decides && by.is_none()) {
        return None;
    }
    Some(Told { orchestrator, answers, by, by_name, by_decides, instructions })
}

/// `SessionInfo::instructions_hash` of these instructions; the same in every
/// build, as it is compared with what a running agent was told.
pub fn hash(instructions: &str) -> String {
    let mut id = build_id(instructions.as_bytes());
    id.truncate(HASH_LEN);
    id
}

/// The instructions to save: trimmed, and without control characters but
/// newlines and tabs. `None`: there are none, or they are the `prefilled`
/// ones, which are to follow cthux's own text. Err: they are too long.
fn cleaned(instructions: &str, prefilled: &str) -> Result<Option<String>, String> {
    let text: String = instructions.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    let text = text.trim();
    if text.chars().count() > MAX_INSTRUCTIONS_CHARS {
        return Err("The instructions are longer than 8,000 characters.".into());
    }
    Ok((!text.is_empty() && text != prefilled).then(|| text.to_string()))
}

/// The whole file, or `None` for no file.
fn content(a: &Authority) -> Option<String> {
    // Also for a shell session: `claude` can be typed in it.
    let text = adapter_for(Agent::Claude).authority_text(a)?;
    Some(format!("{}\n{text}", key(a)))
}

/// The key of the warning of `warn_untold`.
fn untold(id: &str) -> String {
    format!("untold:{id}")
}

/// What each session's file holds, as last written (`None`: there is none).
#[derive(Default)]
pub(crate) struct Files(Mutex<HashMap<String, Option<String>>>);

impl Registry {
    pub(crate) fn nodes(&self) -> Vec<Node<'_>> {
        self.sessions.iter().map(Node::from).collect()
    }

    /// What the reserved session `me` is told, noted with its reservation:
    /// the orchestrator may end before it is live.
    pub(crate) fn told_at_start(&mut self, agent: Agent, me: Node) -> Authority {
        let told = of(me.id, &[self.nodes(), vec![me]].concat());
        if agent != Agent::Shell {
            self.note_start(me.id, told.above.as_ref().map(|(_, name)| name.clone()));
        }
        told
    }

    /// Brings `named` up to date with what the files are about to name.
    /// A session that runs only its shell has nobody who reads its file.
    pub(crate) fn note_named(&mut self) {
        let nodes = self.nodes();
        let now: Vec<(String, Option<String>)> = self
            .sessions
            .iter()
            .filter(|s| s.running_agent() != Agent::Shell)
            .map(|s| (s.id.clone(), above(&s.id, &nodes).map(|n| n.name.to_string())))
            .collect();
        self.named.retain(|id, _| now.iter().any(|(n, _)| n == id));
        for (id, name) in now {
            let names = self.named.entry(id).or_default();
            if let Some(name) = name.filter(|n| !names.contains(n)) {
                names.push(name);
            }
        }
    }

    /// cthux's part and the prefilled instructions of an orchestrator:
    /// session `id` as if it were one, else a new one below `parent`, that
    /// decides if it `answers`. Err: it can't be one.
    pub(crate) fn orchestrator_text(&self, parent: Option<&str>, id: Option<&str>, answers: bool) -> Result<(String, String), String> {
        let mut nodes = self.nodes();
        let (id, agent) = match id {
            Some(id) => (id, self.live(id).ok_or_else(|| format!("no session {id:?}"))?.agent),
            None => {
                // No session has this id or name.
                nodes.push(Node { id: "", name: "", parent, orchestrator: true, answers, instructions: None, instructions_hash: None });
                ("", Agent::Claude)
            }
        };
        for n in nodes.iter_mut().filter(|n| n.id == id) {
            n.orchestrator = true;
            n.answers = answers;
        }
        adapter_for(agent).orchestrator_text(&of(id, &nodes)).ok_or_else(|| NOT_CLAUDE.into())
    }

    /// The instructions to save for the orchestrator that
    /// `orchestrator_text` describes (see `cleaned`).
    pub(crate) fn instructions(&self, parent: Option<&str>, id: Option<&str>, answers: bool, given: Option<&str>) -> Result<Option<String>, String> {
        let (_, prefilled) = self.orchestrator_text(parent, id, answers)?;
        given.map_or(Ok(None), |i| cleaned(i, &prefilled))
    }
}

impl Service {
    /// Brings the files of the live sessions up to date: called with every
    /// save, so it touches only those whose content has changed. One that
    /// can't be written is tried again with the next save.
    pub fn sync_authority(&self, reg: &Registry) {
        let nodes = reg.nodes();
        self.authority.0.lock().unwrap_or_else(|e| e.into_inner()).retain(|id, _| {
            let live = reg.live(id).is_some();
            if !live {
                self.set_warning(&untold(id), None);
            }
            live
        });
        for n in &nodes {
            if let Err(e) = self.write_authority(n.id, &of(n.id, &nodes)) {
                eprintln!("rlyehd: {e}");
            }
        }
    }

    /// The agent of session `id` has started: warns if there is a text for it
    /// that couldn't be given to it, and `why`; `None`: it could. The warning
    /// goes with the text or the session, too.
    pub(crate) fn warn_untold(&self, id: &str, name: &str, why: Option<&str>) {
        let files = self.authority.0.lock().unwrap_or_else(|e| e.into_inner());
        let has_text = files.get(id).is_some_and(Option::is_some);
        self.set_warning(&untold(id), why.filter(|_| has_text).map(|why| format!("{name} couldn't be told who decides: {why}")));
    }

    /// Writes (or removes) the file of session `id`, whose folder is there,
    /// unless it holds that already. Err: why it couldn't, and then no agent
    /// may start: the old text could grant what was switched off since.
    pub(crate) fn write_authority(&self, id: &str, a: &Authority) -> Result<(), String> {
        let content = content(a);
        let mut files = self.authority.0.lock().unwrap_or_else(|e| e.into_inner());
        if files.get(id) == Some(&content) {
            return Ok(());
        }
        let path = self.layout.authority_file(id);
        let done = match &content {
            Some(text) => write_durable_private(&path, text.as_bytes()),
            None => std::fs::remove_file(&path).or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) }),
        };
        match done {
            Ok(()) => {
                if content.is_none() {
                    self.set_warning(&untold(id), None);
                }
                files.insert(id.to_string(), content);
                Ok(())
            }
            Err(e) => {
                files.remove(id);
                Err(format!("update {}: {e}", path.display()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Named as its id; `*` at the end of `id`: an orchestrator.
    fn node<'a>(id: &'a str, parent: Option<&'a str>) -> Node<'a> {
        let (id, orchestrator) = id.strip_suffix('*').map_or((id, false), |id| (id, true));
        Node { id, name: id, parent, orchestrator, answers: true, instructions: None, instructions_hash: None }
    }

    fn above_of(id: &str, nodes: &[Node]) -> Option<String> {
        of(id, nodes).above.map(|(id, _)| id)
    }

    #[test]
    fn the_nearest_one_decides() {
        let nodes = [node("a*", None), node("b*", Some("a")), node("c", Some("b")), node("d", Some("c"))];
        for (id, above) in [("a", None), ("b", Some("a")), ("c", Some("b")), ("d", Some("b"))] {
            assert_eq!(above_of(id, &nodes).as_deref(), above, "{id}");
        }
        for (id, below) in [("a", &["b"][..]), ("b", &["c", "d"]), ("c", &[]), ("d", &[])] {
            assert_eq!(of(id, &nodes).below, below, "{id}");
        }
        assert!(of("b", &nodes).orchestrator && !of("c", &nodes).orchestrator);
    }

    #[test]
    fn below_goes_all_the_way_down() {
        let nodes = [node("a*", None), node("b*", Some("a")), node("c", Some("b")), node("d", None), node("e", Some("f")), node("f", Some("e"))];
        let below = |top: &str| nodes.iter().map(|n| n.id).filter(|id| is_below(id, top, &nodes)).collect::<Vec<_>>();
        assert_eq!((below("a"), below("b"), below("c"), below("e")), (vec!["b", "c"], vec!["c"], vec![], vec!["f"]));
    }

    #[test]
    fn a_missing_parent_decides_nothing() {
        let nodes = [node("a*", None), node("c", Some("gone"))];
        assert_eq!(of("c", &nodes), Authority::default());
        assert_eq!(of("a", &nodes).below, [""; 0]);
        assert_eq!(of("nobody", &nodes), Authority::default());
    }

    #[test]
    fn a_loop_ends() {
        let nodes = [node("a*", Some("b")), node("b", Some("a")), node("c", Some("d")), node("d", Some("c")), node("e", Some("c"))];
        assert_eq!(above_of("a", &nodes), None, "it doesn't decide for itself");
        assert_eq!(above_of("b", &nodes).as_deref(), Some("a"));
        assert_eq!(above_of("c", &nodes), None);
        assert_eq!(above_of("e", &nodes), None);
    }

    /// Whether an orchestrator decides goes by its own box alone.
    #[test]
    fn the_nearest_ones_box_counts() {
        for on in [true, false] {
            let nodes = [Node { answers: !on, ..node("a*", None) }, Node { answers: on, ..node("b*", Some("a")) }, node("c", Some("b"))];
            let [a, b, c] = ["a", "b", "c"].map(|id| of(id, &nodes));
            assert_eq!((a.answers, b.answers, c.answers), (!on, on, false));
            assert_eq!((a.above_decides, b.above_decides, c.above_decides), (false, !on, on));
        }
    }

    #[test]
    fn keys_round_trip() {
        let lead = Some(("ab12cd34".to_string(), "lead-92".to_string()));
        for (orchestrator, answers, above, above_decides, instructions_hash, want) in [
            (false, false, None, false, None, "0 - - - 00"),
            (false, false, lead.clone(), true, None, "0 ab12cd34 lead-92 - 01"),
            (false, false, lead.clone(), false, None, "0 ab12cd34 lead-92 - 00"),
            (true, true, lead.clone(), false, None, "1 ab12cd34 lead-92 - 10"),
            (true, false, lead.clone(), true, None, "1 ab12cd34 lead-92 - 01"),
            (true, false, None, false, Some(hash("Ask me.")), &format!("1 - - {} 00", hash("Ask me."))),
        ] {
            let a = Authority { orchestrator, answers, above, above_decides, instructions_hash, ..Authority::default() };
            assert_eq!(key(&a), want);
            let (by, by_name) = a.above.unzip();
            assert_eq!(told(want), Some(Told { orchestrator, answers, by, by_name, by_decides: above_decides, instructions: a.instructions_hash }));
        }
        for bad in [
            "x", "", "old", "1 ab lead", "1 ab lead - - -", "2 ab lead -", "0 - lead -", "0 ab - -", "0 ../x lead -", "1 - - xyz", "0 - - -\n",
            "1 ab lead - -", "0 - - - 0", "0 - - - 2x", "0 - - - 000", "0 - - - 10", "0 - - - 01",
        ] {
            assert_eq!(told(bad), None, "{bad:?}");
        }
    }

    /// A Claude that still runs since before the choice reports four parts.
    #[test]
    fn old_keys_were_told_of_a_deciding_one() {
        let said = |key: &str| told(key).map(|t| (t.answers, t.by_decides));
        assert_eq!(said("0 - - -"), Some((false, false)));
        assert_eq!(said("0 ab12cd34 lead-92 -"), Some((false, true)));
        assert_eq!(said("1 - - -"), Some((true, false)));
        assert_eq!(said("1 ab12cd34 lead-92 0a1b2c3d"), Some((true, true)));
    }

    #[test]
    fn the_hash_is_the_same_in_every_build() {
        assert_eq!(hash("abc"), "ba7816bf");
    }

    #[test]
    fn instructions_are_cleaned() {
        let clean = |s: &str| cleaned(s, "Prefilled.");
        assert_eq!(clean("  a\r\n\tb\u{1b}[0m\0 \n"), Ok(Some("a\n\tb[0m".into())));
        assert_eq!(clean(" \n\t\u{7} "), Ok(None));
        assert_eq!(clean("\nPrefilled. "), Ok(None));
        let most = "ü".repeat(MAX_INSTRUCTIONS_CHARS);
        assert_eq!(clean(&format!(" {most} ")), Ok(Some(most.clone())));
        assert!(clean(&format!("{most}x")).is_err());
    }
}
