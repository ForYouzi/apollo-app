import { expect, test } from "bun:test";
import { buildRows, changeOf, findIn, overlay, parseFile, patchOf, rangesOf, splitDiff } from "../defaults/mods/changes/diff.js";
import { newComment, placeComments } from "../defaults/mods/changes/review.js";
import { contrast, over, paint } from "../defaults/mods/changes/paint.js";

const parseDiff = (text: string) => splitDiff(text).map(parseFile);
const id = (c: string) => c.repeat(40);
const file = (body: string, from = 10) => parseDiff(`diff --git a/a.js b/a.js\nindex ${id("1")}..${id("2")} 100644\n--- a/a.js\n+++ b/a.js\n@@ -${from},9 +${from},9 @@\n${body}`)[0];
const none = { folded: () => false, opened: () => false };

test("every place a text stands in is a result; a capital makes it exact", () => {
  const a = file(" cart cart\n-old Cart\n+new cart\n");
  expect(findIn([a], "cart").map((h) => [h.line.text, h.at])).toEqual([["cart cart", 0], ["cart cart", 5], ["old Cart", 4], ["new cart", 4]]);
  expect(findIn([a], "Cart").map((h) => h.line.text)).toEqual(["old Cart"]);
  expect(findIn([a], "")).toEqual([]);
  expect(overlay([[0, 6, { color: "a" }]], [[4, 8]], { background: "b" })).toEqual([[0, 4, { color: "a" }], [4, 6, { color: "a", background: "b" }], [6, 8, { background: "b" }]]);
});

test("a letter that gets longer when lowered hides nothing after it, and a line full of results is quick", () => {
  expect(findIn([file(" İ needle\n")], "needle").map((h) => h.at)).toEqual([2]);
  const long = "a".repeat(10000), from = performance.now();
  expect(overlay([[0, 5, { color: "a" }]], rangesOf(long, "a"), { background: "b" })).toHaveLength(10000);
  expect(performance.now() - from).toBeLessThan(60);
});

test("one change is all its lines, and its patch has only those", () => {
  const a = file(" a\n-b\n-c\n+B\n d\n+e\n f\n"), b = a.hunks[0].lines[2];
  expect(changeOf(a, b).map((l: any) => l.kind + l.text)).toEqual(["-b", "-c", "+B"]);
  expect(changeOf(a, a.hunks[0].lines[0])).toEqual([]);
  expect(patchOf(a, b)!.split("\n").slice(3)).toEqual(["@@ -10,6 +10,5 @@", " a", "-b", "-c", "+B", " d", " e", " f", ""]);
  // A character git could not read would come back as another one.
  const odd = file(" a\n-\ufffd\n+b\n");
  expect(patchOf(odd, odd.hunks[0].lines[1])).toBe(null);
});

test("side by side pairs what was removed with what was added, and finds both by name", () => {
  const rows = buildRows([file(" a\n-b\n-c\n+B\n d\n")], { ...none, split: true }).filter((r) => r.type === "line");
  expect(rows.map((r) => [r.key, r.also, r.left?.text, r.right?.text])).toEqual([["n10:a.js", undefined, "a", "a"], ["n11:a.js", "o11:a.js", "b", "B"], ["o12:a.js", undefined, "c", undefined], ["n12:a.js", undefined, "d", "d"]]);
});

test("a comment on a line that is folded away stands by its fold", () => {
  const first = file(" a\n+b\n c\n", 10), comment = newComment(first, first.hunks[0].lines[2], "?", "c"), later = file(" x\n+y\n z\n", 100);
  const placed = placeComments([later], [comment]).get("a.js")!;
  expect([...placed.keys()]).toEqual(["?"]);
  const seen: unknown[] = [];
  buildRows([later], { ...none, after: (_f: unknown, line: unknown, hidden: unknown) => { if (hidden) seen.push(hidden); return []; } });
  expect(seen).toEqual([[1, 99], [1, Infinity]]);
});

test("line numbers can be read on every kind of line, light and dark", () => {
  for (const [under, theme] of [["#ffffff", { foreground: "#25272c", muted: "#69696a", ansi1: "#c62a2a", ansi2: "#1a7f37" }], ["#141617", { foreground: "#cfbc97", muted: "#928374", ansi1: "#fb4934", ansi2: "#b8bb26" }]] as const) {
    const colors = paint(theme, under) as any;
    for (const kind of [" ", "+", "-"]) expect(contrast(colors[kind].number, colors[kind].line ? over(colors[kind].line, under) : under)).toBeGreaterThanOrEqual(4.5);
  }
});
