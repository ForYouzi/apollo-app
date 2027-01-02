//! Every command the app runs, defined once. Keys, menus, mods and
//! `apollo-app do` all run these; key checks, `apollo-app commands` and the docs come
//! from this list. Mods' own commands are `<mod>.<command>`.

use serde_json::{Value, json};

pub mod schema;

pub struct Arg {
    pub name: &'static str,
    pub required: bool,
}

pub struct Command {
    pub name: &'static str,
    pub args: &'static [Arg],
    pub about: &'static str,
}

const fn req(name: &'static str) -> Arg {
    Arg { name, required: true }
}

const fn opt(name: &'static str) -> Arg {
    Arg { name, required: false }
}

const fn cmd(name: &'static str, args: &'static [Arg], about: &'static str) -> Command {
    Command { name, args, about }
}

pub const COMMANDS: &[Command] = &[
    // What exists.
    cmd("space.new", &[opt("name"), opt("folder"), opt("tab"), opt("argv"), opt("task"), opt("machine"), opt("focus"), opt("env")],
        "Make a space: its name (default: none, so it's called after where its first terminal is), the folder its terminals start in (default: the focused terminal's), its first tab's name (default: none, so it's called after its first agent), optionally an agent (argv) and its first message (task), and the machine it lives on (`apc machine ls`; default the focused space's machine for keys and clicks, this computer for scripts; empty string: this computer; its terminals start in that machine's home unless folder). It is shown at once; focus false keeps the shown space and tab (with no space shown, the new space is shown). env: variables its program starts with, {\"NAME\": \"value\"}."),
    cmd("space.close", &[opt("id"), opt("all"), opt("confirmed"), opt("named"), opt("plan")], "Close a space and end its terminals (asks first unless confirmed). Of a space on several machines only the part with this id closes, or all of it with all true; a part whose machine is away runs on. What belongs to another space and is only shown in it goes back to its own tab. named: the terminals that may end; with any other one there, nothing does and it asks again. plan comes from a question to a person, and stands for what that showed: when anything of it changed, it asks again. A script hears when it is written, with what it can't see: ended_elsewhere, ends_later and runs_on."),
    cmd("space.rename", &[opt("id"), opt("name")], "Rename a space (asks the person when no name; an empty name: called after where its first terminal is again)."),
    cmd("space.color", &[opt("id"), req("color")], "Give a space a color (default: the shown one): cyan, yellow, blue, magenta, green, red, or #rrggbb."),
    cmd("space.join", &[opt("id"), opt("with")], "Make two spaces on different machines one (id, default: the active one, and with; a person is asked without it). It keeps the name and place of the first one. Its tabs are then together in one tab bar, and its programs stay where they are. Refused when both are on the same machine. The answer names in not_joined the parts on other machines that did not come along, each with why."),
    cmd("space.leave", &[opt("id")], "Take one part of a space that is on several machines out of it: from then on it is a space of its own, with the name it had."),
    cmd("space.move", &[req("id"), req("index")], "Move a space to a position (1 = first)."),
    cmd("worktree.list", &[opt("space"), opt("folder"), opt("machine")],
        "List the git worktrees of a repository: the one that a space (default: the shown one) or a folder is in; `apollo-app do` in a shell takes the folder it runs in. Answers repo (null outside git), main and folder (the main checkout and this one), linked (this one is a worktree), directory (where new ones go) and worktrees: each with path, branch, main, committed (seconds), locked (why) and the space that shows it."),
    cmd("worktree.new", &[opt("branch"), opt("from"), opt("path"), opt("name"), opt("space"), opt("folder"), opt("machine"), opt("tab"), opt("argv"), opt("task"), opt("focus")],
        "Make a git worktree and a space in it, of the repository a space or folder is in (as worktree.list). A branch that exists is checked out; a new one starts at from (a branch, tag or commit; default: the current commit). Without branch a key asks, and a script gets a suggested name, such as worktree/calm-river-3f2a. path is its folder (default: worktrees.directory in settings.json, then repository and branch). name, tab, argv, task and focus are as in space.new. Answers path and branch too."),
    cmd("worktree.open", &[opt("branch"), opt("path"), opt("space"), opt("folder"), opt("machine"), opt("focus")],
        "Show the space of a git worktree, by its branch or path, or make a space in it when no space shows it (a key without both asks). focus false keeps the shown space."),
    cmd("worktree.remove", &[opt("space"), opt("path"), opt("branch"), opt("folder"), opt("machine"), opt("confirmed"), opt("force"), opt("check"), opt("named"), opt("plan")],
        "Remove a git worktree, by its space, path or branch, and close its space. Its branch stays; files that git ignores go with it. A key asks first. For a script it refuses, and says why, when the worktree is locked, when a space would close and its terminals end without confirmed true, and when uncommitted changes, commits on no branch or a submodule's unpushed commits would be lost without force true. check true removes nothing and says what would be lost, and in closes what ends and what runs on, with the plan for the yes. named: as in space.close."),
    cmd("tab.new", &[opt("name"), opt("space"), opt("machine"), opt("folder"), opt("argv"), opt("task"), opt("mod"), opt("props"), opt("focus"), opt("env")],
        "Make a tab in a space (default: the selected one; name default: none, so it's called after its first agent) with a terminal in folder (default: the focused terminal's), optionally an agent (argv) and its first message (task); or with a mod as its only pane (`mod`, its `props`: a file, a board). It is shown at once; focus false adds it last in its space and keeps the shown space and the target space's selected tab. With no space open, a person's new tab starts a space (as space.new). machine starts it on that machine, \"\" on this computer: in the part that the space has there, or in a new one in folder (a person is asked for it; default: the home there). env as in space.new."),
    cmd("tab.close", &[opt("id"), opt("confirmed"), opt("keep_agents"), opt("named"), opt("plan")], "Close a tab and end the programs that are seen in it, also those of other machines. One of it that was moved to another tab runs on there. A person is asked first while agents that it started are working or blocked, when something in it runs on, and before the last tab of a space, unless confirmed. The question names what ends and what runs on. named: as in space.close. With keep_agents true, its agents run on in the background, and only the rest ends. Without an id, the view of a sub-agent that is in front closes, and nothing ends."),
    cmd("tab.rename", &[opt("id"), opt("name")], "Rename a tab (asks the person when no name; an empty name: called after its first agent again)."),
    cmd("tab.move", &[opt("id"), opt("index"), opt("by")], "Move a tab (the active one if no id) to a position in its space (1 = first), or `by` places left (-) or right (+), wrapping."),
    cmd("tab.merge", &[opt("id"), opt("to"), opt("place"), opt("focus")],
        "Move a whole tab (the active one if no id) into another tab, with its splits as they are; its programs run on. to is the id of a pane (the tab goes beside that one) or of a tab (beside all of it); a person is asked without it. place is the side: \"right\" (default), \"left\", \"up\" or \"down\". The tab and its name go; a tab with one pane gives that pane the name. Into a tab of another machine the programs are only seen there, and run on where they are. In another space the panes get new ids, and a space closes with its last tab. It is shown there unless focus is false."),
    cmd("tab.drag", &[req("id"), opt("to")], "For a tab bar, when the left button goes down on a tab: let go over a pane, the tab goes beside that one (as tab.merge). Nothing happens when it is let go elsewhere. to is another tab that the pointer rests on meanwhile: it comes to the front, if the first one is still dragged."),
    cmd("pane.split", &[req("direction"), opt("pane"), opt("argv"), opt("mod"), opt("props"), opt("ratio"), opt("focus"), opt("env")],
        "Split a pane (default: the focused one) \"right\" or \"down\" with a new terminal, or with a mod (`mod`, its `props`) beside it. ratio: the part that the split pane keeps, between 0 and 1 (default 0.5; 0.7 gives the new one 30%). focus false leaves the keyboard where it is. env as in space.new."),
    cmd("pane.move", &[opt("to"), opt("pane"), opt("place"), opt("focus")],
        "Move a pane (default: the focused one); its program runs on. to is \"tab\" (a new tab in its space), \"space\" (a new space), the id of a space (a new tab there), of a tab (beside its focused pane) or of a pane (beside that one); a person is asked without it. \"left\", \"right\", \"up\" or \"down\" is one step to that side in its tab: past or into what is beside it, or out of its row or column; at the edge it stays. place is its side of the pane it goes beside: \"right\" (default), \"left\", \"up\" or \"down\". In a tab of another machine the program is only seen there, and runs on where it is; \"tab\" gives it back a tab on its own machine. In another space it gets a new id, which is in the answer. It is shown there unless focus is false."),
    cmd("pane.drag", &[req("over"), opt("leave")], "For a tab bar, while one of panes() is dragged: the pointer is over this tab (its id), or over the free part beside the tabs (\"new\"). leave true: it left that again. A tab comes to the front after 300 ms, with all its panes, and the drag goes on there. Let go on a tab, the pane goes right of the active one there; on \"new\" it gets a tab of its own. Without a drag nothing happens."),
    cmd("pane.close", &[opt("pane"), opt("confirmed"), opt("named"), opt("plan")], "Close a pane and end its terminal. A person is asked first while agents that it started are working or blocked, and when its machine is away and it runs on, unless confirmed. The question names what ends. named: as in space.close. Without a pane, the view of a sub-agent that is in front closes, and nothing ends."),
    cmd("terminal.open", &[opt("argv"), opt("folder"), opt("place"), opt("name"), opt("ratio"), opt("focus"), opt("env")], "Start a terminal: as a new tab (place \"tab\", default), or \"right\"/\"down\" of the focused pane. ratio and focus as in pane.split, env as in space.new."),
    cmd("shell.run", &[req("line"), opt("place"), opt("folder"), opt("name"), opt("width"), opt("height")], "Run a line in the person's shell, on the shown space's machine and in its folder: over the tab (place \"popup\", default; width and height up to 1 are shares of the window, more are px), as a \"tab\", \"right\" or \"down\" of the focused pane, or in the \"background\", where only a failure shows. APOLLO_ACTIVE_WORKSPACE_ID, _TAB_ID, _PANE_ID, _TERMINAL_ID and _PANE_CWD tell it what was in front."),
    cmd("terminal.keep", &[req("terminal"), opt("place")], "Give a running terminal without a pane (a sub-agent, an agent in the background) a pane: a new tab in the space of the agent that started it, or \"right\"/\"down\". One in the background goes back to the space it came from, while that is there."),
    cmd("terminal.park", &[req("terminal")], "Take a terminal's pane away and disable core keep; it keeps running (a sub-agent shows under its parent again)."),
    cmd("terminal.start_again", &[opt("terminal"), opt("folder")], "Start a terminal that waits because its folder is gone, with its conversation: in this folder (asks the person when no folder). Default: the focused one. It starts by itself when its folder is back."),
    cmd("terminal.right_click", &[req("to"), opt("terminal")], concat!("Where right-clicks in a terminal (default: the focused one) go when its program takes the mouse: \"program\" or \"menu\" (", crate::brand::name!(), "'s, the default). Shift+right-click is always the menu.")),
    cmd("terminal.pin", &[req("terminal"), req("pinned")], "Pin an agent to the top of the agent lists (pinned true) or unpin it (false). Pins are kept with the terminal, so every client shows them, and end with it."),
    cmd("terminal.kill", &[req("terminal"), opt("confirmed"), opt("named"), opt("plan")], "End a terminal and its sub-agents. A person is asked first while agents that it started are working or blocked, unless confirmed. The question names what ends. named: as in space.close. Spare branches whose first sub-agent has a pane or an apollo.space label. Core still applies parent-lifetime rules."),
    // What you see.
    cmd("space.select", &[opt("index"), opt("id")], "Show a space (by position or id)."),
    cmd("space.next", &[], "Show the next space."),
    cmd("space.prev", &[], "Show the previous space."),
    cmd("tab.select", &[opt("index"), opt("id")], "Show a tab (by position in the space, or id)."),
    cmd("tab.settle", &[opt("id")], "Put a tab away on this screen (default: the shown one): out of the lists, still running. It comes back when shown or when an agent in it needs you."),
    cmd("tab.unsettle", &[opt("id")], "Bring a settled tab back to the lists."),
    cmd("tab.next", &[], "Show the next tab."),
    cmd("tab.prev", &[], "Show the previous tab."),
    cmd("pane.zoom", &[opt("pane")], "Show only this pane of its tab, or all again."),
    cmd("pane.rename", &[opt("pane"), opt("name")], "Name a pane (default: the focused one; asks the person when no name; an empty name: unnamed again)."),
    cmd("pane.focus", &[opt("pane"), opt("terminal")], "Focus a pane (or the pane showing a terminal). With both, a sub-agent that is shown in the pane for now stays there."),
    cmd("pane.go", &[req("direction")], "Focus the pane or focusable mod to the \"left\", \"right\", \"up\" or \"down\"."),
    cmd("pane.next", &[], "Focus the next pane of the tab, and after the last one the first."),
    cmd("pane.prev", &[], "Focus the previous pane of the tab."),
    cmd("pane.last", &[], "Go back to the pane that was focused before, also in another tab or space. Again: back to this one."),
    cmd("pane.resize", &[req("direction"), opt("pane"), opt("px"), opt("share")], "Move the border of a pane (default: the focused one) \"left\", \"right\", \"up\" or \"down\" by px (default 40), like dragging the divider; or give the pane a share (0 to 1) of the split in that direction, also in a tab in the back."),
    cmd("pane.info", &[opt("pane")], "Say where a pane is in its tab (default: the focused one): its place and size in px and in columns and rows, its share of the splits around it, and the pane on each side."),
    cmd("pane.swap", &[opt("direction"), opt("pane"), opt("target")], "Swap a pane (default: the focused one) with its neighbor in a direction, or with another pane of its tab (target). Give exactly one of direction or target."),
    cmd("terminal.peek", &[req("terminal")], "Peek at a running terminal over the tab, with keep-as-tab and close controls."),
    cmd("terminal.show", &[opt("terminal"), opt("pane")], "Show a terminal in a pane for now, in place of its own (no terminal: back)."),
    cmd("terminal.select_all", &[opt("terminal")], "Select a terminal's whole screen and scrollback (default: the focused one), ready to copy. On the alternate screen, select only that screen."),
    cmd("terminal.select", &[opt("terminal"), opt("at"), opt("to"), opt("mode")], "Start a terminal selection (default: the focused one), replacing the old selection. at defaults to \"cursor\" or takes {row, col}: zero-based cells, rows from the top of the history including the active screen. mode is \"cell\" (default), \"word\" or \"line\" (like double/triple click). With to: {row, col}, the endpoints are exact and the view follows to. Line mode with to selects whole screen rows. Mods read the inclusive endpoints from focused().selection or terminals(); selection.end is the moving end."),
    cmd("terminal.adjust_selection", &[opt("terminal"), req("direction")], "Move the selection's moving end: left, right, up, down, page_up, page_down, home, end, line_start or line_end. The view follows the moving end. Fails if there is no selection. Defaults to the focused terminal."),
    cmd("terminal.clear_selection", &[opt("terminal")], "Clear a terminal's selection (default: the focused one)."),
    cmd("terminal.copy", &[], "Copy the focused terminal's selection. With nothing selected, that key goes to the program."),
    cmd("terminal.scroll", &[opt("lines"), opt("pages"), opt("to"), opt("terminal")], concat!("Scroll a terminal's view of its history (default: the focused one). Give exactly one of: lines (a whole number; negative goes up, toward history), pages (a number, fractions allowed; one page is the terminal's rows), to: \"top\" (oldest history) or \"bottom\" (the live screen). This scrolls ", crate::brand::name!(), "'s view, not the program.")),
    cmd("terminal.clear", &[opt("terminal")], "Empty a terminal (default: the focused one): its screen and its history go, the line you are typing stays. A program that draws its own screen is left alone (cleared false)."),
    cmd("terminal.history", &[opt("terminal")], "Open everything a terminal (default: the focused one) has printed in an editor, on the machine of that terminal: $VISUAL, else $EDITOR, else the first one found of those that Changes opens files with. One that runs in a terminal opens in a new tab."),
    cmd("terminal.send_key", &[req("keys"), opt("terminal")], "Send one key in keys.json syntax, such as ctrl-b, to a terminal (default: the focused one). It uses the program's current keyboard mode and goes through the same connection as typing. The terminal must have a view."),
    cmd("terminal.paste", &[], "Paste into the focused terminal (copied files as if dropped; an image alone as terminal.paste_image pastes it)."),
    cmd("terminal.paste_image", &[], "Ctrl+V: the clipboard's image as a file on the focused terminal's machine, when that's another one; on Windows, paste clipboard text; otherwise Ctrl+V goes to the terminal."),
    cmd("terminal.search", &[], "Search the focused terminal's screen and scrollback; the find bar and query stay with that terminal."),
    cmd("agent.focus", &[req("terminal")], "Show an agent, sub-agents too: one without a pane opens over the tab."),
    cmd("agent.rename", &[opt("terminal"), opt("name"), opt("kind")], concat!("Name an agent, sub-agents too (default: the one shown; asks the person when no name; an empty name: called by its own title again). A name means one agent on its machine, and commands take it as terminal; one that is in use is refused. apollo-core keeps it, so it is back after a restart, in every window and in ", crate::brand::name!(), " TUI. With kind: only if that kind of agent still runs there.")),
    cmd("hooks.list", &[], "List the commands that mods and plugins run on events (apollo-plugin.toml), and whether each runs."),
    cmd("hooks.runs", &[opt("id"), opt("limit")], "What those commands did in this session, the newest last: how each ended and what it wrote. id: of one mod or plugin. limit: 50 by default, at most 200."),
    cmd("agent.background", &[opt("terminal")], "Take an agent's pane away (default: the one shown). It runs on in the background, also after a restart; terminal.keep brings it back, and terminal.kill ends it."),
    cmd("sidebar.group", &[opt("by")], "Group the sidebar by \"machine\" or by \"space\" (without by: the other one). Only what the sidebar shows changes."),
    cmd("agent.sort", &[req("by")], "Order the agent lists: by \"space\", or by \"priority\" (those that need you first)."),
    cmd("agent.interrupt", &[opt("terminal")], "Press an agent's stop key (default: the focused one)."),
    // Other machines. `machine` defaults to the shown space's, else to the only one.
    cmd("machine.add", &[opt("target")], "Add a machine by how ssh reaches it (user@host): a dialog that signs in and installs apollo-core for the person; a script only adds one that is ready."),
    cmd("machine.connect", &[opt("machine")], "Connect a machine again now, also one that was disconnected."),
    cmd("machine.disconnect", &[opt("machine")], "Disconnect a machine. Its terminals keep running there, and it stays in the sidebar until it is connected again."),
    cmd("machine.rename", &[opt("machine"), opt("name")], "Name a machine, upper case and spaces too (asks the person when no name). Commands and addresses use the name in small letters, with - for a space."),
    cmd("machine.update", &[opt("machine")], "Copy this computer's apollo-core to a machine. Its terminals keep running."),
    cmd("machine.remove", &[opt("machine"), opt("confirmed")], "Forget a machine (asks first unless confirmed). Its terminals keep running there."),
    cmd("agent.next", &[], "Show the next agent, in the order the agents list shows them."),
    cmd("agent.prev", &[], "Show the previous agent."),
    cmd("agent.select", &[req("index")], "Show an agent by position (1 = first), in the same navigation order as `agent.next`."),
    cmd("agent.alert", &[], "Go to the agent of the newest alert that still waits for you, and take its message away."),
    cmd("layout.switch", &[opt("name")], "Show a layout (layouts/<name>.json), or the next one."),
    cmd("layout.clone", &[req("name"), opt("as")], "Duplicate and show a layout, using the requested destination or the next available copy name."),
    cmd("mod.clone", &[req("name"), opt("as")], "Duplicate a mod as <name>-copy (or as)."),
    cmd("layout.set", &[req("layout")], "Replace a personal layout tree; shipped layouts accept only click/look fields (not structure)."),
    cmd("layout.toggle", &[req("id")], "Hide or show a layout node."),
    cmd("layout.show", &[req("id")], "Show a layout node."),
    cmd("layout.hide", &[req("id")], "Hide a layout node."),
    cmd("layout.resize", &[req("id"), opt("px"), opt("weight")], "Size a layout node."),
    cmd("layout.select", &[req("stack"), req("child")], "Show one child of a stack."),
    cmd("layout.reset", &[opt("name")], "Reset a shipped layout and its clicks (the old file is kept aside)."),
    cmd("mod.open", &[req("name")], "Toggle a mod as the overlay its mod.json describes; calling again closes it."),
    cmd("overlay.close", &[opt("id")], "Close an overlay (default: the top dialog or popup)."),
    // The app.
    cmd("app.help", &[], "Toggle the keys dialog."),
    cmd("app.welcome", &[], "Show the welcome again."),
    cmd("app.whats_new", &[], "Open the GitHub Releases page, which lists what each release changed."),
    cmd("app.palette", &[], "Toggle the command palette: every command by name, with its key; calling again closes it."),
    cmd("app.settings", &[opt("section")], "Open Settings. Sections are look, machines, agents, alerts, updates, and keyboard (macOS only)."),
    cmd("app.check_updates", &[], concat!("Look for a newer apollo-core and ", crate::brand::name!(), " release now. ", crate::brand::name!(), " never updates itself: new versions are on the Releases page.")),
    cmd("app.download_update", &[], "Open the Releases page to download the app manually, like app.update. No files are installed."),
    cmd("app.notify", &[req("title"), opt("body"), opt("level")], "Show a message, as Settings > Alerts says how: a title and a line of text (body). level is info (default), success, warning or error."),
    cmd("app.test_notification", &[], "Send a test system notification now (macOS asks for permission the first time)."),
    cmd("app.update_core", &[], "Update apollo-core to its latest release of this generation; terminals keep running."),
    cmd("app.reset", &[], "The escape hatch: set the shown layout and keys aside, back to the default screen."),
    cmd("app.theme", &[req("name")], "Use a theme (a preset or themes/<name>.json)."),
    cmd("app.zoom_in", &[], "Make everything bigger."),
    cmd("app.zoom_out", &[], "Make everything smaller."),
    cmd("app.zoom_reset", &[], "Back to normal size."),
    cmd("app.update", &[], concat!("Open the newest ", crate::brand::name!(), " release on the Releases page to download it. ", crate::brand::name!(), " never installs itself.")),
    cmd("app.restart", &[], "Restart the app without installing updates. Your terminals keep running."),
    cmd("app.quit", &[], "Quit (macOS)."),
    cmd("app.hide", &[], "Hide the app (macOS)."),
    cmd("app.hide_others", &[], "Hide other apps (macOS)."),
    cmd("app.show_all", &[], "Show all apps (macOS)."),
    cmd("window.close", &[], "Close the window: quits, and on macOS hides the app (as the red button)."),
    cmd("window.minimize", &[], "Minimize the window."),
    cmd("window.maximize", &[], "Maximize the window, or back."),
];

