import { test, expect } from "bun:test";
import { readFile } from "node:fs/promises";

const source = (await readFile(new URL("../defaults/mods/worktree/main.js", import.meta.url), "utf8"))
  .replace(/^import .*;\n/gm, "").replace("export default class Worktree", "class Worktree");

// Execute conditional builders and retain text, without native GPUI layout.
function element() {
  const node = { id: "", children: [] as any[] };
  const el: any = new Proxy(node, { get: (_, method) => {
    if (method === "node") return node;
    return (...args: any[]) => {
      if (method === "id") node.id = args[0];
      if (method === "child") node.children.push(args[0]?.node ?? args[0]);
      if (method === "children") node.children.push(...args[0].map((child: any) => child?.node ?? child));
      if (method === "when" && args[0]) args[1](el);
      return el;
    };
  } });
  return el;
}
function textOf(node: any): string {
  return typeof node === "string" ? node : (node?.children ?? []).map(textOf).join(" ");
}
function rowsOf(node: any): any[] {
  return node?.id?.match(/^wt-\d+$/) ? [node] : (node?.children ?? []).flatMap(rowsOf);
}

type Asked = [string, any];

/// The dialog, on answers of its own: what the commands do is tested in src/worktree and on a real core.
function dialog(props: any, answers: Record<string, any>, spaces: any[] = [{ id: "s", name: "Shop", machine: null }]) {
  const asked: Asked[] = [], ran: Asked[] = [], closed: string[] = [];
  const heard: Record<string, any> = {};
  const input = { value: () => worktree.text, on: (event: string, handler: any) => { heard[event] = handler; }, focus() {} };
  const globals = {
    View: class {}, div: element, v_flex: element, h_flex: element, Input: { new: element }, Scrollbar: { vertical: element },
    InputState: { new: () => input }, theme: () => ({}), spaces: () => spaces,
    props: () => ({ overlay: "dialog", ...props }), closeOverlay: (id: string) => closed.push(id),
    run: (name: string, args: any) => ran.push([name, args]),
    ask: async (name: string, args: any) => { asked.push([name, args]); const a = answers[name]; return typeof a === "function" ? a(args) : a; },
  };
  const Worktree = new Function(...Object.keys(globals), `${source}; return Worktree;`)(...Object.values(globals));
  const worktree = new Worktree();
  let pending = Promise.resolve();
  const cx: any = { notify() {}, stop_propagation() {}, timer: { after() {} }, focus_handle: () => ({ focus() {} }), spawn: (task: any) => { pending = task(cx); } };
  worktree.init({}, cx);
  return {
    worktree, asked, ran, closed, ready: () => pending, text: () => textOf(worktree.render({}).node), rows: () => rowsOf(worktree.render({}).node),
    // A field says that it was submitted, and the key goes on to the dialog too.
    enter: async () => { worktree.key({ key: "enter" }, cx); if (props.action !== "remove") heard.submit?.({}, cx); await pending; },
  };
}

// What a check says of its space: nothing ends.
const closes = { named: [], says: [], plan: "1" }, yes = { confirmed: true, plan: "1", named: [] };
const repo = (more = {}) => ({ repo: "shop", main: "/home/me/shop", folder: "/home/me/shop", linked: false, home: "/home/me", directory: "/home/me/.apollo/worktrees", worktrees: [], ...more });
const tree = repo({ folder: "/home/me/trees/topic", linked: true });

