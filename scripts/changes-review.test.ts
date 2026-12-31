import { describe, expect, test } from "bun:test";
import { newFile, parseFile, splitDiff } from "../defaults/mods/changes/diff.js";
import { agentsFor, follow, isViewed, lineId, message, newComment, placeComments, question, whereNow, prune, readReview, reviewKey, wasViewed } from "../defaults/mods/changes/review.js";

const parseDiff = (text: string) => splitDiff(text).map(parseFile);
const diff = (body: string, start = 10) => parseDiff(`diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -${start},9 +${start},9 @@\n${body}`)[0];
const lines = (file: any) => file.hunks.flatMap((h: any) => h.lines);
const at = (file: any, text: string) => lines(file).find((l: any) => l.text === text);

test("a review belongs to one repository on one machine", () => {
  expect(new Set([reviewKey(null, "/r"), reviewKey("vps", "/r"), reviewKey(null, "/r2")]).size).toBe(3);
});

test("what was saved is read back; anything else is an empty review", () => {
  for (const bad of [undefined, null, "x", 3, [], { viewed: 3, comments: "x" }, { comments: [null, { id: 1 }] }]) expect(readReview(bad)).toEqual({ viewed: {}, branch: {}, comments: [], seen: null });
  const file = diff(" a\n+b\n c\n d\n"), saved = { viewed: { "a.rs": file.hash }, comments: [newComment(file, at(file, "b"), "why?", "c1")] };
  expect(readReview(JSON.parse(JSON.stringify(saved)))).toEqual({ ...saved, branch: {}, seen: null, viewed: {} });
  const full = { ...saved, viewed: { "a.rs": "100644,1a..100644,2b" }, branch: { "a.rs": "..100644,2b" }, seen: { head: "h", at: 5, given: true, tree: "a".repeat(40) } };
  expect(readReview(JSON.parse(JSON.stringify(full)))).toEqual(full);
});

test("a viewed file is not viewed any more once its diff changes", () => {
  const file = diff(" a\n+b\n c\n"), edited = diff(" a\n+B\n c\n"), review = { viewed: { "a.rs": file.hash }, comments: [] };
  expect([isViewed(review, file), wasViewed(review, file)]).toEqual([true, false]);
  expect([isViewed(review, edited), wasViewed(review, edited)]).toEqual([false, true]);
  expect([isViewed(review, newFile("n", "a")), wasViewed(review, newFile("n", "a"))]).toEqual([false, false]);
});

