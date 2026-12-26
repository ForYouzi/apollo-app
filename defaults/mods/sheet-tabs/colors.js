function light(hex) {
  const lin = v => (v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  const [r, g, b] = [1, 3, 5].map(i => lin(parseInt(hex.slice(i, i + 2), 16)));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a, b) {
  const [low, high] = [light(a), light(b)].sort((x, y) => x - y);
  return (high + 0.05) / (low + 0.05);
}

// The first of these that reads well on a color, else black or white.
const inkOn = (hex, ...choices) => choices.find(c => c && contrast(c, hex) >= 4.5)
  ?? (contrast("#000000", hex) >= contrast("#ffffff", hex) ? "#000000" : "#ffffff");

export function mix(background, foreground, weight) {
  return "#" + [1, 3, 5].map(i => {
    const base = parseInt(background.slice(i, i + 2), 16);
    const ink = parseInt(foreground.slice(i, i + 2), 16);
    return Math.round(base + (ink - base) * weight).toString(16).padStart(2, "0");
  }).join("");
}

// A tab's colors say what it is: the one you are in is solid, the others are tinted by what
// their agents do, and one where nothing goes on has a color of its own.
export function tabColors(t, active, status) {
  const row = t.chrome ?? t.background, solid = color => ({ fill: color, over: color, ink: inkOn(color, row, t.background, t.foreground) });
  if (active) return solid(t.ansi4);
  const color = { working: t.working, blocked: t.blocked, done: t.done }[status] ?? t.ansi5;
  const fill = mix(row, color, 0.17), over = mix(row, color, 0.28);
  // Toward the text color, until it reads.
  const ink = [0, 0.25, 0.5, 0.75].map(weight => mix(color, t.foreground, weight)).find(c => contrast(c, fill) >= 4.5 && contrast(c, over) >= 4.5) ?? t.foreground;
  return { fill, over, ink };
}
