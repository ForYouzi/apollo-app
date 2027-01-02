//! What every command takes and answers, as JSON Schema: `apollo-app commands --schema`.
//! In a test build each answer of the window is held against it.

use super::{COMMANDS, Command};
use serde_json::{Map, Value, json};

/// The type of an argument. Every one in `COMMANDS` has one here.
fn arg(command: &str, name: &str) -> Option<Value> {
    let words = |list: &[&str]| json!({ "type": "string", "enum": list });
    let cell = || json!({ "type": "object", "properties": { "row": { "type": "integer", "minimum": 0 }, "col": { "type": "integer", "minimum": 0 } }, "required": ["row", "col"] });
    Some(match (command, name) {
        ("pane.move", "to") => json!({ "type": "string", "description": "tab, space, left, right, up, down, or the id of a space, tab or pane." }),
        ("tab.merge" | "pane.move", "place") => words(&["left", "right", "up", "down"]),
        ("pane.drag", "over") => json!({ "type": "string", "description": "The id of a tab, or new." }),
        ("pane.drag", "leave") => json!({ "type": "boolean" }),
        ("tab.drag", "to") => json!({ "type": "string", "description": "The id of a tab." }),
        ("tab.merge", "to") => json!({ "type": "string", "description": "The id of a tab or pane." }),
        ("app.notify", "level") => words(&["info", "success", "warning", "error"]),
        (_, "ratio") => json!({ "type": "number", "exclusiveMinimum": 0, "exclusiveMaximum": 1 }),
        (_, "env") => json!({ "type": "object", "additionalProperties": { "type": "string" } }),
        ("terminal.open" | "terminal.keep", "place") => words(&["tab", "right", "down"]),
        ("shell.run", "place") => words(&["popup", "tab", "right", "down", "background"]),
        ("pane.split", "direction") => words(&["right", "down"]),
        ("terminal.adjust_selection", "direction") => words(&["left", "right", "up", "down", "page_up", "page_down", "home", "end", "line_start", "line_end"]),
        (_, "direction") => words(&["left", "right", "up", "down"]),
        ("sidebar.group", "by") => words(&["space", "machine"]),
        ("agent.sort", "by") => words(&["space", "priority"]),
        ("tab.move", "by") => json!({ "type": "integer" }),
        ("terminal.right_click", "to") => words(&["program", "menu"]),
        ("terminal.scroll", "to") => words(&["top", "bottom"]),
        ("terminal.select", "to") => cell(),
        ("terminal.select", "at") => json!({ "anyOf": [{ "const": "cursor" }, cell()] }),
        ("terminal.select", "mode") => words(&["cell", "word", "line"]),
        ("pane.resize", "share") => json!({ "type": "number", "exclusiveMinimum": 0, "exclusiveMaximum": 1 }),
        ("shell.run", "width" | "height") => json!({ "type": "number", "exclusiveMinimum": 0 }),
        (_, "named" | "stays") => json!({ "type": "array", "items": { "type": "string" } }),
        ("space.join", "with") => json!({ "type": "string", "description": "The id of a space on another machine." }),
        (_, "argv") => json!({ "type": "array", "items": { "type": "string" } }),
        ("worktree.remove", "force") => json!({ "anyOf": [yes(), { "type": "object", "description": "What may be lost, as `loses` of an earlier answer says it." }] }),
        (_, "focus" | "confirmed" | "pinned" | "check" | "keep_agents" | "all") => json!({ "type": "boolean" }),
        (_, "index") => json!({ "type": "integer", "minimum": 1 }),
        ("hooks.runs", "limit") => json!({ "type": "integer", "minimum": 1, "maximum": 200 }),
        (_, "lines") => json!({ "type": "integer" }),
        (_, "px" | "weight" | "pages") => json!({ "type": "number" }),
        (_, "props") => json!({ "description": "Any JSON: the mod says what it takes." }),
        (_, "layout") => json!({ "type": "object", "description": "A layout tree, as in layouts/<name>.json." }),
        (_, "name" | "folder" | "tab" | "task" | "machine" | "id" | "space" | "pane" | "terminal" | "target" | "kind" | "mod" | "as" | "line" | "branch" | "from" | "path"
            | "stack" | "child" | "section" | "keys" | "color" | "title" | "body") => json!({ "type": "string" }),
        _ => return None,
    })
}

