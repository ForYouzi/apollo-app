// What a person marked and wrote while reviewing. Pure: no herdr or gpui-kit imports.
import { order } from "./diff.js";

export const reviewKey = (on, root) => `changes.review ${JSON.stringify([on ?? null, root])}`;

const isComment = (c) => c && typeof c.id === "string" && typeof c.path === "string" && typeof c.body === "string" && typeof c.text === "string" && (c.side === "n" || c.side === "o") && Number.isInteger(c.line);

const isMap = (v) => Boolean(v) && typeof v === "object" && !Array.isArray(v);
// A mark names both sides of a diff ("old..new"). Marks from before that can't be trusted: they are gone.
const marks = (saved) => isMap(saved) ? Object.fromEntries(Object.entries(saved).filter(([, v]) => typeof v === "string" && /\d{6},[0-9a-f]+/.test(v))) : {};

// The saved review; a damaged one starts over.
// `viewed` and `branch`: the files ticked, by the diff that was on screen, of uncommitted work and of the branch.
// `seen`: { at, head, given, tree, paths? }: the snapshot of the last look, for the view of what is new since.
// It is what was on screen when comments were given, with files ticked since as they were then. With `paths`,
// only those were ticked and the rest says nothing.
export function readReview(saved) {
  const { seen } = saved ?? {};
  return {
    viewed: marks(saved?.viewed), branch: marks(saved?.branch),
    comments: Array.isArray(saved?.comments) ? saved.comments.filter(isComment) : [],
    seen: isMap(seen) && /^[0-9a-f]{40,64}$/.test(seen.tree) && Number.isFinite(seen.at) && (seen.paths === undefined || Array.isArray(seen.paths)) ? seen : null,
  };
}

export const isEmpty = (review) => !review.comments.length && !review.seen && !Object.keys(review.viewed).length && !Object.keys(review.branch).length;

const ticks = (review, file) => file.scope === "branch" ? review.branch : review.viewed;
export const isViewed = (review, file) => Boolean(file.hash) && file.scope !== "new" && ticks(review, file)[file.path] === file.hash;
export const wasViewed = (review, file) => file.scope !== "new" && ticks(review, file)[file.path] !== undefined && !isViewed(review, file);

const without = (map, path) => { const { [path]: _, ...rest } = map; return rest; };

// Ticks a file, or takes its tick away. The last look follows by itself (see Repo.look).
export function tick(review, file, on) {
  const { path, hash } = file;
  if (!hash) return review;
  if (file.scope === "new") {
    // The rest of the file was read when it was ticked then; now all of it is.
    const mark = review.viewed[path];
    return on && mark?.endsWith(`..${file.old}`) ? { ...review, viewed: { ...review.viewed, [path]: `${mark.slice(0, mark.indexOf(".."))}..${file.id}` } } : review;
  }
  const kind = file.scope === "branch" ? "branch" : "viewed", next = { ...review, [kind]: on ? { ...review[kind], [path]: hash } : without(review[kind], path) };
  if (on || !review.seen?.paths) return next;
  const paths = review.seen.paths.filter((p) => p !== path);
  return { ...next, seen: paths.length ? { ...review.seen, paths } : null };
}

// A line by its side and number: n82, or o41 when it was removed.
export const lineId = (line) => !line ? "" : line.next === undefined ? `o${line.old}` : `n${line.next}`;

const linesOf = (file) => file.hunks.flatMap((h) => h.lines);

// Long lines are kept short, with their length so that a change further on still counts.
const LONGEST = 2000, QUOTED = 400;
// The code itself, for telling whether it is still the same: its indentation counts.
const code = (line) => { const text = line.text.replace(/␍$/, ""); return text.length > LONGEST ? `${text.slice(0, LONGEST)} ${text.length}` : text; };
const short = (line) => { const text = line ? line.text.trim() : ""; return text.length > LONGEST ? `${text.slice(0, LONGEST)}… (${text.length} characters)` : text; };
// The lines beside one; null past an end, which agrees with nothing.
const around = (lines, i) => [lines[i - 1], lines[i + 1]].map((line) => line ? short(line) : null);
// The whole file, once a gap in it was opened.
const allOf = (file) => file?.full?.map((text, i) => ({ kind: " ", next: i + 1, text })) ?? [];

export function newComment(file, line, body, id) {
  const comment = { id, path: file.path, side: line.next === undefined ? "o" : "n", line: line.next ?? line.old, text: short(line), code: code(line), body };
  const lines = linesOf(file), i = lines.indexOf(line);
  return i < 0 ? { ...comment, hidden: true, around: around(allOf(file), comment.line - 1) } : { ...comment, around: around(lines, i) };
}