describe("comments stay on their line", () => {
  const file = diff(" a\n-old\n+new\n }\n x\n }\n");
  const place = (files: any[], comments: any[]) => placeComments(files, comments).get("a.rs");
  test("added, removed and unchanged lines", () => {
    const comments = ["new", "old", "x"].map((t, i) => newComment(file, at(file, t), t, `c${i}`));
    expect(comments.map((c) => [c.side, c.line])).toEqual([["n", 11], ["o", 11], ["n", 13]]);
    const placed = place([file], comments);
    for (const [i, t] of ["new", "old", "x"].entries()) expect(placed.get(lineId(at(file, t)))).toMatchObject([{ comment: comments[i], line: at(file, t), changed: false }]);
  });
  test("follows a line that moved, choosing the nearest of several alike", () => {
    const last = lines(file).at(-1), moved = diff(" a\n+1\n+2\n-old\n+new\n }\n x\n }\n");
    const placed = place([moved], [newComment(file, last, "?", "c")]);
    expect([...placed.keys()]).toEqual([lineId(lines(moved).at(-1))]);
  });
  test("says so when the line's text is gone, and stays near it", () => {
    const edited = diff(" a\n-old\n+newer\n }\n x\n }\n"), placed = place([edited], [newComment(file, at(file, "new"), "?", "c")]);
    expect(placed.get(lineId(at(edited, "newer")))).toMatchObject([{ changed: true }]);
  });
  test("a comment on code outside the diff is not called changed while that code is hidden", () => {
    const open = { ...file, full: Array.from({ length: 400 }, (_, i) => i === 399 ? "far" : ""), opened: [[300, Infinity]] };
    const hidden = newComment(open, { kind: " ", old: 400, next: 400, text: "far" }, "?", "c");
    const [[found]] = [...place([file], [hidden]).values()];
    expect(found.changed).toBe(false);
    expect([...place([open], [hidden]).keys()]).toEqual(["n400"]);
    // It follows its text there too, and says so when that is gone.
    expect([...place([{ ...open, full: ["", ...open.full] }], [hidden]).keys()]).toEqual(["n401"]);
    expect([...place([{ ...open, full: open.full.map(() => "") }], [hidden]).values()][0][0].changed).toBe(true);
  });
  test("nor one on code that a later diff no longer shows", () => {
    const comment = newComment(file, at(file, "x"), "?", "c"), later = diff(" q\n+r\n s\n", 200);
    expect([...place([later], [comment]).values()].flat()[0]).toMatchObject({ changed: false, hidden: true, at: 13 });
    // Shown, and different: that is a change.
    const edited = diff(" a\n-old\n+new\n }\n+y\n }\n");
    expect([...place([edited], [comment]).values()].flat()[0]).toMatchObject({ changed: true, hidden: false });
  });
  // As git's `diff -U0` of the two contents says it: [start, count, start, count] of each change.
  const id = "100644,aa", known = { ...file, id }, on = (text: string) => newComment(known, at(known, text), "?", "c");
  const judged = (comment: any, moves: any, more: any = {}) => [...placeComments(more.files ?? [], [{ ...comment, given: { to: "Claude", at: 1 } }], new Map([["a.rs", { id: "100644,bb", lines: null, moves: new Map([[id, moves]]), ...more.now }]])).get("a.rs")!.values()].flat()[0] as any;
  test("git says whether the code a comment was given on changed, the same in every view", () => {
    for (const files of [[], [known], [diff(" q\n+r\n s\n", 200)]]) {
      expect(judged(on("x"), [[1, 0, 2, 3]], { files })).toMatchObject({ changed: false, at: 16 });
      expect(judged(on("x"), [[13, 1, 13, 1]], { files })).toMatchObject({ changed: true });
      expect(judged(on("x"), [[12, 1, 12, 2], [14, 1, 15, 1]], { files })).toMatchObject({ changed: false, at: 14 });
      // A removed line: something came in its place, or the code around it was left alone.
      expect(judged(on("old"), [[40, 0, 41, 1]], { files })).toMatchObject({ changed: false });
      expect(judged(on("old"), [[11, 1, 11, 2]], { files })).toMatchObject({ changed: true });
    }
    // The very same content; a file that is gone; and one git has no lines for: then nothing is claimed.
    expect(judged(on("x"), null, { now: { id } }).changed).toBe(false);
    expect(judged(on("x"), null, { now: { id: "" } }).changed).toBe(true);
    expect(judged(on("x"), null).changed).toBe(null);
    expect(judged({ ...on("x"), spot: undefined }, null, { now: { id: "100644,bb", lines: Array(14).fill("x") } }).changed).toBe(null);
  });
  test("a line removed for good keeps the place it was at", () => {
    const only = { ...diff(" a\n-old\n b\n"), id }, comment = newComment(only, at(only, "old"), "?", "c");
    expect(comment.spot).toEqual({ id, from: 11, to: 10 });
    expect([follow(comment.spot, [[10, 0, 11, 1]]).touched, follow(comment.spot, [[10, 2, 10, 2]]).touched, follow(comment.spot, [[3, 1, 3, 4]])]).toEqual([true, true, { from: 14, to: 13, touched: false }]);
    const top = { ...diff("-old\n b\n", 1), id }; expect(newComment(top, at(top, "old"), "?", "c").spot).toEqual({ id, from: 1, to: 0 });
  });
  test("one given is judged from then on by the content it was given on", () => {
    const comment = on("new"), now = new Map([["a.rs", { id: "100644,bb", lines: null, moves: new Map([[id, [[2, 0, 3, 1]]]]) }]]);
    expect(whereNow([known], [comment], now as any)[0]).toMatchObject({ line: 12, changed: false, spot: { id: "100644,bb", from: 12, to: 12 } });
    // Written on what is on screen, before the next scan; and on something nobody can find any more.
    expect(whereNow([known], [comment], new Map())[0].spot).toEqual(comment.spot);
    expect(whereNow([known], [comment], new Map([["a.rs", { id: "100644,bb", lines: null, moves: new Map([[id, null]]) }]]) as any)[0].spot).toBe(undefined);
  });
  test("a long line that changed only near its end has changed", () => {
    const long = (end: string) => diff(` a\n+${"x".repeat(600)}${end}\n c\n`), before = long("old");
    expect([...place([long("new")], [newComment(before, lines(before)[1], "?", "c")]).values()][0][0].changed).toBe(true);
  });
  test("what the agent is told is where the line is now", () => {
    const edited = diff(" a\n+1\n+2\n-old\n+new\n }\n x\n }\n"), gone = newComment(file, at(file, "x"), "why", "g");
    const told = whereNow([edited], [newComment(file, at(file, "new"), "?", "c"), { ...gone, text: "y", code: "y" }]);
    expect(told.map((c: any) => [c.line, c.changed])).toEqual([[13, false], [13, true]]);
    expect(message(told)).toContain("a.rs:13 (changed since)\n> y");
  });
  test("the agent is told the original line while the code it is on is hidden", () => {
    const hidden = newComment(file, { kind: " ", old: 2, next: 2, text: "far" }, "fix", "c");
    expect(message(whereNow([diff(" a\n+b\n c\n", 97)], [hidden]))).toContain("a.rs:2\n> far\nfix");
  });
  test("the same code elsewhere is not taken for the line a comment is on", () => {
    const full = Array.from({ length: 120 }, (_, i) => `line ${i + 1}`);
    full[11] = full[96] = "return;";
    const open = { ...diff(" line 95\n line 96\n return;\n+line 98\n line 99\n", 95), full }, closed = { ...open, full: undefined };
    const hidden = newComment(open, { kind: " ", old: 12, next: 12, text: "return;" }, "fix", "c");
    Object.assign(open, { opened: [[1, Infinity]] });
    for (const file of [open, closed]) expect(message(whereNow([file], [hidden]))).toContain("a.rs:12\n> return;");
    expect([...place([open], [hidden]).keys()]).toEqual(["n12"]);
    // Three lines added above: it moved, and the one further down did not become it.
    expect(whereNow([{ ...open, full: ["", "", "", ...full] }], [hidden])[0]).toMatchObject({ line: 15, changed: false });
    // Its own line is gone, another one alike is left.
    const visible = diff(" a\n+return;\n b\n"), gone = diff(" x\n+y\n return;\n z\n");
    // The end of a hunk is not something two lines have in common.
    const end = diff(" a\n+x\n }\n"), other = diff(" p\n+q\n }\n", 50);
    expect(whereNow([other], [newComment(end, lines(end)[2], "?", "e")])[0]).toMatchObject({ line: 12, changed: false });
    expect(whereNow([gone], [newComment(visible, lines(visible)[1], "?", "v")])[0]).toMatchObject({ line: 11, changed: true });
  });
  test("one without lines, or gone from the changes, is still listed", () => {
    const binary = { ...file, hunks: [], binary: true }, comment = newComment(file, at(file, "new"), "?", "c");
    expect(place([binary], [comment]).get("")).toMatchObject([{ comment, changed: false }]);
    expect(placeComments([], [comment]).get("a.rs").get("")).toMatchObject([{ comment, changed: false }]);
  });
});

