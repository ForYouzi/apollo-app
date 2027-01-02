//! `apollo-app import <folder>`: a person's settings from another app home, once. Apollo is a fork
//! of herdr's app and had its home and its mod module; this is the one place that knows those names
//! (with the check of the Windows installer and the wiki's page on installing).
//!
//! It copies into an empty home and changes nothing in the folder it reads. Only what the person
//! made or changed comes along: shipped mods, layouts and themes are Apollo's own to write.

use crate::mods::{self, Installed};
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashSet};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

/// The module mods imported before, and what a mod that still does is told.
pub const MODULE: &str = "herdr";
pub const RENAMED: &str = "this module is called \"apollo\" now, and its hc() is apc(): write `import { ... } from \"apollo\"`";

/// Of the values all mods share: the ones that mean the same in a new home. Not the machines, or
/// colors and folded lists of spaces that aren't there.
const SHARED: &[&str] = &["agents.sort", "frame.welcomed", "layout", "sidebar.collapsed", "sidebar.group", "sidebar.width", "workspace.panels"];

pub fn run(args: &[String]) -> i32 {
    let [from] = args else {
        eprintln!("apollo-app import: give the folder to read, such as ~/.config/another-app");
        return 2;
    };
    match import(Path::new(from), &mods::app_dir()) {
        Ok(report) => {
            print!("{report}");
            0
        }
        Err(error) => {
            eprintln!("apollo-app import: {error}");
            1
        }
    }
}

/// All of it or nothing: the copy is made beside the home and moved in as the last step.
fn import(from: &Path, home: &Path) -> io::Result<String> {
    if !from.is_dir() {
        return Err(io::Error::other(format!("{} is not a folder", from.display())));
    }
    let (source, target) = (from.canonicalize()?, real(home)?);
    if source == target {
        return Err(io::Error::other("that is this home"));
    }
    if overlap(&source, &target) {
        return Err(io::Error::other(format!("{} and {} are in each other", from.display(), home.display())));
    }
    match std::fs::read_dir(&target) {
        Ok(mut entries) => if entries.next().is_some() {
            return Err(io::Error::other(format!("{} is not empty. Quit {}, move that folder aside, and try again.", home.display(), crate::brand::NAME)));
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(at(home)(error)),
    }
    let mut report = Report { from: from.to_owned(), ..Default::default() };
    for folder in ["layouts", "themes", "fonts", "mods"] {
        let folder = from.join(folder);
        if folder.try_exists().map_err(at(&folder))? { files(&folder, &target, &mut Vec::new(), &mut Report::default())?; } else { report.lost(&folder); }
    }

    if cfg!(windows) && target.is_dir() {
        fill_into(from, &target, &mut report)?;
        return Ok(report.text(from, home));
    }
    let parent = target.parent().unwrap_or(&target);
    std::fs::create_dir_all(parent).map_err(at(parent))?;
    let name = format!("{}.import-{}", target.file_name().unwrap_or_default().to_string_lossy(), std::process::id());
    let stage = parent.join(mods::available_name(parent, &name, "", |_| false));
    std::fs::create_dir(&stage).map_err(at(&stage))?;
    if let Err(error) = fill(from, &stage, &mut report).and_then(|()| move_in(&stage, &target).map_err(at(home))) {
        // This folder is the import's own. Links were copied as what they lead to: none is in it.
        return Err(match std::fs::remove_dir_all(&stage) {
            Ok(()) => error,
            Err(_) => io::Error::other(format!("{error} ({} is left of this try)", stage.display())),
        });
    }
    Ok(report.text(from, home))
}

fn at(path: &Path) -> impl Fn(io::Error) -> io::Error + '_ {
    move |error| io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

/// Where a path leads, also when its end isn't there yet.
fn real(path: &Path) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    for there in path.ancestors() {
        match there.canonicalize() {
            Ok(real) => {
                let rest = path.strip_prefix(there).unwrap();
                // Back out of a folder that isn't there: it may be a link one day, so it leads nowhere known.
                if rest.components().any(|part| part == Component::ParentDir) {
                    return Err(io::Error::other(format!("{} goes through a folder that isn't there", path.display())));
                }
                return Ok(real.components().chain(rest.components()).collect());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound && std::fs::symlink_metadata(there).is_err() => {}
            Err(error) => return Err(at(there)(error)),
        }
    }
    Ok(path)
}

fn overlap(a: &Path, b: &Path) -> bool { a.starts_with(b) || b.starts_with(a) }

/// In one step, so that another import or the app itself can't mix with this one: a home that isn't
/// empty any more is refused by the system.
fn move_in(stage: &Path, home: &Path) -> io::Result<()> {
    let empty = std::fs::metadata(home).ok();
    if let Some(empty) = &empty { std::fs::set_permissions(stage, empty.permissions())?; }
    std::fs::rename(stage, home)
}

/// Into a folder that is there and stays, for Windows: that puts no folder in the place of another. The
/// files are made in it, so they have its access rules, and moved up when all are there.
fn fill_into(from: &Path, home: &Path, report: &mut Report) -> io::Result<()> {
    let stage = home.join(format!(".import-{}", std::process::id()));
    std::fs::create_dir(&stage).map_err(at(&stage))?;
    let left = |error: io::Error| io::Error::other(format!("{error} ({} is left of this try)", stage.display()));
    let clean = |error| if std::fs::remove_dir_all(&stage).is_ok() { error } else { left(error) };
    fill(from, &stage, report).map_err(clean)?;
    let mut moved = false;
    // Once a part was in its place, somebody can have written in it: then nothing is removed.
    move_up(&stage, home, &mut moved).map_err(at(home)).map_err(|error| if moved { left(error) } else { clean(error) })
}

/// All that is in `stage` goes into the folder that it is in, or nothing does. `moved`: something went.
fn move_up(stage: &Path, home: &Path, moved_any: &mut bool) -> io::Result<()> {
    for entry in std::fs::read_dir(home)? {
        if entry?.path() != stage { return Err(io::Error::other("it is not empty any more")); }
    }
    let mut moved = Vec::new();
    for entry in std::fs::read_dir(stage)?.collect::<io::Result<Vec<_>>>()? {
        let to = home.join(entry.file_name());
        // What came in between is somebody else's.
        let done = if to.symlink_metadata().is_ok() { Err(io::Error::other("it is not empty any more")) } else { std::fs::rename(entry.path(), &to) };
        if let Err(error) = done {
            for (from, to) in moved { let _ = std::fs::rename(to, from); }
            return Err(error);
        }
        *moved_any = true;
        moved.push((entry.path(), to));
    }
    std::fs::remove_dir(stage)
}

fn fill(from: &Path, home: &Path, report: &mut Report) -> io::Result<()> {
    let installed: Installed = report.read(&from.join("installed.json"))?.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();

    if let Some(mut settings) = report.read_object(&from.join("settings.json"))? {
        // The other app's core.
        settings.remove("core");
        report.copied("settings.json");
        let before = settings.clone();
        layouts(from, home, &installed, settings.get_mut("layouts").and_then(Value::as_object_mut), report)?;
        let grown = settings != before;
        let text = pretty(settings);
        if grown && text.len() as u64 > crate::mod_files::LIMIT {
            return Err(io::Error::other("settings.json is too big for the options of your edited layouts: the app can change no more than 1 MiB"));
        }
        write(&home.join("settings.json"), text.as_bytes())?;
    } else {
        layouts(from, home, &installed, None, report)?;
    }
    for name in ["keys.json", "programs.json", "AGENTS.local.md"] {
        if let Some(mut bytes) = report.read(&from.join(name))? {
            if name == "keys.json" && let Ok(text) = std::str::from_utf8(&bytes) {
                let new = keys(text);
                if new != text { report.renamed.push(name.into()); }
                bytes = new.into_bytes();
            }
            write(&home.join(name), &bytes)?;
            report.copied(name);
        }
    }
    if let Some(shared) = report.read_object(&from.join("shared.json"))? {
        // Each layout keeps its sidebar under a key of its own: ["sidebar.width","main"].
        let per_layout = |key: &str| serde_json::from_str::<Vec<String>>(key).is_ok_and(|k| k.first().is_some_and(|k| k == "sidebar.width"));
        let kept: Map<String, Value> = shared.into_iter().filter(|(key, _)| SHARED.contains(&key.as_str()) || per_layout(key)).collect();
        if !kept.is_empty() { write(&home.join("shared.json"), pretty(kept).as_bytes())?; }
    }
    themes(from, home, report)?;
    if from.join("fonts").is_dir() {
        copy_dir(&from.join("fonts"), &home.join("fonts"), report, &mut |_, bytes| bytes)?;
        report.copied("fonts");
    }
    own_mods(from, home, &installed, report)
}

#[derive(Default)]
struct Report { from: PathBuf, copied: Vec<String>, renamed: Vec<String>, notes: Vec<String>, unsure: Vec<String> }

impl Report {
    fn copied(&mut self, what: impl Into<String>) { self.copied.push(what.into()); }

    fn left_out(&mut self, path: &Path, why: &str) {
        self.notes.push(format!("{} was left out: {why}", path.strip_prefix(&self.from).unwrap_or(path).display()));
    }

    /// Says it of a link to nothing. What isn't there at all is no news.
    fn lost(&mut self, path: &Path) {
        if std::fs::symlink_metadata(path).is_ok() { self.left_out(path, "it is no file, or a link to one that is gone"); }
    }

    /// A file's bytes, None when there is none. One that is there and can't be read is an error.
    fn read(&mut self, path: &Path) -> io::Result<Option<Vec<u8>>> {
        match std::fs::metadata(path) {
            Ok(meta) if meta.is_file() => return std::fs::read(path).map(Some).map_err(at(path)),
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(at(path)(error)),
            _ => self.lost(path),
        }
        Ok(None)
    }

    fn read_object(&mut self, path: &Path) -> io::Result<Option<Map<String, Value>>> {
        let Some(bytes) = self.read(path)? else { return Ok(None) };
        let object = serde_json::from_slice(&bytes).ok();
        if object.is_none() { self.left_out(path, "it isn't valid JSON"); }
        Ok(object)
    }

    fn text(&self, from: &Path, home: &Path) -> String {
        let list = |title: &str, lines: &[String]| if lines.is_empty() { String::new() } else { format!("\n{title}\n  {}\n", lines.join("\n  ")) };
        let head = if self.copied.is_empty() { format!("Nothing of yours to bring from {}.\n", from.display()) }
            else { format!("Copied from {} to {}. Nothing was changed there.\n", from.display(), home.display()) };
        head + &list("Copied:", &self.copied) + &list("Old names were replaced in these copies, wherever they stood:", &self.renamed) + &list("Notes:", &self.notes) + &list("Look at these lines yourself: they name the old app, and were left as they are.", &self.unsure)
    }
}

fn pretty(object: Map<String, Value>) -> String {
    serde_json::to_string_pretty(&object).unwrap() + "\n"
}

/// A new file: one that is there stays as it is.
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap()).map_err(at(path))?;
    std::fs::File::create_new(path).and_then(|mut file| file.write_all(bytes)).map_err(taken(path))
}

