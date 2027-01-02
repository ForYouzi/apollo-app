//! `worktree.*`: Git worktrees and the spaces that show them. A key, a menu's dialog and a script do
//! the same; Git's part is in worktree.rs.
use super::*;
use crate::worktree::{self, Agreed, Checkout, New, Place, Repo};

/// How long a space's programs get to end before their folder goes.
const ENDS: Duration = Duration::from_secs(10);

fn no(why: impl Into<String>) -> Value { json!({ "error": why.into() }) }

impl AppWindow {
    /// Where a space is now: its first terminal's folder, else where it was made.
    fn space_folder(&self, space: &model::Space) -> Option<String> {
        // Not that of a program of another machine, which one of its tabs shows.
        let here = |address: &&str| shared::on(address) == space.machine.as_deref();
        let seen = space.tabs.iter().flat_map(|tab| tab.root.panes()).filter_map(|pane| pane.terminal()).filter(here).map(str::to_owned);
        seen.chain(self.programs_in(&space.id)).filter_map(|address| self.cwds.get(&address)).find(|cwd| !cwd.is_empty()).cloned()
            .or_else(|| Some(space.folder.clone()).filter(|folder| !folder.is_empty()))
    }

    /// The spaces in a checkout, in their order.
    fn spaces_in(&self, path: &str, all: &[Checkout], machine: Option<&str>) -> Vec<String> {
        self.model.spaces.iter().filter(|s| s.machine.as_deref() == machine && self.space_folder(s).is_some_and(|folder| worktree::shows(&folder, path, all))).map(|s| s.id.clone()).collect()
    }

    /// The machine a command is about, and a folder of its repository there (None: the home folder).
    fn worktree_place(&self, args: &Value) -> Result<(Option<String>, Option<String>), String> {
        for k in ["branch", "from", "path", "folder", "machine"] {
            if !args[k].is_null() && !args[k].is_string() { return Err(format!("{k} is a text, in quotes")); }
        }
        let (named, folder) = (Self::arg(args, "space"), Self::owned(args, "folder"));
        let given = Self::arg(args, "machine").map(|m| Some(m).filter(|m| !m.is_empty()));
        let space = match named {
            Some(id) => match self.model.space(id) {
                None if folder.is_none() => return Err(format!("no space {id:?}")),
                space => space,
            },
            None if folder.is_some() => None,
            None => self.model.active_space(),
        }.filter(|s| given.is_none_or(|machine| s.machine.as_deref() == machine));
        let machine = given.map_or_else(|| space.and_then(|s| s.machine.clone()), |m| m.map(str::to_owned));
        Ok((machine, folder.or_else(|| space.and_then(|s| self.space_folder(s)))))
    }

