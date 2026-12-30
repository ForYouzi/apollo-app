//! `apollo-app import`: another home's settings come along once, and its mods run.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn app(root: &Path, args: &[&str]) -> Output { command(root, &root.join("new"), args).output().unwrap() }

fn command(root: &Path, home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_apollo-app"));
    command.args(args).env("APOLLO_APP_HOME", home).env("HOME", root)
        .env("APC_SESSION", format!("import-{}", std::process::id()))
        .env("XDG_CONFIG_HOME", root.join("config")).env("XDG_STATE_HOME", root.join("state")).env("APPDATA", root.join("appdata"))
        .env_remove("APC_TERMINAL_ID").env_remove("APC_TERMINAL_SOCKET").env_remove("APC_SOCKET");
    command
}

/// An empty folder for one test.
fn fresh(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("apollo-import-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

/// FNV-1a, as installed.json keeps it.
fn fingerprint(bytes: &[u8]) -> String {
    format!("{:016x}", bytes.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3)))
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read(path: &Path) -> Value { serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap() }

#[test]
fn a_home_comes_along_once_and_only_what_the_person_made() {
    let root = fresh("once");
    let (old, new) = (root.join("old"), root.join("new"));
    write(&old.join("settings.json"), r#"{ "zoom": 1.2, "core": "/opt/old/core", "theme": "mine" }"#);
    write(&old.join("keys.json"), r#"{ "global": { "f9": "project.select:2", "f8": {"command": "context.new"}, "f7": "mod.open:start", "f6": "project.build", "f5": "pane.zoom" } }"#);
    write(&old.join("shared.json"), r#"{ "agents.sort": "space", "[]": 1, "machines.names": {"a":"A"}, "space.colors": {"sp1":"ansi1"}, "[\"sidebar.width\",\"main\"]": 300, "[\"sidebar.folded\",\"main\"]": true, "frame.welcomed": "finished" }"#);
    write(&old.join("view.json"), "{}");
    write(&old.join("themes/mine.json"), "{}");
    let layout = r#"{"id":"root","type":"row","children":[]}"#;
    write(&old.join("layouts/mine.json"), layout);
    write(&old.join("layouts/main.json"), layout);
    // Folded there, on a Mac, and one that is open.
    write(&old.join("layouts/.state/mine.json"), r#"{"nodes":{"sidebar":{"size":{"px":76.0}},"panel":{"hidden":true}}}"#);
    write(&old.join("layouts/.state/main.json"), r#"{"nodes":{"sidebar":{"size":{"px":240}}}}"#);
    // As shipped, edited since, and the person's own.
    for (name, text) in [("help", "// shipped"), ("menu", "// edited"), ("own", "// own")] { write(&old.join("mods").join(name).join("main.js"), text); }
    write(&old.join("installed.json"), &json!({ "help": { "main.js": fingerprint(b"// shipped") }, "menu": { "main.js": fingerprint(b"// was") } }).to_string());

    let out = app(&root, &["import", old.to_str().unwrap()]);
    let said = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success(), "{said}{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(read(&new.join("settings.json")), json!({ "zoom": 1.2, "theme": "mine" }));
    assert_eq!(read(&new.join("shared.json")), json!({ "agents.sort": "space", "[\"sidebar.width\",\"main\"]": 300, "frame.welcomed": "finished" }));
    assert_eq!(read(&new.join("keys.json")), json!({ "global": { "f9": "space.select:2", "f8": {"command": "tab.new"}, "f7": "tab.new", "f6": "project.build", "f5": "pane.zoom" } }));
    assert_eq!(read(&new.join("layouts/.state/mine.json")), json!({ "nodes": { "sidebar": { "size": { "px": 56 } }, "panel": { "hidden": true } } }));
    assert_eq!(read(&new.join("layouts/.state/main-edited.json"))["nodes"]["sidebar"]["size"]["px"], 240);
    assert_eq!(entries(&new.join("mods")), ["menu-edited", "own"]);
    for there in ["keys.json", "themes/mine.json", "layouts/mine.json", "layouts/main-edited.json"] { assert!(new.join(there).is_file(), "{there}"); }
    assert!(!new.join("view.json").exists() && !new.join("layouts/main.json").exists());
    for line in ["mods/menu-edited", "layouts/main-edited.json", "keys.json"] { assert!(said.contains(line), "{said}"); }
    assert!(said.contains("wherever they stood:\n  keys.json\n"), "{said}");
    assert_eq!(read(&old.join("settings.json"))["core"], "/opt/old/core", "the source stays as it was");

    let again = app(&root, &["import", old.to_str().unwrap()]);
    assert_eq!(again.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&again.stderr).contains("is not empty"), "{again:?}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_edited_copy_takes_a_name_nobody_has() {
    let root = fresh("names");
    let (old, new) = (root.join("old"), root.join("new"));
    write(&old.join("settings.json"), r#"{ "layouts": { "main": { "compact": true }, "main-edited-2": { "keep": 1 } } }"#);
    write(&old.join("mods/menu/main.js"), "image(\"mods/menu/a.png\"); // edited");
    write(&old.join("mods/menu/only-here.js"), "");
    write(&old.join("mods/menu-edited/main.js"), "// own");
    write(&old.join("layouts/main.json"), r#"{"id":"edited"}"#);
    write(&old.join("layouts/.state/main.json"), "clicks");
    write(&old.join("layouts/main-edited.json"), r#"{"id":"own"}"#);
    // An empty home is as good as none.
    std::fs::create_dir(&new).unwrap();

    let out = app(&root, &["import", old.to_str().unwrap()]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(entries(&new.join("mods")), ["menu-edited", "menu-edited-2"]);
    assert_eq!(entries(&new.join("mods/menu-edited")), ["main.js"]);
    assert_eq!(std::fs::read_to_string(new.join("mods/menu-edited/main.js")).unwrap(), "// own");
    assert_eq!(std::fs::read_to_string(new.join("mods/menu-edited-2/main.js")).unwrap(), "image(\"mods/menu-edited-2/a.png\"); // edited");
    // `main-edited-2` has options in the settings: they are another layout's.
    assert_eq!(read(&new.join("layouts/main-edited.json")), json!({ "id": "own" }));
    assert_eq!(read(&new.join("layouts/main-edited-3.json")), json!({ "id": "edited" }));
    assert_eq!(std::fs::read_to_string(new.join("layouts/.state/main-edited-3.json")).unwrap(), "clicks");
    assert_eq!(read(&new.join("settings.json"))["layouts"], json!({ "main": { "compact": true }, "main-edited-2": { "keep": 1 }, "main-edited-3": { "compact": true } }));
    assert_eq!(entries(&root), ["new", "old"]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_edited_copy_keeps_away_from_a_name_in_other_letters() {
    let root = fresh("letters");
    let (old, new) = (root.join("old"), root.join("new"));
    write(&old.join("mods/menu/main.js"), "// edited");
    write(&old.join("mods/menu-Edited/main.js"), "// own");
    write(&old.join("layouts/main.json"), r#"{"id":"edited"}"#);
    write(&old.join("layouts/main-Edited.json"), r#"{"id":"own"}"#);
    let out = app(&root, &["import", old.to_str().unwrap()]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(entries(&new.join("mods")), ["menu-Edited", "menu-edited-2"]);
    assert_eq!(entries(&new.join("layouts")), ["main-Edited.json", "main-edited-2.json"]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn options_that_have_no_room_stop_the_import() {
    let root = fresh("options");
    let old = root.join("old");
    write(&old.join("settings.json"), &json!({ "layouts": { "main": { "text": "x".repeat(700 * 1024) } } }).to_string());
    write(&old.join("layouts/main.json"), r#"{"id":"edited"}"#);
    let out = app(&root, &["import", old.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1), "{}", String::from_utf8_lossy(&out.stdout));
    assert!(String::from_utf8_lossy(&out.stderr).contains("settings.json"), "{out:?}");
    assert_eq!(entries(&root), ["old"]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn of_two_imports_at_once_one_wins_whole() {
    let root = fresh("race");
    for who in ["a", "b"] { for n in 0..60 { write(&root.join(who).join(format!("mods/{who}{n}/main.js")), who); } }
    for round in 0..5 {
        let home = root.join(format!("new{round}"));
        let both = ["a", "b"].map(|who| (who, command(&root, &home, &["import", root.join(who).to_str().unwrap()]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap()));
        let won: Vec<_> = both.into_iter().filter_map(|(who, mut child)| child.wait().unwrap().success().then_some(who)).collect();
        assert_eq!(won.len(), 1, "{won:?}");
        let mods = entries(&home.join("mods"));
        assert!(mods.len() == 60 && mods.iter().all(|name| name.starts_with(won[0])), "{mods:?}");
    }
    assert_eq!(entries(&root), ["a", "b", "new0", "new1", "new2", "new3", "new4"]);
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
mod links {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn a_folder_and_a_home_in_each_other_are_refused_before_anything_is_written() {
        let root = fresh("overlap");
        let old = root.join("old");
        write(&old.join("settings.json"), "{}");
        write(&old.join("mods/own/main.js"), "// own");
        symlink(&old, root.join("link")).unwrap();
        for (from, home) in [("old", "old/new"), ("link", "old/a/new"), ("old", "link/new"), (".", "new"), ("old/mods", "old")] {
            let out = command(&root, &root.join(home), &["import", root.join(from).to_str().unwrap()]).output().unwrap();
            assert_eq!(out.status.code(), Some(1), "{from} to {home}: {out:?}");
            assert!(String::from_utf8_lossy(&out.stderr).contains("are in each other"), "{from} to {home}: {out:?}");
        }
        let out = command(&root, &root.join("link"), &["import", old.to_str().unwrap()]).output().unwrap();
        assert!(String::from_utf8_lossy(&out.stderr).contains("that is this home"), "{out:?}");
        assert_eq!(entries(&root), ["link", "old"]);
        assert_eq!(entries(&old), ["mods", "settings.json"]);
        // By a folder that isn't there, so that nobody can say where it leads.
        let out = command(&root, &root.join("missing/../old/new"), &["import", old.to_str().unwrap()]).output().unwrap();
        assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("missing"), "{out:?}");
        assert_eq!((entries(&root), entries(&old)), (vec!["link".into(), "old".into()], vec!["mods".into(), "settings.json".into()]));
        // The folder of the new home, by a link deep in a mod.
        std::fs::create_dir(root.join("config")).unwrap();
        symlink(root.join("config"), old.join("mods/own/all")).unwrap();
        let out = command(&root, &root.join("config/new"), &["import", old.to_str().unwrap()]).output().unwrap();
        assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("mods/own/all"), "{out:?}");
        assert!(entries(&root.join("config")).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_persons_links_are_followed_and_a_loop_ends() {
        let root = fresh("links");
        let (old, new, dots) = (root.join("old"), root.join("new"), root.join("dotfiles"));
        write(&dots.join("settings.json"), r#"{ "zoom": 1.5 }"#);
        write(&dots.join("own/a/one.js"), "1");
        write(&dots.join("own/b/two.js"), "2");
        std::fs::create_dir_all(old.join("mods")).unwrap();
        symlink(dots.join("settings.json"), old.join("settings.json")).unwrap();
        symlink(dots.join("own"), old.join("mods/own")).unwrap();
        symlink("../b", dots.join("own/a/to-b")).unwrap();
        symlink("../a", dots.join("own/b/to-a")).unwrap();
        // What a link led to and is gone: said, and no reason to stop.
        symlink("gone.js", dots.join("own/a/lost.js")).unwrap();
        symlink(dots.join("gone.json"), old.join("keys.json")).unwrap();
        // The new home may be a link too.
        std::fs::create_dir(dots.join("home")).unwrap();
        symlink(dots.join("home"), &new).unwrap();

        let out = app(&root, &["import", old.to_str().unwrap()]);
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{out:?}");
        assert!(std::fs::symlink_metadata(&new).unwrap().is_symlink());
        assert_eq!(read(&new.join("settings.json")), json!({ "zoom": 1.5 }));
        assert!(!std::fs::symlink_metadata(new.join("settings.json")).unwrap().is_symlink());
        assert_eq!(entries(&new.join("mods/own/a")), ["one.js", "to-b"]);
        assert_eq!(entries(&new.join("mods/own/a/to-b")), ["two.js"]);
        assert_eq!(entries(&new.join("mods/own/b/to-a")), ["one.js"]);
        assert!(!std::fs::symlink_metadata(new.join("mods/own/a/to-b")).unwrap().is_symlink());
        for lost in ["mods/own/a/lost.js", "keys.json"] { assert!(said.contains(&format!("{lost} was left out")), "{said}"); }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_leaves_the_home_as_it_was() {
        let root = fresh("whole");
        let (old, new) = (root.join("old"), root.join("new"));
        let mode = |path: &Path, mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        for file in ["settings.json", "installed.json", "layouts/mine.json", "themes/mine.json", "mods/own/main.js"] { write(&old.join(file), "{}"); }
        for home_there in [false, true] {
            if home_there { std::fs::create_dir(&new).unwrap(); }
            for part in ["settings.json", "installed.json", "layouts", "themes/mine.json", "mods", "mods/own", "mods/own/main.js"] {
                mode(&old.join(part), 0o000);
                let out = app(&root, &["import", old.to_str().unwrap()]);
                mode(&old.join(part), if old.join(part).is_dir() { 0o755 } else { 0o644 });
                assert_eq!(out.status.code(), Some(1), "{part}: {out:?}");
                assert!(String::from_utf8_lossy(&out.stderr).contains(old.join(part).to_str().unwrap()), "{part}: {out:?}");
                assert_eq!(new.exists(), home_there, "{part}");
                assert!(!home_there || entries(&new).is_empty(), "{part}");
                assert_eq!(entries(&root).len(), 1 + home_there as usize, "{part}: {:?}", entries(&root));
            }
        }
        // And the next try is the first.
        let out = app(&root, &["import", old.to_str().unwrap()]);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(entries(&new), ["layouts", "mods", "settings.json", "themes"]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
