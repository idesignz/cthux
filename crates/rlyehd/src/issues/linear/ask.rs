//! Questions to Linear's GraphQL API.

use super::key::{KeyProblem, Keys};
use crate::issues::IssueProblem;
use crate::tools::{RunError, Tools};
use cthux_proto::Secret;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const URL: &str = "https://api.linear.app/graphql";
const LIMIT: Duration = Duration::from_secs(20);

/// What the trackers read with.
pub struct Access {
    pub tools: Arc<Tools>,
    pub keys: Keys,
    curl: PathBuf,
    url: String,
}

impl Access {
    /// `$CTHUX_LINEAR_BIN` stands in for curl in tests.
    pub fn new(home: &Path, tools: Arc<Tools>) -> Access {
        let curl = std::env::var_os("CTHUX_LINEAR_BIN").filter(|p| !p.is_empty()).map_or("/usr/bin/curl".into(), PathBuf::from);
        Access { tools, keys: Keys::new(home), curl, url: URL.into() }
    }

    /// Without a key, and with no way to Linear.
    #[cfg(test)]
    pub fn for_test(tools: Tools) -> Access {
        Access {
            tools: Arc::new(tools),
            keys: Keys::in_file("/nonexistent/key".into()),
            curl: "/usr/bin/curl".into(),
            url: "http://127.0.0.1:1".into(),
        }
    }

    /// The `data` of Linear's answer.
    pub async fn ask(&self, query: &str, variables: Value) -> Result<Value, IssueProblem> {
        let key = self.keys.get().await.map_err(|p| match p {
            KeyProblem::Missing => IssueProblem::SignedOut,
            KeyProblem::Denied => IssueProblem::KeyDenied,
        })?;
        self.ask_with(&key, query, variables).await
    }

    /// As `ask`, with a key that isn't stored yet.
    pub async fn ask_with(&self, key: &Secret, query: &str, variables: Value) -> Result<Value, IssueProblem> {
        let body = json!({ "query": query, "variables": variables }).to_string();
        // On stdin, as everybody can see a program's arguments.
        let config = [
            ("url", self.url.as_str()),
            ("header", &format!("Authorization: {}", key.expose())),
            ("header", "Content-Type: application/json"),
            ("data-raw", &body),
            ("write-out", "\n%{http_code}"),
        ]
        .map(|(name, value)| format!("{name} = {}\n", quoted(value)))
        .concat();
        let args = ["-q", "-sS", "--max-time", "20", "-K", "-"];
        let out = self.tools.run(&self.curl.to_string_lossy(), &args, Path::new("/"), config.as_bytes(), LIMIT + Duration::from_secs(1)).await;
        let out = out.map_err(|e| match e {
            RunError::Failed { code, .. } => failed(&format!("curl exited with {code:?}")),
            RunError::TimedOut => failed("curl timed out"),
            RunError::NotFound | RunError::Io(_) => failed("curl can't be started"),
        })?;
        read_answer(&String::from_utf8_lossy(&out))
    }
}

/// `value` as curl's configuration files have it.
fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out + "\""
}

/// `out`: the body, and the status on a line of its own. The log gets no more
/// than the error's code: its message may quote an issue.
fn read_answer(out: &str) -> Result<Value, IssueProblem> {
    let (body, status) = out.rsplit_once('\n').ok_or_else(|| failed("no answer"))?;
    let mut answer: Value = serde_json::from_str(body).unwrap_or_default();
    let error = answer.pointer("/errors/0").map(|e| e.pointer("/extensions/code").and_then(Value::as_str).unwrap_or("?").to_owned());
    if status == "401" || error.as_deref() == Some("AUTHENTICATION_ERROR") {
        return Err(IssueProblem::KeyRefused);
    }
    if status != "200" || error.is_some() {
        return Err(failed(&format!("status {status}, {}", error.unwrap_or_default())));
    }
    match answer["data"].take() {
        data @ Value::Object(_) => Ok(data),
        _ => Err(failed("unreadable answer")),
    }
}

