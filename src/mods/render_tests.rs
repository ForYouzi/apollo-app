//! Shipped JS descriptions and native rendering regressions.
use super::*;
use gpui::TestAppContext;
use apollo_shell::{ShellRuntime, plugin::DescriptionSession, policy::Policy};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};


#[gpui::test]
fn mod_text_selection_stays_in_its_shell_root(cx: &mut TestAppContext) {
    use gpui::*;
    use gpui_base::{SelectableText, TextSelection, TextView, TextViewState};
    use apollo_shell::ShellRoot;

    struct Column {
        texts: Vec<Entity<TextViewState>>,
        label: &'static str,
    }
    impl Render for Column {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().flex().flex_col().size_full().gap(px(20.))
                .children(self.texts.iter().map(|text| TextView::new(text).scrollable(false).selectable(true)))
                .child(SelectableText::new("plain", format!("{} plain text", self.label)).document_order(u64::MAX))
        }
    }
    struct Columns {
        roots: Vec<Entity<ShellRoot>>,
    }
    impl Render for Columns {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().flex().size_full().children(self.roots.iter().map(|root| {
                div().w(px(240.)).h_full().child(root.clone())
            }))
        }
    }
    cx.update(apollo_shell::init);
    let mut texts = Vec::new();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let roots = ["LEFT", "CENTER", "RIGHT"].into_iter().map(|label| {
            let blocks = ["first", "middle", "second"].into_iter().map(|block| {
                cx.new(|cx| TextViewState::markdown(&format!("{label} {block} block"), cx))
            }).collect::<Vec<_>>();
            texts.push(blocks.clone());
            let content = cx.new(|_| Column { texts: blocks, label }).into();
            cx.new(|cx| ShellRoot::new(content, window, cx))
        }).collect();
        Columns { roots }
    });
    cx.run_until_parked();
    let bounds = |column: usize, block: usize, cx: &mut VisualTestContext| {
        texts[column][block].read_with(cx, |text, _| text.bounds())
    };
    let start = bounds(1, 0, cx).origin + point(px(1.), px(10.));
    let inside = bounds(1, 2, cx);
    let neighbor = bounds(2, 2, cx);
    for end in [
        point(inside.right() - px(1.), inside.top() + px(10.)),
        point(neighbor.right() - px(1.), neighbor.top() + px(10.)),
        point(px(900.), px(400.)),
        point(px(-20.), px(400.)),
    ] {
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        let copied = cx.update(|window, cx| TextSelection::selected_text(window, cx));
        assert!(copied.contains("CENTER first block"), "{copied:?}");
        assert!(copied.contains("CENTER middle block"), "end {end:?}: {copied:?}");
        assert!(copied.contains("CENTER second block"), "end {end:?}: {copied:?}");
        assert!(!copied.contains("LEFT") && !copied.contains("RIGHT"), "{copied:?}");
        if end.y == px(400.) {
            assert!(copied.contains("CENTER plain text"), "{copied:?}");
        }
        cx.simulate_mouse_move(neighbor.center(), None, Modifiers::default());
        assert_eq!(cx.update(|window, cx| TextSelection::selected_text(window, cx)), copied);
    }
}

#[gpui::test]
fn mod_clipboard_shortcuts_follow_focus_and_reload(cx: &mut TestAppContext) {
    use gpui::*;
    use gpui_base::{TextView, TextViewState, input::{Input, InputState}};
    use apollo_shell::ShellRoot;

    struct Content {
        input: Entity<InputState>,
        text: Entity<TextViewState>,
        plain: FocusHandle,
    }
    impl Render for Content {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().flex().flex_col().size_full()
                .child(Input::new(&self.input))
                .child(TextView::new(&self.text).scrollable(false).selectable(true))
                .child(div().track_focus(&self.plain).child("plain"))
        }
    }
    struct Root(Entity<ShellRoot>);
    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().key_context("Apollo layout=main").size_full()
                .on_action(|action: &apollo_shell::action::ShellAction, _, app| {
                    assert_eq!(action.id(), "app.help");
                    app.write_to_clipboard(ClipboardItem::new_string("override".into()));
                })
                .child(div().key_context("Mod mod=test").size_full().child(self.0.clone()))
        }
    }
    let install = |keys: &str, app: &mut App| crate::keys::install(crate::keys::parse(keys, app).unwrap(), app);
    cx.update(apollo_shell::init);
    cx.update(|app| install(crate::keys::DEFAULTS, app));
    let text = cx.new(|cx| TextViewState::markdown("selected", cx));
    let plain = cx.update(|app| app.focus_handle());
    let mut field = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx));
        field = Some(input.clone());
        let content = cx.new(|_| Content { input, text: text.clone(), plain: plain.clone() });
        Root(cx.new(|cx| ShellRoot::new(content.into(), window, cx)))
    });
    cx.run_until_parked();
    let input = field.unwrap();
    let (copy, paste, select) = if cfg!(target_os = "macos") { ("cmd-c", "cmd-v", "cmd-a") } else { ("ctrl-c", "ctrl-v", "ctrl-a") };
    let check_copy = |key: &str, expected: &str, cx: &mut VisualTestContext| {
        cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("unchanged".into())));
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        let actual = cx.update(|_, app| app.read_from_clipboard().unwrap().text().unwrap());
        assert_eq!(actual, expected, "{key}");
    };
    let shipped = if cfg!(target_os = "macos") {
        vec![(copy, paste)]
    } else {
        vec![(copy, paste), ("ctrl-shift-c", "ctrl-shift-v"), ("ctrl-insert", "shift-insert")]
    };
    let custom = r#"{
        "terminal":{"alt-c":"terminal.copy","alt-v":"terminal.paste","f8":"terminal.copy","f9":"terminal.copy"},
        "global":{"f6":"terminal.copy","f7":{"command":"terminal.paste"}},
        "layout:main":{"f2":"terminal.copy","f3":"terminal.paste"},
        "mod:test":{"f4":{"command":"terminal.copy"},"f5":"terminal.paste","f8":"terminal","f9":"app.help"}
    }"#;
    for (reload, aliases) in [(None, shipped), (Some(custom), vec![("alt-c", "alt-v"), ("f2", "f3"), ("f4", "f5"), ("f6", "f7")])] {
        if let Some(keys) = reload {
            cx.update(|_, app| install(keys, app));
        }
        for (c, v) in aliases {
            cx.update(|window, app| input.update(app, |input, cx| {
                input.set_value("field", window, cx);
                input.focus(window, cx);
                input.select_all(window, cx);
            }));
            cx.run_until_parked();
            check_copy(c, "field", cx);
            cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("pasted".into())));
            cx.simulate_keystrokes(v);
            cx.run_until_parked();
            input.read_with(cx, |input, _| assert_eq!(input.value().as_str(), "pasted", "{v}"));
            check_copy(c, "unchanged", cx);

            cx.update(|window, app| text.read(app).focus_handle().clone().focus(window, app));
            cx.run_until_parked();
            cx.simulate_keystrokes(select);
            check_copy(c, "selected", cx);
            cx.update(|window, app| plain.focus(window, app));
            cx.run_until_parked();
            check_copy(c, "selected", cx);
            check_copy(copy, "selected", cx);
        }
    }
    check_copy("f8", "unchanged", cx);
    check_copy("f9", "override", cx);
}

