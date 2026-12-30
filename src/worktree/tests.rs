use super::*;
use std::path::{Path, PathBuf};

/// Repositories of their own: never the one this code is in.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let folder = crate::test_tmp().join(format!("apollo-worktree-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        // As Git spells it, which can't read the `\\?\` that this puts before it on Windows.
        Scratch(if cfg!(windows) { folder } else { folder.canonicalize().unwrap() })
    }

    /// `main` with one commit.
    fn repo(name: &str) -> Scratch {
        let scratch = Scratch::new(name);
        scratch.init("main");
        scratch
    }

    fn init(&self, name: &str) {
        git(&self.0, &["init", "-q", "--initial-branch=main", name]);
        commit(&self.0.join(name), "first");
    }

    fn at(&self, path: &str) -> String { slashes(self.0.join(path).to_str().unwrap()) }

    fn create(&self, new: New) -> Result<(String, String), String> {
        let place = here();
        place.create(&place.need(&self.at("main"))?, &new, &self.at("home"), || Ok(self.at("trees")))
    }

    fn tree(&self, branch: &str) -> Repo {
        let (path, _) = self.create(New { branch: Some(branch.into()), ..New::default() }).unwrap();
        here().need(&path).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn here() -> Place { Place::on(None) }

fn git(folder: &Path, args: &[&str]) -> String {
    let out = crate::spawn::command("git").current_dir(folder)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgSign=false", "-c", "protocol.file.allow=always"]).args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn commit(folder: &Path, message: &str) { git(folder, &["commit", "-q", "--allow-empty", "-m", message]); }

fn force() -> Value { serde_json::json!(true) }

#[test]
fn a_branch_name_is_one_folder_name() {
    for (branch, folder) in [
        ("음악수행", "음악수행"), ("쪼지학", "쪼지학"), ("हिन्दी", "हिन्दी"), ("हिंदी", "हिंदी"), ("का", "का"), ("कि", "कि"), ("বাংলা", "বাংলা"),
        ("feature/हिन्दी", "feature-हिन्दी"), ("feature/음악수행-１２٣", "feature-음악수행-１２٣"),
        ("\u{110B}\u{1173}\u{11B7}", "음"), ("feature/ASCII_1.2--fix", "feature-ASCII_1.2--fix"),
    ] {
        assert_eq!(slug(branch), folder, "{branch}");
    }
    let names = ["🎵", "🎶"].map(slug);
    assert!(names.iter().all(|n| n.starts_with("branch-") && n.len() == 15) && names[0] != names[1] && names[0] == slug("🎵"), "{names:?}");
}

#[test]
fn a_suggested_name_is_as_apollo_tui_makes_it() {
    assert_eq!(suggested(9), "worktree/calm-cloud-0009"); // the TUI's own test
    assert_eq!(suggested(0x1_0000 + 63), "worktree/silver-valley-003f");
}

#[test]
fn the_directory_is_a_setting_from_the_home_of_the_machine() {
    let set = |directory: Value| serde_json::json!({ "worktrees": { "directory": directory } }).to_string();
    for (settings, home, expected) in [
        (String::new(), "/home/user", "/home/user/.apollo/worktrees"),
        ("{}".into(), "/home/user", "/home/user/.apollo/worktrees"),
        (set("~/Developer/worktrees".into()), "/home/remote", "/home/remote/Developer/worktrees"),
        (set("/srv/worktrees/".into()), "/home/remote", "/srv/worktrees"),
        (set("C:\\Developer\\Work Trees\\".into()), "C:\\Users\\user", "C:/Developer/Work Trees"),
        (set("~\\Developer\\worktrees".into()), "C:\\Users\\user", "C:/Users/user/Developer/worktrees"),
        (set("~".into()), "/home/user", "/home/user"),
        (set("/".into()), "/home/user", ""),
    ] {
        assert_eq!(directory(&settings, home).as_deref(), Ok(expected), "{settings}");
    }
    for bad in [serde_json::json!(""), "   ".into(), 42.into(), serde_json::json!({}), "relative/worktrees".into(), "C:relative".into()] {
        assert!(directory(&set(bad.clone()), "/home/user").unwrap_err().contains("worktrees.directory"), "{bad}");
    }
    assert!(directory("{", "/home/user").is_err());
}

#[test]
fn a_folder_is_in_the_deepest_checkout() {
    let all: Vec<_> = ["C:/repo", "C:/repo/nested", "C:/repo-other"].map(|path| Checkout { path: path.into(), branch: None, main: false, committed: 0, locked: None }).into();
    let shown = |folder: &str| all.iter().filter(|c| shows(folder, &c.path, &all)).map(|c| c.path.as_str()).collect::<Vec<_>>();
    assert_eq!(shown("C:\\repo\\nested\\src"), ["C:/repo/nested"]);
    assert_eq!(shown("C:/repo/src"), ["C:/repo"]);
    assert_eq!(shown("C:/repo-other"), ["C:/repo-other"]);
    assert!(shown("C:/elsewhere").is_empty());
}

#[test]
fn a_worktree_starts_from_another_branch_in_a_folder_of_its_own() {
    let s = Scratch::repo("create");
    let main = s.0.join("main");
    git(&main, &["checkout", "-q", "-b", "develop"]);
    commit(&main, "second");
    let head = |path: &str| git(Path::new(path), &["log", "-1", "--format=%s"]);
    // From the current commit, in the usual folder.
    let (path, branch) = s.create(New { branch: Some("feature/new".into()), ..New::default() }).unwrap();
    assert_eq!((path.as_str(), branch.as_str(), head(&path).as_str()), (s.at("trees/main/feature-new").as_str(), "feature/new", "second"));
    // From another branch, in a folder below the home folder.
    let (path, _) = s.create(New { branch: Some("fix".into()), from: Some("main".into()), path: Some("~/my fix".into()) }).unwrap();
    assert_eq!((path.as_str(), head(&path).as_str()), (s.at("home/my fix").as_str(), "first"));
    // A branch that exists is checked out, and never started anew.
    let exists = |from: Option<&str>| s.create(New { branch: Some("main".into()), from: from.map(str::to_owned), path: None });
    assert!(exists(Some("develop")).unwrap_err().contains("exists already"));
    assert_eq!(head(&exists(None).unwrap().0), "first");
    for from in ["no-such", "--all", ""] {
        let why = s.create(New { branch: Some("other".into()), from: Some(from.into()), path: None }).unwrap_err();
        assert!(why.contains("no branch, tag or commit"), "{why}");
    }
    assert!(s.create(New { branch: Some(" ".into()), ..New::default() }).is_err());
    assert!(s.create(New { path: Some("relative".into()), ..New::default() }).unwrap_err().contains("absolute"));
    assert!(!git(&main, &["branch", "--list", "other"]).contains("other"));
    // Nobody named it.
    let (path, branch) = s.create(New::default()).unwrap();
    assert!(regex::Regex::new("^worktree/[a-z]+-[a-z]+-[0-9a-f]{4}$").unwrap().is_match(&branch), "{branch}");
    assert_eq!(path, s.at(&format!("trees/main/{}", branch.replace('/', "-"))));
}

#[test]
fn a_branch_made_from_a_remotes_does_not_push_to_it() {
    let s = Scratch::repo("remote");
    git(&s.0, &["clone", "-q", "main", "clone"]);
    let place = here();
    let repo = place.need(&s.at("clone")).unwrap();
    let new = New { branch: Some("mine".into()), from: Some("origin/main".into()), path: None };
    place.create(&repo, &new, "", || Ok(s.at("trees"))).unwrap();
    assert_eq!(git(&s.0.join("clone"), &["for-each-ref", "--format=%(refname:short)>%(upstream)", "refs/heads/mine"]), "mine>");
}

#[test]
fn checkouts_are_listed_the_main_one_first() {
    let s = Scratch::repo("list");
    let place = here();
    let main = s.0.join("main");
    let (old, gone) = (s.tree("old"), s.tree("gone"));
    std::fs::remove_dir_all(&gone.top).unwrap();
    git(&main, &["worktree", "lock", "--reason", "on a disk that is away", &old.top]);
    let new = s.tree("new");
    git(Path::new(&new.top), &["-c", "core.hooksPath=/dev/null", "commit", "-q", "--allow-empty", "-m", "later", "--date=2030-01-01T00:00:00"]);
    let repo = place.need(&s.at("main")).unwrap();
    assert_eq!(repo, Repo { top: s.at("main"), main: s.at("main"), name: "main".into(), linked: false });
    let all = place.checkouts(&repo).unwrap();
    let branches: Vec<_> = all.iter().map(|c| (c.branch.as_deref().unwrap(), c.main)).collect();
    assert_eq!(branches[0], ("main", true));
    assert_eq!(branches[1..].iter().map(|b| b.0).collect::<std::collections::BTreeSet<_>>(), ["new", "old"].into(), "one whose folder is gone is not listed");
    assert_eq!(all.iter().find(|c| c.path == old.top).unwrap().locked.as_deref(), Some("on a disk that is away"));
    assert_eq!((old.main, old.name, old.linked), (s.at("main"), "main".to_owned(), true));
    std::fs::create_dir(s.0.join("plain")).unwrap();
    assert_eq!(place.repo(&s.at("plain")), Ok(None));
    assert!(place.need(&s.at("plain")).unwrap_err().ends_with("is not in a git repository."));
}

#[test]
fn a_bare_repo_beside_its_worktrees_is_named_after_its_project() {
    let s = Scratch::repo("bare");
    git(&s.0, &["clone", "-q", "--bare", "main", "project/.bare"]);
    git(&s.0.join("project/.bare"), &["worktree", "add", "-q", "-b", "topic", "../topic"]);
    let place = here();
    let repo = place.need(&s.at("project/topic")).unwrap();
    assert_eq!(repo, Repo { top: s.at("project/topic"), main: s.at("project/.bare"), name: "project".into(), linked: true });
    let all = place.checkouts(&repo).unwrap();
    assert_eq!(all.iter().map(|c| (c.path.clone(), c.main)).collect::<Vec<_>>(), [(s.at("project/topic"), false)]);
    assert_eq!(place.remove(&repo, &Agreed::read(&Value::Null).unwrap()), Ok(Ok(())));
}

#[test]
fn what_is_nowhere_else_stays_until_it_is_agreed_to() {
    let s = Scratch::repo("losses");
    let place = here();
    let none = || Agreed::read(&Value::Null).unwrap();
    let branches = || git(&s.0.join("main"), &["branch", "--format=%(refname:short)"]);

    // Commits on its branch stay with it: nothing is lost.
    let clean = s.tree("clean");
    commit(Path::new(&clean.top), "unmerged");
    assert_eq!(place.losses(&clean), Ok(Losses::default()));
    assert_eq!(place.remove(&clean, &none()), Ok(Ok(())));
    assert!(!Path::new(&clean.top).exists() && branches().contains("clean"));

    // A new file, also when the person's Git hides those.
    let dirty = s.tree("dirty");
    git(&s.0.join("main"), &["config", "status.showUntrackedFiles", "no"]);
    std::fs::write(Path::new(&dirty.top).join("new.txt"), "work").unwrap();
    let uncommitted = Losses { uncommitted: true, ..Losses::default() };
    assert_eq!(place.remove(&dirty, &none()), Ok(Err(uncommitted.clone())));
    assert!(Path::new(&dirty.top).join("new.txt").exists());

    // Commits on no branch too, agreed to one by one.
    git(Path::new(&dirty.top), &["checkout", "-q", "--detach"]);
    assert_eq!(place.losses(&dirty), Ok(uncommitted.clone()), "a detached commit that a branch has is safe");
    commit(Path::new(&dirty.top), "on no branch");
    let both = Losses { commits: true, ..uncommitted.clone() };
    assert_eq!(place.remove(&dirty, &Agreed::Only(uncommitted)), Ok(Err(both.clone())));
    assert!(both.why().contains("uncommitted changes, and it has commits that are on no branch"));
    assert_eq!(place.remove(&dirty, &Agreed::read(&serde_json::json!(both)).unwrap()), Ok(Ok(())));
    assert!(!Path::new(&dirty.top).exists());

    // A branch without a commit has none to lose.
    let empty = s.tree("empty");
    git(Path::new(&empty.top), &["checkout", "-q", "--orphan", "unborn"]);
    assert_eq!(place.losses(&empty), Ok(Losses::default()));
    assert!(Agreed::read(&serde_json::json!("yes")).is_err());
}

#[test]
fn a_submodules_unpushed_commits_count() {
    let s = Scratch::repo("submodule");
    s.init("part");
    git(&s.0.join("main"), &["submodule", "add", "-q", &s.at("part"), "the part"]);
    commit(&s.0.join("main"), "with a part");
    let place = here();
    assert!(!place.need(&s.at("main/the part")).unwrap().linked, "a submodule is no worktree");
    let tree = s.tree("topic");
    git(Path::new(&tree.top), &["submodule", "update", "-q", "--init"]);
    let part = Path::new(&tree.top).join("the part");
    assert_eq!(place.losses(&tree), Ok(Losses::default()));
    commit(&part, "only here");
    git(Path::new(&tree.top), &["config", "diff.ignoreSubmodules", "all"]);
    let losses = Losses { uncommitted: true, commits: false, submodules: vec!["the part".into()] };
    assert_eq!(place.remove(&tree, &Agreed::read(&Value::Null).unwrap()), Ok(Err(losses)));
    assert_eq!(place.remove(&tree, &Agreed::read(&force()).unwrap()), Ok(Ok(())));
    assert!(!part.exists());
}

#[test]
fn the_main_checkout_a_locked_one_and_one_with_another_inside_stay() {
    let s = Scratch::repo("stay");
    let place = here();
    let refused = |repo: &Repo| place.removable(repo).unwrap_err();
    assert!(refused(&place.need(&s.at("main")).unwrap()).contains("main checkout"));
    let tree = s.tree("outer");
    git(&s.0.join("main"), &["worktree", "add", "-q", "-b", "inner", &format!("{}/inner", tree.top)]);
    assert!(refused(&tree).contains("Another worktree is inside this one"));
    git(&s.0.join("main"), &["worktree", "remove", &format!("{}/inner", tree.top)]);
    assert_eq!(place.removable(&tree).unwrap().len(), 2);
    git(&s.0.join("main"), &["worktree", "lock", "--reason", "Réservé\nleave it", &tree.top]);
    let why = refused(&tree);
    assert!(why.starts_with("This worktree is locked:") && why.contains("Réservé") && why.contains("leave it"), "{why}");
    // Locked after it was looked at: Git refuses, and force doesn't change that.
    assert!(place.remove(&tree, &Agreed::read(&force()).unwrap()).unwrap_err().contains("locked"));
    assert!(Path::new(&tree.top).exists());
}

#[test]
fn another_machines_home_is_asked_of_its_shell() {
    let place = |sh: bool| Place(Box::new(move |command, _, _, _| Ok(match (command, sh) {
        ("sh", true) => (0, "/home/far\n".into(), String::new()),
        ("powershell.exe", _) => (0, "C:\\Users\\far\r\n".into(), String::new()),
        _ => return Err("cannot start sh: not there".into()),
    })));
    assert_eq!(place(true).home().unwrap(), "/home/far");
    assert_eq!(place(false).home().unwrap(), "C:/Users/far");
}

/// Git's sh on Windows calls the folder `/c/Users/far`: there every other program has to find it.
#[test]
fn the_home_of_a_windows_machine_with_gits_sh_is_one_for_every_program() {
    let asks = |tools: Option<std::path::PathBuf>| Place(Box::new(move |command, args, _, _| {
        let mut run = std::process::Command::new(command);
        if let Some(tools) = &tools { run.env("PATH", format!("{}:/usr/bin:/bin", tools.display())).env("HOME", "/c/Users/far"); }
        let out = run.args(args).output().map_err(|e| e.to_string())?;
        Ok((out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap(), String::new()))
    })).home().unwrap();
    // This computer's own sh, on Windows a real one of Git.
    let home = asks(None);
    assert!(std::path::Path::new(&home).is_absolute(), "{home}");
    // Its `cygpath`, elsewhere a stand-in for it.
    #[cfg(unix)]
    {
        let tools = crate::test_tmp().join(format!("apollo-cygpath-{}", std::process::id()));
        std::fs::create_dir_all(&tools).unwrap();
        crate::on_core::script_program(&tools.join("cygpath"), "[ \"$1 $2\" = '-m /c/Users/far' ] && echo C:/Users/far\n");
        assert_eq!(asks(Some(tools.clone())), "C:/Users/far");
        std::fs::remove_dir_all(tools).unwrap();
    }
}