/// Whether an argument is just true or false.
pub(super) fn is_yes_or_no(command: &str, name: &str) -> bool { arg(command, name) == Some(yes()) }

/// Left out and null are the same.
fn or_null(mut schema: Value) -> Value {
    if let Some(list) = schema.get_mut("enum").and_then(Value::as_array_mut) { list.push(Value::Null); }
    if let Some(kind) = schema.get_mut("type") { *kind = json!([kind.take(), "null"]); }
    if let Some(list) = schema.get_mut("anyOf").and_then(Value::as_array_mut) { list.push(json!({ "type": "null" })); }
    schema
}

fn args(command: &Command) -> Value {
    let properties: Map<String, Value> = command.args.iter().map(|a| {
        let schema = arg(command.name, a.name).unwrap_or_else(|| json!({}));
        (a.name.to_owned(), if a.required { schema } else { or_null(schema) })
    }).collect();
    let required: Vec<_> = command.args.iter().filter(|a| a.required).map(|a| a.name).collect();
    json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
}

/// An object: a name with `?` can be left out, and one with `~` can be null.
fn object(fields: &[(&str, Value)]) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for (name, schema) in fields {
        let plain = name.trim_end_matches(['?', '~']);
        properties.insert(plain.into(), if name.ends_with('~') { or_null(schema.clone()) } else { schema.clone() });
        if !name.ends_with('?') { required.push(plain); }
    }
    json!({ "type": "object", "properties": properties, "required": required })
}

fn text() -> Value { json!({ "type": "string" }) }
fn number() -> Value { json!({ "type": "number" }) }
fn yes() -> Value { json!({ "type": "boolean" }) }
fn list(items: Value) -> Value { json!({ "type": "array", "items": items }) }

/// What a command answers when it worked. One that failed answers `error`.
fn answer(command: &str) -> Value {
    let done = || object(&[("ok", json!({ "const": true }))]);
    let core = |of: &str| json!({ "type": "object", "description": format!("What apollo-core answers to {of}, or ok when nothing had to change.") });
    match command {
        "space.new" => object(&[("space", text()), ("tab", text()), ("terminal", text())]),
        "tab.new" => object(&[("space", text()), ("tab", text()), ("terminal?", text()), ("pane?", text())]),
        "pane.split" => object(&[("pane", text()), ("terminal?", text())]),
        "terminal.open" => object(&[("terminal", text()), ("space?", text()), ("tab?", text()), ("pane?", text())]),
        "shell.run" => json!({ "anyOf": [done(), object(&[("terminal", text()), ("space?", text()), ("tab?", text()), ("pane?", text())])] }),
        "pane.move" | "tab.merge" => object(&[("space", text()), ("tab", text()), ("pane", text())]),
        // An editor with a window of its own is just opened; one in a terminal gets a tab.
        "terminal.history" => json!({ "anyOf": [done(), object(&[("space", text()), ("tab", text()), ("terminal", text())])] }),
        "terminal.clear" => object(&[("cleared", yes())]),
        "app.notify" => object(&[("message", text())]),
        "hooks.list" => object(&[("hooks", list(object(&[("id", text()), ("client", text()), ("event~", text()), ("command", list(text())), ("folder", text()), ("runs", yes())])))]),
        "hooks.runs" => object(&[("runs", list(object(&[
            ("id", text()), ("event~", text()), ("command", list(text())), ("state", json!({ "type": "string", "enum": ["running", "done", "failed", "lost", "refused"] })), ("exit_code~", number()),
            ("started_ms", number()), ("ended_ms~", number()), ("stdout", text()), ("stderr", text()), ("cut", yes()),
        ])))]),
        "terminal.keep" => object(&[("pane?", text()), ("tab?", text()), ("terminal?", text()), ("pending?", yes())]),
        "terminal.park" => object(&[("terminal", text()), ("pending", yes())]),
        "pane.info" => object(&[
            ("pane", text()), ("tab", text()), ("space", text()), ("terminal~", text()), ("zoomed", yes()),
            ("x", number()), ("y", number()), ("width", number()), ("height", number()), ("tab_width", number()), ("tab_height", number()),
            ("columns~", json!({ "type": "integer" })), ("rows~", json!({ "type": "integer" })),
            ("share", object(&[("width~", number()), ("height~", number())])),
            ("left~", text()), ("right~", text()), ("up~", text()), ("down~", text()),
        ]),
        "pane.resize" => json!({ "anyOf": [done(), object(&[("share~", number())])] }),
        "worktree.list" => object(&[
            ("repo~", text()), ("main?", text()), ("folder", text()), ("linked?", yes()), ("home", text()), ("directory~", text()), ("directory_error?", text()),
            ("worktrees", list(object(&[("path", text()), ("branch~", text()), ("space~", text())]))),
        ]),
        "worktree.new" => json!({ "anyOf": [done(), object(&[("path", text()), ("branch", text()), ("space?", text()), ("tab?", text()), ("terminal?", text())])] }),
        "worktree.open" => json!({ "anyOf": [done(), object(&[("path", text()), ("branch~", text()), ("space", text()), ("tab?", text()), ("terminal?", text())])] }),
        "worktree.remove" => json!({ "anyOf": [done(), object(&[("path", text()), ("branch~", text()), ("loses", json!({ "type": "object" })), ("closes?", object(&[("named", list(text())), ("stays", list(text())), ("says", list(text()))]))])] }),
        "space.close" | "tab.close" | "pane.close" => object(&[("ok", json!({ "const": true })), ("ended_elsewhere?", list(text())), ("ends_later?", list(text())), ("runs_on?", list(text()))]),
        "agent.interrupt" => core("terminal.interrupt"),
        "terminal.start_again" => core("terminal.recover"),
        "machine.remove" => core("machine.rm"),
        c if c.starts_with("machine.") => core(c),
        _ => done(),
    }
}

