// Nothing in the shipped mods and the runtime's own script is unused: no file, export, import, name or
// method without a user. What `apollo` and `gpui-kit` offer people's own mods, and the layouts, themes and keys to pick, are not looked at.
import { expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import ts from "typescript";

const root = resolve(import.meta.dir, "..");
const short = (file: string) => file.slice(root.length + 1).replaceAll("\\", "/");
const read = (file: string) => readFileSync(file, "utf8");
const under = (folder: string) => readdirSync(join(root, folder), { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile()).map((entry) => join(entry.parentPath, entry.name));

const files = ["defaults/mods", "defaults/frame"].flatMap(under);
const scripts = files.filter((file) => file.endsWith(".js"));
const program = ts.createProgram(scripts, { allowJs: true, checkJs: true, noEmit: true, noUnusedLocals: true, target: ts.ScriptTarget.ESNext, module: ts.ModuleKind.ESNext, types: [] });
const source = (file: string) => program.getSourceFile(file)!;
// A mod is a folder somebody can copy, so two mods may each have the same script: a use in one is enough.
const same = (file: string) => short(scripts.find((other) => basename(other) === basename(file) && read(other) === read(file)) ?? file);
// What the program calls by itself.
const main = (file: string) => basename(file) === "main.js";
const HOOKS = ["init", "render"];

/** Every name and plain string in the scripts, with how often each stands there. */
const words = new Map<string, number>();
/** Methods and getters: name, then where. */
const methods: [string, string][] = [];
for (const file of scripts) {
  const visit = (node: ts.Node) => {
    if (ts.isIdentifier(node) || ts.isStringLiteralLike(node)) words.set(node.text, (words.get(node.text) ?? 0) + 1);
    if ((ts.isMethodDeclaration(node) || ts.isAccessor(node)) && ts.isIdentifier(node.name)) methods.push([node.name.text, short(file)]);
    ts.forEachChild(node, visit);
  };
  visit(source(file));
}

test("every script of the shipped mods is reached, and every export has an import", () => {
  const checker = program.getTypeChecker();
  const exported = new Set<string>(), imported = new Set<string>();
  for (const file of scripts) {
    if (!main(file)) exported.add(same(file));
    for (const { name } of checker.getExportsOfModule(checker.getSymbolAtLocation(source(file))!)) if (!main(file) || name !== "default") exported.add(`${same(file)} ${name}`);
    for (const line of source(file).statements) {
      if (!ts.isImportDeclaration(line) || !ts.isStringLiteral(line.moduleSpecifier) || !line.moduleSpecifier.text.startsWith(".")) continue;
      const from = same(join(dirname(file), line.moduleSpecifier.text)), names = line.importClause?.namedBindings;
      imported.add(from);
      if (names && ts.isNamedImports(names)) for (const { name, propertyName } of names.elements) imported.add(`${from} ${(propertyName ?? name).text}`);
    }
  }
  // A test may import what its script uses itself.
  for (const file of under("scripts").filter((file) => file.endsWith(".test.ts"))) {
    for (const [, names, path] of read(file).matchAll(/\{([^{}]*)\}\s*(?:from|= await import\()\s*"\.\.\/(defaults\/[^"]+\.js)"/g)) {
      for (const name of names.split(",").map((name) => name.trim())) if (read(join(root, path)).split(new RegExp(`\\b${name}\\b`)).length > 2) imported.add(`${path} ${name}`);
    }
  }
  expect([...exported].filter((name) => !imported.has(name))).toEqual([]);
});

test("the shipped mods read every name they import or declare", () => {
  const unread = new Set([6133, 6192, 6196, 6198, 6199]);
  const found = scripts.flatMap((file) => [...program.getSemanticDiagnostics(source(file))]).filter((d) => unread.has(d.code));
  expect(found.map((d) => `${short(d.file!.fileName)}:${d.file!.getLineAndCharacterOfPosition(d.start!).line + 1} ${ts.flattenDiagnosticMessageText(d.messageText, " ")}`)).toEqual([]);
  const declared = Map.groupBy(methods, ([name]) => name);
  expect(methods.filter(([name]) => !HOOKS.includes(name) && words.get(name) === declared.get(name)!.length)).toEqual([]);
});

test("every other file of the shipped mods is named", () => {
  const layouts = under("defaults/layouts").map(read).join("\n"), text = scripts.map(read).join("\n");
  const named = (file: string) => {
    const path = short(file).replace("defaults/", ""), stem = path.replace(/\.\w+$/, "");
    // Whole, or put together from a start and a word: `mods/files/chevron-${open ? "down" : "right"}.svg`.
    const joined = (at: number) => words.has(stem.slice(at)) && ["${", '"'].some((end) => text.includes(stem.slice(0, at) + end));
    return text.includes(path) || layouts.includes(path) || [...stem].some((_, at) => joined(at));
  };
  expect(files.filter((file) => !file.endsWith(".js") && basename(file) !== "mod.json" && !named(file)).map(short)).toEqual([]);
});

// rustc can't see these: Rust gives them to the runtime's own script, and only that can call them.
test("the runtime's script uses every function and global there is for it", () => {
  const runtime = under("crates/apollo-shell/src").filter((file) => file.endsWith(".rs") && !short(file).includes("/tests/")).map((file) => read(file).split("\nmod tests {")[0]).join("\n").replace(/^\s*\/\/.*/gm, "");
  const given = /(?:\bset\(\s*"|\bglobalThis\.)(__\w+)(?:",|\s*=[^=])/g, used = runtime.replaceAll(given, "");
  // `__bench…` is behind cfg(test).
  const names = [...new Set([...runtime.matchAll(given)].map(([, name]) => name))].filter((name) => !name.startsWith("__bench"));
  expect(names.length).toBeGreaterThan(100);
  expect(names.filter((name) => !new RegExp(`\\b${name}\\b`).test(used))).toEqual([]);
});