// The line most like the one commented on, and whether it is that line. The same code often stands
// in several places, so its number or a line beside it has to agree too: `beside` says how many.
function likest(lines, comment, beside) {
  let best = null, least = Infinity, sure = false;
  lines.forEach((line, i) => {
    if ((line.kind === "-") !== (comment.side === "o")) return;
    const away = Math.abs((comment.side === "o" ? line.old : line.next) - comment.line), same = comment.code === undefined ? short(line) === comment.text : code(line) === comment.code;
    const agree = same && comment.around ? around(lines, i).filter((text, k) => text !== null && text === comment.around[k]).length : 0;
    const is = same && (away === 0 || agree >= beside), score = (is ? 0 : 1e9) + (2 - agree) * 1e7 + away;
    if (score < least) { least = score; best = line; sure = is; }
  });
  return [best, sure];
}

// Finds each comment's line again: Map(path -> Map(line id -> [{ comment, line, changed, hidden }])).
// `now`: what the files hold, Map(path -> { id, lines }) (see Repo). A comment whose line is not on screen
// goes under "?", and one without any line to stand on under "".
export function placeComments(files, comments, now = new Map()) {
  const byPath = new Map(files.map((f) => [f.path, f])), out = new Map();
  for (const comment of comments) {
    const file = byPath.get(comment.path), diff = file ? linesOf(file) : [], is = now.get(comment.path), added = comment.side === "n";
    const whole = added ? is?.lines?.map((text, i) => ({ kind: " ", next: i + 1, text })) ?? allOf(file) : [];
    // The whole file says for sure. Without it, only the changes on screen can be looked at.
    let [line, sure] = likest(whole.length ? whole : diff, comment, whole.length || !comment.hidden ? 1 : 2);
    if (whole.length && line) line = diff.find((l) => l.next === line.next) ?? line;
    // The very same content as when it was given can't have changed.
    const same = comment.given?.id !== undefined && comment.given.id === is?.id;
    const at = added ? line?.next ?? comment.line : comment.line, onScreen = Boolean(line) && (diff.includes(line) || (file?.opened?.some(([a, b]) => at >= a && at <= b) ?? false));
    // Without the text, a line outside what is on screen was not looked at: that is not a change.
    const shown = file?.hunks.some(({ lines }) => { const on = lines.filter((l) => l.next !== undefined); return on.length && comment.line >= on[0].next && comment.line <= on.at(-1).next; });
    const blind = !sure && !same && !whole.length && !(is && !is.id) && (added ? !shown : !file && !is), changed = !sure && !same && !blind, hidden = !onScreen || blind;
    const id = !file || !file.hunks.length ? "" : hidden ? "?" : lineId(line), placed = out.get(comment.path) ?? new Map();
    placed.set(id, [...placed.get(id) ?? [], { comment, line, at: sure ? at : comment.line, changed, sure, hidden: id === "?" }]);
    out.set(comment.path, placed);
  }
  return out;
}

// The comments with the line numbers they have now, for the agent.
export function whereNow(files, comments, now) {
  const placed = placeComments(files, comments, now);
  return comments.map((c) => {
    const { line, changed, sure } = [...placed.get(c.path).values()].flat().find((p) => p.comment === c);
    return { ...c, changed, line: !sure ? c.line : c.side === "o" ? line.old : line.next };
  });
}

const MONTH = 30 * 24 * 3600 * 1000;
// Forgets files that are no longer changed: `now` are the paths with uncommitted work, `branch` those
// changed on the branch. Comments nobody was given stay, and so do given ones while the agent's work is there.
export function prune(review, { now, branch }, at = Date.now()) {
  const only = (map, paths) => Object.keys(map).every((path) => paths.has(path)) ? map : Object.fromEntries(Object.entries(map).filter(([path]) => paths.has(path)));
  const viewed = only(review.viewed, now), ticked = only(review.branch, branch), kept = review.comments.filter((c) => !c.given || now.has(c.path) || branch.has(c.path));
  const seen = review.seen && at - review.seen.at > MONTH ? null : review.seen, comments = kept.length === review.comments.length ? review.comments : kept;
  if (viewed === review.viewed && ticked === review.branch && comments === review.comments && seen === review.seen) return review;
  return { viewed, branch: ticked, comments, seen };
}

export const place = (c) => `${c.path}:${c.line}${c.side === "o" ? " (removed line)" : ""}`;

export function message(comments) {
  const sorted = [...comments].sort((a, b) => order(a.path, b.path) || a.line - b.line || (a.side < b.side ? 1 : -1));
  const intro = `Please address ${sorted.length === 1 ? "this review comment" : "these review comments"} on the changes in this repository:`;
  return [intro, ...sorted.map((c) => `${place(c)}${c.changed ? " (changed since)" : ""}\n> ${c.text.length > QUOTED ? `${c.text.slice(0, QUOTED)}…` : c.text}\n${c.body.trim()}`)].join("\n\n");
}

// Code to ask an agent about, for its message box: the person writes the question after it.
export function question(file, line, text) {
  const quoted = text.split("\n").slice(0, 40).map((l) => `> ${l.length > QUOTED ? `${l.slice(0, QUOTED)}…` : l}`).join("\n");
  return `About ${file.path}${line ? `:${line.next ?? line.old}${line.next === undefined ? " (removed line)" : ""}` : ""}:\n${quoted}\n`;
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
