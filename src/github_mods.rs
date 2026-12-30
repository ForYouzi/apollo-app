//! `apollo-app mod`: installs, updates, lists and removes mods from GitHub, each at one exact commit.
//!
//! git brings the files into a scratch folder without checking them out: names, sizes and links are
//! looked at first, then the files are written. Nothing of a mod runs before the person said yes.
//! After that `apollo-app check` loads it once, with nothing outside in reach (`mods::held`), and only
//! then it goes to `mods/`. What a person changed there is never overwritten or removed.

use crate::{logs::{one_line, why}, mods, persist};
use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{ErrorKind, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

const USAGE: &str = "\
usage: apollo-app mod install <owner/repo[/folder][@tag, branch or commit]> [--yes]
       apollo-app mod update [name ...] [--yes]
       apollo-app mod remove <name> [--yes]
       apollo-app mod list";

/// How an editor reads a mod. The app writes one where there is none, and then it is the person's.
const CONFIG: &str = "jsconfig.json";
const MAX_FILE: u64 = 4 << 20;
const MAX_ALL: u64 = 16 << 20;
const MAX_FILES: usize = 1024;
/// On a busy Mac the check alone needs up to 30 seconds to start (macos_check.rs).
const CHECK_LIMIT: Duration = Duration::from_secs(120);

/// Where a mod comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Source {
    /// `owner/repo`.
    repo: String,
    /// Its folder there; empty when the repository is the mod.
    #[serde(default)]
    folder: String,
    /// The tag, branch or commit the person named; none is the default branch.
    #[serde(default)]
    wanted: Option<String>,
}

impl Source {
    fn parse(text: &str) -> Result<Source> {
        let text = text.strip_prefix("https://github.com/").unwrap_or(text);
        let (place, wanted) = text.split_once('@').map_or((text, None), |(place, wanted)| (place, Some(wanted)));
        let mut parts = place.trim_end_matches('/').splitn(3, '/');
        let (owner, repo, folder) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        let repo = repo.strip_suffix(".git").unwrap_or(repo);
        let source = Source { repo: format!("{owner}/{repo}"), folder: folder.to_owned(), wanted: wanted.map(str::to_owned) };
        ensure!(source.is_good(), "{:?} is not owner/repo, owner/repo/folder or owner/repo@tag", one_line(text));
        Ok(source)
    }

    /// It goes into git's arguments, and comes from a file too.
    fn is_good(&self) -> bool {
        let name = |s: &str| !matches!(s, "" | "." | "..") && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
        let wanted = |s: &str| s.starts_with(|c: char| c.is_ascii_alphanumeric()) && !s.contains("..") && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./+".contains(c));
        self.repo.split_once('/').is_some_and(|(owner, repo)| name(owner) && name(repo))
            && (self.folder.is_empty() || wrong_path(&self.folder).is_none())
            && self.wanted.as_deref().is_none_or(wanted)
    }

    fn place(&self) -> String {
        if self.folder.is_empty() { self.repo.clone() } else { format!("{}/{}", self.repo, self.folder) }
    }

    /// The folder's name, else the repository's.
    fn name(&self) -> String {
        let path = if self.folder.is_empty() { &self.repo } else { &self.folder };
        path.rsplit('/').next().unwrap_or_default().replace('.', "-")
    }
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}", self.place())?;
        self.wanted.as_ref().map_or(Ok(()), |wanted| write!(f, "@{wanted}"))
    }
}

/// Why a file with this path can't be written, on any system.
fn wrong_path(path: &str) -> Option<&'static str> {
    let reserved = |part: &str| {
        let stem = part.split('.').next().unwrap_or_default().to_ascii_lowercase();
        matches!(stem.as_str(), "con" | "prn" | "aux" | "nul") || (stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt")) && stem.as_bytes()[3].is_ascii_digit())
    };
    if path.split('/').count() > 16 { return Some("is too deep"); }
    if path.split('/').any(|part| matches!(part, "" | "." | "..")) { return Some("leaves the folder of the mod"); }
    if path != one_line(path) || path.contains(['\\', ':', '*', '?', '"', '<', '>', '|']) || path.split('/').any(|part| part.ends_with(['.', ' ']) || reserved(part)) {
        return Some("has a name that not every system can keep");
    }
    None
}

/// A mod as it was installed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Record {
    #[serde(flatten)]
    source: Source,
    commit: String,
    files: mods::Files,
}

type Records = BTreeMap<String, Record>;

fn is_commit(text: &str) -> bool { text.len() == 40 && text.bytes().all(|b| b.is_ascii_hexdigit()) }

fn short(commit: &str) -> &str { &commit[..7] }

struct File {
    bytes: Vec<u8>,
    executable: bool,
}

/// A mod as it is in one commit.
struct Fetched {
    source: Source,
    commit: String,
    /// The day, who made the commit, and its first line.
    about: String,
    files: BTreeMap<String, File>,
    /// Hidden files stay behind: in `mods/` only a person has them.
    hidden: usize,
}

impl Fetched {
    fn fingerprints(&self) -> mods::Files {
        self.files.iter().map(|(path, file)| (path.clone(), mods::fingerprint(&file.bytes))).collect()
    }

    fn write(&self, dir: &Path) -> Result<()> {
        for (path, file) in &self.files {
            let dest = dir.join(path);
            std::fs::create_dir_all(dest.parent().unwrap())?;
            // On this disk another file may have the same name: README and readme.
            let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(&dest).with_context(|| format!("cannot write {path}"))?;
            out.write_all(&file.bytes)?;
            #[cfg(unix)]
            if file.executable {
                use std::os::unix::fs::PermissionsExt;
                let mode = out.metadata()?.permissions().mode();
                out.set_permissions(std::fs::Permissions::from_mode(mode | 0o111))?;
            }
        }
        Ok(())
    }
}

