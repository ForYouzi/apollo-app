// Reviews what changed in the repository in front: every file in one scroll, with comments
// that go to the agent working there. diff.js reads and marks the diff, review.js keeps the
// comments and viewed files, repo.js talks to git, paint.js picks the colors, menu.js is the
// right-click menu and editors.js opens files.
import { View, div, list, svg } from "gpui-kit";
import { v_flex, h_flex, Input, InputState, ListScrollHandle, Scrollbar, ScrollHandle, SelectableText, Textarea, TextareaState } from "gpui-base";
import { agents, focused, highlightCode, nextCommand, pasteText, layout, props, run, settings, setShared, shared, spaces, theme, window as appWindow } from "apollo";
import { buildRows, changeOf, codeSides, colorFull, colorLines, findIn, follow, language, markWords, mergeRuns, overlay, patchOf, rangesOf } from "./diff.js";
import { FOLDERS, installed, openDefault, openIn, reveal } from "./editors.js";
import { menuInit, menuRender, openMenu, pickMenu } from "./menu.js";
import { agentsFor, isEmpty, isViewed, lineId, message, newComment, placeComments, prune, question, readReview, reviewKey, tick, wasViewed, whereNow } from "./review.js";
import { contrast, over, paint } from "./paint.js";
import { Repo } from "./repo.js";
import { Switcher } from "./switcher.js";
import { folders, location, same, Worktrees } from "./worktrees.js";

const BIG = 1500; // Changed lines a file may have before it starts folded.
const CUT = 10000; // Characters shown of one line.
const WRAP = "changes.wrap", SPLIT = "changes.split", KNOWN = "changes.known"; // Known: someone here has commented before.
const TWO = 900; // Old and new beside each other need this width.
const LABELED = 300, VIEWED = 40, MORE = 33, RESOLVE = [22, 73]; // The part of a file's row, at its right end, that marks it viewed.
const count = (n, one, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const WIDE = /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe6f\uff01-\uff60\uffe0-\uffe6]|\p{Emoji_Presentation}/gu;
// A line's text on screen: a very long one is cut.
const shown = (text) => text.length > CUT ? `${text.slice(0, CUT)}… (line cut)` : text;
const clock = (at) => new Date(at).toTimeString().slice(0, 5);
const nameOf = (agent) => agent.names.short;

// The page of the layout that takes the terminals' place: { stack, tab, on }, or null when this is a panel or a tab.
function findPage(node) {
  const children = node?.children ?? [], page = children.find((c) => c.content?.mod === "changes"), tab = children.find((c) => c.content?.tab);
  if (node?.type === "stack" && page && tab) return { stack: node.id, tab: tab.id, on: node.active === page.id };
  for (const child of children) { const found = findPage(child); if (found) return found; }
  return null;
}

export default class Changes extends View {
  init(_props, cx) {
    const p = props() ?? {};
    if (p.menu) { this.menu = true; menuInit(this, cx); return; }
    this.wide = p.wide === true;
    // The page stays with the repository it was opened on, whatever an agent shows meanwhile.
    this.page = this.wide && !p.root;
    if (this.page) this.pinned();
    // A view of one repository, opened for it, shows that.
    this.trees = p.root ? null : new Worktrees(this.page ? () => this.pin : location, (cx) => cx.notify());
    this.switcher = this.trees && new Switcher(this.trees, (cx) => { this.leaveWords(); this.repo.refresh(cx, true); }, () => this.handle.focus());
    this.repo = new Repo(p.root ? () => ({ cwd: p.root, on: p.on ?? null }) : () => this.trees.place(this.page), (cx) => {
      this.stale = true;
      this.tidy();
      this.color(cx);
      if (this.query) this.search(false);
      cx.notify();
    }, {
      seen: (on, root) => readReview(shared(reviewKey(on, root))).seen,
      about: (on, root) => [...readReview(shared(reviewKey(on, root))).comments, ...this.drafts.get(reviewKey(on, root)) ?? []],
      idle: () => this.away, trees: this.trees,
    });
    this.query = ""; this.hits = []; this.hit = -1; this.editors = new Map();
    this.box = InputState.new({ placeholder: "Find in the changes" });
    this.box.on("change", (_e, cx) => {
      if (this.query === this.box.value()) return; // Enter says so too, and must not start over.
      this.query = this.box.value(); this.search(true, cx); cx.notify();
    });
    this.box.on("submit", (e, cx) => this.next(e.shift ? -1 : 1, cx));
    this.messages = new Map();
    this.rows = []; this.index = new Map(); this.folds = new Map(); this.drafts = new Map(); this.edits = new Map();
    this.review = readReview(null); this.at = null; this.target = null; this.note = null; this.width = 0; this.message = "";
    this.handle = cx.focus_handle();
    this.scroll = ListScrollHandle.new({ item_height: 20 });
    this.sideways = ScrollHandle.new(); this.codeWidth = 0;
    this.widths = { widest: 0, before: 0, through: 0 }; // See `measured`.
    this.words = TextareaState.new({ placeholder: "What should change?", rows: 3 });
    this.words.on("submit", (e, cx) => { if (!e.shift) this.keep(cx); }); // Shift+Enter started a new line.
    this.input = InputState.new({ placeholder: "Commit message" });
    this.input.on("change", (_e, cx) => {
      const had = Boolean(this.message.trim());
      this.message = this.input.value();
      if (had !== Boolean(this.message.trim())) cx.notify();
    });
    this.input.on("submit", (_e, cx) => this.commit(cx));
    for (const box of [this.words, this.input, this.box]) {
      box.on("focus", (_e, cx) => { this.typing = box; cx.notify(); });
      box.on("blur", (_e, cx) => { if (this.typing === box) this.typing = null; cx.notify(); });
    }
    this.repo.start(cx);
    // Also while it is hidden: who is the current agent, for the next time that it is there.
    cx.timer.every(500, (cx) => this.appear(cx));
    cx.spawn(async (cx) => {
      for (;;) {
        const command = await nextCommand();
        if (command === "open") this.open(cx);
        else if (this.held && ["find", "menu", "next", "previous"].includes(command)) continue;
        else if (command === "find") this.openFind(cx);
        else if (command.startsWith("pick-")) { try { pickMenu(command.slice(5), cx); } catch (e) { this.note = String(e.message ?? e); } cx.notify(); }
        else if (command === "focus") this.handle.focus();
        // The right-click menu, for the row the keys are on.
        else if (command === "menu") { const row = this.rows[this.cursor]; if (row?.file) cx.spawn((cx) => this.menuFor(row, this.picking !== row, cx)); }
        else if (command === "wrap") { this.toggleWrap(); cx.notify(); }
        else if (command === "split") this.toggleSplit(cx);
        else if (command === "next" || command === "previous") this.go(this.find(command === "next" ? 1 : -1, (r) => r.type === "file"), cx, true);
      }
    });
    if (this.wide) cx.spawn(async (cx) => { await cx.sleep(50); if (!this.away) this.handle.focus(); });
  }

  // Which worktree this is about is not decided yet, or it is another one than on screen, which a commit still holds:
  // nothing of any is shown, and nothing is done to one.
  get held() { return Boolean(this.trees?.waiting) || Boolean(this.repo.busy && this.repo.context?.key !== this.repo.key()); }

  // Another page, or the terminals, have this one's place.
  get away() { return this.page && findPage(layout())?.on === false; }

  // The page is there again, by whatever way: with the current agent as it was left, else about the one that is now.
  appear(cx) {
    if (!this.page) return;
    const away = this.away, now = location(), { pin } = this;
    if (this.wasAway && !away && (now.since !== pin.since || now.cwd !== pin.cwd || now.on !== pin.on)) this.open(cx);
    this.wasAway = away;
  }

  // The repository in front, and the space it is in, for opening files beside it.
  pinned() { this.pin = location(); this.space = spaces().find((s) => s.active)?.id; }

  // The page was opened: on the repository in front now, from its start.
  open(cx) {
    if (this.page) this.pinned();
    this.leaveWords();
    this.asking = null; this.choosing = false;
    this.repo.open(cx);
    this.editors.clear();
    this.note = this.hint = null;
    this.handle.focus();
    cx.notify();
  }

  // Back to the terminal.
  leave() {
    const page = this.page && findPage(layout());
    this.leaveWords();
    this.asking = null; this.choosing = false;
    if (page) run("layout.select", { stack: page.stack, child: page.tab });
    else if (this.back) run("pane.focus", { terminal: this.back });
    else return false;
    return true;
  }

  // ---- What is on screen

  get key() { return this.repo.root ? reviewKey(this.repo.on, this.repo.root) : null; }
  get split() { return shared(SPLIT) === true && this.width >= TWO; }
  get wrap() { return shared(WRAP) !== false; }
  get unsent() { return this.review.comments.filter((c) => !c.given); }

