//! `apollo-app import`: another home's settings come along once, and its mods run.
use serde_json::{Value, json};
use std::path::Path;
use std::process::{Command, Output};

fn app(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_apollo-app")).args(args)
        .env("APOLLO_APP_HOME", root.join("new")).env("HOME", root)
        .env("APC_SESSION", format!("import-{}", std::process::id()))
        .env("XDG_CONFIG_HOME", root.join("config")).env("XDG_STATE_HOME", root.join("state")).env("APPDATA", root.join("appdata"))
        .env_remove("APC_TERMINAL_ID").env_remove("APC_TERMINAL_SOCKET").env_remove("APC_SOCKET")
        .output().unwrap()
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
    let root = std::env::temp_dir().join(format!("apollo-import-{}", std::process::id()));
    let (old, new) = (root.join("old"), root.join("new"));
    write(&old.join("settings.json"), r#"{ "zoom": 1.2, "core": "/opt/old/core", "theme": "mine" }"#);
    write(&old.join("keys.json"), r#"{ "global": { "f9": "space.next" } }"#);
    write(&old.join("shared.json"), r#"{ "agents.sort": "space", "machines.names": {"a":"A"}, "space.colors": {"sp1":"ansi1"}, "[\"sidebar.width\",\"main\"]": 300, "frame.welcomed": "finished" }"#);
    write(&old.join("view.json"), "{}");
    write(&old.join("themes/mine.json"), "{}");
    let layout = r#"{"id":"root","type":"row","children":[]}"#;
    write(&old.join("layouts/mine.json"), layout);
    write(&old.join("layouts/main.json"), layout);
    // As shipped, edited since, and the person's own.
    for (name, text) in [("help", "// shipped"), ("menu", "// edited"), ("own", "// own")] { write(&old.join("mods").join(name).join("main.js"), text); }
    write(&old.join("installed.json"), &json!({ "help": { "main.js": fingerprint(b"// shipped") }, "menu": { "main.js": fingerprint(b"// was") } }).to_string());

    let out = app(&root, &["import", old.to_str().unwrap()]);
    let said = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success(), "{said}{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(read(&new.join("settings.json")), json!({ "zoom": 1.2, "theme": "mine" }));
    assert_eq!(read(&new.join("shared.json")), json!({ "agents.sort": "space", "[\"sidebar.width\",\"main\"]": 300, "frame.welcomed": "finished" }));
    let mut mods: Vec<_> = std::fs::read_dir(new.join("mods")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    mods.sort();
    assert_eq!(mods, ["menu-edited", "own"]);
    for there in ["keys.json", "themes/mine.json", "layouts/mine.json", "layouts/main-edited.json"] { assert!(new.join(there).is_file(), "{there}"); }
    assert!(!new.join("view.json").exists() && !new.join("layouts/main.json").exists());
    for line in ["mods/menu-edited", "layouts/main-edited.json", "keys.json"] { assert!(said.contains(line), "{said}"); }
    assert_eq!(read(&old.join("settings.json"))["core"], "/opt/old/core", "the source stays as it was");

    let again = app(&root, &["import", old.to_str().unwrap()]);
    assert_eq!(again.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&again.stderr).contains("is not empty"), "{again:?}");
    std::fs::remove_dir_all(root).unwrap();
}