/// Two names that differ on the disk they come from can be the same on this one.
fn taken(path: &Path) -> impl Fn(io::Error) -> io::Error + '_ {
    move |error| if error.kind() == io::ErrorKind::AlreadyExists {
        io::Error::other(format!("{}: two names of yours are one on this disk. Give one of them another name and try again", path.display()))
    } else { at(path)(error) }
}

/// Every file under a folder. Links are followed, as the app does: what they lead to is copied, so
/// the two homes share nothing. One into the folder that is written, or to a folder around it, is
/// an error, and one back to a folder it is in is left out.
fn files(dir: &Path, to: &Path, above: &mut Vec<PathBuf>, report: &mut Report) -> io::Result<Vec<PathBuf>> {
    let here = dir.canonicalize().map_err(at(dir))?;
    if overlap(&here, to) {
        return Err(io::Error::other(format!("{} leads to {}, which is written to", dir.display(), here.display())));
    }
    if above.iter().any(|folder| folder.starts_with(&here)) {
        report.left_out(dir, "it leads back to a folder it is in");
        return Ok(Vec::new());
    }
    above.push(here);
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(at(dir))? {
        let path = entry.map_err(at(dir))?.path();
        match std::fs::metadata(&path) {
            Ok(meta) if meta.is_dir() => found.extend(files(&path, to, above, report)?),
            Ok(meta) if meta.is_file() => found.push(path),
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(at(&path)(error)),
            _ => report.lost(&path),
        }
    }
    above.pop();
    Ok(found)
}