  folded(file) { return this.folds.get(file.path) ?? (isViewed(this.review, file) || file.add + file.del > BIG); }

  // Another copy of this panel may have written since: always start from what is saved.
  save(change, key = this.key) {
    if (!key) return;
    const review = change(readReview(shared(key)));
    setShared(key, isEmpty(review) ? null : review);
    this.stale = true;
  }

  // Forgets, for good, marks and given comments of files that are no longer changed: a later
  // change to the same file starts fresh.
  tidy() {
    const { root, error, touched } = this.repo;
    if (!root || error) return;
    // A given comment is over once its file is committed just as it was; any other one only the person resolves.
    // One with words that were not saved yet stays too, or they could not be reached any more.
    const saved = readReview(shared(this.key)), left = prune(saved, touched, (c) => Boolean(c.spot) && this.repo.now.get(c.path)?.id === c.spot.id && !this.edits.has(c.id) && this.target?.saved?.id !== c.id);
    if (left !== saved) this.save(() => left);
  }

  // Follows the repository in front and what other copies saved; true when the rows must be rebuilt.
  sync(cx) {
    this.repo.follow(cx);
    const key = this.key, saved = key ? shared(key) : null, text = JSON.stringify(saved ?? null);
    if (key !== this.shownKey) {
      // Words that were not added or committed yet wait for you in the repository they are about.
      this.leaveWords();
      if (this.shownKey) this.messages.set(this.shownKey, this.message);
      const message = this.messages.get(key) ?? "";
      if (message !== this.message) { this.message = message; this.input.set_value(message); }
      this.shownKey = key;
      this.rows = []; this.index = new Map(); this.folds.clear(); this.at = null; this.note = this.hint = null; this.choosing = false; this.asking = null;
      this.scroll.scroll_to(0);
      this.stale = true;
    }
    if (text !== this.savedText) {
      this.savedText = text;
      this.review = readReview(saved);
      this.stale = true;
    }
    // The other copy of the panel may have turned wrapping off, which needs the longest line.
    if (this.wrap !== this.shownWrap || this.split !== this.shownSplit) { this.shownWrap = this.wrap; this.shownSplit = this.split; this.stale = true; }
    if (this.stale) this.build();
  }

  build() {
    this.stale = false;
    const { files, view, touched, listed } = this.repo, before = this.rows, top = this.scroll.top(), old = this.index;
    const placed = placeComments(files, [...this.review.comments, ...this.drafts.get(this.key) ?? []], this.repo.now), known = new Set(files.map((f) => f.path)), stood = new Set();
    // Comments whose file is back to normal still have to be read, given or deleted.
    const others = [...placed.keys()].filter((path) => !known.has(path)).map((path) => ({ path, hunks: [], add: 0, del: 0, hash: "", status: "", note: listed.has(path) ? "Not among the first 1,000 changed files" : this.repo.now.get(path)?.id === null ? "Git leaves this file out now, so it can't be compared" : view === "new" ? this.review.seen?.paths && !this.review.seen.paths.includes(path) ? "Not ticked yet, so there is no last look to compare with" : "Nothing new here since your last look" : view === "branch" ? "Not changed on this branch" : touched.branch.has(path) ? "Committed" : "No longer changed" }));
    this.rows = buildRows([...files, ...others], {
      split: this.split,
      folded: (file) => this.folded(file),
      opened: (file, from, to) => file.opened?.some(([a, b]) => from <= b && (to ?? Infinity) >= a) ?? false,
      after: (file, line, hidden) => {
        const all = placed.get(file.path)?.get(hidden ? "?" : lineId(line)) ?? [];
        // One on a hidden line stands by the fold it is in.
        const here = hidden ? all.filter((p) => !stood.has(p) && p.at >= hidden[0] && p.at <= hidden[1]) : all;
        here.forEach((p) => stood.add(p));
        return here.map(({ comment, changed, hidden, at }) => ({ key: `c:${comment.id}`, type: "comment", file, comment, changed, hidden, at, on: line && `${lineId(line)}:${file.path}` }));
      },
    });
    this.index = new Map(this.rows.map((row, i) => [row.key, i]));
    // Beside each other, the removed line is found by its own name too.
    this.rows.forEach((row, i) => { if (row.also) this.index.set(row.also, i); });
    let highest = 0;
    const texts = new Map();
    for (const { line, left } of this.rows) if (line) {
      highest = Math.max(highest, line.next ?? line.old, left?.old ?? 0);
      if (!this.wrap) for (const { text } of left ? [line, left] : [line]) { const seen = shown(text); texts.set(text, [0.6, 1, 1.2].map((wide) => this.drawn(seen, wide))); }
    }
    this.digits = Math.max(2, String(highest).length);
    // The longest, whether a wide character is as wide as a plain one here, a square, or two plain ones.
    this.longest = [...new Set([0, 1, 2].flatMap((k) => [...texts].sort((a, b) => b[1][k] - a[1][k]).slice(0, 8).map(([text]) => shown(text))))];
    if (!before.length) return;
    // The line you were reading stays where it is.
    if (top.index || top.offset) {
      const now = follow(before, top.index, this.rows), same = before[top.index]?.type === this.rows[now]?.type && before[top.index]?.line?.text === this.rows[now]?.line?.text;
      this.scroll.scroll_to(now, same ? top.offset : 0);
    }
    if (this.at !== null) {
      const was = old.get(this.at) ?? 0, row = this.rows[follow(before, was, this.rows)];
      this.at = (before[was]?.also === this.at && row?.also) || (row?.key ?? null); // The same side of it.
    }
  }

  // Marks changed words and colors code, file by file, starting with the one on screen.
  color(cx) {
    const turn = this.coloring = {};
    cx.spawn(async (cx) => {
      const { files } = this.repo, start = Math.max(0, files.indexOf(this.current()));
      for (const file of [...files.slice(start), ...files.slice(0, start)]) {
        if (this.coloring !== turn) return;
        if (this.folded(file)) continue;
        const name = language(file.path);
        if (!file.colored && file.hunks.length) {
          file.colored = true;
          markWords(file);
          cx.notify();
          colorLines(file, await highlightCode(name, codeSides(file)).catch(() => []));
        }
        if (file.full && !file.fullSyntax) {
          colorFull(file, (await highlightCode(name, [file.full.join("\n")]).catch(() => []))[0] ?? []);
          this.stale = true;
        }
        cx.notify();
        await cx.sleep(1);
      }
    });
  }

  // The file on screen: the first one whose code shows, when folded ones are above it.
  get reading() {
    let i = Math.min(this.scroll.top().index, this.rows.length - 1);
    while (this.rows[i]?.type === "file" && this.rows[i + 1]?.type === "file") i++;
    return this.rows[i]?.file;
  }

  current() { return this.rows[Math.min(this.scroll.top().index, this.rows.length - 1)]?.file; }

  // Whether the first row on screen is a file's own.
  get atHeader() { const top = this.scroll.top(); return this.rows[top.index]?.type === "file" && top.offset < 4; }

  // ---- What a person does

  toggleSplit(cx) { if (this.width < TWO) this.hint = "Side by side needs a wider window."; else { setShared(SPLIT, !this.split); this.stale = true; } cx.notify(); }

  toggleWrap() { setShared(WRAP, !this.wrap); this.stale = true; }

  // Puts the cursor on a row and shows it. A jump leaves some code above it.
  go(i, cx, jump = false) {
    const row = this.rows[i];
    if (!row) return;
    this.at = row.key;
    if (jump) this.scroll.scroll_to(row.type === "file" ? i : Math.max(0, i - 3));
    else this.scroll.scroll_to_item(i);
    cx.notify();
  }

  // The row keys act on: the one picked last, or the top one once you scrolled past it.
  get cursor() { return Math.max(this.index.get(this.at) ?? 0, Math.min(this.scroll.top().index, this.rows.length - 1)); }

  // The next row, forward or back, that `is` true for.
  find(step, is) {
    for (let i = this.cursor + step; i >= 0 && i < this.rows.length; i += step) if (is(this.rows[i], i)) return i;
    return -1;
  }

  startsChange(row, i) {
    const changed = (r) => r?.type === "line" && (r.split ? r.left !== r.right : r.line.kind !== " ");
    // Comments and notes sit between lines of one change.
    do i--; while (this.rows[i]?.type === "comment" || this.rows[i]?.type === "note");
    return changed(row) && !changed(this.rows[i]);
  }

  fold(file, cx) {
    this.folds.set(file.path, !this.folded(file));
    this.stale = true;
    this.color(cx);
    cx.notify();
  }

