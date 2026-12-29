//! Claude's dialogs as its `PermissionRequest` hook reports them, and the
//! answers that hook may give (measured: `docs/spike/claude-facts.md`, F14 to
//! F21).

use super::text::{clean_text, visible};
use super::{Call, Dialog, Ends};
use cthux_proto::{ChoiceOption, ChoiceQuestion, DialogAsk, DialogDecision, PermissionDetail};
use serde_json::{json, Map, Value};
use std::io::{Read, Seek, SeekFrom};

const ASK: &str = "AskUserQuestion";
/// How much of the end of Claude's transcript is read.
const TRANSCRIPT_TAIL: u64 = 1024 * 1024;

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

pub fn dialog(payload: &Value) -> Option<Dialog> {
    if str_of(payload, "hook_event_name") != Some("PermissionRequest") {
        return None;
    }
    let tool = str_of(payload, "tool_name")?;
    let input = payload.get("tool_input").unwrap_or(&Value::Null);
    let ask = match tool {
        // Its dialog offers more than a yes or no.
        "ExitPlanMode" => return None,
        ASK => DialogAsk::Choice { questions: questions(input)? },
        _ => {
            let (note, warnings, detail) = permission(tool, input);
            DialogAsk::Permission { tool: visible(tool), note, warnings, detail }
        }
    };
    let cut = payload.get("cthux_cut").and_then(Value::as_bool) == Some(true);
    Some(Dialog { ask, cut, call: call(payload)? })
}

pub fn opens(payload: &Value) -> Option<Call> {
    match str_of(payload, "hook_event_name")? {
        "PermissionRequest" => call(payload),
        // It says nothing of a tool, and no report tells that it is over.
        "Elicitation" => Some(Call { agent: agent(payload), tool: "Elicitation".into(), input: None }),
        _ => None,
    }
}

fn call(payload: &Value) -> Option<Call> {
    Some(Call { agent: agent(payload), tool: str_of(payload, "tool_name")?.into(), input: str_of(payload, "cthux_input").map(Into::into) })
}

/// The background agent it is from.
fn agent(payload: &Value) -> Option<String> {
    str_of(payload, "agent_id").map(Into::into)
}

/// `None`: Claude takes answers by the question's text, so equal ones can't
/// be told apart, and one without options has nothing to show.
fn questions(input: &Value) -> Option<Vec<ChoiceQuestion>> {
    let list = input.get("questions")?.as_array()?;
    let texts: Vec<&str> = list.iter().map(|q| str_of(q, "question")).collect::<Option<_>>()?;
    let distinct = texts.iter().enumerate().all(|(i, t)| !texts[..i].contains(t));
    if texts.is_empty() || !distinct {
        return None;
    }
    let question = |q: &Value| {
        let options = q.get("options")?.as_array()?.iter();
        let options: Vec<_> = options
            .map(|o| Some(ChoiceOption { label: visible(str_of(o, "label")?), description: filled(o, "description") }))
            .collect::<Option<_>>()?;
        (!options.is_empty()).then(|| ChoiceQuestion {
            text: visible(str_of(q, "question").unwrap_or_default()),
            header: filled(q, "header"),
            multiple: q.get("multiSelect").and_then(Value::as_bool) == Some(true),
            options,
        })
    };
    list.iter().map(question).collect()
}

fn filled(v: &Value, key: &str) -> Option<String> {
    str_of(v, key).filter(|t| !t.trim().is_empty()).map(visible)
}

/// What the tool is for, what to warn of, and what it would do. An input with
/// a part that isn't known here is shown as it is: nothing may be missing
/// from what the user allows.
fn permission(tool: &str, input: &Value) -> (Option<String>, Vec<String>, PermissionDetail) {
    let only = |known: &[&str]| input.as_object().is_some_and(|o| o.keys().all(|k| known.contains(&k.as_str())));
    let text = |key: &str| str_of(input, key).map(visible);
    let on = |key: &str| input.get(key).and_then(Value::as_bool) == Some(true);
    let known = match tool {
        "Bash" if only(&["command", "description", "timeout", "run_in_background", "dangerouslyDisableSandbox"]) => {
            text("command").map(|command| PermissionDetail::Command { command })
        }
        "Write" if only(&["file_path", "content"]) => {
            text("file_path").zip(text("content")).map(|(file, content)| PermissionDetail::Write { file, content })
        }
        "Edit" if only(&["file_path", "old_string", "new_string", "replace_all"]) => text("file_path")
            .zip(text("old_string"))
            .zip(text("new_string"))
            .map(|((file, old), new)| PermissionDetail::Edit { file, old, new, all: on("replace_all") }),
        _ => None,
    };
    let Some(detail) = known else {
        let input = serde_json::to_string_pretty(input).unwrap_or_default();
        return (None, vec![], PermissionDetail::Other { input: visible(&input) });
    };
    let how = [("run_in_background", "It runs in the background."), ("dangerouslyDisableSandbox", "It runs without the sandbox.")];
    let warnings = how.into_iter().filter(|(key, _)| on(key)).map(|(_, text)| text.into()).collect();
    (filled(input, "description"), warnings, detail)
}

