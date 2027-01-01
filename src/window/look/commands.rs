//! Commands about one pane or terminal, on a real apollo-core (`scripts/on-core`).
use super::{on_core::{Machine, start}, *};

fn read(core: &Core, terminal: &str) -> String {
    core.call("terminal.read", json!({ "terminal": terminal, "lines": 10_000 })).unwrap()["text"].as_str().unwrap().to_owned()
}

impl Look {
    fn started(&mut self, name: &str, machine: &str, line: &str) -> String {
        self.run("space.new", json!({ "name": name, "machine": machine, "argv": script(line) }));
        let mut address = None;
        until(self, "its terminal", |look| {
            address = look.edit(|this, _, _| this.model.spaces.iter().find(|s| s.name == name).and_then(|s| model::addresses(&s.tabs[0].root).pop()));
            address.is_some()
        });
        address.unwrap()
    }

    fn shown(&mut self, address: &str) -> String {
        self.edit(|this, _, cx| this.terms.values().find(|t| t.address == address).unwrap().view.read(cx)
            .test_vt(|vt| vt.text_rows(0, 200).rows.iter().map(|r| r.cells.iter().map(|c| c.text.as_str()).collect::<String>() + "\n").collect()))
    }
}

#[::std::prelude::v1::test]
fn a_moved_pane_has_the_same_program_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let machine = Machine::new();
    core.call_timeout("machine.add", json!({ "via": machine.via(), "name": "box" }), Duration::from_secs(30)).unwrap();
    look.wait();
    for on in ["", "box"] {
        let (first, second) = (format!("one{on}"), format!("two{on}"));
        let address = look.started(&first, on, "echo here; while read x; do echo got $x; done");
        look.started(&second, on, "sleep 600");
        let pid = |core: &Core| core.call("terminal.get", json!({ "terminal": address })).unwrap()["pid"].clone();
        let before = pid(&core);
        let to = look.edit(|this, _, _| this.model.spaces.iter().find(|s| s.name == second).unwrap().id.clone());
        let pane = look.edit(|this, _, _| this.model.pane_of(&address)).unwrap();
        look.run("pane.move", json!({ "pane": pane, "to": to }));
        look.wait();
        let (moved, spaces) = look.edit(|this, _, _| (this.model.pane_of(&address).unwrap(), this.model.spaces.iter().map(|s| s.name.clone()).collect::<Vec<_>>()));
        assert!(moved.starts_with(&format!("{to}:p")) && moved != pane, "{moved}");
        assert!(!spaces.contains(&first), "its space had only this pane: {spaces:?}");
        assert_eq!(pid(&core), before, "it runs on");
        core.call("terminal.send", json!({ "terminal": address, "text": "typed" })).unwrap();
        look.wait();
        assert!(look.shown(&address).contains("got typed"));
        // As every other client finds it.
        let layout = core.call("doc.get", json!({ "name": apollo_layout::DOCUMENT, "on": (!on.is_empty()).then_some(on) })).unwrap()["value"].clone();
        let local = |id: &str| crate::mirror::local(id, (!on.is_empty()).then_some(on)).to_owned();
        assert_eq!(layout["moved"][local(&pane)], local(&moved));
        assert_eq!(core.call("terminal.get", json!({ "terminal": address })).unwrap()["labels"]["apollo.pane"], local(&moved));
    }
    let answer = look.edit(|this, window, cx| {
        let of = |on: &str| this.model.spaces.iter().find(|s| s.name == format!("two{on}")).unwrap().tabs[0].root.panes()[0].id.clone();
        let (here, there) = (of(""), of("box"));
        this.run_as("pane.move", json!({ "pane": here, "to": there }), false, window, cx)
    });
    assert!(answer["error"].as_str().is_some_and(|e| e.contains("stays on its machine")), "{answer}");
}

