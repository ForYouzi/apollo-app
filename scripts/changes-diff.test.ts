import { describe, expect, test } from "bun:test";
import { buildRows, codeSides, colorLines, follow, language, mergeRuns, newFile, order, pairMarks, parseFile, splitDiff } from "../defaults/mods/changes/diff.js";

const parseDiff = (text: string) => splitDiff(text).map(parseFile);

const DIFF = `diff --git a/src/a.rs b/src/a.rs
index 1..2 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -3,4 +3,5 @@ fn main() {
 one
-let total = add(price, tax);
+let total = add(price, tax, tip);
+two
 three
 four
@@ -40,3 +41,2 @@
 x
-gone
 y
\\ No newline at end of file
diff --git a/b c.txt b/b c.txt
old mode 100644
new mode 100755
diff --git a/pic.png b/pic.png
index 3..4 100644
Binary files a/pic.png and b/pic.png differ
diff --git "a/q\\"\\303\\244.txt" "b/q\\"\\303\\244.txt"
new file mode 100644
--- /dev/null
+++ "b/q\\"\\303\\244.txt"
@@ -0,0 +1 @@
+\thi\r
`;
const lines = (file: any) => file.hunks.flatMap((h: any) => h.lines);
const rows = (files: any[], view = {}) => buildRows(files, { folded: () => false, opened: () => false, ...view });

describe("reading git's diff", () => {
  const files = parseDiff(DIFF);
  test("finds each file, with its real name and what git says when there is no text", () => {
    expect(files.map((f: any) => [f.path, f.binary, f.hunks.length])).toEqual([["src/a.rs", false, 2], ["b c.txt", false, 0], ["pic.png", true, 0], ['q"ä.txt', false, 1]]);
  });
  test("numbers lines on both sides and keeps what was typed", () => {
    expect(lines(files[0]).map((l: any) => [l.kind, l.old, l.next])).toEqual([[" ", 3, 3], ["-", 4, undefined], ["+", undefined, 4], ["+", undefined, 5], [" ", 5, 6], [" ", 6, 7], [" ", 40, 41], ["-", 41, undefined], [" ", 42, 42]]);
    expect(lines(files[0]).at(-1).noNewline).toBe(true);
    const [tab] = lines(files[3]);
    expect([tab.text, tab.raw]).toEqual(["    hi", "\thi"]);
  });
  test("a file's mark changes with its diff only", () => {
    const again = parseDiff(DIFF), edited = parseDiff(DIFF.replace("index 1..2", "index 1..9"));
    expect(again[0].hash).toBe(files[0].hash);
    expect(edited[0].hash).not.toBe(files[0].hash);
    expect(edited[3].hash).toBe(files[3].hash);
  });
  test("a line that starts like a header is still a line", () => {
    const [file] = parseDiff("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n--- a/y\n+++ b/y\n same\n");
    expect(lines(file).map((l: any) => l.kind + l.text)).toEqual(["--- a/y", "+++ b/y", " same"]);
  });
  test("an untracked file is all added, however it ends", () => {
    expect(lines(newFile("n", "a\nb\n")).map((l: any) => [l.kind, l.next, l.text])).toEqual([["+", 1, "a"], ["+", 2, "b"]]);
    expect(lines(newFile("n", "a")).at(-1).noNewline).toBe(true);
    expect(newFile("n", "").hunks).toEqual([]);
  });
});

describe("changed words", () => {
  const marks = (removed: string[], added: string[]) => {
    const [r, a] = pairMarks(removed, added);
    const cut = (texts: string[], all: number[][][]) => texts.map((t, i) => all[i]?.map(([s, e]) => t.slice(s, e)));
    return [cut(removed, r), cut(added, a)];
  };
  test("only what changed is marked", () => {
    expect(marks(["let total = add(price, tax);"], ["let total = add(price, tax, tip);"])).toEqual([[[]], [[", tip"]]]);
    expect(marks(["foo(bar)"], ["foo(baz)"])).toEqual([[["bar"]], [["baz"]]]);
  });
  test("a line pairs with the first added one that is close enough", () => {
    expect(marks(["return price;"], ["// a new comment, nothing alike", "return prices;"])).toEqual([[["price"]], [undefined, ["prices"]]]);
    expect(marks(["alpha beta"], ["1234 5678 90"])).toEqual([[undefined], [undefined]]);
  });
  test("works on wide text, whole words, and gives up on huge lines", () => {
    expect(marks(["价格 是 十 元"], ["价格 是 九 元"])).toEqual([[["十"]], [["九"]]]);
    expect(marks(["say 👩‍👩‍👧 hi there"], ["say 👍 hi there"])[1][0]?.join("")).toContain("👍");
    expect(marks(["x".repeat(3000)], ["x".repeat(2999) + "y"])).toEqual([[undefined], [undefined]]);
  });
  test("a changed line ending is shown", () => {
    const [file] = parseDiff("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-same\r\n+same\n");
    expect(lines(file).map((l: any) => l.text)).toEqual(["same␍", "same"]);
  });
  test("stays quick when a whole file was rewritten", () => {
    const text = (n: number, word: string) => Array.from({ length: n }, (_, i) => `const ${word}${i} = compute(${i}, "${word}") + ${i * 3};`);
    const at = performance.now();
    pairMarks(text(1500, "a"), text(1500, "b"));
    expect(performance.now() - at).toBeLessThan(500);
  });
});

