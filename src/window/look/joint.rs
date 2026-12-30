//! One half of the joint test with Apollo TUI (`crates/apollo-app/tests/core_joint.rs` there): this
//! window, drawn into images, on the core that the test started. It does what each line of its input
//! says, and tells what it shows each time that changed, after it was drawn.
//!
//! In: `{"keys": "cmd-d"}`, `{"type": "logs"}`, `{"run": "tab.move", "args": {…}}`, and `{"hold": true}`,
//! which stops the window's clock until `{"hold": false}`: while the test measures, no timer may bring
//! what an event brought late. The end of the input closes the window. Out, after `JOINT `:
//! `{"shows": …}`, and `{"did": …}` for each line.
use super::{on_core::start, *};
use std::io::{BufRead, Write};
use std::sync::mpsc::RecvTimeoutError;

/// The workspaces, tabs, splits and names of the window in the form of the layout, the terminals that
/// it shows, and where the keys go.
fn shown(look: &mut Look) -> Value {
    look.edit(|this, _, _| {
        let mut terminals: Vec<_> = this.terms.values().map(|t| t.address.clone()).collect();
        terminals.sort();
        json!({
            "layout": crate::shared::Shared::of(&this.model, None, 1).layout(),
            "terminals": terminals,
            "focus": this.model.focused_pane(),
        })
    })
}

fn say(line: Value) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "JOINT {line}").unwrap();
    out.flush().unwrap();
}

fn press(look: &mut Look, key: &str) {
    let key = gpui::Keystroke::parse(key.to_owned().leak()).unwrap();
    look.cx.update_window(look.window, |_, window, cx| window.dispatch_keystroke(key, cx)).unwrap();
    look.cx.run_until_parked();
}

fn does(look: &mut Look, order: &Value) -> Value {
    if let Some(keys) = order["keys"].as_str() {
        keys.split(' ').for_each(|key| press(look, key));
    } else if let Some(text) = order["type"].as_str() {
        for letter in text.chars() {
            match letter {
                ' ' => press(look, "space"),
                letter => press(look, &letter.to_string()),
            }
        }
    } else if let Some(name) = order["run"].as_str() {
        let args = if order["args"].is_null() { json!({}) } else { order["args"].clone() };
        return look.edit(|this, window, cx| this.run_as(name, args, true, window, cx));
    }
    json!({})
}

/// Does nothing without `APOLLO_JOINT`, which the test of Apollo TUI sets, with a home and a session
/// of its own.
#[::std::prelude::v1::test]
fn plays_along() {
    if std::env::var_os("APOLLO_JOINT").is_none() { return; }
    // Its calls go out at the same time, as in the app: what they take is measured.
    unsafe { std::env::set_var("GPUI_TEST_THREADS", "1"); }
    let Some((mut look, _)) = start() else { panic!("APOLLO_ON_CORE is not set") };
    let (tell, orders) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tell.send(line).is_err() { return; }
        }
    });
    let (mut last, mut before, mut hold) = (Instant::now(), Value::Null, false);
    loop {
        // The window's clock goes with the real one, so its timers take the time a person waits.
        let now = Instant::now();
        if !hold { look.cx.advance_clock(now - last); }
        last = now;
        look.cx.run_until_parked();
        let shows = shown(&mut look);
        if shows != before {
            look.image();
            say(json!({ "shows": shows }));
            before = shows;
        }
        match orders.recv_timeout(Duration::from_millis(1)) {
            Ok(line) => {
                let order: Value = serde_json::from_str(&line).unwrap();
                if let Some(on) = order["hold"].as_bool() { hold = on; }
                let reply = does(&mut look, &order);
                say(json!({ "did": order, "reply": reply }));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    // As when a person closes it: what it changed is written first.
    look.edit(|this, window, cx| this.drain_documents(window, cx));
}
