// Reads git's diff text and turns it into rows. Pure: no apollo or gpui-kit imports.

const TAB = 4;
const UNSEEN = /[\x00-\x08\x0b-\x1f\x7f\u202a-\u202e\u2066-\u2069]/g;
const showUnseen = (c) => c < " " ? String.fromCharCode(0x2400 + c.charCodeAt(0)) : `<U+${c.charCodeAt(0).toString(16).toUpperCase().padStart(4, "0")}>`;

// What the panel draws for a line: tabs as spaces, and characters that would hide or reorder code spelled out.
export function tidy(raw) {
  let text = raw;
  if (text.includes("\t")) {
    let at = 0;
    text = text.replace(/[^\t]*\t/g, (part) => {
      const end = at + part.length - 1;
      at = end - end % TAB + TAB;
      return part.slice(0, -1) + " ".repeat(at - end);
    });
  }
  return UNSEEN.test(text) ? (UNSEEN.lastIndex = 0, text.replace(UNSEEN, showUnseen)) : text;
}

// Git quotes a name with unusual characters: "a/q\"\303\244.txt".
export function unquote(name) {
  const bytes = [];
  const plain = { a: 7, b: 8, t: 9, n: 10, v: 11, f: 12, r: 13, '"': 34, "\\": 92 };
  for (const [, octal, escaped, text] of name.matchAll(/\\([0-7]{3})|\\(.)|([^\\]+)/gsu)) {
    if (octal) bytes.push(parseInt(octal, 8));
    else if (escaped) bytes.push(plain[escaped] ?? escaped.charCodeAt(0));
    else for (const part of encodeURIComponent(text).matchAll(/%(..)|(.)/g)) bytes.push(part[1] ? parseInt(part[1], 16) : part[2].charCodeAt(0));
  }
  try { return decodeURIComponent(bytes.map((b) => `%${b.toString(16).padStart(2, "0")}`).join("")); }
  catch { return String.fromCharCode(...bytes); }
}

// "a/NAME b/NAME": both halves are the same name, because renames are off.
function headerPath(rest) {
  if (rest.startsWith('"')) return unquote(/^"((?:[^"\\]|\\.)*)"/.exec(rest)?.[1] ?? rest).slice(2);
  return rest.slice(2, (rest.length - 1) / 2);
}

// Git writes a missing side as zeros: "" here.
const known = (id) => /^0+$/.test(id) ? "" : id;

function fingerprint(text) {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 0x01000193);
  return `${(h >>> 0).toString(16)}-${text.length}`;
}

const line = (kind, raw, old, next) => {
  const cr = raw.endsWith("\r");
  if (cr) raw = raw.slice(0, -1);
  return { kind, old, next, raw, text: tidy(raw), cr };
};

// Runs of removed lines and the added lines that took their place.
function* changes(lines) {
  for (let i = 0; i < lines.length;) {
    if (lines[i].kind === " ") { i++; continue; }
    const removed = [], added = [];
    while (lines[i]?.kind === "-") removed.push(lines[i++]);
    while (lines[i]?.kind === "+") added.push(lines[i++]);
    yield [removed, added];
  }
}

// When only the line ending changed, the two lines would look the same.
function showEndings(lines) {
  for (const [removed, added] of changes(lines)) {
    if (!removed.some((l) => l.cr) && !added.some((l) => l.cr)) continue;
    const seen = (all) => new Set(all.map((l) => `${l.cr}${l.raw}`)), before = seen(removed), after = seen(added);
    for (const l of removed) if (l.cr && after.has(`false${l.raw}`)) l.text += "␍";
    for (const l of added) if (l.cr && before.has(`false${l.raw}`)) l.text += "␍";
  }
}

export const chunkPath = (chunk) => headerPath(chunk.slice("diff --git ".length, (chunk + "\n").indexOf("\n")));