/// What the code of a mod names, with the files that do. It can hide things: this is no proof.
fn can(files: &BTreeMap<String, File>) -> Vec<(&'static str, Vec<String>)> {
    // A call, or a name that is imported.
    let named = |names: &str| format!(r"\b(?:{names})\s*(?:\(|,|\}}|as\b)");
    let from = |names: &str| format!(r#"["'](?:node:)?(?:{names})["']"#);
    let table = [
        ("starts programs", format!("{}|{}", named("exec|apc"), from("process"))),
        ("gives the app commands, which can start programs too", named("run")),
        ("types into terminals", named("sendText|pasteText")),
        ("reads what terminals show", named("terminalRows")),
        ("uses the network", format!(r"\bfetch\s*\(|{}", from("net|websocket"))),
        ("writes files", format!(r"{}|\b(?:writeFile|unlink|rmdir|mkdir)\b", named("writeTextFile"))),
        ("reads files", format!(r"{}|\b(?:readFile|readdir)\b", named("readTextFile"))),
        ("reads the clipboard", r"\bread_from_clipboard\b".to_owned()),
    ];
    let scripts: Vec<_> = files.iter().filter(|(path, _)| [".js", ".mjs", ".ts"].iter().any(|end| path.ends_with(end)) && !path.ends_with(".d.ts"))
        .map(|(path, file)| (path, String::from_utf8_lossy(&file.bytes))).collect();
    let mut can: Vec<_> = table.into_iter().filter_map(|(what, pattern)| {
        let pattern = Regex::new(&pattern).unwrap();
        let files: Vec<_> = scripts.iter().filter(|(_, text)| pattern.is_match(text)).map(|(path, _)| (*path).clone()).collect();
        (!files.is_empty()).then_some((what, files))
    }).collect();
    let manifest = files.get("mod.json").and_then(|file| serde_json::from_slice::<Value>(&file.bytes).ok()).unwrap_or_default();
    if manifest.get("link_handlers").is_some() { can.push(("handles links that you click", vec!["mod.json".into()])); }
    let programs: Vec<_> = files.iter().filter(|(_, file)| file.executable).map(|(path, _)| path.clone()).collect();
    if !programs.is_empty() { can.push(("brings files that can be run", programs)); }
    can
}

struct Git { dir: PathBuf }

impl Git {
    fn new(dir: PathBuf) -> Result<Git> {
        std::fs::create_dir_all(&dir)?;
        let git = Git { dir };
        git.run(&["init", "--quiet", "--bare", "--template="], None)?;
        Ok(git)
    }

    fn run(&self, args: &[&str], input: Option<String>) -> Result<Vec<u8>> {
        let mut command = crate::spawn::command("git");
        for (name, _) in std::env::vars_os() {
            // Set in a hook or an alias of git: they mean another repository.
            if name.to_str().is_some_and(|name| matches!(name, "GIT_DIR" | "GIT_WORK_TREE" | "GIT_COMMON_DIR" | "GIT_INDEX_FILE" | "GIT_OBJECT_DIRECTORY" | "GIT_ALTERNATE_OBJECT_DIRECTORIES" | "GIT_NAMESPACE")) {
                command.env_remove(name);
            }
        }
        command.arg("-C").arg(&self.dir).arg("-c").arg(format!("core.hooksPath={}", self.dir.join("no-hooks").display()))
            .args(["-c", "http.lowSpeedLimit=1000", "-c", "http.lowSpeedTime=30"]).args(args)
            .env("LC_ALL", "C").env("GIT_TERMINAL_PROMPT", "0")
            .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|e| anyhow::anyhow!("git is needed for this: {}", why(&e)))?;
        let writer = child.stdin.take().zip(input).map(|(mut stdin, input)| std::thread::spawn(move || { let _ = stdin.write_all(input.as_bytes()); }));
        let out = child.wait_with_output()?;
        if let Some(writer) = writer { let _ = writer.join(); }
        ensure!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr).trim());
        Ok(out.stdout)
    }

    fn text(&self, args: &[&str]) -> Result<String> { Ok(String::from_utf8_lossy(&self.run(args, None)?).trim().to_owned()) }

    /// Lines git added and took away between two files.
    fn lines(&self, old: &Path, new: &Path) -> Option<(String, String)> {
        // It ends with 1 when they differ.
        let out = crate::spawn::command("git").args(["diff", "--no-index", "--no-ext-diff", "--no-textconv", "--numstat", "--"]).arg(old).arg(new)
            .env("LC_ALL", "C").stdin(Stdio::null()).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let mut words = text.split_whitespace();
        Some((words.next()?.to_owned(), words.next()?.to_owned())).filter(|(added, _)| added != "-")
    }
}

/// The folder in a repository that is the mod.
fn mod_folder(paths: &[&str], repo: &str) -> Result<String> {
    let is_mod = |folder: &str| paths.iter().any(|path| path.strip_prefix(folder).is_some_and(|file| matches!(file, "main.js" | "link.js")));
    if is_mod("") { return Ok(String::new()); }
    let mut folders: Vec<&str> = paths.iter().filter_map(|path| path.strip_prefix("mods/")?.split_once('/').map(|(name, _)| name)).filter(|name| is_mod(&format!("mods/{name}/"))).collect();
    folders.dedup();
    match folders[..] {
        [] => bail!("{repo} has no mod: a mod is a folder with a main.js. If it is deeper inside, name its folder: {repo}/<folder>"),
        [one] => Ok(format!("mods/{one}")),
        _ => bail!("{repo} has several mods. Name one:\n{}", folders.iter().map(|name| format!("  apollo-app mod install {repo}/mods/{}", one_line(name))).collect::<Vec<_>>().join("\n")),
    }
}