/// What the hook prints for `decision`. Err: why it doesn't fit the dialog.
pub fn output(payload: &Value, dialog: &Dialog, decision: &DialogDecision) -> Result<Option<String>, String> {
    let decision = match (decision, &dialog.ask) {
        (DialogDecision::Terminal, _) => return Ok(None),
        _ if dialog.cut => return Err("It is too long to be answered here.".into()),
        (DialogDecision::Allow, DialogAsk::Permission { .. }) => json!({"behavior": "allow"}),
        (DialogDecision::Deny { reason }, _) => {
            let reason = reason.as_deref().map(|r| clean_text(r).trim().to_string()).filter(|r| !r.is_empty());
            json!({"behavior": "deny", "message": reason.unwrap_or_else(|| "The user denied this.".into())})
        }
        (DialogDecision::Choose { answers }, DialogAsk::Choice { questions }) => {
            let answers: Vec<String> = answers.iter().map(|a| clean_text(a).trim().to_string()).collect();
            if answers.len() != questions.len() || answers.iter().any(String::is_empty) {
                return Err("Every question needs an answer.".into());
            }
            // By their words in the payload, as Claude knows them.
            let asked = payload["tool_input"]["questions"].as_array().into_iter().flatten().filter_map(|q| str_of(q, "question"));
            let answers: Map<String, Value> = asked.map(Into::into).zip(answers.into_iter().map(Into::into)).collect();
            json!({"behavior": "allow", "updatedInput": {"questions": payload["tool_input"]["questions"], "answers": answers}})
        }
        _ => return Err("That is no answer to this dialog.".into()),
    };
    Ok(Some(json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": decision}}).to_string()))
}

/// `agents`: the report lists some that work in the background.
pub fn ends(payload: &Value, agents: bool) -> Option<Ends> {
    match str_of(payload, "hook_event_name")? {
        "PostToolUse" | "PostToolUseFailure" => call(payload).map(Ends::One),
        "Stop" if !agents => Some(Ends::All),
        // Compacting starts a session anew, but its agents work on.
        "SessionStart" if str_of(payload, "source") != Some("compact") => Some(Ends::All),
        "Stop" | "StopFailure" | "UserPromptSubmit" | "SessionStart" => Some(Ends::Main),
        _ => None,
    }
}

/// The last thing Claude wrote in the turn that goes on, from its transcript.
/// A background agent's words are in a file that the payload doesn't name.
pub fn said_before(payload: &Value) -> Option<String> {
    if agent(payload).is_some() {
        return None;
    }
    let mut file = std::fs::File::open(str_of(payload, "transcript_path")?).ok()?;
    let len = file.metadata().ok().filter(|m| m.is_file())?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TRANSCRIPT_TAIL))).ok()?;
    let mut tail = vec![];
    file.take(TRANSCRIPT_TAIL).read_to_end(&mut tail).ok()?;
    for line in tail.split(|&b| b == b'\n').rev() {
        // One that is cut, or still being written, is none.
        let Ok(entry) = serde_json::from_slice::<Value>(line) else { continue };
        let content = &entry["message"]["content"];
        let blocks = || content.as_array().into_iter().flatten();
        match str_of(&entry, "type") {
            Some("assistant") => {
                let text = blocks().filter_map(|b| str_of(b, "text")).map(|t| clean_text(t).trim().to_string()).rfind(|t| !t.is_empty());
                if text.is_some() {
                    return text;
                }
            }
            // A prompt, and not the result of a tool: the turn began here.
            Some("user") if content.is_string() || blocks().any(|b| str_of(b, "type") == Some("text")) => return None,
            _ => {}
        }
    }
    None
}