struct Staged(PathBuf);
impl Staged {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = crate::test_tmp().join(format!(
            "apollo-render-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        let staged = Self(path);
        for (folder, files) in [("mods", DEFAULT_MODS), ("frame", FRAME_MODS)] {
            for (name, bytes) in files {
                let path = staged.0.join(folder).join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, bytes).unwrap();
            }
        }
        staged
    }
    fn entries(&self) -> Vec<String> {
        let mut entries = Vec::new();
        for folder in ["mods", "frame"] {
            for entry in std::fs::read_dir(self.0.join(folder)).unwrap() {
                let entry = entry.unwrap();
                assert!(entry.path().join("main.js").is_file(), "missing main.js: {:?}", entry.path());
                entries.push(format!("{folder}/{}", entry.file_name().to_str().unwrap()));
            }
        }
        entries.sort();
        entries
    }
    fn wrapper(&self, entry: &str, setup: &str) -> PathBuf {
        let dir = self.0.clone();
        std::fs::write(dir.join("main.js"), format!(
            "import Real from './{entry}/main.js'; import * as apollo from 'apollo'; export default class Scenario extends Real {{ init(props, cx) {{ super.init(props, cx); {setup} }} }}"
        )).unwrap();
        dir
    }
}
impl Drop for Staged {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[derive(Default)]
struct Calls {
    unexpected: Vec<String>,
    effects: Vec<(String, Vec<Value>)>,
    shared: BTreeMap<String, Value>,
}

fn updates(app: &str, core: &str) -> Value {
    let latest = (app == "latest").then_some("0.1.1");
    json!({
        "app": {
            "version": "0.1.0", "latest": latest, "available": latest,
            "url": if latest.is_some() { "https://github.com/apollo-dev-tools/apollo-app/releases/tag/v0.1.1" } else { "https://github.com/apollo-dev-tools/apollo-app/releases" },
            "updates": false, "ready": null, "downloading": false, "error": null,
        },
        "core": {"version":"0.1.5", "ready":(core == "ready").then_some("0.1.6"), "managed":(core == "managed").then_some("homebrew"), "error":(core == "error").then_some("offline"), "updating":core == "updating"},
        "mode": "auto", "off_because": null, "check_failed": false,
        "checked":1700000000, "checks":app != "source", "checking":false
    })
}

fn fixture(populated: bool, props: Value, update: Value) -> BTreeMap<String, Value> {
    let program =
        json!({"key":"pi", "name":"Pi", "icon":null, "tint":true, "tile":"#334455", "color":"#aabbcc", "shell":false, "agent":true});
    let mut values = BTreeMap::from([
        ("props".into(), props),
        ("checking".into(), json!(false)),
        ("machines".into(), json!([{ "name": null, "layout": "ready" }])),
        ("machineRecords".into(), Value::Null),
        ("spaces".into(), json!([])), ("agents".into(), json!([])), ("terminals".into(), json!([])), ("terminalRows".into(), Value::Null), ("panes".into(), json!([])), ("focused".into(), Value::Null),
        ("layout".into(), serde_json::from_str(include_str!("../../defaults/layouts/main.json")).unwrap()),
        ("layoutOptions".into(), json!({})),
        ("layouts".into(), json!(crate::window::shipped_layouts())),
        ("theme".into(), serde_json::to_value(&*crate::settings::theme()).unwrap()),
        ("settings".into(), serde_json::to_value(crate::settings::Settings::default()).unwrap()),
        ("themes".into(), json!([{"name":"graphite", "colors": &*crate::settings::theme()}])),  ("fonts".into(), json!(["Monospace", "Sans"])),
        ("updates".into(), update),
        ("window".into(), json!({"platform":"linux","titlebar":"none","buttons":true,"maximized":false,"fullscreen":false,"active":true,"visible":true})),
        ("placement".into(), Value::Null),
        ("home".into(), json!("/fixture")), ("appHome".into(), json!("/fixture/app")),
        ("keys".into(), Value::Array(serde_json::from_str::<BTreeMap<String, BTreeMap<String, String>>>(include_str!("../../defaults/keys.json")).unwrap().into_iter().flat_map(|(section, bindings)| bindings.into_iter().map(move |(keys, action)| json!({"section":section,"keys":keys,"action":action}))).collect())),
        ("commands".into(), Value::Array(crate::commands::COMMANDS.iter().map(|c| json!({"name":c.name,"about":c.about,"args":c.args.iter().map(|a| json!({"name":a.name,"required":a.required})).collect::<Vec<_>>()})).collect())),
    ]);
    if populated {
        values.insert("spaces".into(), json!([
            {"id":"s1","index":1,"name":"Local","folder":"/fixture/project","machine":null,"branch":"main","active":true,"status":"working","tabs":[{"id":"tab1","index":1,"name":"Build","active":true,"status":"working","panes":1,"zoomed":false,"settled":false,"settled_at":null,"changed_at":1700000000000i64,"working_since":1700000000000i64}]},
            {"id":"s2","index":2,"name":"Remote","folder":"/remote/project","machine":"remote","branch":null,"active":false,"status":"done","tabs":[{"id":"tab2","index":1,"name":"Done","active":true,"status":"done","panes":1,"zoomed":false,"settled":false,"settled_at":null,"changed_at":null,"working_since":null}]}
        ]));
        values.insert("panes".into(), json!([{"pane":"p1","terminal":"t1","tab":"tab1","title":"Build","cwd":"/fixture/project","branch":"main","status":"working","app":"pi","program":program,"focused":true,"zoomed":false}, {"pane":"p2","terminal":"t2","tab":"tab2","title":"Remote task","cwd":"/remote/project","branch":null,"status":"done","app":"pi","program":program,"focused":false,"zoomed":false}]));
        values.insert("terminals".into(), json!([{"address":"t1","name":"Build","title":"Build","argv":["pi"],"parent":null,"labels":{},"state":"running","status":"working","report":{"app":"pi"},"program":program,"cwd":"/fixture/project"}, {"address":"t2","name":"Remote task","title":"Remote task","argv":["pi"],"parent":null,"labels":{},"state":"running","status":"done","report":{"app":"pi"},"program":program,"cwd":"/remote/project"}]));
        values.insert("agents".into(), json!([{"address":"t1","pane":"p1","space":"s1","space_name":"Local","tab":"tab1","tab_index":1,"tab_name":"Build","status":"working","app":"pi","program":program,"title":"Build","seq":1,"focused":true}, {"address":"t2","pane":"p2","space":"s2","space_name":"Remote","tab":"tab2","tab_index":1,"tab_name":"Done","status":"done","app":"pi","program":program,"title":"Remote task","seq":2,"focused":false}]));
        values.insert(
            "focused".into(),
            json!({"space":"s1","tab":"tab1","pane":"p1","terminal":"t1","agent":"t1","shown":null,"cwd":"/fixture/project"}),
        );
    }
    values
}

/// What the app always adds: what core calls each terminal, and the title of each tab. A test that is
/// not about names gets the name or title that its record has.
fn with_names(values: &mut BTreeMap<String, Value>) {
    let first = |record: &Value, keys: &[&str]| keys.iter().find_map(|key| record[*key].as_str().filter(|name| !name.is_empty())).unwrap_or_default().to_owned();
    for list in ["agents", "terminals", "panes"] {
        for record in values.get_mut(list).and_then(Value::as_array_mut).into_iter().flatten() {
            if !record["names"].is_null() || list == "panes" && record["terminal"].is_null() { continue; }
            let short = first(record, &["agent_name", "pane_name", "name", "title", "address"]);
            record["names"] = json!({ "agent": short, "short": short });
        }
    }
    for tab in values.get_mut("spaces").and_then(Value::as_array_mut).into_iter().flatten().filter_map(|space| space["tabs"].as_array_mut()).flatten() {
        if tab["title"].is_null() { tab["title"] = first(tab, &["agent_name", "name"]).into(); }
    }
}

fn module(mut values: BTreeMap<String, Value>, calls: Rc<RefCell<Calls>>) -> HostModule {
    with_names(&mut values);
    let settings_frame = values.contains_key("unavailableLayoutOptions");
    let mut module = HostModule::new("apollo");
    let bound: Vec<(String, String, String)> = values["keys"].as_array().into_iter().flatten().map(|k| { let field = |name: &str| k[name].as_str().unwrap().to_owned(); (field("section"), field("keys"), field("action")) }).collect();
    module = module.function("directKey", move |a| {
        let actions: Vec<String> = (0..2).filter_map(|i| a.get(i)?.as_str().map(str::to_owned)).collect();
        Ok(crate::keys::direct_in(bound.clone(), &actions).map_or(HostValue::Null, HostValue::from))
    });
    for (name, value) in values {
        module = module.function(name, move |_| Ok(to_host(&value)));
    }
    let shared = calls.clone();
    module = module.function("shared", move |a| {
        Ok(shared.borrow().shared.get(a.string(0)?).map(to_host).unwrap_or(HostValue::Null))
    });
    let shared = calls.clone();
    module = module.function("machineLabel", move |a| {
        let name = a.string(0)?;
        Ok(shared.borrow().shared.get("machines.names").and_then(|names| names[name].as_str()).unwrap_or(name).into())
    });
    let shared = calls.clone();
    module = module.function("setShared", move |a| {
        shared.borrow_mut().shared.insert(a.string(0)?.into(), from_host(a.value(1)?));
        Ok(HostValue::Null)
    });
    for name in ["run", "playSound", "setAgentOrder", "setWindowTitle", "setBadge", "systemNotify", "withdrawSystemNotification", "openOverlay", "closeOverlay", "notify", "presentUpdateNotes"] {
        let calls = calls.clone();
        module = module.function(name, move |a| {
            if name == "run" {
                let command = a.string(0)?;
                let command = crate::commands::find(command).unwrap_or_else(|| panic!("unknown shipped mod command {command}"));
                let args = a.get(1).map(from_host).unwrap_or(Value::Null);
                crate::commands::validate_args(command, &args).unwrap();
            }
            calls
                .borrow_mut()
                .effects
                .push((name.into(), (0..2).filter_map(|i| a.get(i).map(from_host)).collect()));
            Ok(if name == "openOverlay" || name == "notify" {
                "fixture-overlay".into()
            } else {
                HostValue::Null
            })
        });
    }
    module = module.async_function("knownAgents", |_| Ok(async { Ok(HostValue::Array(vec![])) }));
    module = module.async_function("highlightCode", |_| Ok(async { Ok(HostValue::Array(vec![])) }));
    module = module.async_function("pasteText", |_| Ok(async { Ok(HostValue::Null) }));
    module = module.async_function("sendText", |_| Ok(async { Ok(HostValue::Null) }));
    module = module.async_function("ask", |_| Ok(async { Ok(to_host(&json!({ "repo": null, "folder": "/fixture/repo", "home": "/fixture", "worktrees": [] }))) }));
    module = module.async_function("pickFolder", |_| Ok(async { Ok(HostValue::Null) }));
    module = module.async_function("pickFiles", |_| Ok(async { Ok(HostValue::Null) }));
    module = module.async_function("nextCommand", |_| Ok(std::future::pending::<apollo_shell::HostResult>()));
    module = module.async_function("nextSystemNotificationClick", |_| Ok(std::future::pending::<apollo_shell::HostResult>()));
    module = module.cancellable_async_function("watchFolder", HostValue::Array(vec![]), |_| Ok(std::future::pending::<apollo_shell::HostResult>()));
    for name in ["exec", "apc", "readTextFile", "writeTextFile"] {
        let calls = calls.clone();
        module = module.async_function(name, move |a| {
            let first = a.get(0).map(from_host).unwrap_or(Value::Null);
            let reply = match name {
                "readTextFile" if first == "/fixture/app/settings.json" || first == "/fixture/.ssh/config" => Some(Value::Null),
                "writeTextFile" if first == "/fixture/app/settings.json" => Some(Value::Null),
                "readTextFile" => first
                    .as_str()
                    .and_then(|p| p.strip_prefix("/fixture/app/layouts/"))
                    .and_then(|p| p.strip_suffix(".json"))
                    .filter(|n| crate::window::shipped_layouts().contains(n))
                    .map(|_| json!("{}")),
                "apc" if first == json!(["machine", "ls", "--json"]) => {
                    Some(json!({"code":0,"stdout":"{\"machines\":[{\"name\":\"remote\",\"state\":\"online\"}]}","stderr":""}))
                }
                "exec" if first == "apc" && a.get(1).map(from_host) == Some(json!(["machine", "ls", "--json"])) => {
                    Some(json!({"code":0,"stdout":"{\"machines\":[]}","stderr":""}))
                }
                "exec" if first == "apc" && a.get(1).map(from_host) == Some(json!(["machine", "add", "--json", "--", "host"])) => {
                    Some(json!({"code":1,"stdout":"{\"error\":{\"kind\":\"apc_missing\",\"message\":\"apc is not installed on host\"}}","stderr":""}))
                }
                "exec" if first == "apc" && a.get(1).map(from_host) == Some(json!(["--version"])) => Some(json!({"code":0,"stdout":"apollo-core 0.1.23\n","stderr":""})),
                "apc" if first == json!(["--json", "network", "status"]) => {
                    Some(json!({"code":0,"stdout":"{\"joined\":false,\"admin\":false}","stderr":""}))
                }
                "exec" if first == "apc" && a.get(1).map(from_host) == Some(json!(["--json", "network", "status"])) => {
                    Some(json!({"code":0,"stdout":"{\"joined\":false,\"admin\":false}","stderr":""}))
                }
                "exec" if first == "apc" && a.get(1).map(from_host) == Some(json!(["--json", "server", "status"])) => {
                    Some(json!({"code":0,"stdout":"{\"core\":{\"name\":\"desktop\"}}","stderr":""}))
                }
                // The files panel lists a folder with sh: kind and name pairs.
                "exec" if first == "sh" && a.get(1).map(from_host).and_then(|v| v.get(2).cloned()) == Some(json!("files")) => {
                    Some(json!({"code":0,"stdout":"d\u{0}src\u{0}f\u{0}README.md\u{0}","stderr":""}))
                }
                "exec" if first == "wsl.exe" && a.get(1).map(from_host) == Some(json!(["--list", "--quiet"])) => {
                    Some(json!({"code":0,"stdout":"Ubuntu\nDebian\ndocker-desktop\n","stderr":""}))
                }
                "exec" if first == "git" && a.get(1).map(from_host).is_some_and(|v| v.as_array().is_some_and(|v| v.last() == Some(&json!("apollo-trees")))) => {
                    Some(json!({"code":0,"stdout":"/fixture/project\nworktree /fixture/project\nHEAD 1111\n=\n","stderr":""}))
                }
                "exec"
                    if first == "git"
                        && [
                            json!(["rev-parse", "--show-toplevel"]),
                            json!(["rev-parse", "--show-toplevel", "--absolute-git-dir"]),
                            json!(["rev-parse", "--path-format=absolute", "--show-toplevel"]),
                            json!(["rev-parse", "--path-format=absolute", "--git-common-dir"]),
                            json!(["status", "--porcelain=v2", "--branch"]),
                            json!(["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain=v2", "--branch"]),
                            json!(["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain"]),
                            json!(["rev-parse", "--abbrev-ref", "HEAD"]),
                        ]
                        .contains(&a.get(1).map(from_host).unwrap_or(Value::Null)) =>
                {
                    Some(json!({"code":128,"stdout":"","stderr":"fixture: not a git repository"}))
                }
                _ => None,
            };
            let result = if let Some(reply) = reply {
                Ok(to_host(&reply))
            } else {
                let message = format!("unexpected {name}: {first}, {:?}", a.get(1));
                calls.borrow_mut().unexpected.push(message.clone());
                Err(HostError::new(message))
            };
            Ok(std::future::ready(result))
        });
    }
    if settings_frame {
        module.declarations(super::settings_frame_declarations())
    } else {
        module.declarations(DECLARATIONS)
    }
}

#[gpui::test]
fn mod_copies_share_code_without_sharing_props_state_or_lifetime(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let root = staged.0.join("cache");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("main.js"), r#"
import { View, div } from 'gpui-kit';
import { props, mark, next } from 'copy';
const evaluation = mark();
export default class Panel extends View {
  init(_, cx) {
    if (props() === 'bad') throw Error('bad props');
    this.count = 0;
    this.count++;
    this.async = 'waiting';
    cx.spawn(async cx => { await next(); this.async = props(); cx.notify(); });
  }
  render() { return div().child(props() + ':' + this.count + ':' + evaluation + ':' + this.async); }
}
"#).unwrap();
    let marks = Rc::new(Cell::new(0));
    let policy = |name: &'static str| {
        let marks = marks.clone();
        Policy::new().with_host_module(HostModule::new("copy")
            .function("props", move |_| Ok(name.into()))
            .function("mark", move |_| { marks.set(marks.get() + 1); Ok((marks.get() as f64).into()) })
            .async_function("next", |_| Ok(std::future::ready(Ok(HostValue::Null))))
        ).unwrap()
    };
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    let (first, mut second) = window.update(cx, |_, window, cx| {
        let mut first = DescriptionSession::load(runtime.clone(), &root, policy("A"), window, cx).unwrap();
        let mut second = DescriptionSession::load(runtime.clone(), &root, policy("B"), window, cx).unwrap();
        assert!(first.describe(window, cx).unwrap().contains("A:1:1"));
        assert!(second.describe(window, cx).unwrap().contains("B:1:1"));
        assert!(DescriptionSession::load(runtime.clone(), &root, policy("bad"), window, cx).is_err());
        (first, second)
    }).unwrap();
    cx.run_until_parked();
    drop(first);
    cx.run_until_parked();
    window.update(cx, |_, window, cx| {
        let tree = second.describe(window, cx).unwrap();
        assert!(tree.contains("B:1:1:B"), "{tree}");
    }).unwrap();
    drop(second);
    cx.run_until_parked();
    window.update(cx, |_, window, cx| {
        let mut reopened = DescriptionSession::load(runtime.clone(), &root, policy("C"), window, cx).unwrap();
        assert!(reopened.describe(window, cx).unwrap().contains("C:1:1"));
    }).unwrap();
    assert_eq!(marks.get(), 1, "reopening and failed init must reuse evaluated code");
    window.update(cx, |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
}

/// The diff's colors are worked out from the theme, so every shipped theme has to be readable:
/// plain text and each kind of code, on added and removed lines and on their changed words.
#[gpui::test]
fn code_in_a_diff_can_be_read_in_every_shipped_theme(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let dir = std::env::temp_dir().join(format!("apollo-paint-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("paint.js"), include_str!("../../defaults/mods/changes/paint.js")).unwrap();
    std::fs::write(dir.join("main.js"), r#"
        import { View, div } from "gpui-kit";
        import { themes } from "apollo";
        import { contrast, over, paint } from "./paint.js";
        export default class extends View {
          render() {
            const bad = [];
            for (const { name, colors: t } of themes()) {
              const under = contrast(t.foreground, t.background) >= 4.5 ? t.background : t.surface, all = paint(t, under);
              for (const kind of ["+", "-"]) for (const [part, names] of [["line", all[kind].names], ["word", all[kind].wordNames]]) {
                const line = over(all[kind].line, under), on = part === "line" ? line : over(all[kind].word, line);
                if (on === (part === "line" ? under : line)) bad.push(`${name} ${kind}${part} has no tint`);
                for (const [what, color] of Object.entries({ text: t.foreground, ...names })) {
                  const got = contrast(color, on);
                  if (got < 4.45) bad.push(`${name} ${kind}${part} ${what} ${got.toFixed(2)}`);
                }
              }
              if (contrast(t.foreground, under) < 4.5) bad.push(`${name} text ${contrast(t.foreground, under).toFixed(2)}`);
            }
            return div().child(`${themes().length} themes; bad: ${bad.join("; ")}.`);
          }
        }
    "#).unwrap();
    let themes = crate::settings::shipped_themes();
    assert!(themes.len() > 3);
    let window = cx.add_window(|_, _| Empty);
    let mut slowest = std::time::Duration::ZERO;
    // One at a time, as the panel does: a slow machine cannot work out all of them in one render.
    for (name, colors) in &themes {
        let mut values = fixture(false, Value::Null, updates("current", "current"));
        values.insert("themes".into(), json!([{ "name": name, "colors": colors }]));
        let runtime = ShellRuntime::new_isolated().unwrap();
        let policy = Policy::new().with_host_module(module(values, Rc::new(RefCell::new(Calls::default())))).unwrap();
        let tree = window.update(cx, |_, window, cx| {
            let mut session = DescriptionSession::load(runtime, &dir, policy, window, cx).unwrap();
            let at = Instant::now();
            let tree = session.describe(window, cx).unwrap();
            slowest = slowest.max(at.elapsed());
            tree
        }).unwrap();
        assert!(tree.contains("1 themes; bad: ."), "{name}: {tree}");
    }
    eprintln!("{} themes, the slowest took {slowest:?}", themes.len());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[gpui::test]
fn changes_retries_when_the_files_copy_owning_its_git_scan_closes_or_reloads(cx: &mut TestAppContext) {
    use std::time::Duration;

    cx.update(apollo_shell::init);
    for started in [false, true] {
        for reload in [false, true] {
            let staged = Staged::new();
            let runtime = ShellRuntime::new_isolated().unwrap();
            let files_entry = staged.0.join("mods/files/main.js");
            let files_source = std::fs::read_to_string(&files_entry).unwrap();
            // GPUI advances the timers, so use the same clock for scan timestamps.
            // Files loads first and sets Date.now() for both mods in this VM.
            std::fs::write(
                &files_entry,
                format!("import {{ now }} from 'test-clock'; Date.now = now;\n{files_source}"),
            ).unwrap();
            let revision = Rc::new(Cell::new(0));
            let source_revision = revision.clone();
            runtime.set_source_revision_provider(move |_| Some(source_revision.get()));
            let git_calls = Rc::new(Cell::new(0));
            let calls = git_calls.clone();
            let preview_reads = Rc::new(Cell::new(0));
            let reads = preview_reads.clone();
            let mut values = fixture(true, Value::Null, updates("current", "current"));
            values.insert("focused".into(), Value::Null);
            let apollo = module(values, Rc::new(RefCell::new(Calls::default())))
                .async_function("exec", move |a| {
                    let args = strings(a.get(1));
                    let (output, blocked) = if a.string(0)? == "sh" {
                        ("f\0recovered.txt\0", false)
                    } else if args.iter().any(|arg| arg == "--show-toplevel") {
                        ("/fixture/project\n", false)
                    } else if args.iter().any(|arg| arg == "apollo-trees") {
                        ("/fixture/project\nworktree /fixture/project\nHEAD 1111\n=\n", false)
                    } else if args.iter().any(|arg| arg == "apollo-snap") {
                        // No commit yet: the snapshot against the empty tree.
                        ("\n1111\n\n\n0000\n\nrefs/heads/main\n3333\n=\n:000000 100644 0000 2222 A\trecovered.txt\n=\n=\n=\n=\n=\n=\n=\n=\n.\n", false)
                    } else if args.iter().any(|arg| arg == "diff-tree") {
                        reads.set(reads.get() + 1);
                        ("diff --git a/recovered.txt b/recovered.txt\nnew file mode 100644\nindex 0000..2222\n--- /dev/null\n+++ b/recovered.txt\n@@ -0,0 +1 @@\n+recovered diff\n\\ No newline at end of file\n", false)
                    } else {
                        assert!(args.iter().any(|arg| arg == "status"), "{args:?}");
                        calls.set(calls.get() + 1);
                        ("?? recovered.txt\0", started && calls.get() == 1)
                    };
                    Ok(async move {
                        if blocked {
                            std::future::pending().await
                        } else {
                            Ok(to_host(&json!({"code":0,"stdout":output,"stderr":""})))
                        }
                    })
                });
            let executor = cx.executor();
            let epoch = executor.now();
            let clock = HostModule::new("test-clock").function("now", move |_| {
                Ok((executor.now().duration_since(epoch).as_millis() as f64).into())
            });
            let policy = Policy::new()
                .with_host_module(apollo).unwrap()
                .with_host_module(clock).unwrap();
            apollo_shell::policy::set_default(policy);

            let window = cx.add_window(|_, _| Empty);
            let mut visual = gpui::VisualTestContext::from_window(window.into(), cx);
            let files = visual.update(|window, cx| {
                runtime.try_load(staged.0.join("mods/files"), window, cx).unwrap()
            });
            visual.run_until_parked();
            let changes = visual.update(|window, cx| {
                let root = runtime.try_load(staged.0.join("mods/changes"), window, cx).unwrap();
                let view: gpui::Entity<apollo_shell::ScriptView> = root.read(cx).content().clone().downcast().unwrap();
                window.replace_root(cx, |_, _| RootedView(root));
                view
            });
            visual.run_until_parked();
            if started {
                visual.executor().advance_clock(Duration::from_millis(25));
                visual.run_until_parked();
            }
            assert_eq!(git_calls.get(), usize::from(started));

            visual.update(|window, cx| {
                if reload {
                    std::fs::write(&files_entry, r#"
                        import { View, div } from "gpui-kit";
                        export default class extends View { render() { return div(); } }
                    "#).unwrap();
                    revision.set(1);
                    runtime.reload_now(&files, window, cx).unwrap();
                } else {
                    runtime.close_now(&files, Instant::now() + Duration::from_millis(250), window, cx);
                }
            });
            drop(files);
            visual.run_until_parked();
            for _ in 0..4 {
                visual.executor().advance_clock(Duration::from_millis(50));
                visual.run_until_parked();
            }
            assert_eq!(git_calls.get(), 1 + usize::from(started), "started={started}, reload={reload}");
            let tree = visual.update(|window, cx| {
                window.draw(cx).clear(cx);
                changes.read(cx).snapshot().unwrap().debug_tree()
            });
            // Its header, its line, and the note that the text has no last newline.
            assert!(tree.contains("Commit all") && tree.contains("list \"changes-diff\" ×3"), "{tree}");
            assert_eq!(preview_reads.get(), 1, "started={started}, reload={reload}");
            visual.update(|window, _| window.remove_window());
        }
    }
}

#[gpui::test]
fn mod_code_revisions_share_successes_and_failures_without_poisoning_old_copies(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let root = staged.0.join("cache");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("main.js"), r#"
import { View, div } from 'gpui-kit';
import { version } from './part.js';
export default class Panel extends View { render() { return div().child('version:' + version); } }
"#).unwrap();
    std::fs::write(root.join("part.js"), "import { mark } from 'copy'; mark(); export const version = 1;").unwrap();
    let marks = Rc::new(Cell::new(0));
    let policy = || {
        let marks = marks.clone();
        Policy::new().with_host_module(HostModule::new("copy").function("mark", move |_| {
            marks.set(marks.get() + 1); Ok(HostValue::Null)
        })).unwrap()
    };
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    window.update(cx, |_, window, cx| {
        let mut old = DescriptionSession::load(runtime.clone(), &root, policy(), window, cx).unwrap();
        for version in [2, 3] {
            std::fs::write(root.join("part.js"), format!("import {{ mark }} from 'copy'; mark(); export const version = {version};{}", " ".repeat(version))).unwrap();
            for _ in 0..20 {
                let mut new = DescriptionSession::load(runtime.clone(), &root, policy(), window, cx).unwrap();
                assert!(new.describe(window, cx).unwrap().contains(&format!("version:{version}")));
            }
        }
        assert_eq!(marks.get(), 3);
        std::fs::write(root.join("part.js"), "import { mark } from 'copy'; mark(); throw Error('broken save'); export const version = 4;").unwrap();
        for _ in 0..20 {
            assert!(DescriptionSession::load(runtime.clone(), &root, policy(), window, cx).is_err());
        }
        assert_eq!(marks.get(), 4, "a failed revision evaluates once, not on every open");
        assert!(old.describe(window, cx).unwrap().contains("version:1"));
        std::fs::write(root.join("part.js"), "import { mark } from 'copy'; mark(); export const version = 5;").unwrap();
        let mut fixed = DescriptionSession::load(runtime.clone(), &root, policy(), window, cx).unwrap();
        assert!(fixed.describe(window, cx).unwrap().contains("version:5"));
        assert_eq!(marks.get(), 5);
        assert!(DescriptionSession::load(runtime.clone(), &root, Policy::new(), window, cx).is_err(),
            "an ungranted host module must not reuse another policy's linked class");
    }).unwrap();
    window.update(cx, |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
}

#[gpui::test]
fn mod_host_imports_keep_sync_async_and_missing_export_surfaces_distinct(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let root = staged.0.join("cache");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("main.js"), r#"
import { View, div } from 'gpui-kit';
import { value } from 'copy';
export default class Panel extends View {
  init() { this.kind = typeof value(); }
  render() { return div().child('kind:' + this.kind); }
}
"#).unwrap();
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    window.update(cx, |_, window, cx| {
        let sync = HostModule::new("copy").function("value", |_| Ok(HostValue::Number(1.0)));
        let mut a = DescriptionSession::load(runtime.clone(), &root, Policy::new().with_host_module(sync).unwrap(), window, cx).unwrap();
        assert!(a.describe(window, cx).unwrap().contains("kind:number"));
        let asynchronous = HostModule::new("copy").async_function("value", |_| Ok(std::future::ready(Ok(HostValue::Null))));
        let mut b = DescriptionSession::load(runtime.clone(), &root, Policy::new().with_host_module(asynchronous).unwrap(), window, cx).unwrap();
        assert!(b.describe(window, cx).unwrap().contains("kind:object"));
        let missing = HostModule::new("copy").function("other", |_| Ok(HostValue::Null));
        assert!(DescriptionSession::load(runtime.clone(), &root, Policy::new().with_host_module(missing).unwrap(), window, cx).is_err());
        assert!(a.describe(window, cx).unwrap().contains("kind:number"));
    }).unwrap();
    window.update(cx, |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
}

struct Empty;
impl gpui::Render for Empty {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        gpui::div()
    }
}

fn describe(
    cx: &mut TestAppContext,
    staged: &Staged,
    entry: &str,
    populated: bool,
    props: Value,
    update: Value,
    setup: Option<&str>,
) -> anyhow::Result<String> {
    describe_with_values(cx, staged, entry, fixture(populated, props, update), setup)
}

fn describe_with_values(
    cx: &mut TestAppContext,
    staged: &Staged,
    entry: &str,
    mut values: BTreeMap<String, Value>,
    setup: Option<&str>,
) -> anyhow::Result<String> {
    if entry == "frame/settings" {
        values.insert("unavailableLayoutOptions".into(), json!({}));
    }
    let calls = Rc::new(RefCell::new(Calls::default()));
    if let Some(Value::Object(shared)) = values.remove("shared") { calls.borrow_mut().shared.extend(shared); }
    static NEXT_STORE: AtomicU64 = AtomicU64::new(0);
    let policy = Policy::new()
        .with_storage_path(staged.0.join(format!("store-{}.json", NEXT_STORE.fetch_add(1, Ordering::Relaxed))))
        .with_capabilities(Capabilities::new().storage(true).read_roots([staged.0.clone()]))
        .with_host_module(module(values, calls.clone()))?;
    let runtime = ShellRuntime::new_isolated()?;
    let root = setup.map(|s| staged.wrapper(entry, s)).unwrap_or_else(|| staged.0.join(entry));
    let window = cx.add_window(|_, _| Empty);
    let result = window.update(cx, |_, window, cx| {
        let mut session = DescriptionSession::load(runtime, root, policy, window, cx)?;
        let first = session.describe(window, cx)?;
        let second = session.describe(window, cx)?;
        assert!(!first.is_empty() && !second.is_empty(), "empty description: {entry}");
        Ok(second)
    })?;
    window.update(cx, |_, window, _| window.remove_window())?;
    // localStorage writes land on the executor: let them finish while the
    // staged folder is still there, or they recreate it after its drop.
    cx.run_until_parked();
    assert!(calls.borrow().unexpected.is_empty(), "{entry}: {:?}", calls.borrow().unexpected);
    result
}

fn props() -> Value {
    json!({"overlay":"o1","pane":"p1","terminal":"t1","space":"s1","tab":"pane","target":{"pane":"p1","terminal":"t1","id":"s1","space":"s1"},"title":"Fixture","value":"Name","message":"A prefilled message","command":{"name":"space.rename","args":{"id":"s1"}},"notification":{"title":"Finished","body":"Build done","action":{"name":"app.help"}},"action":"new"})
}

#[gpui::test]
fn shipped_initial_descriptions(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let start = Instant::now();
    let staged = Staged::new();
    let entries = staged.entries();
    let mut count = 0;
    for entry in &entries {
        for populated in [false, true] {
            let mut values = fixture(populated, props(), updates("current", "current"));
            if matches!(entry.as_str(), "mods/sheet-side" | "mods/sheet-tabs") {
                values.insert("checking".into(), json!(true));
            }
            describe_with_values(cx, &staged, entry, values, None)
                .unwrap_or_else(|e| panic!("{entry}/{}: {e:#}", if populated { "populated" } else { "empty" }));
            count += 1;
        }
    }
    eprintln!(
        "{count} initial-description cases ({} entries, each twice): {:?}",
        entries.len(),
        start.elapsed()
    );
}

/// A pane's name (pane.rename) stands for an agent in its header, the tab bar
/// and the agents list; the title the agent sets doesn't replace it, a tab the
/// person named keeps its name, and a cleared name shows the agent's title again.
#[gpui::test]
fn tabs_agents_and_panes_are_called_as_core_calls_them(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let (agent, shell) = (json!({"key":"claude","name":"Claude Code","agent":true}), json!({"key":"shell","name":"zsh","shell":true}));
    // What each record says besides: none of it is a name.
    let others = ["Raw title", "old pane", "storefront #2", "Claude Code", "zsh", "Tab 7"];
    for (short, program) in [("Fix Login \u{b7} \u{4fee}\u{590d}", &agent), ("123", &agent), ("web #2", &shell)] {
        let names = json!({"agent":format!("Shop \u{b7} {short}"),"short":short,"given":false,"tab":"Release","workspace":"Shop","folder":"web","cwd":"/src/web"});
        for entry in ["mods/tabs", "mods/sheet-tabs", "mods/terminals-bar", "mods/agents", "mods/sheet-side", "mods/sheet-pane", "mods/pane", "mods/terminals-pane", "mods/peek"] {
            let mut values = fixture(true, if entry == "mods/sheet-side" { json!({"part":"agents"}) } else { json!({"pane":"p1","terminal":"t1"}) }, updates("current", "current"));
            values.insert("checking".into(), json!(true));
            values.insert("machines".into(), json!([{"name":null,"layout":"ready","connected":true}]));
            values.insert("spaces".into(), json!([{"id":"s1","index":1,"name":"Shop","folder":"/src/web","machine":null,"active":true,"status":"idle",
                "tabs":[{"id":"c1","index":7,"name":"Tab 7","named":false,"automatic":false,"title":"Release","active":true,"status":"idle","panes":1}]}]));
            let runs = program["agent"] == true;
            values.insert("panes".into(), json!([{"pane":"p1","tab":"c1","terminal":"t1","focused":true,"status":runs.then_some("idle"),"cwd":"/x",
                "name":null,"agent_name":null,"agent_terminal":"t1","default_name":"storefront #2","title":"Raw title","program":program,"names":names}]));
            values.insert("terminals".into(), json!([{"address":"t1","title":"Raw title","program":program,"names":names}]));
            values.insert("agents".into(), json!([{"address":"t1","pane":"p1","tab":"c1","space":"s1","space_name":"Shop","status":"idle","seq":1,"title":"Raw title","pane_name":"old pane","program":program,"names":names}]));
            let tree = describe_with_values(cx, &staged, entry, values, None).unwrap();
            let shown = if entry.contains("tabs") || entry.ends_with("bar") { "Release" } else { short };
            assert!(tree.contains(shown), "{entry}: {tree}");
            for other in others { assert!(!tree.contains(&format!("text \"{other}\"")), "{entry} {other}: {tree}"); }
        }
    }
}

#[gpui::test]
fn apollo_sidebar_renders_its_lists_and_menus(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for (props, expected) in [
        (json!({"part":"spaces"}), "Spaces"),
        (json!({"part":"agents"}), "Agents"),
        (json!({"part":"top"}), "Search"),
        (json!({"part":"foot"}), "This computer"),
        (json!({"menu":"machines"}), "Manage machines"),
        (json!({"menu":"space","space":"s1"}), "Color"),
    ] {
        let mut values = fixture(true, props, updates("current", "current"));
        values.insert("checking".into(), json!(true));
        let tree = describe_with_values(cx, &staged, "mods/sheet-side", values, None).unwrap();
        assert!(tree.contains(expected), "{tree}");
    }
    let layout: Value = serde_json::from_str(include_str!("../../defaults/layouts/main.json")).unwrap();
    let lists = &layout["children"][0]["children"][1]["children"][0]["children"];
    assert_eq!((&lists[0]["size"]["weight"], &lists[1]["size"]["weight"]), (&json!(1), &json!(2)), "a third for spaces, the rest for agents");
    // Folded it is icons, and only then: any wider, everything is there, however narrow.
    for (platform, px) in ["macos", "windows", "linux"].into_iter().flat_map(|p| [56, 120, 190, 268, 480].map(|px| (p, px))) {
        let folded = px == 56;
        for (part, always, full) in [("spaces", "space-s1", ["text \"Local\"", "text \"Spaces\""]), ("agents", "agent-t1", ["text \"Build\"", "text \"Working\""]), ("foot", "sheet-settings", ["text \"This computer\"", "sheet-machines"])] {
            let mut values = fixture(true, json!({"part":part}), updates("current", "current"));
            values.insert("checking".into(), json!(true));
            values.get_mut("window").unwrap()["platform"] = json!(platform);
            values.get_mut("layout").unwrap()["children"][0]["size"]["px"] = json!(px);
            let tree = describe_with_values(cx, &staged, "mods/sheet-side", values, None).unwrap();
            assert!(tree.contains(always), "{platform} {px} {part}: {tree}");
            for text in full { assert_eq!(tree.contains(text), !folded, "{platform} {px} {part}, {text}: {tree}"); }
            // A space says its folder at any width it is open.
            if part == "spaces" { assert_eq!(tree.contains("text \"project\""), !folded, "{platform} {px}: {tree}"); }
            // What the headings and the bottom row hold stays one click away.
            if folded && part == "agents" { for id in ["sheet-new-space", "sheet-machines"] { assert!(tree.contains(id), "{id}: {tree}"); } }
        }
    }
}

/// A pane on another machine names it and the space, and claims no status while that is away.
#[gpui::test]
fn a_pane_on_another_machine_says_so(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for (terminal, layout, named, needs) in [("t1", "ready", false, true), ("devbox/t1", "ready", true, true), ("devbox/t1", "unavailable", true, false)] {
        let mut values = fixture(true, json!({"pane":"p1"}), updates("current", "current"));
        values.insert("machines".into(), json!([{"name":null,"layout":"ready","connected":true,"since":null},{"name":"devbox","layout":layout,"connected":layout == "ready","since":1}]));
        values.insert("spaces".into(), json!([{"id":"s1","name":"api","tabs":[{"id":"c1"}]}]));
        values.insert("panes".into(), json!([{"pane":"p1","tab":"c1","terminal":terminal,"focused":true,"status":"blocked","cwd":"/far/api","name":null,"title":null,"program":{"key":"pi","name":"Pi","agent":true}}]));
        let tree = describe_with_values(cx, &staged, "mods/sheet-pane", values, None).unwrap();
        assert_eq!((tree.contains("text \"devbox\""), tree.contains("text \"api\"")), (named, named), "{terminal} {layout}: {tree}");
        assert_eq!(tree.contains("text \"Needs you\""), needs, "{terminal} {layout}: {tree}");
    }
}

/// Grouped by space: a box for each space, and in it a part for each machine it is on. By machine the same
/// space stands once, and its agents on other machines say whose they are.
#[gpui::test]
fn a_space_has_a_box_with_a_part_for_each_machine(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let draw = |cx: &mut TestAppContext, by: &str, px: i64, connected: bool, change: &dyn Fn(&mut BTreeMap<String, Value>)| {
        let mut values = fixture(true, json!({"part":"machines"}), updates("current", "current"));
        values.insert("checking".into(), json!(true));
        values.insert("shared".into(), json!({"sidebar.group":by}));
        values.insert("machines".into(), json!([{"name":null,"layout":"ready","connected":true,"since":null},{"name":"devbox","layout":if connected { "ready" } else { "unavailable" },"connected":connected,"since":1}]));
        values.get_mut("layout").unwrap()["children"][0]["size"]["px"] = json!(px);
        let space = |id: &str, name: &str, machine: Option<&str>, group: Option<&str>| json!({"id":id,"index":1,"name":name,"folder":"/fixture/project","machine":machine,"group":group,"active":id == "s1","status":"idle","tabs":[]});
        values.insert("spaces".into(), json!([space("s1", "Shop", None, Some("g-1")), space("s2", "Docs", None, None), space("devbox/s7", "Shop", Some("devbox"), Some("g-1"))]));
        let program = json!({"key":"pi","name":"Pi","icon":null,"tint":true,"agent":true});
        let agent = |address: &str, space: &str, name: &str, task: &str, status: &str| json!({"address":address,"space":space,"space_name":name,"title":task,"status":status,"seq":1,"pinned":false,"focused":address == "t1","program":program});
        let mut helper = agent("devbox/t2", "s1", "Shop", "Load test", "working");
        for (key, value) in [("pane", json!("")), ("tab", json!("")), ("starter", json!("t1")), ("depth", json!(1))] { helper[key] = value; }
        values.insert("agents".into(), json!([agent("t1", "s1", "Shop", "Fix the login", "working"), helper, agent("t4", "s2", "Docs", "Write the guide", "idle"), agent("devbox/t1", "devbox/s7", "Shop", "Orders API", "blocked")]));
        for list in ["terminals", "panes"] { values.insert(list.into(), json!([])); }
        change(&mut values);
        describe_with_values(cx, &staged, "mods/sheet-side", values, Some(&format!("if (this.spaces) this.spaces.machines = [{{name:'devbox', state:'{}'}}];", if connected { "connected" } else { "unreachable" }))).unwrap()
    };
    let order = |tree: &str, ids: &[&str]| {
        let at: Vec<_> = ids.iter().map(|id| tree.find(id).unwrap_or_else(|| panic!("{id}: {tree}"))).collect();
        assert!(at.is_sorted(), "{ids:?} at {at:?}: {tree}");
    };
    // What a card says, from its id to the next one's.
    let card = |tree: &str, id: &str| { let rest = &tree[tree.find(&format!("Str(\"{id}\")")).unwrap_or_else(|| panic!("{id}: {tree}"))..]; rest[..rest[1..].find("Str(\"agent-").unwrap_or(rest.len() - 1)].to_owned() };
    let none: &dyn Fn(&mut BTreeMap<String, Value>) = &|_| {};

    let space = draw(cx, "space", 268, true, none);
    order(&space, &["text \"Spaces\"", "text \"by space\"", "\"space-s1\"", "\"part-s1\"", "\"agent-t1\"", "\"agent-devbox/t2\"", "\"part-devbox/s7\"", "\"agent-devbox/t1\"", "\"space-s2\"", "\"agent-t4\""]);
    assert_eq!(space.matches("Str(\"space-devbox/s7\")").count(), 0, "it is a part of the first one: {space}");
    assert!(!space.contains("\"part-s2\""), "a space that is only here has no machine in it: {space}");
    // An agent on another machine says which, also below the heading of its part. No card repeats its space.
    for (id, names) in [("agent-t1", false), ("agent-devbox/t2", true), ("agent-devbox/t1", true)] {
        let card = card(&space, id);
        assert_eq!((card.contains("text \"devbox\""), card.contains("text \"Shop")), (names, false), "{id}: {card}");
    }

    let machine = draw(cx, "machine", 268, true, none);
    order(&machine, &["text \"Machines\"", "text \"by machine\"", "\"machine-local\"", "\"space-s1\"", "\"space-s2\"", "\"agent-t1\"", "\"agent-t4\"", "\"machine-devbox\"", "\"sheet-new-space-devbox\"", "\"agent-devbox/t1\""]);
    assert!(!machine.contains("Str(\"space-devbox/s7\")"), "it stands once: {machine}");
    for id in ["agent-devbox/t1", "agent-devbox/t2"] { assert!(card(&machine, id).contains("text \"Shop\""), "{machine}"); }
    assert!(card(&machine, "agent-devbox/t2").contains("by Fix the login") && !card(&machine, "agent-t1").contains("text \"Shop\""), "{machine}");
    assert!(machine.contains("Orders API runs on devbox and works for Shop, which is on this computer"), "{machine}");

    // In the order by space, too: its name is no heading again in the box of another machine.
    let sorted = draw(cx, "machine", 268, true, &|v| { v.get_mut("shared").unwrap()["agents.sort"] = json!("grouped"); });
    for (id, n) in [("agent-section-space-s1", 1), ("agent-section-space-devbox/s7", 0), ("agent-section-guests", 0)] { assert_eq!(sorted.matches(&format!("Str(\"{id}\")")).count(), n, "{id}: {sorted}"); }
    assert!(card(&sorted, "agent-devbox/t1").contains("text \"Shop\""), "{sorted}");

    // What is in front has the frame, in both.
    let framed = |tree: &str, id: &str, color: &str| { let at = tree.find(&format!("Str(\"{id}\")")).unwrap(); tree[..at].rfind(".border_color").map(|from| tree[from..at].contains(color)) == Some(true) };
    let accent = fixture(true, json!({}), json!({}))["theme"]["accent"].as_str().unwrap().to_owned();
    assert!(framed(&space, "space-s1", &accent) && !framed(&space, "space-s2", &accent), "{space}");
    assert!(framed(&machine, "machine-local", &accent) && !framed(&machine, "machine-devbox", &accent), "{machine}");

    // The line is lost: that part says so, and nothing in it claims how it is now.
    let away = draw(cx, "space", 268, false, none);
    assert!(away.contains("text \"Was waiting\"") && !away.contains("text \"Needs you\"") && away[away.find("\"part-devbox/s7\"").unwrap()..].contains("away"), "{away}");
    // Folded to icons.
    let strip = draw(cx, "space", 56, true, none);
    order(&strip, &["\"sheet-group\"", "\"space-s1\"", "\"agent-t1\"", "\"agent-devbox/t1\"", "\"space-s2\"", "\"agent-t4\""]);
    // There the tile is the whole space's: in front or waiting in any of its parts.
    let other = draw(cx, "space", 56, true, &|v| for space in v.get_mut("spaces").unwrap().as_array_mut().unwrap() { space["active"] = json!(space["id"] == "devbox/s7"); });
    let tile = |tree: &str| { let at = tree.find("Str(\"space-s1\")").unwrap(); tree[at..at + tree[at..].find("Str(\"agent-").unwrap()].to_owned() };
    let blocked = fixture(true, json!({}), json!({}))["theme"]["blocked"].as_str().unwrap().to_owned();
    assert!(tile(&other).contains(&blocked) && other[..other.find("Str(\"space-s1\")").unwrap()].contains(".left[Number(0.0)] .top[Number(8.0)]"), "{other}");
    // By machine, too: what is in front there is in the space that stands here.
    let there: &dyn Fn(&mut BTreeMap<String, Value>) = &|v| for space in v.get_mut("spaces").unwrap().as_array_mut().unwrap() { space["active"] = json!(space["id"] == "devbox/s7"); };
    let of = |tree: &str| { let at = tree.find("Str(\"space-s1\")").unwrap(); let card = &tree[at..at + tree[at..].find("Str(\"space-s2\")").unwrap()]; card[..card.rfind(".border_color").unwrap()].to_owned() };
    for px in [268, 56] { assert_eq!(of(&draw(cx, "machine", px, true, there)), of(&draw(cx, "machine", px, true, none)), "{px}"); }
    // One of devbox that a tab here shows: it stands below its machine all the same, and by machine that one has the frame.
    let mixed: &dyn Fn(&mut BTreeMap<String, Value>) = &|v| {
        let agents = v.get_mut("agents").unwrap();
        (agents[3]["space"], agents[3]["focused"], agents[0]["focused"]) = (json!("s1"), json!(true), json!(false));
        v.insert("panes".into(), json!([{"pane":"p1","tab":"c1","terminal":"t1","focused":false}, {"pane":"p2","tab":"c1","terminal":"devbox/t1","focused":true}]));
    };
    order(&draw(cx, "space", 268, true, mixed), &["\"part-s1\"", "\"agent-t1\"", "\"part-devbox/s7\"", "\"agent-devbox/t1\"", "\"space-s2\""]);
    // That one in front of the others in it: the space is still where its own programs are.
    let front = draw(cx, "machine", 268, true, &|v| {
        mixed(v);
        v.get_mut("spaces").unwrap()[0]["tabs"] = json!([{"id":"c1","index":1,"name":"","title":"Orders API","active":true,"status":"blocked"}]);
        v.insert("panes".into(), json!([{"pane":"p2","tab":"c1","terminal":"devbox/t1","focused":true,"cwd":"/srv/orders"}, {"pane":"p1","tab":"c1","terminal":"t1","focused":false,"cwd":"/src/checkout"}]));
    });
    assert!(front.contains("text \"checkout\"") && !front.contains("text \"orders\""), "{front}");
    assert!(framed(&front, "machine-devbox", &accent) && !framed(&front, "machine-local", &accent), "{front}");
    // One without a tab that is in the background stands outside of every space.
    let loose = draw(cx, "space", 268, true, &|v| v.get_mut("agents").unwrap()[2]["background"] = json!(true));
    order(&loose, &["\"space-s2\"", "text \"Background\"", "\"agent-t4\""]);
    // Two spaces on a machine that the person disconnected: each has its button, with a name of its own.
    let off = draw(cx, "space", 268, false, &|v| {
        v.get_mut("machines").unwrap()[1]["off"] = json!(true);
        v.get_mut("spaces").unwrap().as_array_mut().unwrap().push(json!({"id":"devbox/s8","index":1,"name":"Tests","folder":"/far","machine":"devbox","active":false,"status":"idle","tabs":[]}));
    });
    for id in ["devbox/s7", "devbox/s8"] { assert_eq!(off.matches(&format!("Str(\"machine-connect-{id}\")")).count(), 1, "{off}"); }
    // A machine without a space is here only while it is not known yet, or needs the person.
    let bare = |cx: &mut TestAppContext, layout: &str, connected: bool| draw(cx, "space", 268, connected, &|v| {
        v.get_mut("machines").unwrap()[1]["layout"] = json!(layout);
        v.get_mut("spaces").unwrap().as_array_mut().unwrap().pop();
        v.get_mut("agents").unwrap().as_array_mut().unwrap().retain(|agent| !agent["address"].as_str().unwrap().contains('/'));
    });
    assert!(!bare(cx, "ready", true).contains("\"machine-devbox\"") && bare(cx, "unavailable", false).contains("\"machine-devbox\""));
    assert!(bare(cx, "loading", true).contains("text \"Loading…\""));
    // The end of a long name is what tells it from the next one.
    let long = draw(cx, "space", 268, true, &|v| {
        v.get_mut("machines").unwrap()[1]["name"] = json!("build-server-01");
        let agents = v.get_mut("agents").unwrap(); agents[3]["address"] = json!("build-server-01/t1");
        let spaces = v.get_mut("spaces").unwrap(); spaces[2]["machine"] = json!("build-server-01");
    });
    assert!(card(&long, "agent-build-server-01/t1").contains("text \"build…ver-01\""), "{long}");
}

/// Another machine: a box for each, with its own spaces and agents. While one is away nothing on it
/// says how it is now.
#[gpui::test]
fn each_machine_has_a_box_with_its_spaces_and_agents(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    // Two and a half minutes before each drawing: on a slow machine this test takes longer than the half.
    let since = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64 - 150_000;
    let part = |cx: &mut TestAppContext, part: &str, px: i64, state: &str, status: &str, more: &str, change: &dyn Fn(&mut BTreeMap<String, Value>)| {
        let mut values = fixture(true, json!({"part":part}), updates("current", "current"));
        values.insert("checking".into(), json!(true));
        values.insert("machines".into(), json!([{"name":null,"layout":"ready","connected":true,"since":null},
            {"name":"devbox","layout":if state == "connected" { "ready" } else { "unavailable" },"connected":state == "connected","since":since()}]));
        values.get_mut("layout").unwrap()["children"][0]["size"]["px"] = json!(px);
        values.insert("spaces".into(), json!([
            {"id":"s1","index":1,"name":"Local","folder":"/fixture/project","machine":null,"active":false,"status":"idle","tabs":[]},
            {"id":"devbox/s1","index":2,"name":"Far","folder":"/far/api","machine":"devbox","active":true,"status":status,"tabs":[]}]));
        let program = json!({"key":"pi","name":"Pi","icon":null,"tint":true,"agent":true});
        let agent = |address: &str, space: &str, name: &str| json!({"address":address,"space":space,"space_name":name,"title":format!("{name} task"),"status":status,"seq":1,"pinned":false,"focused":false,"program":program});
        values.insert("agents".into(), json!([agent("devbox/t1", "devbox/s1", "Far"), agent("t1", "s1", "Local")]));
        values.insert("terminals".into(), json!([]));
        values.insert("panes".into(), json!([]));
        change(&mut values);
        let setup = format!("if (this.spaces) this.spaces.machines = [{{name:'devbox', state:'{state}'}}];{more}");
        describe_with_values(cx, &staged, "mods/sheet-side", values, Some(&setup)).unwrap()
    };
    let tree = |cx: &mut TestAppContext, px: i64, state: &str, status: &str, more: &str| part(cx, "machines", px, state, status, more, &|_| {});
    let tree_of = |cx: &mut TestAppContext, state: &str, change: &dyn Fn(&mut BTreeMap<String, Value>)| part(cx, "machines", 268, state, "blocked", "", change);
    let order = |tree: &str, ids: &[&str]| {
        let at: Vec<_> = ids.iter().map(|id| tree.find(id).unwrap_or_else(|| panic!("{id}: {tree}"))).collect();
        assert!(at.is_sorted(), "{ids:?} at {at:?}: {tree}");
    };
    let open = tree(cx, 268, "connected", "blocked", "");
    order(&open, &["\"machine-local\"", "\"sheet-new-space-local\"", "\"space-s1\"", "\"agent-t1\"",
        "\"machine-devbox\"", "\"sheet-new-space-devbox\"", "\"space-devbox/s1\"", "\"agent-devbox/t1\""]);
    // How it is grouped stands above all of it, and the order of the agents is in that menu.
    order(&open, &["\"sheet-group\"", "text \"by machine\"", "\"machine-local\""]);
    assert!(!open.contains("sheet-agent-sort"), "{open}");
    assert_eq!(open.matches("text \"Needs you\"").count(), 2, "{open}");
    // Two and a half minutes ago the line went: only what it was then is known. Here it still says it.
    let away = tree(cx, 268, "unreachable", "blocked", "");
    assert_eq!((away.matches("text \"Needs you\"").count(), away.matches("text \"Was waiting\"").count()), (1, 1), "{away}");
    // What doesn't fit in the second line goes as a whole, the time first: it wraps, and one row of it is seen.
    let to = away.find("text \"Was waiting\"").unwrap(); let line = &away[to - 300..to]; assert!(line.contains(".flex_wrap .overflow_hidden") && !line.contains(".truncate"), "{line}");
    for text in ["away 2m", "\u{b7} Far", "\u{b7} 2m ago"] { assert!(away.contains(text), "{text}: {away}"); }
    assert!(!away.contains("\"sheet-new-space-devbox\""), "no new space while it is away: {away}");
    // They keep their order: what needed you stays first.
    let two = tree_of(cx, "unreachable", &|v| {
        let mut second = v["agents"][0].clone();
        second["address"] = json!("devbox/t2");
        second["status"] = json!("working");
        v.get_mut("agents").unwrap().as_array_mut().unwrap().insert(0, second);
    });
    order(&two, &["\"agent-devbox/t1\"", "\"agent-devbox/t2\""]);
    // The window knows first: apc's list can still say it is connected.
    let early = tree(cx, 268, "unreachable", "working", "this.spaces.machines[0].state = 'connected';");
    assert!(early.contains("away 2m") && early.contains("text \"Was working\""), "{early}");
    let trying = tree(cx, 268, "connecting", "working", "");
    assert!(trying.contains("text \"connecting\"") && trying.contains("text \"Was working\""), "{trying}");
    // Folded, the tooltips say it.
    let gone = tree(cx, 56, "unreachable", "working", "");
    for text in ["devbox \u{b7} away 2m", "Was working \u{b7} 2m ago"] { assert!(gone.contains(text), "{text}: {gone}"); }
    // A theme's color can have an alpha of its own.
    let pale = |v: &mut BTreeMap<String, Value>| { let theme = v.get_mut("theme").unwrap(); (theme["blocked"], theme["accent"]) = (json!("#ff990080"), json!("#00aaff")); };
    let faint = part(cx, "machines", 268, "unreachable", "blocked", "", &|v| { pale(v); let spaces = v.get_mut("spaces").unwrap(); (spaces[0]["active"], spaces[1]["active"]) = (json!(true), json!(false)); });
    assert!(faint.contains(".border_color[Str(\"#ff990055\")]") && !faint.contains("#ff99008055"), "{faint}");
    // The one you are in has the frame that says so, away or not. Inside it says that it is away.
    for (px, more) in [(268, ""), (56, ""), (268, "this.spaces.machines[0].why = 'a different core answers there (\"new\")';")] {
        let front = part(cx, "machines", px, "unreachable", "blocked", more, &pale);
        let at = front.find("Str(\"machine-devbox\")").unwrap();
        let frame = &front[front[..at].rfind(".border_color").unwrap()..at];
        assert!(frame.contains("#00aaff") && !front.contains("#ff990055") && front[at..].contains(if more.is_empty() { "away" } else { "rebuilt" }) && front[at..].contains("#ff990080"), "{px} {more}: {front}");
    }
    // A layout of the person's own keeps its two lists, and they claim nothing either.
    for px in [268, 56] {
        let list = part(cx, "agents", px, "unreachable", "working", "", &|_| {});
        assert!(list.contains("Was working") && !list[list.find("\"agent-devbox/t1\"").unwrap()..].contains("text \"Working\""), "{px}: {list}");
    }
    // What an agent here started there is in its own machine's box, whatever this one shows.
    let helper = |v: &mut BTreeMap<String, Value>| {
        v.insert("terminals".into(), json!([{"address":"t1","state":"live"},{"address":"devbox/t1","parent":"t1","state":"live","name":"review"}]));
        let child = &mut v.get_mut("agents").unwrap()[0];
        for (key, value) in [("pane", ""), ("tab", ""), ("space", "s1"), ("space_name", "Local")] { child[key] = json!(value); }
        child["names"] = json!({"agent":"review","short":"review"});
    };
    let across = part(cx, "machines", 268, "connected", "working", "this.spaces.folded.add(null);", &helper);
    order(&across, &["\"machine-devbox\"", "\"agent-devbox/t1\""]);
    assert!(across.contains("text \"review\""), "{across}");
    // The window is connected, whatever apc's last list said of it: nothing to repair, and its work shows.
    for old in ["{name:'devbox', state:'unreachable', why:'a different core answers there (\"new\")'}", "{name:'devbox', state:'needs_login'}", ""] {
        let back = tree(cx, 268, "connected", "working", &format!("this.spaces.machines = [{old}];"));
        assert!(!back.contains("machine-connect-devbox") && !back.contains("needs a login") && !back.contains("asleep"), "{old}: {back}");
        assert!(back.contains("\"space-devbox/s1\"") && back.contains("\"sheet-new-space-devbox\""), "{old}: {back}");
    }
    // A failed repair: the name, Connect, and why on a line of its own.
    // One the person disconnected keeps its box, with the way back and nothing that says trouble.
    let off = part(cx, "machines", 268, "connected", "idle", "this.spaces.machines = [];", &|v| {
        v.insert("machines".into(), json!([{"name":null,"layout":"ready","connected":true,"since":null,"off":false},{"name":"devbox","layout":"unavailable","connected":false,"since":1,"off":true}]));
        for list in ["spaces", "agents"] { v.insert(list.into(), json!([])); }
    });
    assert!(off.contains("machine-connect-devbox") && off.contains("text \"Disconnected\"") && !off.contains("away") && !off.contains("sheet-new-space-devbox"), "{off}");
    // Its heading lights up with round corners, like every other row.
    let head = off.lines().find(|line| line.contains("Str(\"machine-devbox\")")).unwrap();
    assert!(head.contains(".rounded[Number(7.0)]") && head.contains(":hover"), "{head}");
    let record = "Object.defineProperty(this.spaces, 'reconnecting', { value: { devbox: { busy: 0, error: 'cannot reach it' } } });";
    let failed = part(cx, "machines", 268, "unreachable", "idle", record, &|v| {
        v.insert("spaces".into(), json!([]));
        v.insert("agents".into(), json!([]));
    });
    order(&failed, &["\"machine-devbox\"", "text \"devbox\"", "text \"failed \u{b7}\"", "\"machine-connect-devbox\"", "\"machine-error-devbox\"", "text \"cannot reach it\""]);
    // Its box is there even when `apc machine ls` has not answered.
    let silent = part(cx, "machines", 268, "unreachable", "idle", "this.spaces.machines = [];", &|v| { v.insert("spaces".into(), json!([])); v.insert("agents".into(), json!([])); });
    assert!(silent.contains("\"machine-devbox\"") && silent.contains("away 2m"), "{silent}");
    // Folded: the same boxes as icons.
    let strip = tree(cx, 56, "connected", "working", "");
    order(&strip, &["\"machine-local\"", "\"space-s1\"", "\"agent-t1\"", "\"machine-devbox\"", "\"space-devbox/s1\"", "\"agent-devbox/t1\"", "\"sheet-new-space\"", "\"sheet-machines\""]);
    assert!(!strip.contains("text \"Spaces\""), "{strip}");
    // A closed box says that something in it needs you.
    let closed = tree(cx, 268, "connected", "blocked", "this.spaces.folded.add('devbox');");
    assert!(!closed.contains("\"agent-devbox/t1\"") && closed.contains("\"agent-t1\""), "{closed}");
    assert!(closed[closed.find("\"machine-devbox\"").unwrap()..].contains("text \"!\""), "{closed}");
}

/// A mod's localStorage write lands on the executor; one that lands after the
/// staged folder's drop recreates it, and the folder outlives the test.
#[gpui::test]
fn a_described_mod_leaves_no_folder_behind(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let path = staged.0.clone();
    describe(cx, &staged, "mods/agents", true, props(), updates("current", "current"), None).unwrap();
    drop(staged);
    cx.run_until_parked();
    assert!(!path.exists(), "left behind: {:?}", std::fs::read_dir(&path).map(|d| d.flatten().map(|e| e.file_name()).collect::<Vec<_>>()));
}

/// The sidebar's Settings row carries a dot only when a newer Apollo is out
/// (`app.ready` is always null now: nothing is downloaded).
#[gpui::test]
fn settings_row_dots_a_newer_release(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let mut p = props();
    p["footer"] = json!(true);
    let quiet = describe(cx, &staged, "mods/workspace-chrome", true, p.clone(), updates("current", "current"), None).unwrap();
    let out = describe(cx, &staged, "mods/workspace-chrome", true, p, updates("latest", "current"), None).unwrap();
    assert!(quiet.contains("settings") && out.contains("settings"), "{quiet}");
    let dots = |tree: &str| tree.matches(".rounded_full").count();
    assert_eq!(dots(&out), dots(&quiet) + 1, "a newer release adds one dot:\n{quiet}\n---\n{out}");
}

#[gpui::test]
fn brand_leaves_room_for_macos_traffic_lights_only_outside_full_screen(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for (fullscreen, inset) in [(false, true), (true, false)] {
        let mut values = fixture(true, props(), updates("current", "current"));
        values.insert("window".into(), json!({"platform":"macos","titlebar":"none","fullscreen":fullscreen,"buttons":false}));
        let tree = describe_with_values(cx, &staged, "mods/workspace-chrome", values, None).unwrap();
        let root = tree.lines().next().unwrap();
        assert_eq!(root.contains(".pl[Number(76.0)]"), inset, "fullscreen={fullscreen}: {tree}");
    }
}

#[gpui::test]
fn tabs_leave_room_for_macos_traffic_lights(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for (platform, titlebar, fullscreen, width, lights, zoom, expected) in [
        ("macos", "none", false, 44, true, 1.0, 32),
        ("macos", "none", false, 44, true, 0.5, 108),
        ("macos", "none", false, 44, true, 2.0, 10),
        ("macos", "none", false, 60, true, 1.0, 16),
        ("macos", "none", false, 76, true, 1.0, 10),
        ("macos", "none", false, 268, true, 1.0, 10),
        ("macos", "none", true, 44, true, 1.0, 10),
        ("macos", "system", false, 44, true, 1.0, 10),
        ("macos", "none", false, 44, false, 1.0, 10),
        ("linux", "none", false, 44, true, 1.0, 10),
        ("windows", "none", false, 44, true, 1.0, 10),
    ] {
        let mut values = fixture(true, props(), updates("current", "current"));
        values.insert("window".into(), json!({"platform":platform,"titlebar":titlebar,"fullscreen":fullscreen,"buttons":false}));
        values.get_mut("settings").unwrap()["zoom"] = json!(zoom);
        let layout = values.get_mut("layout").unwrap();
        layout["children"][0]["size"]["px"] = json!(width);
        if !lights {
            layout.as_object_mut().unwrap().remove("traffic_lights");
        }
        let tree = describe_with_values(cx, &staged, "mods/tabs", values, None).unwrap();
        let root = tree.lines().next().unwrap();
        assert!(root.contains(&format!(".pl[Number({expected}.0)]")), "{platform}/{titlebar}/{fullscreen}/{width}/{lights}: {tree}");
        assert!(tree.contains("tab-tab1"), "first tab must remain visible: {tree}");
    }
}

/// The macOS window buttons keep their size when the rest gets smaller.
#[gpui::test]
fn nothing_is_drawn_under_macos_window_buttons_at_a_small_zoom(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for (platform, fullscreen, zoom, inset, narrow_toggle) in [("macos", false, 1.0, "74", true), ("macos", false, 0.5, "154", false), ("macos", true, 0.5, "", true), ("linux", false, 0.5, "", true)] {
        let mut values = fixture(true, json!({"part":"top"}), updates("current", "current"));
        values.insert("window".into(), json!({"platform":platform,"titlebar":"none","fullscreen":fullscreen,"buttons":false}));
        values.get_mut("settings").unwrap()["zoom"] = json!(zoom);
        for (width, toggle) in [(268, true), (120, narrow_toggle)] {
            values.get_mut("layout").unwrap()["children"][0]["size"]["px"] = json!(width);
            let tree = describe_with_values(cx, &staged, "mods/sheet-side", values.clone(), None).unwrap();
            assert_eq!(tree.contains("sheet-sidebar-toggle"), toggle, "{platform} {fullscreen} {zoom} {width}: {tree}");
            // Always in one of the two rows, and never in both.
            let tabs = describe_with_values(cx, &staged, "mods/sheet-tabs", values.clone(), None).unwrap();
            assert_eq!(tabs.contains("restore-sidebar"), !toggle, "{platform} {fullscreen} {zoom} {width}: {tabs}");
            assert_eq!(tabs.contains("Fold sidebar"), !toggle, "{tabs}");
        }
        values.get_mut("layout").unwrap()["traffic_lights"] = json!([16, 18]);
        let tree = describe_with_values(cx, &staged, "mods/terminals-bar", values, None).unwrap();
        let root = tree.lines().next().unwrap();
        assert_eq!(root.contains(".pl["), !inset.is_empty(), "{root}");
        assert!(root.contains(&format!(".pl[Number({inset}.0)]")) || inset.is_empty(), "{platform} {zoom}: {root}");
    }
}

#[gpui::test]
fn apollo_tabs_keep_window_controls_and_the_active_tab_in_narrow_windows(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for platform in ["linux", "windows"] {
        for (width, sidebar, panels) in [(640, 268, true), (530, 268, false), (420, 268, false), (420, 44, true)] {
            let mut values = fixture(true, props(), updates("current", "current"));
            values.insert("checking".into(), json!(true));
            values.insert("window".into(), json!({"platform":platform,"buttons":true,"maximized":true}));
            values.get_mut("settings").unwrap()["zoom"] = json!(1.6);
            values.get_mut("layout").unwrap()["children"][0]["size"]["px"] = json!(sidebar);
            let setup = format!("this.rowWidth = {} * 1.6;", width - sidebar);
            let tree = describe_with_values(cx, &staged, "mods/sheet-tabs", values, Some(&setup)).unwrap();
            for visible in ["tab-tab1", "tab-new", "win-min.svg", "win-restore.svg", "win-close.svg"] {
                assert!(tree.contains(visible), "{platform}, {width}, {sidebar}: {tree}");
            }
            assert_eq!(tree.contains("mods/files/file.svg"), panels, "{tree}");
            assert_eq!(tree.contains("mods/changes/changes.svg"), panels, "{tree}");
        }
    }
}

#[gpui::test]
fn apollo_tabs_clear_the_native_traffic_lights_on_a_rail(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for (fullscreen, sidebar, inset) in [(false, 44, 32), (false, 268, 11), (true, 44, 11)] {
        let mut values = fixture(true, props(), updates("current", "current"));
        values.insert("checking".into(), json!(true));
        values.insert("window".into(), json!({"platform":"macos","titlebar":"none","fullscreen":fullscreen,"buttons":false}));
        values.get_mut("layout").unwrap()["children"][0]["size"]["px"] = json!(sidebar);
        let tree = describe_with_values(cx, &staged, "mods/sheet-tabs", values, None).unwrap();
        assert!(tree.lines().next().unwrap().contains(&format!(".pl[Number({inset}.0)]")), "{tree}");
        assert!(!tree.contains("mods/tabs/win-"), "{tree}");
    }
}

#[gpui::test]
fn windows_tab_buttons_use_matching_vector_icons(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for platform in ["windows", "linux"] {
        for maximized in [false, true] {
            let mut values = fixture(true, props(), updates("current", "current"));
            values.insert("window".into(), json!({"platform":platform,"buttons":true,"maximized":maximized}));
            let tree = describe_with_values(cx, &staged, "mods/tabs", values, None).unwrap();
            if platform == "windows" {
                for icon in ["win-min.svg", if maximized { "win-restore.svg" } else { "win-max.svg" }, "win-close.svg"] {
                    assert!(tree.contains(icon), "missing {icon}: {tree}");
                }
            } else {
                assert!(!tree.contains("mods/tabs/win-"), "{tree}");
                assert!(tree.contains("mods/pane/close.svg"), "{tree}");
            }
        }
    }
}

#[gpui::test]
fn font_pickers_contain_scroll_on_the_wrapper(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for which in ["font", "ui_font"] {
        let mut p = props();
        p["section"] = json!("look");
        let tree = describe(
            cx, &staged, "frame/settings", true, p, updates("current", "current"),
            Some(&format!("this.picking = '{which}';")),
        ).unwrap();
        let scroll = tree.lines().find(|line| line.contains(&format!("st-fl-{which}"))).unwrap();
        assert!(scroll.contains("overflow_y_scrollbar"), "{tree}");
        assert!(!scroll.contains("on_scroll_wheel"), "the native scroller must receive the event: {tree}");
        assert_eq!(tree.matches("on_scroll_wheel").count(), 1, "the wrapper must stop scroll chaining: {tree}");
    }
}

struct RootedView(gpui::Entity<apollo_shell::ShellRoot>);
impl gpui::Render for RootedView {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        self.0.clone()
    }
}

#[gpui::test]
fn a_mod_hears_a_pinch_only_over_its_element(cx: &mut TestAppContext) {
    use gpui::{Modifiers, PinchEvent, TouchPhase, VisualTestContext, point, px};

    cx.update(apollo_shell::init);
    let staged = Staged::new();
    std::fs::write(staged.0.join("main.js"), r#"
import { View, div } from "gpui-kit";
import { v_flex } from "gpui-base";
export default class Demo extends View {
  init() { this.log = []; }
  render() {
    return v_flex().w(300).h(200)
      .child(div().w(100).h(50).on_pinch((event, cx) => {
        this.log.push(`${event.delta}:${event.touch_phase}:${event.local_position.x}:${event.modifiers.platform}`);
        cx.notify();
      }))
      .child(div().child(`log=${this.log.join(" ")}`));
  }
}
"#).unwrap();
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|window, cx| {
        RootedView(runtime.try_load(&staged.0, window, cx).unwrap())
    });
    let mut context = VisualTestContext::from_window(window.into(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    let view: gpui::Entity<apollo_shell::ScriptView> = window
        .root(&mut context)
        .unwrap()
        .read_with(&context, |root, cx| root.0.read(cx).content().clone().downcast().unwrap());

    let pinch = |x: f32, delta: f32, phase: TouchPhase, platform: bool| PinchEvent {
        position: point(px(x), px(20.)),
        delta,
        modifiers: Modifiers { platform, ..Modifiers::default() },
        phase,
    };
    // A hitbox counts as hovered only once the last input is the pointer.
    context.simulate_mouse_move(point(px(20.), px(20.)), None, Modifiers::default());
    context.simulate_event(pinch(20., 0.5, TouchPhase::Moved, true));
    // Outside the element: GPUI only calls the listener on its hitbox.
    context.simulate_event(pinch(250., 0.25, TouchPhase::Moved, false));
    context.simulate_event(pinch(30., -0.25, TouchPhase::Ended, false));
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = context.update(|_, cx| {
        view.read(cx).snapshot().map(apollo_shell::RenderSnapshot::debug_tree).unwrap_or_default()
    });
    assert!(tree.contains("log=0.5:moved:20:true -0.25:ended:30:false"), "{tree}");
}

#[gpui::test]
fn a_mod_hears_mouse_back_and_forward_buttons(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, NavigationDirection, VisualTestContext, point, px};

    cx.update(apollo_shell::init);
    let staged = Staged::new();
    std::fs::write(staged.0.join("main.js"), r#"
import { View, div } from "gpui-kit";
import { v_flex, h_flex, Popover } from "gpui-base";
export default class Demo extends View {
  init() { this.log = []; }
  render() {
    return v_flex().w(300).h(200)
      .child(
        h_flex()
          .child(
            div().id("target").w(100).h(50)
              .on_mouse_down("back", (event, cx) => {
                this.log.push(`down:${event.button}`);
                cx.notify();
              })
              .on_mouse_up("back", (event, cx) => {
                this.log.push(`up:${event.button}`);
                cx.notify();
              })
              .on_mouse_down("forward", (event, cx) => {
                this.log.push(`down:${event.button}`);
                cx.notify();
              })
              .on_mouse_up("forward", (event, cx) => {
                this.log.push(`up:${event.button}`);
                cx.notify();
              })
              .on_mouse_down_out((event, cx) => {
                this.log.push(`out:${event.button}`);
                cx.notify();
              }),
          )
          .child(
            Popover.new("nav-pop")
              .mouse_button("back")
              .on_open_change((open, cx) => {
                this.log.push(`pop:${open}`);
                cx.notify();
              })
              .trigger(div().id("pop-trigger").w(100).h(50).child("trigger"))
              .content(div().child("pop-opened")),
          ),
      )
      .child(div().child(`log=${this.log.join(" ")}`));
  }
}
"#).unwrap();
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|window, cx| {
        RootedView(runtime.try_load(&staged.0, window, cx).unwrap())
    });
    let mut context = VisualTestContext::from_window(window.into(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    let view: gpui::Entity<apollo_shell::ScriptView> = window
        .root(&mut context)
        .unwrap()
        .read_with(&context, |root, cx| root.0.read(cx).content().clone().downcast().unwrap());

    let inside = point(px(20.), px(20.));
    let pop_trigger = point(px(140.), px(20.));
    let outside = point(px(260.), px(20.));
    let back = MouseButton::Navigate(NavigationDirection::Back);
    let forward = MouseButton::Navigate(NavigationDirection::Forward);

    context.simulate_mouse_move(inside, None, Modifiers::default());
    context.simulate_mouse_down(inside, MouseButton::Left, Modifiers::default());
    context.simulate_mouse_up(inside, MouseButton::Left, Modifiers::default());
    context.simulate_mouse_down(inside, back, Modifiers::default());
    context.simulate_mouse_up(inside, back, Modifiers::default());
    context.simulate_mouse_down(inside, forward, Modifiers::default());
    context.simulate_mouse_up(inside, forward, Modifiers::default());
    context.simulate_mouse_down(outside, back, Modifiers::default());
    context.simulate_mouse_up(outside, back, Modifiers::default());
    context.simulate_mouse_down(outside, forward, Modifiers::default());
    context.simulate_mouse_up(outside, forward, Modifiers::default());
    // Left press on a back-button popover trigger must not open it; back press opens it.
    context.simulate_mouse_down(pop_trigger, MouseButton::Left, Modifiers::default());
    context.simulate_mouse_up(pop_trigger, MouseButton::Left, Modifiers::default());
    context.simulate_mouse_down(pop_trigger, back, Modifiers::default());
    context.simulate_mouse_up(pop_trigger, back, Modifiers::default());
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = context.update(|_, cx| {
        view.read(cx).snapshot().map(apollo_shell::RenderSnapshot::debug_tree).unwrap_or_default()
    });
    assert!(
        tree.contains(
            "log=down:back up:back down:forward up:forward out:back out:forward out:left out:back pop:true"
        ),
        "expected back/forward handlers, on_mouse_down_out buttons, and back-button popover: {tree}"
    );
}

#[gpui::test]
fn a_mod_reads_a_text_view_selection_once_it_settles(cx: &mut TestAppContext) {
    use gpui::{
        Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, VisualTestContext, point, px,
    };

    cx.update(apollo_shell::init);
    let staged = Staged::new();
    std::fs::write(staged.0.join("main.js"), r#"
import { View, div } from "gpui-kit";
import { TextView, v_flex } from "gpui-base";
export default class Demo extends View {
  init() { this.log = []; this.word = "**wörld**"; }
  render() {
    const view = (id, text) => div().h(40).child(TextView.markdown(id, text).selectable(true)
      .on_selection_change((s, cx) => {
        this.log.push(s ? `${s.text}:${text.slice(s.range.start, s.range.end)}:${s.position ? "at" : "-"}` : "null");
        if (s && id === "word") this.word = "replacement";
        cx.notify();
      }));
    return v_flex().w(300).h(200)
      .child(view("drag", "😀 héllo **wörld**"))
      .child(view("word", this.word))
      .child(div().child(`log=${this.log.join(" ")}`));
  }
}
"#).unwrap();
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|window, cx| {
        RootedView(runtime.try_load(&staged.0, window, cx).unwrap())
    });
    let mut context = VisualTestContext::from_window(window.into(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    let view: gpui::Entity<apollo_shell::ScriptView> = window
        .root(&mut context)
        .unwrap()
        .read_with(&context, |root, cx| root.0.read(cx).content().clone().downcast().unwrap());
    let settle = |context: &mut VisualTestContext| {
        context.run_until_parked();
        context.update(|window, cx| window.draw(cx).clear(cx));
        context.run_until_parked();
    };
    let press = |context: &mut VisualTestContext, x: f32, y: f32, click_count: usize| {
        let position = point(px(x), px(y));
        let modifiers = Modifiers::default();
        context.simulate_event(MouseDownEvent { button: MouseButton::Left, position, modifiers, click_count, first_mouse: false });
        context.simulate_event(MouseUpEvent { button: MouseButton::Left, position, modifiers, click_count });
        settle(context);
    };

    let snapshot = |context: &VisualTestContext| {
        view.read_with(context, |view, _| {
            view.snapshot().map(apollo_shell::RenderSnapshot::debug_tree).unwrap_or_default()
        })
    };

    // A drag reports on release, with offsets into the Markdown it came from.
    context.simulate_mouse_down(point(px(1.), px(8.)), MouseButton::Left, Modifiers::default());
    context.simulate_mouse_move(point(px(290.), px(8.)), MouseButton::Left, Modifiers::default());
    settle(&mut context);
    let tree = snapshot(&context);
    assert!(tree.contains("log=\""), "{tree}");
    context.simulate_mouse_up(point(px(290.), px(8.)), MouseButton::Left, Modifiers::default());
    settle(&mut context);
    let (copy, select_all) = if cfg!(target_os = "macos") {
        ("cmd-c", "cmd-a")
    } else {
        ("ctrl-c", "ctrl-a")
    };
    let copied_text = |context: &mut VisualTestContext| {
        context.simulate_keystrokes(copy);
        context.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap())
    };
    assert_eq!(copied_text(&mut context), "😀 héllo wörld");
    context.simulate_keystrokes(select_all);
    settle(&mut context);
    assert_eq!(copied_text(&mut context), "😀 héllo wörld");
    // Clicking away clears the selection once.
    press(&mut context, 250., 150., 1);
    press(&mut context, 250., 150., 1);
    // The double-click reports a word. The handler replaces that TextView's
    // source, which also clears its selection without a pointer event.
    press(&mut context, 5., 48., 2);
    settle(&mut context);
    let tree = snapshot(&context);
    // The source range ends at the last selected character, before the `**`.
    assert!(
        tree.contains("log=😀 héllo wörld:😀 héllo **wörld:at 😀 héllo wörld:😀 héllo **wörld**:- null wörld:wörld:at null\""),
        "{tree}"
    );
}

#[gpui::test]
fn a_mod_can_show_literal_html_in_a_markdown_text_view(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, VisualTestContext, point, px};
    use gpui_base::TextSelection;

    cx.update(apollo_shell::init);
    let staged = Staged::new();
    std::fs::write(staged.0.join("main.js"), r#"
import { View, div } from "gpui-kit";
import { TextView, v_flex } from "gpui-base";
export default class Demo extends View {
  init() { this.mode = 0; }
  render() {
    const source = 'hello <b>bold</b> <span title="*a* &amp;">text</span>\n\n<div>\n*b* &amp;\n</div>';
    const text = TextView.markdown("text", source).selectable(true);
    if (this.mode !== 2) text.raw_html(this.mode === 1);
    return v_flex().w(600)
      .child(div().h(40).child("Next").on_click((_, cx) => {
        this.mode = (this.mode + 1) % 3;
        cx.notify();
      }))
      .child(text);
  }
}
"#).unwrap();
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|window, cx| {
        RootedView(runtime.try_load(&staged.0, window, cx).unwrap())
    });
    let mut context = VisualTestContext::from_window(window.into(), cx);
    let click = |context: &mut VisualTestContext, y| {
        let position = point(px(8.), px(y));
        context.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
        context.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    };
    let select_all = if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" };

    for literal in [true, false, false, true] {
        context.run_until_parked();
        context.update(|window, cx| window.draw(cx).clear(cx));
        click(&mut context, 48.);
        context.simulate_keystrokes(select_all);
        let text = context.update(|window, cx| TextSelection::selected_text(window, cx));
        if literal {
            assert!(text.contains(r#"hello <b>bold</b> <span title="*a* &amp;">text</span>"#), "{text:?}");
            assert!(text.contains("<div>\n*b* &amp;\n</div>"), "{text:?}");
        } else {
            assert!(text.contains("hello bold text"), "{text:?}");
            assert!(!text.contains("<div>"), "{text:?}");
        }
        click(&mut context, 20.);
    }
}

#[gpui::test]
fn a_mod_highlights_a_markdown_source_range(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, VisualTestContext, point, px};

    cx.update(apollo_shell::init);
    let staged = Staged::new();
    std::fs::write(staged.0.join("main.js"), r##"
import { View, div } from "gpui-kit";
import { TextView, v_flex } from "gpui-base";
export default class Demo extends View {
  init() { this.step = 0; }
  render() {
    const match = "**café**";
    const source = `${this.step ? "😀 prefix" : "😀"} ${match} tail`;
    const start = source.indexOf(match);
    const text = TextView.markdown("text", source);
    if (this.step < 2) text.highlight_range(start, start + match.length, "#be3784");
    return v_flex().w(400)
      .child(div().h(40).child(text))
      .child(div().h(40).child("Next").on_click((_, cx) => {
        this.step++;
        cx.notify();
      }));
  }
}
"##).unwrap();
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|window, cx| {
        RootedView(runtime.try_load(&staged.0, window, cx).unwrap())
    });
    let mut context = VisualTestContext::from_window(window.into(), cx);
    let painted = |context: &mut VisualTestContext| {
        context.run_until_parked();
        context.update(|window, cx| {
            window.draw(cx).clear(cx);
            let color: gpui::Background = gpui::rgb(0xbe3784).into();
            window.painted_quads().into_iter()
                .filter_map(|quad| (quad.background == color).then_some(quad.bounds))
                .collect::<Vec<_>>()
        })
    };
    let next = |context: &mut VisualTestContext| {
        let pos = point(px(8.), px(55.));
        context.simulate_mouse_down(pos, MouseButton::Left, Modifiers::default());
        context.simulate_mouse_up(pos, MouseButton::Left, Modifiers::default());
    };

    let initial = painted(&mut context);
    let [initial] = initial.as_slice() else {
        panic!("expected a highlight for café: {initial:?}");
    };
    next(&mut context);
    let moved = painted(&mut context);
    let [moved] = moved.as_slice() else {
        panic!("expected the highlight to move with café: {moved:?}");
    };
    assert!(moved.left() > initial.left());
    let width_delta = (moved.size.width - initial.size.width).as_f32().abs();
    assert!(width_delta <= 1.0, "highlight width changed: {initial:?} → {moved:?}");
    next(&mut context);
    assert!(painted(&mut context).is_empty());
}

#[gpui::test]
fn theme_tiles_show_the_full_name_on_hover(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let long = "catppuccin-macchiato";
    let mut p = props();
    p["section"] = json!("look");
    let mut values = fixture(true, p, updates("current", "current"));
    let theme = values["theme"].clone();
    values.insert("themes".into(), json!([{ "name": long, "light": false, "colors": theme }]));
    let mut settings = values["settings"].clone();
    settings["theme_dark"] = json!(long);
    values.insert("settings".into(), settings);
    let tree = describe_with_values(cx, &staged, "frame/settings", values, None).unwrap();
    let tile = tree.lines().find(|l| l.contains(&format!("st-t-{long}"))).unwrap();
    assert!(tile.contains(":tooltip[Str(\"Catppuccin Macchiato\")]"), "the tooltip should show the full title-cased theme name: {tile}");
}

#[gpui::test]
fn settings_lists_agents_with_a_toggle_and_installs_the_missing_ones(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let mut p = props();
    p["section"] = json!("agents");
    let setup = r#"this.person = { hidden_agents: ["pi"] };
        const agent = (key, installed, install) => ({ key, name: key.toUpperCase(), icon: `icons/${key}.svg`, tint: true, run: [key], installed, install });
        this.agentList = [agent("claude", true), agent("codex", false, { command: "curl codex | sh", argv: ["sh"] }), agent("pi", false)];
        this.agentsChecked = true;"#;
    let tree = describe(cx, &staged, "frame/settings", true, p, updates("current", "current"), Some(setup)).unwrap();
    for shown in ["st-s-agents", "st-agent-claude", "st-agent-codex", "st-agent-pi", "st-install-codex", "curl codex | sh"] {
        assert!(tree.contains(shown), "{shown}: {tree}");
    }
    assert!(!tree.contains("st-install-claude") && !tree.contains("st-install-pi"), "{tree}");
}

#[gpui::test]
fn confirm_dialog_background_follows_the_frame_corners(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let mut p = props();
    p["title"] = json!("Close space?");
    p["command"] = json!({"name": "space.close", "args": {"id": "s1"}});
    let tree = describe(cx, &staged, "mods/confirm", true, p, updates("current", "current"), None).unwrap();
    let root = tree.lines().find(|l| l.contains(":id[Str(\"confirm\")]")).unwrap();
    assert!(root.contains(".rounded[Number(8.0)]"), "the dialog background must follow the frame's corners: {root}");
}

/// What closing a space does to each program, on each machine.
#[gpui::test]
fn the_question_before_a_close_names_what_ends_and_what_runs_on(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let many: Vec<_> = (10..20).map(|n| format!("t{n}")).collect();
    let mut p = props();
    for (key, value) in [("title", json!("Close Shop?")), ("command", json!({"name": "space.close", "args": {"id": "s1"}})), ("changed", json!(true)), ("starts", json!(1)),
        ("groups", json!([{"title":"These end now","tone":"blocked","programs":["t1"]}, {"title":"These run on","tone":"foreground","programs":["devbox/t1"]}, {"title":"More","tone":"foreground","programs":many}]))] { p[key] = value; }
    let mut values = fixture(true, p, updates("current", "current"));
    let program = json!({"key":"pi","name":"Pi","icon":null,"tint":true,"agent":true});
    let agent = |address: &str, name: &str| json!({"address":address,"status":"blocked","program":program,"names":{"short":name}});
    values.insert("agents".into(), json!([agent("t1", "Fix the login"), agent("devbox/t1", "Orders API")]));
    values.insert("terminals".into(), json!([]));
    values.insert("machines".into(), json!([{"name":null,"connected":true},{"name":"devbox","connected":false}]));
    let tree = describe_with_values(cx, &staged, "mods/confirm", values, None).unwrap();
    for text in ["Close Shop?", "Something changed meanwhile. Please look again.", "Close Shop", "These end now", "Fix the login", "Needs you", "This computer", "and 1 that is only just starting", "These run on", "Orders API", "Needed you", "devbox", "t10", "t19"] {
        assert!(tree.contains(&format!("text \"{text}\"")), "{text}: {tree}");
    }
}

#[gpui::test]
fn pane_header_divider_faces_the_terminal(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for (position, reveal) in [("bottom", "always"), ("top", "always"), ("", "always"), ("bottom", "hover"), ("top", "hover")] {
        let mut values = fixture(true, props(), updates("current", "current"));
        values.insert("layout".into(), json!({
            "id": "root", "type": "column", "children": [
                {"id": "hidden", "type": "block", "hidden": true,
                 "content": {"tab": "active", "pane": {"header": {"position": "bottom"}}}},
                {"id": "stack", "type": "stack", "active": "shown", "children": [
                    {"id": "inactive", "type": "block",
                     "content": {"tab": "active", "pane": {"header": {"position": "bottom"}}}},
                    {"id": "shown", "type": "block",
                     "content": {"tab": "active", "pane": {"header": {"position": position, "reveal": reveal}}}}
                ]}
            ]
        }));
        if position.is_empty() {
            values.get_mut("layout").unwrap()["children"][1]["children"][1]["content"]["pane"]["header"].as_object_mut().unwrap().remove("position");
        }
        let tree = describe_with_values(cx, &staged, "mods/pane", values, None).unwrap();
        let head = tree.lines().find(|l| l.contains("pane-head-")).unwrap();
        let (edge, outside) = if position == "bottom" { ("t", "b") } else { ("b", "t") };
        assert!(head.contains(&format!(".border_{edge}[Number(1.0)]")), "{position}: {head}");
        assert!(!head.contains(&format!(".border_{outside}[")), "{position}: {head}");
    }
}

#[gpui::test]
fn check_materializes_retained_elements_in_a_rendered_view(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for body in [
        "v_flex().h(400).child(v_virtual_list('rows', 0, 28, (i) => 'a', () => { throw new Error('deferred rows ran'); }))",
        "v_flex().h(400).child(v_virtual_list('rows', 1, 28, (i) => 'a', () => { throw new Error('deferred rows ran'); }))",
        "div().w(100).h(50).left(10).transition('left', 200)",
        "div().w(100).h(50).transition('width', 200)",
        "div().w(100).h(50).left(10).spring('left')",
        "div().opacity(0.5).transition('opacity', 200)",
    ] {
        std::fs::write(staged.0.join("main.js"), format!(
            "import {{ View, div }} from 'gpui-kit'; import {{ v_flex, v_virtual_list }} from 'gpui-base'; export default class Demo extends View {{ render() {{ return {body}; }} }}"
        )).unwrap();
        let runtime = ShellRuntime::new_isolated().unwrap();
        let window = cx.add_window(|_, _| Empty);
        let description = window.update(cx, |_, window, cx| runtime.check(&staged.0, window, cx)).unwrap().unwrap();
        assert!(!description.is_empty(), "{body}");
        gpui::AnyWindowHandle::from(window).update(cx, |_, window, _| window.remove_window()).unwrap();
    }
}

#[gpui::test]
fn long_space_names_use_the_sidebar_width(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let name = "quarterly infrastructure cost review";
    let mut values = fixture(true, props(), updates("current", "current"));
    let spaces = values.get_mut("spaces").unwrap().as_array_mut().unwrap();
    spaces[0]["name"] = json!(name);
    // A worktree of the first space's repo, drawn nested under it.
    spaces.insert(1, json!({"id":"s3","index":2,"name":"portal rewrite","folder":"/fixture/portal","machine":null,"branch":null,"active":false,"status":"idle","tabs":[]}));
    // The remote space is on main in a repo named after it: its tail has nothing to show.
    let git = "this.git[JSON.stringify([null, '/fixture/project'])] = { name: 'apollo', branch: 'feature/rate-limiting', ahead: 0, behind: 0, repo: JSON.stringify([null, '/fixture/project/.git']), linked: false };
        this.git[JSON.stringify([null, '/fixture/portal'])] = { name: 'apollo', branch: 'portal-rewrite', ahead: 0, behind: 0, repo: JSON.stringify([null, '/fixture/project/.git']), linked: true };
        this.git[JSON.stringify(['remote', '/remote/project'])] = { name: 'remote', branch: 'main', ahead: 0, behind: 0, repo: JSON.stringify(['remote', '/remote/project/.git']), linked: false };";
    let tree = describe_with_values(cx, &staged, "mods/spaces", values, Some(git)).unwrap();
    let lines: Vec<&str> = tree.lines().collect();
    let text = lines.iter().position(|l| l.contains(&format!("text {name:?}"))).unwrap();
    let label = lines[text - 1];
    assert!(!label.contains(".max_w"), "a wider sidebar must show more of the name: {label}");
    assert!(!label.contains(".flex_shrink[Number(0.0)]"), "the name must give way when the row is full: {label}");
    assert!(label.contains(".min_w[Number(48.0)]"), "the name shrinks, but a short one stays readable: {label}");
    let tail = lines[text + 1..].iter().find(|l| l.contains(".justify_end")).unwrap();
    assert!(tail.contains(".flex_auto") && !tail.contains(".flex_1"), "the git tail must start from its text's width, so both sides give way in proportion: {tail}");
    assert!(tail.contains(".min_w[Number(48.0)]"), "the git tail shrinks, but a short one stays readable: {tail}");
    let remote = lines.iter().position(|l| l.contains("text \"Remote\"")).unwrap();
    let empty = lines[remote + 1..].iter().find(|l| l.contains(".justify_end")).unwrap();
    assert!(empty.contains(".min_w[Number(0.0)]"), "an empty git tail must not take room from the name: {empty}");
    let icon = lines.iter().find(|l| l.contains("branch.svg")).expect("the worktree space is nested");
    assert!(icon.contains(".flex_none"), "a worktree's icon keeps its size while the name gives way: {icon}");
}

#[gpui::test]
fn rebuilt_machine_offers_connect_only_for_identity_mismatch(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for (state, why, offered) in [
        ("unreachable", "a different core answers there (\"new-id\")", true),
        ("unreachable", "connection refused", false),
        ("unreachable", "a different core answers there", false),
        ("connected", "a different core answers there (\"new-id\")", false),
    ] {
        let setup = format!(
            "this.machines = [{{name:'cloud', state:{}, why:{}, target:'host'}}]; this.folded.add('cloud');",
            json!(state), json!(why)
        );
        let tree = describe(cx, &staged, "mods/spaces", false, props(), updates("current", "current"), Some(&setup)).unwrap();
        assert_eq!(tree.contains("machine-connect-cloud"), offered, "{state}/{why}: {tree}");
        assert_eq!(tree.contains("rebuilt ·"), offered, "{tree}");
        assert_eq!(tree.contains("This machine was rebuilt or replaced. Click to connect to the new one."), offered, "{tree}");
        assert!(!tree.contains("machine-reconnect-"), "reconnect belongs in the machine row: {tree}");
    }
}

#[gpui::test]
fn machine_logout_warning_tracks_current_remote_state(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for state in ["false", "true", "null", "undefined"] {
        let setup = format!("this.tab = 'ssh'; this.hosts = []; this.added = [{{name:'cloud', target:'host', keeps_running_after_logout:{state}, logout_linger_user:'-alice'}}];");
        let tree = describe(cx, &staged, "mods/machine-add", false, props(), updates("current", "current"), Some(&setup)).unwrap();
        assert_eq!(tree.contains("Agents on cloud stop when you disconnect"), state == "false", "{tree}");
        assert_eq!(tree.contains("ma-logout-copy-cloud"), state == "false", "{tree}");
        if state == "false" { assert!(tree.contains("sudo loginctl enable-linger -- -alice"), "{tree}"); }
        let setup = format!("this.machines = [{{name:'cloud', target:'host', state:'connected', keeps_running_after_logout:{state}}}];");
        let tree = describe(cx, &staged, "mods/spaces", false, props(), updates("current", "current"), Some(&setup)).unwrap();
        assert_eq!(tree.contains("machine-logout-cloud"), state == "false", "{tree}");
    }
}

#[gpui::test]
fn machine_picker_keeps_long_lists_scrollable(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let tree = describe(
        cx, &staged, "mods/machine-add", false, props(), updates("current", "current"),
        Some("this.tab = 'ssh'; this.hosts = Array.from({length: 30}, (_, i) => ({alias: `host-${i}`, aliases: []}));"),
    ).unwrap();
    let scroll = tree.lines().find(|line| line.contains("ma-hosts")).unwrap();
    assert!(scroll.contains("overflow_y_scroll") && !scroll.contains("overflow_y_scrollbar"), "{tree}");
    assert!(scroll.contains(".min_h[Number(0.0)]"), "{tree}");
    assert!(tree.contains("ma-row-host-29"), "{tree}");
    assert_eq!(tree.matches(".flex_none").count(), 60, "rows must not shrink into the viewport: {tree}");
}

#[gpui::test]
fn a_machine_without_the_core_is_offered_the_install_and_nothing_else_happens(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let calls = Rc::new(RefCell::new(Calls::default()));
    let policy = Policy::new().with_host_module(module(fixture(false, props(), updates("current", "current")), calls.clone())).unwrap();
    let root = staged.wrapper("mods/machine-add", "this.typed = 'host'; this.add('host', cx);");
    let window = cx.add_window(|_, _| Empty);
    let mut session = window.update(cx, |_, window, cx| {
        DescriptionSession::load(ShellRuntime::new_isolated().unwrap(), root, policy, window, cx).unwrap()
    }).unwrap();
    cx.run_until_parked();
    window.update(cx, |_, window, cx| {
        let tree = session.describe(window, cx).unwrap();
        for text in ["apollo-core isn't on host yet", "This puts version 0.1.23 in your home folder on host.", "Not now", "Install and add"] {
            assert!(tree.contains(text), "{text}: {tree}");
        }
        assert!(!tree.contains("apc machine add"), "no command to copy: {tree}");
        window.remove_window();
    }).unwrap();
    let calls = calls.borrow();
    // An install would be `apc run`, which the fixture does not expect.
    assert!(calls.unexpected.is_empty(), "{:?}", calls.unexpected);
    assert!(!calls.effects.iter().any(|(name, _)| name == "openOverlay" || name == "closeOverlay"), "it stays in the dialog");
}

#[gpui::test]
fn every_step_of_a_setup_draws_with_its_words_and_buttons(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let asking = |kind: &str, text: &str| json!({"at":"asking","screen":"s","again":false,"question":{"kind":kind,"text":text,"algorithm":"ED25519","fingerprint":"SHA256:abc"}});
    let password = "sam@lisbon's password:";
    for (step, login, shows, hides) in [
        (json!({"at":"connecting"}), false, vec!["Connecting to lisbon…", "Cancel"], vec!["ma-field", "Show terminal"]),
        (json!({"at":"signing"}), false, vec!["Signing in to lisbon…", "Show terminal"], vec!["ma-field"]),
        (json!({"at":"missing","outdated":true}), false, vec!["apollo-core on lisbon is too old", "Update and add"], vec!["Show terminal"]),
        (json!({"at":"installing"}), false, vec!["Installing apollo-core on lisbon…", "Connected", "Close"], vec!["Cancel", "Show terminal"]),
        (json!({"at":"installing","began":1}), false, vec!["Installing apollo-core on lisbon…", "Show terminal"], vec![]),
        (asking("trust", "?"), false, vec!["First time connecting to lisbon", "Compare this ED25519 fingerprint", "SHA256:abc", "Trust and connect"], vec!["ma-field"]),
        (asking("password", password), false, vec!["lisbon wants your password", "lisbon asks:", password, "ma-field", "Goes only to SSH. Apollo doesn't keep it.", "Sign in"], vec!["on this computer"]),
        (asking("code", "(sam@lisbon) Verification code:"), false, vec!["lisbon wants a code", "lisbon asks:"], vec!["on this computer"]),
        (asking("passphrase", "Enter passphrase for key '/k':"), false, vec!["Unlock your SSH key", "SSH on this computer asks:", "Unlock"], vec!["lisbon asks:"]),
        (asking("pin", "Enter PIN for K:"), false, vec!["Enter your security key's PIN", "SSH on this computer asks:"], vec!["lisbon asks:"]),
        (asking("touch", "Confirm user presence for key K"), false, vec!["Touch your security key"], vec!["ma-field"]),
        (json!({"at":"unknown","text":"1. Push\nOption (1-3):"}), false, vec!["lisbon needs an answer in the terminal", "Option (1-3):", "Answer in the terminal"], vec!["ma-field"]),
        (json!({"at":"by-hand"}), false, vec!["Signing in to lisbon in the terminal…"], vec!["ma-field"]),
        (json!({"at":"failed","during":"connect","title":"lisbon does not answer","hint":"Check."}), false, vec!["lisbon does not answer", "Back", "Try again"], vec!["ma-copy"]),
        (json!({"at":"failed","during":"connect","changed":true,"title":"The identity of lisbon has changed","hint":"H","command":"ssh-keygen -R lisbon"}), false, vec!["The identity of lisbon has changed", "ssh-keygen -R lisbon", "ma-copy"], vec!["Trust"]),
        (json!({"at":"failed","during":"install","title":"T","hint":"H","said":"No space left"}), false, vec!["No space left", "Connected"], vec!["ma-copy"]),
        (json!({"at":"ready","installed":true,"name":"lisbon"}), false, vec!["lisbon is ready", "Installed", "Add another", "Open a space there", "ma-back"], vec!["Done"]),
        (json!({"at":"ready","name":"lisbon"}), true, vec!["Sign in", "Signed in", "lisbon is ready", "Done", "Open a space there"], vec!["Add another", "ma-back"]),
    ] {
        // It opens on a machine the fixture knows; then the step is put in its place.
        let setup = format!("this.open('host', false, cx); this.watch.cancel(); const {{ setup }} = this.box; setup.cancel(); Object.assign(setup, {{ target: '{}', login: {login}, terminal: 't9', step: {step} }}); setup.began = setup.step.began; this.box.arrived();", if login { "lisbon" } else { "sam@lisbon" });
        let tree = describe(cx, &staged, "mods/machine-add", false, props(), updates("current", "current"), Some(&setup)).unwrap();
        for text in shows { assert!(tree.contains(text), "{step} lacks {text:?}: {tree}"); }
        for text in hides { assert!(!tree.contains(text), "{step} has {text:?}: {tree}"); }
    }
}

#[gpui::test]
fn a_machine_that_needs_a_login_has_a_sign_in_button_everywhere(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let machines = "this.machines = [{name:'cloud', state:'needs_login', target:'host'}];";
    for (dir, frame, setup, button) in [("mods/spaces", false, machines, "machine-login-cloud"), ("frame/welcome", true, "this.page = 2; this.machines = [{name:'cloud', state:'needs_login', target:'host'}];", "w-login-cloud")] {
        let tree = describe(cx, &staged, dir, frame, props(), updates("current", "current"), Some(setup)).unwrap();
        assert!(tree.contains(button) && tree.contains("Sign in") && tree.contains("Needs a login"), "{dir}: {tree}");
        assert!(!tree.contains("apc machine login"), "{dir}: {tree}");
    }
    // The bar over the live terminal, when the person answers there.
    let mut bar = props();
    (bar["part"], bar["name"]) = (json!("terminal"), json!("lisbon"));
    let tree = describe(cx, &staged, "mods/machine-add", false, bar, updates("current", "current"), None).unwrap();
    assert!(tree.contains("Answer lisbon here") && tree.contains("ma-terminal-close") && !tree.contains("Add a machine"), "{tree}");
    let mut toast = props();
    toast["body"] = json!("cloud needs login; run apc machine login cloud");
    let tree = describe(cx, &staged, "mods/toast", false, toast, updates("current", "current"), None).unwrap();
    assert!(tree.contains("cloud needs a login") && tree.contains("toast-login") && !tree.contains("apc machine login"), "{tree}");
}

#[gpui::test]
fn palette_lists_the_entries_mods_declare_in_their_mod_json(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let probe = staged.0.join("mods/probe");
    std::fs::create_dir_all(&probe).unwrap();
    std::fs::write(probe.join("main.js"), "export default () => null;").unwrap();
    std::fs::write(probe.join("mod.json"), r#"{"place":"none","palette":[{"title":"Probe entry","command":"mod.open","args":{"name":"probe"},"words":"zebra"}]}"#).unwrap();
    let mut values = fixture(true, props(), updates("current", "current"));
    values.insert("appHome".into(), json!(staged.0.to_string_lossy()));
    let calls = Rc::new(RefCell::new(Calls::default()));
    let home = staged.0.join("login-home");
    std::fs::create_dir(&home).unwrap();
    let policy = Policy::new()
        .with_storage_path(staged.0.join("store-palette.json"))
        .with_capabilities(capabilities_at(home, staged.0.clone(), true))
        .with_host_module(module(values, calls.clone())).unwrap();
    let root = staged.wrapper("frame/palette", "this.query = 'zebra';");
    let window = cx.add_window(|_, _| Empty);
    let mut session = window.update(cx, |_, window, cx| {
        DescriptionSession::load(ShellRuntime::new_isolated().unwrap(), root, policy, window, cx).unwrap()
    }).unwrap();
    cx.run_until_parked();
    window.update(cx, |_, window, cx| {
        let tree = session.describe(window, cx).unwrap();
        assert!(tree.contains("Probe entry"), "{tree}");
        window.remove_window();
    }).unwrap();
    cx.run_until_parked();
    assert!(calls.borrow().unexpected.is_empty(), "{:?}", calls.borrow().unexpected);
}

#[gpui::test]
fn option_key_settings_are_only_shown_on_macos(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for platform in ["linux", "windows", "macos"] {
        let mut p = props();
        p["section"] = json!("keyboard");
        let mut values = fixture(true, p, updates("current", "current"));
        values.insert("window".into(), json!({"platform":platform}));
        let tree = describe_with_values(cx, &staged, "frame/settings", values, None).unwrap();
        for value in ["auto", "on", "off", "left", "right"] {
            assert_eq!(tree.contains(&format!("st-option-{value}")), platform == "macos", "{platform}: {tree}");
        }
        assert_eq!(tree.contains("st-s-keyboard"), platform == "macos", "{platform}: {tree}");
    }
}

#[gpui::test]
fn settings_sections_and_updates(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let start = Instant::now();
    let staged = Staged::new();
    for section in ["look", "alerts", "updates"] {
        let mut p = props();
        p["section"] = json!(section);
        describe(cx, &staged, "frame/settings", true, p, updates("current", "current"), None).unwrap();
    }
    for app in ["source", "current", "latest"] {
        for core in ["current", "ready", "error", "managed", "updating"] {
            let mut p = props();
            p["section"] = json!("updates");
            let tree = describe(cx, &staged, "frame/settings", true, p, updates(app, core), None)
                .unwrap_or_else(|e| panic!("updates/{app}/{core}: {e:#}"));
            assert_eq!(tree.matches("st-check-updates").count(), usize::from(app != "source"), "{tree}");
            assert!(tree.contains("apollo-core") && tree.contains("0.1.5"), "{app}/{core}: {tree}");
            assert!(tree.contains("st-app-update") && tree.contains("Releases"), "{app}/{core}: {tree}");
            assert_eq!(tree.contains("Apollo 0.1.1 is out"), app == "latest", "{app}/{core}: {tree}");
            assert_eq!(tree.contains("st-core-update"), core == "ready", "{app}/{core}: {tree}");
            assert_eq!(tree.contains("st-core-retry"), core == "error", "{app}/{core}: {tree}");
            assert!(!tree.contains("Restart to update") && !tree.contains("st-app-download"), "{tree}");
        }
    }
    for (checking, checked, asked) in [
        (false, None, false), (false, None, true),
        (true, None, false), (true, None, true),
        (true, Some(1700000000u64), false), (true, Some(1700000000), true),
        (false, Some(1700000000), false), (false, Some(1700000000), true),
    ] {
        let mut p = props();
        p["section"] = json!("updates");
        let mut u = updates("current", "current");
        u["checked"] = json!(checked);
        u["checking"] = json!(checking);
        u["check_failed"] = json!(!checking && checked.is_none());
        let setup = asked.then_some("this.asked = Date.now();");
        let tree = describe(cx, &staged, "frame/settings", true, p, u, setup).unwrap();
        let succeeded = !checking && checked.is_some();
        assert_eq!(tree.contains("Up to date"), succeeded, "success requires a completed, successful check: {tree}");
        assert_eq!(tree.contains("st-check-updates"), !checking, "checks must be available whenever idle: {tree}");
        assert!(tree.contains(if checking { "Checking" } else if succeeded { "Up to date" } else { "Check your connection" }), "check status missing: {tree}");
    }
    for (mode, app, disabled, expected) in [
        ("off", "current", false, "Automatic checks are off."),
        ("auto", "current", false, "Notify only"),
        ("notify", "latest", false, "Apollo 0.1.1 is out"),
        ("off", "source", true, "APOLLO_APP_NO_UPDATE"),
    ] {
        let mut p = props();
        p["section"] = json!("updates");
        let mut u = updates(app, "current");
        u["mode"] = json!(mode);
        u["checked"] = Value::Null;
        u["off_because"] = json!(disabled.then_some("APOLLO_APP_NO_UPDATE"));
        let tree = describe(cx, &staged, "frame/settings", true, p, u, None).unwrap();
        assert!(tree.contains(expected), "updates/{mode}/{app}: {tree}");
        assert_eq!(tree.contains("st-check-updates"), !disabled, "{tree}");
        assert!(!tree.contains("Check your connection"), "no metadata check failed: {tree}");
    }
    eprintln!("settings cases: {:?}", start.elapsed());
}

#[gpui::test]
fn settings_can_check_again_when_both_updates_are_available(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let mut update = updates("latest", "ready");
    update["mode"] = json!("off");
    let tree = describe(cx, &staged, "frame/settings", true, json!({"section":"updates"}), update, None).unwrap();
    for label in ["Download", "Update apollo-core", "Check now"] {
        assert!(tree.contains(label), "{label}: {tree}");
    }
    assert_eq!(tree.matches("st-check-updates").count(), 1, "{tree}");
}

#[gpui::test]
fn update_dots_follow_new_apollo_releases_in_every_mode(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for (mode, app) in [("auto", "current"), ("auto", "latest"), ("notify", "latest"), ("off", "latest")] {
        let mut u = updates(app, "current");
        u["mode"] = json!(mode);
        for (entry, props, marker) in [
            ("frame/settings", json!({"section":"updates"}), ".w[Number(7.0)] .h[Number(7.0)]"),
            ("mods/sheet-side", json!({"part":"foot"}), ".size[Number(5.0)] .rounded_full"),
            ("mods/workspace-chrome", json!({"footer":true}), ".size[Number(6.0)] .rounded_full"),
        ] {
            let tree = describe(cx, &staged, entry, true, props, u.clone(), None).unwrap();
            assert_eq!(tree.contains(marker), app == "latest", "{entry}/{mode}/{app}: {tree}");
        }
    }
}

#[gpui::test]
fn animated_images_advance_with_explicit_and_implicit_ids(cx: &mut TestAppContext) {
    use gpui::{Styled as _, http_client::{AsyncBody, FakeHttpClient, Response}};
    use image::{Delay, Frame, Rgba, RgbaImage, codecs::gif::GifEncoder};
    use std::{sync::Arc, time::Duration};

    cx.update(apollo_shell::init);
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        for color in [[255, 0, 0, 255], [0, 255, 0, 255]] {
            encoder.encode_frame(Frame::from_parts(RgbaImage::from_pixel(2, 2, Rgba(color)), 0, 0, Delay::from_numer_denom_ms(20, 1))).unwrap();
        }
    }
    let (ready, waiting) = async_channel::unbounded::<()>();
    let client = FakeHttpClient::create(move |_| {
        let bytes = bytes.clone();
        let waiting = waiting.clone();
        async move {
            waiting.recv().await.unwrap();
            Ok(Response::builder().status(200).body(AsyncBody::from(bytes)).unwrap())
        }
    });
    cx.update(|cx| cx.set_http_client(client));
    let staged = Staged::new();
    for explicit in [false, true] {
        let runtime = ShellRuntime::new_isolated().unwrap();
        let url = format!("https://images.example/animation-{explicit}.gif");
        let source = format!("import {{ View, image }} from 'gpui-kit'; export default class Demo extends View {{ render() {{ return image('{url}'){}.size(20); }} }}", if explicit { ".id('clip')" } else { "" });
        std::fs::write(staged.0.join("main.js"), source).unwrap();
        let context = cx.add_empty_window();
        let view = context.update(|window, cx| {
            let root = runtime.try_load(&staged.0, window, cx).unwrap();
            root.read(cx).content().clone()
        });
        struct AnimationRoot(gpui::AnyView);
        impl gpui::Render for AnimationRoot {
            fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                self.0.clone().cached(gpui::StyleRefinement::default().size_full())
            }
        }
        // Load while inactive, then tick frames explicitly so the executor can park.
        context.deactivate_window();
        let root = context.update(|window, cx| window.replace_root(cx, |_, _| AnimationRoot(view.clone())));
        context.run_until_parked();
        // A cached subtree must keep its pending load across an unrelated parent draw.
        context.update(|_, cx| root.update(cx, |_, cx| cx.notify()));
        context.run_until_parked();
        ready.try_send(()).unwrap();
        context.run_until_parked();
        let resource = gpui::Resource::Uri(url.into());
        let still: Arc<gpui::RenderImage> = context.update(|_, cx| cx.fetch_asset::<gpui::ImgResourceLoader>(&resource).unwrap().unwrap());
        assert_eq!(still.frame_count(), 1);
        let data = context.update(|window, _| window.displayed_images().into_iter().find(|image| image.frame_count() == 2)).unwrap();
        assert_eq!(data.as_bytes(0).unwrap().as_ptr(), still.as_bytes(0).unwrap().as_ptr());
        context.update(|window, cx| {
            window.replace_root(cx, |_, _| Empty);
            window.activate_window();
        });
        context.run_until_parked();
        context.update(|window, cx| { window.replace_root(cx, |_, _| AnimationRoot(view.clone())); });
        let draw = |context: &mut gpui::VisualTestContext| {
            context.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        };
        draw(context);
        assert!(context.update(|window, _| window.is_window_active()));
        assert_eq!(data.frame_count(), 2);
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 0)));
        assert!(!context.update(|window, _| window.has_image_frame_atlas_entry(&data, 1)));
        // GPUI's image clock is wall time, not the test executor's clock.
        std::thread::sleep(Duration::from_millis(25));
        draw(context);
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 1)), "the next animation frame must paint (explicit id: {explicit})");
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 0)));
        std::thread::sleep(Duration::from_millis(25));
        draw(context);
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 0)));
        assert!(context.update(|window, _| window.has_image_frame_atlas_entry(&data, 1)));
        context.update(|window, cx| { window.replace_root(cx, |_, _| Empty); });
        context.deactivate_window();
    }
}

