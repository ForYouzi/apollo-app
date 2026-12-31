//! `apollo-app do <command> [--arg value ... | json]`, `apollo-app ls`, `apollo-app commands`
//! and `apollo-app status`: drive a running window from a shell (agents, tests)
//! over `$APOLLO_APP_HOME/apollo-app.sock`, one JSON line each way.

use crate::mods::{self, Request};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

fn reply_timeout(cmd: &Value) -> Duration {
    if cmd.get("shot").is_some() {
        return Duration::from_secs(30);
    }
    if let Some(name) = cmd.get("do").and_then(Value::as_str) {
        let action = name.split_once(':').map_or(name, |(action, _)| action);
        if matches!(action, "space.new" | "tab.new" | "pane.split" | "terminal.open" | "shell.run") {
            // A machine is dialed and starts it (`patience` in apc.rs), at once again when a folder or shell is missing.
            return Duration::from_secs(135);
        }
        // Longer than the core has to save a name on another machine.
        if action == "agent.rename" { return Duration::from_secs(15); }
        // A start by the core, also on another machine.
        if action == "terminal.start_again" { return Duration::from_secs(135); }
        if matches!(action, "agent.interrupt" | "terminal.clear") { return Duration::from_secs(75); }
        // Reads all of it, and asks the shell there which editor.
        if action == "terminal.history" { return Duration::from_secs(135); }
        if action == "machine.update" { return Duration::from_secs(605); }
        // Git may write a whole checkout, and the space's terminal starts after it.
        if matches!(action, "worktree.new" | "worktree.remove") { return Duration::from_secs(760); }
        if action.starts_with("worktree.") { return Duration::from_secs(135); }
        // Dialing a machine takes as long as ssh takes to give up.
        if action.starts_with("machine.") { return Duration::from_secs(75); }
    }
    Duration::from_secs(5)
}

fn socket() -> PathBuf {
    mods::app_dir().join("apollo-app.sock")
}

/// Serves the socket for this window. A live socket means another window owns this home.
pub fn listen(tx: async_channel::Sender<Request>) {
    let path = socket();
    if UnixStream::connect(&path).is_ok() {
        crate::logs::info!("another window answers `apollo-app do` at {}", path.display());
        return;
    }
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => return crate::logs::error!("`apollo-app do` has no answer: cannot listen at {}: {}", path.display(), crate::logs::why(&e)),
    };
    let _ = std::thread::Builder::new().name("apollo-app-control".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || serve(stream, tx));
        }
    });
}

fn serve(stream: UnixStream, tx: async_channel::Sender<Request>) {
    let mut line = String::new();
    if BufReader::new(&stream).read_line(&mut line).is_err() {
        return;
    }
    let reply = match serde_json::from_str::<Value>(&line) {
        Ok(cmd) => {
            let timeout = reply_timeout(&cmd);
            let (reply_tx, reply_rx) = std::sync::mpsc::channel();
            let _ = tx.send_blocking(Request::Control { cmd, reply: reply_tx });
            reply_rx.recv_timeout(timeout).unwrap_or_else(|_| json!({ "error": "the window did not answer" }))
        }
        Err(e) => json!({ "error": format!("bad request: {e}") }),
    };
    let _ = (&stream).write_all(format!("{reply}\n").as_bytes());
}

/// One Apollo per home: a second launch brings the running window to the
/// front and quits. True when one is running (even one too busy to answer:
/// a second window would ring every alert twice).
pub fn raise_running() -> bool {
    raise_running_at(&socket())
}