    pub(super) fn worktree_command(&mut self, name: &str, args: Value, person: bool, reply: &mut Option<std::sync::mpsc::Sender<Value>>, window: &mut Window, cx: &mut Context<Self>) -> Value {
        let given = |keys: &[&str]| keys.iter().any(|k| !args[*k].is_null());
        let asks = match name {
            "worktree.new" => !given(&["branch", "from", "path"]),
            "worktree.open" => !given(&["branch", "path"]),
            "worktree.remove" => args["confirmed"] != true && args["check"] != true,
            _ => false,
        };
        if person && asks {
            let action = &name["worktree.".len()..];
            let size = if action == "open" { (560, 480) } else { (440, 260) };
            let space = Self::owned(&args, "space").or_else(|| self.model.active.clone().filter(|_| args["folder"].is_null()));
            let mut props = json!({ "space": space, "folder": args["folder"], "machine": args["machine"], "action": action });
            // The one it names, not the one that is shown.
            if action == "remove" { for key in ["path", "branch"] { props[key] = args[key].clone(); } }
            self.open_overlay(mods::new_overlay_id(), json!({ "mod": "worktree", "kind": "dialog", "width": size.0, "height": size.1, "props": props }), window, cx);
            return json!({ "ok": true });
        }
        let missing = match name {
            "worktree.open" if asks => Some("branch or path"),
            "worktree.remove" if !given(&["space", "path", "branch"]) => Some("space, path or branch"),
            _ => None,
        };
        if let Some(missing) = missing { return no(format!("{name} needs {missing}")); }
        let (machine, folder) = match self.worktree_place(&args) { Ok(place) => place, Err(why) => return no(why) };
        // A worktree without a space to show it would only be half of what was asked.
        if matches!(name, "worktree.new" | "worktree.open") && let Err(why) = self.require_document(machine.as_deref()) { return no(why); }
        let (name, reply) = (name.to_owned(), reply.take());
        cx.spawn_in(window, async move |this, cx| {
            let done = match name.as_str() {
                "worktree.list" => list(&this, machine, folder, cx).await,
                "worktree.new" => new(&this, args, machine, folder, person, cx).await,
                "worktree.open" => open(&this, args, machine, folder, person, cx).await,
                _ => remove(&this, args, machine, folder, person, cx).await,
            };
            let answer = done.unwrap_or_else(|why| why);
            if let Some(reply) = reply { let _ = reply.send(answer); return; }
            let Some(why) = answer["error"].as_str() else { return };
            let _ = this.update_in(cx, |this, window, cx| if !this.draining { this.command_error(&name, why, window, cx) });
        }).detach();
        json!({ "ok": true })
    }
}

type This = WeakEntity<AppWindow>;
type Done = Result<Value, Value>;

/// Git's part, off the window's thread: `work` gets the machine, its home folder and the folder.
async fn there<R: Send + 'static>(
    machine: Option<String>, folder: Option<String>, cx: &mut AsyncWindowContext,
    work: impl FnOnce(&Place, &str, &str) -> Result<R, String> + Send + 'static,
) -> Result<R, Value> {
    cx.background_executor().spawn(async move {
        let place = Place::on(machine.clone());
        let home = if machine.is_some() { place.home()? } else { home() };
        let folder = match folder {
            Some(folder) => {
                let full = worktree::absolute("folder", &folder, &home)?;
                if folder.starts_with('~') { full } else { folder }
            }
            None => home.clone(),
        };
        work(&place, &home, &folder)
    }).await.map_err(no)
}

fn directory(home: &str) -> Result<String, String> {
    let text = match std::fs::read_to_string(settings::path()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("settings.json: {e}")),
        text => text.unwrap_or_default(),
    };
    worktree::directory(&text, home)
}

fn closed<T>(_: T) -> Value { no("the window closed") }

async fn list(this: &This, machine: Option<String>, folder: Option<String>, cx: &mut AsyncWindowContext) -> Done {
    let (found, home, folder, directory) = there(machine.clone(), folder, cx, |place, home, folder| {
        let found = match place.repo(folder)? {
            Some(repo) => Some((place.checkouts(&repo)?, repo)),
            None => None,
        };
        Ok((found, home.to_owned(), folder.to_owned(), directory(home)))
    }).await?;
    let mut answer = json!({ "repo": null, "folder": folder, "home": home, "directory": directory.as_ref().ok(), "worktrees": [] });
    if let Err(why) = directory { answer["directory_error"] = json!(why); }
    let Some((all, repo)) = found else { return Ok(answer) };
    for (key, value) in [("repo", json!(repo.name)), ("main", json!(repo.main)), ("folder", json!(repo.top)), ("linked", json!(repo.linked))] { answer[key] = value; }
    answer["worktrees"] = this.update(cx, |this, _| all.iter().map(|c| {
        let mut row = json!(c);
        row["space"] = json!(this.spaces_in(&c.path, &all, machine.as_deref()).first());
        row
    }).collect()).map_err(closed)?;
    Ok(answer)
}