#[gpui::test]
fn settings_link_to_the_releases_page(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let mut p = props();
    p["section"] = json!("updates");
    let tree = describe(cx, &staged, "frame/settings", true, p, updates("latest", "current"), None).unwrap();
    assert!(tree.contains("st-app-update") && tree.contains("st-check-updates") && !tree.contains("st-whats-new"));
}

#[gpui::test]
fn local_state_and_overlay_initial_descriptions(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let start = Instant::now();
    let staged = Staged::new();
    for page in 1..=4 {
        let tree = describe(
            cx,
            &staged,
            "frame/welcome",
            true,
            props(),
            updates("current", "current"),
            Some(&format!("this.page = {page};")),
        )
        .unwrap();
        let expected = ["Apollo runs your terminals in the background", "Add your other machines", "Choose your panels", "Make it yours"][page - 1];
        assert!(tree.contains(expected) && !tree.contains("Coming from"), "welcome page {page}: {tree}");
    }
    for query in ["settings", "no-such-command"] {
        let tree = describe(
            cx,
            &staged,
            "frame/palette",
            true,
            props(),
            updates("current", "current"),
            Some(&format!("this.query = {query:?};")),
        )
        .unwrap();
        // The query sits in a native text field; what the list shows tells it apart.
        let expected = if query == "settings" { "Settings" } else { "Nothing matches" };
        assert!(tree.contains(expected), "palette query {query}: {tree}");
    }
    // Reviewed overlay contract table, not extracted from arbitrary JS call sites.
    let scenarios = [
        ("mods/menu", json!({"tab":"pane","target":{"pane":"p1","terminal":"t1"}})),
        ("mods/menu", json!({"tab":"tab","target":{"id":"tab1","space":"s1"}})),
        ("mods/menu", json!({"tab":"space","target":{"id":"s1"}})),
        ("mods/prompt", json!({"machines":true})),
        (
            "mods/confirm",
            json!({"title":"Close space?","command":{"name":"space.close","args":{"id":"s1"}}}),
        ),
        (
            "mods/toast",
            json!({"title":"Done","body":"Build complete","level":"success","action":{"name":"app.help"}}),
        ),
        ("mods/peek", json!({"terminal":"t1"})),
        ("mods/peek", json!({"terminal":"missing"})),
        ("mods/worktree", json!({"space":"s1","action":"new"})),
        ("mods/worktree", json!({"space":"s1","action":"remove"})),
    ];
    let entries = staged.entries();
    for (entry, patch) in scenarios {
        assert!(entries.iter().any(|e| e == entry), "orphan scenario: {entry}");
        let mut p = props();
        p.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
        let tree = describe(cx, &staged, entry, true, p, updates("current", "current"), None).unwrap();
        if patch["tab"] == "pane" {
            let at = |label: &str| tree.find(label).unwrap_or_else(|| panic!("{label} missing: {tree}"));
            assert!(at("Rename") < at("Split right"), "Rename leads the pane menu: {tree}");
        }
    }
    eprintln!("18 local-state/overlay cases, each twice: {:?}", start.elapsed());
}

