//! "This computer" is a real WSL: `scripts/on-wsl` runs this in CI on Windows. The window is the real
//! one, without pictures: gpui draws none there without a window on a screen.
use super::*;

/// The first terminal's lines, as this window has them.
fn lines(look: &mut Look, address: &str) -> Vec<String> {
    look.edit(|this, _, cx| {
        let Some(term) = this.terms.values().find(|t| t.address == address) else { return vec![] };
        let rows = term.view.read(cx).text_rows(0, 500).rows;
        rows.iter().map(|row| row.cells.iter().map(|c| c.text.as_str()).collect::<String>().trim_end().to_owned()).collect()
    })
}

fn types(look: &mut Look, line: &str) {
    for letter in line.chars() {
        look.keys(if letter == ' ' { "space" } else { letter.to_string().leak() });
    }
    look.keys("enter");
}

fn answers(look: &mut Look, address: &str, line: &str) {
    until(look, line, |look| lines(look, address).iter().any(|l| l == line));
}

fn pid(look: &mut Look, address: &str) -> Value {
    let core = look.edit(|this, _, _| this.core.clone());
    core.call("terminal.get", json!({ "terminal": address })).unwrap()["pid"].clone()
}

#[::std::prelude::v1::test]
fn a_new_wsl_gets_a_core_and_a_terminal() {
    let Ok(distro) = std::env::var("APOLLO_ON_WSL") else { return };
    // What Settings lists, and what a person picks there.
    let (code, list, _) = mods::run_blocking("wsl.exe", &["--list".into(), "--quiet".into()], None, Duration::from_secs(60)).unwrap();
    assert!(code == 0 && list.lines().any(|l| l == distro), "{list:?}");
    std::fs::write(settings::path(), json!({ "wsl": distro }).to_string()).unwrap();
    crate::wsl::init(settings::load_connection_choices().unwrap().wsl);
    assert_eq!(crate::wsl::active(), Some(distro.as_str()));

    // The core of Windows is on the PATH there too, and is none for it.
    assert!(crate::wsl::command("sh", None).args(["-c", "command -v apc.exe"]).status().unwrap().success(), "a core of Windows on the PATH");
    assert_eq!(crate::core_bin::find(None), Ok(None));
    let core = crate::core_bin::install().unwrap();
    assert_eq!(core, mods::home().join(".local/bin/apollo-core"));
    assert_eq!(crate::core_bin::find(None), Ok(Some(core.clone())));

    crate::core_bin::use_core(core);
    mods::write_workspace().unwrap();
    let mut look = open("core", mods::app_dir(), Default::default(), |_| Core::connect().unwrap());
    look.wait();
    let core = look.edit(|this, _, _| this.core.clone());
    assert_eq!(crate::apc::check(&core.hello), Ok(()));
    drop(core);
    look.run("space.new", json!({ "name": "inside" }));
    let mut address = String::new();
    until(&mut look, "its shell", |look| {
        address = look.edit(|this, _, _| this.live.keys().next().cloned()).unwrap_or_default();
        lines(look, &address).iter().any(|l| !l.is_empty())
    });
    types(&mut look, "uname -s; echo $((6*7))");
    answers(&mut look, &address, "Linux");
    answers(&mut look, &address, "42");
    look.run("pane.split", json!({ "direction": "right" }));
    until(&mut look, "a second one", |look| look.edit(|this, _, _| this.live.len() == 2));
    look.run("pane.focus", json!({ "terminal": address }));

    let before = pid(&mut look, &address);
    let old = look.edit(|this, _, _| this.core.clone());
    let restart = crate::core_bin::command().args(["server", "restart"]).output().unwrap();
    assert!(restart.status.success(), "{restart:?}");
    until(&mut look, "connected again", |look| look.edit(|this, _, _| !Arc::ptr_eq(&this.core, &old) && !this.core.gone()));
    drop(old);
    look.wait();
    assert_eq!(pid(&mut look, &address), before, "it ran on");
    types(&mut look, "echo $((7*7))");
    answers(&mut look, &address, "49");
    answers(&mut look, &address, "42");

    // Files and folders of both sides.
    let note = format!("{}/é 日本語.txt", mods::home().display());
    crate::wsl::write_text(&note, "from Windows\n", None).unwrap();
    assert_eq!(std::fs::read_to_string(crate::wsl::host_path_if_active(std::path::Path::new(&note)).unwrap()).unwrap(), "from Windows\n");
    let (code, folder, error) = mods::run_blocking("pwd", &[], Some(mods::app_dir().to_str().unwrap().into()), Duration::from_secs(60)).unwrap();
    assert!(code == 0 && folder.starts_with("/mnt/"), "{folder}{error}");

    // For the app itself, which scripts/on-wsl starts next. The welcome was seen.
    std::fs::write(mods::app_dir().join("left.json"), look.edit(|this, _, _| this.world()).to_string()).unwrap();
    std::fs::write(mods::app_dir().join("left.pid"), before.to_string()).unwrap();
    mods::finish_shared();
    look.edit(|this, window, cx| this.drain_documents(window, cx));
}