  view(file, cx) {
    if (!file?.hash || !this.repo.here) return;
    const viewed = isViewed(this.review, file);
    this.folds.delete(file.path);
    this.save((review) => tick(review, file, !viewed));
    if (!viewed) this.looked(file, cx);
    this.review = readReview(shared(this.key));
    this.build();
    // On to the next file nobody ticked yet.
    if (!viewed) {
      const { files } = this.repo, i = files.indexOf(file), next = [...files.slice(i + 1), ...files.slice(0, i)].find((f) => !isViewed(this.review, f)) ?? file;
      this.at = `f:${next.path}`;
      this.scroll.scroll_to(this.index.get(this.at) ?? 0);
    }
    this.color(cx);
    cx.notify();
  }

  // What was in a ticked file is no longer new.
  looked(file, cx) {
    const { key } = this, seen = () => readReview(shared(key)).seen;
    cx.spawn(async (cx) => {
      const next = await this.repo.look(file, seen, Date.now());
      if (!next) return;
      if (next.error) { this.note = next.error; cx.notify(); return; }
      // Its tick may have been taken away again meanwhile.
      this.save((review) => file.scope === "new" || isViewed(review, file) ? { ...review, seen: next } : review, key);
      this.repo.refresh(cx, true);
      cx.notify();
    });
  }

  // ---- Find

  openFind(cx) { this.finding = true; this.leaveWords(); this.typeIn(this.box); this.box.set_selected_range({ start: 0, end: this.box.value().length }); cx.notify(); }

  endFind(cx) { this.finding = false; this.query = ""; this.hits = []; this.hit = -1; this.box.set_value(""); this.typing = null; this.handle.focus(); cx.notify(); }

  // Looks everywhere again; `go`: and shows the first one from where you are.
  search(go, cx) {
    const { files } = this.repo, was = this.hits[this.hit], name = (h) => h && `${lineId(h.line)}:${h.file.path}:${h.at}`;
    this.hits = findIn(files, this.query);
    this.unread = files.filter((f) => !f.hunks.length && (f.note || f.binary)).length;
    if (!go) { this.hit = this.hits.findIndex((h) => name(h) === name(was)); return; }
    const from = this.rows[this.cursor], start = files.indexOf(from?.file), number = from?.line?.next ?? from?.line?.old ?? 0;
    const at = this.hits.findIndex((h) => { const f = files.indexOf(h.file); return f > start || (f === start && (h.line.next ?? h.line.old) >= number); });
    this.hit = this.hits.length ? Math.max(0, at) : -1;
    this.showHit(cx);
  }

  next(step, cx) {
    if (!this.hits.length) return;
    this.hit = (this.hit + step + this.hits.length) % this.hits.length;
    this.showHit(cx);
  }

  showHit(cx) {
    const hit = this.hits[this.hit];
    if (!hit) return;
    if (this.folded(hit.file)) { this.folds.set(hit.file.path, false); this.color(cx); }
    this.build();
    const key = `${lineId(hit.line)}:${hit.file.path}`, i = this.index.get(key) ?? -1;
    this.go(i, cx, true);
    if (!this.wrap) this.sideways.scroll_to_item(1); // `found`: the area's second child.
    if (i >= 0) this.at = key; // Beside each other, a row has two lines: this is the one found.
  }

  // ---- The right-click menu

  // The line on disk nearest to one of the diff's, for an editor.
  nearest(file, line) {
    if (!line || line.next !== undefined) return line?.next ?? file.hunks[0]?.lines.find((l) => l.next !== undefined && l.kind !== " ")?.next ?? 1;
    const lines = file.hunks.find((h) => h.lines.includes(line))?.lines ?? [], i = lines.indexOf(line);
    return lines.slice(i).find((l) => l.next !== undefined)?.next ?? lines.slice(0, i).findLast((l) => l.next !== undefined)?.next ?? 1;
  }

  tell(error, cx) { if (error) { this.note = error; cx.notify(); } }

  async menuFor(row, left, cx) {
    const { file, comment } = row, line = row.split ? (left ? row.left : row.right) ?? row.line : row.line, { root, on, view } = this.repo, platform = appWindow()?.platform;
    if (!root) return;
    this.at = row.key;
    const { hash } = file, own = this.key;
    // It acts on what was under the pointer, or not at all.
    const still = (act) => (cx) => {
      const now = this.rows[this.index.get(row.key)];
      if (this.held || this.key !== own || !now || now.file.hash !== hash || (line && now.line?.text !== row.line?.text)) { this.note = `${file.path} changed meanwhile. Right-click it again.`; cx.notify(); return; }
      return act(cx);
    };
    const picked = globalThis.window.selected_text(), here = { root, path: file.path, on, line: this.nearest(file, line) }, key = JSON.stringify([on, root]);
    if (!this.editors.has(key)) this.editors.set(key, await installed(platform, on).catch(() => []));
    const space = this.page ? this.space : undefined, editors = this.editors.get(key), [agent] = this.candidates(), there = file.status && file.status !== "D", mac = platform === "macos";
    const copy = (label, text) => ({ label, hint: picked && label === "Copy" ? (mac ? "⌘C" : "Ctrl+C") : undefined, act: (cx) => cx.write_to_clipboard(text) });
    const opens = there ? [...editors.map((e) => ({ label: `Open in ${e.name}`, act: async (cx) => this.tell(await openIn(e, { ...here, space }), cx) })), ...!on && !editors.some((e) => !e.term) ? [{ label: "Open with its app", act: async (cx) => this.tell(await openDefault(platform, here), cx) }] : []] : [];
    const show = there && !on ? [{ label: `Show in ${FOLDERS[platform] ?? "folder"}`, act: async (cx) => this.tell(await reveal(platform, here), cx) }] : [];
    const ask = (text) => agent ? [{ label: `Ask ${nameOf(agent)} about this`, act: still((cx) => this.ask(agent, text, cx)) }] : [];
    const groups = comment ? [
      [{ label: comment.given ? "Change and ask again" : "Edit", act: (cx) => this.write(row, cx) }, { label: comment.given ? "Resolve" : "Delete", act: (cx) => this.drop(comment, cx) }],
    ] : line ? [
      [{ label: "Comment", hint: "c", act: still((cx) => this.write(this.side(row, line), cx)) }, ...ask(question(file, line, picked || line.raw, agent && this.where(agent)))],
      opens,
      [picked ? copy("Copy", picked) : copy("Copy line", line.raw), copy("Copy path:line", `${file.path}:${line.next ?? line.old}`)],
      view !== "branch" && line.kind !== " " && !file.conflict && patchOf(file, line) ? [{ label: "Undo this change…", act: still((cx) => { this.asking = { file, line, lines: new Set(changeOf(file, line)), at: this.repo.at }; this.go(this.index.get(row.key), cx); }) }] : [],
    ] : [
      file.hash ? [{ label: isViewed(this.review, file) ? "Mark as not viewed" : "Mark as viewed", hint: "v", act: still((cx) => this.view(file, cx)) }] : [],
      [...opens, ...show],
      [copy("Copy path", file.path)],
      view !== "branch" && file.hash && !file.conflict && /^(100\d{3}|000000)$/.test(file.entry.om) && /^(100\d{3}|000000)$/.test(file.entry.nm) ? [{ label: "Undo changes in this file…", act: still((cx) => { this.asking = { file, at: this.repo.at }; cx.notify(); }) }] : [],
    ];
    const items = groups.filter((g) => g.length).flatMap((g, i) => i ? ["-", ...g] : g);
    if (items.length) openMenu(items);
    cx.notify();
  }

  // The row keys act on, by the line on it that was found or clicked.
  get picking() { const row = this.rows[this.cursor]; return row?.left && row.also === this.at ? this.side(row, row.left) : row; }

  // The row of one side of a line, to write on.
  side(row, line) { return line === row.line ? row : { ...row, line, key: `${lineId(line)}:${row.file.path}` }; }

  // Quotes code in the agent's message box; the question itself is the person's to write.
  ask(agent, text, cx) {
    if (agent.status === "blocked") { this.note = `${nameOf(agent)} is waiting for an answer. Answer it first.`; return; }
    run("agent.focus", { terminal: agent.address });
    cx.spawn(async (cx) => { const error = await this.paste(agent, text, cx); if (error) { this.note = `${nameOf(agent)} did not get it: ${error}`; cx.notify(); } });
  }

  // Resolved or deleted; it can be put back like a change.
  drop(comment, cx) {
    const { key } = this, drafts = this.drafts.get(key) ?? [];
    if (comment.draft) { this.undone = { comment, key }; this.drafts.set(key, drafts.filter((d) => d.id !== comment.id)); this.stale = true; cx.notify(); return; }
    this.undone = { comment, key: this.key }; this.save((review) => ({ ...review, comments: review.comments.filter((c) => c.id !== comment.id) })); cx.notify();
  }

  undo(cx) {
    const { file, line, at } = this.asking, { key } = this;
    this.asking = null; this.note = null;
    cx.spawn(async (cx) => {
      const { undone, error } = await this.repo.undo(file, line, cx, at);
      if (error) this.note = error; else this.undone = { change: undone, path: file.path, key, one: Boolean(line) };
      cx.notify();
    });
  }