test("the open list shows which checkouts have a space, and goes there or makes one", async () => {
  const worktrees = [
    { path: "/home/me/shop", branch: "main", main: true, committed: 5, space: null },
    { path: "/home/me/trees/a", branch: "a", main: false, committed: 5, space: "has" },
    { path: "/home/me/trees/b", branch: null, main: false, committed: 0, space: null },
  ];
  for (const machine of [null, "devbox"]) {
    const d = dialog({ space: "s", action: "open" }, { "worktree.list": repo({ worktrees }) }, [{ id: "s", machine }]);
    await d.ready();
    expect(d.asked).toEqual([["worktree.list", { space: "s", folder: undefined, machine: machine ?? "" }]]);
    const rows = d.rows().map(textOf);
    expect(rows).toHaveLength(3);
    expect(rows[0]).toContain("main checkout");
    expect(rows[0]).toContain("~/shop");
    expect(rows.map(row => row.includes(" open "))).toEqual([false, true, false]);
    expect(rows[2]).toContain("detached");
    expect(d.text()).toContain("3 checkouts");
    for (const c of worktrees) d.worktree.open(c);
    d.worktree.open(undefined);
    expect(d.ran).toEqual([
      ["space.new", { folder: "/home/me/shop", machine: machine ?? "" }],
      ["space.select", { id: "has" }],
      ["space.new", { folder: "/home/me/trees/b", machine: machine ?? "" }],
    ]);
  }
});

test("Enter in the open list goes to the row it is on, and never makes a checkout", async () => {
  const worktrees = [{ path: "/home/me/trees/a", branch: "a", main: false, committed: 5, space: "has" }];
  for (const [text, ran] of [["a", [["space.select", { id: "has" }]]], ["nowhere", []]] as const) {
    const d = dialog({ space: "s", action: "open" }, { "worktree.list": repo({ worktrees }), "worktree.new": { path: "/x" } });
    await d.ready();
    d.worktree.text = text;
    await d.enter();
    expect(d.ran).toEqual(ran as any);
    expect(d.asked.map(([name]) => name)).toEqual(["worktree.list"]);
    expect(d.closed).toHaveLength(ran.length);
  }
  const d = dialog({ space: "s", action: "open", branch: "topic" }, { "worktree.list": repo({ worktrees }), "worktree.new": { path: "/x" } });
  await d.ready();
  expect(d.asked).toHaveLength(1);
});

test("a new worktree is made in the repository that was shown, on its machine", async () => {
  for (const [given, machine] of [[{ space: "s" }, null], [{ space: "s" }, "devbox"], [{ folder: "/home/me/shop/src", machine: "devbox" }, "devbox"]] as const) {
    const d = dialog({ ...given, action: "new", tab: "one", argv: ["claude"] }, { "worktree.list": repo(), "worktree.new": { path: "/x", branch: "topic" } }, [{ id: "s", machine }]);
    await d.ready();
    expect(d.text()).toContain("~/.apollo/worktrees/shop/");
    await d.enter();
    expect(d.text()).toContain("Type a branch name.");
    expect(d.asked).toHaveLength(1);
    d.worktree.text = " topic ";
    await d.enter();
    expect(d.asked[1]).toEqual(["worktree.new", { branch: "topic", folder: "/home/me/shop", machine: machine ?? "", tab: "one", argv: ["claude"] }]);
    expect(d.closed).toEqual(["dialog"]);
  }
});

test("a branch in the props makes one at once, and what fails stays to read", async () => {
  const d = dialog({ space: "s", action: "new", branch: "topic" }, { "worktree.list": repo(), "worktree.new": { error: "fatal: already checked out" } });
  await d.ready();
  expect(d.asked.map(([name]) => name)).toEqual(["worktree.list", "worktree.new"]);
  expect(d.text()).toContain("already checked out");
  expect(d.closed).toEqual([]);
});

test("outside git, or with a setting that names no folder, nothing can be made", async () => {
  for (const [answer, says] of [
    [{ repo: null, folder: "/home/me/notes", home: "/home/me", directory: "/x", worktrees: [] }, "~/notes is not in a git repository."],
    [repo({ directory: null, directory_error: "worktrees.directory must be a non-empty path." }), "worktrees.directory must be"],
    [{ error: "devbox is unreachable" }, "devbox is unreachable"],
  ] as const) {
    const d = dialog({ space: "s", action: "new" }, { "worktree.list": answer });
    await d.ready();
    d.worktree.text = "topic";
    await d.enter();
    expect(d.text()).toContain(says);
    expect(d.asked).toHaveLength(1);
  }
});

