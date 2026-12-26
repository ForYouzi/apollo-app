// What a person marked and wrote while reviewing. Pure: no herdr or gpui-kit imports.
import { order } from "./diff.js";

export const reviewKey = (on, root) => `changes.review ${JSON.stringify([on ?? null, root])}`;

const isComment = (c) => c && typeof c.id === "string" && typeof c.path === "string" && typeof c.body === "string" && typeof c.text === "string" && (c.side === "n" || c.side === "o") && Number.isInteger(c.line);

// The saved review; a damaged one starts over.
export function readReview(saved) {
  const viewed = saved?.viewed && typeof saved.viewed === "object" && !Array.isArray(saved.viewed) ? saved.viewed : {};
  return { viewed, comments: Array.isArray(saved?.comments) ? saved.comments.filter(isComment) : [] };
}

export const isViewed = (review, file) => review.viewed[file.path] === file.hash;
export const wasViewed = (review, file) => review.viewed[file.path] !== undefined && !isViewed(review, file);

// A line by its side and number: n82, or o41 when it was removed.
export const lineId = (line) => !line ? "" : line.next === undefined ? `o${line.old}` : `n${line.next}`;

const linesOf = (file) => file.hunks.flatMap((h) => h.lines);

// Long lines are kept short, with their length so that a change further on still counts.
const LONGEST = 2000, QUOTED = 400;
const short = (line) => { const text = line ? line.text.trim() : ""; return text.length > LONGEST ? `${text.slice(0, LONGEST)}… (${text.length} characters)` : text; };
// The lines beside one; null past an end, which agrees with nothing.
const around = (lines, i) => [lines[i - 1], lines[i + 1]].map((line) => line ? short(line) : null);
// The whole file, once a gap in it was opened.
const allOf = (file) => file?.full?.map((text, i) => ({ kind: " ", next: i + 1, text })) ?? [];

export function newComment(file, line, body, id) {
  const comment = { id, path: file.path, side: line.next === undefined ? "o" : "n", line: line.next ?? line.old, text: short(line), body };
  const lines = linesOf(file), i = lines.indexOf(line);
  return i < 0 ? { ...comment, hidden: true, around: around(allOf(file), comment.line - 1) } : { ...comment, around: around(lines, i) };
}

// The line most like the one commented on, and whether it is that line. The same code often stands
// in several places, so its number or a line beside it has to agree too: `beside` says how many.
function likest(lines, comment, beside) {
  let best = null, least = Infinity, sure = false;
  lines.forEach((line, i) => {
    if ((line.kind === "-") !== (comment.side === "o")) return;
    const away = Math.abs((comment.side === "o" ? line.old : line.next) - comment.line), same = short(line) === comment.text;
    const agree = same && comment.around ? around(lines, i).filter((text, k) => text !== null && text === comment.around[k]).length : 0;
    const is = same && (away === 0 || agree >= beside), score = (is ? 0 : 1e9) + (2 - agree) * 1e7 + away;
    if (score < least) { least = score; best = line; sure = is; }
  });
  return [best, sure];
}

// Finds each comment's line again: Map(path -> Map(line id -> [{ comment, line, changed, unknown }])).
// Without any line to stand on, a comment goes under "".
export function placeComments(files, comments) {
  const byPath = new Map(files.map((f) => [f.path, f])), out = new Map();
  for (const comment of comments) {
    const file = byPath.get(comment.path), whole = comment.side === "n" ? allOf(file) : [];
    // Code between the changes is looked for in the whole file. Without it, only a line that
    // agrees in full is taken; else the comment is shown near where it was.
    let [line, sure] = likest(file ? linesOf(file) : [], comment, comment.hidden ? 2 : 1);
    if (whole.length && (comment.hidden || !sure)) {
      const [other, is] = likest(whole, comment, 1);
      if (is) [line, sure] = [other, true]; else if (comment.hidden) sure = false;
    }
    const unknown = Boolean(!sure && comment.hidden && line && !whole.length);
    const id = lineId(line), placed = out.get(comment.path) ?? new Map();
    placed.set(id, [...placed.get(id) ?? [], { comment, line, changed: !sure && !unknown, unknown }]);
    out.set(comment.path, placed);
  }
  return out;
}

// The comments with the line numbers they have now, for the agent.
export function whereNow(files, comments) {
  const placed = placeComments(files, comments);
  return comments.map((c) => {
    const { line, changed, unknown } = [...placed.get(c.path).values()].flat().find((p) => p.comment === c);
    return { ...c, changed, line: changed || unknown || !line ? c.line : c.side === "o" ? line.old : line.next };
  });
}

// Forgets files that are no longer changed. Comments nobody was given stay.
export function prune(review, files) {
  const paths = new Set(files.map((f) => f.path));
  const viewed = Object.entries(review.viewed).filter(([path]) => paths.has(path)), comments = review.comments.filter((c) => !c.given || paths.has(c.path));
  if (viewed.length === Object.keys(review.viewed).length && comments.length === review.comments.length) return review;
  return { viewed: Object.fromEntries(viewed), comments };
}

export const place = (c) => `${c.path}:${c.line}${c.side === "o" ? " (removed line)" : ""}`;

export function message(comments) {
  const sorted = [...comments].sort((a, b) => order(a.path, b.path) || a.line - b.line || (a.side < b.side ? 1 : -1));
  const intro = `Please address ${sorted.length === 1 ? "this review comment" : "these review comments"} on the uncommitted changes:`;
  return [intro, ...sorted.map((c) => `${place(c)}${c.changed ? " (changed since)" : ""}\n> ${c.text.length > QUOTED ? `${c.text.slice(0, QUOTED)}…` : c.text}\n${c.body.trim()}`)].join("\n\n");
}

const folder = (path) => {
  const p = String(path ?? "").replace(/\\/g, "/").replace(/\/+$/, "");
  return /^[a-z]:/i.test(p) ? p.toLowerCase() : p;
};

// Agents working in this repository, the likeliest first.
export function agentsFor(agents, terminals, { on, root }) {
  const top = folder(root), cwd = new Map(terminals.map((t) => [t.address, folder(t.cwd)]));
  const machine = (address) => address.includes("/") ? address.split("/")[0] : null;
  return agents
    .filter((a) => machine(a.address) === (on ?? null) && cwd.has(a.address) && `${cwd.get(a.address)}/`.startsWith(`${top}/`))
    .sort((a, b) => Number(b.focused) - Number(a.focused) || b.seq - a.seq);
}