  putBack(cx) {
    const { change, path, comment } = this.undone;
    if (comment?.draft) { this.undone = null; this.drafts.set(this.key, [...this.drafts.get(this.key) ?? [], comment]); this.stale = true; cx.notify(); return; }
    if (comment) { this.undone = null; this.save((review) => ({ ...review, comments: [...review.comments, comment] })); cx.notify(); return; }
    cx.spawn(async (cx) => {
      const error = await this.repo.redo(change, cx);
      this.undone = null;
      if (error) this.note = error; else this.hint = `${path.split("/").pop()} is as it was.`;
      cx.notify();
    });
  }

  opened(row, cx) {
    const { file, from, to } = row;
    cx.spawn(async (cx) => {
      if (!await this.repo.openGap(file, from, to)) this.note = `${file.path} can't be shown in full (too large or unreadable)`;
      this.stale = true;
      this.color(cx);
      cx.notify();
    });
  }

  act(row, cx) {
    if (!row) return;
    this.at = row.key; this.hint = null;
    if (row.type === "file") this.fold(row.file, cx);
    else if (row.type === "gap") this.opened(row, cx);
    else if (row.type === "line" || row.type === "comment") this.write(row, cx);
    cx.notify();
  }

  // Opens the box to write on a line, or to change a comment.
  write(row, cx) {
    // What was being written becomes a draft row first, so that the same line finds it again.
    this.leaveWords();
    if (this.stale) this.build();
    if (!this.index.has(row.key)) { this.note = "That line is not here any more."; cx.notify(); return; }
    this.at = row.key;
    this.scroll.scroll_to_item(this.index.get(row.key));
    const { key } = this, drafts = this.drafts.get(key) ?? [], saved = row.comment && !row.comment.draft ? row.comment : null;
    const draft = saved ? null : row.comment ?? drafts.find((d) => this.rows.some((r) => r.comment === d && r.on === row.key));
    if (draft) this.drafts.set(key, drafts.filter((d) => d !== draft));
    const id = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 7)}`;
    this.target = saved ? { key, saved } : { key, made: draft ?? newComment(row.file, row.line, "", id) };
    this.words.set_submit_on_enter(true);
    this.words.set_auto_grow(3, 6);
    const words = (saved ? this.edits.get(saved.id) ?? saved.body : draft?.body) ?? "";
    this.words.set_value(words);
    this.words.set_selected_range({ start: words.length, end: words.length });
    this.typeIn(this.words);
    this.note = this.hint = null;
    this.stale = true;
    cx.notify();
  }

  // Its focus event may come only after the first key, which must not run as a shortcut.
  typeIn(box) { this.typing = box; box.focus(); }

  closeWords() { this.target = null; this.stale = true; if (this.typing === this.words) this.typing = null; }

  // Words not added yet stay under their line as a draft; a comment being changed keeps its old ones too.
  leaveWords() {
    if (!this.target) return;
    const { key, saved, made } = this.target, words = this.words.value();
    if (saved) { if (words.trim() && words !== saved.body) this.edits.set(saved.id, words); else this.edits.delete(saved.id); }
    else if (words.trim()) this.drafts.set(key, [...this.drafts.get(key) ?? [], { ...made, body: words, draft: true }]);
    this.closeWords();
  }

  keep(cx) {
    const { target } = this, body = this.words.value().trim();
    if (!target) return;
    const { key, saved, made } = target;
    if (body) {
      setShared(KNOWN, true);
      this.save((review) => {
        if (!saved) { const { draft, ...comment } = made; return { ...review, comments: [...review.comments, { ...comment, body }] }; }
        // Its file may have been committed meanwhile, and the comment tidied away with it.
        const { given, ...rest } = review.comments.find((c) => c.id === saved.id) ?? saved, own = { ...rest, body };
        return { ...review, comments: review.comments.some((c) => c.id === saved.id) ? review.comments.map((c) => c.id === saved.id ? own : c) : [...review.comments, own] };
      }, key);
    }
    this.done(cx);
  }

  remove(cx) {
    const { key, saved } = this.target ?? {};
    if (saved) this.save((review) => ({ ...review, comments: review.comments.filter((c) => c.id !== saved.id) }), key);
    this.done(cx);
  }

  done(cx) {
    this.edits.delete(this.target?.saved?.id);
    this.closeWords();
    this.handle.focus();
    cx.notify();
  }

  candidates() {
    const { root, on } = this.repo, roots = this.trees?.trees.map((t) => t.path) ?? [];
    return root ? agentsFor(agents(), folders(), { on, root, roots: [root, ...roots.filter((path) => !same(path, root))] }) : [];
  }

  // The worktree on screen, for an agent that is somewhere else (`agent.at`), or null.
  where(agent) {
    const tree = this.trees?.trees.find((t) => same(t.path, this.repo.root));
    return tree && !(agent && same(agent.at, tree.path)) ? tree : null;
  }

  // Puts the comments in the agent's own message box, and shows it. The person presses Enter there.
  give(agent, cx) {
    const { unsent, key } = this, { at: snapshot } = this.repo, name = nameOf(agent), told = whereNow(this.repo.files, unsent, this.repo.now), text = message(told, this.where(agent));
    this.choosing = false;
    if (!unsent.length || this.giving) return;
    if (agent.status === "blocked") { this.note = `${name} is waiting for an answer. Answer it first.`; cx.notify(); return; }
    this.giving = true; this.note = this.hint = null;
    run("agent.focus", { terminal: agent.address });
    cx.spawn(async (cx) => {
      try {
        const error = await this.paste(agent, text, cx);
        if (error) throw new Error(error);
        const pasted = new Map(told.map((c) => [c.id, c])), time = Date.now(), given = (c) => { const { line, spot } = pasted.get(c.id); return { ...c, line, spot, given: { to: name, at: time } }; };
        // One that was reworded meanwhile was not given.
        this.save((review) => ({
          ...review, comments: review.comments.map((c) => pasted.get(c.id)?.body === c.body ? given(c) : c),
          // From what was on screen then, whatever the agent does is new.
          seen: { at: time, head: snapshot.head, given: true, tree: snapshot.tree },
        }), key);
        this.hint = `Now in ${name}'s message box. Press Enter there to send.`;
      } catch (e) { this.note = `${name} did not get the comments: ${e.message ?? e}`; }
      finally { this.giving = false; this.stale = true; cx.notify(); }
    });
    cx.notify();
  }

  // Puts text in an agent's message box. Its terminal connects only once its tab is shown, so a refusal
  // may just mean "not yet". Gives an error text, or null.
  async paste(agent, text, cx) {
    for (let i = 0; ; i++) {
      try { await pasteText(agent.address, text); return null; }
      catch (e) { if (i >= 30) return String(e.message ?? e); await cx.sleep(100); }
      if (agents().find((a) => a.address === agent.address)?.status === "blocked") return "it is waiting for an answer";
    }
  }

  // The main button: give, choose whom to give to, or copy.
  hand(cx) {
    const found = this.candidates();
    if (!this.unsent.length) return;
    if (found.length === 1) this.give(found[0], cx);
    else if (found.length) this.choosing = !this.choosing;
    else { cx.write_to_clipboard(message(whereNow(this.repo.files, this.unsent, this.repo.now), this.where(null))); this.note = `Copied ${count(this.unsent.length, "comment")}. No agent is working in this repository.`; }
    cx.notify();
  }

  // The files a commit takes: the ones ticked, or null for everything. All that are listed isn't
  // everything when there are more than the list holds.
  get picked() {
    const { files, view, limited } = this.repo, some = view === "uncommitted" ? files.filter((f) => isViewed(this.review, f)) : [];
    return some.length && (some.length < files.length || limited) ? some.map((f) => f.path) : null;
  }

  commit(cx) {
    // What the button said when it was drawn, of what was on screen then.
    const text = this.message.trim(), { key } = this, { paths, at } = this.offer ?? {};
    if (!text || this.repo.conflicts || !at) return;
    this.note = null;
    cx.spawn(async (cx) => {
      const made = await this.repo.commit(text, cx, paths, at), error = made ? made.error ?? null : "";
      if (made?.note) this.note = made.note;
      // Another repository may be in front by now, with a message of its own.
      if (error === null) {
        if (this.messages.get(key)?.trim() === text) this.messages.delete(key);
        // Words typed meanwhile are for the next one.
        if (this.shownKey === key && this.message.trim() === text) { this.message = ""; this.input.set_value(""); this.committing = false; }
      } else if (error && this.shownKey === key) this.note = error;
      cx.notify();
    });
    cx.notify();
  }

  onKey(e, cx) {
    const { key, modifiers: m = {} } = e, held = m.platform || m.control;
    if (!this.typing && !held && this.switcher?.key(key, cx)) { cx.stop_propagation(); return; }
    if (key === "escape") {
      if (this.typing === this.words || this.target) { this.leaveWords(); this.handle.focus(); }
      else if (this.typing === this.box || this.finding) this.endFind(cx);
      else if (this.typing) { this.typing = null; this.handle.focus(); }
      else if (this.choosing) this.choosing = false;
      else if (this.asking) this.asking = null;
      else if (!this.leave()) return;
      cx.stop_propagation(); cx.notify();
      return;
    }
    if (this.typing) {
      // Enter submitted the comment; it must not also type a line break into the box.
      if (key === "enter" && !m.shift && this.typing === this.words) cx.stop_propagation();
      return;
    }
    if (this.held) return;
    if (key === "f" && held) { this.openFind(cx); cx.stop_propagation(); return; }
    this.hint = null;
    const row = this.picking, done = () => { cx.stop_propagation(); cx.notify(); };
    if (key === "enter") { if (held) this.hand(cx); else this.act(row, cx); return done(); }
    if (key === "/" && !held) { this.openFind(cx); return done(); }
    if (held || m.alt || !row) return;
    if (key === "down") this.go(this.at === null ? this.cursor : Math.min(this.cursor + 1, this.rows.length - 1), cx);
    else if (key === "up") this.go(Math.max(this.cursor - 1, 0), cx);
    else if (key === "n" || key === "p") {
      const step = key === "n" ? 1 : -1;
      this.go(this.find(step, m.shift ? (r) => r.type === "file" : (r, i) => this.startsChange(r, i)), cx, true);
    } else if (key === "v") this.view(row.file, cx);
    else if (key === "c") { if (row.type === "line" || row.type === "comment") this.write(row, cx); }
    else if (key === "w") this.toggleWrap();
    else if (key === "s") this.toggleSplit(cx);
    else return;
    done();
  }

  // ---- Drawing

  runs(line, colors, t) {
    if (line.painted?.colors !== colors || line.painted.syntax !== line.syntax || line.painted.marks !== line.marks) {
      const on = colors[line.kind], runs = [], plain = { background: on.word, underline: on.mark };
      for (const [start, end, name, marked] of mergeRuns(line.syntax, line.marks)) {
        const names = marked ? on.wordNames : on.names, color = names[name] ?? names[name?.split(".")[0]];
        if (start < CUT && (color || marked)) runs.push([start, end, { ...color && { color }, ...marked && plain }]);
      }
      line.painted = { colors, syntax: line.syntax, marks: line.marks, runs };
    }
    if (!this.query) return line.painted.runs;
    const now = this.hits[this.hit], here = now?.line === line || (now && now.line.kind === " " && line.kind === " " && now.line.next === line.next && now.line.text === line.text), found = rangesOf(line.text, this.query).filter(([start]) => start < CUT);
    const runs = overlay(line.painted.runs, found.filter(([start]) => !here || start !== now.at), { background: t.selected, color: t.foreground });
    return here ? overlay(runs, found.filter(([start]) => start === now.at), { background: t.accent, color: t.accent_foreground }) : runs;
  }

  // One row. Rows are drawn while the list is laid out, so they can't have handlers: see `reviewArea`.
  row(i, d) {
    const row = this.rows[i];
    if (!row) return div();
    const { t, colors, size } = d, taken = this.asking?.lines, here = taken ? taken.has(row.line) || taken.has(row.left) : row.key === this.at || (row.also !== undefined && row.also === this.at);
    // With wrapping off only the code moves sideways; everything else stays in view.
    const still = (el) => this.wrap || !this.codeWidth ? el.w_full() : el.w(this.codeWidth).ml(this.sideways.offset().x);
    const mark = (el) => el.relative().when(here, (el) => el.child(div().absolute().top(0).left(0).w(3).h_full().bg(t.accent)));
    if (row.type === "file") return still(mark(this.fileRow(row.file, d)));
    if (row.type === "gap") {
      const n = row.to === null ? null : row.to - row.from + 1;
      return still(mark(h_flex().h(size + 12).pl(d.gutter + 14).items_center().text_color(t.muted).text_size("small").font_family(d.ui)
        .child(div().truncate().child(n === null ? "↕ Show the rest of the file" : `↕ Show ${count(n, "unchanged line")}`))));
    }
    if (row.type === "note") return still(mark(div().pl(d.gutter + 14).pr(12).py(4).text_color(t.muted).text_size("small").font_family(d.ui).child(row.text)));
    if (row.type === "comment") return still(mark(this.commentRow(row, d)));
    if (row.split) return still(mark(h_flex().w_full().items_stretch().child(this.half(row.left, row, true, i, d)).child(this.half(row.right, row, false, i + this.rows.length, d).border_l(1).border_color(t.border))));
    const { line } = row, added = line.kind === "+", removed = line.kind === "-", text = shown(line.text);
    const code = SelectableText.new(`t:${row.key}`, text || " ", this.runs(line, colors, t), i);
    const arrows = (el) => this.arrows(el, text, d);
    const tint = colors[line.kind].line, solid = tint ? over(tint, d.under) : d.under, beside = d.gutter + d.sign, x = this.sideways.offset().x;
    const signs = h_flex().w(beside).flex_none().self_stretch().items_stretch()
      .when(d.gutter > 0, (el) => el.child(arrows(div().w(d.gutter).flex_none().relative().overflow_hidden().text_color(colors[line.kind].number)
        .child(div().w_full().text_right().child(String(line.next ?? line.old))))))
      .child((d.gutter > 0 ? (el) => el : arrows)(div().w(d.sign).flex_none().relative().overflow_hidden().child(div().w_full().text_center().child(added ? "+" : removed ? "−" : " "))));
    const base = h_flex().w_full().items_start().bg(solid).border_l(2).border_color(solid).hover((s) => s.border_color(t.accent));
    if (this.wrap) return mark(base.child(signs).child(code.flex_1().min_w(0).pr(14)));
    // Unwrapped, the code slides under its number and sign, which stay at the left edge.
    return mark(base.pl(beside).child(code.flex_1().whitespace_nowrap())
      // Two wider, over the row's own edge, or the code would show through there.
      .child(div().absolute().top(0).left(x - 2).w(2).h_full().bg(solid)).child(signs.absolute().top(0).left(x).h_full().bg(solid))
      .when(this.codeWidth > 0 && beside + this.drawn(text) * size >= x + this.codeWidth, (el) =>
        el.child(div().absolute().top(0).left(x + this.codeWidth - 16).w(16).h_full().text_center().bg(solid).text_color(t.foreground).child("›"))));
  }

  // One arrow for every line the text could wrap to; the row's own height cuts off the rest.
  arrows(el, text, { t, size, line, gutter }) {
    return el.when(this.wrap && text.length > 4, (el) => el.child(div().absolute().top(line).left(0).w_full().when(gutter > 0, (el) => el.text_right()).when(gutter === 0, (el) => el.text_center().text_size(size - 3).line_height(line / (size - 3))).text_color(t.muted).child("↪\n".repeat(Math.min(400, Math.ceil(text.length / 4))))));
  }

  // About how wide a text is drawn, of the text size: a character 0.6, a wide one 1, a mark or a joiner nothing.
  drawn(text, wide = 1) {
    const many = (of) => text.match(of)?.length ?? 0; // A pair of surrogates is one character.
    return (text.length - many(/[\udc00-\udfff]/g) - many(/[\p{M}\p{Cf}]/gu)) * 0.6 + many(WIDE) * (wide - 0.6);
  }

  // Unseen copies say how wide text really is in the font in use: the longest lines, and the
  // one Find is in up to its result and through it.
  measured(zoom) {
    const hit = this.hits[this.hit], [from, to] = hit ? [Math.min(hit.at, CUT), Math.min(hit.at + this.query.length, CUT)] : [0, 0];
    const copy = (name, texts, then) => v_flex().id(`changes-${name}`).absolute().top(0).left(0).h(0).overflow_hidden().items_start().opacity(0).whitespace_nowrap()
      .children(texts.map((text) => div().flex_none().child(text || " "))).on_size_change(({ width }, cx) => { this.widths[name] = width / zoom; then?.(); cx.notify(); });
    const reveal = () => { if (this.hits[this.hit]) this.sideways.scroll_to_item(1); };
    return [copy("widest", this.longest), ...hit ? [copy("before", [hit.line.text.slice(0, from)], reveal), copy("through", [hit.line.text.slice(0, to)], reveal)] : []];
  }

  // How wide the longest line makes the code, 0 when it fits beside the up and down bar. Beside each
  // other, both sides move by the same amount, so that the lines that belong together stay together.
  across(d) {
    const over = this.widths.widest - ((this.split ? this.codeWidth / 2 : this.codeWidth) - d.gutter - d.sign - 14);
    return this.wrap || !this.codeWidth || over <= 0 ? 0 : this.codeWidth + over + 2;
  }

  // Where Find's result is, sideways: scrolling to this shows it between the signs and the edge.
  found(d) {
    const { before, through } = this.widths;
    return div().absolute().top(0).left(before).h(1).w(d.gutter + d.sign + (this.split ? this.codeWidth / 2 : 0) + through - before + 28);
  }

  // One side of a row, beside the other. Selecting stays on its side: the right one's order comes after.
  half(line, row, old, order, d) {
    const { t, colors } = d, base = h_flex().flex_1().w("50%").min_w(0).items_start();
    if (!line) return base.bg(t.raised);
    const text = shown(line.text), tint = colors[line.kind].line, solid = tint ? over(tint, d.under) : d.under;
    const x = this.sideways.offset().x, room = this.codeWidth / 2 - d.gutter - d.sign;
    const code = SelectableText.new(`${old ? "l" : "r"}:${row.key}`, text || " ", this.runs(line, colors, t), order);
    // As tall as its own text, so that it shows no arrows for the other side's lines.
    return base.bg(solid).child(h_flex().w_full().items_start()
      .child(this.arrows(div().w(d.gutter).flex_none().self_stretch().relative().overflow_hidden().text_color(colors[line.kind].number).child(div().w_full().text_right().child(String((old ? line.old : line.next) ?? ""))), text, d))
      .child(div().w(d.sign).flex_none().text_center().child(line.kind === "+" ? "+" : line.kind === "-" ? "−" : " "))
      .child(this.wrap ? code.flex_1().min_w(0).pr(14) : div().flex_1().min_w(0).relative().overflow_hidden().child(code.ml(-x).whitespace_nowrap())
        .when(this.drawn(text) * d.size >= x + room, (el) => el.child(div().absolute().top(0).right(0).w(16).h_full().text_center().bg(solid).text_color(t.foreground).child("›")))));
  }

  fileRow(file, { t, ui }) {
    const parts = file.path.split("/"), name = parts.pop(), viewed = isViewed(this.review, file), comments = this.review.comments.filter((c) => c.path === file.path).length;
    const color = file.status === "A" ? t.ansi2 : file.status === "D" || file.status === "U" ? t.ansi1 : t.ansi3;
    return h_flex().h(32).pl(8).pr(10).gap(6).items_center().bg(t.raised).border_t(1).border_b(1).border_color(t.border).font_family(ui).text_size("normal")
      .child(svg(`mods/files/chevron-${this.folded(file) ? "right" : "down"}.svg`).size(12).flex_none().text_color(t.muted))
      .child(div().min_w(12).flex_none().text_color(color).child(file.status))
      .child(h_flex().flex_1().min_w(0)
        .child(div().max_w("100%").flex_none().truncate().font_medium().child(name))
        .child(div().min_w(0).flex_shrink(1).pl(8).truncate().text_color(t.muted).child(parts.join("/"))))
      .when(comments > 0 && this.width > 420, (el) => el.child(div().flex_none().text_size("small").text_color(t.muted).child(count(comments, "comment"))))
      .when(wasViewed(this.review, file), (el) => el.child(div().flex_none().text_size("small").text_color(t.accent).child("Changed")))
      .when(this.width > 220, (el) => el
        .when(file.add > 0, (el) => el.child(div().flex_none().text_size("small").text_color(t.ansi2).child(`+${file.add}`)))
        .when(file.del > 0, (el) => el.child(div().flex_none().text_size("small").text_color(t.ansi1).child(`−${file.del}`))))
      .when(Boolean(file.hash) && this.width > LABELED, (el) => el.child(div().flex_none().text_size("small").text_color(t.muted).child("Viewed")))
      .when(Boolean(file.hash), (el) => el.child(this.check(viewed, t)))
      .when(Boolean(file.status), (el) => el.child(div().w(20).flex_none().text_center().text_color(t.muted).child("⋯")));
  }

  check(on, t) {
    return h_flex().size(16).flex_none().items_center().justify_center().rounded(4).border_1().border_color(on ? t.accent : t.muted).text_size("small").when(on, (el) => el.bg(t.accent).text_color(t.accent_foreground).child("✓"));
  }

  commentRow({ comment, changed, hidden, at }, { t, gutter, sign, ui }) {
    const { given } = comment;
    return div().pl(Math.min(gutter + sign, 60)).pr(16).py(5).child(
      v_flex().w_full().px(10).py(7).gap(3).rounded(8).bg(t.raised).border_1().border_color(given ? t.border : t.accent).font_family(ui).text_size("normal").line_height(1.4)
        .child(h_flex().w_full().gap(8).text_size("small").text_color(t.muted).child(div().flex_1().min_w(0).truncate().child([given ? `Put in ${given.to}'s message box, ${clock(given.at)}` : comment.draft ? "Draft, not added yet" : "Not given yet", ...given ? changed === null ? [] : [changed ? "Code changed since" : "No change here"] : changed ? ["Line changed since"] : [], ...hidden ? [`on line ${at}, folded away`] : []].join(" · "))).when(Boolean(given), (el) => el.child(div().flex_none().underline().child("Ask again"))).child(div().flex_none().underline().child(given ? "Resolve" : "Edit")))
        .child(div().w_full().child(comment.body)));
  }

  // The file whose code is at the top. A list of one, so it is drawn again on every scroll.
  bar(d) {
    const { t } = d, file = this.atHeader ? this.reading : this.current(), left = this.repo.files.filter((f) => !isViewed(this.review, f)).length;
    if (!file) return div();
    // While the file's own row is right below, its name and box are there already.
    const at = this.repo.files.indexOf(file), below = this.atHeader, parts = file.path.split("/"), name = parts.pop();
    return h_flex().w_full().h(28).pl(12).pr(16).gap(8).items_center().text_size("small")
      .child(div().flex_none().text_color(t.muted).child(at < 0 ? "–" : `${at + 1} of ${this.repo.files.length}`))
      .when(below, (el) => el.child(div().flex_1()).child(div().flex_none().text_color(t.muted).child(left ? `${left} left to view` : "All viewed")))
      .when(!below, (el) => el.child(h_flex().flex_1().min_w(0).child(div().max_w("100%").flex_none().truncate().child(name)).child(div().min_w(0).flex_shrink(1).pl(6).truncate().text_color(t.muted).child(parts.join("/")))))
      .when(!below, (el) => el.child(div().flex_none().text_color(t.muted).child(`${left} left${file.hash ? " · Viewed" : ""}`)))
      .when(!below && Boolean(file.hash), (el) => el.child(this.check(isViewed(this.review, file), t)));
  }

  button(id, label, t, act, { solid = false, on = false, off = false } = {}) {
    return div().id(id).h(28).px(10).flex().flex_none().items_center().rounded(7).text_size("small")
      .border_1().border_color(on ? t.accent : solid && !off ? t.solid : t.raised).when(on, (el) => el.font_medium())
      .bg(solid && !off ? t.solid : on ? t.selected : t.raised).text_color(off ? t.dim : solid ? t.solid_foreground : t.foreground)
      .when(!off, (el) => el.cursor_pointer().on_click((_e, cx) => act(cx))).child(label);
  }

  /** What the repository on screen is called. */
  get title() { return this.trees?.title ?? this.repo.root?.split(/[\\/]/).pop() ?? ""; }

  header(t, bare) {
    const { files, view, counts, base, rewritten } = this.held ? { files: [], view: "uncommitted", counts: {} } : this.repo, viewed = files.filter((f) => isViewed(this.review, f)).length, sum = (k) => files.reduce((n, f) => n + f[k], 0), at = this.review.seen?.at;
    const views = [["uncommitted", "Uncommitted", "Uncommitted"], ["new", at ? `New since ${clock(at)}` : "New", "New"], ["branch", "Whole branch", "Branch"]].filter(([id]) => counts[id] > 0 || id === view), many = views.length > 1;
    // The views and the way back come first; counts and switches show where they fit.
    const need = many ? views.length * 110 + 330 : 420, room = this.width >= need + 120;
    const small = (el) => el.h(26).px(9);
    return h_flex().h(bare ? 36 : 42).flex_none().pl(14).pr(8).gap(6).items_center().border_b(1).border_color(t.border)
      .when(!many, (el) => el.child(div().flex_none().pr(4).text_size("normal").font_medium().child("Changes")))
      .when(many, (el) => el.children(views.map(([id, label, brief]) => small(this.button(`view-${id}`, `${room ? label : brief} · ${counts[id]}`, t, (cx) => { this.repo.choose(id, cx); cx.notify(); }, { on: id === view })))))
      .when(view === "branch" && Boolean(base) && this.width >= need + 380, (el) => el.child(div().min_w(0).truncate().pl(4).text_size("small").text_color(t.muted).child(`since ${base?.name} ${base?.commit.slice(0, 7)}`)))
      .when(view === "new" && rewritten && this.width >= need + 380, (el) => el.child(div().min_w(0).truncate().pl(4).text_size("small").text_color(t.muted).child("Your last look was on other commits, so this can hold older work")))
      // So that nobody commits in the wrong one.
      .child(div().flex_1().min_w(0).truncate().pl(4).text_size("small").text_color(t.muted).child(this.held ? "" : this.title))
      .when(files.length > 0 && this.width > need + 180, (el) => el.child(div().flex_none().text_size("small").text_color(t.muted).child(`${viewed}/${files.length} viewed`)))
      .when(files.length > 0 && this.width > (many ? need + 80 : 290), (el) => el.child(div().flex_none().text_size("small").text_color(t.ansi2).child(`+${sum("add")}`)).child(div().flex_none().pr(4).text_size("small").text_color(t.ansi1).child(`−${sum("del")}`)))
      .when(files.length > 0 && this.width >= TWO, (el) => el.child(small(this.button("split", "Side by side", t, (cx) => this.toggleSplit(cx), { on: this.split }))))
      .when(files.length > 0 && (!many || this.width > need), (el) => el.child(small(this.button("wrap", "Wrap", t, () => this.toggleWrap(), { on: this.wrap }))))
      .when(files.length > 0 && this.width > 420, (el) => el.child(small(this.button("find", "Find", t, (cx) => this.finding ? this.endFind(cx) : this.openFind(cx), { on: this.finding }))))
      .when(this.page, (el) => el.child(small(this.button("back", room ? "Back to terminal  Esc" : "Back", t, () => this.leave()))));
  }

  findBar(t) {
    const n = this.hits.length, unread = this.unread ? ` · ${count(this.unread, "file")} can't be searched` : "";
    return h_flex().h(38).flex_none().px(10).gap(8).items_center().border_b(1).border_color(t.border)
      .child(this.field("find-box", this.box, Input.new(this.box).h_full().text_size("normal").text_color(t.foreground), t).h(28).max_w(420))
      .child(div().flex_none().text_size("small").text_color(t.muted).child(this.query ? `${n ? `${this.hit + 1} of ${n}` : "Nothing found"}${unread}` : "Enter: next · Shift+Enter: previous"))
      .when(n > 1, (el) => el.child(this.button("find-previous", "Previous", t, (cx) => this.next(-1, cx))).child(this.button("find-next", "Next", t, (cx) => this.next(1, cx))))
      .child(div().flex_1())
      .child(this.button("find-close", "Close", t, (cx) => this.endFind(cx)));
  }

  // What an undo takes back, in words: every line of it is marked in the diff too.
  span(lines, name) {
    const all = [...lines], added = all.filter((l) => l.kind === "+").length, removed = all.length - added, at = all.map((l) => l.next ?? l.old), from = Math.min(...at), to = Math.max(...at);
    return `the marked change at ${from === to ? `line ${from}` : `lines ${from}–${to}`} of ${name} (${[added && `${added} added`, removed && `${removed} removed`].filter(Boolean).join(", ")})`;
  }

  field(id, box, input, t) {
    return div().id(id).flex_1().min_w(0).px(10).flex().items_center().rounded(8).border_1().border_color(this.typing === box ? t.accent : t.border).cursor_text().on_mouse_down("left", (_e, cx) => cx.stop_propagation()).child(input);
  }

  // The files at a glance, where there is room.
  fileList(t) {
    const now = this.reading, said = new Map();
    for (const c of this.review.comments) said.set(c.path, (said.get(c.path) ?? 0) + 1);
    return v_flex().id("changes-files").w(240).h_full().flex_none().p(6).border_r(1).border_color(t.border).overflow_y_scrollbar().children(this.repo.files.map((f) => {
      const parts = f.path.split("/"), name = parts.pop(), viewed = isViewed(this.review, f);
      return h_flex().id(`goto-${f.path}`).h(28).flex_none().px(8).gap(6).items_center().rounded(7).cursor_pointer().text_size("normal").text_color(viewed ? t.muted : t.foreground).when(f === now, (el) => el.bg(t.selected)).hover((s) => s.bg(t.hover))
        .on_click((_e, cx) => { const i = this.index.get(`f:${f.path}`); if (i !== undefined) this.go(i, cx, true); })
        .on_mouse_down("right", (_e, cx) => { cx.stop_propagation(); cx.spawn((cx) => this.menuFor({ type: "file", key: `f:${f.path}`, file: f }, false, cx)); })
        .child(div().w(12).flex_none().text_size("small").text_color(f.status === "A" ? t.ansi2 : f.status === "M" ? t.ansi3 : t.ansi1).child(f.status))
        .child(h_flex().flex_1().min_w(0).child(div().max_w("100%").flex_none().truncate().child(name)).child(div().min_w(0).flex_shrink(1).pl(6).truncate().text_size("small").text_color(t.muted).child(parts.join("/"))))
        .when(said.has(f.path), (el) => el.child(div().flex_none().text_size("small").text_color(t.muted).child(count(said.get(f.path), "comment"))))
        .when(wasViewed(this.review, f), (el) => el.child(div().size(6).flex_none().rounded(3).bg(t.accent)))
        .when(viewed, (el) => el.child(div().flex_none().text_size("small").child("✓")));
    }));
  }

  footer(t) {
    const { target, unsent, repo, asking, undone } = this, field = (id, box, input) => this.field(id, box, input, t);
    const foot = v_flex().flex_none().p(10).gap(8).border_t(1).border_color(t.border);
    if (asking) {
      const name = asking.file.path.split("/").pop(), at = asking.line ? this.span(asking.lines, name) : asking.file.status === "A" ? `${name}, a new file: this removes it` : `every change in ${name}`;
      return foot.child(div().w_full().text_size("normal").child(`Undo ${at}? You can put it back.`)).child(h_flex().gap(8)
        .child(this.button("undo", "Undo", t, (cx) => this.undo(cx), { solid: true })).child(this.button("undo-no", "Cancel", t, (cx) => { this.asking = null; cx.notify(); })));
    }
    if (target) {
      const { saved, made } = target, { line, path } = saved ?? made;
      return foot
        .child(h_flex().gap(8).text_size("small").text_color(t.muted).child(div().flex_1().min_w(0).truncate().child(`Comment on line ${line} of ${path.split("/").pop()}`)).when(this.width > 340, (el) => el.child(div().flex_none().child("Enter adds it · Shift+Enter: new line"))))
        .child(field("comment-words", this.words, Textarea.new(this.words).w_full().text_size("normal").text_color(t.foreground)).py(6))
        .child(h_flex().gap(8).items_center()
          .child(this.button("comment-add", saved?.given ? "Ask again" : saved ? "Save" : "Add comment", t, (cx) => this.keep(cx), { solid: true }))
          .child(this.button("comment-close", "Close", t, (cx) => { this.leaveWords(); this.handle.focus(); cx.notify(); }))
          .child(div().flex_1())
          .when(Boolean(saved || made.body), (el) => el.child(this.button("comment-delete", saved?.given ? "Resolve" : "Delete", t, (cx) => this.remove(cx)))));
    }
    const found = unsent.length ? this.candidates() : [];
    const ready = Boolean(this.message.trim() && repo.root && !repo.busy && !repo.loading && !repo.conflicts), commits = repo.view === "uncommitted" && repo.files.length > 0, some = this.picked;
    // The branch, where there are several and it has room.
    const tree = this.width >= 520 && this.where(null), to = tree?.branch ? ` to ${tree.branch.length > 24 ? `${tree.branch.slice(0, 23)}…` : tree.branch}` : "";
    this.offer = commits ? { paths: some, at: repo.at } : null;
    const back = undone?.key === this.key;
    // Committing is under Uncommitted; the other views say so.
    const elsewhere = repo.view !== "uncommitted" && repo.counts.uncommitted > 0;
    if (!unsent.length && !commits && !back && !elsewhere && !repo.conflicts && (this.review.comments.length > 0 || shared(KNOWN) === true || !this.rows.length)) return div();
    return foot
      .when(back, (el) => el.child(h_flex().gap(8).items_center().child(div().flex_1().min_w(0).truncate().text_size("normal").child(undone?.comment ? `Comment removed: ${undone.comment.body.split("\n")[0]}` : `Undone: ${undone?.one ? "one change in " : ""}${undone?.path}`))
        .child(this.button("put-back", "Put back", t, (cx) => this.putBack(cx))).child(this.button("undone-ok", "Done", t, (cx) => { this.undone = null; cx.notify(); }))))
      .when(unsent.length > 0, (el) => el
        .when(this.choosing, (el) => el.children(found.map((a) => h_flex().id(`give-${a.address}`).h(28).px(8).gap(8).items_center().rounded(7).cursor_pointer().hover((s) => s.bg(t.hover)).on_click((_e, cx) => this.give(a, cx))
          .child(div().flex_none().child(nameOf(a))).child(div().flex_1().min_w(0).truncate().text_size("small").text_color(t.muted).child(a.space_name)))))
        .child(h_flex().gap(8).items_center()
          .child(this.button("give", this.giving ? "Giving…" : !found.length ? `Copy ${count(unsent.length, "comment")}` : `Give ${this.width > 300 ? count(unsent.length, "comment") : unsent.length} to ${found.length === 1 ? nameOf(found[0]) : "…"}`, t, (cx) => this.hand(cx), { solid: true, off: this.giving }).min_w(0).flex_shrink(1))
          .child(div().flex_1())
          .when(commits && !this.committing && !this.message.trim(), (el) => el.child(this.button("commit-open", "Commit…", t, (cx) => { this.committing = true; this.typeIn(this.input); cx.notify(); })))))
      .when(elsewhere && !unsent.length && !back, (el) => el.child(h_flex().child(div().flex_1()).child(this.button("to-commit", `Commit ${count(repo.counts.uncommitted, "uncommitted file")}…`, t, (cx) => { repo.choose("uncommitted", cx); this.committing = true; cx.notify(); }))))
      .when(commits && (!unsent.length || this.committing || Boolean(this.message.trim())), (el) => el.child(h_flex().gap(8)
        .child(field("commit-message", this.input, Input.new(this.input).h_full().text_size("small").text_color(t.foreground)).h(32))
        .child(this.button("commit", repo.busy ? "Working…" : some ? `Commit ${some.length} viewed${to}` : `Commit all${repo.limited ? ` ${repo.counts.uncommitted}` : ""}${to}`, t, (cx) => this.commit(cx), { solid: true, off: !ready }).h(32))))
      .when(this.rows.length > 0 && !this.review.comments.length && shared(KNOWN) !== true, (el) => el.child(div().truncate().text_size("small").text_color(t.muted).child("Click a line to comment on it. Right-click for more.")))
      .when(repo.conflicts, (el) => el.child(div().text_size("small").text_color(t.muted).child("Resolve the conflicts before committing.")));
  }

  // Rows can't have handlers. The list says which row was clicked; the release that follows says
  // where, and whether it ended a drag that selected text.
  reviewArea(d) {
    const { t } = d, zoom = settings().zoom || 1, n = this.rows.length;
    const rows = list("changes-diff", n, (i) => this.rows[i]?.key ?? String(i), (i) => this.row(i, d)).track_scroll(this.scroll).on_item_click((key) => { this.clicked = key; }).on_item_secondary_click((key) => { this.menued = key; }).size_full();
    // Its bar has a place of its own under the code, there only while a line is wider than the view.
    const across = this.across(d), below = across ? 14 : 0;
    return v_flex().id("changes-review").flex_1().min_h(0).min_w(0)
      .on_size_change(({ width }, cx) => { const now = Math.round(width / zoom); if (now !== this.codeWidth) { this.codeWidth = now; cx.notify(); } })
      .on_mouse_down("left", (e) => { this.press = e.position; this.clicked = null; this.handle.focus(); })
      .on_mouse_down("right", (e, cx) => {
        const row = this.rows[this.index.get(this.menued)], left = e.local_position && e.bounds ? e.local_position.x < e.bounds.width / 2 : false;
        this.menued = null;
        if (row) { cx.stop_propagation(); cx.spawn((cx) => this.menuFor(row, left, cx)); }
      })
      .on_mouse_up("left", (e, cx) => {
        const key = this.clicked, from = this.press;
        this.clicked = this.press = null;
        if (!key || !from || Math.hypot(e.position.x - from.x, e.position.y - from.y) > 4) return;
        const right = (e.bounds.width - e.local_position.x) / zoom;
        if (key === "bar") {
          const file = this.current();
          if (right < VIEWED && !this.atHeader) this.view(file, cx); else if (file) this.go(this.index.get(`f:${file.path}`), cx, true);
          return;
        }
        const row = this.rows[this.index.get(key)];
        if (row?.type === "file" && row.file.status && right < MORE) cx.spawn((cx) => this.menuFor(row, false, cx));
        else if (row?.type === "file" && row.file.hash && right < (this.width > LABELED ? MORE + 70 : MORE + 24)) this.view(row.file, cx);
        else if (row?.comment?.given && right > RESOLVE[0] && right < RESOLVE[1]) this.drop(row.comment, cx);
        else this.act(row?.split && row.left && e.local_position.x < e.bounds.width / 2 ? this.side(row, row.left) : row, cx);
      })
      .child(div().h(28).flex_none().border_t(1).border_b(1).border_color(t.border).child(list("changes-bar", 1, () => "bar", () => this.bar(d)).on_item_click((key) => { this.clicked = key; }).size_full()))
      .child(div().flex_1().min_h(0).relative().bg(d.under).font_family(d.font).text_size(d.size).line_height(d.line / d.size)
        .children(this.wrap ? [] : this.measured(zoom))
        .child(this.wrap ? rows : div().id("changes-diff-x").size_full().overflow_x_scrollbar().mode("always").track_scroll(this.sideways).child(div().h_full().w_full().min_w(across).pb(below).child(rows)).child(this.found(d)))
        .child(Scrollbar.vertical("changes-diff").mode("always").absolute().inset_0().bottom(below)));
  }

  render(cx) {
    if (this.menu) return menuRender(this);
    this.back = focused()?.terminal ?? this.back;
    this.appear(cx);
    this.sync(cx);
    const { held } = this, t = theme(), { error, waiting, loading, root, limited } = held ? { loading: true } : this.repo, rows = held ? 0 : this.rows.length, bare = props()?.bare === true;
    const size = settings().font_size, under = contrast(t.foreground, t.background) >= 4.5 ? t.background : t.surface;
    if (this.painted?.under !== under || this.painted.theme !== JSON.stringify(t)) this.painted = { under, theme: JSON.stringify(t), colors: paint(t, under) };
    const several = this.trees?.trees.length > 0, news = this.switcher?.news;
    const numbers = this.width === 0 || this.width >= 240;
    const d = { t, size, under, colors: this.painted.colors, line: Math.round(size * 1.43), gutter: numbers ? Math.ceil((this.digits ?? 2) * size * 0.62) + 8 : 0, sign: Math.ceil(size * 1.3), font: settings().font_family ?? "JetBrains Mono", ui: settings().ui_font_family ?? "Geist" };
    return v_flex().id("changes").size_full().min_h(0).overflow_hidden().text_color(t.foreground).text_size("normal")
      .bg(under).when(!bare && !this.wide, (el) => el.rounded(10).border_1().border_color(t.border))
      .track_focus(this.handle)
      .on_size_change(({ width }, cx) => { const now = Math.round(width / (settings().zoom || 1)); if (now !== this.width) { this.width = now; cx.notify(); } })
      .on_key_down((e, cx) => this.onKey(e, cx))
      .child(this.header(t, bare))
      .when(several, (el) => el.child(this.switcher.row(t, this.width)))
      .when(Boolean(news), (el) => el.child(div().px(14).py(6).text_size("small").text_color(t.muted).child(news)))
      .when(Boolean(this.finding) && !held, (el) => el.child(this.findBar(t)))
      .when(limited, (el) => el.child(div().px(14).py(4).text_size("small").text_color(t.muted).child("Showing the first 1,000 changed files")))
      .child(rows
        ? h_flex().flex_1().min_h(0).items_stretch().when(this.width >= 720, (el) => el.child(this.fileList(t))).child(this.reviewArea(d))
        : v_flex().flex_1().p(14).gap(4).text_color(t.muted).child(error || waiting || (loading ? "Loading changes…" : root ? this.repo.view === "new" ? "Nothing new since your last look" : "No changes" : "No folder"))
          .when(several && Boolean(root) && !error && !loading && Boolean(this.switcher.elsewhere), (el) => el.child(div().text_size("small").child(this.switcher.elsewhere))))
      .when(Boolean(error) && rows > 0, (el) => el.child(div().px(14).py(4).text_size("small").text_color(t.ansi1).child(error)))
      .when(Boolean(waiting) && !error && rows > 0, (el) => el.child(div().px(14).py(4).text_size("small").text_color(t.muted).child(waiting)))
      .when(Boolean(this.hint) && !held, (el) => el.child(div().px(14).pb(8).text_size("small").text_color(t.foreground).child(this.hint)))
      .when(Boolean(this.note) && !held, (el) => el.child(div().px(14).pb(8).text_size("small").text_color(t.ansi1).child(this.note)))
      .when(Boolean(root), (el) => el.child(this.footer(t)))
      .when(several && this.switcher.open, (el) => el.child(this.switcher.list(t, (bare ? 36 : 42) + 34, this.width)));
  }
}
