//! Spaces and tabs over two machines, on two real cores (`scripts/on-core`).
use super::{on_core::{Machine, start}, *};
use std::io::BufRead;

fn pid(core: &Core, terminal: &str) -> Value { core.call("terminal.get", json!({ "terminal": terminal })).unwrap()["pid"].clone() }

fn is_live(core: &Core, terminal: &str) -> bool { core.call("terminal.get", json!({ "terminal": terminal })).is_ok_and(|record| record["state"] == "live") }

impl Look {
    fn until_seen(&mut self, what: &str, mut ready: impl FnMut(&mut AppWindow) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !self.edit(|this, _, _| ready(this)) {
            assert!(Instant::now() < end, "never came: {what}: {}{}", self.edit(|this, _, _| seen(this)), screens());
            self.wait();
        }
    }

    fn script_on(&mut self, name: &str, machine: &str, line: &str) -> String {
        self.run("space.new", json!({ "name": name, "machine": machine, "argv": script(line) }));
        self.until_seen("its terminal", |this| this.model.spaces.iter().any(|s| s.name == name && s.machine.as_deref().unwrap_or("") == machine && !s.tabs.is_empty()));
        self.edit(|this, _, _| this.model.spaces.iter().find(|s| s.name == name).and_then(|s| model::addresses(&s.tabs[0].root).pop()).unwrap())
    }
}

/// What a person sees: each space with its tabs, and in each the panes with their programs.
fn seen(this: &AppWindow) -> Value {
    let pane = |pane: &Node| json!({ "pane": pane.id, "terminal": pane.terminal(), "home": this.at_home(&pane.id) });
    json!(this.model.whole_spaces().into_iter().map(|space| json!({
        "name": this.model.space_name(space, &home()), "group": space.group,
        "parts": this.model.parts(&space.id).iter().map(|part| json!({ "id": part.id, "machine": part.machine })).collect::<Vec<_>>(),
        "tabs": this.model.tabs_of(&space.id).iter().map(|tab| json!({ "id": tab.id, "title": this.tab_title(tab), "panes": tab.root.panes().into_iter().map(pane).collect::<Vec<_>>() })).collect::<Vec<_>>(),
    })).collect::<Vec<_>>())
}

