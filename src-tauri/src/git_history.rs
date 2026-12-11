//! Git's history and branches for the Git tool: the commits for its graph, what each of them
//! changed, and switching to another branch.

use crate::git::{forget_status, nul_fields, run_git, run_git_for, to_diff, GitDiff};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::time::Duration;
use tauri::command;

/// Switching isn't stopped halfway unless it's really stuck: that could leave half of the
/// files of one branch and half of the other.
const SWITCH_TIMEOUT: Duration = Duration::from_secs(600);

/// Starts the name of the stashes made here. The branch they're for comes after it.
const SET_ASIDE: &str = "Dev Toolkit: set aside on ";

async fn in_background<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.map_err(|e| format!("Task join error: {e}"))?
}

/// What git prints, without the line break at the end.
fn read(root: &Path, args: &[&str]) -> Result<String, String> {
    run_git(root, args, &[0]).map(|out| String::from_utf8_lossy(&out).trim_end().to_string())
}

// ── Commits ──

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum RefKind {
    Branch,
    Remote,
    Tag,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Ref {
    kind: RefKind,
    name: String,
    /// Whether it's the branch in use.
    current: bool,
}

#[derive(Serialize, Debug)]
pub struct Commit {
    hash: String,
    parents: Vec<String>,
    author: String,
    /// In seconds since 1970.
    time: i64,
    subject: String,
    refs: Vec<Ref>,
    /// Whether this is what's in the folder now, apart from changes that aren't committed.
    head: bool,
}

#[derive(Serialize)]
pub struct History {
    commits: Vec<Commit>,
    /// Whether there are more than were asked for.
    more: bool,
}

/// The newest commits, with every commit above its parents. Of all branches, or only of the
/// one in use.
#[command]
pub async fn git_history(root: String, all: bool, limit: usize) -> Result<History, String> {
    in_background(move || read_history(Path::new(&root), all, limit)).await
}

fn read_history(root: &Path, all: bool, limit: usize) -> Result<History, String> {
    let has_head = run_git(root, &["rev-parse", "--verify", "--quiet", "HEAD"], &[0]).is_ok();
    if !has_head && !all {
        return Ok(History { commits: vec![], more: false });
    }
    let count = format!("--max-count={}", limit + 1);
    let mut args = vec!["log", "--topo-order", "--no-show-signature", "--decorate=full", "-z", &count];
    args.push("--format=%H%x1f%P%x1f%an%x1f%at%x1f%D%x1f%s");
    if all {
        args.extend(["--branches", "--remotes", "--tags"]);
    }
    if has_head {
        args.push("HEAD");
    }
    args.push("--");
    let mut commits: Vec<Commit> = nul_fields(&run_git(root, &args, &[0])?).iter().filter_map(|line| read_commit(line)).collect();
    let more = commits.len() > limit;
    commits.truncate(limit);
    Ok(History { commits, more })
}

fn read_commit(line: &str) -> Option<Commit> {
    let mut parts = line.splitn(6, '\x1f');
    let mut next = || parts.next();
    let (hash, parents, author, time, refs, subject) = (next()?, next()?, next()?, next()?, next()?, next()?);
    Some(Commit {
        hash: hash.into(),
        parents: parents.split_whitespace().map(str::to_string).collect(),
        author: author.into(),
        time: time.parse().unwrap_or(0),
        subject: subject.into(),
        refs: refs.split(", ").filter_map(read_ref).collect(),
        head: refs.split(", ").any(|r| r == "HEAD" || r.starts_with("HEAD -> ")),
    })
}

/// Such as "HEAD -> refs/heads/main", "refs/remotes/origin/main" and "tag: refs/tags/v1".
fn read_ref(text: &str) -> Option<Ref> {
    let (text, current) = match text.strip_prefix("HEAD -> ") {
        Some(rest) => (rest, true),
        None => (text.trim_start_matches("tag: "), false),
    };
    let of = |kind, prefix: &str| text.strip_prefix(prefix).map(|name| Ref { kind, name: name.into(), current });
    of(RefKind::Branch, "refs/heads/")
        .or_else(|| of(RefKind::Tag, "refs/tags/"))
        // Only says which branch of the remote is its main one.
        .or_else(|| of(RefKind::Remote, "refs/remotes/").filter(|r| !r.name.ends_with("/HEAD")))
}

#[derive(Serialize, Debug, PartialEq)]
pub struct CommitFile {
    path: String,
    /// For renames and copies: the old path.
    orig_path: Option<String>,
    /// One of M A D R C T.
    status: String,
    /// None for binary files.
    added: Option<u32>,
    removed: Option<u32>,
}

#[derive(Serialize)]
pub struct CommitDetails {
    email: String,
    /// The message, after its first line.
    body: String,
    files: Vec<CommitFile>,
}

/// What a commit changed, for a merge compared with the branch that was merged into.
#[command]
pub async fn git_commit_details(root: String, hash: String) -> Result<CommitDetails, String> {
    in_background(move || read_details(Path::new(&root), &hash)).await
}

fn read_details(root: &Path, hash: &str) -> Result<CommitDetails, String> {
    let text = read(root, &["show", "--no-patch", "--no-show-signature", "--format=%ae%x1f%b", check_hash(hash)?])?;
    let (email, body) = text.split_once('\x1f').unwrap_or((&text, ""));
    let compared = |how: &str| {
        let what = comparison(root, hash)?;
        let mut args = vec!["diff-tree", "-r", "-M", "-z", "--no-commit-id", how];
        args.extend(what.iter().map(String::as_str));
        run_git(root, &args, &[0])
    };
    let mut files = read_names(&nul_fields(&compared("--name-status")?));
    let counts = read_counts(&nul_fields(&compared("--numstat")?));
    for file in &mut files {
        if let Some((added, removed)) = counts.get(&file.path) {
            (file.added, file.removed) = (*added, *removed);
        }
    }
    Ok(CommitDetails { email: email.into(), body: body.trim().into(), files })
}

/// Only a full hash, so that nothing else can be taken for one of git's options.
fn check_hash(hash: &str) -> Result<&str, String> {
    let is_hash = hash.len() >= 40 && hash.chars().all(|c| c.is_ascii_hexdigit());
    is_hash.then_some(hash).ok_or("That isn't a commit.".into())
}

/// What diff-tree needs to compare a commit with the one before it, if it has one.
fn comparison(root: &Path, hash: &str) -> Result<Vec<String>, String> {
    let parents = read(root, &["show", "--no-patch", "--no-show-signature", "--format=%P", check_hash(hash)?])?;
    Ok(match parents.split_whitespace().next() {
        Some(parent) => vec![parent.into(), hash.into()],
        None => vec!["--root".into(), hash.into()],
    })
}

/// From "M", "path", "R100", "old path", "path" and so on.
fn read_names(fields: &[String]) -> Vec<CommitFile> {
    let mut files = vec![];
    let mut fields = fields.iter();
    while let Some(status) = fields.next() {
        let status = status.chars().take(1).collect::<String>();
        let orig_path = if status == "R" || status == "C" { fields.next().cloned() } else { None };
        let Some(path) = fields.next().cloned() else { break };
        files.push(CommitFile { path, orig_path, status, added: None, removed: None });
    }
    files
}

/// From "1\t2\tpath", and for renames "1\t2\t", "old path", "path". Binary files have "-".
fn read_counts(fields: &[String]) -> HashMap<String, (Option<u32>, Option<u32>)> {
    let mut counts = HashMap::new();
    let mut fields = fields.iter();
    while let Some(field) = fields.next() {
        let mut parts = field.splitn(3, '\t');
        let (added, removed) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let path = match parts.next().unwrap_or("") {
            "" => fields.nth(1).cloned(),
            path => Some(path.to_string()),
        };
        if let Some(path) = path {
            counts.insert(path, (added.parse().ok(), removed.parse().ok()));
        }
    }
    counts
}

#[command]
pub async fn git_commit_diff(root: String, hash: String, file: String, orig_path: Option<String>) -> Result<GitDiff, String> {
    in_background(move || {
        let root = Path::new(&root);
        let what = comparison(root, &hash)?;
        let mut args = vec!["--literal-pathspecs", "diff-tree", "-r", "-p", "-M", "--no-commit-id"];
        args.extend(what.iter().map(String::as_str));
        args.push("--");
        args.extend(orig_path.as_deref());
        args.push(&file);
        run_git(root, &args, &[0]).map(to_diff)
    })
    .await
}

// ── Branches ──

#[derive(Serialize, Debug)]
pub struct Branch {
    /// With the remote's name in front for one of those, such as "origin/main".
    name: String,
    remote: bool,
    current: bool,
    /// The remote branch it follows.
    upstream: Option<String>,
    /// That one has been deleted.
    gone: bool,
    ahead: u32,
    behind: u32,
    /// Of its last commit, in seconds since 1970.
    time: i64,
    subject: String,
    /// Another folder that has it checked out. It can't be used here too, then.
    elsewhere: Option<String>,
}

#[derive(Serialize)]
pub struct Branches {
    branches: Vec<Branch>,
    /// Whether leaving would make commits hard to find again, as they're on no branch.
    loose_commits: bool,
    /// The stash with the changes that were set aside on the branch in use.
    set_aside: Option<String>,
    /// Different after any commit, branch or tag is added, moved or removed.
    fingerprint: String,
}

#[command]
pub async fn git_branches(root: String) -> Result<Branches, String> {
    in_background(move || read_branches(Path::new(&root))).await
}

fn read_branches(root: &Path) -> Result<Branches, String> {
    let fields = [
        "refname", "HEAD", "upstream:short", "upstream:track,nobracket", "committerdate:unix", "symref", "worktreepath", "contents:subject",
    ];
    let format = fields.map(|f| format!("%({f})")).join("%1f");
    let listed = read(root, &["for-each-ref", "--sort=-committerdate", &format!("--format={format}"), "refs/heads", "refs/remotes"])?;
    let branches: Vec<Branch> = listed.lines().filter_map(read_branch).collect();

    let current = branches.iter().find(|b| b.current).map(|b| b.name.as_str());
    let head = read(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).unwrap_or_default();
    // Without a branch: on a commit, or in a repository that has none yet.
    let loose_commits = current.is_none()
        && !head.is_empty()
        && !read(root, &["rev-list", "--max-count=1", "HEAD", "--not", "--branches", "--remotes", "--tags"])?.is_empty();
    let set_aside = current.and_then(|branch| find_set_aside(root, branch));

    let mut hasher = DefaultHasher::new();
    let refs = read(root, &["for-each-ref", "--format=%(objectname) %(refname)", "refs/heads", "refs/remotes", "refs/tags"])?;
    (refs, head, current).hash(&mut hasher);
    let fingerprint = format!("{:x}", hasher.finish());
    Ok(Branches { loose_commits, set_aside, fingerprint, branches })
}

fn read_branch(line: &str) -> Option<Branch> {
    let mut parts = line.splitn(8, '\x1f');
    let mut next = || parts.next();
    let (full, head, upstream, track, time, symref, folder, subject) =
        (next()?, next()?, next()?, next()?, next()?, next()?, next()?, next()?);
    if !symref.is_empty() {
        return None;
    }
    let (name, remote) = match full.strip_prefix("refs/heads/") {
        Some(name) => (name, false),
        None => (full.strip_prefix("refs/remotes/")?, true),
    };
    let current = head == "*";
    // Such as "ahead 1, behind 2".
    let count = |word: &str| track.split(", ").find_map(|t| t.strip_prefix(word)?.trim().parse().ok()).unwrap_or(0);
    Some(Branch {
        name: name.into(),
        remote,
        current,
        upstream: Some(upstream.to_string()).filter(|u| !u.is_empty()),
        gone: track == "gone",
        ahead: count("ahead"),
        behind: count("behind"),
        time: time.parse().unwrap_or(0),
        subject: subject.into(),
        elsewhere: Some(folder.to_string()).filter(|f| !f.is_empty() && !current),
    })
}

/// The newest stash that was made here for a branch. By its hash, as the numbers change.
fn find_set_aside(root: &Path, branch: &str) -> Option<String> {
    let listed = read(root, &["stash", "list", "--format=%H%x1f%gs"]).ok()?;
    let wanted = format!("{SET_ASIDE}{branch}");
    let found = listed.lines().filter_map(|line| line.split_once('\x1f'));
    // Git puts "On main: " in front.
    found.into_iter().find(|(_, name)| name.split_once(": ").is_some_and(|(_, n)| n == wanted)).map(|(hash, _)| hash.to_string())
}

#[derive(Deserialize, Debug)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    Branch { name: String },
    /// Makes a branch here that follows it.
    Remote { name: String },
    /// Makes a branch from a commit, or from where it is now.
    New { name: String, from: Option<String> },
}

