import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

const read = (path: string) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");

test("the workflows, AGENTS.md and the wiki name the Rust version of rust-toolchain.toml", () => {
  const version = read("rust-toolchain.toml").match(/^channel = "(.+)"$/m)![1];
  for (const path of [".github/workflows/ci.yml", ".github/workflows/mac-app.yml", ".github/workflows/release.yml"]) {
    expect(read(path).match(/RUST_TOOLCHAIN: ([\d.]+)/)![1], path).toBe(version);
  }
  for (const path of ["AGENTS.md", "wiki/Building.md", "wiki/Building-zh-CN.md"]) {
    expect(read(path).match(/Rust (\d[\d.]*\d)/)![1], path).toBe(version);
  }
});
