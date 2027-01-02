// Worktree dialog: { space, action: "new" | "open" | "remove" } or
// { folder, machine } for a repo without a space; optional { branch, tab, argv }.
// To remove another worktree than the space's own: its { path } or { branch }.
// The `worktree.*` commands do the work; this asks and shows.

import { View, div } from "gpui-kit";
import { v_flex, h_flex, InputState, Input, Scrollbar } from "gpui-base";
import { ask, run, props, closeOverlay, theme, spaces } from "apollo";

// Home as ~ (git says C:/Users/x where Windows says C:\Users\x).
const tilde = (path, userHome) => {
  const [p, h] = [path, userHome].map((s) => s.replace(/\\/g, "/"));
  return p.startsWith(h) ? `~${p.slice(h.length)}` : path;
};
const ago = (s) => {
  const d = Date.now() / 1000 - s;
  return d < 3600 ? `${Math.max(1, Math.round(d / 60))}m` : d < 86400 ? `${Math.round(d / 3600)}h` : d < 86400 * 60 ? `${Math.round(d / 86400)}d` : `${Math.round(d / 86400 / 30)}mo`;
};

function answer(r) {
  if (r.error) throw r.error;
  return r;
}

export default class Worktree extends View {
  init(_props, cx) {
    this.id = props()?.space; // remove: the space that closes
    this.on = props()?.machine ?? this.space()?.machine;
    this.opening = props()?.action === "open";
    this.text = props()?.branch ?? "";
    this.list = undefined; // open: the checkouts, once read
    this.at = 0;
    this.input = InputState.new({ value: this.text, placeholder: this.opening ? "filter worktrees" : "branch name" });
    this.input.on("change", (_e, cx) => { this.text = this.input.value(); this.error = ""; this.at = 0; cx.notify(); });
    this.input.on("submit", (_e, cx) => this.go(cx));
    this.inputFocused = true;
    this.input.on("focus", (_e, cx) => { this.inputFocused = true; cx.notify(); });
    this.input.on("blur", (_e, cx) => { this.inputFocused = false; cx.notify(); });
    this.handle = cx.focus_handle();
    this.handle.focus(); // the root is mounted from the first frame: keep the keyboard here while loading
    if (props()?.action !== "remove") this.input.focus();
    this.busy = false;
    this.error = "";
    this.repo = undefined; // undefined: looking, null: not in git
    this.loses = {}; // remove: what would be lost, as shown
    cx.spawn(async (cx) => {
      const p = props() ?? {}, remove = p.action === "remove";
      try {
        const asked = { ...(this.space()?.id ? { space: p.space } : {}), folder: p.folder, machine: this.on ?? "" };
        const found = remove && (p.path ?? p.branch) != null ? answer(await ask("worktree.remove", { ...asked, path: p.path, branch: p.branch, check: true })) : null;
        const r = answer(await ask("worktree.list", found ? { folder: found.path, machine: this.on ?? "" } : asked));
        // A space that was named with a folder, or alone, is the one that closes, also when another one is
        // there by now: then the command refuses. Else it only said which repository.
        if (remove && (p.space == null || (found && p.folder == null))) this.id = r.worktrees.find((c) => c.path === r.folder)?.space;
        this.userHome = r.home;
        this.folder = r.folder;
        if (!this.opening && !remove) {
          if (r.directory_error) throw r.directory_error;
          this.root = r.directory;
        }
        // The repo is set last: Enter does nothing until the warnings it consents to are known.
        const repo = r.repo === null ? null : { name: r.repo, top: r.folder, linked: r.linked };
        // What stands in the way shows on Enter.
        if (repo?.linked && remove) {
          const check = found ?? await ask("worktree.remove", { ...this.target(repo), check: true });
          this.loses = check.loses ?? {};
          this.closes = check.closes;
        }
        if (repo && this.opening) this.list = r.worktrees;
        this.repo = repo;
        cx.notify();
        // The list (and with it the filter input) only mounts once loading is
        // done, so the keyboard must move there now — a focus call made while
        // loading lands on nothing and the dialog stays keyboard-dead.
        this.handle.focus();
        if (!remove) cx.timer.after(100, () => this.input.focus());
        if (p.branch && !remove) await this.work(cx);
      } catch (error) { this.repo = null; this.error = String(error); cx.notify(); }
    });
  }

  // The folder names the repository also when its space is closed by now. With no space ("") none
  // may close: one that came since stays.
  target(repo) {
    return { folder: repo.top, path: repo.top, space: this.id ?? "", machine: this.on ?? "" };
  }