/// The mod as it is there now. `github` is where the repositories are.
fn fetch(github: &str, source: &Source, git: &Git) -> Result<Fetched> {
    let url = format!("{github}/{}", source.repo);
    // Larger files are left out, and refused below.
    let filter = format!("--filter=blob:limit={}", MAX_FILE + 1);
    git.run(&["fetch", "--quiet", "--no-tags", "--depth=1", &filter, &url, source.wanted.as_deref().unwrap_or("HEAD")], None).map_err(|error| {
        let said = error.to_string();
        if ["could not read Username", "Repository not found", "does not appear to be a git repository", "does not exist"].iter().any(|text| said.contains(text)) {
            anyhow::anyhow!("there is no repository {}, or git has no login for it", source.repo)
        } else if said.contains("find remote ref") || said.contains("not our ref") {
            anyhow::anyhow!("{} has no tag, branch or commit {}", source.repo, source.wanted.as_deref().unwrap_or("HEAD"))
        } else {
            error.context(format!("cannot get {}", source.repo))
        }
    })?;
    // Forget where it came from: git would fetch what was left out when it is asked for its size.
    std::fs::write(git.dir.join("config"), "[core]\n\trepositoryformatversion = 0\n\tbare = true\n")?;
    let commit = git.text(&["rev-parse", "--verify", "FETCH_HEAD^{commit}"])?;
    ensure!(is_commit(&commit), "git gave no commit for {source}");
    let about = one_line(&git.text(&["show", "-s", "--no-show-signature", "--no-color", "--format=%cs, %an: %s", &commit])?);

    let tree = git.run(&["ls-tree", "-r", "-z", "--full-tree", &commit], None)?;
    let entries: Vec<(&str, &str, &str)> = std::str::from_utf8(&tree).context("it has file names that are not UTF-8")?.split_terminator('\0').filter_map(|line| {
        let (what, path) = line.split_once('\t')?;
        let mut what = what.split(' ');
        Some((what.next()?, what.nth(1)?, path))
    }).collect();
    let paths: Vec<&str> = entries.iter().map(|(.., path)| *path).collect();
    let mut source = source.clone();
    if source.folder.is_empty() { source.folder = mod_folder(&paths, &source.repo)?; }
    let root = if source.folder.is_empty() { String::new() } else { format!("{}/", source.folder) };
    ensure!(["main.js", "link.js"].iter().any(|file| paths.contains(&format!("{root}{file}").as_str())), "{} is not a mod: it has no main.js", source.place());

    let (mut wanted, mut hidden) = (Vec::new(), 0);
    for (mode, id, path) in entries {
        let Some(path) = path.strip_prefix(&root) else { continue };
        if path.split('/').any(|part| part.starts_with('.') && !matches!(part, "." | "..")) { hidden += 1; continue; }
        // Written next to each mod when it is loaded.
        if matches!(path, "gpui-kit.d.ts" | CONFIG) { continue; }
        if let Some(wrong) = wrong_path(path) { bail!("refused: {} {wrong}", one_line(path)); }
        match mode {
            "120000" => bail!("refused: {path} is a link"),
            "160000" => bail!("refused: {path} is another repository"),
            _ => wanted.push((path, id, mode == "100755")),
        }
    }
    ensure!(wanted.len() <= MAX_FILES, "refused: it has {} files, more than {MAX_FILES}", wanted.len());
    let ids: String = wanted.iter().map(|(_, id, _)| format!("{id}\n")).collect();
    let sizes = git.run(&["cat-file", "--batch-check"], Some(ids.clone()))?;
    let mut all = 0;
    for ((path, ..), line) in wanted.iter().zip(String::from_utf8_lossy(&sizes).lines()) {
        // One that is missing was too large to fetch.
        let size = line.rsplit(' ').next().and_then(|size| size.parse::<u64>().ok()).filter(|size| *size <= MAX_FILE)
            .with_context(|| format!("refused: {path} is larger than {}", size(MAX_FILE)))?;
        all += size;
    }
    ensure!(all <= MAX_ALL, "refused: it is {}, more than {}", size(all), size(MAX_ALL));
    let out = git.run(&["cat-file", "--batch"], Some(ids))?;
    let (mut rest, mut files) = (&out[..], BTreeMap::new());
    for (path, _, executable) in wanted {
        let read = (|| {
            let head = rest.iter().position(|b| *b == b'\n')?;
            let size = std::str::from_utf8(&rest[..head]).ok()?.rsplit(' ').next()?.parse::<usize>().ok()?;
            let bytes = rest.get(head + 1..head + 1 + size)?.to_vec();
            rest = rest.get(head + size + 2..)?;
            Some(bytes)
        })();
        files.insert(path.to_owned(), File { bytes: read.with_context(|| format!("git did not give {path}"))?, executable });
    }
    ensure!(!files.contains_key("gpui-shell.json"), "refused: its gpui-shell.json can fetch more code while it runs");
    Ok(Fetched { source, commit, about, files, hidden })
}

