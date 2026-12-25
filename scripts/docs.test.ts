import { describe, expect, test } from "bun:test";
import { checkExample, checkLanguages, checkMarkdown, checkTranslations, commandPage, type Reference } from "./docs";

const ref: Reference = {
  help: "Usage:\n  herdr-app status\n  herdr-app ls\n  herdr-app do <command> [args]\n  herdr-app commands\n  herdr-app --skill\n  herdr-app --version\n",
  commands: [{ name: "pane.split", about: "Split a pane.", args: [{ name: "direction", required: true }] }],
};

describe("CLI examples", () => {
  test("validates commands and named arguments without executing examples", () => {
    for (const source of ["herdr-app", "herdr-app ls", "herdr-app --help", "herdr-app --skill", "herdr-app do pane.split --direction right", `herdr-app do pane.split '{"direction":"right"}'`]) {
      expect(checkExample(source, ref)).toEqual([]);
    }
    expect(checkExample("herdr-app wat", ref)).toEqual(["unknown command or flag: wat"]);
    expect(checkExample("herdr-app ls && herdr-app wat", ref)).toEqual(["unknown command or flag: wat"]);
    expect(checkExample("herdr-app --wat", ref)).toHaveLength(1);
    expect(checkExample("herdr-app ls --wat", ref)).toHaveLength(1);
    expect(checkExample("herdr-app do pane.wat", ref)).toHaveLength(1);
    expect(checkExample("herdr-app do pane.split --wat right", ref)).toHaveLength(1);
    expect(checkExample("herdr-app do pane.split --direction=right", ref)).toContain("unknown flag for do: --direction=right");
    expect(checkExample("herdr-app do pane.split --direction='right'", ref)).toContain("unknown flag for do: --direction=right");
    expect(checkExample('herdr-app ls "--wat"', ref)).toEqual(["unknown flag for ls: --wat"]);
    expect(checkExample('herdr-app do pane.split "--wat" right', ref)).toEqual(["unknown flag for do: --wat"]);
    expect(checkExample('herdr-app do pane.split "--direction" "right"', ref)).toEqual([]);
    expect(checkExample("herdr-app do pane.split --direction", ref)).toEqual(["missing value for --direction"]);
  });

  test("ignores flags inside quotes and comments, and other programs", () => {
    expect(checkExample(`herdr-app do pane.split --direction '--not-a-flag' # --comment`, ref)).toEqual([]);
    expect(checkExample("curl --not-our-flag https://example.org", ref)).toEqual([]);
    expect(checkExample("herdr-app ls | other --not-our-flag", ref)).toEqual([]);
    expect(checkExample("herdr-app do pane.split --direction herdr-app", ref)).toEqual([]);
  });

  test("reports inline and fenced examples with file and line", () => {
    expect(checkMarkdown("README.md", "Text `herdr-app wat`.\n\n```sh\nherdr-app ls --wat\n```", ref)).toEqual([
      "README.md:1: unknown command or flag: wat",
      "README.md:4: unknown flag for ls: --wat",
    ]);
    expect(checkMarkdown("wiki/Example.md", "~~~sh\nherdr-app do pane.split \\\n  --wat right\n~~~", ref)).toEqual(["wiki/Example.md:2: unknown flag for do: --wat"]);
    expect(checkMarkdown("README.md", "Plain prose herdr-app wat is not code.", ref)).toEqual([]);
  });
});

test("command reference comes from the catalog", () => {
  const page = commandPage(ref.commands);
  expect(page).toContain("## `pane.split`");
  expect(page).toContain("| `direction` | yes |");
  expect(page).toContain("Split a pane.");
  expect(checkMarkdown("wiki/Commands.md", page, ref)).toEqual([]);
});

test("the Chinese command reference needs the Chinese text of every description", () => {
  const translated = { "Split a pane.": "拆分一个窗格。" };
  const page = commandPage(ref.commands, translated);
  expect(page).toContain("## `pane.split`\n\n拆分一个窗格。");
  expect(page).toContain("| `direction` | 是 |");
  expect(checkMarkdown("wiki/Commands-zh-CN.md", page, ref)).toEqual([]);
  expect(checkTranslations(ref.commands, translated)).toEqual([]);
  expect(checkTranslations(ref.commands, { "Old text.": "旧。" })).toEqual([
    "scripts/commands-zh-CN.json: no Chinese for pane.split: Split a pane.",
    "scripts/commands-zh-CN.json: no command says: Old text.",
  ]);
});

test("every wiki page has both languages", () => {
  const good = { "_Sidebar.md": "[A](A) [甲](A-zh-CN)", "A.md": "# A\n## B\n[中](A-zh-CN)", "A-zh-CN.md": "# 甲\n## 乙\n[En](A)" };
  expect(checkLanguages(good)).toEqual([]);
  expect(checkLanguages({ ...good, "_Sidebar.md": "[A](A)" })).toEqual(["wiki/_Sidebar.md: list A-zh-CN once"]);
  expect(checkLanguages({ ...good, "A-zh-CN.md": "# 甲\n[En](A)" })).toEqual(["wiki/A.md: headings differ from A-zh-CN.md"]);
  expect(checkLanguages({ ...good, "A-zh-CN.md": "# 甲\n## 乙" })).toEqual(["wiki/A-zh-CN.md: no link to A"]);
  expect(checkLanguages({ "_Sidebar.md": "[A](A)", "A.md": "# A" })).toEqual(["wiki/A.md: no A-zh-CN.md"]);
});
