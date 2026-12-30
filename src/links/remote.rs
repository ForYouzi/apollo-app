//! Links to files on another machine. Its core says which of the spellings under the pointer
//! are there; nothing on this computer is looked at.

use super::{Candidate, Resolution, Target, handler_file_uri, has_scheme, percent_decode, without_place, without_suffix};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

/// Whether a path starts at a Windows drive.
pub fn on_a_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
}

/// The path to ask for: `~` stays, the core there knows its home. None: nothing to ask, as for a
/// relative path without the terminal's folder, or a variable only the program knows.
fn asked(text: &str, here: Option<&str>) -> Option<String> {
    // In a Unix folder a drive and a backslash are part of a name like any other.
    let unix = here.is_some_and(|here| here.starts_with('/'));
    let below = |name: &str| text.strip_prefix(name).filter(|rest| rest.is_empty() || rest.starts_with('/') || (!unix && rest.starts_with('\\')));
    if let Some(rest) = below("$HOME") { return Some(format!("~{rest}")); }
    // `file:///D:/a` is `D:/a` there.
    let drive = Some(text.strip_prefix('/').unwrap_or(text)).filter(|path| !unix && on_a_drive(path));
    if let Some(path) = drive { return Some(path.to_owned()); }
    if below("~").is_some() || text.starts_with('/') { return Some(text.to_owned()); }
    let here = here.filter(|here| !here.is_empty())?;
    if let Some(rest) = below("$PWD") { return Some(format!("{here}{rest}")); }
    (!text.starts_with('$')).then(|| format!("{}/{text}", here.trim_end_matches('/')))
}

/// Where `path` is and whether it is a folder; none when nothing is there. `stat` asks the machine
/// (`file.stat`).
fn look(path: &str, stat: &impl Fn(&str) -> Option<Value>) -> Option<(String, bool)> {
    let there = stat(path).filter(|there| there["exists"] == true)?;
    let kind = there["to_kind"].as_str().or(there["kind"].as_str())?;
    if ["missing", "unknown"].contains(&kind) { return None; }
    Some((straight(there["path"].as_str()?, stat), kind == "folder"))
}

/// `path` without its `..`. After a symlink, `..` is its target's parent, as for every program that
/// opens the path: there it stays.
fn straight(path: &str, stat: &impl Fn(&str) -> Option<Value>) -> String {
    if !path.contains("..") { return path.to_owned(); }
    let slash = if path.starts_with('/') { '/' } else { '\\' };
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split(['/', slash]) {
        let up = part == ".." && parts.last().is_some_and(|last| !["", ".."].contains(last))
            && stat(&parts.join(slash.encode_utf8(&mut [0; 4]))).is_some_and(|at| at["kind"] == "folder");
        if up { parts.pop(); } else { parts.push(part); }
    }
    let straight = parts.join(slash.encode_utf8(&mut [0; 4]));
    // A root keeps its slash.
    if straight.is_empty() || straight.ends_with(':') { format!("{straight}{slash}") } else { straight }
}

/// The folder a file is in.
pub fn folder_of(path: &str) -> String {
    let slash = if path.starts_with('/') { '/' } else { '\\' };
    let up = path.rsplit_once(slash).map_or("", |(up, _)| up);
    if up.is_empty() || up.ends_with(':') { format!("{up}{slash}") } else { up.to_owned() }
}

/// What to look for on the machine: the text itself, then without the place or period at its end.
fn spellings(candidate: &Candidate) -> Vec<String> {
    let both = |text: &str, bare: &str| {
        let mut all = vec![text.to_owned()];
        if bare != text { all.push(bare.to_owned()); }
        all
    };
    match candidate {
        // `ls --hyperlink` and others there write their own host's name.
        Candidate::Link(raw, _) if has_scheme(raw) => handler_file_uri(raw).map_or_else(Vec::new, |(_, path)| {
            both(path, without_place(path)).iter().filter_map(|path| String::from_utf8(percent_decode(path)?).ok())
                // `file:D:/a` is `file:///D:/a`.
                .map(|path| if on_a_drive(&path) { format!("/{path}") } else { path }).filter(|path| path.starts_with('/')).collect()
        }),
        Candidate::Link(raw, _) | Candidate::Path(raw) | Candidate::Fallback(raw, _) => both(raw, without_suffix(raw)),
        Candidate::Missing(_) => Vec::new(),
    }
}