fn size(bytes: u64) -> String {
    match bytes {
        ..1024 => format!("{bytes} bytes"),
        ..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// A person at a terminal, or a script.
trait Person {
    /// Shows this; whether to go on.
    fn agrees(&mut self, what: &str, question: &str) -> Result<bool>;
    fn hears(&mut self, what: &str);
}

/// A scratch folder in `mods/`, where the window doesn't look. It goes away with this.
struct Scratch(PathBuf);

/// Puts a folder back. When that can't be done it stays in the scratch folder, for the person.
fn put_back(old: &Path, target: &Path, scratch: &mut Scratch) -> Result<()> {
    std::fs::rename(old, target).map_err(|e| {
        let kept = std::mem::take(&mut scratch.0).join("old");
        anyhow::anyhow!("cannot put {} back ({}). It is in {}", target.display(), why(&e), kept.display())
    })
}

impl Scratch {
    fn new(mods: &Path) -> Result<Scratch> {
        std::fs::create_dir_all(mods)?;
        let dir = mods.join(mods::available_name(mods, &format!(".install-{}", std::process::id()), "", |_| false));
        std::fs::create_dir(&dir)?;
        Ok(Scratch(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) { if !self.0.as_os_str().is_empty() { let _ = std::fs::remove_dir_all(&self.0); } }
}

struct Mods<'a> {
    home: PathBuf,
    github: &'a str,
    /// Loads the mod in this folder once.
    check: &'a dyn Fn(&Path) -> Result<()>,
}

impl Mods<'_> {
    fn dir(&self) -> PathBuf { self.home.join("mods") }

    fn records(&self) -> Result<Records> {
        let path = self.home.join("github-mods.json");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Records::new()),
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
        };
        let records: Records = serde_json::from_str(&text).with_context(|| format!("{} is damaged", path.display()))?;
        for (name, record) in &records {
            ensure!(mods::valid_name(name) && is_commit(&record.commit) && record.source.is_good(), "{} is damaged at {:?}", path.display(), one_line(name));
        }
        Ok(records)
    }

    /// Whether anything is in the mod's folder, or was.
    fn is_there(&self, name: &str) -> bool { std::fs::symlink_metadata(self.dir().join(name)).is_ok() }

    fn is_edited(&self, name: &str, record: &Record) -> bool { edited(&self.dir().join(name), record) }

    fn install(&self, source: &Source, person: &mut dyn Person) -> Result<bool> {
        let mut scratch = Scratch::new(&self.dir())?;
        let git = Git::new(scratch.0.join("git"))?;
        let new = fetch(self.github, source, &git)?;
        let name = new.source.name();
        ensure!(mods::valid_name(&name) && !name.starts_with("frame-") && !name.starts_with("project-"), "{:?} can't be the name of a mod", one_line(&name));
        ensure!(!mods::ships_mod(&name), "{} has a mod {name} of its own. Copy this one into mods/ under another name", crate::brand::NAME);
        let was = self.records()?.remove(&name).filter(|_| self.is_there(&name));
        match &was {
            Some(was) => ensure!((&was.source.repo, &was.source.folder) == (&new.source.repo, &new.source.folder), "mods/{name} is from {}. Remove it first: apollo-app mod remove {name}", was.source.place()),
            None => ensure!(!self.is_there(&name), "mods/{name} is there already and is not from GitHub. Rename or remove it first"),
        }
        self.bring(&name, new, was, &mut scratch, &git, person)
    }

    fn update(&self, name: &str, person: &mut dyn Person) -> Result<bool> {
        let was = self.records()?.remove(name).with_context(|| format!("no mod {:?} from GitHub: apollo-app mod list", one_line(name)))?;
        let mut scratch = Scratch::new(&self.dir())?;
        let git = Git::new(scratch.0.join("git"))?;
        let new = fetch(self.github, &was.source, &git)?;
        self.bring(name, new, self.is_there(name).then_some(was), &mut scratch, &git, person)
    }

    /// Shows a mod, asks, checks it, and puts it into `mods/`. False: the person said no.
    fn bring(&self, name: &str, new: Fetched, was: Option<Record>, scratch: &mut Scratch, git: &Git, person: &mut dyn Person) -> Result<bool> {
        let (target, stage) = (self.dir().join(name), scratch.0.join("home/mods").join(name));
        let record = Record { source: new.source.clone(), commit: new.commit.clone(), files: new.fingerprints() };
        if let Some(was) = &was {
            if was.files == record.files {
                if *was != record { self.put(name, None, Some(record), Some(was), scratch)?; }
                person.hears(&format!("{name} is up to date ({}).", short(&new.commit)));
                return Ok(true);
            }
            ensure!(!self.is_edited(name, was), "mods/{name} has changes of yours, so it stays at {}. To take {}, rename that folder and install it again", short(&was.commit), short(&new.commit));
        }
        new.write(&stage)?;
        let (shown, question) = match &was {
            None => (preview(name, &new), format!("Install it as mods/{name}?")),
            Some(was) => (changes(name, &new, was, &target, &stage, git), format!("Update mods/{name}?")),
        };
        if !person.agrees(&shown, &question)? { return Ok(false); }
        (self.check)(&stage).with_context(|| format!("it did not pass the check, so {}", if was.is_some() { "the version you have stays" } else { "it is not installed" }))?;
        ensure!(!edited(&stage, &record), "it changed its own files while it was checked, so it is not installed");
        self.put(name, Some(&stage), Some(record), was.as_ref(), scratch)?;
        person.hears(&match was {
            None => format!("Installed mods/{name} at {}. An open window loads it by itself.", short(&new.commit)),
            Some(was) => format!("Updated mods/{name} from {} to {}.", short(&was.commit), short(&new.commit)),
        });
        Ok(true)
    }

    fn remove(&self, name: &str, person: &mut dyn Person) -> Result<bool> {
        let was = self.records()?.remove(name).with_context(|| format!("no mod {:?} from GitHub: apollo-app mod list. One that you wrote is yours: remove its folder", one_line(name)))?;
        let there = self.is_there(name);
        ensure!(!there || !self.is_edited(name, &was), "mods/{name} has changes of yours, so it stays. Remove the folder yourself if you don't need them");
        ensure!(!own_config(&self.dir().join(name)), "mods/{name}/jsconfig.json is yours, so the mod stays. Remove the folder yourself if you don't need it");
        let mut shown = format!("{name}  from {}  at {}\n", was.source, short(&was.commit));
        let layouts: Vec<_> = std::fs::read_dir(self.home.join("layouts")).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|path| path.extension().is_some_and(|e| e == "json") && mods::file_names(path, name))
            .map(|path| format!("layouts/{}", one_line(&path.file_name().unwrap_or_default().to_string_lossy()))).collect();
        if !layouts.is_empty() { shown += &format!("  used by  {}\n", layouts.join(", ")); }
        if self.home.join("data").join(name).is_dir() { shown += &format!("  kept     data/{name}, what it saved\n"); }
        if !person.agrees(&shown, &format!("Remove mods/{name}?"))? { return Ok(false); }
        let mut scratch = Scratch::new(&self.dir())?;
        self.put(name, None, None, Some(&was).filter(|_| there), &mut scratch)?;
        person.hears(&format!("Removed mods/{name}."));
        Ok(true)
    }

    fn list(&self) -> Result<String> {
        let records = self.records()?;
        if records.is_empty() { return Ok("No mods from GitHub. apollo-app mod install <owner/repo>\n".into()); }
        let width = records.keys().map(String::len).max().unwrap_or_default();
        Ok(records.iter().map(|(name, record)| {
            let state = if !self.is_there(name) { "  its folder is gone" } else if self.is_edited(name, record) { "  has changes of yours" } else { "" };
            format!("{name:width$}  {}  {}{state}\n", short(&record.commit), record.source)
        }).collect())
    }

    /// The one step that changes `mods/`. `stage`: the new folder, none keeps what is there. `record`:
    /// none forgets the mod and takes its folder away. `was` is there now, as the caller saw it.
    fn put(&self, name: &str, stage: Option<&Path>, record: Option<Record>, was: Option<&Record>, scratch: &mut Scratch) -> Result<()> {
        let lock = std::fs::File::create(self.dir().join(".install.lock"))?;
        lock.lock()?;
        let (target, old) = (self.dir().join(name), scratch.0.join("old"));
        let mut records = self.records()?;
        let moves = stage.is_some() || record.is_none();
        match was {
            Some(was) => {
                ensure!(records.get(name) == Some(was), "mods/{name} was changed by somebody else meanwhile. Try again");
                if moves {
                    std::fs::rename(&target, &old).with_context(|| format!("cannot move mods/{name}"))?;
                    // Looked at once more, where nobody finds it: what a person wrote goes back.
                    if edited(&old, was) || stage.is_none() && own_config(&old) {
                        put_back(&old, &target, scratch)?;
                        bail!("mods/{name} has changes of yours, so it stays");
                    }
                }
            }
            None => ensure!(stage.is_none() || !self.is_there(name), "mods/{name} is there already"),
        }
        let config = |dir: &Path| dir.join(CONFIG);
        let keeps = stage.filter(|_| own_config(&old));
        let done = (|| -> Result<()> {
            if let Some(stage) = keeps { std::fs::rename(config(&old), config(stage)).with_context(|| format!("cannot keep mods/{name}/{CONFIG}"))?; }
            if let Some(stage) = stage { std::fs::rename(stage, &target).with_context(|| format!("cannot write mods/{name}"))?; }
            match record { Some(record) => records.insert(name.to_owned(), record), None => records.remove(name) };
            persist::write_atomic(&self.home.join("github-mods.json"), serde_json::to_string_pretty(&records)? + "\n")?;
            Ok(())
        })();
        if done.is_err() && moves {
            if stage.is_some_and(|stage| !stage.exists()) { let _ = std::fs::rename(&target, scratch.0.join("new")); }
            if let Some(stage) = keeps && std::fs::symlink_metadata(config(&old)).is_err() {
                let new = if stage.exists() { stage.to_owned() } else { scratch.0.join("new") };
                let _ = std::fs::rename(config(&new), config(&old));
            }
            if was.is_some() { put_back(&old, &target, scratch)?; }
        }
        done
    }
}

/// Whether anything there isn't as it was installed. Hidden files are always a person's.
fn edited(dir: &Path, record: &Record) -> bool {
    !std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) || !mods::as_shipped(dir, &record.files) || mods::has_hidden(dir)
}

/// Whether the jsconfig.json there is a person's: a link, or not what the app writes next to a mod.
fn own_config(dir: &Path) -> bool {
    let path = dir.join(CONFIG);
    std::fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file() || !std::fs::read(&path).is_ok_and(|text| text == apollo_shell::EDITOR_CONFIG.as_bytes()))
}