fn copy_dir(from: &Path, to: &Path, report: &mut Report, change: &mut impl FnMut(&Path, Vec<u8>) -> Vec<u8>) -> io::Result<()> {
    std::fs::create_dir_all(to.parent().unwrap()).map_err(at(to))?;
    std::fs::create_dir(to).map_err(taken(to))?;
    let mut made = BTreeSet::from([PathBuf::new()]);
    for path in files(from, to, &mut Vec::new(), report)? {
        let folders: Vec<_> = path.strip_prefix(from).unwrap().ancestors().skip(1).collect();
        for folder in folders.into_iter().rev() {
            if made.insert(folder.to_owned()) { std::fs::create_dir(to.join(folder)).map_err(taken(&to.join(folder)))?; }
        }
        let bytes = change(&path, std::fs::read(&path).map_err(at(&path))?);
        write(&to.join(path.strip_prefix(from).unwrap()), &bytes)?;
    }
    Ok(())
}

fn names(dir: &Path) -> io::Result<Vec<String>> {
    if !dir.exists() { return Ok(Vec::new()); }
    let entries: Vec<_> = std::fs::read_dir(dir).and_then(|entries| entries.collect()).map_err(at(dir))?;
    let mut names: Vec<_> = entries.into_iter().filter_map(|e| e.file_name().into_string().ok()).filter(|n| !n.starts_with('.')).collect();
    names.sort();
    Ok(names)
}

/// The name of an edited shipped mod or layout: a copy of the person's, as after an update. No other
/// has it, also not in other letters, which are the same to some disks.
fn edited(dir: &Path, name: &str, suffix: &str, reserved: &[String]) -> io::Result<String> {
    let there: Vec<_> = names(dir)?.iter().filter_map(|name| name.to_lowercase().strip_suffix(suffix).map(str::to_owned)).collect();
    Ok(mods::available_name(dir, &format!("{name}-edited"), suffix, |name| {
        there.iter().chain(reserved).any(|other| other.to_lowercase() == name.to_lowercase())
    }))
}

/// An edited shipped layout gets its options too, under its new name.
fn layouts(from: &Path, home: &Path, installed: &Installed, mut options: Option<&mut Map<String, Value>>, report: &mut Report) -> io::Result<()> {
    let dir = home.join("layouts");
    for file in names(&from.join("layouts"))? {
        let Some(name) = file.strip_suffix(".json") else { continue };
        let path = from.join("layouts").join(&file);
        let Some(bytes) = report.read(&path)? else { continue };
        let text = String::from_utf8(bytes).map_err(|error| at(&path)(io::Error::other(error)))?;
        let shipped = crate::window::shipped_layouts().contains(&name);
        // What the person clicked in a layout is kept beside it, for a shipped one too.
        let clicks = from.join("layouts/.state").join(&file);
        let to = if installed.get(&format!("layout:{name}")).is_some_and(|was| mods::layout_as_installed(&text, was)) {
            if !shipped { continue }
            name.to_owned()
        } else {
            let to = if shipped {
                let reserved: Vec<_> = options.iter().flat_map(|all| all.keys().cloned()).collect();
                let to = edited(&from.join("layouts"), name, ".json", &reserved)?;
                if let Some(all) = &mut options && let Some(own @ Value::Object(_)) = all.get(name).cloned() { all.insert(to.clone(), own); }
                to
            } else { name.to_owned() };
            write(&dir.join(format!("{to}.json")), foldable(text).as_bytes())?;
            report.copied(format!("layouts/{to}.json"));
            to
        };
        if let Some(bytes) = report.read(&clicks)? { write(&dir.join(".state").join(format!("{to}.json")), &folded(bytes))?; }
    }
    Ok(())
}

/// Older copies of the default layout don't say how narrow their sidebar folds, and some let a drag
/// fold it. Only for the app's own sidebar.
fn foldable(text: String) -> String {
    fn find<'a>(node: &'a mut Value, fits: &impl Fn(&Value) -> bool) -> Option<&'a mut Map<String, Value>> {
        if fits(node) { return node.as_object_mut(); }
        match node {
            Value::Object(object) => object.values_mut().find_map(|part| find(part, fits)),
            Value::Array(parts) => parts.iter_mut().find_map(|part| find(part, fits)),
            _ => None,
        }
    }
    let Ok(mut layout) = serde_json::from_str::<Value>(&text) else { return text };
    let Some(sidebar) = find(&mut layout, &|node| node["id"] == "sidebar") else { return text };
    let own = find(&mut Value::Object(sidebar.clone()), &|node| node["mod"] == "sheet-side").is_some();
    if !own || sidebar.get("fold").is_some_and(|fold| !fold.is_null()) { return text; }
    let min = sidebar.get("min").and_then(Value::as_f64).unwrap_or(0.0).max(120.0);
    sidebar.insert("fold".into(), 56.0.into());
    sidebar.insert("min".into(), min.into());
    format!("{layout:#}\n")
}

/// The clicks in a layout. The other app folds its sidebar to 44 pixels, 76 on a Mac; this one to 56,
/// and what is wider is open.
fn folded(clicks: Vec<u8>) -> Vec<u8> {
    let Ok(mut state) = serde_json::from_slice::<Value>(&clicks) else { return clicks };
    match state.pointer_mut("/nodes/sidebar/size/px") {
        Some(px) if [Some(44.0), Some(76.0)].contains(&px.as_f64()) => *px = 56.into(),
        _ => return clicks,
    }
    state.to_string().into_bytes()
}

fn themes(from: &Path, home: &Path, report: &mut Report) -> io::Result<()> {
    for file in names(&from.join("themes"))? {
        let Some(bytes) = report.read(&from.join("themes").join(&file))? else { continue };
        if crate::settings::written_theme(&file, &bytes) { continue; }
        write(&home.join("themes").join(&file), &bytes)?;
        report.copied(format!("themes/{file}"));
    }
    Ok(())
}

