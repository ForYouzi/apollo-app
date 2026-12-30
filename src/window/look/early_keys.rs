//! What a person types before its pane is there, on a real apollo-core (`scripts/on-core`).
use super::{on_core::start, *};

/// Keys as fast as they can come: nothing else happens between them.
fn press(look: &mut Look, keys: &[&'static str]) {
    look.cx.update_window(look.window, |_, window, cx| for key in keys { window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx); }).unwrap();
}

/// A program that writes each line it gets into this file.
fn takes(name: &str) -> Value {
    let file = mods::home().join(name);
    std::fs::write(&file, "").unwrap();
    json!(["/bin/sh", "-c", format!("while read -r line; do echo \"$line\" >>'{}'; done", file.display())])
}

fn got(name: &str) -> String { std::fs::read_to_string(mods::home().join(name)).unwrap() }

/// As by a key or a click.
fn person(look: &mut Look, command: &str, args: Value) { look.edit(|this, window, cx| this.run(command, args, window, cx)); }

#[::std::prelude::v1::test]
fn keys_wait_for_their_pane_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    person(&mut look, "space.new", json!({ "name": "work", "argv": takes("one") }));
    press(&mut look, &["a", "b", "enter"]);
    until(&mut look, "the first line of a new space", |_| got("one") == "ab\n");

    // A tab, a paste into it, and by a shortcut back to the first one, all before the tab is there.
    look.cx.update_window(look.window, |_, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("pasted".into()))).unwrap();
    let (paste, first) = if cfg!(target_os = "macos") { ("cmd-v", "cmd-1") } else { ("ctrl-shift-v", "ctrl-1") };
    person(&mut look, "tab.new", json!({ "argv": takes("two") }));
    press(&mut look, &["c", paste, "enter", first, "d", "enter"]);
    assert_eq!(got("one"), "ab\n");
    until(&mut look, "each where it belongs", |_| got("one") == "ab\nd\n" && got("two") == "cpasted\n");

    // A split that does not start, and a tab from which the person goes away: nobody else gets it.
    person(&mut look, "pane.split", json!({ "direction": "right", "argv": ["/no/such/program"] }));
    press(&mut look, &["e", "enter"]);
    look.wait();
    person(&mut look, "tab.new", json!({ "argv": takes("three") }));
    press(&mut look, &["f", "enter"]);
    let other = look.edit(|this, _, _| this.model.active_space().unwrap().tabs[1].id.clone());
    person(&mut look, "tab.select", json!({ "id": other }));
    look.wait();
    press(&mut look, &["g", "enter"]);
    until(&mut look, "typing goes on", |_| got("two") == "cpasted\ng\n");
    assert_eq!((got("one").as_str(), got("three").as_str()), ("ab\nd\n", ""));

    // A script's tab leaves the keys to the person.
    let (view, args) = (look.view.clone(), json!({ "argv": takes("four") }));
    let (reply, _answer) = std::sync::mpsc::channel();
    look.cx.update_window(look.window, |_, window, cx| view.update(cx, |this, cx| this.handle(Request::Control { cmd: json!({ "do": "tab.new", "args": args }), reply }, window, cx))).unwrap();
    press(&mut look, &["h", "enter"]);
    until(&mut look, "the line of the person", |_| got("two") == "cpasted\ng\nh\n");

    // A window that opens: it knows no pane yet.
    look.edit(|this, window, cx| this.drain_documents(window, cx));
    let front = look.edit(|this, _, _| this.model.address_of(&this.model.focused_pane().unwrap()).unwrap());
    drop((look, core));
    let program = ["one", "two", "three", "four"].map(|name| (name, got(name)));
    let mut look = open("core", mods::app_dir(), Default::default(), |_| Core::connect().unwrap());
    press(&mut look, &["i", "enter"]);
    until(&mut look, "the line for the pane in front", |_| program.iter().any(|(name, before)| got(name) == format!("{before}i\n")));
    assert_eq!(look.edit(|this, _, _| this.model.address_of(&this.model.focused_pane().unwrap()).unwrap()), front);
}