/// Resolves what is under the pointer on `machine`. `stat` says what a path there is; `None` (not
/// allowed, no answer) means nothing is there.
pub fn resolve(candidates: &[Candidate], cwd: Option<&Path>, machine: &str, stat: impl Fn(&str) -> Option<Value> + Sync) -> HashMap<Candidate, Resolution> {
    let here = cwd.map(|cwd| cwd.to_string_lossy());
    let mut paths: Vec<(String, String)> = Vec::new();
    for text in candidates.iter().flat_map(spellings) {
        if !text.contains(['\n', '\0']) && !paths.iter().any(|(known, _)| *known == text)
            && let Some(path) = asked(&text, here.as_deref()) { paths.push((text, path)); }
    }
    let mut found = HashMap::new();
    // Together: each is a trip. The core looks at four at once.
    for some in paths.chunks(4) {
        let answers: Vec<_> = std::thread::scope(|s| {
            let asks: Vec<_> = some.iter().map(|(_, path)| { let stat = &stat; s.spawn(move || look(path, stat)) }).collect();
            asks.into_iter().map(|ask| ask.join().ok().flatten()).collect()
        });
        for ((text, _), at) in some.iter().zip(answers) {
            if let Some((path, folder)) = at { found.insert(text.clone(), Target::Remote { machine: machine.to_owned(), path, folder }); }
        }
    }
    candidates.iter().map(|candidate| {
        let native = match candidate {
            Candidate::Link(raw, _) if has_scheme(raw) && handler_file_uri(raw).is_none() => Some(Target::Url(raw.clone())),
            _ => spellings(candidate).iter().find_map(|text| found.get(text).cloned()),
        };
        // Checked there, like a WSL file: this computer has no say in it.
        (candidate.clone(), Resolution { native, guest: true, guest_file: None })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paths_are_looked_at_on_a_real_core() {
        if std::env::var_os("APOLLO_ON_CORE").is_none() { return; }
        assert!(std::env::var("APC_SESSION").unwrap().starts_with("dev-"), "never the person's core");
        crate::core_bin::use_core(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"));
        let core = crate::apc::Core::connect().unwrap();
        let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
        let cwd = home.join("my work");
        std::fs::create_dir_all(cwd.join("src")).unwrap();
        std::fs::create_dir_all(home.join("far/deep")).unwrap();
        std::fs::write(cwd.join("it's $(here)"), "").unwrap();
        #[cfg(unix)]
        for (to, link) in [("../far/deep", "link"), ("gone", "dangling")] { std::os::unix::fs::symlink(to, cwd.join(link)).unwrap(); }
        // Only this kind needs no rights there.
        #[cfg(windows)]
        for (to, link) in [("far/deep", "link"), ("gone", "dangling")] {
            let done = std::process::Command::new("cmd").args(["/d", "/c", "mklink", "/J"]).arg(cwd.join(link)).arg(home.join(to).to_str().unwrap().replace('/', "\\")).output().unwrap();
            assert!(done.status.success(), "{done:?}");
        }
        // This core stands for the machine: only `on` is another then.
        let stat = |path: &str| core.call("file.stat", json!({ "path": path })).ok();
        let at = |path: &str, folder| Some(Target::Remote { machine: "devbox".into(), path: home.join(path).to_str().unwrap().replace('/', std::path::MAIN_SEPARATOR_STR), folder });
        for (text, expected) in [
            ("src/", at("my work/src", true)), ("./src/../it's $(here):3", at("my work/it's $(here)", false)), ("$HOME/my work", at("my work", true)), ("~/far", at("far", true)),
            ("../far/deep", at("far/deep", true)), ("link", at("my work/link", true)), ("link/..", at("my work/link/..", true)), ("dangling", None), ("src/gone", None),
        ] {
            let candidate = Candidate::Path(text.into());
            assert_eq!(resolve(std::slice::from_ref(&candidate), Some(&cwd), "devbox", stat)[&candidate].native, expected, "{text}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn paths_are_found_where_the_terminal_is() {
        let root = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("apollo-remote-links-{}", std::process::id()));
        for dir in ["home/proj/src", "home/with space"] { std::fs::create_dir_all(root.join(dir)).unwrap(); }
        for file in ["home/proj/src/main.rs", "home/$(touch pwned)", "home/it's"] { std::fs::write(root.join(file), "").unwrap(); }
        std::fs::create_dir_all(root.join("far/deep")).unwrap();
        std::os::unix::fs::symlink(root.join("far/deep"), root.join("home/link")).unwrap();
        std::os::unix::fs::symlink(root.join("gone"), root.join("home/dangling")).unwrap();
        let (home, cwd) = (root.join("home"), root.join("home/proj"));
        let at = |rest: &str| home.join(rest).to_str().unwrap().to_owned();
        // As `file.stat` answers.
        let stat = |asked: &str| {
            let path = asked.strip_prefix('~').map_or_else(|| asked.into(), |rest| format!("{}{rest}", home.display()));
            let path: std::path::PathBuf = Path::new(&path).components().collect();
            let kind = |m: &std::fs::Metadata| if m.is_dir() { "folder" } else if m.is_symlink() { "link" } else { "file" };
            let mut said = json!({ "path": path, "exists": false });
            if let Ok(meta) = std::fs::symlink_metadata(&path) {
                (said["exists"], said["kind"]) = (json!(true), json!(kind(&meta)));
                if meta.is_symlink() { said["to_kind"] = json!(std::fs::metadata(&path).map_or("missing", |m| kind(&m))); }
            }
            Some(said)
        };
        let look = |candidates: &[Candidate]| resolve(candidates, Some(&cwd), "devbox", stat);
        let there = |path: String, folder: bool| Some(Target::Remote { machine: "devbox".into(), path, folder });
        for (text, expected) in [
            ("~/proj", there(at("proj"), true)),
            ("~", there(home.to_str().unwrap().into(), true)),
            ("$HOME/proj/src/", there(at("proj/src"), true)),
            ("src/main.rs", there(at("proj/src/main.rs"), false)),
            ("./src/../src/main.rs:12:3", there(at("proj/src/main.rs"), false)),
            ("$PWD/src/main.rs.", there(at("proj/src/main.rs"), false)),
            ("../with space", there(at("with space"), true)),
            ("~/it's", there(at("it's"), false)),
            ("~/$(touch pwned)", there(at("$(touch pwned)"), false)),
            ("~/link", there(at("link"), true)),
            // The parent of what the link leads to: only the machine knows it.
            ("~/link/..", there(at("link/.."), true)),
            ("~/dangling", None),
            ("~name", None),
            ("src/gone.rs", None),
            ("$SECRET/x", None),
        ] {
            let candidate = Candidate::Path(text.into());
            assert_eq!(look(std::slice::from_ref(&candidate))[&candidate].native, expected, "{text}");
        }
        // Several at once, and links with an address. `file:` names a file on that machine.
        let all = [
            Candidate::Path("src/gone.rs".into()), Candidate::Path("src".into()),
            Candidate::Link("https://example.com/a".into(), false),
            Candidate::Link(format!("file://hawk{}", at("with%20space")), false),
            Candidate::Missing("src".into()),
        ];
        let found = look(&all);
        let natives: Vec<_> = all.iter().map(|c| found[c].native.clone()).collect();
        assert_eq!(natives, [None, there(at("proj/src"), true), Some(Target::Url("https://example.com/a".into())), there(at("with space"), true), None]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn paths_on_a_windows_machine_are_its_own() {
        let stat = |path: &str| Some(match path {
            r"C:\My Work/src/main.rs" => json!({ "exists": true, "kind": "file", "path": r"C:\My Work\src\main.rs" }),
            r"C:\My Work/../notes" => json!({ "exists": true, "kind": "folder", "path": r"C:\My Work\..\notes" }),
            r"C:\My Work" => json!({ "exists": true, "kind": "folder", "path": path }),
            _ => json!({ "exists": false, "path": path }),
        });
        let all = ["src/main.rs:3", "../notes", "gone"].map(|text| Candidate::Path(text.into()));
        let found = resolve(&all, Some(Path::new(r"C:\My Work")), "winvm", stat);
        let there = |path: &str, folder| Some(Target::Remote { machine: "winvm".into(), path: path.into(), folder });
        assert_eq!(all.each_ref().map(|c| found[c].native.clone()), [there(r"C:\My Work\src\main.rs", false), there(r"C:\notes", true), None]);
        // On another drive than the terminal's folder.
        let main = r"D:\src\main.rs";
        let stat = |path: &str| Some(json!({ "exists": path.replace('/', "\\") == main, "kind": "file", "path": main }));
        let all = [Candidate::Path(main.into()), Candidate::Path(format!("{main}:3")), Candidate::Path("D:/src/main.rs".into()), Candidate::Link("file:///D:/src/main.rs".into(), false), Candidate::Link("file://winvm/D:/src/main.rs:3".into(), false)];
        for here in [Some(Path::new(r"C:\My Work")), None] {
            let found = resolve(&all, here, "winvm", stat);
            assert!(all.iter().all(|c| found[c].native == there(main, false)), "{found:?}");
        }
        // `~` with the slash of Windows, and a file URL without any.
        let asks = |text: Candidate, here: &str| { let asked = std::sync::Mutex::new(Vec::new()); resolve(std::slice::from_ref(&text), Some(Path::new(here)), "winvm", |path| { asked.lock().unwrap().push(path.to_owned()); None }); asked.into_inner().unwrap() };
        for (text, windows, unix) in [
            (Candidate::Path(r"~\Documents\notes.txt".into()), vec![r"~\Documents\notes.txt"], vec![r"/srv/~\Documents\notes.txt"]),
            (Candidate::Path(r"$HOME\a".into()), vec![r"~\a"], vec![]),
            (Candidate::Path("~name".into()), vec!["C:\\work/~name"], vec!["/srv/~name"]),
            (Candidate::Link("file:D:/src/main.rs".into(), false), vec!["D:/src/main.rs"], vec!["/D:/src/main.rs"]),
            (Candidate::Link("file:src/main.rs".into(), false), vec![], vec![]),
        ] {
            assert_eq!((asks(text.clone(), r"C:\work"), asks(text.clone(), "/srv")), (windows.into_iter().map(str::to_owned).collect(), unix.into_iter().map(str::to_owned).collect()), "{text:?}");
        }
        // Such a name on a Unix machine is a file in the terminal's folder.
        let name = Candidate::Path(r"D:\a".into());
        let found = resolve(std::slice::from_ref(&name), Some(Path::new("/srv")), "devbox", |path| Some(json!({ "exists": path == r"/srv/D:\a", "kind": "file", "path": path })));
        assert_eq!(found[&name].native, Some(Target::Remote { machine: "devbox".into(), path: r"/srv/D:\a".into(), folder: false }));
        for (path, folder) in [(r"C:\My Work\a.rs", r"C:\My Work"), (r"C:\a.rs", r"C:\"), ("/srv/a b/c", "/srv/a b"), ("/c", "/")] { assert_eq!(folder_of(path), folder); }
    }

    #[test]
    fn a_machine_that_does_not_answer_has_no_paths_but_web_links_work() {
        let (path, url) = (Candidate::Path("~/proj".into()), Candidate::Link("https://example.com".into(), false));
        let found = resolve(&[path.clone(), url.clone()], None, "devbox", |_| None);
        assert_eq!(found[&path].native, None);
        assert_eq!(found[&url].native, Some(Target::Url("https://example.com".into())));
        // Only a web link: the machine is not asked.
        resolve(&[url], None, "devbox", |_| panic!("asked"));
    }
}