fn listed(can: &[(&str, Vec<String>)]) -> String {
    can.iter().map(|(what, files)| format!("             {what} ({})\n", files.join(", "))).collect()
}

fn is_program(path: &Path) -> bool {
    #[cfg(unix)]
    return std::fs::metadata(path).is_ok_and(|m| std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0);
    #[cfg(not(unix))]
    { let _ = path; false }
}

fn count_lines(bytes: &[u8]) -> usize { bytes.split_inclusive(|b| *b == b'\n').count() }

fn preview(name: &str, new: &Fetched) -> String {
    let mut out = format!("{name}  from {}\n  commit     {}\n             {}\n", new.source, new.commit, new.about);
    out += &format!("  files      {}, {}\n", new.files.len(), size(new.files.values().map(|f| f.bytes.len() as u64).sum()));
    for (path, file) in &new.files { out += &format!("             {path}  {}\n", size(file.bytes.len() as u64)); }
    if new.hidden > 0 { out += &format!("  left out   {} hidden, such as .gitignore\n", new.hidden); }
    let found = can(&new.files);
    out += "  it can     do what you can: it runs with your rights. Its code names:\n";
    out += if found.is_empty() { "             nothing outside the window\n" } else { "" };
    out += &listed(&found);
    if new.files.contains_key("keys.json") { out += "  keys       it brings a keys.json. Add what you want of it to yours\n"; }
    let folder = if new.source.folder.is_empty() { String::new() } else { format!("/{}", new.source.folder) };
    out + &format!("  read it    https://github.com/{}/tree/{}{folder}\n", new.source.repo, new.commit)
}

fn changes(name: &str, new: &Fetched, was: &Record, target: &Path, stage: &Path, git: &Git) -> String {
    let mut out = format!("{name}  from {}\n  commit     {} -> {}\n             {}\n", new.source, short(&was.commit), new.commit, new.about);
    let now = new.fingerprints();
    for (path, file) in &new.files {
        match was.files.get(path) {
            None => out += &format!("  new        {path}  +{}\n", count_lines(&file.bytes)),
            Some(old) if *old != now[path] => out += &format!("  changed    {path}{}\n", git.lines(&target.join(path), &stage.join(path)).map(|(added, gone)| format!("  +{added} -{gone}")).unwrap_or_default()),
            Some(_) => {}
        }
    }
    for path in was.files.keys().filter(|path| !now.contains_key(*path)) { out += &format!("  gone       {}\n", one_line(path)); }
    // As it is there now: nobody changed it.
    let old = was.files.keys().filter_map(|path| Some((path.clone(), File { bytes: std::fs::read(target.join(path)).ok()?, executable: is_program(&target.join(path)) }))).collect();
    let before = can(&old);
    let more: Vec<_> = can(&new.files).into_iter().filter(|(what, _)| !before.iter().any(|(had, _)| had == what)).collect();
    if !more.is_empty() { out += &format!("  new in it  its code names now also:\n{}", listed(&more)); }
    out + &format!("  read it    https://github.com/{}/compare/{}...{}\n", new.source.repo, was.commit, new.commit)
}

struct Terminal { yes: bool }

/// Nobody is there to answer.
#[derive(Debug)]
struct NoAnswer;

impl std::fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "nothing was changed. To do it without a question, add --yes") }
}

impl std::error::Error for NoAnswer {}

impl Person for Terminal {
    fn agrees(&mut self, what: &str, question: &str) -> Result<bool> {
        print!("{what}");
        if self.yes { return Ok(true); }
        if !std::io::stdin().is_terminal() { bail!(NoAnswer); }
        print!("\n{question} [y/N] ");
        std::io::stdout().flush()?;
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        let yes = matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes");
        if !yes { println!("Nothing was changed."); }
        Ok(yes)
    }

    fn hears(&mut self, what: &str) { println!("{what}"); }
}

/// `apollo-app check`, in a process of its own that can be ended.
fn check(stage: &Path) -> Result<()> {
    let home = stage.parent().and_then(Path::parent).context("no folder to check in")?;
    let mut child = crate::spawn::command(std::env::current_exe()?).arg("check").arg(stage)
        .env("APOLLO_APP_HOME", home).env(mods::HELD, "1")
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
    let mut stderr = child.stderr.take().context("no output")?;
    let said = std::thread::spawn(move || { let mut text = Vec::new(); let _ = stderr.read_to_end(&mut text); text });
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? { break Some(status); }
        if started.elapsed() > CHECK_LIMIT {
            // On a Mac it has a job at launchd, which it takes down itself when it is asked to end.
            #[cfg(unix)]
            unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM); }
            std::thread::sleep(Duration::from_secs(if cfg!(unix) { 3 } else { 0 }));
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    match status {
        Some(status) if status.success() => Ok(()),
        Some(_) => {
            let said = said.join().unwrap_or_default();
            bail!("{}", String::from_utf8_lossy(&said).lines().map(one_line).collect::<Vec<_>>().join("\n").trim())
        }
        None => bail!("it was not done after {} seconds", CHECK_LIMIT.as_secs()),
    }
}

