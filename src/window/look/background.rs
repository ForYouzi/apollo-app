//! Agents without a tab on a real apollo-core (`scripts/on-core`): they run on whatever ends, and are
//! where a person finds them.
use super::{restore::{Before, SHELL, in_its_conversation, next_window, restarted, same, set_up, shown}, *};
use crate::resume::crash;

fn detached(look: &mut Look) -> Vec<String> {
    look.edit(|this, _, _| this.documents[""].shared.layout().detached.iter().map(|d| d.terminal.clone()).collect())
}

#[::std::prelude::v1::test]
fn agents_in_the_background_outlive_everything_on_a_real_core() {
    let Some(Before { mut look, core, shown: before }) = set_up() else { return };
    let agent = before["agents"][0][0].as_str().unwrap().to_owned();
    let get = |t: &str| Core::connect().unwrap().call("terminal.get", json!({ "terminal": t })).unwrap();
    let place = |look: &mut Look, t: &str| look.edit(|this, _, _| this.model.pane_of(t).map(|p| (this.model.space_of(&p).unwrap().name.clone(), this.model.tab_of(&p).unwrap().id.clone(), p)));
    let (_, tab, pane) = place(&mut look, &agent).unwrap();
    look.run("tab.rename", json!({ "id": tab, "name": "cart" }));
    look.run("pane.split", json!({ "pane": pane, "direction": "right", "argv": SHELL }));
    look.wait();
    let shell = look.edit(|this, _, _| model::addresses(&this.model.tab(&tab).unwrap().root)[1].clone());

    // The tab goes. The agent runs on, with the one that it started, and the shell ends.
    look.run("tab.close", json!({ "id": tab, "keep_agents": true }));
    until(&mut look, "the shell ended", |_| get(&shell)["state"] == "finished");
    look.wait();
    assert_eq!((detached(&mut look), place(&mut look, &agent)), (vec![agent.clone()], None));
    let record = get(&agent);
    assert_eq!((&record["state"], &record["keep"], &record["labels"]["apollo.detached"]), (&json!("live"), &json!(true), &json!("1")), "{record}");
    let layout = core.call("doc.get", json!({ "name": apollo_layout::DOCUMENT })).unwrap();
    assert_eq!(layout["value"]["closing"], json!({}), "nobody has to look after the shell any more");
    // Both are listed under their names. A click shows it over the tab, with a field to write to it.
    let after = shown(&mut look);
    let mut agents = [&after, &before].map(|s| s["agents"].as_array().unwrap().clone());
    for list in &mut agents { list.sort_by_key(Value::to_string); }
    assert_eq!(agents[0], agents[1]);
    look.take("background");
    look.run("agent.focus", json!({ "terminal": agent }));
    look.wait();
    // As large as the view, though its pane had another size.
    let sizes = look.edit(|this, _, cx| this.peek_term().unwrap().view.read(cx).test_sizes());
    assert_eq!(sizes.0, sizes.1, "the program's size, and the view's");
    look.keys("h e l l o enter");
    until(&mut look, "it got the message", |_| core.call("terminal.read", json!({ "terminal": agent })).unwrap()["text"].as_str().unwrap().contains("hello"));
    look.take("background-peek");
    look.run("overlay.close", json!({}));

    // Core starts anew, then dies with everything it runs: the agent is back in its conversation,
    // still without a tab.
    assert!(std::process::Command::new("apc").args(["server", "restart"]).output().unwrap().status.success());
    restarted(&mut look);
    same(&shown(&mut look), &after, true, "core restarted");
    crash(&Core::connect().unwrap());
    restarted(&mut look);
    in_its_conversation();
    look.wait();
    same(&shown(&mut look), &after, false, "after a crash");
    assert_eq!(detached(&mut look), [agent.clone()]);

    // Back in its space with the name its tab had, and away again.
    look.run("terminal.keep", json!({ "terminal": agent }));
    look.wait();
    let (space, tab, _) = place(&mut look, &agent).unwrap();
    assert_eq!((space.as_str(), look.edit(|this, _, _| this.model.tab(&tab).unwrap().name.clone())), ("storefront", "cart".to_owned()));
    assert!(get(&agent)["labels"]["apollo.detached"].is_null());
    look.run("agent.background", json!({ "terminal": agent }));
    look.wait();

    // The window closes. The next one has it where it was.
    let last = shown(&mut look);
    look.edit(|this, window, cx| this.drain_documents(window, cx));
    drop(look);
    same(&next_window(), &last, true, "a new window");
    assert_eq!(get(&agent)["labels"]["apollo.detached"], "1");
}

/// It ends when a person says so, and nothing of it is left in the layout.
#[::std::prelude::v1::test]
fn an_agent_in_the_background_ends_on_a_real_core() {
    let Some((mut look, core)) = on_core::start() else { return };
    look.run("space.new", json!({ "name": "storefront", "argv": stand_in("claude-code") }));
    let agents = |look: &mut Look| look.edit(|_, _, _| mods::published("agents").as_array().unwrap().iter().map(|a| (a["address"].as_str().unwrap().to_owned(), a["background"] == true, a["status"].clone())).collect::<Vec<_>>());
    until(&mut look, "the agent", |look| agents(look).len() == 1);
    let address = agents(&mut look)[0].0.clone();
    look.run("agent.background", json!({ "terminal": address }));
    // One that a script started, without a word to the window.
    let other = core.call("terminal.run", json!({ "argv": stand_in("codex") })).unwrap()["address"].as_str().unwrap().to_owned();
    until(&mut look, "both are in the background", |look| agents(look).len() == 2);
    assert!(agents(&mut look).iter().all(|(_, background, _)| *background));
    assert!(look.edit(|this, _, _| this.model.spaces.is_empty()), "the last pane took its space along");
    for address in [&address, &other] {
        look.run("terminal.kill", json!({ "terminal": address }));
        until(&mut look, "it ended", |look| !agents(look).iter().any(|(a, ..)| a == address));
    }
    look.wait();
    let layout = core.call("doc.get", json!({ "name": apollo_layout::DOCUMENT })).unwrap()["value"].clone();
    assert_eq!((&layout["detached"], &layout["closing"]), (&json!([]), &json!({})), "{layout}");
}