export function parseFile(chunk) {
  const all = chunk.split("\n");
  if (all.at(-1) === "") all.pop();
  let at = all.findIndex((l) => l.startsWith("@@"));
  if (at < 0) at = all.length;
  const header = all.slice(1, at), has = (start) => header.some((l) => l.startsWith(start));
  const file = {
    path: headerPath(all[0].slice("diff --git ".length)), hunks: [], hash: "", add: 0, del: 0,
    binary: has("Binary files ") || has("GIT binary patch"), fresh: has("new file mode"), gone: has("deleted file mode"), mode: has("old mode"),
  };
  // Git's own full ids name both sides, so nothing else is ever taken for them. Only a mode
  // change has none.
  const ids = /^index ([0-9a-f]+)\.\.([0-9a-f]+)/.exec(header.find((l) => l.startsWith("index ")) ?? "");
  const modes = header.filter((l) => /^(old|new) mode /.test(l)).map((l) => l.split(" ").pop()).join("-");
  if (ids) { file.old = known(ids[1]); file.id = known(ids[2]); }
  file.hash = ids ? `${file.old}..${file.id}${modes && ` ${modes}`}` : modes ? `mode ${modes}` : fingerprint(chunk);
  // What a patch of one change of it needs.
  file.head = [all[0], ...header.filter((l) => /^(---|\+\+\+) /.test(l))];
  let hunk, old = 0, next = 0;
  for (; at < all.length; at++) {
    const l = all[at], start = /^@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(l);
    if (start) {
      old = +start[1]; next = +start[2];
      file.hunks.push(hunk = { lines: [] });
      continue;
    }
    const kind = l[0] ?? " ", raw = l.slice(1);
    if (kind === "-") { hunk.lines.push(line(kind, raw, old++, undefined)); file.del++; }
    else if (kind === "+") { hunk.lines.push(line(kind, raw, undefined, next++)); file.add++; }
    else if (kind === " ") hunk.lines.push(line(kind, raw, old++, next++));
    else if (kind === "\\" && hunk.lines.length) hunk.lines.at(-1).noNewline = true;
  }
  for (const h of file.hunks) showEndings(h.lines);
  return file;
}

// A line inside a hunk starts with " ", "+", "-" or "\", so this never cuts one.
export const splitDiff = (text) => text.split(/^(?=diff --git )/m).filter((chunk) => chunk.startsWith("diff --git "));
export const parseDiff = (text) => splitDiff(text).map(parseFile);

// An untracked file: everything is added.
export function newFile(path, text, id) {
  const file = { path, hunks: [], ...id && { old: "", id }, hash: id ? `..${id}` : fingerprint(text), add: 0, del: 0, binary: text.includes("\0"), fresh: true, gone: false, mode: false };
  if (file.binary || !text) return file;
  const all = text.split("\n"), ended = all.at(-1) === "";
  if (ended) all.pop();
  const lines = all.map((l, i) => line("+", l, undefined, i + 1));
  if (!ended) lines.at(-1).noNewline = true;
  file.hunks.push({ lines });
  file.add = lines.length;
  return file;
}

// A file git describes twice (removed, then written again or turned into a link): one change, old text to new.
export function replaced(before, after) {
  const text = (file) => file.hunks.flatMap((h) => h.lines), lines = [...text(before), ...text(after)];
  return { ...after, old: before.old, fresh: false, gone: false, head: undefined, hash: before.old && after.id ? `${before.old}..${after.id}` : `${before.hash} ${after.hash}`, add: before.add + after.add, del: before.del + after.del, hunks: lines.length ? [{ lines }] : [] };
}

// Words, spaces, whole emoji, and every other character by itself.
const WORDS = /[\p{L}\p{N}\p{M}_]+|\s+|\p{Extended_Pictographic}[\ufe0f\u{1f3fb}-\u{1f3ff}]*(?:\u200d\p{Extended_Pictographic}[\ufe0f\u{1f3fb}-\u{1f3ff}]*)*|./gsu;
const LONG = 2000, ALIKE = 0.6;
// shortcut: how many line pairs one change compares. Beyond it lines stay unmarked, not wrong.
const COMPARISONS = 4000;

function words(text) {
  const all = text.match(WORDS) ?? [], count = new Map();
  let weight = 0;
  for (const w of all) {
    const size = w.trim().length;
    if (!size) continue;
    weight += size;
    count.set(w, (count.get(w) ?? 0) + size);
  }
  return { all, count, weight };
}