#[gpui::test]
fn duplicate_element_negative_control(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let dir = staged.0.join("negative");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("main.js"), "import { View, div } from 'gpui-kit'; export default class Bad extends View { render() { const child = div().child('reused'); return div().child(div().child(child)).child(div().child(child)); } }").unwrap();
    let error = describe(cx, &staged, "negative", false, props(), updates("current", "current"), None).unwrap_err();
    assert!(format!("{error:#}").contains("already added to a parent"), "{error:#}");
}

#[gpui::test]
fn shipped_layouts_and_keys(cx: &mut gpui::TestAppContext) {
    let staged = Staged::new();
    let mods: BTreeSet<_> = staged
        .entries()
        .into_iter()
        .filter_map(|p| p.strip_prefix("mods/").map(str::to_owned))
        .collect();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("defaults/layouts");
    let mut layouts = BTreeSet::new();
    fn references(v: &Value, mods: &BTreeSet<String>) {
        match v {
            Value::Object(o) => {
                if let Some(Value::String(name)) = o.get("mod") {
                    assert!(mods.contains(name), "unknown layout mod {name}");
                }
                for v in o.values() {
                    references(v, mods);
                }
            }
            Value::Array(a) => {
                for v in a {
                    references(v, mods);
                }
            }
            _ => {}
        }
    }
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        serde_json::from_str::<Node>(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        references(&serde_json::from_str::<Value>(&text).unwrap(), &mods);
        layouts.insert(path.file_stem().unwrap().to_str().unwrap().to_owned());
    }
    assert_eq!(layouts, crate::window::shipped_layouts().into_iter().map(str::to_owned).collect());
    let mod_commands = ["ribbon.next"];
    for text in [
        include_str!("../../defaults/keys.json"),
        include_str!("../../defaults/keys.macos.json"),
    ] {
        cx.read(|cx| crate::keys::parse(text, cx)).unwrap();
        let sections: BTreeMap<String, BTreeMap<String, String>> = serde_json::from_str(text).unwrap();
        for bindings in sections.values() {
            for action in bindings.values() {
                let name = action.split(':').next().unwrap();
                if let Some(command) = crate::commands::find(name) {
                    let args = match action.split_once(':') {
                        Some((_, value)) => {
                            assert!(!command.args.is_empty(), "unexpected shipped key argument {action}");
                            crate::commands::shorthand(command, value)
                        }
                        None => Value::Null,
                    };
                    crate::commands::validate_args(command, &args).unwrap();
                    assert!(crate::commands::missing(command, &args).is_none(), "missing shipped key argument {action}");
                }
                assert!(
                    action == "terminal"
                        || action.starts_with("send:")
                        || crate::commands::COMMANDS.iter().any(|c| c.name == name)
                        || (mod_commands.contains(&name) && mods.contains(name.split('.').next().unwrap())),
                    "unknown shipped key action {action}"
                );
            }
        }
    }
}

