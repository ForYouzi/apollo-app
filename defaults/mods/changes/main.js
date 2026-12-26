// Reviews what changed in the repository in front: every file in one scroll, with comments
// that go to the agent working there. diff.js reads and marks the diff, review.js keeps the
// comments and viewed files, repo.js talks to git, paint.js picks the colors.
import { View, div, list, svg } from "gpui-kit";
import { v_flex, h_flex, Input, InputState, ListScrollHandle, Scrollbar, ScrollHandle, SelectableText, Textarea, TextareaState } from "gpui-base";
import { agents, focused, highlightCode, nextCommand, panes, pasteText, props, run, settings, setShared, shared, terminals, theme } from "herdr";
import { buildRows, codeSides, colorFull, colorLines, follow, language, markWords, mergeRuns } from "./diff.js";
import { agentsFor, isViewed, lineId, message, newComment, placeComments, prune, readReview, reviewKey, wasViewed, whereNow } from "./review.js";
import { contrast, over, paint } from "./paint.js";
import { location, Repo } from "./repo.js";

const BIG = 1500; // Changed lines a file may have before it starts folded.
const CUT = 10000; // Characters shown of one line.
const WRAP = "changes.wrap", KNOWN = "changes.known"; // Known: someone here has commented before.
const LABELED = 300, VIEWED = 40; // The part of a file's row, at its right end, that marks it viewed.
const count = (n, one, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const WIDE = /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe6f\uff01-\uff60\uffe0-\uffe6]|\p{Extended_Pictographic}/gu;
const columns = (text) => text.length + (text.match(WIDE)?.length ?? 0);
const clock = (at) => new Date(at).toTimeString().slice(0, 5);
const nameOf = (agent) => agent.pane_name || agent.program?.name || agent.app || "the agent";

export default class Changes extends View {
  init(_props, cx) {
    const p = props() ?? {};
    this.wide = p.wide === true;
    this.repo = new Repo(p.root ? () => ({ cwd: p.root, on: p.on ?? null }) : location, (cx) => {
      this.stale = true;
      this.tidy();
      this.color(cx);
      cx.notify();
    });
    this.messages = new Map();
    this.rows = []; this.index = new Map(); this.folds = new Map(); this.drafts = new Map(); this.edits = new Map();
    this.review = readReview(null); this.at = null; this.target = null; this.note = null; this.width = 0; this.message = "";
    this.handle = cx.focus_handle();
    this.scroll = ListScrollHandle.new({ item_height: 20 });
    this.sideways = ScrollHandle.new(); this.codeWidth = 0;
    this.words = TextareaState.new({ placeholder: "What should change?", rows: 3 });
    this.words.on("submit", (e, cx) => { if (!e.shift) this.keep(cx); }); // Shift+Enter started a new line.
    this.input = InputState.new({ placeholder: "Message" });
    this.input.on("change", (_e, cx) => {
      const had = Boolean(this.message.trim());
      this.message = this.input.value();
      if (had !== Boolean(this.message.trim())) cx.notify();
    });
    this.input.on("submit", (_e, cx) => this.commit(cx));
    for (const box of [this.words, this.input]) {
      box.on("focus", (_e, cx) => { this.typing = box; cx.notify(); });
      box.on("blur", (_e, cx) => { if (this.typing === box) this.typing = null; cx.notify(); });
    }
    this.repo.start(cx);
    cx.spawn(async (cx) => {
      for (;;) {
        const command = await nextCommand();
        if (command === "focus") this.handle.focus();
        else if (command === "next" || command === "previous") this.go(this.find(command === "next" ? 1 : -1, (r) => r.type === "file"), cx, true);
      }
    });
    if (this.wide) cx.spawn(async (cx) => { await cx.sleep(50); this.handle.focus(); });
  }

  // ---- What is on screen

  get key() { return this.repo.root ? reviewKey(this.repo.on, this.repo.root) : null; }
  get wrap() { return shared(WRAP) !== false; }
  get unsent() { return this.review.comments.filter((c) => !c.given); }

