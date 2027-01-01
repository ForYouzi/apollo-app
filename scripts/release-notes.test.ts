import { afterAll, expect, test } from "bun:test";
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const dirs: string[] = [];
afterAll(() => { for (const dir of dirs) rmSync(dir, { recursive: true, force: true }); });
const env = { ...process.env, GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_NOSYSTEM: "1", GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@example.com", GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@example.com", GITHUB_REPOSITORY: "", SIGNED: "", NOTARIZED: "" };
const issues = [
  { number: 12, title: "Tabs lose *their* name", state_reason: "completed" }, { number: 9, title: "An older one", state_reason: "completed" },
  { number: 13, title: "Not done", state_reason: "not_planned" }, { number: 14, title: "The pull request", state_reason: "completed", pull_request: {} },
];

// A repository with two releases, and GitHub, which answers from two files.
function notes(tag = "v1.2.0", { text = "<!-- v1.2.0 -->\nTabs keep their names.\n", milestones = [{ title: "v1.2.0", number: 7 }], done = issues as unknown, fails = "", first = false, more = {} } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "release-notes-")); dirs.push(dir);
  for (const folder of ["scripts", "distribution", "bin"]) mkdirSync(join(dir, folder));
  copyFileSync(new URL("release-notes", import.meta.url).pathname, join(dir, "scripts/release-notes"));
  writeFileSync(join(dir, "distribution/whats-new.md"), text);
  writeFileSync(join(dir, "milestones.json"), JSON.stringify(milestones)); writeFileSync(join(dir, "issues.json"), JSON.stringify(done));
  writeFileSync(join(dir, "bin/gh"), `#!/bin/bash\n[[ $3 != *"/${fails || "nothing"}?"* ]] || exit 1\ncase $3 in */milestones\\?*) f=milestones ;; *milestone=7*) f=issues ;; *) exit 1 ;; esac\njq -r "$5" "${dir}/$f.json"\n`, { mode: 0o755 });
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir, env, stdio: "pipe" }), commit = (subject: string) => git("commit", "-q", "--allow-empty", "-m", subject);
  git("init", "-q", "-b", "main"); commit("feat: the start (#1)"); if (!first) git("tag", "v1.1.0");
  commit("fix: names of <tabs> (#15)"); git("tag", "v1.2.0-rc.1"); commit("docs: a word"); git("tag", "v1.2.0");
  const r = spawnSync("bash", [join(dir, "scripts/release-notes"), tag], { env: { ...env, PATH: `${join(dir, "bin")}:${process.env.PATH}`, ...more } });
  return { code: r.status, text: r.stdout.toString(), said: r.stderr.toString() };
}

test("the page has its parts in the order of all three projects", () => {
  const { code, text, said } = notes(), site = "https://github.com/apollo-dev-tools/apollo-app";
  expect([said, code]).toEqual(["", 0]);
  expect(text.match(/^#.*$/gm)).toEqual(["## What's new", "## Downloads", "## Resolved issues", "## Changes since v1.1.0", "## Verification"]);
  const part = (name: string) => text.split(/^## /m).find((part) => part.startsWith(name))!.split("\n").slice(2).join("\n").trim();
  expect(part("What's new")).toBe("Tabs keep their names.");
  expect(part("Resolved")).toBe(`- [#9](${site}/issues/9) An older one\n- [#12](${site}/issues/12) Tabs lose \\*their\\* name`);
  expect(part("Changes")).toBe(`- docs: a word\n- fix: names of \\<tabs\\> ([#15](${site}/pull/15))\n\n[Compare](${site}/compare/v1.1.0...v1.2.0)`);
  for (const file of ["apollo-app-1.2.0-macos-aarch64.zip", "apollo-app-1.2.0-windows-x86_64.zip", "SHA256SUMS"]) expect(part("Downloads")).toContain(`[${file}](${site}/releases/download/v1.2.0/${file})`);
  expect(part("Downloads")).toContain("signed ad hoc");
  expect(notes("v1.2.0", { more: { SIGNED: "true", NOTARIZED: "true" } }).text).toContain("notarized: it opens like any app");
});

test("nothing is left out in silence: what is missing stops it", () => {
  for (const [more, why] of [
    [{ text: "<!-- v1.1.0 -->\nOld news.\n" }, "the first line of"], [{ text: "<!-- v1.2.0 -->\n\n" }, "says nothing"], [{ text: "<!-- v1.2.0 -->\n## Fixed\n" }, "a heading of its own"],
    [{ fails: "milestones" }, "cannot read the milestones"], [{ milestones: [] }, "no milestone v1.2.0"],
    [{ fails: "issues" }, "cannot read the issues"], [{ done: issues.slice(2) }, "no issue of v1.2.0 is completed"], [{ first: true }, "no release before"],
  ] as const) {
    const { code, text, said } = notes("v1.2.0", more as any);
    expect([code, text, said.includes(why) ? why : said]).toEqual([1, "", why]);
  }
});

test("the text in the repository is about the version in Cargo.toml", async () => {
  const read = (path: string) => Bun.file(new URL(`../${path}`, import.meta.url)).text();
  expect((await read("distribution/whats-new.md")).split("\n")[0]).toBe(`<!-- v${/^version = "(.*)"/m.exec(await read("Cargo.toml"))![1]} -->`);
});
