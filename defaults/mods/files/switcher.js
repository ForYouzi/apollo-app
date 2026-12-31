// The row under the header of Changes and Files that says which worktree is shown, and its list. Only there when
// the repository has more than one. Both mods have this file, the same (a test compares them).
import { div, svg } from "gpui-kit";
import { h_flex, v_flex } from "gpui-base";
import { home } from "apollo";

const count = (n, one) => `${n} ${n === 1 ? one : `${one}s`}`;

const together = (names) => names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;

function ago(time, now = Date.now()) {
  const days = Math.floor((now / 1000 - time) / 86400);
  return days < 1 ? "today" : days < 7 ? `${count(days, "day")} ago` : days < 60 ? `${count(Math.floor(days / 7), "week")} ago` : `${count(Math.floor(days / 30), "month")} ago`;
}
const called = (tree) => tree.branch ?? `detached at ${tree.head}`;
/** What there is to see in it. */
const says = (tree) => tree.files ? count(tree.files, "file") : tree.commits ? count(tree.commits, "commit") : tree.files === null ? "" : "no changes";

/** The main checkout, then those with work, the newest first; apart from them the ones where nobody works. */
function sorted(trees) {
  const main = trees.filter((t) => t.main), rest = trees.filter((t) => !t.main), by = (a, b) => Number(b.work) - Number(a.work) || b.time - a.time, lives = (t) => t.work || t.front || t.shown;
  return { now: [...main, ...rest.filter(lives).sort(by)], older: rest.filter((t) => !lives(t)).sort(by) };
}

export class Switcher {
  // `picked(cx)` runs after the person chose one, and `opened()` when the list is there, for the keys.
  constructor(trees, picked, opened = () => {}) { this.trees = trees; this.picked = picked; this.opened = opened; this.open = false; this.older = false; this.at = -1; this.closed = 0; }

  get rows() { const { now, older } = sorted(this.trees.trees); return [...now, ...older.length ? [{ fold: older.length }] : [], ...this.older ? older : []]; }

  toggle(cx) {
    // The press on the button closed it already, as one outside of the list.
    if (!this.open && Date.now() - this.closed < 300) return;
    this.open = !this.open; this.older = false; this.at = this.rows.findIndex((r) => r.shown);
    if (this.open) { this.opened(); this.trees.look(cx, true); }
    cx.notify();
  }
  close(cx) { if (this.open) { this.open = false; this.closed = Date.now(); cx.notify(); } }

  act(row, cx) {
    if (row.fold) this.older = !this.older;
    else { this.trees.pick(row.path); this.open = false; this.picked(cx); }
    cx.notify();
  }

  /** The keys while the list is open, and `b` that opens it. True when it took one. */
  key(key, cx) {
    const { rows } = this;
    if (rows.length < 2) return false;
    if (!this.open) { if (key === "b") this.toggle(cx); return key === "b"; }
    if (key === "escape" || key === "b") this.close(cx);
    else if (key === "down") this.at = Math.min(this.at + 1, rows.length - 1);
    else if (key === "up") this.at = Math.max(this.at - 1, 0);
    else if ((key === "enter" || key === "space") && rows[this.at]) this.act(rows[this.at], cx);
    else return false;
    cx.notify();
    return true;
  }

  folder(path) {
    const at = this.trees.front().on ? "" : home().replace(/[\\/]+$/, "");
    return at && (path.startsWith(`${at}/`) || path.replace(/\//g, "\\").startsWith(`${at}\\`)) ? `~${path.slice(at.length)}` : path;
  }

  row(t, width) {
    const { trees } = this.trees, shown = trees.find((tree) => tree.shown), more = trees.filter((tree) => tree.work && !tree.shown).length;
    if (!shown) return div();
    return h_flex().id("worktree").h(34).flex_none().px(8).gap(8).items_center().bg(t.surface).border_b(1).border_color(t.border).text_size("small")
      .child(h_flex().id("worktree-open").h(26).px(9).gap(6).min_w(0).flex_shrink(1).items_center().rounded(7).border_1().border_color(this.open ? t.accent : t.raised).bg(t.raised).cursor_pointer().hover((s) => s.bg(t.hover)).on_click((_e, cx) => this.toggle(cx))
        .child(svg("mods/workspace-chrome/branch.svg").size(13).flex_none().text_color(shown.work ? t.accent : t.muted))
        .child(div().min_w(0).truncate().child(called(shown)))
        .child(svg("mods/workspace-chrome/chevron-down.svg").size(12).flex_none().text_color(t.muted)))
      .child(div().flex_1().min_w(0).truncate().text_color(t.dim).child(width >= 420 ? this.folder(shown.path) : ""))
      .when(more > 0, (el) => el.child(div().flex_none().pr(4).text_color(t.muted).child(width >= 420 ? `${more} more with work` : `${more} more`)));
  }

  /** `top`: where the row ends. */
  list(t, top, width) {
    // Narrow, the end of a folder says more than its start.
    const place = (path) => { const parts = this.folder(path).split(/[\\/]/); return width < 420 && parts.length > 3 ? `…/${parts.slice(-2).join("/")}` : this.folder(path); };
    // What scrolls gets a box of its own around it, so the place is that of another one.
    return div().id("worktree-list").absolute().top(top).left(6).right(6).max_w(460).rounded(9).bg(t.popover).border_1().border_color(t.border).shadow_lg()
      // What is under it is not meant.
      .on_mouse_down("left", (_e, cx) => cx.stop_propagation()).on_mouse_down("right", (_e, cx) => cx.stop_propagation())
      .on_mouse_down_out((_e, cx) => this.close(cx))
      .child(v_flex().id("worktree-rows").w_full().max_h(360).overflow_y_scrollbar().p(5).children(this.rows.map((row, i) => {
        const line = h_flex().id(row.fold ? "worktree-older" : `worktree-${row.path}`).flex_none().w_full().px(8).py(4).gap(8).items_center().rounded(7).cursor_pointer().when(row.shown || i === this.at, (el) => el.bg(t.selected)).hover((s) => s.bg(t.hover)).on_click((_e, cx) => this.act(row, cx));
        if (row.fold) return line.text_size("small").text_color(t.muted).child(svg(`mods/workspace-chrome/chevron-${this.older ? "down" : "right"}.svg`).size(12).flex_none().text_color(t.dim)).child(`Older, without work · ${row.fold}`);
        return line
          .child(svg("mods/workspace-chrome/branch.svg").size(13).flex_none().text_color(row.work ? t.accent : t.dim))
          .child(v_flex().flex_1().min_w(0).child(div().truncate().child(called(row))).child(div().truncate().text_size("small").text_color(t.dim).child(place(row.path))))
          .child(div().flex_none().text_size("small").text_color(t.muted).child(row.work || row.front ? says(row) : [says(row), ago(row.time)].filter(Boolean).join(" · ")));
      })));
  }

  /** What to say below the row, or null. */
  get news() { const { gone } = this.trees; return gone ? `${gone} was removed. This is ${this.trees.name(this.trees.place().cwd)}.` : null; }
  /** Where there is something, for when nothing is here. */
  get elsewhere() { const names = this.trees.trees.filter((t) => t.work && !t.shown).map(called); return names.length ? `There is work in ${together(names.length > 3 ? [...names.slice(0, 2), `${names.length - 2} more`] : names)}.` : null; }
}
