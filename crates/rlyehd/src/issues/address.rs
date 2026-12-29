//! Where a repository is on the web, by its git remote.

use super::origin;
use crate::tools::Tools;
use std::path::Path;

/// The address of the repository `folder` is in, if its `origin` has one.
pub async fn repo_address(tools: &Tools, folder: &Path) -> Option<String> {
    address(&origin(tools, folder).await.ok()??)
}

/// `https://host/owner/repo`, without the user name or token of the remote.
fn address(remote: &str) -> Option<String> {
    let r = split_remote(remote)?;
    // Only a web address says at which port the pages are.
    let host = if r.scheme.starts_with("http") { r.host } else { r.host.split(':').next()? };
    let host = match host {
        // Their SSH servers for networks that only let web traffic out.
        "ssh.github.com" => "github.com",
        "altssh.gitlab.com" => "gitlab.com",
        // GitHub's documentation names SSH aliases like this.
        h if h.starts_with("github.com-") => "github.com",
        h => h,
    };
    let scheme = if r.scheme == "http" { "http" } else { "https" };
    // Without a dot it is an SSH alias: only the user's SSH knows its server.
    let host_ok = host.contains('.') && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b));
    let name = |s: &str| !matches!(s, "" | "." | "..") && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-~".contains(&b));
    (host_ok && r.path.contains('/') && r.path.split('/').all(name)).then(|| format!("{scheme}://{host}/{}", r.path))
}

/// A git remote's parts. `host`: with its port, without who signs in.
/// `path`: without `.git`.
pub(super) struct Remote<'a> {
    pub scheme: &'a str,
    pub host: &'a str,
    pub path: &'a str,
}

/// `https://host/o/r(.git)`, `ssh://git@host/o/r` or `git@host:o/r`.
pub(super) fn split_remote(url: &str) -> Option<Remote<'_>> {
    let (scheme, auth, path) = match url.split_once("://") {
        Some((scheme @ ("http" | "https" | "ssh"), rest)) => {
            let (auth, path) = rest.split_once('/')?;
            (scheme, auth, path)
        }
        Some(_) => return None,
        None => {
            let (auth, path) = url.split_once(':')?;
            ("ssh", auth, path)
        }
    };
    let host = auth.rsplit_once('@').map_or(auth, |(_, h)| h);
    let path = path.trim_end_matches('/');
    Some(Remote { scheme, host, path: path.strip_suffix(".git").unwrap_or(path) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_of_a_remote() {
        let it = |u: &str| address(u);
        let some = |s: &str| Some(s.to_owned());
        assert_eq!(it("https://github.com/o/r.git"), some("https://github.com/o/r"));
        assert_eq!(it("git@github.com:o/r.git"), some("https://github.com/o/r"));
        assert_eq!(it("git@github.com-work:o/r.git"), some("https://github.com/o/r"));
        assert_eq!(it("ssh://git@git.example.com:2222/group/sub/r.git"), some("https://git.example.com/group/sub/r"));
        assert_eq!(it("ssh://git@ssh.github.com:443/o/r.git"), some("https://github.com/o/r"));
        assert_eq!(it("ssh://git@altssh.gitlab.com:443/g/r.git"), some("https://gitlab.com/g/r"));
        assert_eq!(it("https://git.example.com:8443/g/r/"), some("https://git.example.com:8443/g/r"));
        assert_eq!(it("http://git.example.com/g/r"), some("http://git.example.com/g/r"));
    }

    #[test]
    fn a_token_in_the_remote_stays_out() {
        assert_eq!(address("https://me:secret@gitlab.com/g/r.git"), Some("https://gitlab.com/g/r".into()));
        assert_eq!(address("https://me:se@cret@gitlab.com/g/r.git"), Some("https://gitlab.com/g/r".into()));
    }

    #[test]
    fn no_address() {
        for remote in ["", "/srv/r.git", "file:///srv/g/r.git", "work:g/r.git", "https://gitlab.com/r", "https://gitlab.com/g/r?x=1", "https://git lab.com/g/r", "git@gitlab.com:g/../r"] {
            assert_eq!(address(remote), None, "{remote}");
        }
    }
}