#[gpui::test]
fn picker_scrolls_the_selection_into_view(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let mut values = fixture(true, props(), updates("current", "current"));
    let tabs: Vec<Value> = (1..=12)
        .map(|i| json!({"id":format!("tab{i}"),"index":i,"name":format!("Task {i}"),"active":i==1,"status":"done","panes":1,"zoomed":false,"settled":false,"settled_at":null,"changed_at":null,"working_since":null}))
        .collect();
    values.insert("spaces".into(), json!([
        {"id":"s1","index":1,"name":"Local","folder":"/fixture/project","machine":null,"branch":"main","active":true,"status":"working","tabs":tabs}
    ]));
    // Selecting the last row (with the arrows) must scroll it into the visible 320px.
    let tree = describe_with_values(cx, &staged, "mods/picker", values, Some("this.at = 999; cx.notify();")).unwrap();
    let top = tree.lines()
        .find(|l| l.contains("pk-space-here"))
        .unwrap_or_else(|| panic!("selected row missing: {tree}"));
    let px: f64 = top.split(".top[Number(").nth(1).unwrap_or_else(|| panic!("selected row must be placed inside the scrolled list: {tree}")).split(")").next().unwrap().parse().unwrap();
    assert!(px <= 320.0 - 32.0, "selected row at {px}px is below the visible list: {tree}");
}