// The least the two lines can differ by, without looking at the order of their words.
function leastApart(a, b) {
  let shared = 0;
  for (const [w, size] of a.count) shared += Math.min(size, b.count.get(w) ?? 0);
  const total = a.weight + b.weight;
  return total ? (total - 2 * shared) / total : 0;
}

// Which words of each line the other does not have, by longest common subsequence.
function changedWords(a, b) {
  let start = 0, endA = a.length, endB = b.length;
  while (start < endA && start < endB && a[start] === b[start]) start++;
  while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) { endA--; endB--; }
  const n = endA - start, m = endB - start, inA = new Set(), inB = new Set();
  const table = n * m > 200000 ? null : new Uint16Array((n + 1) * (m + 1));
  if (table) {
    for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) {
      table[i * (m + 1) + j] = a[start + i] === b[start + j] ? table[(i + 1) * (m + 1) + j + 1] + 1
        : Math.max(table[(i + 1) * (m + 1) + j], table[i * (m + 1) + j + 1]);
    }
  }
  let i = 0, j = 0;
  while (i < n || j < m) {
    if (table && i < n && j < m && a[start + i] === b[start + j]) { i++; j++; }
    else if (j >= m || (i < n && (!table || table[(i + 1) * (m + 1) + j] >= table[i * (m + 1) + j + 1]))) inA.add(start + i++);
    else inB.add(start + j++);
  }
  return [inA, inB];
}

function ranges(all, changed) {
  const out = [];
  let at = 0;
  for (const [i, w] of all.entries()) {
    if (changed.has(i)) {
      if (out.at(-1)?.[1] === at) out.at(-1)[1] = at + w.length;
      else out.push([at, at + w.length]);
    }
    at += w.length;
  }
  return out;
}

const changedWeight = (all, changed) => [...changed].reduce((sum, i) => sum + all[i].trim().length, 0);

// Each removed line pairs with the next added line close enough to it (delta's rule).
// Returns the changed [start, end] ranges of every line; undefined means it has no partner.
export function pairMarks(removed, added) {
  const before = new Array(removed.length).fill(undefined), after = new Array(added.length).fill(undefined);
  if (!removed.length || !added.length) return [before, after];
  const olds = removed.map((t) => t.length > LONG ? null : words(t)), news = added.map((t) => t.length > LONG ? null : words(t));
  let from = 0, left = COMPARISONS;
  for (let i = 0; i < olds.length && from < news.length; i++) {
    const a = olds[i];
    if (!a) continue;
    for (let j = from; j < news.length && left > 0; j++) {
      const b = news[j];
      left--;
      if (!b || leastApart(a, b) > ALIKE) continue;
      const [inA, inB] = changedWords(a.all, b.all), total = a.weight + b.weight;
      if (total && (changedWeight(a.all, inA) + changedWeight(b.all, inB)) / total > ALIKE) continue;
      before[i] = ranges(a.all, inA);
      after[j] = ranges(b.all, inB);
      from = j + 1;
      break;
    }
  }
  return [before, after];
}

// Marks the changed words of a file, once.
export function markWords(file) {
  if (file.marked) return;
  file.marked = true;
  for (const hunk of file.hunks) for (const [removed, added] of changes(hunk.lines)) {
    const [r, a] = pairMarks(removed.map((l) => l.text), added.map((l) => l.text));
    removed.forEach((l, i) => { l.marks = r[i]; });
    added.forEach((l, i) => { l.marks = a[i]; });
  }
}

function noteOf(file) {
  if (file.note) return file.note;
  if (file.binary) return "Binary file";
  if (file.hunks.length) return null;
  return file.mode ? "Only the file's mode changed" : "Empty file";
}

// The change a line is part of: the changed lines next to it, up to unchanged ones.
export function changeOf(file, at) {
  const lines = file.hunks.find((h) => h.lines.includes(at))?.lines ?? [];
  let from = lines.indexOf(at), to = from;
  if (from < 0 || at.kind === " ") return [];
  while (lines[from - 1] && lines[from - 1].kind !== " ") from--;
  while (lines[to + 1] && lines[to + 1].kind !== " ") to++;
  return lines.slice(from, to + 1);
}