pub fn find(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name == name)
}

/// A key's `name:value` shorthand: the value fills the first argument (a
/// number fills `index` when there is one).
pub fn shorthand(c: &Command, value: &str) -> Value {
    let index = value.parse::<u64>().ok().filter(|_| c.args.iter().any(|a| a.name == "index"));
    match (index, c.args.first()) {
        (Some(i), _) => json!({ "index": i }),
        (None, Some(a)) => json!({ a.name: value }),
        (None, None) => Value::Null,
    }
}

/// Reject misspelled arguments before a command can use its current-target default.
/// Null is the argument-free form used by keys and mods.
pub fn validate_args(c: &Command, args: &Value) -> Result<(), String> {
    let valid = if c.args.is_empty() { "none".into() } else { c.args.iter().map(|a| a.name).collect::<Vec<_>>().join(", ") };
    match args {
        Value::Null => Ok(()),
        Value::Object(args) => {
            let unknown: Vec<_> = args.keys().filter(|key| !c.args.iter().any(|a| a.name == key.as_str())).map(String::as_str).collect();
            if !unknown.is_empty() {
                return Err(format!("{}: unknown argument(s): {}; valid arguments: {valid}", c.name, unknown.join(", ")));
            }
            for (key, value) in args {
                if matches!(key.as_str(), "id" | "pane" | "space" | "terminal" | "target") && !value.is_string() && !value.is_null() {
                    return Err(format!("{}: argument {key} must be a string (or null to omit it)", c.name));
                }
                // A list that is none would be no limit at all.
                if key == "named" && !value.is_null() && !value.as_array().is_some_and(|all| all.iter().all(Value::is_string)) {
                    return Err(format!("{}: {key} is a list of terminals, as [\"t1\", \"t2\"]", c.name));
                }
                if key == "plan" && !value.is_null() && !value.is_string() { return Err(format!("{}: plan is a text", c.name)); }
                // "true" is no yes, and must not count as a no either: a command would do what it was only asked about.
                if !value.is_boolean() && !value.is_null() && schema::is_yes_or_no(c.name, key) {
                    return Err(format!("{} {key} is true or false", c.name));
                }
            }
            Ok(())
        }
        _ => Err(format!("{}: arguments must be an object; valid arguments: {valid}", c.name)),
    }
}

