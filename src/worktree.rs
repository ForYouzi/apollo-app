//! Git worktrees, on this computer or on another machine: what the `worktree.*` commands and the
//! worktree dialog do. What needs the window (its spaces) is in window/worktrees.rs.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

/// How long Git may write or remove files.
const FILES: Duration = Duration::from_secs(600);
const ASK: Duration = Duration::from_secs(30);

type Run = Box<dyn Fn(&str, &[String], Option<String>, Duration) -> Result<(i32, String, String), String> + Send>;

/// The machine that has the repository.
pub struct Place(Run);

/// The repository a folder is in.
#[derive(Debug, PartialEq)]
pub struct Repo {
    /// The checkout that has the folder.
    pub top: String,
    /// Its main checkout, or a bare repository's folder.
    pub main: String,
    pub name: String,
    /// `top` is a worktree, not the main checkout.
    pub linked: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Checkout {
    pub path: String,
    /// None: no branch is checked out.
    pub branch: Option<String>,
    pub main: bool,
    /// When its branch had its last commit, in seconds.
    pub committed: u64,
    /// Why someone locked it.
    pub locked: Option<String>,
}

/// What is nowhere else and goes with a worktree.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Losses {
    pub uncommitted: bool,
    /// Commits that no branch, remote branch or tag has.
    pub commits: bool,
    /// The submodules with commits that are nowhere else.
    pub submodules: Vec<String>,
}

impl Losses {
    /// Whether something would go that `agreed` doesn't name.
    pub fn beyond(&self, agreed: &Losses) -> bool {
        self.uncommitted && !agreed.uncommitted || self.commits && !agreed.commits || self.submodules.iter().any(|name| !agreed.submodules.contains(name))
    }

    pub fn why(&self) -> String {
        let mut why = Vec::new();
        if self.uncommitted { why.push("it has uncommitted changes".to_owned()); }
        if self.commits { why.push("it has commits that are on no branch".to_owned()); }
        if !self.submodules.is_empty() { why.push(format!("submodule {} has commits that aren't pushed anywhere", self.submodules.join(", "))); }
        why.join(", and ")
    }
}

/// What a removal was asked to give up.
pub enum Agreed {
    All,
    Only(Losses),
}

impl Agreed {
    /// `force`: true, or the losses that were shown to a person.
    pub fn read(force: &Value) -> Result<Agreed, String> {
        match force {
            Value::Bool(true) => Ok(Agreed::All),
            Value::Null | Value::Bool(false) => Ok(Agreed::Only(Losses::default())),
            shown => serde_json::from_value(shown.clone()).map(Agreed::Only).map_err(|_| "force is true, or the losses that `check` gave".into()),
        }
    }

    pub fn allows(&self, losses: &Losses) -> bool {
        match self { Agreed::All => true, Agreed::Only(agreed) => !losses.beyond(agreed) }
    }
}

/// A new worktree. Without `branch` it gets a name, without `path` a folder in `directory`.
#[derive(Default)]
pub struct New {
    pub branch: Option<String>,
    pub from: Option<String>,
    pub path: Option<String>,
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_owned()).collect()
}

fn slashes(path: &str) -> String {
    path.replace('\\', "/")
}

/// Whether `path` is `folder` or in it.
fn inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether a folder is in this checkout, and not in another one that is inside it.
pub fn shows(folder: &str, checkout: &str, all: &[Checkout]) -> bool {
    let folder = slashes(folder);
    inside(&folder, checkout) && !all.iter().any(|c| c.path != checkout && c.path.len() > checkout.len() && inside(&folder, &c.path))
}

/// A path as a person writes it: absolute, or from the home folder of its machine.
pub fn absolute(what: &str, path: &str, home: &str) -> Result<String, String> {
    let mut path = slashes(path.trim());
    if path == "~" || path.starts_with("~/") { path = format!("{}{}", slashes(home).trim_end_matches('/'), &path[1..]); }
    let drive = matches!(path.as_bytes(), [d, b':', b'/', ..] if d.is_ascii_alphabetic());
    if !path.starts_with('/') && !drive { return Err(format!("{what} must be an absolute path or start with ~/.")); }
    Ok(path.trim_end_matches('/').to_owned())
}