test("marks of files that are no longer changed are dropped, and given comments that are over; unsent ones stay", () => {
  const file = diff(" a\n+b\n c\n"), mine = newComment(file, at(file, "b"), "mine", "c1");
  const review = { viewed: { "a.rs": file.hash }, comments: [mine, { ...mine, id: "c2", given: { to: "Claude", at: 5 } }] };
  const full = { ...review, branch: {}, seen: null }, none = new Set<string>(), here = new Set(["a.rs"]);
  const over = () => true;
  expect(prune(full, { now: here, branch: none }, over)).toBe(full);
  // Committed: the tick goes, the comment waits until the branch is done.
  expect(prune(full, { now: none, branch: here }, over)).toEqual({ ...full, viewed: {} });
  expect(prune(full, { now: none, branch: none }, over)).toEqual({ ...full, viewed: {}, comments: [mine] });
  expect(prune(full, { now: none, branch: none })).toEqual({ ...full, viewed: {} });
  expect(prune({ ...full, seen: { head: "h", at: 0, given: true, tree: "a".repeat(40) } }, { now: here, branch: none }, over, 31 * 86400e3).seen).toBe(null);
});

test("the agent gets the place, the code and the words, in reading order", () => {
  const file = diff(" a\n-old\n+new\n }\n"), other = newFile("tests/b.rs", "\tone\n");
  const comments = [newComment(other, lines(other)[0], "Rename\nthis", "c1"), newComment(file, at(file, "new"), " Check it. ", "c2"), newComment(file, at(file, "old"), "Why?", "c3")];
  expect(message(comments)).toBe("Please address these review comments on the changes in this repository:\n\na.rs:11 (removed line)\n> old\nWhy?\n\na.rs:11\n> new\nCheck it.\n\ntests/b.rs:1\n> one\nRename\nthis");
  expect(message([newComment(file, at(file, "new"), "x", "c")])).toStartWith("Please address this review comment");
  // For an agent that is somewhere else: the paths are not those of its own folder.
  const where = { path: "/w/cart", branch: "cart" };
  expect(message(comments, where)).toStartWith("Please address these review comments on the changes in the worktree /w/cart (branch cart). The files are in that folder:\n\na.rs:11");
  expect(message(comments, { path: "/w/cart", branch: null })).toContain("in the worktree /w/cart. The files");
  expect([question(file, at(file, "new"), "new"), question(file, at(file, "new"), "new", where)]).toEqual(["About a.rs:11:\n> new\n", "In the worktree /w/cart (branch cart), about a.rs:11:\n> new\n"]);
});