/// A new space there, with what else it was asked for.
async fn space_in(this: &This, path: &str, args: &Value, machine: Option<&str>, person: bool, cx: &mut AsyncWindowContext) -> Result<Value, Value> {
    let mut space = json!({ "folder": path, "machine": machine.unwrap_or_default() });
    for key in ["name", "tab", "argv", "task", "focus"] {
        if !args[key].is_null() { space[key] = args[key].clone(); }
    }
    let made = this.update_in(cx, |this, window, cx| this.ask("space.new", space, person, window, cx)).map_err(closed)?.await;
    if made["error"].is_string() { Err(made) } else { Ok(made) }
}

async fn new(this: &This, args: Value, machine: Option<String>, folder: Option<String>, person: bool, cx: &mut AsyncWindowContext) -> Done {
    let new = New { branch: AppWindow::owned(&args, "branch"), from: AppWindow::owned(&args, "from"), path: AppWindow::owned(&args, "path") };
    let (path, branch) = there(machine.clone(), folder, cx, move |place, home, folder| place.create(&place.need(folder)?, &new, home, || directory(home))).await?;
    let mut made = space_in(this, &path, &args, machine.as_deref(), person, cx).await.unwrap_or_else(|why| {
        no(format!("The worktree is in {path}, but no space opened: {}", why["error"].as_str().unwrap_or_default()))
    });
    made["path"] = json!(path);
    made["branch"] = json!(branch);
    let _ = this.update(cx, |this, _| this.tell_worktree("created", machine.as_deref(), &made, Value::Null));
    Ok(made)
}

/// The folder of the worktree that a command names: by path, by branch, or the one the folder is in.
fn named(place: &Place, home: &str, folder: &str, args: &Value) -> Result<Repo, String> {
    if let Some(path) = AppWindow::arg(args, "path") {
        let path = worktree::absolute("path", path, home)?;
        let repo = place.need(&path)?;
        return if place.is_top(&path)? { Ok(repo) } else { Err(format!("{path} is not a worktree's own folder: that is {}.", repo.top)) };
    }
    let repo = place.need(folder)?;
    let Some(branch) = AppWindow::arg(args, "branch") else { return Ok(repo) };
    let all = place.checkouts(&repo)?;
    let found = all.iter().find(|c| c.branch.as_deref() == Some(branch)).ok_or_else(|| format!("No worktree of {} has the branch {branch}.", repo.name))?;
    place.need(&found.path)
}

fn branch(repo: &Repo, all: &[Checkout]) -> Option<String> {
    all.iter().find(|c| c.path == repo.top)?.branch.clone()
}

async fn open(this: &This, args: Value, machine: Option<String>, folder: Option<String>, person: bool, cx: &mut AsyncWindowContext) -> Done {
    let asked = args.clone();
    let (repo, all) = there(machine.clone(), folder, cx, move |place, home, folder| {
        let repo = named(place, home, folder, &asked)?;
        let all = place.checkouts(&repo)?;
        Ok((repo, all))
    }).await?;
    let shown = this.update_in(cx, |this, window, cx| {
        let id = this.spaces_in(&repo.top, &all, machine.as_deref()).into_iter().next()?;
        if AppWindow::focus(&args) { this.run_as("space.select", json!({ "id": id }), person, window, cx); }
        Some(json!({ "space": id }))
    }).map_err(closed)?;
    let already_open = shown.is_some();
    let mut answer = match shown {
        Some(shown) => shown,
        None => space_in(this, &repo.top, &args, machine.as_deref(), person, cx).await?,
    };
    answer["path"] = json!(repo.top);
    answer["branch"] = json!(branch(&repo, &all));
    let _ = this.update(cx, |this, _| this.tell_worktree("opened", machine.as_deref(), &answer, json!({ "already_open": already_open })));
    Ok(answer)
}

