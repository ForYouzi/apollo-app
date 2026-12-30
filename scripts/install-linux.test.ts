import { test, expect } from "bun:test";
import { chmod, lstat, mkdir, mkdtemp, readFile, readlink, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const script = new URL("install-linux", import.meta.url).pathname;
const build = resolve(script, "../../target/release/apollo-app");

// Runs the installer with a build that does nothing, in a home of its own. `before` puts
// something at ~/.local/bin/apollo-app first.
async function install(before?: (link: string) => Promise<unknown>) {
  const home = await mkdtemp(join(tmpdir(), "install-linux-"));
  try {
    const bin = join(home, "bin"), link = join(home, ".local/bin/apollo-app");
    await mkdir(bin);
    await mkdir(join(home, ".local/bin"), { recursive: true });
    for (const [name, body] of [["uname", "echo Linux"], ["cargo", ""], ["update-desktop-database", ""], ["gtk-update-icon-cache", ""], ["dbus-send", ""]]) {
      await writeFile(join(bin, name!), `#!/bin/bash\n${body}\n`);
      await chmod(join(bin, name!), 0o755);
    }
    await before?.(link);
    const p = Bun.spawnSync(["bash", script], { env: { PATH: `${bin}:/usr/bin:/bin`, HOME: home }, stderr: "pipe", stdout: "pipe" });
    const at = await lstat(link);
    const id = Bun.spawnSync(["bash", resolve(script, "../brand-plist"), "--const", "APP_ID"]).stdout.toString().trim();
    return {
      code: p.exitCode, err: p.stderr.toString(),
      leads: at.isSymbolicLink() ? await readlink(link) : undefined,
      text: at.isFile() ? await readFile(link, "utf8") : undefined,
      empty: at.isDirectory() ? !(await lstat(join(link, "apollo-app")).catch(() => null)) : undefined,
      exec: (await readFile(join(home, `.local/share/applications/${id}.desktop`), "utf8")).match(/^Exec=(.*)$/m)![1]!.replace(home, "~"),
    };
  } finally {
    await rm(home, { recursive: true });
  }
}

test("the command is linked, and a link of ours is replaced", async () => {
  for (const before of [undefined, (link: string) => symlink("/gone/apollo-app/target/release/apollo-app", link), (link: string) => symlink(build, link)]) {
    const r = await install(before);
    expect(r).toMatchObject({ code: 0, leads: build, exec: "~/.local/bin/apollo-app" });
  }
});

test("somebody's own file, folder or link stays, and the launcher opens this build", async () => {
  const kept = { code: 0, exec: `"${build}"`, err: expect.stringContaining("isn't a link to a build of Apollo") };
  expect(await install((link) => writeFile(link, "mine"))).toMatchObject({ ...kept, text: "mine" });
  expect(await install((link) => mkdir(link))).toMatchObject({ ...kept, empty: true });
  for (const theirs of ["/opt/theirs/apollo-app", "/opt/target/release/other"]) {
    expect(await install((link) => symlink(theirs, link))).toMatchObject({ ...kept, leads: theirs });
  }
});