describe("agents that can take comments", () => {
  const agent = (address: string, more = {}) => ({ address, status: "idle", focused: false, seq: 1, title: "t", program: { name: "Claude" }, ...more });
  const folders: Record<string, string> = { t1: "/r", t2: "/r/src", t3: "/r2", "vps/t1": "/r", t4: "/r/inner/x" };
  const terminals = Object.entries(folders).map(([address, cwd]) => ({ address, cwd }));
  const found = (list: any[], on: string | null = null, root = "/r") => agentsFor(list, terminals, { on, root }).map((a: any) => a.address);
  test("only those in this repository on this machine", () => {
    expect(found([agent("t1"), agent("t2"), agent("t3"), agent("vps/t1"), agent("t9")])).toEqual(["t1", "t2"]);
    expect(found([agent("t1"), agent("vps/t1")], "vps")).toEqual(["vps/t1"]);
  });
  test("the focused one first, then the one that changed last", () => {
    expect(found([agent("t1", { seq: 2 }), agent("t2", { seq: 9 }), agent("t4", { focused: true })])).toEqual(["t4", "t2", "t1"]);
  });
  test("those in other worktrees too, after the ones that are here, and each with its own", () => {
    const at = (root: string, roots: string[]) => agentsFor([agent("t1", { focused: true }), agent("t2"), agent("t3"), agent("t4")], terminals, { on: null, root, roots }).map((a: any) => [a.address, a.at]);
    expect(at("/r2", ["/r2", "/r"])).toEqual([["t3", "/r2"], ["t1", "/r"], ["t2", "/r"], ["t4", "/r"]]);
    // One inside another.
    expect(at("/r/inner", ["/r/inner", "/r"])).toEqual([["t4", "/r/inner"], ["t1", "/r"], ["t2", "/r"]]);
  });
  test("Windows folders match whatever their case and slashes", () => {
    expect(agentsFor([agent("w")], [{ address: "w", cwd: "C:\\Work\\App\\src" }], { on: null, root: "c:/work/app" }).length).toBe(1);
  });
});
