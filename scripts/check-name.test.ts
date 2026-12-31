import { test, expect } from "bun:test";
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

const root = new URL("..", import.meta.url).pathname;
// This file must pass the check too.
const old = "her" + "dr", command = "h" + "c", owner = "ForYou" + "zi";

// Runs the check on a repository with its real exceptions, and a line added to one file.
// `broken` is a git command that fails.
async function check(file?: string, line = "", broken = "") {
  const dir = await mkdtemp(join(tmpdir(), "check-name-"));
  try {
    for (const path of ["scripts/check-name", "scripts/install-windows.ps1", "README.md", "NOTICE", "src/brand.rs", "src/import.rs", "wiki/Install.md", "wiki/Install-zh-CN.md"]) {
      await mkdir(dirname(join(dir, path)), { recursive: true });
      await cp(join(root, path), join(dir, path));
    }
    if (file) {
      await mkdir(dirname(join(dir, file)), { recursive: true });
      await writeFile(join(dir, file), `${line}\n${await readFile(join(dir, file), "utf8").catch(() => "")}`);
    }
    for (const args of [["init", "-q"], ["add", "-A"]]) Bun.spawnSync(["git", "-C", dir, ...args]);
    await mkdir(join(dir, "bin"));
    await writeFile(join(dir, "bin/git"), `#!/bin/bash\n[[ $1 != "${broken}" ]] || exit 128\nexec "${Bun.which("git")}" "$@"\n`, { mode: 0o755 });
    const p = Bun.spawnSync(["bash", join(dir, "scripts/check-name")], { env: { ...process.env, PATH: `${join(dir, "bin")}:${process.env.PATH}` }, stdout: "pipe", stderr: "pipe" });
    return { code: p.exitCode, out: p.stdout.toString() };
  } finally {
    await rm(dir, { recursive: true });
  }
}

test("the old name is only where the plan has it", async () => {
  expect(await check()).toEqual({ code: 0, out: "" });
  // What brings settings over, and the page about it.
  for (const file of ["src/import.rs", "wiki/Install.md", "NOTICE"]) expect((await check(file, `${old} ${command}`)).code).toBe(0);
});

test("anywhere else it is found, also in vendored code, lock files and beside what is allowed", async () => {
  for (const file of ["src/a.rs", "vendor/kit/src/a.rs", "vendor/kit/LICENSE", "Cargo.lock", "bun.lock", "licenses/a.txt", "THIRD-PARTY-NOTICES", "tests/import.rs", "tests/a.txt", "README.md", "scripts/install-windows.ps1"]) {
    for (const line of [`run ${old} now`, `run ${command} now`]) {
      const { code, out } = await check(file, line);
      expect([file, code, out.includes(line)]).toEqual([file, 1, true]);
    }
  }
  expect((await check(`src/${old}.rs`)).code).toBe(1);
  expect((await check(`defaults/${command}.js`)).code).toBe(1);
}, 60_000); // 26 repositories: more than the usual 5 seconds on a busy machine.

test("the address the project had before is nowhere, also where the old name is allowed", async () => {
  for (const file of ["src/a.rs", "src/brand.rs", "NOTICE", "wiki/Install.md", "README.md"]) {
    for (const line of [`https://github.com/${owner}/apollo-app`, `com.${owner.toLowerCase()}.apollo`]) {
      const { code, out } = await check(file, line);
      expect([file, code, out.includes(line)]).toEqual([file, 1, true]);
    }
  }
}, 60_000);

test("a check that can't look is no pass", async () => {
  for (const broken of ["grep", "ls-files"]) expect([broken, (await check(undefined, "", broken)).code]).toEqual([broken, 1]);
});
