import { test, expect } from "bun:test";
import { chmod, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const script = new URL("on-core", import.meta.url).pathname;

// Runs the script with a stand-in for the core and one for the test program, which has the tests
// `one_on_a_real_core` and `two_on_a_real_core` and says where each of them ran.
async function run(tests: string[], { has = ["one", "two"], result = "ok. 1 passed; 0 failed; 0 ignored", list = 0 } = {}) {
  const dir = await mkdtemp(join(tmpdir(), "on-core-"));
  let left: string[] = [];
  try {
    const bin = join(dir, "bin"), program = join(dir, "program");
    await mkdir(bin);
    await writeFile(join(bin, "apollo-core"), "#!/bin/bash\n");
    await writeFile(join(bin, "apc"), `#!/bin/bash\necho "$APC_SESSION $*" >> "${dir}/stopped"\n`);
    await writeFile(program, `#!/bin/bash
names=(${has.map((name) => `${name}_on_a_real_core`).join(" ")})
if [[ $1 == --list ]]; then for name in "\${names[@]}"; do echo "$name: test"; done; exit ${list}; fi
for name in "\${names[@]}"; do
  [[ $name == "$2" ]] || continue
  echo "ran $name in $HOME with $APC_SESSION, home there: $([[ -e $APOLLO_APP_HOME ]] && echo yes || echo no)"
  mkdir "$APOLLO_APP_HOME"
  echo "test result: ${result}; 0 measured; 9 filtered out"
  exit
done
echo "running 0 tests"
echo "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 10 filtered out"
`);
    for (const file of [join(bin, "apollo-core"), join(bin, "apc"), program]) await chmod(file, 0o755);
    const p = Bun.spawnSync(["bash", script, program, ...tests], { env: { PATH: "/usr/bin:/bin", APC_BIN: bin }, stdout: "pipe", stderr: "pipe" });
    const out = p.stdout.toString();
    left = [...out.matchAll(/^left: (.*)$/gm)].map((m) => m[1]!);
    return {
      code: p.exitCode, left, err: p.stderr.toString(),
      ran: [...out.matchAll(/^ran (\w+)_on_a_real_core in (\S+) with (\S+), home there: (\w+)$/gm)].map(([, name, home, session, there]) => ({ name, home, session, there })),
      stopped: (await Bun.file(join(dir, "stopped")).text().catch(() => "")).trim().split("\n"),
    };
  } finally {
    await rm(dir, { recursive: true });
    for (const folder of left) if (/^\/var\/tmp\/apollo-on-core\.\w+$/.test(folder)) await rm(folder, { recursive: true });
  }
}

test("each test has a home and a core session of its own, and the folders stay", async () => {
  const r = await run([]);
  expect(r.code).toBe(0);
  expect(r.ran.map(({ name, there }) => [name, there])).toEqual([["one", "no"], ["two", "no"]]);
  expect(new Set(r.ran.map(({ session }) => session)).size).toBe(2);
  for (const { session } of r.ran) expect(session).toStartWith("dev-");
  expect(r.left).toEqual(r.ran.map(({ home }) => home!));
  expect(r.stopped).toEqual(r.ran.map(({ session }) => `${session} server stop`));
});

test("a test that isn't there, is ignored or fails is a failure", async () => {
  expect(await run(["one_on_a_real_core", "gone_on_a_real_core"])).toMatchObject({ code: 1, err: expect.stringContaining("gone_on_a_real_core") });
  expect((await run(["one_on_a_real_core"], { result: "ok. 0 passed; 0 failed; 1 ignored" })).code).toBe(1);
  expect((await run(["one_on_a_real_core"], { result: "FAILED. 0 passed; 1 failed; 0 ignored" })).code).toBe(1);
  // A program without such tests, and one that ends in the middle of its list.
  expect(await run([], { list: 101 })).toMatchObject({ code: 1, ran: [] });
  expect((await run([], { has: [] })).code).toBe(1);
});