#[::std::prelude::v1::test]
fn a_space_and_a_tab_have_programs_of_two_machines_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let machine = Machine::new();
    core.call_timeout("machine.add", json!({ "via": machine.via(), "name": "box" }), Duration::from_secs(30)).unwrap();
    look.wait();
    let here = look.script_on("Shop", "", "while read x; do echo got $x; done");
    let there = look.script_on("shop-api", "box", "while read x; do echo got $x; done");
    let pids = |core: &Core| [pid(core, &here), pid(core, &there)];
    let before = pids(&core);

    // One space, with its name on both machines.
    let (one, other) = look.edit(|this, _, _| (this.model.spaces[0].id.clone(), this.model.spaces[1].id.clone()));
    look.run("space.join", json!({ "id": one, "with": other }));
    look.until_seen("one space on both machines", |this| ["", "box"].iter().all(|machine| this.documents[*machine].shared.is_saved()) && this.model.whole_spaces().len() == 1);
    let names = |core: &Core| [None, Some("box")].map(|on| core.call("doc.get", json!({ "name": apollo_layout::DOCUMENT, "on": on })).unwrap()["value"]["workspaces"][0]["group"]["name"].clone());
    assert_eq!(names(&core), [json!("Shop"), json!("Shop")]);
    assert_eq!(look.edit(|this, _, _| (this.model.whole_spaces().len(), this.model.tabs_of(&one).len())), (1, 2));

    // A tab of it starts there, in its part.
    look.run("tab.new", json!({ "space": one, "machine": "box", "argv": script("echo late; sleep 600") }));
    look.until_seen("the new tab", |this| this.model.tabs_of(&one).len() == 3);
    let late = look.edit(|this, _, _| this.model.all_addresses().into_iter().find(|t| *t != here && *t != there).unwrap());
    assert!(late.starts_with("box/"), "{late}");
    let label = core.call("terminal.get", json!({ "terminal": late })).unwrap()["labels"]["apollo.group"].clone();
    assert_eq!(look.edit(|this, _, _| json!(this.model.space(&one).unwrap().group)), label);

    // Both in one tab: each runs on where it is, and hears what is typed.
    let (pane, to) = look.edit(|this, _, _| (this.model.pane_of(&there).unwrap(), this.model.pane_of(&here).unwrap()));
    look.run("pane.move", json!({ "pane": pane, "to": to, "place": "down" }));
    look.wait();
    let tab = look.edit(|this, _, _| this.model.tab_of(&to).map(|tab| model::addresses(&tab.root)));
    assert_eq!((tab, pids(&core)), (Some(vec![here.clone(), there.clone()]), before.clone()));
    for terminal in [&here, &there] { core.call("terminal.send", json!({ "terminal": terminal, "text": "typed" })).unwrap(); }
    look.wait();
    for terminal in [&here, &there] {
        let shown = look.edit(|this, _, cx| this.terms.values().find(|t| t.address == **terminal).unwrap().view.read(cx).test_vt(|vt| vt.text_rows(0, 20).rows.iter().flat_map(|r| r.cells.iter().map(|c| c.text.to_string())).collect::<String>()));
        assert!(shown.contains("got typed"), "{terminal}: {shown}");
    }
    // A split beside the one of box starts there.
    let pane = look.edit(|this, _, _| this.model.pane_of(&there)).unwrap();
    look.run("pane.split", json!({ "pane": pane, "direction": "right", "argv": script("sleep 600") }));
    look.until_seen("the split", |this| this.model.tab_of(&to).is_some_and(|tab| model::addresses(&tab.root).len() == 3));
    let beside = look.edit(|this, _, _| model::addresses(&this.model.tab_of(&to).unwrap().root).into_iter().find(|t| *t != here && *t != there).unwrap());
    assert!(beside.starts_with("box/"), "{beside}");

    // Only what runs on this computer closes. What runs there stays in the tab, and the repair of both finds nothing to do.
    look.run("space.close", json!({ "id": one, "confirmed": true }));
    look.until_seen("its end", |this| this.model.pane_of(&here).is_none());
    look.wait();
    assert!(!is_live(&core, &here) && is_live(&core, &there) && is_live(&core, &beside) && is_live(&core, &late));
    assert_eq!(pid(&core, &there), before[1]);
    look.edit(|this, _, _| assert_eq!(this.model.tab_of(&this.model.pane_of(&there).unwrap()).map(|tab| model::addresses(&tab.root).len()), Some(2)));
    // And back in a tab of its own, on its machine.
    let pane = look.edit(|this, _, _| this.model.pane_of(&there)).unwrap();
    look.run("pane.move", json!({ "pane": pane, "to": "tab" }));
    look.wait();
    let home = look.edit(|this, _, _| this.model.pane_of(&there)).unwrap();
    assert!(home.starts_with("box/"), "{home}");
    assert_eq!(pid(&core, &there), before[1]);
}

/// For a script that plays a person on cores of its own: with `APOLLO_ACCEPT`, each line on stdin is a command,
/// `{"do": "tab.new", "args": {}, "person": true}`, run as menus and keys run it. Each gets one line back: the answer, the open
/// question, and what a person sees then. `wait` only looks. Without the variable it is a test that does nothing.
#[::std::prelude::v1::test]
fn what_a_script_asks_for_on_a_real_core() {
    if std::env::var_os("APOLLO_ACCEPT").is_none() { return; }
    let Some((mut look, _core)) = start() else { return };
    for line in std::io::stdin().lock().lines() {
        let asked: Value = match serde_json::from_str(&line.unwrap()) { Ok(asked) => asked, Err(e) => { println!("{}", json!({ "error": e.to_string() })); continue; } };
        let (name, person) = (asked["do"].as_str().unwrap_or_default().to_owned(), asked["person"] == true);
        let args = if asked["args"].is_object() { asked["args"].clone() } else { json!({}) };
        let answer = if name == "wait" { Value::Null } else { look.edit(|this, window, cx| this.run_as(&name, args, person, window, cx)) };
        look.wait();
        let told = look.edit(|this, window, cx| {
            let asks = this.overlays.iter().find_map(|o| { let inst = o.instance.as_ref()?; (["confirm", "prompt", "picker"].contains(&inst.name.as_str())).then(|| (o.id.clone(), inst.name.clone(), inst.props.clone())) });
            if let Some((id, ..)) = &asks { this.close_overlay(id, window, cx); }
            this.publish(cx);
            json!({ "answer": answer, "asks": asks.map(|(_, by, props)| json!({ "by": by, "props": props })), "spaces": seen(this), "agents": mods::published("agents"),
                "machines": mods::published_machines(), "group": mods::shared("sidebar.group") })
        });
        println!("{told}");
    }
}