/// The first required argument that's missing (an empty string counts as missing).
pub fn missing(c: &Command, args: &Value) -> Option<&'static str> {
    c.args.iter().filter(|a| a.required).map(|a| a.name).find(|k| match args.get(k) {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        _ => false,
    })
}

/// The list as data, for `apollo-app commands` and mods.
pub fn listing() -> Value {
    Value::Array(
        COMMANDS
            .iter()
            .map(|c| {
                let args: Vec<Value> = c.args.iter().map(|a| json!({ "name": a.name, "required": a.required })).collect();
                json!({ "name": c.name, "args": args, "about": c.about })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The guide agents read (written to the home folder) names every command.
    #[test]
    fn the_guide_names_every_command() {
        let guide = include_str!("../defaults/AGENTS.md");
        let missing: Vec<&str> = COMMANDS.iter().map(|c| c.name).filter(|n| !guide.contains(&format!("`{n}"))).collect();
        assert!(missing.is_empty(), "defaults/AGENTS.md (## Commands) doesn't name: {missing:?}");
    }

    /// Apollo never updates itself: update texts send people to the Releases page.
    #[test]
    fn update_texts_point_at_the_releases_page() {
        for name in ["app.check_updates", "app.update", "app.download_update"] {
            let about = find(name).unwrap().about;
            assert!(about.contains("Releases page"), "{name}: {about}");
        }
        let settings = include_str!("../defaults/frame/settings/pages/updates.js");
        assert!(!settings.contains("looks for both") && settings.contains("Releases page"));
        assert!(!settings.contains("Restart to update"), "Apollo never installs itself");
    }

    #[test]
    fn unknown_arguments_are_rejected_for_every_command() {
        for c in COMMANDS {
            let error = validate_args(c, &json!({ "typo": "target" })).unwrap_err();
            assert!(error.contains(c.name), "{error}");
            assert!(error.contains("unknown argument(s): typo"), "{error}");
            assert!(error.contains("valid arguments:"), "{error}");
            assert!(validate_args(c, &Value::Null).is_ok());
            assert!(validate_args(c, &json!({})).is_ok());
            assert!(validate_args(c, &json!(["target"])).is_err());
            let args: serde_json::Map<String, Value> = c.args.iter().map(|a| (a.name.into(), if schema::is_yes_or_no(c.name, a.name) { json!(true) } else if a.name == "named" { json!(["target"]) } else { json!("target") })).collect();
            assert!(validate_args(c, &Value::Object(args)).is_ok());
        }
        let close = find("space.close").unwrap();
        assert_eq!(validate_args(close, &json!({"space": "X", "confirmed": true})),
            Err("space.close: unknown argument(s): space; valid arguments: id, all, confirmed, named, plan".into()));
        assert!(validate_args(close, &json!({"id": "X", "confirmed": true})).is_ok());
    }

    #[test]
    fn malformed_targets_cannot_fall_back_to_the_current_work() {
        for (name, arg) in [("tab.close", "id"), ("pane.close", "pane"), ("space.close", "id"), ("tab.new", "space"), ("terminal.show", "terminal"), ("pane.swap", "pane"), ("pane.swap", "target")] {
            let c = find(name).unwrap();
            for value in [json!(123), json!(false), json!([]), json!({"id": "target"})] {
                let error = validate_args(c, &json!({arg: value})).unwrap_err();
                assert!(error.contains(name) && error.contains(arg), "{error}");
            }
            // Null keeps its existing omitted-argument meaning for optional targets.
            for value in [Value::Null, json!("target")] {
                assert!(validate_args(c, &json!({arg: value})).is_ok());
            }
        }
    }

    /// A script that passes "true" must not have done what it only asked about.
    #[test]
    fn a_text_is_no_yes_and_no_no() {
        let mut found = std::collections::BTreeSet::new();
        for c in COMMANDS {
            for a in c.args.iter().filter(|a| schema::is_yes_or_no(c.name, a.name)) {
                found.insert(a.name);
                for wrong in [json!("true"), json!("false"), json!(""), json!(1), json!(0), json!([]), json!({})] {
                    assert_eq!(validate_args(c, &json!({ a.name: wrong })), Err(format!("{} {} is true or false", c.name, a.name)));
                }
                for right in [json!(true), json!(false), Value::Null] { assert_eq!(validate_args(c, &json!({ a.name: right })), Ok(())); }
            }
        }
        assert_eq!(found.into_iter().collect::<Vec<_>>(), ["all", "check", "confirmed", "focus", "keep_agents", "leave", "pinned"]);
    }

    #[test]
    fn names_are_unique_and_shorthand_fills_the_first_argument() {
        let mut names: Vec<&str> = COMMANDS.iter().map(|c| c.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), COMMANDS.len());
        assert_eq!(shorthand(find("tab.select").unwrap(), "3"), json!({ "index": 3 }));
        assert_eq!(shorthand(find("agent.select").unwrap(), "3"), json!({ "index": 3 }));
        assert_eq!(shorthand(find("pane.split").unwrap(), "right"), json!({ "direction": "right" }));
        let move_ = find("space.move").unwrap();
        assert_eq!(missing(move_, &json!({ "id": " ", "index": 1 })), Some("id"));
        assert_eq!(missing(move_, &json!({ "id": "sp1", "index": 1 })), None);
        // Names are optional: none is Apollo's automatic one.
        assert_eq!(missing(find("space.new").unwrap(), &json!({})), None);
    }
}