// A patch with only the change `at` a line is part of, against the file as it is now: the other
// changes of its hunk are already in the file. Null when it can't be written faithfully.
export function patchOf(file, at) {
  const hunk = file.hunks.find((h) => h.lines.includes(at));
  if (!hunk || !file.head || file.head.length !== 3 || file.fresh || file.gone || at.kind === " ") return null;
  const own = new Set(changeOf(file, at)), out = [];
  let before = 0, after = 0, start = null;
  hunk.lines.forEach((l) => {
    const kind = own.has(l) ? l.kind : l.kind === "-" ? null : " ";
    if (!kind) return;
    if (l.raw.includes("\ufffd")) out.bad = true;
    if (kind !== "-") { after++; start ??= l.next; }
    if (kind !== "+") before++;
    out.push(`${kind}${l.raw}${l.cr ? "\r" : ""}`);
    if (l.noNewline) out.push("\\ No newline at end of file");
  });
  if (out.bad || start === null) return null;
  return [...file.head, `@@ -${start},${before} +${start},${after} @@`, ...out, ""].join("\n");
}

// Where a text stands in the lines on screen, for Find: [{ file, line, at }], one for each place. A capital makes it exact.
export function findIn(files, query) {
  const hits = [], look = (file, line) => { for (const [at] of rangesOf(line.text, query)) hits.push({ file, line, at }); };
  if (!query) return hits;
  for (const file of files) {
    const seen = new Set();
    for (const { lines } of file.hunks) for (const line of lines) {
      if (line.next !== undefined) seen.add(line.next);
      look(file, line);
    }
    // Code between the changes counts once it was opened.
    if (file.opened) file.full?.forEach((text, i) => {
      if (!seen.has(i + 1) && file.opened.some(([a, b]) => i + 1 >= a && i + 1 <= b)) look(file, { kind: " ", next: i + 1, text });
    });
  }
  const at = new Map(files.map((f, i) => [f, i]));
  return hits.sort((a, b) => at.get(a.file) - at.get(b.file) || (a.line.next ?? a.line.old) - (b.line.next ?? b.line.old) || (a.line === b.line ? a.at - b.at : 0));
}

export function rangesOf(text, query) {
  const exact = /\p{Lu}/u.test(query), words = exact ? query : query.toLowerCase(), out = [];
  if (!query) return out;
  // Lowering a letter like İ makes the text longer, and its places wrong: those stay as they are.
  let where = exact ? text : text.toLowerCase();
  if (where.length !== text.length) where = Array.from(text, (c) => { const low = c.toLowerCase(); return low.length === c.length ? low : c; }).join("");
  for (let i = where.indexOf(words); i >= 0; i = where.indexOf(words, i + words.length)) out.push([i, i + words.length]);
  return out;
}

// Lays `style` over some ranges of a line's runs ([start, end, style], in order).
export function overlay(runs, ranges, style) {
  if (!ranges.length) return runs;
  const cuts = [...new Set([...runs, ...ranges].flatMap(([s, e]) => [s, e]))].sort((a, b) => a - b), out = [];
  for (let i = 0, r = 0, o = 0; i + 1 < cuts.length; i++) {
    const at = cuts[i];
    while (runs[r]?.[1] <= at) r++;
    while (ranges[o]?.[1] <= at) o++;
    const run = runs[r]?.[0] <= at ? runs[r] : null, over = ranges[o]?.[0] <= at;
    if (run || over) out.push([at, cuts[i + 1], { ...run?.[2], ...over && style }]);
  }
  return out;
}

// Removed and added lines beside each other; the longer side goes on alone.
function* besides(lines) {
  for (let i = 0; i < lines.length;) {
    if (lines[i].kind === " ") { yield [lines[i], lines[i++]]; continue; }
    const removed = [], added = [];
    while (lines[i]?.kind === "-") removed.push(lines[i++]);
    while (lines[i]?.kind === "+") added.push(lines[i++]);
    for (let k = 0; k < Math.max(removed.length, added.length); k++) yield [removed[k], added[k]];
  }
}