fn own_mods(from: &Path, home: &Path, installed: &Installed, report: &mut Report) -> io::Result<()> {
    let old = from.join("mods");
    for name in names(&old)? {
        let source = old.join(&name);
        if !source.exists() { report.lost(&source); }
        if !source.is_dir() || installed.get(&name).is_some_and(|was| mods::as_shipped(&source, was)) { continue; }
        let to = if mods::ships_mod(&name) { edited(&old, &name, "", &[])? } else { name.clone() };
        let (mut unsure, mut renamed) = (Vec::new(), Vec::new());
        copy_dir(&source, &home.join("mods").join(&to), report, &mut |path, bytes| {
            // Written again for this version when the mod loads.
            if !path.extension().is_some_and(|e| e == "js" || e == "mjs" || e == "ts") || path.to_string_lossy().ends_with(".d.ts") { return bytes; }
            let Ok(mut text) = String::from_utf8(bytes.clone()) else { return bytes };
            let file = path.strip_prefix(&source).unwrap_or(path).display().to_string();
            let (mut new, lines) = convert(&text);
            if to != name { new = mods::rewrite_mod(&new, &name, &to, &to); }
            if new != text { renamed.push(format!("mods/{to}/{file}")); }
            text = new;
            unsure.extend(lines.into_iter().map(|(n, line)| format!("mods/{to}/{file}:{n}: {line}")));
            text.into_bytes()
        })?;
        report.copied(format!("mods/{to}"));
        report.unsure.extend(unsure);
        report.renamed.extend(renamed);
    }
    Ok(())
}

