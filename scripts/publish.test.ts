import { test, expect } from "bun:test";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const script = new URL("publish", import.meta.url).pathname;
// GitHub, in a folder: `state` is what the release is, `up` its files. FAILS uploads break off, and SPOILS changes one that is up.
const gh = `#!/bin/bash
echo "$*" >>"$THERE/calls"
case "$2" in
  view) [[ -e $THERE/state ]] || exit 1; cat "$THERE/state" ;;
  create) echo true >"$THERE/state" ;;
  upload)
    n=$(cat "$THERE/fails"); if ((n > 0)); then echo $((n - 1)) >"$THERE/fails"; exit 1; fi
    cp "$4" "$THERE/up/"; [[ "$4" != "$SPOILS" ]] || echo x >>"$THERE/up/$4" ;;
  download) cp "$THERE"/up/* "\${@: -1}" ;;
  edit) echo false >"$THERE/state" ;;
esac
`;

async function publish(tag: string, { fails = 0, spoils = "", state = "", extra = "", missing = "" } = {}) {
  const dir = await mkdtemp(join(tmpdir(), "publish-"));
  try {
    const there = join(dir, "there"), here = join(dir, "here");
    for (const folder of [join(there, "up"), here, join(dir, "bin")]) await mkdir(folder, { recursive: true });
    await writeFile(join(dir, "bin/gh"), gh, { mode: 0o755 });
    await writeFile(join(there, "fails"), `${fails}`);
    if (state) await writeFile(join(there, "state"), state);
    const version = tag.slice(1);
    for (const name of [`apollo-app-${version}-macos-aarch64.zip`, `apollo-app-${version}-windows-x86_64.zip`, extra]) if (name && name !== missing) await writeFile(join(here, name), name);
    await writeFile(join(dir, "text.md"), "What is new");
    const p = Bun.spawnSync(["bash", script, tag, here, join(dir, "text.md")], { env: { ...process.env, PATH: `${join(dir, "bin")}:${process.env.PATH}`, THERE: there, SPOILS: spoils, PUBLISH_PAUSE: "0" }, stdout: "pipe", stderr: "pipe" });
    const read = (name: string) => readFile(join(there, name), "utf8").catch(() => "");
    return { code: p.exitCode, state: (await read("state")).trim(), calls: (await read("calls")).trim().split("\n"), sums: await read("up/SHA256SUMS"), said: p.stderr.toString() };
  } finally {
    await rm(dir, { recursive: true });
  }
}

test("a release is public only when all its files are there", async () => {
  const done = await publish("v1.2.3", { fails: 2 });
  expect([done.code, done.state, done.sums.trim().split("\n").length]).toEqual([0, "false", 2]);
  expect(done.calls.map(call => call.split(" ")[1])).toEqual(["view", "create", "upload", "upload", "upload", "upload", "upload", "download", "edit"]);
  expect(done.calls[1]).toContain("--draft --verify-tag");
  expect(done.calls.at(-1)).toContain("--draft=false --latest");
});

test("a tag with a dash is a prerelease, and a draft that is there goes on", async () => {
  const done = await publish("v1.2.3-rc.1", { state: "true" });
  expect([done.code, done.state, done.calls.some(call => call.includes("create"))]).toEqual([0, "false", false]);
  expect(done.calls.at(-1)).toContain("--draft=false --prerelease");
});

test("it stops at the first error, and nobody sees a half release", async () => {
  for (const [more, state, why] of [
    [{ fails: 5 }, "true", "did not go up"],
    [{ spoils: "apollo-app-1.2.3-windows-x86_64.zip" }, "true", "is not what is here"],
    [{ extra: "notes.txt" }, "", "other files"],
    [{ missing: "apollo-app-1.2.3-macos-aarch64.zip" }, "", "is missing"],
    [{ state: "false" }, "false", "public already"],
  ] as const) {
    const done = await publish("v1.2.3", more);
    expect([done.code, done.state, done.said.includes(why), done.calls.some(call => call.startsWith("release edit"))]).toEqual([1, state, true, false]);
  }
});