test("remove leaves the main checkout alone, also with a branch in the props", async () => {
  for (const branch of [undefined, "main"]) {
    const d = dialog({ space: "s", action: "remove", branch }, { "worktree.list": repo(), "worktree.remove": { error: "This is the repository's main checkout, not a worktree." } });
    await d.ready();
    await d.enter();
    expect(d.text()).toContain("This is the repository's main checkout");
    expect(d.asked).toHaveLength(1);
    expect(d.closed).toEqual([]);
  }
});

test("remove shows what would be lost, and agrees to that alone", async () => {
  const target = { folder: tree.folder, path: tree.folder, space: "s", machine: "" };
  const loses = { uncommitted: true, commits: false, submodules: [] }, more = { uncommitted: true, commits: true, submodules: ["part"] };
  let now: any = { error: "it is still there", loses: more };
  const d = dialog({ space: "s", action: "remove" }, { "worktree.list": tree, "worktree.remove": (args: any) => args.check ? { path: tree.folder, loses, closes } : now });
  await d.ready();
  expect(d.asked[1]).toEqual(["worktree.remove", { ...target, check: true }]);
  expect(d.text()).toContain("It has uncommitted changes: they will be lost.");
  expect(d.text()).not.toContain("on no branch");
  // Something came since: it is shown, and asked for once more.
  await d.enter();
  expect(d.asked[2]).toEqual(["worktree.remove", { ...target, ...yes, force: loses }]);
  expect(d.text()).toContain("It changed since this opened.");
  expect(d.text()).toContain("It has commits that are on no branch: they will be lost.");
  expect(d.text()).toContain("Submodule part has commits that aren't pushed anywhere: they will be lost.");
  expect(d.closed).toEqual([]);
  now = { path: tree.folder, loses: more };
  await d.enter();
  expect(d.asked[3][1].force).toEqual(more);
  expect(d.closed).toEqual(["dialog"]);
});

test("remove is about the worktree that was asked for, and only a key removes it", async () => {
  const other = { path: "/srv/trees/b", branch: "b", main: false, committed: 5 }, loses = { uncommitted: true, commits: false, submodules: [] };
  const spaces = [{ id: "s", name: "Shop", machine: null }, { id: "b", name: "Bees", machine: "box" }];
  for (const [named, space] of [[{ branch: "b" }, "b"], [{ path: "/srv/trees/b/" }, "b"], [{ branch: "b" }, null]] as const) {
    const d = dialog({ space: "s", action: "remove", machine: "box", ...named }, {
      "worktree.remove": { path: other.path, branch: "b", loses, closes },
      "worktree.list": (args: any) => args.folder === other.path ? repo({ folder: other.path, linked: true, worktrees: [{ ...other, space }] }) : tree,
    }, spaces);
    await d.ready();
    expect(d.asked).toEqual([
      ["worktree.remove", { space: "s", folder: undefined, machine: "box", path: undefined, branch: undefined, ...named, check: true }],
      ["worktree.list", { folder: other.path, machine: "box" }],
    ]);
    expect(d.closed).toEqual([]);
    expect(d.text()).toContain(`Remove worktree ${space ? "Bees" : ""}?`);
    expect(d.text()).toContain("/srv/trees/b. The branch stays.");
    expect(d.text()).toContain("It has uncommitted changes");
    await d.enter();
    // With no space there now, one that comes meanwhile is not closed.
    expect(d.asked[2]).toEqual(["worktree.remove", { folder: other.path, path: other.path, space: space ?? "", machine: "box", ...yes, force: loses }]);
    expect(d.closed).toEqual(["dialog"]);
  }
  for (const branch of ["gone", ""]) {
    const d = dialog({ space: "s", action: "remove", branch }, { "worktree.list": tree, "worktree.remove": { error: "No worktree of shop has the branch." } });
    await d.ready();
    await d.enter();
    expect(d.text()).toContain("No worktree of shop has the branch.");
    expect(d.asked).toHaveLength(1);
  }
});