fn status() -> Value {
    object(&[
        ("zoom", number()), ("font_size", number()), ("ui_font_size", number()), ("space~", text()), ("tab~", text()), ("focused_pane~", text()),
        ("layout", text()), ("agent~", text()), ("agent_name~", text()),
        ("terminals", list(object(&[("terminal", text()), ("agent_name~", text())]))),
        ("floats", json!({ "type": "object", "description": "Each floating block by its id: where it is." })),
        ("overlays", list(json!({ "type": ["string", "null"] }))), ("errors", list(text())),
    ])
}

fn world() -> Value {
    let tab = object(&[("id", text()), ("name", text()), ("active", yes()), ("settled", yes()), ("terminals", list(json!({ "$ref": "#/$defs/terminal" })))]);
    let space = object(&[("id", text()), ("name", text()), ("folder", text()), ("machine~", text()), ("active", yes()), ("tabs", list(tab))]);
    object(&[("spaces", list(space)), ("background", list(json!({ "$ref": "#/$defs/terminal" }))), ("recent", list(object(&[("name", text()), ("folder", text())])))])
}

pub fn document() -> Value {
    let commands: Map<String, Value> = COMMANDS.iter().map(|c| (c.name.to_owned(), json!({ "about": c.about, "args": args(c), "answer": answer(c.name) }))).collect();
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": concat!("apollo-app ", env!("CARGO_PKG_VERSION")),
        "description": "`apollo-app do <command>` takes `args` and prints `answer`, or `error` with exit code 1. `ls` and `status` print what is under their names.",
        "commands": commands,
        "ls": world(),
        "status": status(),
        "error": object(&[("error", text())]),
        "$defs": { "terminal": object(&[
            ("terminal", text()), ("pane~", text()), ("status~", text()), ("app~", text()), ("name~", text()), ("agent_name~", text()),
            ("names", object(&[("agent", text()), ("short", text()), ("given", yes()), ("tab~", text()), ("workspace~", text()), ("folder", text()), ("cwd", text())])),
            ("sub_agents", list(text())), ("started", list(json!({ "$ref": "#/$defs/terminal" }))),
        ]) },
    })
}

