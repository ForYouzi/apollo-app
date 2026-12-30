use std::process::Command;

#[test]
#[ignore = "requires a native desktop; run cargo test --test commands check_keeps_shared_state_transient -- --ignored"]
fn check_keeps_shared_state_transient() {
    let root = std::env::temp_dir().join(format!("apollo-check-shared-{}", std::process::id()));
    let home = root.join("home");
    let module = root.join("mod");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&module).unwrap();
    std::fs::write(module.join("main.js"), r#"
import { View, div } from "gpui-kit";
import { shared, setShared } from "apollo";
export default class Probe extends View {
  init() {
    if (shared("sentinel") !== null) throw new Error("read desktop state");
    setShared("probe", "x".repeat(1000000));
    if (shared("probe").length !== 1000000) throw new Error("shared round trip failed");
  }
  render() { return div(); }
}
"#).unwrap();
    let path = home.join("shared.json");
    for original in [Some("{\"sentinel\":true}"), Some("broken json"), None] {
        if let Some(text) = original { std::fs::write(&path, text).unwrap(); }
        let output = Command::new(env!("CARGO_BIN_EXE_apollo-app"))
            .arg("check").arg(&module)
            .env("APOLLO_APP_HOME", &home)
            .env("APC_SESSION", format!("check-shared-{}", std::process::id()))
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_STATE_HOME", root.join("state"))
            .env("APPDATA", root.join("appdata"))
            .env_remove("APC_TERMINAL_ID").env_remove("APC_TERMINAL_SOCKET").env_remove("APC_SCOPE")
            .output().unwrap();
        assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        assert_eq!(std::fs::read_to_string(&path).ok().as_deref(), original);
        assert_eq!(std::fs::read_dir(&home).unwrap().count(), usize::from(original.is_some()));
        if original.is_some() { std::fs::remove_file(&path).unwrap(); }
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
#[ignore = "requires a Windows desktop and APOLLO_TEST_WSL_DISTRO naming an installed distribution"]
fn check_uses_the_selected_guest_home() {
    let distro = std::env::var("APOLLO_TEST_WSL_DISTRO").unwrap();
    let root = std::env::temp_dir().join(format!("apollo-check-wsl-{}", std::process::id()));
    let home = root.join("home");
    let module = root.join("mod");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&module).unwrap();
    std::fs::write(home.join("settings.json"), serde_json::json!({ "wsl": distro }).to_string()).unwrap();
    std::fs::write(module.join("main.js"), r#"
import { View, div } from "gpui-kit";
import { home, settings } from "apollo";
export default class Probe extends View {
  init() {
    if (!settings().wsl || !home().startsWith("/")) throw new Error("check did not enter the selected guest");
  }
  render() { return div(); }
}
"#).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_apollo-app"))
        .arg("check").arg(&module).env("APOLLO_APP_HOME", &home)
        .env("APC_SESSION", format!("check-wsl-{}", std::process::id())).output().unwrap();
    std::fs::remove_dir_all(root).unwrap();
    assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}