#[gpui::test]
fn status_bar_shows_the_real_palette_key(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let mut bound = fixture(true, props(), updates("current", "current"));
    bound.insert("keys".into(), json!([{"section":"global","keys":"ctrl-p","action":"app.palette"}]));
    let tree = describe_with_values(cx, &staged, "mods/workspace-status", bound, None).unwrap();
    assert!(tree.contains("Ctrl P  commands"), "hint must show the real binding: {tree}");
    assert!(!tree.contains("⇧ P"), "stale hardcoded hint: {tree}");

    // The palette's own key can need another one first: that is no hint.
    for keys in [json!([{"section":"global","keys":"ctrl-k","action":"app.help"}]), json!([{"section":"global","keys":"ctrl-b p","action":"app.palette"}])] {
        let mut unbound = fixture(true, props(), updates("current", "current"));
        unbound.insert("keys".into(), keys);
        let tree = describe_with_values(cx, &staged, "mods/workspace-status", unbound, None).unwrap();
        assert!(tree.contains("text \"commands\""), "unbound hint still offers commands without inventing a key: {tree}");
    }
}

#[gpui::test]
fn settings_machines_shows_wsl_distros_on_windows(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let mut p = props();
    p["section"] = json!("machines");
    let mut values = fixture(true, p, updates("current", "current"));
    values.insert("unavailableLayoutOptions".into(), json!({}));
    values.get_mut("window").unwrap()["platform"] = json!("windows");
    let calls = Rc::new(RefCell::new(Calls::default()));
    let policy = Policy::new().with_host_module(module(values, calls.clone())).unwrap();
    let root = staged.wrapper(
        "frame/settings",
        "this.picking = 'wsl'; cx.spawn(async (cx) => { await this.loadMachines(); this.selectWsl('Debian', cx); });",
    );
    let window = cx.add_window(|_, _| Empty);
    let mut session = window
        .update(cx, |_, window, cx| {
            DescriptionSession::load(ShellRuntime::new_isolated().unwrap(), root, policy, window, cx).unwrap()
        })
        .unwrap();
    cx.run_until_parked();
    let tree = window
        .update(cx, |_, window, cx| {
            let tree = session.describe(window, cx).unwrap();
            window.remove_window();
            tree
        })
        .unwrap();
    assert!(calls.borrow().unexpected.is_empty(), "{:?}", calls.borrow().unexpected);
    assert!(tree.contains("st-wsl-button"), "WSL dropdown button must render on This computer: {tree}");
    // The hint only appears once settings.json accepted the choice (save sets person.wsl).
    assert!(tree.contains("Restart to switch to Debian"), "the chosen distro must be saved and offered a restart: {tree}");

    assert!(tree.contains("st-wsl-restart"), "the pending choice must offer Restart: {tree}");

    // Opening the dropdown lists Windows, Ubuntu, and Debian (excluding docker-desktop).
    let mut p3 = props();
    p3["section"] = json!("machines");
    let mut values3 = fixture(true, p3, updates("current", "current"));
    values3.insert("unavailableLayoutOptions".into(), json!({}));
    values3.get_mut("window").unwrap()["platform"] = json!("windows");
    let calls3 = Rc::new(RefCell::new(Calls::default()));
    let policy3 = Policy::new().with_host_module(module(values3, calls3.clone())).unwrap();
    let root3 = staged.wrapper("frame/settings", "this.picking = 'wsl';");
    let window3 = cx.add_window(|_, _| Empty);
    let mut session3 = window3
        .update(cx, |_, window, cx| {
            DescriptionSession::load(ShellRuntime::new_isolated().unwrap(), root3, policy3, window, cx).unwrap()
        })
        .unwrap();
    cx.run_until_parked();
    let tree3 = window3
        .update(cx, |_, window, cx| {
            let tree = session3.describe(window, cx).unwrap();
            window.remove_window();
            tree
        })
        .unwrap();
    assert!(calls3.borrow().unexpected.is_empty(), "{:?}", calls3.borrow().unexpected);
    assert!(
        tree3.contains("Popup \"st-wsl-popover\"") && tree3.contains("@trigger") && tree3.contains("@content"),
        "dropdown must open in an anchored Popup attached to its trigger button: {tree3}"
    );
    assert!(tree3.contains("st-wsl-list"), "dropdown list must render when picking='wsl': {tree3}");
    let list_line = tree3.lines().find(|l| l.contains("st-wsl-list")).unwrap();
    assert!(!list_line.contains(".w_full"), "dropdown popover must not stretch w_full: {list_line}");
    assert!(tree3.contains("st-wsl-windows"), "Windows option must render: {tree3}");
    assert!(tree3.contains("st-wsl-Ubuntu") && tree3.contains("Ubuntu (WSL)"), "Ubuntu (WSL) option must render: {tree3}");
    assert!(tree3.contains("st-wsl-Debian") && tree3.contains("Debian (WSL)"), "Debian (WSL) option must render: {tree3}");
    assert!(!tree3.contains("docker-desktop"), "docker-desktop must be filtered out: {tree3}");

    // A saved but not yet applied choice keeps the picker and the active connection visible.
    let mut p4 = props();
    p4["section"] = json!("machines");
    let mut values4 = fixture(true, p4, updates("current", "current"));
    values4.get_mut("window").unwrap()["platform"] = json!("windows");
    let tree4 = describe_with_values(
        cx,
        &staged,
        "frame/settings",
        values4,
        Some("this.wslDistros = ['Ubuntu']; this.person.wsl = 'Ubuntu';"),
    )
    .unwrap();
    assert!(tree4.contains("Restart to switch to Ubuntu"), "pending distro must be explicit: {tree4}");
    assert!(tree4.contains("st-wsl-button") && tree4.contains("Ubuntu (WSL)"), "selector must show the saved choice: {tree4}");
    assert!(tree4.contains("Connected · apc"), "active connection must remain visible: {tree4}");
    let mut local_lines = tree4.lines().skip_while(|line| !line.contains("st-local-machine"));
    let local_row = local_lines.next().expect("This computer row");
    let indent = local_row.len() - local_row.trim_start().len();
    let local = local_lines.take_while(|line| line.len() - line.trim_start().len() > indent).collect::<Vec<_>>().join("\n");
    assert!(local.contains(".w[Number(7.0)] .h[Number(7.0)]"), "This computer's status dot must remain visible: {local}");
}