/// Where new worktrees go: `worktrees.directory` in settings.json.
pub fn directory(settings: &str, home: &str) -> Result<String, String> {
    let settings: Value = if settings.is_empty() { Value::Null } else { serde_json::from_str(settings).map_err(|e| format!("settings.json: {e}"))? };
    let directory = match &settings["worktrees"]["directory"] {
        Value::Null => "~/.apollo/worktrees",
        Value::String(path) if !path.trim().is_empty() => path,
        _ => return Err("worktrees.directory must be a non-empty path.".into()),
    };
    absolute("worktrees.directory", directory, home)
}

/// A branch's name as one folder's.
fn slug(branch: &str) -> String {
    let branch = icu_normalizer::ComposingNormalizerBorrowed::new_nfc().normalize(branch);
    let other = regex::Regex::new(r"[^\p{L}\p{M}\p{N}._-]+").unwrap();
    let name = other.replace_all(&branch, "-").trim_matches('-').to_owned();
    if !name.is_empty() { return name; }
    // Hash the original name so symbol-only branches do not share a folder.
    let hash = branch.chars().fold(2166136261u32, |hash, c| (hash ^ c as u32).wrapping_mul(16777619));
    format!("branch-{hash:08x}")
}

/// A name for a branch nobody named, as Apollo TUI gives them.
fn suggested(seed: u64) -> String {
    #[derive(Deserialize)]
    struct Names { adjectives: Vec<String>, nouns: Vec<String> }
    let Names { adjectives, nouns } = serde_json::from_str(include_str!("worktree/names.json")).unwrap();
    let pick = |names: &[String], n: u64| names[(n % names.len() as u64) as usize].clone();
    format!("worktree/{}-{}-{:04x}", pick(&adjectives, seed), pick(&nouns, seed / adjectives.len() as u64), seed & 0xffff)
}

impl Place {
    pub fn on(machine: Option<String>) -> Place {
        Place(Box::new(move |command, args, cwd, limit| crate::mods::run_on(machine.as_deref(), command, args, cwd, limit)))
    }

    /// Another machine's home folder.
    pub fn home(&self) -> Result<String, String> {
        let there = |command: &str, args: &[&str]| (self.0)(command, &strings(args), None, ASK).map(|(code, out, _)| (code == 0).then(|| slashes(out.trim())).filter(|home| !home.is_empty()));
        // The sh of Git on Windows calls it `/c/Users/...`, which no other program there knows.
        if let Ok(Some(home)) = there("sh", &["-c", "cygpath -m \"$HOME\" 2>/dev/null || printf %s \"$HOME\""]) { return Ok(home); }
        there("powershell.exe", &["-NoProfile", "-Command", "[Console]::Write($HOME)"])?.ok_or_else(|| "Could not find the remote home folder.".into())
    }

    /// What Git says, or its reason why not.
    fn git_within(&self, folder: &str, args: &[&str], limit: Duration) -> Result<Result<String, String>, String> {
        let (code, out, err) = (self.0)("git", &strings(args), Some(folder.to_owned()), limit)?;
        Ok(if code == 0 { Ok(out.trim().to_owned()) } else {
            let why = if err.trim().is_empty() { out } else { err };
            Err(if why.trim().is_empty() { format!("git {} failed.", args.iter().find(|a| !a.starts_with('-')).unwrap_or(&"")) } else { why.trim().to_owned() })
        })
    }

    fn asks(&self, folder: &str, args: &[&str]) -> Result<Result<String, String>, String> { self.git_within(folder, args, ASK) }

    fn git(&self, folder: &str, args: &[&str]) -> Result<String, String> { self.asks(folder, args)? }

    /// The repository a folder is in; None outside Git.
    pub fn repo(&self, folder: &str) -> Result<Option<Repo>, String> {
        let said = match self.asks(folder, &["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-common-dir", "--git-dir"])? {
            Err(why) if why.to_lowercase().starts_with("fatal: not a git repository") => return Ok(None),
            said => said?,
        };
        let [top, common, own] = said.lines().collect::<Vec<_>>()[..] else { return Err("git rev-parse failed.".into()) };
        let linked = common != own;
        let main = if linked { common.strip_suffix("/.git").unwrap_or(common) } else { top };
        // A bare repo hidden beside its worktrees (<project>/.bare) is named after its project.
        let name = main.strip_suffix("/.bare").unwrap_or(main).rsplit('/').next().unwrap_or_default();
        Ok(Some(Repo { top: top.into(), main: main.into(), name: name.into(), linked }))
    }