#[cfg(windows)]
fn check_rejects_wsl(distro: &str) -> String {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let home = std::env::temp_dir().join(format!("apollo-check-rejected-{}-{stamp}", std::process::id()));
    let module = home.join("mod");
    std::fs::create_dir_all(&module).unwrap();
    std::fs::write(home.join("settings.json"), serde_json::json!({ "wsl": distro }).to_string()).unwrap();
    // This link-only mod would pass without a desktop if the checker ignored discovery failure.
    std::fs::write(module.join("link.js"), "export function handleLink() { return false; }").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_apollo-app"))
        .arg("check").arg(module).env("APOLLO_APP_HOME", &home)
        .env("APC_SESSION", format!("check-rejected-{}", std::process::id())).output().unwrap();
    std::fs::remove_dir_all(home).unwrap();
    assert!(!output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    String::from_utf8(output.stderr).unwrap()
}

#[cfg(windows)]
#[test]
fn check_stops_before_loading_a_mod_if_its_distro_is_unreachable() {
    let error = check_rejects_wsl(&format!("ApolloMissingTest-{}", std::process::id()));
    assert!(error.contains("apollo-app check:") && error.contains("WSL"), "{error}");
}

#[cfg(windows)]
#[test]
#[ignore = "requires APOLLO_TEST_WSL_CORELESS_DISTRO naming an installed distribution without a guest core"]
fn check_stops_before_loading_a_mod_if_no_guest_core_was_validated() {
    let error = check_rejects_wsl(&std::env::var("APOLLO_TEST_WSL_CORELESS_DISTRO").unwrap());
    assert!(error.contains("No guest apollo-core"), "{error}");
}

#[test]
fn commands_need_no_window_or_app_home() {
    let home = std::env::temp_dir().join(format!(
        "apollo-app-commands-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),
    ));
    let output = Command::new(env!("CARGO_BIN_EXE_apollo-app"))
        .arg("commands")
        .env("APOLLO_APP_HOME", &home)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let commands: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let commands = commands.as_array().unwrap();
    assert!(!commands.is_empty());
    assert!(commands.iter().any(|c| c["name"] == "pane.split"));
    for command in commands {
        assert!(command["name"].is_string());
        assert!(command["about"].is_string());
        assert!(command["args"].is_array());
    }
    assert!(!home.exists(), "listing commands must not initialize an app home");
}

/// The app in a home of its own, without any core, and with words in it that must stay there.
fn in_a_home(name: &str, files: &[(&str, &str)], args: &[&str]) -> (std::process::Output, Vec<String>) {
    let root = std::env::temp_dir().join(format!("apollo-{name}-SECRET-{}", std::process::id()));
    let home = root.join("home");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    for (file, text) in files {
        std::fs::create_dir_all(home.join(file).parent().unwrap()).unwrap();
        std::fs::write(home.join(file), text).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_apollo-app")).args(args)
        .env("APOLLO_APP_HOME", &home).env("HOME", &root).env("APOLLO_CORE_DIRS", &root)
        .env("APC_SESSION", format!("SECRET-{}", std::process::id())).env_remove("APC_SOCKET")
        .output().unwrap();
    let mut left: Vec<String> = std::fs::read_dir(&home).into_iter().flatten().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    left.sort();
    for (file, text) in files { assert_eq!(std::fs::read_to_string(home.join(file)).unwrap(), *text, "{file} changed"); }
    std::fs::remove_dir_all(root).unwrap();
    (output, left)
}

#[test]
fn a_report_says_nothing_private_and_needs_no_core() {
    let (output, left) = in_a_home("report", &[
        ("settings.json", r#"{"font":"SECRET","updates":"off"}"#),
        ("keys.json", r#"{"global":{"f6":"SECRET"}}"#),
        ("layouts/SECRET.json", "SECRET"),
        ("mods/SECRET/main.js", ""),
        ("app.log", "2026-12-29T17:30:12.123Z error app[1]: SECRET error\n2026-12-29T17:30:12.123Z info  app[1]: error SECRET\n"),
    ], &["report"]);
    let said = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success() && output.stderr.is_empty(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(!said.contains("SECRET"), "{said}");
    for line in [concat!("Apollo        ", env!("CARGO_PKG_VERSION")), "apollo-core   not found", "Settings      errors in keys.json, 1 layout", "Own files     1 mod, 1 layout, 0 themes", "Updates       off", "Log           1 error", "Window        not open"] {
        assert!(said.contains(line), "{line:?} is not in\n{said}");
    }
    assert_eq!(left, ["app.log", "keys.json", "layouts", "mods", "settings.json"], "it writes nothing");
}

#[test]
fn check_settings_says_what_does_not_count() {
    let check = |files: &[(&str, &str)]| {
        let (output, left) = in_a_home("check-settings", files, &["check-settings"]);
        assert!(output.stderr.is_empty(), "{}", String::from_utf8_lossy(&output.stderr));
        (output.status.code().unwrap(), String::from_utf8(output.stdout).unwrap(), left)
    };
    let (code, said, left) = check(&[]);
    assert_eq!((code, left.len()), (0, 0), "{said}");
    assert!(said.contains("no settings yet"), "{said}");

    let (code, said, _) = check(&[("settings.json", r#"{"zoom":1.2,"fontsize":14}"#), ("keys.json", "{}")]);
    assert_eq!((code, said.as_str()), (0, "settings.json: note: the app has no setting \"fontsize\"\n2 files checked, all right.\n"));

    let (code, said, _) = check(&[
        ("settings.json", r#"{"theme":"nowhere"}"#),
        ("keys.json", r#"{"global":{"f6":"space.nxt","f7":"nonsense","f8":"space.next","f9":"tabs.any"}}"#),
        ("programs.json", "{"),
        ("themes/mine.json", r#"{"background":"red"}"#),
        ("layouts/mine.json", r#"{"id":"root","type":"block","content":{"mod":"not-here"}}"#),
        ("layouts/broken.json", "{"),
    ]);
    assert_eq!(code, 1, "{said}");
    for start in ["settings.json: theme \"nowhere\"", "keys.json: ", "programs.json: ", "themes/mine.json: ", "layouts/mine.json: needs mods that aren't here: not-here", "layouts/broken.json: ", "6 files checked, 6 with errors."] {
        assert!(said.lines().any(|l| l.starts_with(start)), "{start:?} is not in\n{said}");
    }
    assert!(said.contains("global.f6: there is no command \"space.nxt\"") && said.contains("global.f7: unknown action \"nonsense\""), "{said}");
    assert!(!said.contains("space.next") && !said.contains("tabs.any"), "{said}");
}

/// `apollo-app mod` in a home of its own, with a folder in the place of GitHub.
struct Mods { root: std::path::PathBuf }

impl Mods {
    fn new(test: &str) -> Mods {
        let root = std::env::temp_dir().join(format!("apollo-mod-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).unwrap();
        Mods { root }
    }

    fn publish(&self, repo: &str, main_js: &str) {
        let dir = self.root.join("github").join(repo);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.js"), main_js).unwrap();
        for args in [&["init", "-q"][..], &["config", "uploadpack.allowFilter", "true"], &["add", "."], &["-c", "user.name=a", "-c", "user.email=a@b", "commit", "-qm", "a mod"]] {
            assert!(Command::new("git").arg("-C").arg(&dir).args(args).status().unwrap().success());
        }
    }

    fn run(&self, args: &[&str]) -> (Option<i32>, String) {
        let github = format!("url.file://{}/.insteadOf", self.root.join("github").to_str().unwrap().replace('\\', "/"));
        let out = Command::new(env!("CARGO_BIN_EXE_apollo-app")).arg("mod").args(args)
            .env("APOLLO_APP_HOME", self.root.join("home")).env("XDG_CONFIG_HOME", self.root.join("config")).env("XDG_STATE_HOME", self.root.join("state"))
            .env("APC_SESSION", format!("mod-{}", std::process::id())).env("OUTSIDE", self.root.join("outside"))
            .envs([("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_VALUE_0", "https://github.com/")]).env("GIT_CONFIG_KEY_0", github)
            .env_remove("APC_TERMINAL_ID").env_remove("APC_TERMINAL_SOCKET").env_remove("APC_SOCKET")
            .stdin(std::process::Stdio::null()).output().unwrap();
        (out.status.code(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
    }
}

impl Drop for Mods {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}

#[test]
fn a_mod_is_only_shown_when_nobody_can_answer() {
    let mods = Mods::new("shown");
    mods.publish("ann/clock", "import { exec } from \"apollo\";\nexec(\"ls\");\n");
    let (code, said) = mods.run(&["install", "ann/clock"]);
    assert_eq!(code, Some(2), "{said}");
    for text in ["clock  from ann/clock", "starts programs (main.js)", "nothing was changed", "--yes"] { assert!(said.contains(text), "{said}"); }
    assert!(!mods.root.join("home/mods/clock").exists());
    assert_eq!(mods.run(&["list"]), (Some(0), "No mods from GitHub. apollo-app mod install <owner/repo>\n".into()));
    for wrong in [&[][..], &["install"], &["install", "ann/clock", "--force"], &["remove"], &["steal", "x"]] {
        let (code, said) = mods.run(wrong);
        assert!(code == Some(2) && said.contains("usage:"), "{wrong:?}: {said}");
    }
}

#[test]
#[ignore = "requires a native desktop; run cargo test --test commands an_install_checks_the_mod -- --ignored"]
fn an_install_checks_the_mod_and_nothing_of_it_reaches_outside() {
    let mods = Mods::new("check");
    let outside = mods.root.join("outside").to_str().unwrap().replace('\\', "/");
    let view = "\nexport default class Probe extends View { init() { reach().catch(() => {}); } render() { return div(); } }\n";
    mods.publish("ann/clock", &format!(r#"import {{ View, div }} from "gpui-kit";
import {{ apc, exec, writeTextFile }} from "apollo";
import {{ run }} from "process";
exec("touch", ["{outside}"]).catch(() => {{}});
async function reach() {{
  for (const go of [() => writeTextFile("{outside}", "x", null), () => run("touch", ["{outside}"]), () => exec("touch", ["{outside}"]), () => apc(["ls"])]) {{
    let done = true;
    try {{ await go(); }} catch {{ done = false; }}
    if (done) throw new Error("it reached outside");
  }}
}}{view}"#));
    mods.publish("ann/broken", "import { View } from \"gpui-kit\";\nexport default class Probe extends View { render() { return nothing(); } }\n");
    let (code, said) = mods.run(&["install", "ann/clock", "--yes"]);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("Installed mods/clock"), "{said}");
    assert!(!mods.root.join("outside").exists());
    let (code, said) = mods.run(&["install", "ann/broken", "--yes"]);
    assert!(code == Some(1) && said.contains("did not pass the check") && said.contains("nothing"), "{said}");
    let home = mods.root.join("home");
    let mut names: Vec<_> = std::fs::read_dir(home.join("mods")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, [".install.lock", "clock"]);
    assert!(mods.run(&["remove", "clock", "--yes"]).1.contains("Removed mods/clock."));
    assert!(!home.join("mods/clock").exists());
}