// One flat list of rows. `folded(file)`, `opened(file, from, to)` and `after(file, line)` are the view's;
// a null line asks for the rows that belong to the file itself, or to the hidden lines [from, to] just passed.
// A row's key names its file and line number, so it stays the same while that line stays put.
// With `split`, a line's row holds both sides: `left` and `right`, the same line where nothing changed.
export function buildRows(files, { folded, opened, after, split = false }) {
  const rows = [];
  for (const file of files) {
    const p = file.path;
    rows.push({ key: `f:${p}`, type: "file", file });
    if (folded(file)) continue;
    const keyOf = (l) => `${l.next === undefined ? `o${l.old}` : `n${l.next}`}:${p}`;
    const behind = (l) => {
      if (l.noNewline) rows.push({ key: `e${l.kind}:${p}`, type: "note", file, text: "No newline at end of file" });
      if (after) rows.push(...after(file, l));
    };
    const pair = (left, right) => {
      const l = right ?? left;
      rows.push({ key: keyOf(l), type: "line", file, line: l, split: true, left, right, ...left && left !== l && { also: keyOf(left) } });
      if (left && left !== l) behind(left);
      behind(l);
    };
    const push = (l) => {
      if (split) { pair(l, l); return; }
      rows.push({ key: keyOf(l), type: "line", file, line: l });
      behind(l);
    };
    // `shift`: how far the old side's numbers trail the new side's here.
    const gap = (from, to, shift) => {
      if (to !== null && to < from) return;
      if (!opened(file, from, to) || !file.full) { rows.push({ key: `g${from}:${p}`, type: "gap", file, from, to }); if (after) rows.push(...after(file, null, [from, to ?? Infinity])); return; }
      const last = Math.min(to ?? Infinity, file.full.length);
      for (let n = from; n <= last; n++) {
        push(file.fullLines?.[n - 1] ?? { kind: " ", old: n - shift, next: n, text: file.full[n - 1], raw: file.full[n - 1], syntax: file.fullSyntax?.[n - 1] });
      }
    };
    const note = noteOf(file);
    if (note) rows.push({ key: `note:${p}`, type: "note", file, text: note });
    if (after) rows.push(...after(file, null));
    let from = 1, shift = 0;
    for (const { lines } of file.hunks) {
      const first = lines.find((l) => l.kind === " ");
      // Every hunk git writes for an edited file has a context line, unless the file is that short.
      if (first) {
        const lead = lines.indexOf(first), top = first.next - lines.slice(0, lead).filter((l) => l.kind === "+").length;
        const before = first.next - first.old - lines.slice(0, lead).reduce((n, l) => n + (l.kind === "+" ? 1 : -1), 0);
        gap(from, top - 1, before);
      }
      if (split) for (const [left, right] of besides(lines)) pair(left, right); else for (const l of lines) push(l);
      const last = lines.findLast((l) => l.next !== undefined);
      if (last) from = last.next + 1;
      shift = lines.reduce((n, l) => n + (l.kind === "+" ? 1 : l.kind === "-" ? -1 : 0), shift);
    }
    // Git shows three lines after a change; fewer mean the file ends there.
    const tail = file.hunks.at(-1)?.lines.slice(-3) ?? [];
    if (tail.length === 3 && tail.every((l) => l.kind === " " && !l.noNewline)) gap(from, null, shift);
    if (after) rows.push(...after(file, null, [1, Infinity]));
  }
  return rows;
}

// What a row is, whatever its number: a line by its text, a comment by itself.
const identity = (row) => row.line ? row.line.kind + row.line.text : row.type === "comment" ? row.key : row.type;

// Where the row you were looking at is now; when it is gone, the nearest earlier row that is left.
export function follow(before, index, after) {
  const files = new Map();
  after.forEach((row, i) => {
    let known = files.get(row.file.path);
    if (!known) files.set(row.file.path, known = new Map());
    const id = identity(row);
    if (known.has(id)) known.get(id).push(i); else known.set(id, [i]);
  });
  const number = (row) => row.line?.next ?? row.line?.old ?? row.from ?? 0;
  for (let i = Math.min(index, before.length - 1); i >= 0; i--) {
    const row = before[i], id = identity(row);
    const found = files.get(row.file.path)?.get(id);
    if (!found) continue;
    const near = (all, k) => { const a = before[i + k], b = after[all + k]; return a && b && a.type === b.type && a.line?.text === b.line?.text ? 0 : 1; };
    const score = (j) => (near(j, -1) + near(j, 1)) * 1e7 + Math.abs(number(after[j]) - number(row));
    return found.reduce((best, j) => score(j) < score(best) ? j : best);
  }
  return 0;
}