/// The other app still knows the commands by what they were called in its 0.1.0, in keys and in mods:
/// projects became spaces, contexts tabs, the start popup the new tab. Changes those that are commands
/// by `is_command` (where the quoted name begins and ends), and says where the others are.
fn current(text: &str, is_command: impl Fn(usize, usize) -> bool) -> (String, Vec<usize>) {
    let word = regex::Regex::new(r#"(["'`])(project\.|context\.|mod\.open:start)(\w*)(["'`:])"#).unwrap();
    let mut left = Vec::new();
    let new = word.replace_all(text, |c: &regex::Captures| {
        let new = match &c[2] { "project." => "space.", "context." => "tab.", _ => "tab.new" };
        let new = format!("{new}{}", &c[3]);
        // Only a command that was renamed: a mod named `project` keeps its own.
        if crate::commands::find(&new).is_none() { return c[0].to_owned(); }
        let at = c.get(0).unwrap().start();
        if is_command(at, c.get(4).unwrap().start()) { return format!("{}{new}{}", &c[1], &c[4]); }
        left.push(at);
        c[0].to_owned()
    }).into_owned();
    (new, left)
}

/// The keys with the new names. A command is what a key has, or the `command` of that:
/// `{"global": {"cmd-n": "project.new", "cmd-t": {"command": "context.new", "args": {…}}}}`.
fn keys(text: &str) -> String {
    let before = |at: usize| {
        let (mut depth, mut quoted, mut escaped, mut words) = (0, None, false, Vec::new());
        for (i, c) in text[..at].char_indices() {
            match (quoted, c) {
                (Some(_), _) if escaped => escaped = false,
                (Some(_), '\\') => escaped = true,
                (Some(from), '"') => { words.push(&text[from + 1..i]); quoted = None; }
                (Some(_), _) => {}
                (None, '"') => quoted = Some(i),
                (None, '{') => depth += 1,
                (None, '}') => depth -= 1,
                _ => {}
            }
        }
        (quoted.is_none() && text[..at].trim_end().ends_with(':')).then(|| (depth, words.last().copied().unwrap_or_default()))
    };
    current(text, |at, _| matches!(before(at), Some((2, _) | (3, "command")))).0
}

/// What of the module `apollo` takes a command: `run("project.new")`.
const TAKES_COMMANDS: &str = "run|ask|shortcut|directKey";

/// The code with nothing in its strings and comments, and where each string begins. Every byte keeps its
/// place. What isn't read right (a pattern with a quote in an odd place) only leaves more in doubt.
fn bare(code: &str) -> (String, HashSet<usize>) {
    let bytes = code.as_bytes();
    let (mut out, mut strings) = (bytes.to_vec(), HashSet::new());
    // In a template, how deep in braces its code is.
    let (mut templates, mut depth, mut i) = (Vec::new(), 0usize, 0);
    let mut last = b';';
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| for byte in &mut out[from..to.min(bytes.len())] { if *byte != b'\n' { *byte = b' '; } };
    // The end of what begins at `from`, or of its part up to `${`.
    let end = |from: usize, quote: u8| {
        let (mut at, mut class) = (from, false);
        while at < bytes.len() {
            match bytes[at] {
                b'\\' => at += 1,
                b'[' if quote == b'/' => class = true,
                b']' if quote == b'/' => class = false,
                byte if byte == quote && !class => return (at, false),
                b'$' if quote == b'`' && bytes.get(at + 1) == Some(&b'{') => return (at, true),
                b'\n' if quote != b'`' => return (at, false),
                _ => {}
            }
            at += 1;
        }
        (bytes.len(), false)
    };
    while i < bytes.len() {
        let next = bytes.get(i + 1).copied();
        match bytes[i] {
            b'/' if next == Some(b'/') => { let to = i + code[i..].find('\n').unwrap_or(code.len() - i); blank(&mut out, i, to); i = to; continue; }
            b'/' if next == Some(b'*') => { let to = code[i + 2..].find("*/").map_or(code.len(), |n| i + n + 4); blank(&mut out, i, to); i = to; continue; }
            b'/' if b"(,=:[!&|?{};+".contains(&last) || code[..i].trim_end().ends_with("return") => { let (to, _) = end(i + 1, b'/'); blank(&mut out, i + 1, to); i = to; last = b'/'; }
            quote @ (b'"' | b'\'' | b'`') => {
                strings.insert(i);
                let (to, code) = end(i + 1, quote);
                blank(&mut out, i + 1, to);
                if code { templates.push(depth); depth = 0; i = to + 1; last = b'{'; } else { i = to; last = quote; }
            }
            b'{' => { depth += 1; last = b'{'; }
            b'}' if depth == 0 && !templates.is_empty() => {
                depth = templates.pop().unwrap();
                let (to, code) = end(i + 1, b'`');
                blank(&mut out, i + 1, to);
                if code { templates.push(depth); depth = 0; i = to + 1; last = b'{'; } else { i = to; last = b'`'; }
            }
            b'}' => { depth = depth.saturating_sub(1); last = b'}'; }
            byte if byte.is_ascii_whitespace() => {}
            byte => last = byte,
        }
        i += 1;
    }
    (String::from_utf8(out).unwrap_or_default(), strings)
}

/// Whether the word at `at` in `bare` code is the first argument of what `takes` commands, by how it is
/// called there, also in a choice: `run(all ? "project.close" : "context.close")`. `directKey` takes any number.
fn is_argument(code: &str, at: usize, takes: &regex::Regex) -> bool {
    let (mut inside, mut later) = (0, false);
    for (i, c) in code[..at].char_indices().rev() {
        match c {
            ')' | ']' | '}' => inside += 1,
            '[' | '{' if inside == 0 => return false,
            '(' if inside == 0 => {
                let before = code[..i].trim_end();
                // Only brackets around a part of the argument.
                if before.ends_with(['(', '?', ':', ',']) && !before.ends_with("?.") { continue; }
                return takes.is_match(before) && (!later || before.trim_end_matches("?.").ends_with("directKey"));
            }
            '(' | '[' | '{' => inside -= 1,
            ',' if inside == 0 => later = true,
            ';' if inside == 0 => return false,
            _ => {}
        }
    }
    false
}

const COMMENT: &str = r"/\*[^*]*\*+(?:[^/*][^*]*\*+)*/|//[^\n]*";
/// Spaces and comments between two words of code.
const GAP: &str = r"(?:\s|/\*[^*]*\*+(?:[^/*][^*]*\*+)*/|//[^\n]*\n)*";

/// A mod's code with the new names, and the lines that may still mean the old app.
fn convert(source: &str) -> (String, Vec<(usize, String)>) {
    let re = |pattern: &str| regex::Regex::new(pattern).unwrap();
    let mut text = source.to_owned();
    // `import * as h from "herdr"`, `const h = await import("herdr")`: the names it goes by.
    let spaces: Vec<String> = re(r#"(?:\*\s*as\s+([\w$]+)\s+from\s*|\b(?:const|let|var)\s+([\w$]+)\s*=\s*await\s+import\s*\(\s*)["']herdr["']"#).captures_iter(&text)
        .filter_map(|c| Some(c.get(1).or(c.get(2))?.as_str().to_owned())).collect();
    // Lines that are not surely right, by their number: no change below adds or takes one.
    let mut unsure = BTreeSet::new();
    let line = |text: &str, at: usize| text[..at].matches('\n').count();
    let gap = GAP;
    let braces = &format!(r"\{{(?:{COMMENT}|[^{{}}])*?\}}");
    // The core's command by name: `hc` stays what the code calls it, `apc` is what it imports.
    text = re(&format!(r#"\b((?:import|export)\b{gap}(?:type\b{gap})?(?:[\w$]+{gap},{gap})?)({braces})({gap}from{gap}["'])herdr(["'])"#))
        .replace_all(&text, |c: &regex::Captures| format!("{}{}{}apollo{}", &c[1], renamed(&c[2], "as").unwrap(), &c[3], &c[4])).into_owned();
    // Taken out of the module, or out of the name it goes by.
    let of = spaces.iter().map(|name| format!(r"{}(?:$|[^\w$.?\[(])", regex::escape(name))).chain([format!(r#"await\s+import{gap}\({gap}["']herdr["']"#)]).collect::<Vec<_>>().join("|");
    text = re(&format!(r"({braces})({gap}={gap}(?:{of}))")).replace_all(&text, |c: &regex::Captures| {
        let names = renamed(&c[1], ":").unwrap_or_else(|| {
            let start = c.get(1).unwrap().start();
            unsure.extend(re(r"\bhc\b").find_iter(&c[1]).map(|hc| line(&text, start + hc.start())));
            c[1].to_owned()
        });
        names + &c[2].replace("\"herdr\"", "\"apollo\"").replace("'herdr'", "'apollo'")
    }).into_owned();
    // A member of it.
    text = re(&format!(r#"(\(\s*await\s+import{gap}\({gap}["'])herdr(["']\s*\)\s*\)\s*(?:\?\.|\.)\s*)([\w$]+)"#))
        .replace_all(&text, |c: &regex::Captures| format!("{}apollo{}{}", &c[1], &c[2], if &c[3] == "hc" { "apc" } else { &c[3] })).into_owned();
    for name in &spaces {
        text = re(&format!(r"(?P<n>(?:^|[^\w$.])(?:{})\s*(?:\?\.|\.)\s*)hc\b", regex::escape(name))).replace_all(&text, "${n}apc").into_owned();
    }
    // What is left of the imports: only the name of the module. One that gives the module to something
    // else than a name of its own, or has `hc` in a form not seen above, is not surely right.
    text = re(r#"(\bfrom\s*|\bimport\s+)(["'])herdr["']"#).replace_all(&text, |c: &regex::Captures| {
        let start = c.get(0).unwrap().start();
        if c[1].starts_with("from") && let Some(begins) = re(r"\b(?:import|export)\b").find_iter(&text[..start]).last().map(|word| word.start()) {
            unsure.extend(re(r"\bhc\b").find_iter(&text[begins..start]).map(|hc| line(&text, begins + hc.start())));
        }
        format!("{}{q}apollo{q}", &c[1], q = &c[2])
    }).into_owned();
    text = re(&format!(r#"(\b(?:const|let|var)\s+[\w$]+\s*=\s*await\s+)?(\bimport{gap}\({gap})(["'])herdr["']"#)).replace_all(&text, |c: &regex::Captures| {
        if c.get(1).is_none() { unsure.insert(line(&text, c.get(3).unwrap().start())); }
        format!("{}{}{q}apollo{q}", c.get(1).map_or("", |c| c.as_str()), &c[2], q = &c[3])
    }).into_owned();
    for (old, new) in [("herdr-core", "apollo-core"), ("hc", "apc"), ("herdr-app", "apollo-app")] {
        text = re(&format!(r#"(\bexec\(\s*)(["'`]){old}["'`]"#)).replace_all(&text, format!("$1${{2}}{new}${{2}}")).into_owned();
    }
    text = re(r#"(["'`])herdr\.(space|tab|seen|pinned|launch|right-click)\b"#).replace_all(&text, "${1}apollo.$2").into_owned();
    text = text.replace("frame/welcome/herdr.png", "frame/welcome/apollo.png");
    let (code, strings) = bare(&text);
    // What it takes out of the module, `run as go` too, and `h.run` where the module goes by `h`.
    let of = spaces.iter().map(|name| regex::escape(name)).collect::<Vec<_>>().join("|");
    let taken = re(&format!(r#"\{{([^{{}}]*)\}}{gap}(?:from{gap}["']apollo["']|={gap}(?:await\s+import{gap}\({gap}["']apollo["']{}))"#, if of.is_empty() { String::new() } else { format!(r"|(?:{of})\s*(?:[;,\n]|$)") }));
    let one = re(&format!(r"(?:^|[,\s])({TAKES_COMMANDS})(?:\s*(?:\bas\b|:)\s*([\w$]+))?\s*(?:,|$)"));
    // Not one in a comment, and none whose name is something else's too: which one is called is in doubt.
    let is_twice = |name: &str| {
        let name = regex::escape(name);
        re(&format!(r"\b(?:function\s*\*?|const|let|var|class)\s+{name}(?:[^\w$]|$)|(?:^|[^\w$.]){name}\s*=>|\((?:[^()]*[^\w$.])?{name}(?:[^\w$(][^()]*)?\)\s*(?:=>|\{{)")).is_match(&code)
    };
    let mut own: Vec<String> = taken.captures_iter(&text).filter(|c| code.as_bytes()[c.get(0).unwrap().start()] == b'{').flat_map(|c| {
        let names = re(COMMENT).replace_all(&c[1], "").into_owned();
        names.split(',').filter_map(|name| one.captures(name.trim()).map(|c| c.get(2).unwrap_or_else(|| c.get(1).unwrap()).as_str().to_owned())).filter(|name| !is_twice(name)).map(|name| regex::escape(&name)).collect::<Vec<_>>()
    }).collect();
    own.push("$never".into());
    let member = if of.is_empty() { String::new() } else { format!(r"|(?:^|[^\w$.])(?:{of})\s*(?:\?\.|\.)\s*(?:{TAKES_COMMANDS})") };
    let takes = re(&format!(r"(?:(?:^|[^\w$.])(?:{}){member})\s*(?:\?\.)?$", own.join("|")));
    // `{ command: "project.new" }` is the same in every list of commands.
    let named = re(r#"[{,]\s*(?:command|"\s*"|'\s*')\s*:\s*$"#);
    let is_command = |at: usize| strings.contains(&at) && (is_argument(&code, at, &takes) || named.is_match(&code[..at]) && re(r#"command["']?\s*:\s*$"#).is_match(&text[..at]));
    let (new, others) = current(&text, |at, _| is_command(at));
    // Text that only looks like a command, or one that comes about in a way not seen above.
    unsure.extend(others.into_iter().map(|at| line(&text, at)));
    text = new;

    // Also a member `hc`, and one taken out of an object: this may be the module by a way not seen above.
    let left = re(r#"(?i)herdr|["'`]hc["' `]|\bHC_[A-Z]|\.\s*hc\b|\{(?:[^{}]*,)?\s*hc\s*[,:=}]"#);
    let unsure = text.lines().enumerate()
        .filter(|(i, line)| unsure.contains(i) || !line.trim_start().starts_with("//") && !line.trim_start().starts_with('*') && left.is_match(line))
        .map(|(i, line)| (i + 1, line.trim().chars().take(160).collect())).collect();
    (text, unsure)
}

/// The names in braces, with `apc` for `hc`: `x as y` in an import, `x: y` where they are taken out of
/// an object. None when there is more than names, such as a value for one that is missing.
fn renamed(names: &str, joint: &str) -> Option<String> {
    let (comment, gap) = (COMMENT, GAP);
    let word = regex::Regex::new(&format!(r#"{comment}|["'][^"'\n]*["']|([\w$]+)({gap}{joint}{gap}[\w$]+)?"#)).unwrap();
    let rest = word.replace_all(names, "");
    if joint == ":" && names.contains("hc") && !rest.chars().all(|c| c.is_whitespace() || "{},".contains(c)) { return None; }
    Some(word.replace_all(names, |c: &regex::Captures| match (c.get(1).map(|name| name.as_str()), c.get(2)) {
        (Some("hc"), Some(own)) => format!("apc{}", own.as_str()),
        (Some("hc"), None) => format!("apc{}{joint} hc", if joint == "as" { " " } else { "" }),
        _ => c[0].to_owned(),
    }).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mods_code_gets_the_new_names_and_the_rest_is_listed() {
        for (old, new) in [
            (r#"import { run, hc } from "herdr";"#, r#"import { run, apc as hc } from "apollo";"#),
            (r#"import {hc as core, run} from 'herdr';"#, r#"import {apc as core, run} from 'apollo';"#),
            ("import {\n  hc,\n  run as hcRun,\n} from \"herdr\";", "import {\n  apc as hc,\n  run as hcRun,\n} from \"apollo\";"),
            (r#"import { run as hc } from "herdr";"#, r#"import { run as hc } from "apollo";"#),
            (r#"export { hc } from "herdr";"#, r#"export { apc as hc } from "apollo";"#),
            (r#"import "herdr";"#, r#"import "apollo";"#),
            ("import * as h from \"herdr\";\nh.hc([\"ls\"]); this.h.hc(1); const { hc, run } = h;", "import * as h from \"apollo\";\nh.apc([\"ls\"]); this.h.hc(1); const { apc: hc, run } = h;"),
            ("const h = await import('herdr'); await h?.hc([]);", "const h = await import('apollo'); await h?.apc([]);"),
            ("const { hc: core } = await import(\"herdr\");", "const { apc: core } = await import(\"apollo\");"),
            ("(await import(\"herdr\")).hc([]);", "(await import(\"apollo\")).apc([]);"),
            ("const h = await import (\"herdr\"); h.hc([]);", "const h = await import (\"apollo\"); h.apc([]);"),
            ("const { hc } = await import (\"herdr\"); (await import (\"herdr\"))?.hc([]);", "const { apc: hc } = await import (\"apollo\"); (await import (\"apollo\"))?.apc([]);"),
            // Comments between the words, and other things called `hc`.
            (r#"import { hc /* core */ as call } from "herdr";"#, r#"import { apc /* core */ as call } from "apollo";"#),
            (r#"import { run as /* not */ hc, /* hc } */ on } from "herdr";"#, r#"import { run as /* not */ hc, /* hc } */ on } from "apollo";"#),
            ("import {\n  run, // hc's\n  hc // core\n} from \"herdr\";", "import {\n  run, // hc's\n  apc as hc // core\n} from \"apollo\";"),
            (r#"import /* a */ { hc } /* b */ from "herdr";"#, r#"import /* a */ { apc as hc } /* b */ from "apollo";"#),
            ("import {\n  hc,\n} from /* ours */ \"herdr\";", "import {\n  apc as hc,\n} from /* ours */ \"apollo\";"),
            (r#"const { hc /* core */ : call } = await import("herdr");"#, r#"const { apc /* core */ : call } = await import("apollo");"#),
            (r#"const { run: hc } = await import("herdr");"#, r#"const { run: hc } = await import("apollo");"#),
            (r#"import * as h from "herdr"; const { run: hc, hc: call } = h;"#, r#"import * as h from "apollo"; const { run: hc, apc: call } = h;"#),
            (r#"exec("hc", ["ls"]); exec('herdr-core', []); exec("git", ["hc"]);"#, r#"exec("apc", ["ls"]); exec('apollo-core', []); exec("git", ["hc"]);"#),
            (r#"t.labels?.["herdr.space"]; hc(["label", a, `herdr.pinned=1`]);"#, r#"t.labels?.["apollo.space"]; hc(["label", a, `apollo.pinned=1`]);"#),
            (r#"image("frame/welcome/herdr.png")"#, r#"image("frame/welcome/apollo.png")"#),
            (r#"import { props, run } from "herdr"; run("project.select", { index: 2 }); run('context.new'); run(`mod.open:start`); run("project.mine");"#, r#"import { props, run } from "apollo"; run("space.select", { index: 2 }); run('tab.new'); run(`tab.new`); run("project.mine");"#),
            (r#"import { run as go } from "herdr"; import * as h from "herdr"; go("project.new"); h?.run?.(one ? ("context.close") : `project.select:${n}`);"#, r#"import { run as go } from "apollo"; import * as h from "apollo"; go("space.new"); h?.run?.(one ? ("tab.close") : `space.select:${n}`);"#),
            (r#"const { run } = await import("herdr"); const t = `${/["')]/.test(a) ? "(" : run("project.new")}`; // it's
run("context.new");"#, r#"const { run } = await import("apollo"); const t = `${/["')]/.test(a) ? "(" : run("space.new")}`; // it's
run("tab.new");"#),
            (r#"import { directKey } from "herdr"; directKey("pane.close", "context.close"); [{ label: "New", command: "project.new" }, { "command": 'context.new' }]"#, r#"import { directKey } from "apollo"; directKey("pane.close", "tab.close"); [{ label: "New", command: "space.new" }, { "command": 'tab.new' }]"#),
        ] {
            assert_eq!(convert(old).0, new);
        }
        let (text, unsure) = convert("// herdr in a comment\nconst home = `${dir}/.config/herdr-app`;\nconst ok = 1;\nconst c = [\"hc\", \"ls\"];\n");
        assert_eq!(text.lines().count(), 4);
        assert_eq!(unsure.iter().map(|(n, _)| *n).collect::<Vec<_>>(), [2, 4]);
        // The module by another way: its function may be the one that has a new name.
        let (_, unsure) = convert("let h;\nh = await import(\"herdr\");\nh.hc([]);\nimport(\"herdr\").then(({ run, hc }) => hc([]));\nconst { apc: hc } = h, all = { run };\nhc([]);\n");
        assert_eq!(unsure.iter().map(|(n, _)| *n).collect::<Vec<_>>(), [2, 3, 4]);
        // A name that only looks like a command, or that may be one: said, and not changed.
        for (old, lines) in [
            ("const file = \"project.new\";\nrun(\"tab.rename\", { name: \"project.new\" });", vec![1, 2]),
            ("items = [\n  [\"New\", \"context.new\"],\n];\nfetch(\"project.close\"); log(a, run(b), 'context.new');", vec![2, 4]),
            ("const example = 'run(\"project.new\")';\ndatabase.run(\"project.new\");\nrun(\"project.new\"); // of nobody knows whom\n/*\n run(\"project.new\") */", vec![1, 2, 3, 5]),
            ("const mine = \"project.mine\";", vec![]),
        ] {
            let old = &format!("import {{ run }} from \"apollo\"; {old}").replace("import { run } from \"apollo\"; const example", "const example");
            let (text, unsure) = convert(old);
            assert_eq!(text, *old);
            assert_eq!(unsure.iter().map(|(n, _)| *n).collect::<Vec<_>>(), lines, "{old}");
        }
        // The module's `run` is only in a comment, or another one has its name.
        for old in [
            "// import { run } from \"apollo\";\nrun(\"project.new\");",
            "import { run } from \"apollo\"; items.forEach((run, i) => \nrun(\"project.new\"));",
            "import { run } from \"apollo\"; function go(run) {\nrun(\"project.new\"); }",
            "import { run as go } from \"apollo\"; { const go = 1;\ngo(\"project.new\"); }",
        ] {
            let (text, unsure) = convert(old);
            assert_eq!((text.as_str(), unsure.iter().map(|(n, _)| *n).collect::<Vec<_>>()), (old, vec![2]));
        }
        // Not surely right: said, and the code stays as it was.
        for (old, lines) in [
            ("const { hc = none } = await import(\"herdr\");", vec![1]),
            ("const {\n  run,\n  call = hc,\n} = await import(\"herdr\");", vec![3]),
            ("const h: any = await import(\"herdr\");", vec![1]),
            ("import(\"herdr\").then(({\n  hc,\n}) => 1);", vec![1]),
            ("import kit, * as h, { hc } from \"herdr\";", vec![1]),
        ] {
            let (text, unsure) = convert(old);
            assert_eq!(text.replace("apollo", "herdr"), old);
            assert_eq!(unsure.iter().map(|(n, _)| *n).collect::<Vec<_>>(), lines, "{old}");
        }
    }

    #[test]
    fn keys_get_the_new_names_only_where_they_are_commands() {
        let old = r#"{
  "global": { "cmd-n": "project.new", "cmd-1": "project.select:1", "cmd-\"": "context.new",
    "cmd-r": { "command": "context.rename", "args": { "name": "project.new", "command": "project.new" } },
    "cmd-e": "send:'project.new'", "project.new": "mod.open:start", "cmd-m": "project.mine" },
  "terminal": { "cmd-w": "context.close" }
}"#;
        let new = r#"{
  "global": { "cmd-n": "space.new", "cmd-1": "space.select:1", "cmd-\"": "tab.new",
    "cmd-r": { "command": "tab.rename", "args": { "name": "project.new", "command": "project.new" } },
    "cmd-e": "send:'project.new'", "project.new": "tab.new", "cmd-m": "project.mine" },
  "terminal": { "cmd-w": "tab.close" }
}"#;
        assert_eq!(keys(old), new);
        assert_eq!(keys(new), new);
    }

    /// The settings folder can be there with rules of its own: on Windows it stays, as another one can't take its place.
    #[test]
    fn an_empty_folder_gets_the_files_and_stays_what_it_was() {
        let root = crate::test_tmp().join(format!("apollo-import-into-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (old, home) = (root.join("old"), root.join("home"));
        write(&old.join("settings.json"), b"{}").unwrap();
        write(&old.join("mods/own/main.js"), b"1").unwrap();
        std::fs::create_dir(&home).unwrap();
        #[cfg(windows)]
        let rules = |path: &Path| String::from_utf8_lossy(&std::process::Command::new("icacls").arg(path).output().unwrap().stdout).into_owned();
        // The group of guests, by its number: its name is in the language of the system.
        #[cfg(windows)]
        let before = {
            let guests = || rules(&home).lines().count();
            let none = guests();
            assert!(std::process::Command::new("icacls").arg(&home).args(["/grant", "*S-1-5-32-546:(OI)(CI)R"]).output().unwrap().status.success());
            assert_eq!(guests(), none + 1);
            rules(&home)
        };
        #[cfg(unix)]
        let before = std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&home).unwrap());
        fill_into(&old, &home, &mut Report::default()).unwrap();
        #[cfg(windows)]
        {
            assert_eq!(rules(&home), before);
            assert!(rules(&home.join("settings.json")).lines().count() > 2 && rules(&home.join("mods/own/main.js")).lines().any(|line| line.contains("(I)(R)")), "{}", rules(&home.join("mods/own/main.js")));
        }
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&home).unwrap()), before);
        assert_eq!(names(&home).unwrap(), ["mods", "settings.json"]);
        // Somebody's file came in between: it stays, and nothing else is there.
        let (busy, stage) = (root.join("busy"), root.join("busy/.import"));
        write(&stage.join("settings.json"), b"{}").unwrap();
        write(&busy.join("theirs"), b"1").unwrap();
        let mut moved = false;
        assert!(move_up(&stage, &busy, &mut moved).is_err() && !moved);
        assert_eq!((names(&busy).unwrap(), names(&stage).unwrap()), (vec!["theirs".to_owned()], vec!["settings.json".to_owned()]));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_copy_of_the_default_layout_can_fold_its_sidebar() {
        let shipped = include_str!("../defaults/layouts/main.json");
        assert_eq!(foldable(shipped.to_owned()), shipped);
        assert_eq!(foldable("no layout".to_owned()), "no layout");
        let mut older = serde_json::from_str::<Value>(shipped).unwrap();
        older["children"][0].as_object_mut().unwrap().remove("fold");
        for (min, now) in [(44.0, 120.0), (120.0, 120.0), (200.0, 200.0)] {
            older["children"][0]["min"] = min.into();
            let sidebar = serde_json::from_str::<crate::layout::Node>(&foldable(older.to_string())).unwrap().find("sidebar").unwrap().clone();
            assert_eq!((sidebar.fold, sidebar.min), (Some(56.0), Some(now)));
        }
        let own = older.to_string().replace("\"sheet-side\"", "\"my-side\"");
        assert_eq!(foldable(own.clone()), own, "a sidebar of its own keeps its limit");
    }

    #[test]
    fn nothing_in_the_copy_is_written_over() {
        let root = crate::test_tmp().join(format!("apollo-import-over-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let old = root.join("old");
        let all = ["keys.json", "layouts/mine.json", "layouts/.state/mine.json", "themes/mine.json", "fonts/a.ttf", "mods/own/main.js"];
        for file in all { write(&old.join(file), b"{}").unwrap(); }
        // As if another name of the person's were this one on the new disk.
        for (n, file) in all.into_iter().enumerate() {
            let stage = root.join(n.to_string());
            write(&stage.join(file), b"first").unwrap();
            let error = fill(&old, &stage, &mut Report::default()).expect_err(file).to_string();
            assert!(error.contains("one on this disk"), "{error}");
            assert_eq!(std::fs::read(stage.join(file)).unwrap(), b"first", "{file}");
        }
        // Two folders don't become one either.
        std::fs::create_dir_all(root.join("folder/mods/own")).unwrap();
        fill(&old, &root.join("folder"), &mut Report::default()).unwrap_err();
        assert!(!root.join("folder/mods/own/main.js").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    struct Empty;
    impl gpui::Render for Empty {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement { gpui::div() }
    }

    #[gpui::test]
    fn a_mod_of_the_old_module_says_what_to_do_and_runs_once_it_is_brought_over(cx: &mut gpui::TestAppContext) {
        cx.update(apollo_shell::init);
        let root = crate::test_tmp().join(format!("apollo-import-mods-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let old = root.join("old");
        let view = "export default class extends View { render() { if (typeof call !== \"function\" || typeof run !== \"function\") throw new Error(\"missing\"); return div(); } }";
        let kinds = [
            ("named", r#"import { run, hc } from "herdr"; const call = hc;"#),
            ("alias", "import { hc as call, run } from 'herdr';"),
            ("space", r#"import * as h from "herdr"; const run = h.run, call = h.hc;"#),
            ("later", r#"const { hc: call, run } = await import("herdr");"#),
        ];
        for (name, imports) in kinds {
            write(&old.join("mods").join(name).join("main.js"), format!("import {{ View, div }} from \"gpui-kit\";\n{imports}\n{view}\n").as_bytes()).unwrap();
        }
        let _requests = mods::install_policy();
        let runtime = apollo_shell::ShellRuntime::new_isolated().unwrap();
        let window = cx.add_window(|_, _| Empty);
        let load = |dir: std::path::PathBuf, cx: &mut gpui::TestAppContext| window.update(cx, |_, window, cx| runtime.try_load(&dir, window, cx).map(|_| ()).map_err(|e| format!("{e:#}"))).unwrap();
        let why = load(old.join("mods/named"), cx).unwrap_err();
        assert!(why.contains("is called \"apollo\" now"), "{why}");
        import(&old, &root.join("new")).unwrap();
        for (name, _) in kinds { assert_eq!(load(root.join("new/mods").join(name), cx), Ok(()), "{name}"); }
        std::fs::remove_dir_all(root).unwrap();
    }
}