#[gpui::test]
fn settings_wsl_list_error_keeps_selected_or_active_picker(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    for active in [false, true] {
        let mut p = props();
        p["section"] = json!("machines");
        let mut values = fixture(true, p, updates("current", "current"));
        values.get_mut("window").unwrap()["platform"] = json!("windows");
        values.get_mut("settings").unwrap()["wsl"] = if active { json!("Ubuntu") } else { Value::Null };
        let setup = format!("this.wslDistros = []; this.person.wsl = {}; this.wslListError = \"Couldn't list WSL distros: unavailable\";", if active { "null" } else { "'Ubuntu'" });
        let tree = describe_with_values(cx, &staged, "frame/settings", values, Some(&setup)).unwrap();
        assert!(tree.contains("Couldn't list WSL distros: unavailable"), "list failure must be visible: {tree}");
        assert!(tree.contains("st-wsl-button"), "selected or active WSL must keep the picker: {tree}");
    }
}

#[gpui::test]
fn settings_wsl_distinguishes_active_and_pending_distros(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let mut p = props();
    p["section"] = json!("machines");
    let mut values = fixture(true, p, updates("current", "current"));
    values.get_mut("window").unwrap()["platform"] = json!("windows");
    values.get_mut("settings").unwrap()["wsl"] = json!("Ubuntu");
    values.get_mut("updates").unwrap()["core"]["version"] = Value::Null;
    let tree = describe_with_values(
        cx,
        &staged,
        "frame/settings",
        values,
        Some("this.wslDistros = ['Ubuntu', 'Debian']; this.person.wsl = 'Debian';"),
    ).unwrap();
    assert!(tree.contains("WSL (Ubuntu)"), "active distro remains Ubuntu until restart: {tree}");
    assert!(tree.contains("Restart to switch to Debian"), "pending distro must be explicit even before core version arrives: {tree}");
    assert!(tree.contains("st-wsl-restart"), "restart must not depend on the core version check: {tree}");
}