  space() {
    const p = props() ?? {};
    return spaces().find((s) => s.id === this.id) ?? (p.folder ? { folder: p.folder, machine: p.machine ?? null, name: "" } : undefined);
  }

  close() {
    closeOverlay(props().overlay);
  }

  go(cx) {
    if (this.busy || !this.repo) return;
    cx.spawn(async (cx) => this.work(cx));
  }

  async work(cx) {
    const remove = props()?.action === "remove";
    // The open list never makes one: its rows have a way of their own.
    if (this.opening || this.busy || !this.repo || (remove && !this.repo.linked)) return;
    this.busy = true;
    this.error = "";
    cx.notify();
    try { this.error = remove ? await this.remove() : await this.create(); }
    catch (error) { this.error = String(error); }
    this.busy = false;
    if (!this.error) this.close();
    cx.notify();
  }

  async create() {
    const branch = this.text.trim();
    if (!branch) return "Type a branch name.";
    const p = props();
    // Left unnamed, the space follows the checkout's folder and nests under the repo.
    const made = await ask("worktree.new", { branch, folder: this.repo.top, machine: this.on ?? "", tab: p.tab, argv: p.argv });
    return made.error ?? "";
  }

  shown() {
    const f = this.text.trim().toLowerCase();
    return (this.list ?? []).filter((c) => !f || `${c.branch ?? ""} ${c.path}`.toLowerCase().includes(f));
  }

  open(c) {
    if (!c) return;
    this.close();
    if (c.space) run("space.select", { id: c.space });
    else run("space.new", { folder: c.path, machine: this.on ?? "" });
  }

  async remove() {
    // Nobody was shown what it ends, as that could not be said or the check failed: it is looked up again first.
    if (!this.closes?.plan) {
      const check = await ask("worktree.remove", { ...this.target(this.repo), check: true });
      if (check.error) return check.error;
      this.loses = check.loses ?? {};
      this.closes = check.closes;
      return this.closes?.plan ? "Now it can say what ends. Enter again removes it." : "It can't say yet what ends. Try again in a moment.";
    }
    const r = await ask("worktree.remove", { ...this.target(this.repo), confirmed: true, force: this.loses, plan: this.closes?.plan, named: this.closes?.named });
    // It names what it would lose or end when that is not what was shown.
    if (!r.error || !(r.loses || r.closes)) return r.error ?? "";
    this.loses = r.loses ?? this.loses;
    this.closes = r.closes ?? this.closes;
    return "It changed since this opened. Enter again removes it anyway.";
  }

  key(e, cx) {
    if (e.key === "escape") return this.close();
    if (this.opening) {
      const n = this.shown().length;
      if (e.key === "enter") this.open(this.shown()[this.at]);
      else if ((e.key === "down" || e.key === "up") && n) this.at = (this.at + (e.key === "down" ? 1 : n - 1)) % n;
      else return;
      cx.stop_propagation();
      return cx.notify();
    }
    if (e.key === "enter" && props()?.action === "remove") return this.go(cx);
  }