fn raise_running_at(path: &std::path::Path) -> bool {
    use std::io::ErrorKind::{TimedOut, WouldBlock};
    // It ends while it is asked, and then there is none.
    for _ in 0..60 {
        let Ok(mut stream) = UnixStream::connect(path) else { return false };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        match stream.write_all(format!("{}\n", json!({ "raise": true })).as_bytes()).and_then(|()| BufReader::new(&stream).read_line(&mut String::new())) {
            Ok(0) => {}
            Err(e) if !matches!(e.kind(), TimedOut | WouldBlock) => {}
            _ => return true,
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// Asks the open window one thing.
pub fn ask(cmd: &Value) -> Result<Value, String> {
    let mut stream = UnixStream::connect(socket()).map_err(|e| format!("no {} window at {}: {e}", crate::brand::NAME, socket().display()))?;
    let _ = stream.set_read_timeout(Some(reply_timeout(cmd) + Duration::from_secs(5)));
    let mut line = String::new();
    if stream.write_all(format!("{cmd}\n").as_bytes()).is_err() || BufReader::new(&stream).read_line(&mut line).is_err() {
        return Err("the window hung up".into());
    }
    Ok(serde_json::from_str(&line).unwrap_or(Value::Null))
}

/// The client side; returns the process exit code.
pub fn client(args: &[String]) -> i32 {
    if args == ["commands"] {
        println!("{}", serde_json::to_string_pretty(&crate::commands::listing()).unwrap());
        return 0;
    }
    if args == ["commands", "--schema"] {
        println!("{}", serde_json::to_string_pretty(&crate::commands::schema::document()).unwrap());
        return 0;
    }
    let list = match args {
        [verb, rest @ ..] if verb == "ls" => match List::parse(rest) {
            Ok(list) => list,
            Err(e) => return fail(&e),
        },
        _ => List::default(),
    };
    let cmd = match args {
        [verb, rest @ ..] if verb == "shot" && rest.len() <= 1 => {
            let path = PathBuf::from(rest.first().map(String::as_str).unwrap_or("apollo-shot.png"));
            let path = match std::path::absolute(path) {
                Ok(path) => path,
                Err(e) => return fail(&format!("cannot resolve screenshot path: {e}")),
            };
            if path.extension().is_none_or(|ext| !ext.eq_ignore_ascii_case("png")) {
                return fail("screenshot path must end in .png");
            }
            json!({ "shot": path })
        },
        [verb] if verb == "status" => json!({ "status": true }),
        [verb, ..] if verb == "ls" => json!({ "ls": true }),
        [verb, command, rest @ ..] if verb == "do" => match parse_args(rest) {
            Ok(a) => json!({ "do": command, "args": here(command, a, std::env::current_dir().ok()) }),
            Err(e) => return fail(&e),
        },
        _ => return fail("usage: apollo-app ls [--space <id or name> | --mine] [--table] | apollo-app commands [--schema] | apollo-app status | apollo-app shot [file.png] | apollo-app do <command> [--arg value ... | json]"),
    };
    let mut reply = match ask(&cmd) {
        Ok(reply) => reply,
        Err(e) => return fail(&e),
    };
    if reply.get("spaces").is_some() {
        if let Err(e) = list.keep(&mut reply, std::env::var("APC_TERMINAL_ID").ok().as_deref()) { return fail(&e); }
        if list.table {
            print!("{}", table(&reply));
            return 0;
        }
    }
    if args.first().is_some_and(|v| v == "shot") {
        if let Some(error) = reply.get("error") {
            return fail(error.as_str().unwrap_or("screenshot failed"));
        }
        let Some(path) = reply.get("path").and_then(Value::as_str) else {
            return fail("the window returned no screenshot path");
        };
        println!("{path}");
    } else {
        println!("{}", serde_json::to_string_pretty(&reply).unwrap_or_default());
    }
    if reply.get("error").is_some() { 1 } else { 0 }
}

/// A shell's `worktree.*` is about the repository it is in, unless it names one.
fn here(command: &str, mut args: Value, folder: Option<PathBuf>) -> Value {
    if command.starts_with("worktree.") && ["space", "folder", "machine"].iter().all(|k| args.get(k).is_none_or(Value::is_null)) && let Some(folder) = folder {
        if args.is_null() { args = json!({}); }
        if let Some(args) = args.as_object_mut() { args.insert("folder".into(), folder.to_string_lossy().into()); }
    }
    args
}

/// What `ls` was asked for: one space, the one the caller's own terminal is in, a table.
#[derive(Default, Debug, PartialEq)]
struct List {
    space: Option<String>,
    mine: bool,
    table: bool,
}

impl List {
    fn parse(args: &[String]) -> Result<List, String> {
        let mut list = List::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--space" => list.space = Some(args.next().ok_or("--space needs the id or the name of a space")?.clone()),
                "--mine" => list.mine = true,
                "--table" => list.table = true,
                other => return Err(format!("ls takes --space <id or name>, --mine and --table, not {other:?}")),
            }
        }
        if list.mine && list.space.is_some() { return Err("ls takes --space or --mine, not both".into()); }
        Ok(list)
    }

    /// Leaves only the spaces that were asked for. `own`: the terminal this runs in.
    fn keep(&self, world: &mut Value, own: Option<&str>) -> Result<(), String> {
        /// A helper without a pane is in the space of the agent that started it (`started`); one with a
        /// pane is where that is, whoever started it (`sub_agents`).
        fn holds(terminals: &Value, own: &str) -> bool {
            terminals.as_array().into_iter().flatten().any(|t| t["terminal"] == own || holds(&t["started"], own))
        }
        // What is in the background is in no space.
        if self.space.is_some() || self.mine { world["background"] = json!([]); }
        let Some(spaces) = world["spaces"].as_array_mut() else { return Ok(()) };
        if let Some(asked) = &self.space {
            let by = if spaces.iter().any(|s| s["id"] == asked.as_str()) { "id" } else { "name" };
            spaces.retain(|s| s[by] == asked.as_str());
            if spaces.is_empty() { return Err(format!("no space {asked:?}")); }
        }
        if self.mine {
            let own = own.filter(|own| !own.is_empty()).ok_or("ls --mine is for a terminal in the window: this runs in none")?;
            spaces.retain(|s| s["tabs"].as_array().into_iter().flatten().any(|t| holds(&t["terminals"], own)));
            if spaces.is_empty() { return Err(format!("{own}, where this runs, is in no space")); }
        }
        Ok(())
    }
}

/// `ls --table`: a line for each terminal, and for each tab without one. What is in the background has no space.
fn table(world: &Value) -> String {
    use unicode_width::UnicodeWidthStr;
    // A title can hold what would move the cursor or turn the text around.
    let cell = |v: &Value| match v.as_str().map(|s| s.chars().map(|c| if c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') { ' ' } else { c }).collect::<String>()) {
        Some(text) if !text.trim().is_empty() => text,
        _ => "-".into(),
    };
    let mut rows = vec![["SPACE", "TAB", "PANE", "TERMINAL", "STATUS", "NAME"].map(str::to_owned)];
    fn add(rows: &mut Vec<[String; 6]>, space: &str, tab: &str, terminals: &Value, cell: &dyn Fn(&Value) -> String) {
        for t in terminals.as_array().into_iter().flatten() {
            let name = cell(&t["names"]["short"]);
            rows.push([space.into(), tab.into(), cell(&t["pane"]), cell(&t["terminal"]), cell(&t["status"]), name]);
            add(rows, space, tab, &t["started"], cell);
        }
    }
    for space in world["spaces"].as_array().into_iter().flatten() {
        for tab in space["tabs"].as_array().into_iter().flatten() {
            let (space, tab_name, before) = (cell(&space["name"]), cell(&tab["name"]), rows.len());
            add(&mut rows, &space, &tab_name, &tab["terminals"], &cell);
            if rows.len() == before { rows.push([space, tab_name, "-".into(), "-".into(), "-".into(), "-".into()]); }
        }
    }
    add(&mut rows, "-", "-", &world["background"], &cell);
    if rows.len() == 1 { return "No terminals.\n".into(); }
    let widths: [usize; 5] = std::array::from_fn(|i| rows.iter().map(|r| r[i].width()).max().unwrap_or(0));
    rows.iter().map(|row| {
        let mut line: String = row.iter().zip(widths).map(|(cell, width)| format!("{cell}{}", " ".repeat(width - cell.width() + 2))).collect();
        line.push_str(&row[5]);
        line + "\n"
    }).collect()
}

/// `--name api --argv '["pi"]'` (values that parse as JSON are JSON), or one JSON object.
fn parse_args(rest: &[String]) -> Result<Value, String> {
    match rest {
        [] => Ok(Value::Null),
        [raw] if raw.trim_start().starts_with('{') => serde_json::from_str(raw).map_err(|e| format!("args are not JSON: {e}")),
        _ => {
            let mut out = serde_json::Map::new();
            let mut it = rest.iter();
            while let Some(flag) = it.next() {
                let key = flag.strip_prefix("--").ok_or_else(|| format!("expected --<arg>, got {flag:?}"))?;
                let value = it.next().ok_or_else(|| format!("--{key} needs a value"))?;
                let v = serde_json::from_str::<Value>(value).ok().filter(|v| !v.is_string())
                    // A name stays one, also when it is made of digits.
                    // Left out is another machine, so `--machine null` is a machine called that.
                    .filter(|v| match key { "machine" => false, "name" => v.is_null(), _ => true })
                    .unwrap_or_else(|| Value::String(value.clone()));
                out.insert(key.to_owned(), v);
            }
            Ok(Value::Object(out))
        }
    }
}

/// Encode before opening the destination: GPU errors must not truncate a good shot.
pub fn save_shot<C: gpui::AppContext>(
    window: gpui::AnyWindowHandle,
    cx: &mut C,
    path: &std::path::Path,
) -> anyhow::Result<()> {
    let image = window.render_current_to_image(cx)?;
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, image.width(), image.height());
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        encoder.write_header()?.write_image_data(image.as_raw())?;
    }
    // A sibling temporary file keeps publication on the same filesystem.
    let temporary = path.with_file_name(format!(".apollo-shot-{}.png", std::process::id()));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temporary)?;
    let result = (|| -> anyhow::Result<()> {
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

fn fail(message: &str) -> i32 {
    eprintln!("apollo-app: {message}");
    2
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn naming_an_agent_waits_longer_than_the_core_has_to_answer() {
        assert!(reply_timeout(&json!({ "do": "agent.rename", "args": { "name": "x" } })) > Duration::from_secs(10));
        assert_eq!(reply_timeout(&json!({ "do": "pane.rename" })), Duration::from_secs(5));
    }

    #[test]
    fn flag_values_that_parse_as_json_are_json() {
        let args: Vec<String> = ["--name", "eng-123", "--focus", "false", "--argv", r#"["claude"]"#].map(String::from).into();
        assert_eq!(parse_args(&args).unwrap(), json!({ "name": "eng-123", "focus": false, "argv": ["claude"] }));
        // A machine is always a name: `null` there would mean the one in front.
        let args: Vec<String> = ["--machine", "null", "--name", "null", "--confirmed", "true"].map(String::from).into();
        assert_eq!(parse_args(&args).unwrap(), json!({ "machine": "null", "name": null, "confirmed": true }));
    }

    #[test]
    fn a_shells_worktree_commands_are_about_its_own_repository() {
        let folder = || Some(PathBuf::from("/code/shop/src"));
        assert_eq!(here("worktree.new", Value::Null, folder()), json!({ "folder": "/code/shop/src" }));
        assert_eq!(here("worktree.remove", json!({ "branch": "x" }), folder()), json!({ "branch": "x", "folder": "/code/shop/src" }));
        for named in [json!({ "space": "w1" }), json!({ "folder": "/other" }), json!({ "machine": "box" })] {
            assert_eq!(here("worktree.list", named.clone(), folder()), named);
        }
        assert_eq!(here("tab.new", json!({}), folder()), json!({}));
        assert!(reply_timeout(&json!({ "do": "worktree.new" })) > Duration::from_secs(600));
    }

    #[test]
    fn a_list_is_of_one_space_or_ones_own_and_a_table_lines_up() {
        let terminal = |address: &str, name: &str, started: Value| json!({ "terminal": address, "pane": format!("p-{address}"), "status": "idle", "app": "claude", "name": null, "agent_name": null, "names": { "short": name }, "sub_agents": [], "started": started });
        let mut world = json!({ "recent": [], "spaces": [
            { "id": "w1", "name": "api", "tabs": [{ "name": "1", "terminals": [terminal("t1", "修复\u{1b}[2J", json!([{ "terminal": "t9", "pane": null, "status": null, "app": null, "name": "build", "agent_name": null, "names": { "short": "build" }, "sub_agents": [], "started": [] }]))] }] },
            { "id": "w2", "name": "api", "tabs": [{ "name": "board", "terminals": [] }] },
            { "id": "api", "name": "web", "tabs": [{ "name": "ship it", "terminals": [terminal("t2", "claude", json!([]))] }] },
        ], "background": [{ "terminal": "t5", "pane": null, "status": "working", "app": "claude", "name": null, "agent_name": null, "names": { "short": "Claude Code" }, "sub_agents": [], "started": [] }] });
        // t1 started t2, which has a pane of its own, in another space.
        world["spaces"][0]["tabs"][0]["terminals"][0]["sub_agents"] = json!(["t2", "t9"]);
        let list = |args: &[&str]| List::parse(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        let ids = |args: &[&str], own: Option<&str>| {
            let mut world = world.clone();
            list(args)?.keep(&mut world, own)?;
            assert_eq!(world["background"].as_array().unwrap().is_empty(), !args.is_empty(), "{args:?}");
            Ok::<_, String>(world["spaces"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>())
        };
        assert_eq!(ids(&[], None).unwrap(), ["w1", "w2", "api"]);
        assert_eq!(ids(&["--space", "api"], None).unwrap(), ["api"], "an id comes before a name");
        assert_eq!(ids(&["--space", "web"], None).unwrap(), ["api"]);
        assert_eq!(ids(&["--mine", "--table"], Some("t9")).unwrap(), ["w1"], "a helper is where its agent is");
        assert_eq!(ids(&["--mine"], Some("t2")).unwrap(), ["api"], "with a pane it is there");
        for (args, own) in [(vec!["--space", "nope"], None), (vec!["--mine"], None), (vec!["--mine"], Some("t77")), (vec!["--space"], None), (vec!["--all"], None), (vec!["--mine", "--space", "w1"], Some("t1"))] {
            assert!(ids(&args, own).is_err(), "{args:?}");
        }
        assert_eq!(table(&world), "\
SPACE  TAB      PANE  TERMINAL  STATUS   NAME
api    1        p-t1  t1        idle     修复 [2J
api    1        -     t9        -        build
api    board    -     -         -        -
web    ship it  p-t2  t2        idle     claude
-      -        -     t5        working  Claude Code
");
        assert_eq!(table(&json!({ "spaces": [] })), "No terminals.\n");
    }

    #[test]
    fn a_second_launch_raises_the_running_window() {
        let dir = std::env::temp_dir().join(format!("apollo-app-raise-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("apollo-app.sock");
        // Nothing running: this launch opens its own window.
        assert!(!raise_running_at(&path));
        // One running: it gets asked to come to the front.
        let listener = UnixListener::bind(&path).unwrap();
        let asked = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            (&stream).write_all(b"{\"ok\":true}\n").unwrap();
            serde_json::from_str::<Value>(&line).unwrap()
        });
        assert!(raise_running_at(&path));
        assert_eq!(asked.join().unwrap(), json!({ "raise": true }));
        // One that ends just then answers nobody: this launch opens a window after all.
        std::fs::remove_file(&path).unwrap();
        let listener = UnixListener::bind(&path).unwrap();
        let ends = std::thread::spawn(move || drop(listener.accept().unwrap()));
        assert!(!raise_running_at(&path));
        ends.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