#[gpui::test]
fn status_bar_counts_agents_in_the_singular_and_the_plural(cx: &mut TestAppContext) {
    cx.update(apollo_shell::init);
    let staged = Staged::new();
    let agent = |n: u32| json!({"address":format!("t{n}"),"pane":format!("p{n}"),"space":"s1","space_name":"Local","tab":"tab1","tab_index":1,"tab_name":"Build","status":"blocked","app":"pi","program":null,"title":"Build","seq":n,"focused":n==1});

    let mut one = fixture(true, props(), updates("current", "current"));
    one.insert("agents".into(), json!([agent(1)]));
    let tree = describe_with_values(cx, &staged, "mods/workspace-status", one, None).unwrap();
    assert!(tree.contains("1 agent") && !tree.contains("1 agents"), "one agent is singular: {tree}");
    assert!(tree.contains("1 needs you"), "one blocked agent needs you: {tree}");

    let mut two = fixture(true, props(), updates("current", "current"));
    two.insert("agents".into(), json!([agent(1), agent(2)]));
    let tree = describe_with_values(cx, &staged, "mods/workspace-status", two, None).unwrap();
    assert!(tree.contains("2 agents"), "two agents are plural: {tree}");
    assert!(tree.contains("2 need you") && !tree.contains("2 needs you"), "two blocked agents need you: {tree}");
}
