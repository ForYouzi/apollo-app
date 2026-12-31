// A lazy file browser for the focused pane's folder, with bounded read-only previews.
import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex, Editor, EditorState, ScrollHandle } from "gpui-base";
import { spaces, panes, focused, apc, exec, nextCommand, readTextFile, run, watchFolder, theme, settings, window, props, layout } from "apollo";
import { Switcher } from "./switcher.js";
import { Worktrees } from "./worktrees.js";

// The panels share data in one VM, but their host tasks belong to separate copies.
const scans = globalThis[Symbol.for("apollo.repoStatus.v2")] ??= new Map();

async function repoStatus(root, on, { after, visiting, urgent, allowInactive }, cx, current) {
  const repo = JSON.stringify([on, root]), now = Date.now();
  for (const [key, scan] of scans) {
    if (scan.pollAt <= now || (!scan.pollAt && scan.task.is_done())) scans.delete(key);
  }
  while (current()) {
    let scan = scans.get(repo);
    const pending = scan && !scan.pollAt && !scan.task.is_done();
    const reusable = scan?.status?.code === 0 && Date.now() < scan.pollAt
      && (scan.started >= after || (!urgent && Date.now() < scan.watchAt));
    if (!reusable && (!pending || (visiting && scan.started !== undefined && scan.started < after))) {
      if (!allowInactive && window()?.active === false) return null;
      const next = {};
      next.task = cx.spawn(async cx => {
        await cx.sleep(25); // Let both listeners for a watch batch join before starting Git.
        if (!allowInactive && window()?.active === false) return;
        next.started = Date.now();
        try {
          next.status = await exec("git", ["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all"], { cwd: root, on });
        } catch (error) {
          next.error = error;
        } finally {
          const finished = Date.now(), duration = finished - next.started;
          const delay = duration < 500 ? 0 : Math.min(60000, 5 * duration);
          next.watchAt = finished + delay;
          next.pollAt = finished + Math.max(10000, delay);
          if (next.status?.code !== 0 && scans.get(repo) === next) scans.delete(repo);
        }
      });
      scans.set(repo, next);
      scan = next;
    }
    // Resume through our own host task, so another copy's close cannot cancel our follow-up work.
    while (current() && !scan.pollAt && !scan.task.is_done()) await cx.sleep(50);
    if (!current()) return null;
    if (!scan.pollAt) continue; // The scanning copy closed or reloaded.
    return scan;
  }
  return null;
}

function location() {
  const space = spaces().find(s => s.active), f = focused();
  const pane = f?.pane ? panes().find(p => p.pane === f.pane) : null;
  const on = f?.pane === null ? (f.terminal?.includes("/") ? f.terminal.split("/")[0] : null) : space?.machine ?? null;
  return { cwd: pane?.cwd || f?.cwd || space?.folder, on, space: space?.id };
}
const under = (root, path) => `${root.endsWith("/") ? root : root + "/"}${path}`;
const LANG = { ts: "js", tsx: "js", mts: "js", cts: "js", jsx: "js", mjs: "js", toml: "yaml", jsonc: "json", svelte: "html", vue: "html" };
const PER_FOLDER = 500, TOTAL = 5000;

// A folder on another machine, as its core lists it: one more than is shown, and .git.
async function remoteDirectory(path, on) {
  const r = await apc(["file", "ls", "--json", "--on", on, "--limit", String(PER_FOLDER + 2), "--", path]);
  let answer;
  try { answer = JSON.parse(r.stdout || r.stderr); } catch {}
  if (r.code !== 0 || !answer) {
    const { kind, message } = answer?.error ?? {};
    throw new Error((["not_found", "invalid_params"].includes(kind) ? null : message ?? r.stderr) || "Cannot list this folder");
  }
  return answer.entries.filter(e => e.name !== ".git").map(e => ({ name: e.name, dir: (e.to_kind ?? e.kind) === "folder", ...e.unreadable && { unreadable: true } }));
}