test("why a worktree can't be removed shows on Enter", async () => {
  const d = dialog({ space: "s", action: "remove" }, { "worktree.list": tree, "worktree.remove": { error: "This worktree is locked: Réservé" } });
  await d.ready();
  expect(d.text()).not.toContain("locked");
  await d.enter();
  expect(d.text()).toContain("This worktree is locked: Réservé");
  expect(d.closed).toEqual([]);
});

test("a space that was named with the folder is the one that closes, or nothing is removed", async () => {
  // The worktree is shown by another space now, or by none.
  const other = { path: "/srv/trees/b", branch: "b", main: false, committed: 5 }, loses = { uncommitted: false, commits: false, submodules: [] };
  const spaces = [{ id: "s", name: "Shop", machine: null }, { id: "b", name: "Bees", machine: null }];
  const says = "Nothing was removed: b is in this worktree now. Ask again for that one.";
  for (const [space, now] of [["s", "b"], ["gone", "b"], ["s", null]] as const) for (const named of [{ path: other.path }, { branch: "b" }]) {
    const d = dialog({ space, folder: "/srv/trees/b", action: "remove", ...named }, {
      "worktree.remove": (args: any) => args.check ? { path: other.path, branch: "b", loses, closes } : now && args.space !== now ? { error: says } : { path: other.path },
      "worktree.list": repo({ folder: other.path, linked: true, worktrees: [{ ...other, space: now }] }),
    }, spaces);
    await d.ready();
    expect(d.text()).toContain(space === "s" ? "Remove worktree Shop?" : "Remove worktree ?");
    await d.enter();
    expect(d.asked[2]).toEqual(["worktree.remove", { folder: other.path, path: other.path, space, machine: "", ...yes, force: loses }]);
    if (now) expect(d.text()).toContain(says);
    expect(d.closed).toEqual(now ? [] : ["dialog"]);
  }
});

test("remove agrees to nothing while it can't say what ends", async () => {
  const says = ["Nothing was closed: it shows a program of devbox, which could not be read yet."], loses = { uncommitted: false, commits: false, submodules: [] };
  let closes: any = { named: [], says };
  const d = dialog({ space: "s", action: "remove" }, { "worktree.list": tree, "worktree.remove": (args: any) => args.check ? { path: tree.folder, loses, closes } : { path: tree.folder } });
  await d.ready();
  expect(d.text()).toContain(says[0]);
  await d.enter();
  expect([d.asked.some(([, args]) => args.confirmed), d.closed]).toEqual([false, []]);
  // Its machine was read: first what ends is shown.
  closes = { named: ["t1"], plan: "3", says: ["These end now: Claude"] };
  await d.enter();
  expect(d.asked.some(([, args]) => args.confirmed)).toBe(false);
  expect(d.text()).toContain("These end now: Claude");
  await d.enter();
  expect(d.asked.at(-1)![1]).toMatchObject({ confirmed: true, plan: "3", named: ["t1"] });
  expect(d.closed).toEqual(["dialog"]);
});

test("remove shows what ends after a check that failed, before it takes a yes", async () => {
  let check: any = { error: "This worktree is locked" };
  const d = dialog({ space: "s", action: "remove" }, { "worktree.list": tree, "worktree.remove": (args: any) => args.check ? check : { path: tree.folder } });
  await d.ready();
  await d.enter();
  expect(d.text()).toContain("This worktree is locked");
  // Somebody unlocked it. An agent runs there, and nobody was told.
  check = { path: tree.folder, loses: {}, closes: { named: ["t1"], plan: "7", says: ["These end now: Claude"] } };
  await d.enter();
  expect(d.asked.some(([, args]) => args.confirmed)).toBe(false);
  expect(d.text()).toContain("These end now: Claude");
  await d.enter();
  expect(d.asked.at(-1)![1]).toMatchObject({ confirmed: true, plan: "7", named: ["t1"] });
  expect(d.closed).toEqual(["dialog"]);
});