    /// The repository, or why there is none.
    pub fn need(&self, folder: &str) -> Result<Repo, String> {
        self.repo(folder)?.ok_or_else(|| format!("{folder} is not in a git repository."))
    }

    /// Every checkout, the main one first, then the one with the newest commit.
    pub fn checkouts(&self, repo: &Repo) -> Result<Vec<Checkout>, String> {
        let list = self.git(&repo.main, &["-c", "core.quotePath=false", "worktree", "list", "--porcelain"])?;
        let refs = self.git(&repo.main, &["for-each-ref", "--format=%(refname:short)%09%(committerdate:unix)", "refs/heads"]).unwrap_or_default();
        let when: std::collections::HashMap<&str, u64> = refs.lines().filter_map(|l| l.split_once('\t')).map(|(branch, at)| (branch, at.parse().unwrap_or(0))).collect();
        let mut all = Vec::new();
        for (i, block) in list.replace("\r\n", "\n").split("\n\n").enumerate() {
            let field = |name: &str| block.lines().find_map(|l| l.strip_prefix(name).filter(|rest| rest.is_empty() || rest.starts_with(' '))).map(str::trim_start);
            let Some(path) = field("worktree") else { continue };
            if field("bare").is_some() || field("prunable").is_some() { continue; }
            let branch = field("branch").map(|b| b.strip_prefix("refs/heads/").unwrap_or(b).to_owned());
            let committed = branch.as_deref().and_then(|b| when.get(b)).copied().unwrap_or(0);
            all.push(Checkout { path: path.into(), branch, main: i == 0, committed, locked: field("locked").map(str::to_owned) });
        }
        all.sort_by_key(|c| (!c.main, std::cmp::Reverse(c.committed)));
        Ok(all)
    }

    /// Makes a worktree: its folder and its branch.
    pub fn create(&self, repo: &Repo, new: &New, home: &str, directory: impl FnOnce() -> Result<String, String>) -> Result<(String, String), String> {
        let named = |branch: &str| self.asks(&repo.main, &["show-ref", "--verify", "--quiet", &format!("refs/heads/{branch}")]).map(|said| said.is_ok());
        let (branch, exists) = match new.branch.as_deref().map(str::trim) {
            Some("") => return Err("branch is empty: leave it out for a suggested name.".into()),
            Some(branch) => (branch.to_owned(), named(branch)?),
            None => loop {
                use std::hash::BuildHasher;
                let branch = suggested(std::hash::RandomState::new().hash_one(0));
                if !named(&branch)? { break (branch, false); }
            },
        };
        let path = match &new.path {
            Some(path) => absolute("path", path, home)?,
            None => format!("{}/{}/{}", directory()?, repo.name, slug(&branch)),
        };
        let from = match new.from.as_deref().map(str::trim) {
            Some(_) if exists => return Err(format!("The branch {branch} exists already. Leave out from to check it out, or take another name.")),
            // By its commit: a branch made from a remote's would otherwise push to that one.
            Some(from) => self.git(&repo.top, &["rev-parse", "--verify", "--quiet", &format!("{from}^{{commit}}")]).ok().filter(|_| !from.starts_with('-'))
                .ok_or_else(|| format!("There is no branch, tag or commit {from:?}."))?,
            None => "HEAD".into(),
        };
        let add: &[&str] = if exists { &["worktree", "add", &path, &branch] } else { &["worktree", "add", "-b", &branch, &path, &from] };
        self.git_within(&repo.top, add, FILES)??;
        Ok((path, branch))
    }

    /// Every checkout, when this one can be removed.
    pub fn removable(&self, repo: &Repo) -> Result<Vec<Checkout>, String> {
        if !repo.linked { return Err("This is the repository's main checkout, not a worktree.".into()); }
        let all = self.checkouts(repo)?;
        // Git may spell its path differently here: then its own refusal says that it is locked.
        match all.iter().find(|c| c.path == repo.top).and_then(|c| c.locked.as_deref()) {
            Some("") => return Err("This worktree is locked.".into()),
            Some(why) => return Err(format!("This worktree is locked: {why}")),
            None => {}
        }
        if let Some(other) = all.iter().find(|c| c.path != repo.top && inside(&c.path, &repo.top)) {
            return Err(format!("Another worktree is inside this one: {}. Remove that one first.", other.path));
        }
        Ok(all)
    }