/// Also one that is only about to start, which is asked for right before the tab goes.
#[::std::prelude::v1::test]
fn a_merged_tab_and_a_stepped_pane_have_the_same_programs_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let machine = Machine::new();
    core.call_timeout("machine.add", json!({ "via": machine.via(), "name": "box" }), Duration::from_secs(30)).unwrap();
    look.wait();
    for on in ["", "box"] {
        let (first, second) = (format!("one{on}"), format!("two{on}"));
        let address = look.started(&first, on, "while read x; do echo got $x; done");
        let other = look.started(&second, on, "sleep 600");
        let pids = |core: &Core| [&address, &other].map(|t| core.call("terminal.get", json!({ "terminal": t })).unwrap()["pid"].clone());
        let before = pids(&core);
        let (tab, pane, to) = look.edit(|this, _, _| (this.model.tab_of(&this.model.pane_of(&address).unwrap()).unwrap().id.clone(), this.model.pane_of(&address).unwrap(), this.model.tab_of(&this.model.pane_of(&other).unwrap()).unwrap().id.clone()));
        look.edit(|this, window, cx| {
            this.run("pane.split", json!({ "pane": pane, "direction": "down", "argv": script("echo late; sleep 600") }), window, cx);
            let made = this.run_as("tab.merge", json!({ "id": tab, "to": to, "place": "left" }), false, window, cx);
            assert_eq!(made["tab"], json!(to), "{made}");
        });
        until(&mut look, "all three in one tab", |look| look.edit(|this, _, _| this.model.tab(&to).is_some_and(|tab| model::addresses(&tab.root).len() == 3)));
        look.wait();
        let (moved, late) = look.edit(|this, _, _| {
            assert!(!this.model.spaces.iter().any(|s| s.name == first), "its space had only this tab");
            let late = model::addresses(&this.model.tab(&to).unwrap().root).into_iter().find(|t| *t != address && *t != other).unwrap();
            (this.model.pane_of(&address).unwrap(), late)
        });
        until(&mut look, "the one that came late", |_| read(&core, &late).contains("late"));
        look.run("pane.move", json!({ "pane": moved, "to": "down" }));
        look.run("pane.move", json!({ "pane": moved, "to": "right" }));
        look.wait();
        assert_eq!(pids(&core), before, "they run on");
        core.call("terminal.send", json!({ "terminal": address, "text": "typed" })).unwrap();
        look.wait();
        assert!(look.shown(&address).contains("got typed"));
        // As every other client finds it: each in the pane that its label names.
        let of = (!on.is_empty()).then_some(on);
        let layout = core.call("doc.get", json!({ "name": apollo_layout::DOCUMENT, "on": of })).unwrap()["value"].clone();
        let local = |id: &str| crate::mirror::local(id, of).to_owned();
        assert_eq!(layout["moved"][local(&pane)], local(&moved));
        for terminal in [&address, &other, &late] {
            let pane = look.edit(|this, _, _| this.model.pane_of(terminal)).unwrap();
            assert_eq!(core.call("terminal.get", json!({ "terminal": terminal })).unwrap()["labels"]["apollo.pane"], local(&pane));
        }
    }
    let answer = look.edit(|this, window, cx| {
        let of = |on: &str| this.model.spaces.iter().find(|s| s.name == format!("two{on}")).unwrap().tabs[0].id.clone();
        let (here, there) = (of(""), of("box"));
        this.run_as("tab.merge", json!({ "id": here, "to": there }), false, window, cx)
    });
    assert!(answer["error"].as_str().is_some_and(|e| e.contains("Tabs of two machines cannot share a tab yet.")), "{answer}");
}