pub fn run(args: &[String]) -> i32 {
    let (options, words): (Vec<&str>, Vec<&str>) = args.iter().map(String::as_str).partition(|arg| arg.starts_with('-'));
    if options.iter().any(|option| matches!(*option, "-h" | "--help")) {
        println!("{USAGE}");
        return 0;
    }
    let yes = !options.is_empty();
    if options.iter().any(|option| !matches!(*option, "-y" | "--yes")) {
        eprintln!("{USAGE}");
        return 2;
    }
    let mods = Mods { home: mods::app_dir(), github: "https://github.com", check: &check };
    let person = &mut Terminal { yes };
    let told = |done: Result<bool>| match done {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(error) => {
            eprintln!("apollo-app mod: {error:#}");
            if error.is::<NoAnswer>() { 2 } else { 1 }
        }
    };
    match words[..] {
        ["install", source] => told(Source::parse(source).and_then(|source| mods.install(&source, person))),
        ["update", ref names @ ..] => {
            let all: Vec<String> = match mods.records() {
                Ok(records) if names.is_empty() => records.into_keys().collect(),
                Ok(_) => names.iter().map(|name| (*name).to_owned()).collect(),
                Err(error) => return told(Err(error)),
            };
            if all.is_empty() { println!("No mods from GitHub."); }
            all.iter().map(|name| told(mods.update(name, person))).max().unwrap_or_default()
        }
        ["remove", name] => told(mods.remove(name, person)),
        ["list"] if !yes => match mods.list() {
            Ok(list) => { print!("{list}"); 0 }
            Err(error) => told(Err(error)),
        },
        _ => {
            eprintln!("{USAGE}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A home, and a folder that stands in for GitHub.
    struct World { root: PathBuf }

    impl World {
        fn new(test: &str) -> World {
            let root = crate::test_tmp().join(format!("apollo-github-mods-{test}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("home/mods")).unwrap();
            World { root }
        }
        fn home(&self) -> PathBuf { self.root.join("home") }
        fn read(&self, path: &str) -> String { std::fs::read_to_string(self.home().join(path)).unwrap() }
        fn repo(&self, repo: &str) -> PathBuf { self.root.join("github").join(repo) }

        fn git(&self, repo: &str, args: &[&str]) -> String {
            let out = std::process::Command::new("git").arg("-C").arg(self.repo(repo)).args(args)
                .env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1")
                .envs([("GIT_AUTHOR_NAME", "Ann"), ("GIT_AUTHOR_EMAIL", "a@b"), ("GIT_COMMITTER_NAME", "Ann"), ("GIT_COMMITTER_EMAIL", "a@b")]).output().unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        }

        /// Commits these files, `None` takes one away. The commit.
        fn commit(&self, repo: &str, files: &[(&str, Option<&str>)]) -> String {
            let dir = self.repo(repo);
            if !dir.is_dir() {
                std::fs::create_dir_all(&dir).unwrap();
                self.git(repo, &["init", "-q", "-b", "main"]);
                for key in ["uploadpack.allowFilter", "uploadpack.allowAnySHA1InWant"] { self.git(repo, &["config", key, "true"]); }
            }
            for (path, text) in files {
                let path = dir.join(path);
                let Some(text) = text else { std::fs::remove_file(path).unwrap(); continue };
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            }
            self.git(repo, &["add", "-A"]);
            self.git(repo, &["commit", "-qm", "a change"]);
            self.git(repo, &["rev-parse", "HEAD"])
        }

        fn with<R>(&self, check: &dyn Fn(&Path) -> Result<()>, body: impl FnOnce(&Mods) -> R) -> R {
            let github = format!("file://{}", self.root.join("github").to_str().unwrap().replace('\\', "/"));
            let done = body(&Mods { home: self.home(), github: &github, check });
            let left: Vec<_> = std::fs::read_dir(self.home().join("mods")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|name| name.starts_with(".install-")).collect();
            assert!(left.is_empty(), "{left:?}");
            done
        }

        fn install(&self, source: &str, person: &mut Says) -> Result<bool> {
            self.with(&|_| Ok(()), |mods| mods.install(&Source::parse(source)?, person))
        }
        fn update(&self, name: &str, person: &mut Says) -> Result<bool> { self.with(&|_| Ok(()), |mods| mods.update(name, person)) }
    }

    impl Drop for World {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
    }

    /// Answers every question the same, and keeps what was shown.
    struct Says { yes: bool, saw: String }

    fn yes() -> Says { Says { yes: true, saw: String::new() } }

    impl Person for Says {
        fn agrees(&mut self, what: &str, question: &str) -> Result<bool> {
            self.saw += &format!("{what}{question}\n");
            Ok(self.yes)
        }
        fn hears(&mut self, what: &str) { self.saw += &format!("{what}\n"); }
    }

    fn error(done: Result<bool>) -> String { format!("{:#}", done.unwrap_err()) }

    const VIEW: &str = "import { exec } from \"apollo\";\nexec(\"ls\");\n";

    #[test]
    fn a_source_is_owner_repo_folder_and_tag() {
        let source = |text| Source::parse(text).unwrap();
        assert_eq!(source("ann/clock"), Source { repo: "ann/clock".into(), folder: "".into(), wanted: None });
        assert_eq!(source("https://github.com/ann/clock.git").place(), "ann/clock");
        assert_eq!(source("ann/things/mods/clock@v1.2").to_string(), "ann/things/mods/clock@v1.2");
        assert_eq!((source("ann/clock.app").name(), source("ann/things/mods/clock").name()), ("clock-app".into(), "clock".into()));
        for wrong in ["", "clock", "ann/", "/clock", "../..", "-x/clock", "ann/clock/../x", "ann/clock//x", "ann/clock@", "ann/clock@-u", "ann/clock@a:b", "ann/clock@+x", "ann/clock@a..b", "git@github.com:ann/clock", "https://example.com/ann/clock", "ann/clock\u{1b}[2J"] {
            assert!(Source::parse(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_mod_is_shown_then_installed_at_its_commit() {
        let world = World::new("install");
        let first = world.commit("ann/clock", &[("main.js", Some(VIEW)), ("lib/a.js", Some("fetch(\"https://x\")")), (".gitignore", Some("x")), ("gpui-kit.d.ts", Some("// types"))]);
        world.git("ann/clock", &["tag", "-am", "one", "v1"]);
        world.commit("ann/clock", &[("main.js", Some("// later"))]);

        let mut no = Says { yes: false, saw: String::new() };
        assert!(!world.install("ann/clock@v1", &mut no).unwrap());
        for line in ["clock  from ann/clock@v1", first.as_str(), "Ann: a change", "main.js  43 bytes", "lib/a.js", "1 hidden", "starts programs (main.js)", "uses the network (lib/a.js)", &format!("https://github.com/ann/clock/tree/{first}"), "Install it as mods/clock?"] {
            assert!(no.saw.contains(line), "{line}: {}", no.saw);
        }
        assert!(!world.home().join("mods/clock").exists() && !world.home().join("github-mods.json").exists());

        // Only what it is asked about is checked, and only after a yes.
        let checked = std::cell::RefCell::new(Vec::new());
        let check = |dir: &Path| { checked.borrow_mut().push((dir.join("lib/a.js").is_file(), world.home().join("mods/clock").exists())); Ok(()) };
        assert!(world.with(&check, |mods| mods.install(&Source::parse("ann/clock@v1").unwrap(), &mut yes())).unwrap());
        assert_eq!(*checked.borrow(), [(true, false)]);
        assert_eq!(world.read("mods/clock/main.js"), VIEW);
        assert!(!world.home().join("mods/clock/.gitignore").exists() && !world.home().join("mods/clock/gpui-kit.d.ts").exists());
        let list = world.with(&|_| Ok(()), |mods| mods.list().unwrap());
        assert_eq!(list, format!("clock  {}  ann/clock@v1\n", &first[..7]));
        // The tag is where it was.
        let mut same = yes();
        world.update("clock", &mut same).unwrap();
        assert!(same.saw.contains("up to date") && !same.saw.contains('?'), "{}", same.saw);
    }

    #[test]
    fn a_mod_that_fails_its_check_or_changes_in_it_does_not_count() {
        let world = World::new("check");
        world.commit("ann/clock", &[("main.js", Some(VIEW))]);
        let source = Source::parse("ann/clock").unwrap();
        let why = error(world.with(&|_| bail!("ReferenceError: x"), |mods| mods.install(&source, &mut yes())));
        assert!(why.contains("not installed") && why.contains("ReferenceError: x"), "{why}");
        let why = error(world.with(&|dir| { std::fs::write(dir.join("main.js"), "other")?; Ok(()) }, |mods| mods.install(&source, &mut yes())));
        assert!(why.contains("changed its own files"), "{why}");
        assert!(!world.home().join("mods/clock").exists() && !world.home().join("github-mods.json").exists());
    }

    #[test]
    fn an_update_shows_what_changed_and_leaves_what_a_person_edited() {
        let world = World::new("update");
        let first = world.commit("ann/things", &[("mods/clock/main.js", Some("one\ntwo\n")), ("mods/clock/old.js", Some("x")), ("layouts/a.json", Some("{}"))]);
        world.install("ann/things", &mut yes()).unwrap();
        let second = world.commit("ann/things", &[("mods/clock/main.js", Some("one\nfetch(\"x\")\nthree\n")), ("mods/clock/old.js", None), ("mods/clock/new.js", Some("a\nb"))]);

        let mut no = Says { yes: false, saw: String::new() };
        assert!(!world.update("clock", &mut no).unwrap());
        for line in [&format!("{} -> {second}", &first[..7]), "changed    main.js  +2 -1", "new        new.js  +2", "gone       old.js", "now also:\n             uses the network (main.js)", &format!("compare/{first}...{second}"), "Update mods/clock?"] {
            assert!(no.saw.contains(line), "{line}: {}", no.saw);
        }
        assert_eq!(world.read("mods/clock/main.js"), "one\ntwo\n");

        // Every kind of change is a person's: a file, a new one, a hidden one.
        for (file, text) in [("main.js", "mine"), ("mine.js", "mine"), (".env", "mine")] {
            let path = world.home().join("mods/clock").join(file);
            let before = std::fs::read(&path).ok();
            std::fs::write(&path, text).unwrap();
            let mut person = yes();
            let why = error(world.update("clock", &mut person));
            assert!(why.contains("changes of yours") && person.saw.is_empty(), "{why}");
            assert!(error(world.with(&|_| Ok(()), |mods| mods.remove("clock", &mut yes()))).contains("so it stays"));
            assert!(world.with(&|_| Ok(()), |mods| mods.list().unwrap()).contains("has changes of yours"));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
            match before { Some(bytes) => std::fs::write(&path, bytes).unwrap(), None => std::fs::remove_file(&path).unwrap() }
        }
        // Also one made while it was checked.
        let edits = |_: &Path| { std::fs::write(world.home().join("mods/clock/main.js"), "late")?; Ok(()) };
        assert!(error(world.with(&edits, |mods| mods.update("clock", &mut yes()))).contains("so it stays"));
        assert_eq!(world.read("mods/clock/main.js"), "late");
        std::fs::write(world.home().join("mods/clock/main.js"), "one\ntwo\n").unwrap();

        assert!(world.update("clock", &mut yes()).unwrap());
        assert_eq!(world.read("mods/clock/new.js"), "a\nb");
        assert!(!world.home().join("mods/clock/old.js").exists());

        // An exact commit goes back to the first, and stays there.
        assert!(world.install(&format!("ann/things/mods/clock@{first}"), &mut yes()).unwrap());
        world.update("clock", &mut yes()).unwrap();
        assert_eq!(world.read("mods/clock/main.js"), "one\ntwo\n");
    }

    /// The app writes a jsconfig.json next to a mod once. One of the person's own is theirs.
    #[test]
    fn a_persons_jsconfig_stays() {
        let world = World::new("jsconfig");
        world.commit("ann/clock", &[("main.js", Some("one"))]);
        world.install("ann/clock", &mut yes()).unwrap();
        let config = world.home().join("mods/clock/jsconfig.json");
        std::fs::write(&config, "mine").unwrap();
        let remove = || world.with(&|_| Ok(()), |mods| mods.remove("clock", &mut yes()));

        world.commit("ann/clock", &[("main.js", Some("two"))]);
        // Loading it for the check writes the app's own.
        let checked = |dir: &Path| { std::fs::write(dir.join("jsconfig.json"), apollo_shell::EDITOR_CONFIG)?; Ok(()) };
        assert!(world.with(&checked, |mods| mods.update("clock", &mut yes())).unwrap());
        assert_eq!((world.read("mods/clock/main.js").as_str(), world.read("mods/clock/jsconfig.json").as_str()), ("two", "mine"));
        assert!(error(remove()).contains("jsconfig.json is yours"));
        assert_eq!(std::fs::read_to_string(&config).unwrap(), "mine");

        world.commit("ann/clock", &[("main.js", Some("three"))]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            // The list can't be written: the old version is back, with it.
            let (list, dir) = (world.home().join("github-mods.json"), world.root.join("closed"));
            std::fs::create_dir(&dir).unwrap();
            std::fs::rename(&list, dir.join("list")).unwrap();
            symlink(dir.join("list"), &list).unwrap();
            std::fs::set_permissions(&dir, PermissionsExt::from_mode(0o500)).unwrap();
            let done = world.with(&checked, |mods| mods.update("clock", &mut yes()));
            std::fs::set_permissions(&dir, PermissionsExt::from_mode(0o700)).unwrap();
            assert!(done.is_err());
            assert_eq!((world.read("mods/clock/main.js").as_str(), world.read("mods/clock/jsconfig.json").as_str()), ("two", "mine"));

            // A link stays a link, also one that leads nowhere.
            std::fs::remove_file(&config).unwrap();
            symlink("../shared.json", &config).unwrap();
            assert!(world.with(&checked, |mods| mods.update("clock", &mut yes())).unwrap());
            assert_eq!(std::fs::read_link(&config).unwrap(), Path::new("../shared.json"));
            assert!(error(remove()).contains("jsconfig.json is yours"));
        }

        // The app's own goes with the mod.
        std::fs::remove_file(&config).unwrap();
        std::fs::write(&config, apollo_shell::EDITOR_CONFIG).unwrap();
        assert!(remove().unwrap());
        assert!(!world.home().join("mods/clock").exists());
    }

    #[test]
    fn a_name_that_is_taken_is_refused_and_remove_takes_only_what_came() {
        let world = World::new("names");
        world.commit("ann/clock", &[("main.js", Some(VIEW))]);
        world.commit("bob/clock", &[("main.js", Some(VIEW))]);
        world.commit("ann/files", &[("main.js", Some(VIEW))]);
        assert!(error(world.install("ann/files", &mut yes())).contains("of its own"));
        std::fs::create_dir(world.home().join("mods/clock")).unwrap();
        assert!(error(world.install("ann/clock", &mut yes())).contains("not from GitHub"));
        assert!(error(world.with(&|_| Ok(()), |mods| mods.remove("clock", &mut yes()))).contains("no mod \"clock\" from GitHub"));
        std::fs::remove_dir(world.home().join("mods/clock")).unwrap();
        world.install("ann/clock", &mut yes()).unwrap();
        assert!(error(world.install("bob/clock", &mut yes())).contains("is from ann/clock"));

        std::fs::create_dir(world.home().join("layouts")).unwrap();
        std::fs::write(world.home().join("layouts/mine.json"), r#"{"content":{"mod":"clock"}}"#).unwrap();
        let mut person = yes();
        assert!(world.with(&|_| Ok(()), |mods| mods.remove("clock", &mut person)).unwrap());
        assert!(person.saw.contains("used by  layouts/mine.json"), "{}", person.saw);
        assert!(!world.home().join("mods/clock").exists());
        assert!(world.with(&|_| Ok(()), |mods| mods.list().unwrap()).starts_with("No mods"));
        // A person removed the folder: it can come again.
        world.install("ann/clock", &mut yes()).unwrap();
        std::fs::remove_dir_all(world.home().join("mods/clock")).unwrap();
        assert!(world.with(&|_| Ok(()), |mods| mods.list().unwrap()).contains("folder is gone"));
        assert!(world.update("clock", &mut yes()).unwrap());
        assert_eq!(world.read("mods/clock/main.js"), VIEW);
    }

    #[test]
    fn links_large_files_and_more_code_from_elsewhere_are_refused() {
        let world = World::new("refused");
        world.commit("ann/large", &[("main.js", Some(VIEW)), ("a.bin", Some(&"x".repeat(MAX_FILE as usize + 1)))]);
        world.commit("ann/many", &[("main.js", Some(VIEW)), ("a", Some(&"a".repeat(MAX_FILE as usize))), ("b", Some(&"b".repeat(MAX_FILE as usize))), ("c", Some(&"c".repeat(MAX_FILE as usize))), ("d", Some(&"d".repeat(MAX_FILE as usize)))]);
        world.commit("ann/more", &[("main.js", Some(VIEW)), ("gpui-shell.json", Some("{}"))]);
        world.commit("ann/none", &[("README.md", Some("x"))]);
        world.commit("ann/two", &[("mods/a/main.js", Some("x")), ("mods/b/main.js", Some("x"))]);
        world.commit("ann/link", &[("main.js", Some(VIEW)), ("target", Some("/etc/passwd"))]);
        let id = world.git("ann/link", &["hash-object", "target"]);
        world.git("ann/link", &["update-index", "--add", "--cacheinfo", &format!("120000,{id},out")]);
        world.git("ann/link", &["commit", "-qm", "link"]);
        world.commit("ann/inside", &[("main.js", Some(VIEW))]);
        let head = world.git("ann/inside", &["rev-parse", "HEAD"]);
        world.git("ann/inside", &["update-index", "--add", "--cacheinfo", &format!("160000,{head},sub")]);
        world.git("ann/inside", &["commit", "-qm", "sub"]);
        for (repo, why) in [
            ("ann/large", "a.bin is larger than 4.0 MB"), ("ann/many", "more than 16.0 MB"), ("ann/more", "fetch more code"), ("ann/none", "has no mod"),
            ("ann/two", "apollo-app mod install ann/two/mods/b"), ("ann/link", "out is a link"), ("ann/inside", "sub is another repository"),
            ("ann/nobody", "no repository ann/nobody"), ("ann/two@v9", "no tag, branch or commit v9"), ("ann/two/mods/c", "is not a mod"),
        ] {
            let mut person = yes();
            let said = error(world.install(repo, &mut person));
            assert!(said.contains(why) && person.saw.is_empty(), "{repo}: {said}");
        }
        assert!(world.install("ann/two/mods/b", &mut yes()).unwrap());
    }

    #[test]
    fn a_path_that_leaves_the_folder_or_fools_a_terminal_is_wrong() {
        for path in ["../x", "a/../../x", "/etc/x", "a//b", ".", "a/./b"] { assert_eq!(wrong_path(path), Some("leaves the folder of the mod"), "{path}"); }
        for path in ["a\\..\\x", "C:x", "a\u{1b}[2J", "a\nb", "con", "a/NUL.txt", "com1.js", "x.", "a \u{202e}b"] { assert_eq!(wrong_path(path), Some("has a name that not every system can keep"), "{path:?}"); }
        assert!(wrong_path(&"a/".repeat(20)).is_some());
        for path in ["main.js", "lib/a b.js", "字/图.png", "com.js", "console.js"] { assert_eq!(wrong_path(path), None, "{path}"); }
    }

    /// Git keeps such a tree when somebody makes one by hand.
    #[test]
    fn a_tree_with_a_path_out_of_it_is_refused() {
        let world = World::new("path");
        world.commit("ann/out", &[("main.js", Some(VIEW))]);
        let blob = world.git("ann/out", &["rev-parse", "HEAD:main.js"]);
        let bytes = |id: &str| id.as_bytes().chunks(2).map(|two| u8::from_str_radix(std::str::from_utf8(two).unwrap(), 16).unwrap()).collect::<Vec<_>>();
        let raw = bytes(&blob);
        let entry = |mode: &str, name: &str, id: &[u8]| [format!("{mode} {name}\0").as_bytes(), id].concat();
        let tree = |entries: Vec<u8>| {
            std::fs::write(world.repo("ann/out").join("tree"), entries).unwrap();
            world.git("ann/out", &["hash-object", "-t", "tree", "-w", "--literally", "tree"])
        };
        let main = entry("100644", "main.js", &raw);
        let up = [entry("40000", "..", &bytes(&tree(main.clone()))), main.clone()].concat();
        for (branch, entries, path) in [("up", up, "../main.js"), ("back", [entry("100644", "a\\..\\evil.js", &raw), main].concat(), "a\\..\\evil.js")] {
            let commit = world.git("ann/out", &["commit-tree", &tree(entries), "-m", "bad"]);
            world.git("ann/out", &["update-ref", &format!("refs/heads/{branch}"), &commit]);
            let said = error(world.install(&format!("ann/out@{branch}"), &mut yes()));
            assert!(said.contains(&format!("refused: {path}")), "{said}");
        }
    }

    #[test]
    fn a_damaged_list_stops_everything_and_stays() {
        let world = World::new("damaged");
        world.commit("ann/clock", &[("main.js", Some(VIEW))]);
        for text in ["{", r#"{"../x":{"repo":"a/b","commit":"0000000000000000000000000000000000000000","files":{}}}"#, r#"{"x":{"repo":"-u/b","commit":"0000000000000000000000000000000000000000","files":{}}}"#] {
            std::fs::write(world.home().join("github-mods.json"), text).unwrap();
            assert!(error(world.install("ann/clock", &mut yes())).contains("is damaged"));
            assert_eq!(world.read("github-mods.json"), text);
        }
    }
}
