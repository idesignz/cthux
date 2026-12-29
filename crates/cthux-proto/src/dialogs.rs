//! Dialogs of an agent that wait for the user's decision in the app.

use serde::{Deserialize, Serialize};

/// A dialog that the app can answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogInfo {
    /// Unique while rlyehd runs.
    pub id: u64,
    /// Milliseconds since the epoch.
    pub at: u64,
    /// It is from an agent that works in the background: the terminal doesn't
    /// show it while it waits here.
    pub background: bool,
    /// What the agent wrote before it.
    pub said: Option<String>,
    /// `ask` isn't all of it: only the terminal can answer it.
    pub cut: bool,
    pub ask: DialogAsk,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DialogAsk {
    /// The agent wants to use a tool. `note`: what it says it is for.
    /// `warnings`: what cthux says about how it would run.
    Permission { tool: String, note: Option<String>, warnings: Vec<String>, detail: PermissionDetail },
    Choice { questions: Vec<ChoiceQuestion> },
}

/// What the tool would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PermissionDetail {
    Command { command: String },
    Write { file: String, content: String },
    /// `all`: wherever `old` is found.
    Edit { file: String, old: String, new: String, all: bool },
    /// The tool's input, as indented JSON.
    Other { input: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceQuestion {
    pub text: String,
    pub header: Option<String>,
    pub multiple: bool,
    pub options: Vec<ChoiceOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceOption {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum DialogDecision {
    Allow,
    Deny {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// One answer for each question, in their order.
    Choose { answers: Vec<String> },
    /// None from here: the agent's own dialog is to be answered.
    Terminal,
}

/// The dialogs of a session, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionDialogs {
    pub session: String,
    pub dialogs: Vec<DialogInfo>,
}