    /// Whether this folder is a checkout's own, not one inside it.
    pub fn is_top(&self, folder: &str) -> Result<bool, String> {
        Ok(self.git(folder, &["rev-parse", "--show-prefix"])?.is_empty())
    }

    /// What would be lost with a worktree.
    pub fn losses(&self, repo: &Repo) -> Result<Losses, String> { Ok(self.at_risk(repo)?.0) }

    /// The same, and whether it has submodules.
    fn at_risk(&self, repo: &Repo) -> Result<(Losses, bool), String> {
        // Whatever the person's own settings hide: new files, and changes in submodules.
        let status = self.git(&repo.top, &["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain", "--untracked-files=normal", "--ignore-submodules=none"])?;
        // On a branch every commit stays with it. An unborn branch has none.
        let detached = self.asks(&repo.top, &["symbolic-ref", "--quiet", "HEAD"])?.is_err();
        let commits = detached && !self.git(&repo.top, &["rev-list", "-n1", "HEAD", "--not", "--branches", "--remotes", "--tags"])?.is_empty();
        let own = self.git(&repo.top, &["rev-parse", "--absolute-git-dir"])?;
        let mut modules = Vec::new();
        self.modules(&own, &["--file", &format!("{}/.gitmodules", repo.top)], "", &mut modules)?;
        let mut submodules = Vec::new();
        for (name, dir, pinned) in &modules {
            // Not on a remote, and not the commit the parent pins (git fetches that by hash, so it is
            // often on no remote branch here).
            let mut args = vec!["--git-dir", dir, "rev-list", "-n1", "--all", "--not", "--remotes"];
            args.extend(pinned.as_deref());
            if !self.git(&own, &args)?.is_empty() { submodules.push(name.clone()); }
        }
        Ok((Losses { uncommitted: !status.is_empty(), commits, submodules }, !modules.is_empty()))
    }

    /// The submodule repos git keeps for a checkout (nested ones too, checked out or not): name,
    /// folder, and the commit its parent records. `config`: what reads its .gitmodules.
    fn modules(&self, git_dir: &str, config: &[&str], parent: &str, out: &mut Vec<(String, String, Option<String>)>) -> Result<(), String> {
        let mut args = vec!["--git-dir", git_dir, "config"];
        args.extend(config);
        args.extend(["-z", "--get-regexp", r"^submodule\..*\.path$"]);
        let Ok(keys) = self.asks(git_dir, &args)? else { return Ok(()) }; // no .gitmodules, or no submodules in it
        // -z: "key\nvalue" records ended by NUL, so names and paths may hold spaces.
        for (key, path) in keys.split('\0').filter_map(|record| record.split_once('\n')) {
            let Some(name) = key.strip_prefix("submodule.").and_then(|k| k.strip_suffix(".path")) else { continue };
            let dir = format!("{git_dir}/modules/{name}");
            if self.asks(git_dir, &["--git-dir", &dir, "rev-parse", "--git-dir"])?.is_err() { continue; } // never checked out
            let pinned = self.asks(git_dir, &["--git-dir", git_dir, "rev-parse", "--verify", "--quiet", &format!("HEAD:{path}")])?.ok();
            // Names are only unique within their parent: nested ones carry its name.
            let name = format!("{parent}{name}");
            out.push((name.clone(), dir.clone(), pinned));
            if self.asks(git_dir, &["--git-dir", &dir, "cat-file", "-e", "HEAD:.gitmodules"])?.is_ok() {
                self.modules(&dir, &["--blob", "HEAD:.gitmodules"], &format!("{name}/"), out)?;
            }
        }
        Ok(())
    }

    /// Removes a worktree, never more than was agreed to. Its branch stays.
    pub fn remove(&self, repo: &Repo, agreed: &Agreed) -> Result<Result<(), Losses>, String> {
        let (losses, modules) = self.at_risk(repo)?;
        if !agreed.allows(&losses) { return Ok(Err(losses)); }
        let mut args = vec!["worktree", "remove"];
        // Git refuses changes and any submodule without it.
        if losses.uncommitted || modules { args.push("--force"); }
        args.push(&repo.top);
        self.git_within(&repo.main, &args, FILES)??;
        Ok(Ok(()))
    }
}

#[cfg(test)]
mod tests;