#[::std::prelude::v1::test]
fn a_terminal_is_emptied_and_its_history_opens_on_its_machine_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let machine = Machine::new();
    core.call_timeout("machine.add", json!({ "via": machine.via(), "name": "box" }), Duration::from_secs(30)).unwrap();
    look.wait();
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    for (on, home) in [("", home.clone()), ("box", home.join("box"))] {
        let name = if cfg!(windows) { "cygpath -w" } else { "echo" };
        let editor = script_program(&home.join("my editor"), &format!("{name} \"$1\" >'{0}/file'; cp \"$1\" '{0}/got'; echo editing; read x\n", home.display()));
        // There the shell of that machine says it, and on Windows here this window has it.
        if cfg!(windows) {
            std::fs::write(home.join(".profile"), "export VISUAL='sh \"$HOME/my editor.sh\"'\n").unwrap();
            // SAFETY: this process runs this test only, and nothing reads it now.
            unsafe { std::env::set_var("VISUAL", format!("\"{}\"", editor.display())) };
        } else {
            std::fs::write(home.join(".profile"), "export VISUAL='\"$HOME/my editor\"'\n").unwrap();
        }
        let address = look.started(&format!("log{on}"), on, "i=0; while [ $i -lt 3000 ]; do echo line $i; i=$((i+1)); done; printf 'half a line'; read x; echo got $x; sleep 600");
        until(&mut look, "all lines", |_| read(&core, &address).contains("half a line"));
        look.run("terminal.history", json!({ "terminal": address }));
        until(&mut look, "the editor", |_| std::fs::read_to_string(home.join("got")).is_ok_and(|got| got.contains("half a line")));
        let got = std::fs::read_to_string(home.join("got")).unwrap();
        assert!(got.starts_with("line 0\n") && got.contains("line 2999\nhalf a line"), "{} bytes", got.len());
        // In a tab beside it, on that machine. With the editor the tab goes, and the file.
        let file = PathBuf::from(std::fs::read_to_string(home.join("file")).unwrap().trim());
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);
        look.wait();
        let (tab, tabs) = look.edit(|this, _, _| {
            let space = this.model.active_space().unwrap();
            (model::addresses(&this.model.active_tab().unwrap().root), space.tabs.len())
        });
        assert_eq!((tab.len(), tabs, tab[0].starts_with("box/")), (1, 2, on == "box"));
        core.call("terminal.send", json!({ "terminal": tab[0], "text": "done" })).unwrap();
        until(&mut look, "the tab goes", |look| look.edit(|this, _, _| this.model.active_space().unwrap().tabs.len() == 1));
        // Here on Windows it stays for an editor with a window of its own.
        assert_eq!(file.exists(), cfg!(windows) && on.is_empty());

        assert!(look.shown(&address).contains("line 2"));
        look.run("terminal.clear", json!({ "terminal": address }));
        until(&mut look, "it is empty", |look| !look.shown(&address).contains("line 2"));
        assert_eq!(look.shown(&address).trim(), "half a line");
        assert_eq!(read(&core, &address).trim(), "half a line");
        core.call("terminal.send", json!({ "terminal": address, "text": "typed" })).unwrap();
        look.wait();
        assert!(look.shown(&address).contains("got typed"));
    }
    // A program that draws its own screen has nothing that could go.
    let address = look.started("full", "", "printf '\\033[?1049hall of it'; sleep 600");
    look.run("terminal.clear", json!({ "terminal": address }));
    look.wait();
    assert!(look.shown(&address).contains("all of it"));
}

/// What core gives the program, and where the split is.
#[::std::prelude::v1::test]
fn a_split_starts_with_variables_and_leaves_the_keyboard_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let first = look.started("work", "", "sleep 600");
    let pane = look.edit(|this, _, _| this.model.focused_pane()).unwrap();
    look.run("pane.split", json!({ "direction": "right", "ratio": 0.7, "focus": false, "env": { "PORT": "3000", "WITH SPACE": "a b" }, "argv": script("echo port $PORT; sleep 600") }));
    look.wait();
    let other = look.edit(|this, _, _| {
        assert_eq!(this.model.focused_pane(), Some(pane.clone()));
        this.model.all_addresses().into_iter().find(|a| *a != first).unwrap()
    });
    assert!(read(&core, &other).contains("port 3000"));
    let layout = core.call("doc.get", json!({ "name": apollo_layout::DOCUMENT })).unwrap();
    assert_eq!(layout["value"]["workspaces"][0]["tabs"][0]["layout"]["ratio"], 0.7);
}