describe("rows", () => {
  const files = parseDiff(DIFF);
  test("headers, lines, gaps and notes, each with its own lasting key", () => {
    const all = rows(files);
    expect(all.slice(0, 9).map((r: any) => r.type)).toEqual(["file", "gap", "line", "line", "line", "line", "line", "line", "gap"]);
    expect(all.filter((r: any) => r.type === "gap").map((r: any) => [r.from, r.to])).toEqual([[1, 2], [8, 40]]);
    expect(all.filter((r: any) => r.type === "note").map((r: any) => r.text)).toEqual(["No newline at end of file", "Only the file's mode changed", "Binary file"]);
    expect(new Set(all.map((r: any) => r.key)).size).toBe(all.length);
  });
  test("the end of a file can hide more, but not after a last line without a newline", () => {
    const [file] = parseDiff("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,4 +1,4 @@\n-a\n+b\n c\n d\n e\n");
    expect(rows([file]).at(-1)).toMatchObject({ type: "gap", from: 5, to: null });
    expect(rows([files[0]]).at(-1).type).toBe("note");
  });
  test("an opened gap shows the file's own lines, numbered on both sides", () => {
    const [file] = parseDiff(DIFF);
    file.full = Array.from({ length: 42 }, (_, i) => `line ${i + 1}`);
    const all = rows([file], { opened: (_: any, from: number) => from === 8 });
    const first = all.find((r: any) => r.line?.next === 8);
    expect(first.line).toMatchObject({ kind: " ", old: 7, next: 8, text: "line 8" });
    expect(all.some((r: any) => r.type === "gap" && r.from === 8)).toBe(false);
  });
  test("a folded file is only its header", () => {
    expect(rows(files, { folded: (f: any) => f.path === "src/a.rs" }).slice(0, 2).map((r: any) => [r.type, r.file.path])).toEqual([["file", "src/a.rs"], ["file", "b c.txt"]]);
  });
  test("extra rows follow the line they belong to", () => {
    const all = rows([files[0]], { after: (_: any, line: any) => !line ? [{ key: "c0", type: "comment" }] : line.next === 5 ? [{ key: "c1", type: "comment" }] : [] });
    expect(all[all.findIndex((r: any) => r.key === "c1") - 1].line.text).toBe("two");
    expect(all.slice(0, 2).map((r: any) => r.type)).toEqual(["file", "comment"]);
  });
});

describe("keeping your place", () => {
  const before = rows(parseDiff(DIFF)), at = (all: any[], text: string) => all.findIndex((r: any) => r.line?.text === text);
  test("a line is found again after lines were added above it", () => {
    const after = rows(parseDiff(DIFF.replace("+two\n", "+two\n+2b\n+2c\n").replace("+3,5", "+3,7").replace("+41,2", "+43,2")));
    expect(after[follow(before, at(before, "y"), after)].line.text).toBe("y");
  });
  test("when the line is gone the nearest earlier row takes over", () => {
    const after = rows(parseDiff(DIFF.replace("+two\n", "").replace("+3,5", "+3,4")));
    expect(after[follow(before, at(before, "two"), after)].line.text).toBe("let total = add(price, tax, tip);");
    expect(follow(before, 5, [])).toBe(0);
  });
});

test("syntax colors go back to the lines they came from, beside the word marks", () => {
  const [file] = parseDiff(DIFF);
  const sides = codeSides(file);
  expect(sides).toEqual(["one\nlet total = add(price, tax, tip);\ntwo\nthree\nfour", "one\nlet total = add(price, tax);\nthree\nfour", "x\ny", "x\ngone\ny"]);
  colorLines(file, [[[0, 3, "comment"], [4, 7, "keyword"], [42, 47, "string"]], [[4, 7, "keyword"]], [], []]);
  const [one, removed, added, two, three] = lines(file);
  expect([one.syntax, removed.syntax, added.syntax, two.syntax, three.syntax]).toEqual([[[0, 3, "comment"]], [[0, 3, "keyword"]], [[0, 3, "keyword"]], [], [[0, 5, "string"]]]);
  expect(mergeRuns([[0, 4, "keyword"], [6, 9, "string"]], [[2, 7]])).toEqual([[0, 2, "keyword", false], [2, 4, "keyword", true], [4, 6, null, true], [6, 7, "string", true], [7, 9, "string", false]]);
});

test("source comes before tests, prose after them, and generated files last; languages are known by name", () => {
  const sort = (paths: string[]) => paths.sort(order);
  expect(sort(["Cargo.lock", "tests/a.rs", "src/z.rs", "src/b.test.ts", "a.md", "dist/x.min.js"])).toEqual(["src/z.rs", "src/b.test.ts", "tests/a.rs", "a.md", "Cargo.lock", "dist/x.min.js"]);
  expect(["a.tsx", "b.rs", "Makefile", "c.toml", "d"].map(language)).toEqual(["js", "rs", "Makefile", "yaml", ""]);
});