pub(super) fn failed(why: &str) -> IssueProblem {
    eprintln!("rlyehd: linear: {why}");
    IssueProblem::Failed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// What the real curl sends when Linear is this server, which answers
    /// with `status` and `body`; and what `ask` makes of it.
    async fn asked(status: &str, body: &str, variables: Value) -> (String, Result<Value, IssueProblem>) {
        let dir = std::env::temp_dir().join(format!("cthux-ask-{}-{:p}", std::process::id(), &status));
        std::fs::create_dir_all(&dir).unwrap();
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/graphql", server.local_addr().unwrap());
        let access = Access { url, ..Access::for_test(Tools::with_path(&dir)) };
        let answer = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        let serve = async {
            let (mut c, _) = server.accept().await.unwrap();
            let mut got = Vec::new();
            loop {
                let mut part = [0; 4096];
                let n = c.read(&mut part).await.unwrap();
                got.extend_from_slice(&part[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                let Some((head, sent)) = text.split_once("\r\n\r\n") else { continue };
                let length = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ").map(|n| n.parse::<usize>().unwrap()));
                if sent.len() >= length.unwrap() {
                    c.write_all(answer.as_bytes()).await.unwrap();
                    return text;
                }
            }
        };
        let key = Secret::new("lin_api_x");
        let both = tokio::join!(serve, access.ask_with(&key, "query Q { x }", variables));
        std::fs::remove_dir_all(&dir).unwrap();
        both
    }

    #[tokio::test]
    async fn quotes_and_backslashes_arrive() {
        let odd = "a\"b\\c\n\td ä @x";
        let (sent, answer) = asked("200 OK", r#"{"data":{"x":1}}"#, json!({ "odd": odd })).await;
        assert_eq!(answer, Ok(json!({ "x": 1 })));
        let (head, body) = sent.split_once("\r\n\r\n").unwrap();
        assert!(head.starts_with("POST /graphql "), "{head}");
        assert!(head.contains("\r\nAuthorization: lin_api_x\r\n"), "{head}");
        assert!(head.contains("\r\nContent-Type: application/json"), "{head}");
        let body: Value = serde_json::from_str(body).unwrap();
        assert_eq!(body, json!({ "query": "query Q { x }", "variables": { "odd": odd } }));
    }

    #[tokio::test]
    async fn answers_are_told_apart() {
        let refused = r#"{"errors":[{"message":"m","extensions":{"code":"AUTHENTICATION_ERROR"}}]}"#;
        for (status, body, want) in [
            ("401 Unauthorized", "", IssueProblem::KeyRefused),
            ("200 OK", refused, IssueProblem::KeyRefused),
            ("400 Bad Request", refused, IssueProblem::KeyRefused),
            ("429 Too Many Requests", r#"{"errors":[{"extensions":{"code":"RATELIMITED"}}]}"#, IssueProblem::Failed),
            ("500 Internal Server Error", r#"{"data":{"x":1}}"#, IssueProblem::Failed),
            ("200 OK", r#"{"data":{"x":1},"errors":[{"message":"m"}]}"#, IssueProblem::Failed),
            ("200 OK", r#"{"data":null}"#, IssueProblem::Failed),
            ("200 OK", "<html>Sign in to the network</html>", IssueProblem::Failed),
        ] {
            assert_eq!(asked(status, body, json!({})).await.1, Err(want), "{status} {body}");
        }
    }

    #[tokio::test]
    async fn the_key_isnt_in_the_arguments() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("cthux-args-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let curl = dir.join("curl");
        let out = dir.join("out");
        std::fs::write(&curl, format!("#!/bin/sh\necho \"$*\" > '{0}'\nenv >> '{0}'\n", out.display())).unwrap();
        std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
        let access = Access { curl, ..Access::for_test(Tools::with_path(Path::new(&dir))) };
        assert_eq!(access.ask_with(&Secret::new("lin_api_x"), "query Q { x }", json!({})).await, Err(IssueProblem::Failed));
        let seen = std::fs::read_to_string(&out).unwrap();
        assert!(seen.starts_with("-q ") && !seen.contains("lin_api_x"), "{seen}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