async function directory(path, on) {
  if (on) return remoteDirectory(path, on);
  const windowsDirectory = async () => {
    // Windows PowerShell otherwise uses the console code page; exec decodes UTF-8.
    // Links keep directory attributes even when dangling; check their target.
    // Other reparse points (OneDrive's folders) have no LinkType and are folders.
    // PowerShell reads curly single quotes as quotes too, so they're doubled like '.
    const r = await exec("powershell", ["-NoProfile", "-Command", "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); & { param($p) @(Get-ChildItem -LiteralPath $p -Force -ErrorAction Stop | Where-Object Name -ne '.git' | Select-Object -First 501 | ForEach-Object { @{ name=$_.Name; dir=($_.PSIsContainer -and (-not ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) -or -not $_.LinkType -or ($_.Target -and [IO.Directory]::Exists(([IO.Path]::Combine([IO.Path]::GetDirectoryName($_.FullName), $_.Target[0])))))) } }) | ConvertTo-Json -Compress } '" + path.replace(/['‘’‚‛]/g, "$&$&") + "'"]);
    if (r.code !== 0) throw new Error(r.stderr || "Cannot list this folder");
    const result = JSON.parse(r.stdout || "[]");
    return Array.isArray(result) ? result : [result];
  };
  if (window()?.platform === "windows" && !settings()?.wsl) return windowsDirectory();
  const script = 'n=0; for p in "$1"/* "$1"/.[!.]* "$1"/..?*; do [ -e "$p" ] || [ -L "$p" ] || continue; name=${p##*/}; [ "$name" = .git ] && continue; if [ -d "$p" ]; then kind=d; else kind=f; fi; printf "%s\\0%s\\0" "$kind" "$name"; n=$((n+1)); [ "$n" -gt 500 ] && break; done; test -d "$1"';
  const r = await exec("sh", ["-c", script, "files", path]);
  if (r.code !== 0) throw new Error(r.stderr || "Cannot list this folder");
  const fields = r.stdout.split("\0"), out = [];
  for (let i = 0; i + 1 < fields.length; i += 2) out.push({ name: fields[i + 1], dir: fields[i] === "d" });
  return out;
}

// Whether every place of this panel in the layout is folded away. A copy doesn't know which one it is, so with one in a
// tab or a pane, or in none of these, it is there to see.
function folded(node) {
  const places = (node, hidden) => {
    const here = hidden || node?.hidden === true;
    if (node?.content?.mod === "files") return [here];
    return (node?.children ?? []).flatMap(child => places(child, here || node.type === "stack" && Boolean(node.active) && node.active !== child.id));
  };
  const all = places(node, false);
  return all.length > 0 && all.every(Boolean) && !panes().some(pane => pane.mod === "files");
}

export default class Files extends View {
  init(_props, cx) {
    this.saved = new Map();
    this.width = 0; this.away = false;
    this.trees = new Worktrees(location, cx => cx.notify());
    this.switcher = new Switcher(this.trees, cx => this.refresh(cx));
    this.entries = new Map(); this.folders = new Set(); this.pending = new Set(); this.marks = {};
    // The row the keyboard is on, null until it is used here.
    this.at = null; this.keys = false; this.handle = cx.focus_handle(); this.scroll = ScrollHandle.new();
    cx.spawn(async cx => {
      for (;;) {
        const command = await nextCommand();
        if (command === "open" || command === "focus") this.take(cx);
      }
    });
    this.refresh(cx);
    cx.timer.every(500, cx => { if (this.checkKeys()) cx.notify(); this.refreshIfDue(cx); });
  }

  key() { return JSON.stringify(this.trees.place()); }

  // Folded away and there again: seen before it is drawn, so that nothing of before is.
  unfold() {
    const away = folded(layout());
    if (this.away && !away) { if (this.context) this.context.catchUp = true; this.trees.back(); }
    this.away = away;
  }

  refreshIfDue(cx) {
    const active = window()?.active !== false, context = this.context;
    const refocused = active && this.windowActive === false;
    this.windowActive = active;
    if (!context) return;
    if (refocused && (context.dirtyAt || !context.watch)) context.catchUp = true;
    this.unfold();
    if (!active || this.away) return;
    this.trees.look(cx);
    // Changes may have chosen another worktree: both show the same.
    if (this.key() !== context.key) { this.refresh(cx); cx.notify(); return; }
    if (this.loading) return;
    const now = Date.now();
    if (context.catchUp || (context.dirtyAt && now >= context.watchAt) || now >= context.pollAt) this.refresh(cx);
  }

  watch(root, context, cx) {
    if (context.on || context.watch?.root === root) return;
    context.watch?.pending?.cancel();
    const watch = { root };
    context.watch = watch;
    cx.spawn(async cx => {
      try {
        while (this.context === context && context.watch === watch) {
          watch.pending = watchFolder(root);
          const paths = await watch.pending;
          if (paths.length && context.watch === watch && this.current(context)) {
            context.dirtyAt = Date.now() + 1;
            this.refreshIfDue(cx);
          }
        }
      } catch {
        if (context.watch === watch) context.watch = null;
      }
    });
  }

  current(context) {
    return this.context === context && this.key() === context.key;
  }

  async loadFolder(path, context) {
    const { on, cwd: root } = context;
    const entries = await directory(path ? under(root, path) : root, on);
    if (!this.current(context) || (path && !this.folders.has(path))) return;
    const used = [...this.entries.entries()].filter(([p]) => p !== path).reduce((n, [, e]) => n + e.length, 0);
    this.entries.set(path, entries.slice(0, Math.max(0, Math.min(PER_FOLDER, TOTAL - used))).sort((a, b) => Number(b.dir) - Number(a.dir) || a.name.localeCompare(b.name)));
    if (entries.length > PER_FOLDER || used + entries.length > TOTAL) this.limited = true;
  }

  refresh(cx) {
    const { cwd, on } = this.trees.place(), next = this.key();
    const visiting = next !== this.context?.key;
    if (visiting) {
      if (this.context) {
        this.saved.set(this.context.key, { folders: this.folders, file: this.file });
        this.context.watch?.pending?.cancel();
      }
      const saved = this.saved.get(next);
      this.context = { key: next, cwd, on, dirtyAt: 0 }; this.root = cwd; this.on = on; this.entries = new Map(); this.folders = new Set(saved?.folders);
      this.pending = new Set(); this.marks = {}; this.show(null); this.error = null; this.limited = false;
      this.loading = false;
      this.context.opens = saved?.file;
    }
    const context = this.context;
    const now = Date.now();
    if (!cwd) {
      context.catchUp = false;
      context.dirtyAt = 0;
      context.pollAt = now + 10000;
      return;
    }
    if (this.loading) return;
    if (context.catchUp && !context.dirtyAt) context.dirtyAt = now + 1;
    const request = {
      after: visiting ? now + 1 : context.dirtyAt || (context.lastStatus ?? -1) + 1,
      visiting,
      urgent: visiting || context.catchUp,
      allowInactive: visiting,
    };
    context.catchUp = false;
    context.pollAt = context.watchAt = now + 10000;
    this.loading = true;
    this.limited = false;
    cx.spawn(async cx => {
      try {
        // It can be another worktree than the folder in front: then this ends, and the next one is about that.
        await this.trees.ready(cx);
        if (!this.current(context)) return;
        // What was open here is again, now that it is known that this is shown.
        if (context.opens) { this.show(context.opens, cx); context.opens = null; }
        this.watch(cwd, context, cx);
        const dirtyAtListing = context.dirtyAt;
        for (const path of ["", ...this.folders]) {
          if (!this.current(context)) return;
          await this.loadFolder(path, context);
        }
        const top = await exec("git", ["rev-parse", "--show-toplevel"], { cwd, on }).catch(() => null);
        if (!this.current(context)) return;
        const marks = {};
        let covered = dirtyAtListing;
        if (top?.code === 0) {
          const root = top.stdout.trim();
          this.trees.found(cwd, root);
          const scan = await repoStatus(root, on, request, cx, () => this.context === context);
          if (!scan || !this.current(context)) return;
          const { status, started, pollAt, watchAt } = scan;
          context.lastStatus = started;
          context.pollAt = pollAt;
          context.watchAt = watchAt;
          covered = Math.min(dirtyAtListing, started);
          if (request.urgent && request.after > started) context.catchUp = true;
          if (status?.code === 0) for (const entry of status.stdout.split("\0").filter(Boolean).slice(0, TOTAL)) {
            const xy = entry.slice(0, 2);
            marks[under(root, entry.slice(3))] = xy === "??" || xy.includes("A") ? "A" : xy.includes("U") ? "U" : xy.includes("D") ? "D" : "M";
          }
        } else {
          context.watchAt = Date.now();
        }
        if (!this.current(context)) return;
        if (context.dirtyAt <= covered) context.dirtyAt = 0;
        this.marks = marks; this.error = null;
      } catch (e) { if (this.current(context)) { this.error = String(e); this.trees.look(cx, true); } } // The worktree may be gone.
      finally {
        if (this.context === context) this.loading = false;
        cx.notify();
      }
    });
  }

  // The keyboard comes here: to the file on show, else to the list.
  take(cx) {
    this.keys = true;
    if (this.code && !this.trees.waiting) this.code.focus();
    else { this.at ??= this.last ?? this.list()[0]?.path ?? null; this.handle.focus(); }
    cx.notify();
  }

  // Whether the person took the keyboard elsewhere, such as with a click in a terminal.
  checkKeys() {
    if (this.keys && this.handle.is_focused()) this.held = true;
    else if (this.held && !this.file) {
      this.last = this.at;
      this.held = this.keys = false; this.at = null;
      return true;
    }
    return false;
  }

  // Back to the pane the person came from.
  leave() {
    this.held = this.keys = false; this.last = this.at; this.at = null;
    const f = focused();
    if (f?.pane) run("pane.focus", { pane: f.pane });
    else if (f?.terminal) run("pane.focus", { terminal: f.terminal });
  }

  move(to, list, cx) {
    const i = Math.max(0, Math.min(list.length - 1, to));
    this.at = list[i]?.path ?? null;
    this.scroll.scroll_to_item(i);
    cx.notify();
  }

  onKey(e, cx) {
    const { key, modifiers: m = {} } = e;
    if (m.platform || m.control || m.alt || this.trees.waiting) return;
    if (this.file) {
      if (key !== "escape") return;
      this.show(null); this.handle.focus();
      cx.stop_propagation(); cx.notify();
      return;
    }
    if (this.switcher.key(key, cx)) { cx.stop_propagation(); return; }
    const list = this.list(), i = list.findIndex(row => row.path === this.at), row = list[i];
    if (key === "escape") this.leave();
    else if (key === "down") this.move(i + 1, list, cx);
    else if (key === "up") this.move(i - 1, list, cx);
    else if (key === "home") this.move(0, list, cx);
    else if (key === "end") this.move(list.length - 1, list, cx);
    else if (key === "right" && row?.dir) { if (row.open) this.move(i + 1, list, cx); else this.pick(row, cx); }
    else if (key === "left" && row) {
      if (row.dir && row.open) this.toggle(row.path, cx);
      else if (row.depth) this.move(list.findIndex(other => row.path.startsWith(other.path + "/") && other.depth === row.depth - 1), list, cx);
    } else if ((key === "enter" || key === "space") && row) this.pick(row, cx, true);
    else return;
    cx.stop_propagation(); cx.notify();
  }

  // A name that is no text, on another machine, is no path: there is nothing to open.
  pick({ path, dir, unreadable }, cx, keys) {
    if (unreadable) return;
    if (dir) this.toggle(path, cx); else this.show(path, cx, keys);
  }

  toggle(path, cx) {
    if (this.folders.has(path)) {
      for (const folder of [...this.folders]) if (folder === path || folder.startsWith(path + "/")) {
        this.folders.delete(folder);
        this.entries.delete(folder);
      }
    } else {
      this.folders.add(path);
      if (!this.entries.has(path) && !this.pending.has(path)) {
        const context = this.context;
        this.pending.add(path);
        cx.spawn(async cx => {
          try { await this.loadFolder(path, context); }
          catch (e) { if (this.current(context)) this.error = String(e); }
          finally { if (this.context === context) this.pending.delete(path); cx.notify(); }
        });
      }
    }
    cx.notify();
  }

  // `keys`: the keyboard goes into the file too.
  show(path, cx, keys) {
    this.code?.release(); this.code = null; this.file = path; this.fileError = null;
    if (!path || !cx) return;
    const context = this.context, root = this.root, on = this.on;
    cx.spawn(async cx => {
      try {
        const text = await readTextFile(under(root, path), { on });
        if (this.file !== path || !this.current(context)) return;
        if (text === null) { this.fileError = "This file is no longer available"; return; }
        if (text.includes("\0")) { this.fileError = "Binary file · no text preview"; return; }
        const t = theme(), ext = path.includes(".") ? path.split(".").pop() : "txt";
        this.code = EditorState.new({ language: LANG[ext] ?? ext, readonly: true,
          value: text.length > 400000 ? text.slice(0, 400000) + "\n… (file truncated)" : text,
          syntax: { keyword: t.ansi5, string: t.ansi2, comment: t.dim, function: t.ansi4, type: t.ansi3, number: t.ansi1, constant: t.ansi6 } });
        if (keys) this.code.focus();
      } catch { if (this.file === path && this.current(context)) this.fileError = "Cannot preview this file (binary, too large, or unreadable)"; }
      finally { cx.notify(); }
    });
  }

  // The rows on show, folders open or not, in order.
  list(prefix = "", depth = 0, out = []) {
    if (out.length >= TOTAL || depth > 40) return out;
    for (const { name, dir, unreadable } of this.entries.get(prefix) ?? []) {
      if (out.length >= TOTAL) break;
      const path = prefix ? `${prefix}/${name}` : name, open = this.folders.has(path);
      out.push({ path, name, dir, open, depth, unreadable });
      if (dir && open) this.list(path, depth + 1, out);
    }
    return out;
  }

  rows(t) {
    return this.list().map((row) => {
      const { path, name, dir, open, depth } = row;
      const mark = this.marks[under(this.root, path)];
      return h_flex().id(`file-${path}`).h(28).flex_none().pl(8 + depth * 18).pr(8).gap(7).items_center().rounded(7).cursor_pointer().when(path === this.at, el => el.bg(t.selected)).hover(s => s.bg(t.hover))
        .on_click((_e, cx) => { if (this.keys) this.at = path; this.pick(row, cx); })
        .child(dir ? svg(`mods/files/chevron-${open ? "down" : "right"}.svg`).size(12).flex_none().text_color(t.dim) : div().w(12).flex_none())
        .child(svg(`mods/files/${dir ? "folder" : "file"}.svg`).size(14).flex_none().text_color(t.muted))
        .child(div().flex_1().min_w(0).truncate().child(name))
        .when(Boolean(mark), el => el.child(div().text_size("small").text_color(mark === "A" ? t.ansi2 : mark === "D" || mark === "U" ? t.ansi1 : t.blocked).child(mark)));
    });
  }

  render(cx) {
    this.unfold();
    if (this.key() !== this.context?.key) this.refresh(cx);
    else this.refreshIfDue(cx);
    this.checkKeys();
    const t = theme();
    const font = this.code ? settings() : null;
    const bare = props()?.bare === true, held = Boolean(this.trees.waiting), file = held ? null : this.file, several = !file && this.trees.trees.length > 0, news = this.switcher.news;
    return v_flex().id("files").size_full().min_h(0).overflow_hidden().text_color(t.foreground).text_size("normal")
      // Only while the keyboard is here: a click in the list browses, and the terminal keeps the keys.
      .when(this.keys, el => el.track_focus(this.handle)).on_key_down((e, cx) => this.onKey(e, cx))
      .when(!bare, el => el.rounded(10).bg(t.background).border_1().border_color(t.border))
      .on_size_change(({ width }, cx) => { const now = Math.round(width / (settings()?.zoom || 1)); if (now !== this.width) { this.width = now; cx.notify(); } })
      .child(h_flex().h(bare ? 32 : 42).flex_none().px(14).gap(8).items_center()
        .when(bare, el => el.text_size("normal"))
        .when(!bare, el => el.border_b(1).border_color(t.border))
        .when(Boolean(file), el => el.child(div().id("files-back").w(20).cursor_pointer().text_color(t.muted).on_click((_e, cx) => { this.show(null); if (this.keys) this.handle.focus(); cx.notify(); }).child("←")))
        .child((bare ? div().font_medium() : div().font_semibold()).child("Files"))
        .child(div().flex_1().min_w(0).truncate().text_right().text_size("small").text_color(t.dim).child(held ? "" : file ?? this.root?.split(/[\\/]/).pop() ?? "")))
      .when(several, el => el.child(this.switcher.row(t, this.width)))
      .when(Boolean(news), el => el.child(div().px(14).py(6).text_size("small").text_color(t.muted).child(news)))
      .when(!file, el => el.child(v_flex().id("files-tree").flex_1().min_h(0).overflow_y_scrollbar().track_scroll(this.scroll).p(6).children(held ? [] : this.rows(t))
        .when(held || Boolean(this.error) || !this.entries.get("")?.length, el => el.child(div().p(8).text_size("small").text_color(t.dim).child((!held && this.error) || (held || this.loading ? "Loading files…" : this.root ? "No files" : "No folder"))))
        .when(this.limited && !held, el => el.child(div().p(8).text_size("small").text_color(t.dim).child("File list limited to 500 entries per folder and 5,000 total")))))
      .when(Boolean(file), el => el.child(this.code
        ? Editor.new(this.code).font_family(font.font_family).text_size(font.font_size).flex_1().min_h(0)
        : div().p(12).text_color(t.dim).child(this.fileError || "Loading file…")))
      .when(several && this.switcher.open, el => el.child(this.switcher.list(t, (bare ? 32 : 42) + 34, this.width)));
  }
}