/// Why a value isn't what a schema says; the parts of JSON Schema that are used here.
#[cfg(test)]
fn misfit(schema: &Value, value: &Value) -> Option<String> {
    if schema["$ref"].is_string() { return misfit(&document()["$defs"]["terminal"], value); }
    if let Some(options) = schema["anyOf"].as_array() {
        return options.iter().all(|s| misfit(s, value).is_some()).then(|| format!("{value} is none of {options:?}"));
    }
    if schema.get("const").is_some_and(|c| c != value) { return Some(format!("{value} is not {}", schema["const"])); }
    if schema["enum"].as_array().is_some_and(|e| !e.contains(value)) { return Some(format!("{value} is not in {}", schema["enum"])); }
    let kinds: Vec<&str> = match &schema["type"] {
        Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).collect(),
        kind => kind.as_str().into_iter().collect(),
    };
    let is = |kind: &str| match kind {
        "string" => value.is_string(), "boolean" => value.is_boolean(), "null" => value.is_null(), "array" => value.is_array(), "object" => value.is_object(),
        "integer" => value.is_i64() || value.is_u64(), "number" => value.is_number(), other => panic!("no such type: {other}"),
    };
    if !kinds.is_empty() && !kinds.iter().any(|k| is(k)) { return Some(format!("{value} is not {kinds:?}")); }
    if let Some(fields) = value.as_object() {
        if let Some(missing) = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).find(|k| !fields.contains_key(*k)) { return Some(format!("{value} has no {missing}")); }
        for (name, field) in fields {
            match schema["properties"].get(name) {
                Some(schema) => if let Some(why) = misfit(schema, field) { return Some(format!("{name}: {why}")); },
                None if schema["properties"].is_object() => return Some(format!("nothing says what {name} is")),
                None => {}
            }
        }
    }
    value.as_array().into_iter().flatten().find_map(|item| misfit(schema.get("items")?, item))
}

/// An answer of the window is what the schema promises (`ls`, `status` and every command).
#[cfg(test)]
pub fn hold(what: &str, value: &Value) {
    let document = document();
    let schema = document["commands"].get(what).map(|c| &c["answer"]).or_else(|| document.get(what));
    let (Some(schema), None, None) = (schema, value.get("error"), value.get("asked")) else { return };
    // These answer twice: that it began, then what it made or did.
    if value == &json!({ "ok": true }) && ["space.new", "tab.new", "pane.split", "terminal.open", "terminal.clear"].contains(&what) { return; }
    if let Some(why) = misfit(schema, value) { panic!("{what} answers what its schema doesn't say: {why}"); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_argument_and_answer_has_a_type() {
        for c in COMMANDS {
            for a in c.args { assert!(arg(c.name, a.name).is_some(), "{} {}: src/commands/schema.rs has no type for it", c.name, a.name); }
        }
        let document = document();
        let args = &document["commands"]["shell.run"]["args"];
        assert_eq!(args["properties"]["place"], json!({ "type": ["string", "null"], "enum": ["popup", "tab", "right", "down", "background", null] }));
        assert_eq!(document["commands"]["pane.close"]["args"]["properties"], json!({ "pane": { "type": ["string", "null"] }, "confirmed": { "type": ["boolean", "null"] }, "named": { "type": ["array", "null"], "items": { "type": "string" } }, "stays": { "type": ["array", "null"], "items": { "type": "string" } } }));
        assert_eq!(misfit(args, &json!({ "line": "lazygit", "place": "popup", "width": null })), None);
        for wrong in [json!({}), json!({ "line": 3 }), json!({ "line": "x", "place": "left" }), json!({ "line": "x", "typo": 1 })] {
            assert!(misfit(args, &wrong).is_some(), "{wrong}");
        }
        // The record of the terminal, as core gives it.
        assert_eq!(misfit(&document["commands"]["terminal.start_again"]["answer"], &json!({ "address": "t1", "state": "live", "pid": 9, "waiting": false })), None);
        let pane = json!({ "pane": "p1", "terminal": "t1" });
        assert_eq!(misfit(&document["commands"]["pane.split"]["answer"], &pane), None);
        assert!(misfit(&document["commands"]["pane.split"]["answer"], &json!({ "terminal": "t1" })).is_some());
        for history in [json!({ "ok": true }), json!({ "space": "w1", "tab": "w1:t2", "terminal": "t2" })] {
            assert_eq!(misfit(&document["commands"]["terminal.history"]["answer"], &history), None);
        }
    }
}