  folded(file) { return this.folds.get(file.path) ?? (isViewed(this.review, file) || file.add + file.del > BIG); }

  // Another copy of this panel may have written since: always start from what is saved.
  save(change, key = this.key) {
    if (!key) return;
    const review = change(readReview(shared(key)));
    setShared(key, review.comments.length || Object.keys(review.viewed).length ? review : null);
    this.stale = true;
  }

  // Forgets, for good, marks and given comments of files that are no longer changed: a later
  // change to the same file starts fresh.
  tidy() {
    const { root, error, limited, files } = this.repo;
    if (!root || error || limited) return;
    const saved = readReview(shared(this.key)), left = prune(saved, files);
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
      this.rows = []; this.index = new Map(); this.folds.clear(); this.at = null; this.note = this.hint = null; this.choosing = false;
      this.scroll.scroll_to(0);
      this.stale = true;
    }
    if (text !== this.savedText) {
      this.savedText = text;
      this.review = readReview(saved);
      this.stale = true;
    }
    // The other copy of the panel may have turned wrapping off, which needs the longest line.
    if (this.wrap !== this.shownWrap) { this.shownWrap = this.wrap; this.stale = true; }
    if (this.stale) this.build();
  }

  build() {
    this.stale = false;
    const { files } = this.repo, before = this.rows, top = this.scroll.top(), old = this.index;
    this.review = prune(this.review, files);
    const placed = placeComments(files, [...this.review.comments, ...this.drafts.get(this.key) ?? []]), known = new Set(files.map((f) => f.path));
    // Comments whose file is back to normal still have to be read, given or deleted.
    const others = [...placed.keys()].filter((path) => !known.has(path)).map((path) => ({ path, hunks: [], add: 0, del: 0, hash: "", status: "", note: "No longer changed" }));
    this.rows = buildRows([...files, ...others], {
      folded: (file) => this.folded(file),
      opened: (file, from, to) => file.opened?.some(([a, b]) => from <= b && (to ?? Infinity) >= a) ?? false,
      after: (file, line) => (placed.get(file.path)?.get(lineId(line)) ?? []).map(({ comment, changed, unknown }) => ({ key: `c:${comment.id}`, type: "comment", file, comment, changed, unknown, on: line && `${lineId(line)}:${file.path}` })),
    });
    this.index = new Map(this.rows.map((row, i) => [row.key, i]));
    let highest = 0, longest = 0;
    for (const { line } of this.rows) if (line) {
      highest = Math.max(highest, line.next ?? line.old);
      if (!this.wrap) longest = Math.max(longest, columns(line.text));
    }
    this.digits = Math.max(2, String(highest).length); this.longest = Math.min(longest, CUT + 20);
    if (!before.length) return;
    // The line you were reading stays where it is.
    if (top.index || top.offset) {
      const now = follow(before, top.index, this.rows), same = before[top.index]?.type === this.rows[now]?.type && before[top.index]?.line?.text === this.rows[now]?.line?.text;
      this.scroll.scroll_to(now, same ? top.offset : 0);
    }
    if (this.at !== null) this.at = this.rows[follow(before, old.get(this.at) ?? 0, this.rows)]?.key ?? null;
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
    const changed = (r) => r?.type === "line" && r.line.kind !== " ";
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
    if (!file?.hash) return;
    const viewed = isViewed(this.review, file);
    this.folds.delete(file.path);
    this.save((review) => {
      const { [file.path]: _, ...rest } = review.viewed;
      return { ...review, viewed: viewed ? rest : { ...rest, [file.path]: file.hash } };
    });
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

  open(row, cx) {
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
    else if (row.type === "gap") this.open(row, cx);
    else if (row.type === "line" || row.type === "comment") this.write(row, cx);
    cx.notify();
  }

  // Opens the box to write on a line, or to change a comment.
  write(row, cx) {
    // What was being written becomes a draft row first, so that the same line finds it again.
    this.leaveWords();
    if (this.stale) this.build();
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
        return { ...review, comments: review.comments.map((c) => { const { given, ...rest } = c; return c.id === saved.id ? { ...rest, body } : c; }) };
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

  candidates() { return this.repo.root ? agentsFor(agents(), terminals(), { on: this.repo.on, root: this.repo.root }) : []; }

  // Puts the comments in the agent's own message box, and shows it. The person presses Enter there.
  give(agent, cx) {
    const { unsent, key } = this, name = nameOf(agent), text = message(whereNow(this.repo.files, unsent));
    this.choosing = false;
    if (!unsent.length || this.giving) return;
    if (agent.status === "blocked") { this.note = `${name} is waiting for an answer. Answer it first.`; cx.notify(); return; }
    this.giving = true; this.note = this.hint = null;
    run("agent.focus", { terminal: agent.address });
    cx.spawn(async (cx) => {
      try {
        // Its terminal connects only once its tab is shown, so a refusal may just mean "not yet".
        for (let i = 0; ; i++) {
          try { await pasteText(agent.address, text); break; }
          catch (e) { if (i >= 30) throw e; await cx.sleep(100); }
          if (agents().find((a) => a.address === agent.address)?.status === "blocked") throw new Error("it is waiting for an answer");
        }
        const pasted = new Map(unsent.map((c) => [c.id, c.body])), given = { to: name, at: Date.now() };
        // One that was reworded meanwhile was not given.
        this.save((review) => ({ ...review, comments: review.comments.map((c) => pasted.get(c.id) === c.body ? { ...c, given } : c) }), key);
        this.hint = `Now in ${name}'s message box. Press Enter there to send.`;
      } catch (e) { this.note = `${name} did not get the comments: ${e.message ?? e}`; }
      finally { this.giving = false; this.stale = true; cx.notify(); }
    });
    cx.notify();
  }

  // The main button: give, choose whom to give to, or copy.
  hand(cx) {
    const found = this.candidates();
    if (!this.unsent.length) return;
    if (found.length === 1) this.give(found[0], cx);
    else if (found.length) this.choosing = !this.choosing;
    else { cx.write_to_clipboard(message(whereNow(this.repo.files, this.unsent))); this.note = `Copied ${count(this.unsent.length, "comment")}. No agent is working in this repository.`; }
    cx.notify();
  }

  widen() {
    const { root, on } = this.repo;
    if (!root || this.wide) return;
    const open = panes().find((p) => p.mod === "changes" && p.props?.wide && p.props.root === root && (p.props.on ?? null) === (on ?? null));
    if (open) run("pane.focus", { pane: open.pane });
    else run("tab.new", { mod: "changes", name: `Changes · ${root.split(/[\\/]/).pop()}`, props: { root, on: on ?? null, wide: true } });
  }

  commit(cx) {
    const text = this.message.trim(), { key } = this;
    if (!text || this.repo.conflicts) return;
    this.note = null;
    cx.spawn(async (cx) => {
      const error = await this.repo.commit(text, cx);
      // Another repository may be in front by now, with a message of its own.
      if (error === null) {
        this.messages.delete(key);
        if (this.shownKey === key) { this.message = ""; this.input.set_value(""); this.committing = false; }
      } else if (error && this.shownKey === key) this.note = error;
      cx.notify();
    });
    cx.notify();
  }

  onKey(e, cx) {
    const { key, modifiers: m = {} } = e, held = m.platform || m.control;
    if (key === "escape") {
      if (this.typing === this.words || this.target) { this.leaveWords(); this.handle.focus(); }
      else if (this.typing) { this.typing = null; this.handle.focus(); }
      else if (this.choosing) this.choosing = false;
      else if (!this.wide && this.back) run("pane.focus", { terminal: this.back });
      else return;
      cx.stop_propagation(); cx.notify();
      return;
    }
    if (this.typing) {
      // Enter submitted the comment; it must not also type a line break into the box.
      if (key === "enter" && !m.shift && this.typing === this.words) cx.stop_propagation();
      return;
    }
    this.hint = null;
    const row = this.rows[this.cursor], done = () => { cx.stop_propagation(); cx.notify(); };
    if (key === "enter") { if (held) this.hand(cx); else this.act(row, cx); return done(); }
    if (held || m.alt || !row) return;
    if (key === "down") this.go(this.at === null ? this.cursor : Math.min(this.cursor + 1, this.rows.length - 1), cx);
    else if (key === "up") this.go(Math.max(this.cursor - 1, 0), cx);
    else if (key === "n" || key === "p") {
      const step = key === "n" ? 1 : -1;
      this.go(this.find(step, m.shift ? (r) => r.type === "file" : (r, i) => this.startsChange(r, i)), cx, true);
    } else if (key === "v") this.view(row.file, cx);
    else if (key === "c") { if (row.type === "line" || row.type === "comment") this.write(row, cx); }
    else if (key === "w") this.toggleWrap();
    else if (key === "o") this.widen();
    else return;
    done();
  }

  // ---- Drawing

  runs(row, colors) {
    const { line } = row;
    if (line.painted?.colors !== colors || line.painted.syntax !== line.syntax || line.painted.marks !== line.marks) {
      const on = colors[line.kind], runs = [], plain = { background: on.word, underline: on.mark };
      for (const [start, end, name, marked] of mergeRuns(line.syntax, line.marks)) {
        const names = marked ? on.wordNames : on.names, color = names[name] ?? names[name?.split(".")[0]];
        if (start < CUT && (color || marked)) runs.push([start, end, { ...color && { color }, ...marked && plain }]);
      }
      line.painted = { colors, syntax: line.syntax, marks: line.marks, runs };
    }
    return line.painted.runs;
  }

  // One row. Rows are drawn while the list is laid out, so they can't have handlers: see `reviewArea`.
  row(i, d) {
    const row = this.rows[i];
    if (!row) return div();
    const { t, colors, size } = d, here = row.key === this.at;
    // With wrapping off only the code moves sideways; everything else stays in view.
    const still = (el) => this.wrap || !this.codeWidth ? el.w_full() : el.w(this.codeWidth).ml(this.sideways.offset().x);
    const mark = (el) => el.relative().when(here, (el) => el.child(div().absolute().top(0).left(0).w(3).h_full().bg(t.accent)));
    if (row.type === "file") return still(mark(this.fileRow(row.file, d)));
    if (row.type === "gap") {
      const n = row.to === null ? null : row.to - row.from + 1;
      return still(mark(h_flex().h(size + 12).pl(d.gutter + 14).items_center().text_color(t.muted).text_size(size - 1).font_family(d.ui)
        .child(div().truncate().child(n === null ? "↕ Show the rest of the file" : `↕ Show ${count(n, "unchanged line")}`))));
    }
    if (row.type === "note") return still(mark(div().pl(d.gutter + 14).pr(12).py(4).text_color(t.muted).text_size(size - 1).font_family(d.ui).child(row.text)));
    if (row.type === "comment") return still(mark(this.commentRow(row, d)));
    const { line } = row, added = line.kind === "+", removed = line.kind === "-", text = line.text.length > CUT ? `${line.text.slice(0, CUT)}… (line cut)` : line.text;
    const code = SelectableText.new(`t:${row.key}`, text || " ", this.runs(row, colors), i);
    // One arrow for every line the text could wrap to; the row's own height cuts off the rest.
    const arrows = (el) => el.when(this.wrap && text.length > 4, (el) => el.child(div().absolute().top(d.line).left(0).w_full().when(d.gutter > 0, (el) => el.text_right()).when(d.gutter === 0, (el) => el.text_center().text_size(size - 3).line_height(d.line / (size - 3))).text_color(t.muted).child("↪\n".repeat(Math.min(400, Math.ceil(text.length / 4))))));
    const tint = colors[line.kind].line, solid = tint ? over(tint, d.under) : d.under, beside = d.gutter + d.sign, x = this.sideways.offset().x;
    const signs = h_flex().w(beside).flex_none().self_stretch().items_stretch()
      .when(d.gutter > 0, (el) => el.child(arrows(div().w(d.gutter).flex_none().relative().overflow_hidden().text_color(t.muted)
        .child(div().w_full().text_right().child(String(line.next ?? line.old))))))
      .child((d.gutter > 0 ? (el) => el : arrows)(div().w(d.sign).flex_none().relative().overflow_hidden().child(div().w_full().text_center().child(added ? "+" : removed ? "−" : " "))));
    const base = h_flex().w_full().items_start().bg(solid).border_l(2).border_color(solid).hover((s) => s.border_color(t.accent));
    if (this.wrap) return mark(base.child(signs).child(code.flex_1().min_w(0).pr(14)));
    // Unwrapped, the code slides under its number and sign, which stay at the left edge.
    return mark(base.pl(beside).child(code.flex_1().whitespace_nowrap())
      .child(signs.absolute().top(0).left(x).h_full().bg(solid))
      .when(this.codeWidth > 0 && beside + columns(text) * size * 0.6 >= x + this.codeWidth, (el) =>
        el.child(div().absolute().top(0).left(x + this.codeWidth - 16).w(16).h_full().text_center().bg(solid).text_color(t.foreground).child("›"))));
  }

  fileRow(file, { t, size }) {
    const parts = file.path.split("/"), name = parts.pop(), viewed = isViewed(this.review, file), comments = this.review.comments.filter((c) => c.path === file.path).length;
    const color = file.status === "A" ? t.ansi2 : file.status === "D" || file.status === "U" ? t.ansi1 : t.ansi3;
    return h_flex().h(32).pl(8).pr(16).gap(6).items_center().bg(t.raised).border_t(1).border_b(1).border_color(t.border).text_size(size)
      .child(svg(`mods/files/chevron-${this.folded(file) ? "right" : "down"}.svg`).size(12).flex_none().text_color(t.muted))
      .child(div().w(12).flex_none().text_color(color).child(file.status))
      .child(h_flex().flex_1().min_w(0)
        .child(div().max_w("100%").flex_none().truncate().font_medium().child(name))
        .child(div().min_w(0).flex_shrink(1).pl(8).truncate().text_color(t.muted).child(parts.join("/"))))
      .when(comments > 0 && this.width > 420, (el) => el.child(div().flex_none().text_size(11).text_color(t.muted).child(count(comments, "comment"))))
      .when(wasViewed(this.review, file), (el) => el.child(div().flex_none().text_size(11).text_color(t.accent).child("Changed")))
      .when(this.width > 220, (el) => el
        .when(file.add > 0, (el) => el.child(div().flex_none().text_size(11).text_color(t.ansi2).child(`+${file.add}`)))
        .when(file.del > 0, (el) => el.child(div().flex_none().text_size(11).text_color(t.ansi1).child(`−${file.del}`))))
      .when(Boolean(file.hash) && this.width > LABELED, (el) => el.child(div().flex_none().text_size(11).text_color(t.muted).child("Viewed")))
      .when(Boolean(file.hash), (el) => el.child(this.check(viewed, t)));
  }

  check(on, t) {
    return h_flex().size(16).flex_none().items_center().justify_center().rounded(4).border_1().border_color(on ? t.accent : t.muted).text_size(11).when(on, (el) => el.bg(t.accent).text_color(t.accent_foreground).child("✓"));
  }

  commentRow({ comment, changed, unknown }, { t, gutter, sign, ui }) {
    const { given } = comment;
    return div().pl(Math.min(gutter + sign, 60)).pr(16).py(5).child(
      v_flex().w_full().px(10).py(7).gap(3).rounded(8).bg(t.raised).border_1().border_color(given ? t.border : t.accent).font_family(ui).text_size(13).line_height(1.4)
        .child(h_flex().w_full().gap(8).text_size(11).text_color(t.muted).child(div().flex_1().min_w(0).truncate().child([given ? `Put in ${given.to}'s message box, ${clock(given.at)}` : comment.draft ? "Draft, not added yet" : "Not given yet", ...changed ? ["Line changed since"] : unknown ? [`On line ${comment.line}, hidden here`] : []].join(" · "))).child(div().flex_none().underline().child("Edit")))
        .child(div().w_full().child(comment.body)));
  }

  // The file whose code is at the top. A list of one, so it is drawn again on every scroll.
  bar(d) {
    const { t } = d, file = this.atHeader ? this.reading : this.current(), left = this.repo.files.filter((f) => !isViewed(this.review, f)).length;
    if (!file) return div();
    // While the file's own row is right below, its name and box are there already.
    const at = this.repo.files.indexOf(file), below = this.atHeader, parts = file.path.split("/"), name = parts.pop();
    return h_flex().w_full().h(28).pl(12).pr(16).gap(8).items_center().text_size(12)
      .child(div().flex_none().text_color(t.muted).child(at < 0 ? "–" : `${at + 1} of ${this.repo.files.length}`))
      .when(below, (el) => el.child(div().flex_1()).child(div().flex_none().text_color(t.muted).child(left ? `${left} left to view` : "All viewed")))
      .when(!below, (el) => el.child(h_flex().flex_1().min_w(0).child(div().max_w("100%").flex_none().truncate().child(name)).child(div().min_w(0).flex_shrink(1).pl(6).truncate().text_color(t.muted).child(parts.join("/")))))
      .when(!below, (el) => el.child(div().flex_none().text_color(t.muted).child(`${left} left`)))
      .when(!below && Boolean(file.hash), (el) => el.child(this.check(isViewed(this.review, file), t)));
  }

  button(id, label, t, act, { solid = false, on = false, off = false } = {}) {
    return div().id(id).h(28).px(10).flex().flex_none().items_center().rounded(7).text_size(12)
      .bg(solid && !off ? t.solid : on ? t.selected : t.raised).text_color(off ? t.dim : solid ? t.solid_foreground : t.foreground)
      .when(!off, (el) => el.cursor_pointer().on_click((_e, cx) => act(cx))).child(label);
  }

  header(t, bare) {
    const { files } = this.repo, viewed = files.filter((f) => isViewed(this.review, f)).length, sum = (k) => files.reduce((n, f) => n + f[k], 0);
    return h_flex().h(bare ? 32 : 42).flex_none().pl(14).pr(8).gap(8).items_center().when(!bare, (el) => el.border_b(1).border_color(t.border))
      .child(div().flex_none().text_size(12.5).font_medium().child("Changes"))
      .when(files.length > 0 && this.width > 400, (el) => el.child(div().min_w(0).truncate().text_size(11).text_color(t.muted).child(`${viewed}/${files.length} viewed`)))
      .child(div().flex_1())
      .when(files.length > 0 && this.width > 290, (el) => el.child(div().text_size(11).text_color(t.ansi2).child(`+${sum("add")}`)).child(div().text_size(11).text_color(t.ansi1).child(`−${sum("del")}`)))
      .when(files.length > 0, (el) => el
        .child(this.button("wrap", this.wrap ? "Wrap ✓" : "Wrap", t, () => this.toggleWrap(), { on: this.wrap }).h(24).px(8))
        .when(!this.wide, (el) => el.child(this.button("widen", "Open wide", t, () => this.widen()).h(24).px(8).when(this.width <= 250, (el) => el.hidden()))));
  }

  // The files at a glance, in the wide view.
  fileList(t) {
    const now = this.reading;
    return v_flex().id("changes-files").w(240).h_full().flex_none().p(6).border_r(1).border_color(t.border).overflow_y_scrollbar().children(this.repo.files.map((f) => {
      const parts = f.path.split("/"), name = parts.pop(), viewed = isViewed(this.review, f);
      return h_flex().id(`goto-${f.path}`).h(28).flex_none().px(8).gap(6).items_center().rounded(7).cursor_pointer().text_size(12.5).text_color(viewed ? t.muted : t.foreground).when(f === now, (el) => el.bg(t.selected)).hover((s) => s.bg(t.hover))
        .on_click((_e, cx) => { const i = this.index.get(`f:${f.path}`); if (i !== undefined) this.go(i, cx, true); })
        .child(div().w(12).flex_none().text_size(11).text_color(f.status === "A" ? t.ansi2 : f.status === "M" ? t.ansi3 : t.ansi1).child(f.status))
        .child(h_flex().flex_1().min_w(0).child(div().max_w("100%").flex_none().truncate().child(name)).child(div().min_w(0).flex_shrink(1).pl(6).truncate().text_size(11).text_color(t.muted).child(parts.join("/"))))
        .when(viewed, (el) => el.child(div().flex_none().text_size(11).child("✓")));
    }));
  }

  footer(t) {
    const { target, unsent, repo } = this, field = (id, box, input) => div().id(id).flex_1().min_w(0).px(10).flex().items_center().rounded(8).border_1().border_color(this.typing === box ? t.accent : t.border).cursor_text().on_mouse_down("left", (_e, cx) => cx.stop_propagation()).child(input);
    const foot = v_flex().flex_none().p(10).gap(8).border_t(1).border_color(t.border);
    if (target) {
      const { saved, made } = target, { line, path } = saved ?? made;
      return foot
        .child(div().truncate().text_size(11).text_color(t.muted).child(`Comment on line ${line} of ${path.split("/").pop()}`))
        .child(field("comment-words", this.words, Textarea.new(this.words).w_full().text_size(13).text_color(t.foreground)).py(6))
        .child(h_flex().gap(8).items_center()
          .child(this.button("comment-add", saved?.given ? "Give again" : saved ? "Save" : "Add comment", t, (cx) => this.keep(cx), { solid: true }))
          .child(this.button("comment-close", "Close", t, (cx) => { this.leaveWords(); this.handle.focus(); cx.notify(); }))
          .child(div().flex_1())
          .when(Boolean(saved || made.body), (el) => el.child(this.button("comment-delete", "Delete", t, (cx) => this.remove(cx)))));
    }
    const found = unsent.length ? this.candidates() : [];
    const ready = Boolean(this.message.trim() && repo.root && !repo.busy && !repo.loading && !repo.conflicts);
    return foot
      .when(unsent.length > 0, (el) => el
        .when(this.choosing, (el) => el.children(found.map((a) => h_flex().id(`give-${a.address}`).h(28).px(8).gap(8).items_center().rounded(7).cursor_pointer().hover((s) => s.bg(t.hover)).on_click((_e, cx) => this.give(a, cx))
          .child(div().flex_none().child(nameOf(a))).child(div().flex_1().min_w(0).truncate().text_size(12).text_color(t.muted).child(a.title || a.tab_name || "")))))
        .child(h_flex().gap(8).items_center()
          .child(this.button("give", this.giving ? "Giving…" : !found.length ? `Copy ${count(unsent.length, "comment")}` : `Give ${this.width > 300 ? count(unsent.length, "comment") : unsent.length} to ${found.length === 1 ? nameOf(found[0]) : "…"}`, t, (cx) => this.hand(cx), { solid: true, off: this.giving }).min_w(0).flex_shrink(1))
          .child(div().flex_1())
          .when(!this.committing && !this.message.trim(), (el) => el.child(this.button("commit-open", "Commit…", t, (cx) => { this.committing = true; this.typeIn(this.input); cx.notify(); })))))
      .when(!unsent.length || this.committing || Boolean(this.message.trim()), (el) => el.child(h_flex().gap(8)
        .child(field("commit-message", this.input, Input.new(this.input).h_full().text_size(12).text_color(t.foreground)).h(32))
        .child(this.button("commit", repo.busy ? "Committing…" : "Commit", t, (cx) => this.commit(cx), { solid: true, off: !ready }).h(32))))
      .when(this.rows.length > 0 && !this.review.comments.length && shared(KNOWN) !== true, (el) => el.child(div().truncate().text_size(11).text_color(t.muted).child("Click a line to comment on it")))
      .when(repo.conflicts, (el) => el.child(div().text_size(11).text_color(t.muted).child("Resolve the conflicts before committing.")));
  }

  // Rows can't have handlers. The list says which row was clicked; the release that follows says
  // where, and whether it ended a drag that selected text.
  reviewArea(d) {
    const { t } = d, zoom = settings().zoom || 1, n = this.rows.length;
    const rows = list("changes-diff", n, (i) => this.rows[i]?.key ?? String(i), (i) => this.row(i, d)).track_scroll(this.scroll).on_item_click((key) => { this.clicked = key; }).size_full();
    return v_flex().id("changes-review").flex_1().min_h(0).min_w(0)
      .on_size_change(({ width }, cx) => { const now = Math.round(width / zoom); if (now !== this.codeWidth) { this.codeWidth = now; cx.notify(); } })
      .on_mouse_down("left", (e) => { this.press = e.position; this.clicked = null; this.handle.focus(); })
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
        if (row?.type === "file" && right < (this.width > LABELED ? VIEWED + 48 : VIEWED)) this.view(row.file, cx); else this.act(row, cx);
      })
      .child(div().h(28).flex_none().border_t(1).border_b(1).border_color(t.border).child(list("changes-bar", 1, () => "bar", () => this.bar(d)).on_item_click((key) => { this.clicked = key; }).size_full()))
      .child(div().flex_1().min_h(0).relative().bg(d.under).font_family(d.font).text_size(d.size).line_height(d.line / d.size)
        .child(this.wrap ? rows : div().id("changes-diff-x").size_full().overflow_x_scrollbar().track_scroll(this.sideways).child(div().h_full().w_full().min_w(this.longest * d.size * 0.62 + d.gutter + d.sign + 24).child(rows)))
        .child(Scrollbar.vertical("changes-diff").mode("always").absolute().inset_0()));
  }

  render(cx) {
    this.back = focused()?.terminal ?? this.back;
    this.sync(cx);
    const t = theme(), { files, error, loading, root, limited } = this.repo, bare = props()?.bare === true;
    const size = settings().font_size, under = contrast(t.foreground, t.background) >= 4.5 ? t.background : t.surface;
    if (this.painted?.under !== under || this.painted.theme !== JSON.stringify(t)) this.painted = { under, theme: JSON.stringify(t), colors: paint(t, under) };
    const numbers = this.width === 0 || this.width >= 240;
    const d = { t, size, under, colors: this.painted.colors, line: Math.round(size * 1.43), gutter: numbers ? Math.ceil((this.digits ?? 2) * size * 0.62) + 8 : 0, sign: Math.ceil(size * 1.3), font: settings().font_family ?? "JetBrains Mono", ui: settings().ui_font_family ?? "Geist" };
    return v_flex().id("changes").size_full().min_h(0).overflow_hidden().text_color(t.foreground).text_size(13)
      .when(!bare, (el) => el.rounded(this.wide ? 0 : 10).bg(this.wide ? under : t.background).when(!this.wide, (el) => el.border_1().border_color(t.border)))
      .track_focus(this.handle)
      .on_size_change(({ width }, cx) => { const now = Math.round(width / (settings().zoom || 1)); if (now !== this.width) { this.width = now; cx.notify(); } })
      .on_key_down((e, cx) => this.onKey(e, cx))
      .child(this.header(t, bare))
      .when(limited, (el) => el.child(div().px(14).py(4).text_size(11).text_color(t.muted).child("Showing the first 1,000 changed files")))
      .child(this.rows.length
        ? h_flex().flex_1().min_h(0).items_stretch().when(this.wide && this.width >= 720, (el) => el.child(this.fileList(t))).child(this.reviewArea(d))
        : div().flex_1().p(14).text_color(t.muted).child(error || (loading ? "Loading changes…" : root ? "No uncommitted changes" : "No folder")))
      .when(Boolean(error) && this.rows.length > 0, (el) => el.child(div().px(14).py(4).text_size(11).text_color(t.ansi1).child(error)))
      .when(Boolean(this.hint), (el) => el.child(div().px(14).pb(8).text_size(12).text_color(t.foreground).child(this.hint)))
      .when(Boolean(this.note), (el) => el.child(div().px(14).pb(8).text_size(11).text_color(t.ansi1).child(this.note)))
      .when(Boolean(root), (el) => el.child(this.footer(t)));
  }
}
