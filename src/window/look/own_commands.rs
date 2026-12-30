//! The person's own commands on a real core: over the tab, beside it, in the background.
use super::{on_core::{Machine, start}, *};

fn until(look: &mut Look, what: &str, mut so: impl FnMut(&mut Look) -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !so(look) {
        if Instant::now() > end {
            let seen = look.edit(|this, _, _| (this.live.keys().cloned().collect::<Vec<_>>(), this.overlays.iter().map(|o| (o.id.clone(), o.instance.as_ref().map(|i| i.props.to_string()))).collect::<Vec<_>>()));
            panic!("never: {what}; there is {seen:?}{}", screens());
        }
        look.cx.run_until_parked();
        look.cx.advance_clock(Duration::from_millis(100));
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The terminal over the tab.
fn popup(look: &mut Look) -> Option<String> {
    look.edit(|this, _, _| this.overlays.iter().find(|o| o.id == shell_run::POPUP)?.layout.as_ref()?.terminals()[0].terminal().map(str::to_owned))
}

fn notices(look: &mut Look) -> Vec<(String, String)> {
    look.edit(|this, _, _| this.overlays.iter().filter(|o| o.kind == OverlayKind::Toast).filter_map(|o| {
        let props = &o.instance.as_ref()?.props;
        Some((props["title"].as_str()?.to_owned(), props["body"].as_str()?.to_owned()))
    }).collect())
}

/// Says by which names it knows what is in front.
const SAY: &str = r#"printf '<%s|%s|%s|%s|%s>\n' "$APOLLO_ACTIVE_WORKSPACE_ID" "$APOLLO_ACTIVE_TAB_ID" "$APOLLO_ACTIVE_PANE_ID" "$APOLLO_ACTIVE_TERMINAL_ID" "${APOLLO_ACTIVE_PANE_CWD##*[/\\]}""#;

/// Here on Windows a line is for PowerShell.
const HERE: [&str; 5] = if cfg!(windows) {
    [
        r#"Write-Output "<$env:APOLLO_ACTIVE_WORKSPACE_ID|$env:APOLLO_ACTIVE_TAB_ID|$env:APOLLO_ACTIVE_PANE_ID|$env:APOLLO_ACTIVE_TERMINAL_ID|$(Split-Path -Leaf $env:APOLLO_ACTIVE_PANE_CWD)>""#,
        "cat.exe", "(pwd).Path", "[Console]::Error.WriteLine('the reason')", "Exit code 1",
    ]
} else {
    [SAY, "cat", "pwd", "echo the reason >&2", "Exit code 127"]
};

#[::std::prelude::v1::test]
fn keys_run_a_persons_own_commands_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let folder = if cfg!(windows) { mods::home() } else { std::fs::canonicalize(mods::home()).unwrap() }.join("work");
    std::fs::create_dir_all(&folder).unwrap();
    let read = |address: &str| core.call("terminal.read", json!({ "terminal": address })).unwrap()["text"].as_str().unwrap().replace('\n', "");
    let alive = |address: &str| core.call("terminal.get", json!({ "terminal": address })).is_ok_and(|t| t["state"] == "live");
    look.run("space.new", json!({ "name": "mine", "folder": folder, "argv": sleeper() }));
    until(&mut look, "the space", |look| look.edit(|this, _, _| this.model.focused_pane().is_some()));
    let (space, tab, pane, terminal) = look.edit(|this, _, _| {
        let pane = this.model.focused_pane().unwrap();
        (this.model.active.clone().unwrap(), this.model.active_tab().unwrap().id.clone(), pane.clone(), this.model.address_of(&pane).unwrap())
    });
    let front = format!("<{space}|{tab}|{pane}|{terminal}|work>");
    let key = |line: String, args: Value| {
        let mut args = args;
        args["line"] = line.into();
        json!({ "command": "shell.run", "args": args })
    };
    let [say, cat, pwd, wrong, no_program] = HERE;
    let bound = json!({ "global": {
        "f5": key(format!("{say}; {cat}"), json!({})),
        "f6": key(format!("{say}; sleep 600"), json!({ "place": "right" })),
        "f7": key(format!("{say} > told; {pwd} >> told"), json!({ "place": "background" })),
        "f8": key(format!("echo first; {wrong}; exit 3"), json!({ "place": "background", "name": "Sync notes" })),
        "f10": key(format!("{SAY}; cat"), json!({})),
        "f11": key(format!("{SAY} > told"), json!({ "place": "background" })),
        "f9": "shell.run:no-such-program-here --now",
    } });
    std::fs::write(crate::keys::path(), bound.to_string()).unwrap();
    look.edit(|this, window, cx| this.reload_config(window, cx));

    // Over the tab: it has the keyboard, also Esc, and goes with its program.
    look.keys("f5");
    until(&mut look, "the popup", |look| popup(look).is_some());
    let first = popup(&mut look).unwrap();
    until(&mut look, "what it knows", |_| read(&first).contains(&front));
    assert_eq!(core.call("terminal.get", json!({ "terminal": first })).unwrap()["keep"], false);
    look.keys("f5 h e l l o escape enter");
    // The Esc takes a letter along in the answer of Windows' `cat`, which doesn't show it as `^[`.
    until(&mut look, "typed into it", |_| read(&first).matches("ello").count() == 2);
    assert_eq!(popup(&mut look).as_ref(), Some(&first), "the key opens no second one");
    look.take("shell-popup");
    look.keys("ctrl-d");
    until(&mut look, "it goes with its program", |look| popup(look).is_none() && !alive(&first));
    // Closed by the keys that close what is in front, it ends, and the tab behind stays.
    look.keys("f5");
    until(&mut look, "the second", |look| popup(look).is_some());
    let second = popup(&mut look).unwrap();
    look.edit(|this, window, cx| this.run_key("tab.close", Value::Null, window, cx));
    until(&mut look, "it ends", |look| popup(look).is_none() && !alive(&second));
    assert!(alive(&terminal));
    // Kept, as its bar does it, it is a tab.
    look.keys("f5");
    until(&mut look, "the third", |look| popup(look).is_some());
    let third = popup(&mut look).unwrap();
    until(&mut look, "it is listed", |look| look.edit(|this, _, _| this.live.contains_key(&third)));
    look.run("terminal.keep", json!({ "terminal": third }));
    look.edit(|this, window, cx| this.close_overlay(shell_run::POPUP, window, cx));
    look.wait();
    assert!(alive(&third) && look.edit(|this, _, _| this.model.pane_of(&third).is_some()));
    look.run("tab.select", json!({ "id": tab }));
    assert_eq!(notices(&mut look), []);

    // Beside the focused pane.
    look.keys("f6");
    until(&mut look, "the split", |look| look.edit(|this, _, _| this.model.tab(&tab).unwrap().root.panes().len() == 2));
    let beside = look.edit(|this, _, _| this.model.address_of(&this.model.focused_pane().unwrap()).unwrap());
    until(&mut look, "what the split knows", |_| read(&beside).contains(&front));
    look.edit(|this, window, cx| this.run_key("pane.close", Value::Null, window, cx));
    until(&mut look, "the split goes", |look| look.edit(|this, _, _| this.model.focused_pane().as_ref() == Some(&pane)));

    // In the background: one that works says nothing, one that fails says it once.
    look.keys("f7");
    let told = folder.join("told");
    until(&mut look, "what it wrote", |_| std::fs::read_to_string(&told).is_ok_and(|t| t.lines().count() == 2));
    assert_eq!(std::fs::read_to_string(&told).unwrap().replace("\r\n", "\n"), format!("{front}\n{}\n", folder.display()));
    look.keys("f8");
    until(&mut look, "why it failed", |look| !notices(look).is_empty());
    look.wait();
    let mut said = notices(&mut look);
    said.dedup();
    assert_eq!(said, [("Sync notes failed".to_owned(), "Exit code 3\nthe reason".to_owned())]);
    look.close();
    // One that can't start says so too, and leaves nothing open.
    look.keys("f9");
    until(&mut look, "why it did not start", |look| notices(look).iter().any(|(title, body)| title == "Terminal failed to start" && body.starts_with(no_program) && body.contains("no-such-program-here")));
    assert_eq!(popup(&mut look), None);
    look.close();

    // On another machine, in the space there: the ids are those it has there.
    let machine = Machine::new();
    core.call_timeout("machine.add", json!({ "via": machine.via(), "name": "box" }), Duration::from_secs(30)).unwrap();
    until(&mut look, "the machine", |look| look.edit(|this, _, _| this.documents.get("box").is_some_and(|slot| slot.available)));
    look.run("space.new", json!({ "name": "there", "machine": "box", "folder": folder, "argv": sleeper() }));
    until(&mut look, "the space there", |look| look.edit(|this, _, _| this.model.active_space().is_some_and(|s| s.machine.as_deref() == Some("box")) && this.model.focused_pane().is_some()));
    look.keys("f10");
    until(&mut look, "the popup there", |look| popup(look).is_some());
    let there = popup(&mut look).unwrap();
    assert!(there.starts_with("box/"), "{there}");
    until(&mut look, "what it knows there", |_| read(&there).contains("<w1|w1:t1|w1:p1|t1|work>"));
    std::fs::remove_file(&told).unwrap();
    look.edit(|this, window, cx| this.close_overlay(shell_run::POPUP, window, cx));
    look.keys("f11");
    until(&mut look, "what it wrote there", |_| std::fs::read_to_string(&told).is_ok_and(|t| t.starts_with("<w1|w1:t1|w1:p1|t1|work>\n")));

    // One that is open when the window ends, ends with it.
    look.keys("f10");
    until(&mut look, "the last", |look| popup(look).is_some());
    let last = popup(&mut look).unwrap();
    look.edit(|this, window, cx| this.drain_documents(window, cx));
    until(&mut look, "it ends with the window", |_| !alive(&last));
}

#[::std::prelude::v1::test]
fn a_command_over_the_tab_ends_with_its_window_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let commands = || {
        let all = core.call("terminal.list", json!({})).unwrap()["terminals"].as_array().unwrap().clone();
        all.iter().filter(|t| t["labels"]["apollo.popup"].is_string()).map(|t| t["address"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
    };
    // Of a window that died.
    let mut gone = std::process::Command::new("true").spawn().unwrap();
    gone.wait().unwrap();
    let mut by = look.edit(|this, _, _| this.writer());
    by.pid = gone.id();
    core.call("terminal.run", json!({ "argv": sleeper(), "labels": { "apollo.popup": json!(by).to_string() } })).unwrap();
    until(&mut look, "it ends", |_| commands().is_empty());
    // This window closes before its start is answered.
    look.edit(|this, window, cx| {
        this.run("shell.run", json!({ "line": "sleep 600" }), window, cx);
        assert!(matches!(this.popup, shell_run::Popup::Starting(_)));
        this.drain_documents(window, cx);
    });
    until(&mut look, "it ends too", |_| commands().is_empty());
    let all = core.call("terminal.list", json!({ "all": true })).unwrap();
    assert_eq!(all["terminals"].as_array().unwrap().iter().filter(|t| t["labels"]["apollo.op"].is_string()).count(), 1, "it did start: {all}");
}
