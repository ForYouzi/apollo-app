// Opens a file in an editor that is installed, at a line. No drawing here.
import { exec, run, spaces } from "apollo";

// `at(file, line)`: how to ask for a line. `term`: it runs in a terminal. `app`: its name in macOS'
// Applications folders, with the program inside it.
const code = (file, line) => ["-g", `${file}:${line}`], plus = (file, line) => [`+${line}`, file], colon = (file, line) => [`${file}:${line}`];
const EDITORS = [
  { name: "VS Code", bin: "code", at: code, app: "Visual Studio Code.app/Contents/Resources/app/bin/code" },
  { name: "Cursor", bin: "cursor", at: code, app: "Cursor.app/Contents/Resources/app/bin/cursor" },
  { name: "Zed", bin: "zed", at: colon, app: "Zed.app/Contents/MacOS/cli" },
  { name: "Sublime Text", bin: "subl", at: colon, app: "Sublime Text.app/Contents/SharedSupport/bin/subl" },
  { name: "Xcode", bin: "xed", at: (file, line) => ["-l", String(line), file], app: "Xcode.app/Contents/Developer/usr/bin/xed", only: true },
  { name: "Neovim", bin: "nvim", at: plus, term: true },
  { name: "Vim", bin: "vim", at: plus, term: true },
  { name: "Helix", bin: "hx", at: colon, term: true },
];

const quote = (text) => `'${text.replace(/'/g, "'\\''")}'`;

// The one $VISUAL or $EDITOR names: a path, maybe in quotes, maybe with options after it.
const theirs = (text) => { const own = /^\s*(?:"([^"]+)"|(\S+))/.exec(text ?? ""); return EDITORS.find((e) => e.bin === (own?.[1] ?? own?.[2])?.split(/[\\/]/).pop().replace(/\.(exe|cmd|bat)$/i, "").toLowerCase())?.name; };

// Which are there: [{ name, path, at, term }]. `on`: that machine, where only those in a terminal can open.
export async function installed(platform, on) {
  const found = new Map();
  let first;
  if (platform === "windows" && !on) {
    await Promise.all(EDITORS.filter((e) => !e.only).map(async (e) => {
      // Only in PATH: by itself it looks in the folder it runs in first.
      const r = await exec("where", [`$PATH:${e.bin}`]).catch(() => null), path = r?.code === 0 ? r.stdout.split(/\r?\n/).find((l) => /\.(exe|cmd|bat)$/i.test(l)) : null;
      if (path) found.set(e.name, path);
    }));
    const r = await exec("cmd", ["/d", "/c", "echo %VISUAL%& echo %EDITOR%"]).catch(() => null);
    first = theirs((r?.stdout ?? "").split(/\r?\n/).find((l) => l.trim() && !/^%\w+%/.test(l)));
  } else {
    // The person's own shell knows their PATH; an app started from the Dock does not.
    const asked = EDITORS.filter((e) => !e.only && (!on || e.term)).map((e) => e.bin).join(" ");
    const r = await exec("sh", ["-c", `"\${SHELL:-sh}" -lc ${quote(`for e in ${asked}; do command -v "$e" >/dev/null 2>&1 && printf '\\n@%s %s' "$e" "$(command -v "$e")"; done; printf '\\n=%s\\n' "\${VISUAL:-$EDITOR}"`)} 2>/dev/null </dev/null`], { on }).catch(() => null);
    for (const [, bin, path] of (r?.stdout ?? "").matchAll(/^@(\S+) (\/.+)$/gm)) found.set(EDITORS.find((e) => e.bin === bin)?.name, path);
    // The one the person set as theirs comes first.
    first = theirs(/^=(.+)/m.exec(r?.stdout ?? "")?.[1]);
    if (platform === "macos" && !on) {
      const apps = EDITORS.filter((e) => e.app && !found.has(e.name));
      const l = await exec("sh", ["-c", apps.map((e) => `for d in /Applications "$HOME/Applications"; do [ -x "$d/${e.app}" ] && printf '@%s\\t%s\\n' ${quote(e.name)} "$d/${e.app}"; done`).concat("true").join("; ")]).catch(() => null);
      for (const [, name, path] of (l?.stdout ?? "").matchAll(/^@(.+)\t(.+)$/gm)) if (!found.has(name)) found.set(name, path);
    }
  }
  return EDITORS.filter((e) => found.has(e.name)).sort((a, b) => Number(b.name === first) - Number(a.name === first)).map((e) => ({ name: e.name, path: found.get(e.name), at: e.at, term: Boolean(e.term) }));
}

const answer = async (command, args, options) => { const r = await exec(command, args, options).catch((e) => ({ code: 1, stderr: String(e) })); return r.code === 0 ? null : (r.stderr || r.stdout || "it did not start").trim(); };

// Opens `path` of the repository at `root`. Gives an error text, or null.
export async function openIn(editor, { root, path, line = 1, on, space }) {
  const file = `${root}/${path}`;
  if (editor.term) {
    // A tab runs on its space's machine: the page's own or the shown space if that is the files', else the first one there.
    const name = path.split("/").pop(), tab = { folder: root, argv: [editor.path, ...editor.at(file, line)] };
    const there = spaces().filter((s) => (s.machine ?? null) === (on ?? null)), front = spaces().find((s) => space ? s.id === space : s.active);
    // The same space on that machine comes before any other one there.
    const to = there.find((s) => s.id === front?.id) ?? there.find((s) => s.group && s.group === front?.group) ?? there[0];
    if (to) run("tab.new", { ...tab, name, space: to.id });
    else run("space.new", { ...tab, tab: name, machine: on ?? "" });
    return null;
  }
  return /\.(cmd|bat)$/i.test(editor.path) ? answer("cmd", ["/c", editor.path, ...editor.at(file, line)], { cwd: root, on }) : answer(editor.path, editor.at(file, line), { cwd: root, on });
}

const native = (file) => file.replace(/\//g, "\\");
// With whatever the system opens such a file with.
export const openDefault = (platform, { root, path }) => platform === "macos" ? answer("open", [`${root}/${path}`]) : platform === "windows" ? answer("rundll32", ["url.dll,FileProtocolHandler", native(`${root}/${path}`)]) : answer("xdg-open", [`${root}/${path}`]);
export const FOLDERS = { macos: "Finder", windows: "Explorer" };
export async function reveal(platform, { root, path }) {
  const file = `${root}/${path}`;
  if (platform === "macos") return answer("open", ["-R", file]);
  // Explorer always answers 1, also when it worked.
  if (platform === "windows") { await exec("explorer", [`/select,${native(file)}`]).catch(() => null); return null; }
  return answer("xdg-open", [file.slice(0, file.lastIndexOf("/"))]);
}