  renderOpen(t) {
    const r = this.repo;
    const rows = this.shown();
    const all = this.list ?? [];
    const row = (c, i) => {
      const on = i === this.at;
      const there = c.space;
      return v_flex()
        .id(`wt-${i}`)
        .flex_none()
        .h(44)
        .px(10)
        .justify_center()
        .rounded(7)
        .cursor_pointer()
        .when(on, (el) => el.bg(t.selected))
        .when(!on, (el) => el.hover((s) => s.bg(t.hover)))
        .on_click(() => this.open(c))
        .child(
          h_flex()
            .gap(8)
            .items_center()
            .child(div().flex_1().min_w(0).truncate().text_color(t.foreground).child(c.branch ?? "detached"))
            .when(c.main, (el) => el.child(div().flex_none().text_size("small").text_color(t.dim).child("main checkout")))
            .when(Boolean(there), (el) => el.child(div().flex_none().text_size("small").text_color(t.accent).child("open")))
            .when(!there && c.committed > 0, (el) => el.child(div().flex_none().text_size("small").text_color(t.dim).child(ago(c.committed)))),
        )
        .child(div().truncate().text_size("small").text_color(t.dim).child(tilde(c.path, this.userHome ?? "")));
    };
    const count = rows.length === all.length ? `${all.length} checkouts` : `${rows.length}/${all.length} checkouts`;
    return v_flex()
      .id("worktree")
      .track_focus(this.handle)
      .on_key_down((e, cx) => this.key(e, cx))
      .size_full()
      .p(16)
      .gap(10)
      .bg(t.popover)
      .text_size("normal")
      .child(h_flex().child(div().flex_1().font_semibold().text_color(t.foreground).child(`Open worktree${r ? ` of ${r.name}` : ""}`)).child(div().text_size("small").text_color(t.dim).child(r ? count : "")))
      .when(r === undefined || (r && this.list === undefined), (el) => el.child(div().text_color(t.muted).child("\u2026")))
      .when(r === null && !this.error, (el) => el.child(div().text_color(t.muted).child(`${this.folder ? tilde(this.folder, this.userHome ?? "") : "This folder"} is not in a git repository.`)))
      .when(Boolean(this.error), (el) => el.child(div().text_color(t.blocked).child(this.error)))
      .when(Boolean(r && this.list), (el) =>
        el
          .child(Input.new(this.input).h(32).px(10).items_center().rounded(6).border(1).border_color(this.inputFocused ? t.accent : t.input).bg(t.background).text_color(t.foreground))
          .child(
            div()
              .relative()
              .flex_1()
              .min_h(0)
              .child(
                v_flex()
                  .id("wt-list")
                  .size_full()
                  .overflow_y_scroll()
                  .children(rows.map(row))
                  .when(rows.length === 0, (el) => el.child(div().p(10).text_color(t.dim).child("No matching worktrees."))),
              )
              .child(Scrollbar.vertical("wt-list").absolute().inset_0()),
          ),
      )
      .child(h_flex().justify_end().text_size("small").text_color(t.dim).child("\u2191\u2193 choose \u00b7 \u21b5 open \u00b7 esc close"));
  }

  render(cx) {
    const t = theme();
    if (this.opening) return this.renderOpen(t);
    const remove = props()?.action === "remove";
    const s = this.space();
    const r = this.repo;
    const title = remove ? `Remove worktree ${s?.name ?? ""}?` : `New worktree${r ? ` of ${r.name}` : ""}`;
    const detail =
      r === undefined
        ? "…"
        : r === null
          ? `${this.folder ? tilde(this.folder, this.userHome) : "This folder"} is not in a git repository.`
          : remove
            ? !r.linked
              ? "This is the repository's main checkout, not a worktree."
              : `Closes the space and deletes ${tilde(r.top, this.userHome)}. The branch stays.`
            : `A new space on a checkout in ${tilde(this.root, this.userHome)}/${r.name}/. A branch that exists is checked out; a new one starts from here.`;
    const blocked = !r || (remove && !r.linked);
    return v_flex()
      .id("worktree")
      .track_focus(this.handle)
      .on_key_down((e, cx) => this.key(e, cx))
      .size_full()
      .p(16)
      .gap(10)
      .bg(t.popover)
      .text_size("normal")
      .child(div().font_semibold().text_color(t.foreground).child(title))
      .when(r !== null || !this.error, (el) => el.child(div().text_color(t.muted).child(detail)))
      .when(remove && this.loses.uncommitted, (el) => el.child(div().text_color(t.blocked).child("It has uncommitted changes: they will be lost.")))
      .when(remove && this.loses.commits, (el) => el.child(div().text_color(t.blocked).child("It has commits that are on no branch: they will be lost.")))
      .when(remove && this.loses.submodules?.length > 0, (el) => el.child(div().text_color(t.blocked).child(`Submodule ${this.loses.submodules.join(", ")} has commits that aren't pushed anywhere: they will be lost.`)))
      .when(!remove && !blocked, (el) =>
        el.child(
          Input.new(this.input)
            .h(32)
            .px(10)
            .items_center()
            .rounded(6)
            .border(1)
            .border_color(this.inputFocused ? t.accent : t.input)
            .bg(t.background)
            .text_color(t.foreground),
        ),
      )
      .when(Boolean(this.error), (el) => el.child(div().text_color(t.blocked).child(this.error)))
      // Each program that ends, and what runs on.
      .child(v_flex().id("wt-ends").flex_1().min_h(0).gap(6).overflow_y_scrollbar().text_size("small").text_color(t.foreground).when(remove && !blocked, (el) => el.children((this.closes?.says ?? []).map((line) => div().flex_none().child(line)))))
      .child(
        h_flex()
          .justify_end()
          .text_size("small")
          .text_color(t.dim)
          .gap(6)
          .when(this.busy, (el) => el.child(div().frames(["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"], 90)))
          .child(this.busy ? "working…" : blocked ? "esc close" : remove ? "↵ remove · esc cancel" : "↵ create · esc cancel"),
      );
  }
}