async fn remove(this: &This, args: Value, machine: Option<String>, folder: Option<String>, person: bool, cx: &mut AsyncWindowContext) -> Done {
    let agreed = Agreed::read(&args["force"]).map_err(no)?;
    let asked = args.clone();
    let (repo, all, losses) = there(machine.clone(), folder, cx, move |place, home, folder| {
        let repo = named(place, home, folder, &asked)?;
        let all = place.removable(&repo)?;
        let losses = place.losses(&repo)?;
        Ok((repo, all, losses))
    }).await?;
    let answer = json!({ "path": repo.top, "branch": branch(&repo, &all), "loses": losses });
    let refuse = |losses: &worktree::Losses| {
        let mut why = answer.clone();
        why["error"] = json!(format!("{} is still there: {}. Pass force: true to lose that.", repo.top, losses.why()));
        why["loses"] = json!(losses);
        why
    };
    let spaces = {
        let (top, all, machine, own) = (repo.top.clone(), all.clone(), machine.clone(), AppWindow::owned(&args, "space"));
        move |this: &AppWindow| {
            let spaces = this.spaces_in(&top, &all, machine.as_deref());
            own.as_ref().filter(|id| spaces.contains(id)).map_or(spaces.clone(), |own| vec![own.clone()])
        }
    };
    if args["check"] == true {
        let mut answer = answer;
        // What its space ends, and what runs on.
        let closes = this.update(cx, |this, _| this.closing_told(&spaces(this))).map_err(closed)?;
        match closes { Ok(closes) => answer["closes"] = closes, Err(why) => answer["closes"] = json!({ "named": [], "stays": [], "says": [why] }) }
        return Ok(answer);
    }
    if !agreed.allows(&losses) { return Err(refuse(&losses)); }
    // With a path or branch alone, a space only says which repository. Else it is the one that was confirmed.
    let confirmed = AppWindow::arg(&args, "space").filter(|_| !args["folder"].is_null() || args["path"].is_null() && args["branch"].is_null());
    let (ending, closed_space) = this.update_in(cx, |this, window, cx| {
        let spaces = spaces(this);
        let Some(first) = spaces.first().cloned() else { return Ok((Vec::new(), None)) };
        if confirmed.is_some_and(|id| first != id) { return Err(no(format!("Nothing was removed: {} is in this worktree now. Ask again for that one.", spaces.join(", ")))); }
        this.require_document(machine.as_deref()).map_err(no)?;
        if args["confirmed"] != true { return Err(no(format!("Its space {} would close, and its terminals end: pass confirmed: true.", spaces.join(", ")))); }
        // With what it would do now, for a dialog that asks again.
        let ending = this.close_for_worktree(&spaces, &args, person).map_err(|why| json!({ "error": why, "closes": this.closing_told(&spaces).unwrap_or_default() }))?;
        this.sync(window, cx);
        Ok((ending, Some(first)))
    }).map_err(closed)??;
    // Its programs may still write.
    let mut waited = Duration::ZERO;
    while this.update(cx, |this, _| ending.iter().any(|t| this.live.get(t).is_some_and(|r| r["state"] == "live"))).map_err(closed)? {
        if waited >= ENDS { return Err(no(format!("The space's terminals haven't stopped yet. {}", if person { "Press Enter to check again." } else { "Run it again." }))); }
        let step = Duration::from_millis(50);
        cx.background_executor().timer(step).await;
        waited += step;
    }
    let forced = !args["force"].is_null() && args["force"] != false;
    let done = there(machine.clone(), None, cx, { let top = repo.top.clone(); move |place, _, _| place.remove(&place.need(&top)?, &agreed) }).await?;
    match done {
        Ok(()) => {
            let _ = this.update(cx, |this, _| this.tell_worktree("removed", machine.as_deref(), &answer, json!({ "forced": forced, "workspace_id": closed_space })));
            Ok(answer)
        }
        Err(losses) => Err(refuse(&losses)),
    }
}
