import { test, expect } from "bun:test";
import { createHash } from "node:crypto";
import { mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const scripts = new URL(".", import.meta.url).pathname;
async function inFolder(run: (dir: string) => Promise<void>) {
  const dir = await mkdtemp(join(tmpdir(), "packaging-"));
  try { await run(dir); } finally { await rm(dir, { recursive: true }); }
}

test("an app with a folder of the computer that built it is no package", () => inFolder(async dir => {
  const app = join(dir, "Apollo.app/Contents/MacOS");
  await mkdir(app, { recursive: true });
  const looks = (...folders: string[]) => Bun.spawnSync(["bash", join(scripts, "no-paths"), join(dir, "Apollo.app"), ...folders], { stderr: "pipe" });
  await writeFile(join(app, "Apollo"), Buffer.from("\0\xff/cargo/registry/src\0/home/me.rs\0/Users/median\0", "latin1"));
  expect(looks("/Users/me", "/Users/me/.cargo").exitCode).toBe(0);
  await writeFile(join(app, "Apollo"), Buffer.from("\0\xff/Users/me/.cargo/registry/src\0", "latin1"));
  const found = looks("/Users/me", "/work");
  expect([found.exitCode, found.stderr.toString().includes("/Users/me/")]).toEqual([1, true]);
  // One that can't be read is no pass.
  const none = Bun.spawnSync(["bash", join(scripts, "no-paths"), join(dir, "none"), "/Users/me"], { stderr: "pipe" });
  expect([none.exitCode, none.stderr.toString().includes("could not look")]).toEqual([1, true]);
}));

test("the package has its paths taken out, and is looked through before it is signed", async () => {
  const text = await readFile(join(scripts, "package"), "utf8");
  const [build, look, sign] = ["cargo build --release", 'scripts/no-paths "$app" "$HOME" "$cargo_home" "$root"', 'scripts/mac-sign "$app"'].map(part => text.indexOf(part));
  expect(text.indexOf("--remap-path-prefix")).toBeGreaterThan(0);
  expect(text.indexOf("--remap-path-prefix")).toBeLessThan(build);
  expect(build).toBeLessThan(look);
  expect(look).toBeLessThan(sign);
});

// The core that tests get. Windows has other archives.
test.skipIf(process.platform === "win32")("the download of apollo-core leaves nothing but the core", () => inFolder(async dir => {
  const [release, temp, bin] = ["release", "temp", "bin"].map(name => join(dir, name));
  for (const folder of [release, temp, bin]) await mkdir(folder);
  await writeFile(join(release, "apollo-core"), "#!/bin/sh\necho apollo-core 9\n", { mode: 0o755 });
  const names = ["linux-x86_64", "linux-aarch64", "macos-aarch64"].map(system => `apollo-core-${system}.tar.gz`);
  for (const name of names) Bun.spawnSync(["tar", "czf", join(release, name), "-C", release, "apollo-core"]);
  const sums = await Promise.all(names.map(async name => `${createHash("sha256").update(await readFile(join(release, name))).digest("hex")}  ${name}\n`));
  // The last two arguments are where it goes and where it comes from.
  await writeFile(join(bin, "curl"), `#!/bin/bash\ncp "${release}/$(basename "\${@: -1}")" "\${@: -2:1}"\n`, { mode: 0o755 });
  await writeFile(join(bin, "mktemp"), `#!/bin/bash\nmkdir "${temp}/got" && echo "${temp}/got"\n`, { mode: 0o755 });
  for (const [good, code] of [[true, 0], [false, 1]] as const) {
    await writeFile(join(release, "SHA256SUMS"), good ? sums.join("") : sums.join("").replace(/^./gm, "x"));
    const out = join(dir, `out-${good}`);
    const p = Bun.spawnSync(["bash", join(scripts, "ci-core"), out], { env: { ...process.env, PATH: `${bin}:${process.env.PATH}` }, stdout: "pipe", stderr: "pipe" });
    expect([good, p.exitCode, await readdir(temp), (await readdir(out)).sort()]).toEqual([good, code, [], good ? ["apc", "apollo-core"] : []]);
  }
}));