const side = (lines, other) => lines.filter((l) => l.kind !== other);

// The code of each hunk, new side then old side, for the highlighter.
export const codeSides = (file) => file.hunks.flatMap(({ lines }) => [side(lines, "-"), side(lines, "+")].map((all) => all.map((l) => l.text).join("\n")));

// Cuts one text's tokens ([start, end, name], in order) into its lines.
function perLine(texts, tokens) {
  let at = 0, t = 0;
  return texts.map((text) => {
    const end = at + text.length, out = [];
    while (t < tokens.length && tokens[t][1] <= at) t++;
    for (let i = t; i < tokens.length && tokens[i][0] < end; i++) {
      const s = Math.max(tokens[i][0], at) - at, e = Math.min(tokens[i][1], end) - at;
      if (e > s) out.push([s, e, tokens[i][2]]);
    }
    at = end + 1;
    return out;
  });
}

export function colorLines(file, tokens) {
  file.hunks.forEach(({ lines }, h) => {
    // The old side first: a line on both sides keeps the new side's colors.
    for (const [offset, other] of [[1, "+"], [0, "-"]]) {
      const own = side(lines, other);
      perLine(own.map((l) => l.text), tokens[h * 2 + offset] ?? []).forEach((syntax, i) => { own[i].syntax = syntax; });
    }
  });
}

// The whole file is known once a gap was opened: its colors are right even inside a long string.
export function colorFull(file, tokens) {
  file.fullSyntax = perLine(file.full, tokens);
  for (const { lines } of file.hunks) for (const l of lines) {
    if (l.next !== undefined && file.full[l.next - 1] === l.text) l.syntax = file.fullSyntax[l.next - 1];
  }
}

// Syntax and word marks as one list of pieces that never overlap: [start, end, name | null, marked].
export function mergeRuns(syntax = [], marks = []) {
  const cuts = [...new Set([...syntax, ...marks].flatMap(([s, e]) => [s, e]))].sort((a, b) => a - b), out = [];
  let s = 0, m = 0;
  for (let i = 0; i + 1 < cuts.length; i++) {
    const at = cuts[i];
    while (syntax[s]?.[1] <= at) s++;
    while (marks[m]?.[1] <= at) m++;
    const name = syntax[s]?.[0] <= at ? syntax[s][2] : null, marked = marks[m]?.[0] <= at;
    if (name !== null || marked) out.push([at, cuts[i + 1], name, marked]);
  }
  return out;
}

const GENERATED = /(^|\/)(package-lock\.json|pnpm-lock\.yaml|go\.sum|[^/]*\.lock|[^/]*\.lockb?|[^/]*\.min\.(js|css)|[^/]*\.(map|snap))$|(^|\/)(dist|build|vendor|generated|node_modules|__snapshots__)\//;
const TESTS = /(^|\/)(tests?|specs?|__tests__|fixtures)\/|[._-](test|spec|tests)\.[^/]+$|(^|\/)test_[^/]+$/;
const PROSE = /\.(md|mdx|txt|rst|adoc|png|jpe?g|gif|webp|ico|icns|svg|pdf|woff2?|ttf|otf|mp[34]|wav)$/i;
const rank = (path) => GENERATED.test(path) ? 3 : PROSE.test(path) ? 2 : TESTS.test(path) ? 1 : 0;

// Reading order: source, its tests, prose and pictures, then files nobody wrote by hand.
export const order = (a, b) => rank(a) - rank(b) || (a < b ? -1 : a > b ? 1 : 0);

const LANG = { cjs: "js", jsx: "js", mjs: "js", ts: "js", tsx: "js", mts: "js", cts: "js", jsonc: "json", toml: "yaml" };
const NAMED = new Set(["Makefile", "Dockerfile", "Gemfile", "Rakefile"]);
export function language(path) {
  const name = path.split("/").pop(), ext = /[^.]\.([^.]+)$/.exec(name)?.[1].toLowerCase() ?? "";
  return NAMED.has(name) ? name : LANG[ext] ?? ext;
}