/// The files that keep it from switching, because they have changes that would be lost.
/// None when it did switch.
#[command]
pub async fn git_switch(root: String, target: Target, set_aside: bool) -> Result<Vec<String>, String> {
    in_background(move || {
        let switched = switch(Path::new(&root), &target, set_aside);
        forget_status(&root);
        switched
    })
    .await
}

fn switch(root: &Path, target: &Target, set_aside: bool) -> Result<Vec<String>, String> {
    let args = switch_args(root, target)?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let run = |args: &[&str]| run_git_for(root, args, &[0], SWITCH_TIMEOUT);
    let Err(error) = run(&args) else { return Ok(vec![]) };
    let in_the_way = blocking_files(&error);
    if in_the_way.is_empty() {
        return Err(tidy(&error));
    }
    if !set_aside {
        return Ok(in_the_way);
    }

    let branch = read(root, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .map_err(|_| "Changes can only be set aside on a branch. Commit them, or make a new branch first.")?;
    let newest = || read(root, &["rev-parse", "--verify", "--quiet", "refs/stash"]).unwrap_or_default();
    let before = newest();
    let name = format!("{SET_ASIDE}{branch}");
    let mut stash = vec!["stash", "push", "--message", &name];
    if error.contains("untracked working tree files") {
        stash.push("--include-untracked");
    }
    run(&stash).map_err(|e| format!("The changes couldn't be set aside. {}", tidy(&e)))?;
    if newest() == before {
        return Err("The changes couldn't be set aside.".into());
    }
    if let Err(error) = run(&args) {
        // Everything stays as it was.
        run(&["stash", "pop", "--index"]).map_err(|e| format!("{}\nThe changes are in a stash: {}", tidy(&error), tidy(&e)))?;
        return Err(tidy(&error));
    }
    Ok(vec![])
}

fn switch_args(root: &Path, target: &Target) -> Result<Vec<String>, String> {
    let new = |name: &str| -> Result<Vec<String>, String> {
        // This also turns down what git would take for an option.
        read(root, &["check-ref-format", "--branch", name])
            .ok()
            .filter(|checked| checked == name)
            .ok_or(format!("\"{name}\" can't be the name of a branch. It can't have spaces, or characters like ~ ^ : ? * and [."))?;
        Ok(vec!["switch".into(), "--create".into(), name.into()])
    };
    let exists = |full: &str| run_git(root, &["show-ref", "--verify", "--quiet", full], &[0]).is_ok();
    match target {
        Target::Branch { name } => {
            if !exists(&format!("refs/heads/{name}")) {
                return Err(format!("There's no branch called {name} anymore."));
            }
            Ok(vec!["switch".into(), "--no-guess".into(), name.into()])
        }
        Target::Remote { name } => {
            let remotes = read(root, &["remote"])?;
            // The longest, as their names can have slashes too.
            let remote = remotes.lines().filter(|r| name.starts_with(&format!("{r}/"))).max_by_key(|r| r.len());
            let short = remote.map(|r| &name[r.len() + 1..]).ok_or(format!("There's no remote for {name}."))?;
            if exists(&format!("refs/heads/{short}")) {
                return Err(format!("You already have a branch called {short}. Switch to that one."));
            }
            let mut args = new(short)?;
            args.extend(["--track".into(), format!("refs/remotes/{name}")]);
            Ok(args)
        }
        Target::New { name, from } => {
            let mut args = new(name)?;
            if let Some(from) = from {
                args.push(check_hash(from)?.into());
            }
            Ok(args)
        }
    }
}

/// Git lists them on lines of their own, after a tab.
fn blocking_files(error: &str) -> Vec<String> {
    if !error.contains("would be overwritten by") {
        return vec![];
    }
    error.lines().filter_map(|line| line.strip_prefix('\t')).map(|f| f.trim_end().to_string()).collect()
}

fn tidy(error: &str) -> String {
    error.trim().trim_start_matches("fatal: ").trim_start_matches("error: ").to_string()
}

/// Puts back the changes that were set aside on the branch in use.
#[command]
pub async fn git_bring_back(root: String, stash: String) -> Result<(), String> {
    in_background(move || {
        let brought = bring_back(Path::new(&root), &stash);
        forget_status(&root);
        brought
    })
    .await
}

fn bring_back(root: &Path, stash: &str) -> Result<(), String> {
    let listed = read(root, &["stash", "list", "--format=%H"])?;
    let number = listed.lines().position(|hash| hash == stash).ok_or("Those changes aren't there anymore.")?;
    let entry = format!("stash@{{{number}}}");
    // With what was staged staged again, if that still fits.
    let run = |args: &[&str]| run_git_for(root, args, &[0], SWITCH_TIMEOUT);
    run(&["stash", "pop", "--index", &entry])
        .or_else(|error| if error.contains("without --index") { run(&["stash", "pop", &entry]) } else { Err(error) })
        .map(|_| ())
        .map_err(|error| {
            let in_the_way = blocking_files(&error);
            if !in_the_way.is_empty() {
                return format!("These files have newer changes. Commit those first, and then bring the others back:\n{}", in_the_way.join("\n"));
            }
            let conflicts = run_git(root, &["diff", "--name-only", "--diff-filter=U"], &[0]).is_ok_and(|out| !out.is_empty());
            if conflicts {
                return "The changes are back, but some don't fit with what's been committed since. Those files are under Merge conflicts. The changes are also kept in a stash, just in case.".into();
            }
            tidy(&error)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A repository of its own, deleted at the end.
    struct Repo(PathBuf);

    impl Repo {
        fn new() -> Repo {
            let folder = std::env::temp_dir().join(format!("dev-toolkit-git-test-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&folder).unwrap();
            let repo = Repo(folder);
            repo.git(&["init", "--quiet", "--initial-branch=main"]);
            for (key, value) in [("user.name", "Sam"), ("user.email", "sam@example.com"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
                repo.git(&["config", key, value]);
            }
            repo
        }

        fn git(&self, args: &[&str]) -> String {
            read(&self.0, args).unwrap_or_else(|e| panic!("{args:?}: {e}"))
        }

        fn write(&self, file: &str, text: &str) {
            std::fs::write(self.0.join(file), text).unwrap();
        }

        fn text(&self, file: &str) -> String {
            std::fs::read_to_string(self.0.join(file)).unwrap_or_default()
        }

        fn commit(&self, file: &str, text: &str, message: &str) -> String {
            self.write(file, text);
            self.git(&["add", "--all"]);
            self.git(&["commit", "--quiet", "-m", message]);
            self.git(&["rev-parse", "HEAD"])
        }

        fn current(&self) -> String {
            self.git(&["branch", "--show-current"])
        }

        fn to(&self, name: &str, set_aside: bool) -> Result<Vec<String>, String> {
            switch(&self.0, &Target::Branch { name: name.into() }, set_aside)
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn history_has_merges_branches_and_tags() {
        let repo = Repo::new();
        assert!(read_history(&repo.0, true, 10).unwrap().commits.is_empty());
        assert!(read_history(&repo.0, false, 10).unwrap().commits.is_empty());
        assert!(read_branches(&repo.0).unwrap().branches.is_empty());

        let first = repo.commit("a.txt", "1", "First");
        repo.git(&["tag", "-a", "v1", "-m", "Version 1"]);
        repo.git(&["switch", "--quiet", "--create", "side/é,x"]);
        let side = repo.commit("b.txt", "1", "On the side");
        repo.git(&["switch", "--quiet", "main"]);
        let second = repo.commit("a.txt", "2", "Second");
        repo.git(&["merge", "--quiet", "--no-edit", "side/é,x"]);

        let history = read_history(&repo.0, true, 10).unwrap();
        let [merge, .., last] = &history.commits[..] else { panic!() };
        assert_eq!((history.commits.len(), history.more), (4, false));
        assert_eq!(merge.parents, [second.as_str(), side.as_str()]);
        assert_eq!((merge.head, &merge.refs[..]), (true, &[Ref { kind: RefKind::Branch, name: "main".into(), current: true }][..]));
        assert_eq!((last.hash.as_str(), last.subject.as_str(), last.author.as_str()), (first.as_str(), "First", "Sam"));
        assert_eq!(last.refs, [Ref { kind: RefKind::Tag, name: "v1".into(), current: false }]);
        let on_side = history.commits.iter().find(|c| c.hash == side).unwrap();
        assert_eq!(on_side.refs, [Ref { kind: RefKind::Branch, name: "side/é,x".into(), current: false }]);

        let short = read_history(&repo.0, true, 2).unwrap();
        assert_eq!((short.commits.len(), short.more), (2, true));
        // A merge shows what came in with it.
        let details = read_details(&repo.0, &merge.hash).unwrap();
        assert_eq!(details.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["b.txt"]);
    }

    #[test]
    fn a_commit_shows_what_it_changed() {
        let repo = Repo::new();
        let long = "one\ntwo\nthree\nfour\nfive\n";
        repo.write("old name.txt", long);
        repo.write("gone.txt", "x\n");
        let first = repo.commit("pic.bin", "\0\0", "First\n\nWith more\nto say.");
        let details = read_details(&repo.0, &first).unwrap();
        assert_eq!((details.email.as_str(), details.body.as_str(), details.files.len()), ("sam@example.com", "With more\nto say.", 3));

        std::fs::remove_file(repo.0.join("gone.txt")).unwrap();
        std::fs::rename(repo.0.join("old name.txt"), repo.0.join("new [1].txt")).unwrap();
        repo.write("pic.bin", "\0\0\0");
        let second = repo.commit("new [1].txt", &format!("{long}six\n"), "Second");
        let mut files = read_details(&repo.0, &second).unwrap().files;
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let file = |path: &str, orig: Option<&str>, status: &str, added, removed| CommitFile {
            path: path.into(),
            orig_path: orig.map(str::to_string),
            status: status.into(),
            added,
            removed,
        };
        assert_eq!(
            files,
            [
                file("gone.txt", None, "D", Some(0), Some(1)),
                file("new [1].txt", Some("old name.txt"), "R", Some(1), Some(0)),
                file("pic.bin", None, "M", None, None),
            ]
        );
        let root = repo.0.to_string_lossy().to_string();
        let diff = |hash: &str, file: &str, orig: Option<&str>| {
            let diff = git_commit_diff(root.clone(), hash.into(), file.into(), orig.map(str::to_string));
            tauri::async_runtime::block_on(diff).unwrap()
        };
        let renamed = diff(&second, "new [1].txt", Some("old name.txt"));
        assert!(renamed.text.contains("rename from old name.txt") && renamed.text.contains("\n+six"), "{}", renamed.text);
        assert!(diff(&second, "pic.bin", None).binary);
        assert!(diff(&first, "gone.txt", None).text.contains("\n+x"));
        assert!(read_details(&repo.0, "--output=x").is_err());
    }

    #[test]
    fn switching_keeps_changes_that_fit() {
        let repo = Repo::new();
        repo.commit("a.txt", "1", "First");
        repo.git(&["branch", "other"]);
        repo.write("a.txt", "changed");
        assert_eq!(repo.to("other", false).unwrap(), Vec::<String>::new());
        assert_eq!((repo.current().as_str(), repo.text("a.txt").as_str()), ("other", "changed"));
        assert!(repo.to("nope", false).unwrap_err().contains("no branch called nope"));
    }

    #[test]
    fn changes_in_the_way_can_be_set_aside_and_brought_back() {
        let repo = Repo::new();
        repo.commit("a.txt", "1", "First");
        repo.git(&["branch", "a/b"]);
        repo.commit("a.txt", "2", "Second");
        repo.commit("new.txt", "main's", "Third");
        assert!(repo.to("a/b", false).unwrap().is_empty());
        repo.write("a.txt", "mine");
        repo.write("new.txt", "mine too");
        repo.write("staged.txt", "s");
        repo.git(&["add", "staged.txt"]);

        let mut blocked = repo.to("main", false).unwrap();
        blocked.sort();
        assert_eq!(blocked, ["a.txt", "new.txt"]);
        assert_eq!((repo.current().as_str(), repo.text("a.txt").as_str()), ("a/b", "mine"));

        assert!(repo.to("main", true).unwrap().is_empty());
        assert_eq!((repo.current().as_str(), repo.text("a.txt").as_str(), repo.text("new.txt").as_str()), ("main", "2", "main's"));
        // It belongs to the other branch.
        assert_eq!(read_branches(&repo.0).unwrap().set_aside, None);

        assert!(repo.to("a/b", false).unwrap().is_empty());
        let stash = read_branches(&repo.0).unwrap().set_aside.unwrap();
        // One made since doesn't get mixed up with it.
        repo.write("a.txt", "another");
        repo.git(&["stash", "push", "--quiet"]);
        bring_back(&repo.0, &stash).unwrap();
        assert_eq!((repo.text("a.txt").as_str(), repo.text("new.txt").as_str()), ("mine", "mine too"));
        assert!(repo.git(&["status", "--porcelain"]).contains("A  staged.txt"));
        assert_eq!(read_branches(&repo.0).unwrap().set_aside, None);
        assert_eq!(repo.git(&["stash", "list"]).lines().count(), 1);
        assert!(bring_back(&repo.0, &stash).is_err());
    }

    #[test]
    fn changes_that_no_longer_fit_are_not_lost() {
        let repo = Repo::new();
        repo.commit("a.txt", "1\n", "First");
        repo.git(&["branch", "other"]);
        repo.commit("a.txt", "2\n", "Second");
        repo.to("other", false).unwrap();
        repo.write("a.txt", "mine\n");
        repo.to("main", true).unwrap();
        repo.to("other", false).unwrap();
        let stash = read_branches(&repo.0).unwrap().set_aside.unwrap();

        repo.write("a.txt", "newer\n");
        assert!(bring_back(&repo.0, &stash).unwrap_err().contains("newer changes"));
        assert_eq!(repo.text("a.txt"), "newer\n");
        repo.commit("a.txt", "newer\n", "Newer");
        let error = bring_back(&repo.0, &stash).unwrap_err();
        assert!(error.contains("Merge conflicts"), "{error}");
        assert!(repo.text("a.txt").contains("mine") && repo.git(&["stash", "list"]).lines().count() == 1);
        // Git itself doesn't let you leave in the middle of that.
        assert!(repo.to("main", false).is_err());
    }

    #[test]
    fn branches_of_a_remote_can_be_used() {
        let remote = Repo::new();
        remote.commit("a.txt", "1", "First");
        remote.git(&["branch", "feature/x"]);
        let repo = Repo::new();
        repo.git(&["remote", "add", "origin", remote.0.to_str().unwrap()]);
        repo.git(&["fetch", "--quiet", "origin"]);
        repo.git(&["remote", "set-head", "origin", "main"]);

        let names = || -> Vec<(String, bool)> {
            let mut names: Vec<_> = read_branches(&repo.0).unwrap().branches.into_iter().map(|b| (b.name, b.remote)).collect();
            names.sort();
            names
        };
        assert_eq!(names(), [("origin/feature/x".into(), true), ("origin/main".into(), true)]);
        let use_remote = || switch(&repo.0, &Target::Remote { name: "origin/feature/x".into() }, false);
        use_remote().unwrap();
        assert_eq!(repo.current(), "feature/x");
        repo.commit("a.txt", "2", "Second");
        let branches = read_branches(&repo.0).unwrap().branches;
        let mine = branches.iter().find(|b| b.current).unwrap();
        assert_eq!((mine.upstream.as_deref(), mine.ahead, mine.behind, mine.gone), (Some("origin/feature/x"), 1, 0, false));
        assert!(use_remote().unwrap_err().contains("already have a branch"));
    }

    #[test]
    fn new_branches_start_where_they_should() {
        let repo = Repo::new();
        let first = repo.commit("a.txt", "1", "First");
        repo.commit("a.txt", "2", "Second");
        let before = read_branches(&repo.0).unwrap().fingerprint;
        let new = |name: &str, from: Option<&str>| {
            switch(&repo.0, &Target::New { name: name.into(), from: from.map(str::to_string) }, false)
        };
        new("from-first", Some(&first)).unwrap();
        assert_eq!((repo.current().as_str(), repo.text("a.txt").as_str()), ("from-first", "1"));
        assert_ne!(read_branches(&repo.0).unwrap().fingerprint, before);
        for wrong in ["has space", "--force", "a..b", "@{-1}", ""] {
            assert!(new(wrong, None).unwrap_err().contains("can't be the name"), "{wrong}");
        }
        assert!(new("main", None).unwrap_err().contains("already exists"));

        // A commit that's on no branch is lost sight of when leaving.
        repo.git(&["switch", "--quiet", "--detach"]);
        assert!(!read_branches(&repo.0).unwrap().loose_commits);
        repo.commit("a.txt", "3", "Loose");
        assert!(read_branches(&repo.0).unwrap().loose_commits);
        assert!(read_history(&repo.0, true, 10).unwrap().commits[0].head);
    }

    #[test]
    fn a_branch_in_another_folder_says_so() {
        let repo = Repo::new();
        repo.commit("a.txt", "1", "First");
        let other = repo.0.join("wt");
        repo.git(&["worktree", "add", "--quiet", "-b", "busy", other.to_str().unwrap()]);
        let branches = read_branches(&repo.0).unwrap().branches;
        assert!(branches.iter().find(|b| b.name == "busy").unwrap().elsewhere.as_ref().unwrap().ends_with("/wt"));
        assert_eq!(branches.iter().find(|b| b.name == "main").unwrap().elsewhere, None);
        assert!(repo.to("busy", false).is_err());
    }
}
