//! The pictures in README.md, of this version only: `scripts/look` draws them into a folder.
//! Everything in them is invented.
use super::*;

pub(super) const WINDOW: Size<Pixels> = Size { width: px(1280.), height: px(760.) };
/// The window is drawn at twice its size, and made smaller for the page.
const PICTURE: (u32, u32) = (1600, 950);

/// What every picture of Apollo is drawn with: code, and everything else. They are on the maintainer's Mac.
const FONTS: [&str; 2] = ["Rec Mono St.Helens", "Rec Sans Mt.Baker"];

const DEV: &str = "$ bun run dev\r
\x1b[90m[storefront]\x1b[0m listening on \x1b[4;36mhttp://localhost:3000\x1b[0m\r
\x1b[90m12:19:03\x1b[0m  \x1b[32m200\x1b[0m  GET  /products         \x1b[90m24ms\x1b[0m\r
\x1b[90m12:19:06\x1b[0m  \x1b[32m200\x1b[0m  GET  /cart             \x1b[90m6ms\x1b[0m\r
\x1b[90m12:19:09\x1b[0m  \x1b[32m201\x1b[0m  POST /cart/checkout    \x1b[90m12ms\x1b[0m\r
\x1b[90m12:19:12\x1b[0m  \x1b[32m200\x1b[0m  GET  /products/1       \x1b[90m40ms\x1b[0m\r
\x1b[90m12:19:15\x1b[0m  \x1b[32m304\x1b[0m  GET  /cart             \x1b[90m8ms\x1b[0m\r
\x1b[90m12:19:18\x1b[0m  \x1b[32m200\x1b[0m  GET  /products         \x1b[90m37ms\x1b[0m\r
\x1b[90m12:19:21\x1b[0m  \x1b[32m200\x1b[0m  GET  /cart             \x1b[90m5ms\x1b[0m\r
\x1b[90m12:19:24\x1b[0m  \x1b[32m201\x1b[0m  POST /cart/checkout    \x1b[90m14ms\x1b[0m\r
\x1b[90m12:19:27\x1b[0m  \x1b[32m200\x1b[0m  GET  /products/2       \x1b[90m31ms\x1b[0m\r
\x1b[90m12:19:30\x1b[0m  \x1b[32m304\x1b[0m  GET  /products         \x1b[90m4ms\x1b[0m\r
\x1b[90m12:19:33\x1b[0m  \x1b[32m200\x1b[0m  GET  /cart             \x1b[90m7ms\x1b[0m\r
\x1b[90m12:19:36\x1b[0m  \x1b[32m200\x1b[0m  GET  /products/1       \x1b[90m28ms\x1b[0m\r\n";

const TREE: &str = "{shop}git status --short\r
 \x1b[31mM\x1b[0m src/lib/price.ts\r
 \x1b[31mM\x1b[0m tests/cart.test.ts\r
{shop}eza --tree --icons=never src tests\r
\x1b[1;36msrc\x1b[0m\r
\x1b[90m├──\x1b[0m \x1b[1;36mlib\x1b[0m\r
\x1b[90m│   └──\x1b[0m \x1b[1;33mprice.ts\x1b[0m\r
\x1b[90m├──\x1b[0m \x1b[1;36mroutes\x1b[0m\r
\x1b[90m│   ├──\x1b[0m \x1b[1;33mcart.ts\x1b[0m\r
\x1b[90m│   └──\x1b[0m \x1b[1;33mproducts.ts\x1b[0m\r
\x1b[90m└──\x1b[0m \x1b[1;33mserver.ts\x1b[0m\r
\x1b[1;36mtests\x1b[0m\r
\x1b[90m└──\x1b[0m \x1b[1;33mcart.test.ts\x1b[0m\r
{shop}";

/// What git says of the storefront `scripts/look` makes.
const DIFF: &str = "{shop}git --no-pager diff --color=always src/lib/price.ts\r
\x1b[1mdiff --git a/src/lib/price.ts b/src/lib/price.ts\r
index 1b8cc1e..2b56073 100644\r
--- a/src/lib/price.ts\r
+++ b/src/lib/price.ts\x1b[0m\r
\x1b[36m@@ -1,2 +1,7 @@\x1b[0m\r
 export type Item = { price: number; qty: number };\r
\x1b[31m-export const total = (items: Item[]) => items.reduce((s, i) => s + i.price * i.qty, 0);\x1b[0m\r
\x1b[32m+\r
+/** Total in cents, with an optional discount between 0 and 1. */\r
+export const total = (items: Item[], discount = 0) => {\r
+  const sum = items.reduce((s, i) => s + i.price * i.qty, 0);\r
+  return Math.round(sum * (1 - discount));\r
+};\x1b[0m\r
{shop}bun test 2>&1 | tail -5\r
\r
 2 pass\r
 0 fail\r
 2 expect() calls\r
Ran 2 tests across 1 file. [108.00ms]\r
{shop}";

const API: &str = "{api}bun run api\r
\x1b[90m[api]\x1b[0m listening on \x1b[4;36mhttp://localhost:4000\x1b[0m\r
\x1b[90m12:24:04\x1b[0m  \x1b[32m302\x1b[0m  POST /login      \x1b[90m18ms\x1b[0m\r
\x1b[90m12:24:08\x1b[0m  \x1b[32m200\x1b[0m  GET  /me         \x1b[90m5ms\x1b[0m\r
\x1b[90m12:24:12\x1b[0m  \x1b[32m200\x1b[0m  GET  /orders     \x1b[90m22ms\x1b[0m\r
\x1b[90m12:24:16\x1b[0m  \x1b[32m201\x1b[0m  POST /orders     \x1b[90m31ms\x1b[0m\r
\x1b[90m12:24:20\x1b[0m  \x1b[32m200\x1b[0m  GET  /me         \x1b[90m4ms\x1b[0m\r
\x1b[90m12:24:24\x1b[0m  \x1b[32m401\x1b[0m  GET  /admin      \x1b[90m2ms\x1b[0m\r
\x1b[90m12:24:28\x1b[0m  \x1b[32m302\x1b[0m  POST /login      \x1b[90m16ms\x1b[0m\r
\x1b[90m12:24:32\x1b[0m  \x1b[32m200\x1b[0m  GET  /orders     \x1b[90m19ms\x1b[0m\r\n";

const LOG: &str = "{api}git log --oneline -3; git status --short\r
\x1b[33mc387eed (\x1b[1;36mHEAD\x1b[0;33m -> \x1b[1;32mlogin-fix\x1b[0;33m)\x1b[0m Keep the session on redirect\r
\x1b[33m1422a3e (\x1b[1;32mmain\x1b[0;33m)\x1b[0m Send people back where they were\r
\x1b[33mce8c39f\x1b[0m Start the api\r
 \x1b[31mM\x1b[0m redirect.ts\r
\x1b[31m??\x1b[0m notes.md\r
{api}bun test 2>&1 | tail -4\r
 2 pass\r
 0 fail\r
 2 expect() calls\r
Ran 2 tests across 1 file. [8.00ms]\r
{api}";

/// An agent that another one started, in the middle of its work.
const CART_TESTS: &str = "\x1b[1mWrite tests for the cart discount.\x1b[0m\r
\r
\x1b[38;5;174m●\x1b[0m I'll read how the total is added up, then test it with a discount.\r
\r
\x1b[32m●\x1b[0m \x1b[1mRead\x1b[0m(src/lib/price.ts)\r
  \x1b[90m└ 7 lines\x1b[0m\r
\r
\x1b[32m●\x1b[0m \x1b[1mUpdate\x1b[0m(tests/cart.test.ts)\r
  \x1b[90m└ 1 line added\x1b[0m\r
    \x1b[90m4\x1b[0m \x1b[32m+ test(\"takes a discount off\", () => expect(total([{ price: 999, qty: 1 }], 0.1)).toBe(899));\x1b[0m\r
\r
\x1b[32m●\x1b[0m \x1b[1mRun\x1b[0m(bun test)\r
  \x1b[90m└ 2 pass, 0 fail\x1b[0m\r
\r
\x1b[38;5;174m●\x1b[0m Both pass. Next are the edges: no discount, all of it, and one that leaves half a cent.\r
\r
\x1b[33m* Writing tests...\x1b[0m \x1b[90m4m · esc to interrupt\x1b[0m\r
\x1b[?7l\x1b[999;1H\x1b[3A{rule}\r
> Also try an empty cart\x1b7\r
{rule}\r
  \x1b[33m⏵⏵ accept edits on\x1b[0m \x1b[90m(shift+tab to cycle)\x1b[0m\x1b[?7h\x1b8";

const DISCOUNT: &str = "\x1b[1mAdd a discount to the cart, with tests.\x1b[0m\r\n\r
\x1b[38;5;174m●\x1b[0m The total takes a discount now. One agent writes the tests, another one checks the rounding.\r\n";

/// The same one on its way, in half a window.
const CART_PAGE: &str = "\x1b[1mAdd a discount to the cart, with tests.\x1b[0m\r
\r
\x1b[32m●\x1b[0m \x1b[1mRead\x1b[0m(src/lib/price.ts)\r
  \x1b[90m└ 2 lines\x1b[0m\r
\r
\x1b[32m●\x1b[0m \x1b[1mUpdate\x1b[0m(src/lib/price.ts)\r
  \x1b[90m└ 6 lines added, 1 removed\x1b[0m\r
    \x1b[90m4\x1b[0m \x1b[32m+ export const total = (items, discount = 0) => {\x1b[0m\r
    \x1b[90m6\x1b[0m \x1b[32m+   return Math.round(sum * (1 - discount));\x1b[0m\r
\r
\x1b[38;5;174m●\x1b[0m The total takes a discount now. Another agent writes\r
  the tests. Next is the cart page.\r
\r
\x1b[32m●\x1b[0m \x1b[1mRead\x1b[0m(src/routes/cart.ts)\r
  \x1b[90m└ 31 lines\x1b[0m\r
\r
\x1b[33m* Editing the cart page...\x1b[0m \x1b[90m14m · esc to interrupt\x1b[0m\r\n";

/// One on devbox that needs the person.
const REDIRECT: &str = "\x1b[1mPeople land on / after they log in. Fix the redirect.\x1b[0m\r
\r
\x1b[32m●\x1b[0m \x1b[1mRead\x1b[0m(redirect.ts)\r
  \x1b[90m└ 24 lines\x1b[0m\r
\r
\x1b[32m●\x1b[0m \x1b[1mUpdate\x1b[0m(redirect.ts)\r
  \x1b[90m└ 1 line added, 1 removed\x1b[0m\r
    \x1b[90m9\x1b[0m \x1b[32m+ return redirect(session.cameFrom ?? \"/orders\");\x1b[0m\r
\r
\x1b[32m●\x1b[0m \x1b[1mRun\x1b[0m(bun test)\r
  \x1b[90m└ 2 pass, 0 fail\x1b[0m\r
\r
\x1b[38;5;174m●\x1b[0m It sends people back to where they were.\r
\r
\x1b[1mRun this command?\x1b[0m\r
  git push origin login-fix\r
\r
\x1b[33m> 1. Yes\x1b[0m\r
  2. Yes, and don't ask again for git push\r
  3. No, and say what to do instead\r\n";

const INSTALL: &str = "\x1b[1mWrite the install page. Keep it short.\x1b[0m\r
\r
\x1b[32m●\x1b[0m \x1b[1mRead\x1b[0m(README.md)\r
  \x1b[90m└ 48 lines\x1b[0m\r
\r
\x1b[32m●\x1b[0m \x1b[1mWrite\x1b[0m(docs/install.md)\r
  \x1b[90m└ 36 lines\x1b[0m\r
\r
\x1b[38;5;174m●\x1b[0m The page is in docs/install.md. It has three steps:\r
\r
  1. Download it for your system.\r
  2. Open it.\r
  3. Pick a folder for your first project.\r
\r
  A link at the end leads to the settings.\r
\r
\x1b[90m>\x1b[0m ";

/// What core writes into the terminals of a machine whose line is lost.
const LOST: &str = "\x18\r\x1b[0m\x1b[2K[line to devbox lost; reconnecting...]";

fn screens(of: &[(&str, &str)]) -> HashMap<String, String> {
    let prompt = |folder: &str, branch: &str| format!("\x1b[1;32m{folder}\x1b[0m \x1b[90m{branch}\x1b[0m $ ");
    of.iter().map(|(terminal, text)| ((*terminal).to_owned(), text.replace("{shop}", &prompt("storefront", "discount")).replace("{api}", &prompt("api", "login-fix")).replace("{rule}", &format!("\x1b[90m{}\x1b[0m", "─".repeat(220))))).collect()
}

fn labels(space: &str, tab: &str) -> Value { json!({ "apollo.space": space, "apollo.tab": tab }) }

/// An agent that `starter` started: it has no pane, and the name it was given.
fn child(address: &str, name: &str, cwd: &str, argv: &[&str], status: (&str, &str), starter: &str) -> Value {
    let mut child = terminal(address, "", cwd, argv, Some(status), json!({ "apollo.name": name, "apollo.name-kind": argv[0] }));
    child["parent"] = starter.into();
    child
}

/// The names that core gives these: by a person, else by the title of the session, else by the folder and the number
/// of the pane. A tab is called after its first agent, else after its first terminal.
fn called(mut world: World) -> World {
    let folder = |t: &Value| t["cwd"].as_str().unwrap().rsplit('/').next().unwrap().to_owned();
    let given = |t: &Value| t["labels"]["apollo.name"].as_str().map(str::to_owned);
    for (machine, document) in &world.documents {
        for space in document["spaces"].as_array().unwrap() {
            let space_name = space["name"].as_str().unwrap();
            for tab in space["tabs"].as_array().unwrap() {
                let node: Node = serde_json::from_value(tab["root"].clone()).unwrap();
                let mut all = Vec::new();
                for pane in node.panes() {
                    let address = model::addresses(pane).remove(0);
                    let address = if machine.is_empty() { address } else { format!("{machine}/{address}") };
                    let t = world.terminals.iter().position(|t| t["address"] == address.as_str()).unwrap();
                    let record = &world.terminals[t];
                    let title = record["title"].as_str().unwrap().trim_start_matches("\u{2733} ");
                    let number = pane.id.rsplit('p').next().unwrap();
                    let short = given(record).unwrap_or_else(|| if record["status"].is_null() || title.is_empty() { format!("{} #{number}", folder(record)) } else { title.to_owned() });
                    all.push((t, short, !record["status"].is_null()));
                }
                let first = all.iter().find(|(.., agent)| *agent).unwrap_or(&all[0]).1.clone();
                let tab_name = tab["name"].as_str().filter(|name| !name.is_empty()).map_or(first, str::to_owned);
                for (t, short, _) in all {
                    let t = &mut world.terminals[t];
                    let named = given(t).is_some();
                    t["names"] = json!({ "agent": if named { short.clone() } else { format!("{space_name} \u{b7} {short}") }, "short": short, "given": named, "tab": tab_name, "workspace": space_name, "folder": folder(t), "cwd": t["cwd"] });
                }
            }
        }
    }
    for t in world.terminals.iter_mut().filter(|t| t["parent"].is_string()) {
        t["names"] = json!({ "agent": given(t), "short": given(t), "given": true, "folder": folder(t), "cwd": t["cwd"] });
    }
    world
}

/// A project of this computer: three spaces, with an agent of another kind or state in each. One of
/// them started two more, one has a name from a person, one is new and has nothing to do yet, and one goes to the
/// background (`on_this_computer`).
fn here(home: &str) -> World {
    let at = |folder: &str| format!("{home}/{folder}");
    let (shop, docs, infra) = (at("storefront"), at("docs-site"), at("infra"));
    World {
        terminals: vec![
            terminal("t1", "zsh", &shop, &["zsh"], None, labels("w1", "w1:t1")),
            terminal("t2", "zsh", &shop, &["zsh"], None, labels("w1", "w1:t1")),
            terminal("t3", "zsh", &shop, &["zsh"], None, labels("w1", "w1:t2")),
            terminal("t4", "✳ Add a cart discount", &shop, &["claude"], Some(("claude-code", "working")), labels("w1", "w1:t3")),
            terminal("t5", "Read the discount change", &shop, &["codex"], Some(("codex", "blocked")), json!({ "apollo.space": "w1", "apollo.tab": "w1:t4", "apollo.name": "Reviewer", "apollo.name-kind": "codex" })),
            terminal("t6", "✳ Write the install page", &docs, &["claude"], Some(("claude-code", "idle")), labels("w2", "w2:t1")),
            terminal("t7", "Move CI to arm64", &infra, &["copilot"], Some(("copilot", "working")), labels("w3", "w3:t1")),
            child("t8", "Write the cart tests", &shop, &["claude"], ("claude-code", "working"), "t4"),
            child("t9", "Check the rounding", &shop, &["codex"], ("codex", "idle"), "t4"),
            terminal("t12", "", &shop, &["claude"], Some(("claude-code", "idle")), labels("w1", "w1:t5")),
            // Without labels: with those of a tab, the window would put it back there.
            terminal("t11", "✳ Look for dead links", &docs, &["claude"], Some(("claude-code", "working")), json!({})),
        ],
        screens: screens(&[("t1", DEV), ("t2", TREE), ("t3", DIFF), ("t4", DISCOUNT), ("t6", INSTALL), ("t8", CART_TESTS)]),
        documents: [(String::new(), json!({ "spaces": [
            { "id": "w1", "name": "storefront", "folder": shop, "tabs": [
                tab("w1:t1", "dev server", "row", &[("w1:p1", "t1", ""), ("w1:p3", "t2", "")]), tab("w1:t2", "tests", "row", &[("w1:p4", "t3", "")]),
                tab("w1:t3", "", "row", &[("w1:p5", "t4", "")]), tab("w1:t4", "", "row", &[("w1:p6", "t5", "")]), tab("w1:t5", "", "row", &[("w1:p2", "t12", "")]),
            ] },
            { "id": "w2", "name": "docs-site", "folder": docs, "tabs": [tab("w2:t1", "", "row", &[("w2:p1", "t6", "")]), tab("w2:t2", "", "row", &[("w2:p2", "t11", "")])] },
            { "id": "w3", "name": "infra", "folder": infra, "tabs": [tab("w3:t1", "", "row", &[("w3:p1", "t7", "")])] },
        ] }))].into(),
        machines: json!({ "machines": [] }),
        ..Default::default()
    }
}

/// A project here, and two on devbox. An agent on each started another one.
fn with_devbox(home: &str, lost: bool) -> World {
    let (shop, api, training) = (format!("{home}/storefront"), "/home/me/api", "/home/me/training");
    let after = if lost { LOST } else { "" };
    World {
        terminals: vec![
            terminal("t1", "✳ Add a cart discount", &shop, &["claude"], Some(("claude-code", "working")), labels("w1", "w1:t1")),
            terminal("devbox/t1", "zsh", api, &["zsh"], None, labels("w1", "w1:t1")),
            terminal("devbox/t2", "zsh", api, &["zsh"], None, labels("w1", "w1:t1")),
            terminal("devbox/t3", "✳ Fix the login redirect", api, &["claude"], Some(("claude-code", "blocked")), labels("w1", "w1:t2")),
            terminal("devbox/t4", "Resume from a checkpoint", training, &["copilot"], Some(("copilot", "working")), labels("w2", "w2:t1")),
            child("t2", "Write the cart tests", &shop, &["claude"], ("claude-code", "working"), "t1"),
            child("devbox/t5", "Test the redirect", api, &["claude"], ("claude-code", "idle"), "devbox/t3"),
        ],
        screens: screens(&[("t1", CART_PAGE), ("devbox/t3", REDIRECT), ("devbox/t1", &format!("{API}{after}")), ("devbox/t2", &format!("{LOG}{after}"))]),
        documents: [
            (String::new(), json!({ "spaces": [{ "id": "w1", "name": "storefront", "folder": shop, "tabs": [tab("w1:t1", "", "row", &[("w1:p1", "t1", "")])] }] })),
            ("devbox".into(), json!({ "spaces": [
                { "id": "w1", "name": "api", "folder": api, "tabs": [tab("w1:t1", "api server", "row", &[("w1:p1", "t1", ""), ("w1:p2", "t2", "")]), tab("w1:t2", "", "row", &[("w1:p3", "t3", "")])] },
                { "id": "w2", "name": "training", "folder": training, "tabs": [tab("w2:t1", "", "row", &[("w2:p1", "t4", "")])] },
            ] })),
        ].into(),
        files: vec![format!("{api}/redirect.ts")],
        ..Default::default()
    }
}

fn devbox(world: &mut World, state: &str, minutes: u64) {
    world.machines = json!({ "machines": [{ "id": "c1", "name": "devbox", "target": "me@devbox", "state": state, "why": (state != "connected").then_some("connect to devbox: timed out"),
        "version": "9.9.9", "since_ms": minutes_ago(minutes) }] });
    // The command the mods ask answers the same.
    std::fs::write(mods::home().parent().unwrap().join("bin/machines.json"), world.machines.to_string()).unwrap();
}

/// The window shows whole minutes, so a run may take one (see `readme`).
fn minutes_ago(minutes: u64) -> u64 { model::now_ms() - minutes * 60_000 - 1_000 }

fn shoot(look: &mut Look, name: &str) {
    look.settle();
    let picture = image::DynamicImage::from(look.image()).resize_exact(PICTURE.0, PICTURE.1, image::imageops::FilterType::Lanczos3).into_rgb8();
    let path = look.out.join(format!("{name}.png"));
    let file = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    // Text on one color is smallest without a filter.
    let png = image::codecs::png::PngEncoder::new_with_quality(file, image::codecs::png::CompressionType::Best, image::codecs::png::FilterType::NoFilter);
    picture.write_with_encoder(png).unwrap();
    println!("{}", path.display());
}

/// Does nothing without `APOLLO_LOOK`, the folder the pictures go to: `scripts/look` sets it. A run for each world, since a process has one.
#[::std::prelude::v1::test]
fn readme() {
    let Some(out) = std::env::var_os("APOLLO_LOOK").map(PathBuf::from) else { return };
    let run = std::env::var("APOLLO_LOOK_KIND").unwrap();
    let home = mods::home().to_str().unwrap().to_owned();
    mods::write_workspace().unwrap();
    std::fs::write(settings::path(), json!({ "appearance": "dark", "font": FONTS[0], "ui_font": FONTS[1] }).to_string()).unwrap();
    // Since when each agent does what it does.
    let start = Instant::now();
    let (mut world, since) = if run == "readme-here" {
        (called(here(&home)), vec![("t5", "blocked", 2), ("t7", "working", 6), ("t4", "working", 14), ("t6", "idle", 41), ("t8", "working", 4), ("t9", "idle", 3), ("t11", "working", 22), ("t12", "idle", 1)])
    } else {
        (called(with_devbox(&home, run == "readme-away")), vec![("t1", "working", 14), ("devbox/t3", "blocked", 2), ("devbox/t4", "working", 48), ("t2", "working", 4), ("devbox/t5", "idle", 9)])
    };
    // Core knows it too, for the bar over a helper.
    for (agent, _, minutes) in &since { world.terminals.iter_mut().find(|t| t["address"] == *agent).unwrap()["status_ms"] = minutes_ago(*minutes).into(); }
    let since: serde_json::Map<_, _> = since.into_iter().map(|(agent, status, minutes)| (agent.to_owned(), json!({ "s": status, "at": minutes_ago(minutes) }))).collect();
    let store = mods::app_dir().join("data/sheet-side/store-lists.json");
    std::fs::create_dir_all(store.parent().unwrap()).unwrap();
    std::fs::write(store, json!({ "agents.changed": Value::Object(since).to_string() }).to_string()).unwrap();
    if run != "readme-here" { devbox(&mut world, "connected", 90); }
    let mut look = open("readme", out, Arc::new(Mutex::new(world)), |world| core(world.clone()));
    look.wait();
    let have = look.edit(|_, _, cx| cx.text_system().all_font_names());
    for font in FONTS { assert!(have.iter().any(|name| name == font), "{font} has to be installed"); }
    match run.as_str() {
        "readme-here" => on_this_computer(&mut look, &home),
        "readme-devbox" => on_devbox(&mut look),
        "readme-away" => away(&mut look),
        _ => panic!("{run}"),
    }
    assert!(start.elapsed() < Duration::from_secs(58), "this took so long that the minutes in the pictures are not the same: draw them again");
}

fn on_this_computer(look: &mut Look, home: &str) {
    look.run("agent.background", json!({ "terminal": "t11" }));
    look.wait();
    look.run("pane.focus", json!({ "pane": "w1:p3" }));
    shoot(look, "hero");
    look.click(247., 21., 1);
    look.point(700., 500.);
    shoot(look, "folded");
    // By the button in its strip, which is beside the window's own buttons on a Mac.
    look.click(if cfg!(target_os = "macos") { 91. } else { 31. }, 24., 1);
    look.point(700., 500.);
    look.settle();
    look.run("app.palette", json!({}));
    shoot(look, "palette");
    look.close();
    look.run("app.settings", json!({ "section": "look" }));
    look.wait();
    let at = point(px(700.), px(420.));
    look.point(700., 420.);
    // To its end, and back until the row at the top is whole.
    for by in [-30_000., 38.] {
        look.cx.update_window(look.window, |_, window, cx| window.dispatch_event(gpui::PlatformInput::Scroll(gpui::ScrollEvent {
            position: at, delta: gpui::ScrollDelta::Pixels(point(px(0.), px(by))), ..Default::default()
        }), cx)).unwrap();
        look.settle();
    }
    // The scrollbar goes away again after a while, by a clock that is not ours.
    std::thread::sleep(Duration::from_millis(1500));
    shoot(look, "settings");
    look.close();

    // A comment as the page saves it, and the pointer on its line.
    look.point(700., 321.);
    let line = "return Math.round(sum * (1 - discount));";
    mods::set_shared(format!("changes.review {}", json!([null, format!("{home}/storefront")])), json!({ "comments": [
        { "id": "c1", "path": "src/lib/price.ts", "side": "n", "line": 6, "text": line, "code": format!("  {line}"), "body": "Cap the discount at 1, so a total is never below zero." },
    ] }));
    mods::set_shared("changes.wrap".into(), json!(true));
    look.run("layout.select", json!({ "stack": "center", "child": "changes" }));
    look.wait();
    shoot(look, "changes");
    look.run("layout.select", json!({ "stack": "center", "child": "main" }));

    look.point(700., 600.);
    look.run("tab.select", json!({ "index": 2 }));
    shoot(look, "diff");
    look.run("layout.show", json!({ "id": "panel" }));
    look.wait();
    // Opens tests, src and src/lib: that is where files changed.
    for y in [150., 122., 150.] { look.click(990., y, 1); }
    look.point(700., 600.);
    look.wait();
    shoot(look, "files");
    look.run("layout.hide", json!({ "id": "panel" }));

    look.run("tab.select", json!({ "index": 3 }));
    look.run("agent.focus", json!({ "terminal": "t8" }));
    look.wait();
    shoot(look, "child");
    look.close();

    // The menu of an agent, by the right button on its card.
    look.run("space.select", json!({ "id": "w2" }));
    let at = point(px(214.), px(606.));
    look.point(214., 606.);
    look.cx.update_window(look.window, |_, window, cx| window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
        button: gpui::MouseButton::Right, position: at, click_count: 1, ..Default::default()
    }), cx)).unwrap();
    look.wait();
    shoot(look, "background");
}

fn show_api(look: &mut Look) {
    look.run("space.select", json!({ "id": "devbox/w1" }));
    look.run("pane.focus", json!({ "pane": "devbox/w1:p2" }));
    look.wait();
}

fn on_devbox(look: &mut Look) {
    show_api(look);
    shoot(look, "remote");
    // The key that shows where a link goes.
    let modifiers = gpui::Modifiers { platform: cfg!(target_os = "macos"), control: !cfg!(target_os = "macos"), ..Default::default() };
    look.cx.update_window(look.window, |_, window, cx| window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
        position: point(px(845.), px(162.)), pressed_button: None, modifiers,
    }), cx)).unwrap();
    look.wait();
    shoot(look, "link");
    look.point(700., 500.);
    look.edit(|this, window, cx| this.open_overlay(mods::new_overlay_id(), json!({ "mod": "machine-add", "kind": "dialog", "width": 620, "modal": true, "props": { "tab": "ssh", "address": "me@build-box" } }), window, cx));
    look.wait();
    shoot(look, "setup");
    look.close();

    // The project here and the one there are one space, and an agent of each is in one tab.
    look.run("space.join", json!({ "id": "w1", "with": "devbox/w1" }));
    look.wait();
    look.run("sidebar.group", json!({ "by": "space" }));
    look.run("pane.move", json!({ "pane": "devbox/w1:p3", "to": "w1:p1" }));
    look.wait();
    shoot(look, "joined");
}

fn away(look: &mut Look) {
    show_api(look);
    devbox(&mut look.world.lock().unwrap(), "unreachable", 2);
    // What the event stream would say.
    look.edit(|this, _, _| this.core_generation += 1);
    look.wait();
    shoot(look, "remote-away");
}

pub(super) fn terminal(address: &str, title: &str, cwd: &str, argv: &[&str], status: Option<(&str, &str)>, labels: Value) -> Value {
    json!({
        "address": address, "state": "live", "argv": ["/bin/zsh", "-l"], "cwd": cwd, "title": title,
        "foreground": { "argv": argv, "cwd": cwd, "name": argv[0] },
        "status": status.map(|(app, state)| json!({ "app": app, "state": state })),
        // Long ago: the words for it stay the same however long a run takes.
        "status_ms": status.map(|_| 1_700_000_000_000u64), "created_ms": 1_700_000_000_000u64,
        "turn": 1, "labels": labels, "parent": null, "keep": true, "cols": 100, "rows": 30,
    })
}

/// Panes are (id, terminal, the name a person gave it).
pub(super) fn tab(id: &str, name: &str, kind: &str, panes: &[(&str, &str, &str)]) -> Value {
    let pane = |(id, terminal, name): &(&str, &str, &str)| {
        let mut pane = json!({ "id": id, "type": "block", "content": { "terminal": terminal } });
        if !name.is_empty() { pane["title"] = json!(name); }
        pane
    };
    json!({ "id": id, "name": name, "root": { "id": id, "type": kind, "children": panes.iter().map(pane).collect::<Vec<_>>() } })
}
