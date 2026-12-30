// Colors for the diff, from the theme. Pure: no apollo or gpui-kit imports.

const channels = (color) => [1, 3, 5].map((i) => parseInt(color.slice(i, i + 2), 16));
const alphaOf = (color) => color.length > 7 ? parseInt(color.slice(7, 9), 16) / 255 : 1;
const hex = (n) => Math.round(n).toString(16).padStart(2, "0");
const withAlpha = (color, alpha) => color.slice(0, 7) + hex(alpha * 255);

// `color` over `under`, as one solid color.
export function over(color, under) {
  const a = alphaOf(color), below = channels(under);
  return `#${channels(color).map((c, i) => hex(c * a + below[i] * (1 - a))).join("")}`;
}

function luminance(color) {
  const [r, g, b] = channels(color).map((c) => { const v = c / 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a, b) {
  const [x, y] = [luminance(a), luminance(b)].sort((m, n) => n - m);
  return (x + 0.05) / (y + 0.05);
}

const READABLE = 4.5;
// The strongest tint, at most `alpha`, that plain text can still be read on.
function tint(color, alpha, under, text) {
  let a = alpha;
  while (a > 0.05 && contrast(text, over(withAlpha(color, a), under)) < READABLE) a -= 0.04;
  return withAlpha(color, a);
}

// `color`, moved toward plain text only as far as it takes to be read on `under`.
function readable(color, under, text) {
  for (let a = 1; a > 0; a -= 0.1) {
    const mixed = over(withAlpha(color, a), text);
    if (contrast(mixed, under) >= READABLE) return mixed;
  }
  return text;
}

// The Files panel's colors for code; Markdown's names borrow from them.
const NAMES = { keyword: "ansi5", string: "ansi2", comment: "dim", function: "ansi4", type: "ansi3", number: "ansi1", boolean: "ansi1", constant: "ansi6", heading: "ansi5", strong: "ansi5", list: "ansi5", code: "ansi2", quote: "dim", link: "ansi4" };

// For each kind of line (" ", "+", "-"): its background, its changed words' background and mark,
// the code colors on both, and the color of its number.
export function paint(theme, background) {
  const under = over(background, "#000000"), text = over(theme.foreground, under);
  const names = (on) => Object.fromEntries(Object.entries(NAMES).filter(([, from]) => theme[from]).map(([name, from]) => [name, readable(over(theme[from], on), on, text)]));
  const number = (on) => readable(over(theme.muted ?? theme.foreground, on), on, text);
  const changed = (color) => {
    // The words' tint is drawn on top of the line's.
    const line = tint(color, 0.14, under, text), on = over(line, under), word = tint(color, 0.28, on, text);
    return { line, word, mark: color.slice(0, 7), number: number(on), names: names(on), wordNames: names(over(word, on)), text };
  };
  return { " ": { number: number(under), names: names(under), text }, "+": changed(theme.ansi2), "-": changed(theme.ansi1) };
}
