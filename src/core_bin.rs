//! Finding apollo-core (`apc`) on this machine. The app doesn't carry one: it
//! uses the core people installed, or installs the core's own release.
//!
//! Where it looks, in order: `core` in settings.json; this process's PATH;
//! the usual install places; then, slower, the person's login shell's PATH (an app
//! opened from the Dock or a launcher doesn't get it). A candidate
//! counts only if `--version` says `apollo-core X.Y.Z`: other programs are
//! called `apc` too.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

#[cfg(any(target_os = "macos", all(test, unix)))]
mod cli_link;

static BIN: Mutex<Option<PathBuf>> = Mutex::new(None);

#[cfg(target_os = "macos")]
pub fn install_cli_link() {
    if let Err(e) = std::thread::Builder::new().name("cli-link".into()).spawn(|| {
        let result = std::env::current_exe().and_then(|exe| cli_link::ensure(&crate::mods::home(), &exe));
        if let Err(e) = result {
            crate::logs::error!("cannot put the command apollo-app on the PATH: {}", crate::logs::why(&e));
        }
    }) {
        crate::logs::error!("cannot put the command apollo-app on the PATH: {}", crate::logs::why(&e));
    }
}

/// The core the app runs (`apc` until one is found).
pub fn path() -> PathBuf {
    BIN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().unwrap_or_else(|| PathBuf::from("apc"))
}

/// A command that runs the active `apollo-core` (on the host or inside WSL).
pub fn command() -> Command {
    let bin = path();
    if crate::wsl::active().is_some() {
        crate::wsl::command(bin, None)
    } else {
        crate::spawn::command(bin)
    }
}

/// Uses this core from now on, and puts its folder on PATH ahead of any
/// other `apc`, so mods' `apc()` and anything the app runs find the same one.
pub fn use_core(bin: PathBuf) {
    if crate::wsl::active().is_some() {
        if let Some(dir) = bin.parent() {
            crate::wsl::prepend_path(dir);
        }
    } else {
        let path = std::env::var_os("PATH").unwrap_or_default();
        if let Some(joined) = path_for_core(&path, &bin, &apc_names()) {
            // SAFETY: set once at start, before other threads read the environment.
            unsafe { std::env::set_var("PATH", joined) };
        }
    }
    *BIN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(bin);
}

/// There is no core here: a mod's `apc()` fails. A name would run whatever has it on PATH, also one that was refused.
pub fn use_none() {
    *BIN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(PathBuf::new());
}

/// PATH where `apc` finds `bin`, or None if it already does. The folder goes
/// just before the first entry that may hold another `apc`, so NixOS keeps
/// /run/wrappers/bin ahead of it.
fn path_for_core(path: &std::ffi::OsStr, bin: &Path, apc_names: &[String]) -> Option<std::ffi::OsString> {
    let dir = bin.parent()?;
    let dirs: Vec<PathBuf> = if path.is_empty() { Vec::new() } else { std::env::split_paths(path).collect() };
    // Relative entries (``, `.`) are another folder in each pane: assume an `apc` there.
    // Shells pick different names, so another folder is ours only if every `apc` in it is the core.
    let hcs_in = |d: &Path| apc_names.iter().map(|name| d.join(name)).filter(|apc| apc.is_file()).collect::<Vec<_>>();
    let stop = dirs.iter().position(|d| d.is_relative() || !hcs_in(d).is_empty());
    if let Some(d) = stop.map(|i| &dirs[i])
        && d.is_absolute()
        && (d == dir || bin.canonicalize().is_ok_and(|core| hcs_in(d).iter().all(|apc| apc.canonicalize().is_ok_and(|apc| apc == core))))
    {
        return None;
    }
    let (before, after) = dirs.split_at(stop.unwrap_or(0));
    let others = |d: &&PathBuf| *d != dir;
    let dirs = before.iter().filter(others).map(PathBuf::as_path).chain([dir]).chain(after.iter().filter(others).map(PathBuf::as_path));
    std::env::join_paths(dirs).ok()
}

/// The file names a shell runs for `apc`.
fn apc_names() -> Vec<String> {
    if cfg!(windows) { pathext_names(&std::env::var("PATHEXT").unwrap_or_default()) } else { vec!["apc".into()] }
}

/// Windows shells try each PATHEXT extension, and PowerShell also runs
/// `.ps1` scripts, so an earlier `apc.cmd` or `apc.ps1` wins over our `apc.exe`.
fn pathext_names(pathext: &str) -> Vec<String> {
    let pathext = if pathext.trim().is_empty() { ".COM;.EXE;.BAT;.CMD" } else { pathext };
    let exts = pathext.split(';').map(str::trim).filter(|ext| !ext.is_empty());
    exts.chain([".ps1"]).map(|ext| format!("apc{}", ext.to_ascii_lowercase())).collect()
}

/// Finder and Dock launches don't inherit the person's shell PATH.
#[cfg(target_os = "macos")]
pub fn fill_path() {
    if std::os::unix::process::parent_id() != 1 {
        return;
    }
    let home = crate::mods::home();
    let current = std::env::var_os("PATH").unwrap_or_default();
    if let Some(path) = merged_path(login_shell_path().as_deref(), &usual_dirs(&home)[..3], &current) {
        // SAFETY: called at startup, before other threads read the environment.
        unsafe { std::env::set_var("PATH", path) };
    }
}

#[cfg(any(target_os = "macos", test))]
fn merged_path(login: Option<&std::ffi::OsStr>, usual: &[PathBuf], current: &std::ffi::OsStr) -> Option<std::ffi::OsString> {
    let mut dirs: Vec<PathBuf> = login.map(|path| dirs_on(path).collect()).unwrap_or_default();
    dirs.extend_from_slice(usual);
    dirs.extend(dirs_on(current));
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|dir| seen.insert(dir.clone()));
    std::env::join_paths(dirs).ok()
}

/// What a program's `--version` says, if it is apollo-core: `apollo-core X.Y.Z`.
fn ours(said: &str) -> Option<String> {
    let version = said.trim().strip_prefix("apollo-core ")?;
    let numbers = version.split_once('-').map_or(version, |(numbers, _)| numbers);
    let parts: Vec<&str> = numbers.split('.').collect();
    (parts.len() == 3 && parts.iter().all(|p| p.parse::<u64>().is_ok())).then(|| said.trim().to_owned())
}

/// `apollo-core X.Y.Z` if this binary is apollo-core and runs.
pub fn version(bin: &Path) -> Option<String> {
    if crate::wsl::active().is_some() {
        return crate::wsl::version(bin).ok().flatten();
    }
    let out = crate::spawn::command(bin).arg("--version").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    if out.status.success() { ours(&String::from_utf8_lossy(&out.stdout)) } else { None }
}

/// The first apollo-core found, or None; WSL reachability failures remain errors.
pub fn find(configured: Option<&str>) -> Result<Option<PathBuf>, String> {
    if crate::wsl::active().is_some() {
        return crate::wsl::find_core(configured);
    }
    Ok(find_host(configured))
}

fn find_host(configured: Option<&str>) -> Option<PathBuf> {
    let home = crate::mods::home();
    let pick = |candidates: Vec<PathBuf>| candidates.into_iter().filter(|c| c.is_file()).find(|c| version(c).is_some());
    if let Some(found) = pick(configured.map(|c| vec![expand(c, &home)]).unwrap_or_default()) {
        return Some(found);
    }
    // Tests: APOLLO_CORE_DIRS replaces every place Apollo would look.
    if let Some(dirs) = std::env::var_os("APOLLO_CORE_DIRS") {
        return pick(std::env::split_paths(&dirs).flat_map(|d| names(&d)).collect());
    }
    // The quick places first; the login shell (slow) only if they have none.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let quick: Vec<PathBuf> = dirs_on(&path).chain(usual_dirs(&home)).flat_map(|d| names(&d)).collect();
    pick(quick).or_else(|| pick(dirs_on(&login_shell_path()?).flat_map(|d| names(&d)).collect()))
}

fn expand(p: &str, home: &Path) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(p),
    }
}

fn names(dir: &Path) -> [PathBuf; 2] {
    let exe = std::env::consts::EXE_SUFFIX;
    [dir.join(format!("apollo-core{exe}")), dir.join(format!("apc{exe}"))]
}

fn dirs_on(path: &std::ffi::OsStr) -> impl Iterator<Item = PathBuf> + '_ {
    std::env::split_paths(path)
}

/// Where apollo-core gets installed: its own installer (~/.local/bin),
/// Homebrew, mise, Nix, cargo.
fn usual_dirs(home: &Path) -> Vec<PathBuf> {
    if cfg!(windows) {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData/Local"));
        return vec![local.join("Programs/apollo-core"), home.join(".cargo/bin")];
    }
    let mut dirs = vec![
        home.join(".local/bin"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        home.join(".local/share/mise/shims"),
        home.join(".nix-profile/bin"),
        PathBuf::from("/run/current-system/sw/bin"),
        home.join(".cargo/bin"),
    ];
    if cfg!(target_os = "macos") {
        dirs.push(home.join(".local/share/apollo-core/current/Contents/MacOS"));
    }
    dirs
}

/// The PATH the person's login shell sets up, or None if it doesn't answer quickly.
fn login_shell_path() -> Option<std::ffi::OsString> {
    if cfg!(windows) {
        return None;
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let mut child = crate::spawn::detached_command(shell)
        .args(["-lc", "printf 'apollo-path[%s]apollo-path' \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // A slow or interactive shell profile must not hold up the app.
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        if child.try_wait().ok()?.is_some() {
            break;
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    login_path_answer(&out)
}

/// The PATH inside the probe's frame: a chatty profile prints around it, and a shell that
/// doesn't speak sh (nushell) answers an error, nothing, or `$PATH` literally.
fn login_path_answer(out: &str) -> Option<std::ffi::OsString> {
    let (_, rest) = out.split_once("apollo-path[")?;
    let (path, _) = rest.rsplit_once("]apollo-path")?;
    (!path.is_empty() && path != "$PATH").then(|| path.into())
}

/// Where a file of the core's latest release is: `install.sh`, `manifest.json`. `APC_RELEASES_URL`
/// names a test's folder instead, laid out as the core's own installer and `apc update` expect.
pub fn release_file(name: &str) -> String {
    match std::env::var("APC_RELEASES_URL") {
        Ok(base) => format!("{}/core/{}", base.trim_end_matches('/'), if name == "manifest.json" { "latest.json" } else { name }),
        Err(_) => format!("https://github.com/ForYouzi/apollo-core/releases/latest/download/{name}"),
    }
}

/// The command that installs apollo-core here: what the setup screen shows is what runs.
pub fn install_command() -> String {
    if cfg!(windows) && crate::wsl::active().is_none() {
        format!("powershell -c \"{}\"", powershell_install())
    } else {
        format!("curl -fsSL {} | sh", release_file("install.sh"))
    }
}

fn powershell_install() -> String {
    format!("irm {} | iex", release_file("install.ps1"))
}

/// Installs the core's latest release with its own installer (into
/// ~/.local/bin, or APC_INSTALL_DIR), then finds it. Err: what went wrong.
pub fn install() -> Result<PathBuf, String> {
    if crate::wsl::active().is_some() {
        return crate::wsl::install_core(&install_command());
    }
    let mut cmd = if cfg!(windows) {
        let mut c = crate::spawn::command("powershell");
        c.args(["-NoProfile", "-Command", &powershell_install()]);
        c
    } else {
        let mut c = crate::spawn::command("sh");
        c.args(["-c", &install_command()]);
        c
    };
    let out = cmd.stdin(Stdio::null()).output().map_err(|e| format!("cannot run the installer: {e}"))?;
    let home = crate::mods::home();
    let dir = std::env::var_os("APC_INSTALL_DIR").map(PathBuf::from).unwrap_or_else(|| usual_dirs(&home).remove(0));
    let bin = dir.join(format!("apollo-core{}", std::env::consts::EXE_SUFFIX));
    installed(out.status.success(), &String::from_utf8_lossy(&out.stderr), version(&bin).map(|_| bin))
}

/// What came of an installer. A download that failed says so on stderr only: `sh` ends well on an empty script.
pub fn installed(ended_well: bool, said: &str, found: Option<PathBuf>) -> Result<PathBuf, String> {
    let otherwise = if ended_well { "installed, but apollo-core doesn't run" } else { "the installer failed" };
    found.filter(|_| ended_well).ok_or_else(|| if said.trim().is_empty() { otherwise.into() } else { said.trim().to_owned() })
}

/// Updates the core to its latest release (`apc update`: same generation only,
/// terminals kept). Ok: the version it runs now. Err: what it said, e.g.
/// "belongs to homebrew (brew upgrade apollo-core)".
pub fn update() -> Result<String, String> {
    let out = command().args(["update", "--json"]).stdin(Stdio::null()).output().map_err(|e| format!("cannot run apc update: {e}"))?;
    if out.status.success() {
        let reply: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
        return Ok(reply["now"].as_str().unwrap_or("the latest").trim_start_matches("apollo-core ").to_owned());
    }
    let err: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap_or_default();
    let message = err.pointer("/error/message").and_then(|v| v.as_str()).map(str::to_owned);
    let hint = err.pointer("/error/hint").and_then(|v| v.as_str()).filter(|h| !h.is_empty()).map(|h| format!(" ({h})")).unwrap_or_default();
    Err(message.map(|m| m + &hint).unwrap_or_else(|| String::from_utf8_lossy(&out.stderr).trim().to_owned()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_login_shell_answer_is_the_path_inside_the_frame() {
        for path in ["/opt/homebrew/bin:/usr/bin::/bin", ".:/custom/agents/bin:/usr/bin", "~/bin:/opt/$x/bin:bin", ":/usr/bin:", ":"] {
            let framed = format!("Welcome!\napollo-path[{path}]apollo-path\nbye\n");
            assert_eq!(login_path_answer(&framed).as_deref(), Some(std::ffi::OsStr::new(path)), "{path:?}");
        }
        // What nushell answers, a shell that printed nothing, and an unexpanded PATH.
        for garbage in ["Error: nu::parser::missing_flag_param", "", "/usr/bin:/bin", "apollo-path[]apollo-path", "apollo-path[$PATH]apollo-path"] {
            assert_eq!(login_path_answer(garbage), None, "{garbage:?}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_independent_core_bundle_is_a_discovery_fallback() {
        let home = Path::new("/Users/test");
        let dir = home.join(".local/share/apollo-core/current/Contents/MacOS");
        let dirs = usual_dirs(home);
        assert_eq!(dirs.last(), Some(&dir));
        assert_eq!(names(&dir)[0], dir.join("apollo-core"));
    }

    #[cfg(unix)]
    #[test]
    fn setup_can_replace_an_unusable_core_before_reconnecting() {
        const CHILD: &str = "APOLLO_TEST_RESELECT_CORE";
        if std::env::var_os(CHILD).is_none() {
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "core_bin::tests::setup_can_replace_an_unusable_core_before_reconnecting", "--nocapture"])
                .env(CHILD, "1").output().unwrap();
            assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("apollo-core-reselect-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let bad = root.join("bad-apc");
        std::fs::write(&bad, "#!/bin/sh\nif [ \"$1\" = --version ]; then echo apollo-core 0.1.18; exit; fi\nread hello\necho unusable >&2\nexit 1\n").unwrap();
        std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o755)).unwrap();
        for replacement in ["chosen", "installed"] {
            use_core(find(Some(bad.to_str().unwrap())).unwrap().unwrap());
            assert!(crate::apc::Core::connect().is_err());
            let good = root.join(replacement);
            let hello = serde_json::json!({"result": {"selected": replacement}});
            std::fs::write(&good, format!("#!/bin/sh\nread hello\necho '{hello}'\n")).unwrap();
            std::fs::set_permissions(&good, std::fs::Permissions::from_mode(0o755)).unwrap();
            use_core(good.clone());
            let core = crate::apc::Core::connect().unwrap_or_else(|e| panic!("{replacement}: {e:#}"));
            assert_eq!(path(), good);
            assert_eq!(core.hello["selected"], replacement);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn startup_path_keeps_shell_order_and_falls_back_to_usual_dirs() {
        let usual = [PathBuf::from("/home/test/.local/bin"), PathBuf::from("/opt/homebrew/bin")];
        let current = std::env::join_paths(["/usr/bin", "/bin"]).unwrap();
        let login = std::env::join_paths(["/custom/bin", "/opt/homebrew/bin", "/usr/bin"]).unwrap();
        let merged = merged_path(Some(&login), &usual, &current).unwrap();
        assert_eq!(std::env::split_paths(&merged).collect::<Vec<_>>(), ["/custom/bin", "/opt/homebrew/bin", "/usr/bin", "/home/test/.local/bin", "/bin"].map(PathBuf::from));
        let fallback = merged_path(None, &usual, &current).unwrap();
        assert_eq!(std::env::split_paths(&fallback).collect::<Vec<_>>(), ["/home/test/.local/bin", "/opt/homebrew/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    }

    /// Runs a test again in a process with an environment of its own; true there.
    #[cfg(unix)]
    pub(crate) fn alone(test: &str, env: &[(&str, &std::ffi::OsStr)]) -> bool {
        const CHILD: &str = "APOLLO_TEST_ALONE";
        if std::env::var_os(CHILD).is_some() { return true; }
        let output = Command::new(std::env::current_exe().unwrap()).args(["--exact", test, "--nocapture"])
            .env_remove("APOLLO_CORE_DIRS").env_remove("APC_INSTALL_DIR").env_remove("APC_RELEASES_URL").envs(env.iter().copied()).env(CHILD, "1").output().unwrap();
        assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        false
    }

    // Runtime writes can leave a writer fd in a parallel fork, causing ETXTBSY: the programs are files here.
    #[cfg(unix)]
    pub(crate) fn fixtures() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/core-bin") }

    #[cfg(unix)]
    #[test]
    fn only_a_binary_that_says_apollo_core_counts() {
        let dir = fixtures();
        assert_eq!(version(&dir.join("other/apc")), None);
        assert_eq!(version(&dir.join("old/apollo-core")), None, "the core from before is another program");
        let real = dir.join("apollo-core");
        assert_eq!(version(&real).as_deref(), Some("apollo-core 0.1.1"));
        assert_eq!(find(Some(real.to_str().unwrap())), Ok(Some(real)));
        assert_eq!(ours("apollo-core 0.2.0-rc.1\n").as_deref(), Some("apollo-core 0.2.0-rc.1"));
        for other in ["", "apc 0.1.0", "apollo-core", "apollo-core dev", "apollo-core 1.2", "apollo-corelli 1.2.3", "my apollo-core 0.1.0"] {
            assert_eq!(ours(other), None, "{other:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn other_programs_called_apc_are_passed_over() {
        let root = std::env::temp_dir().join(format!("apollo-core-find-{}", std::process::id()));
        let spaced = root.join("my tools");
        if std::env::var_os("APOLLO_TEST_ALONE").is_none() {
            std::fs::create_dir_all(&root).unwrap();
            std::os::unix::fs::symlink(fixtures(), &spaced).unwrap();
        }
        let path = std::env::join_paths([fixtures().join("other"), fixtures().join("old"), spaced.clone(), "/usr/bin".into(), "/bin".into()]).unwrap();
        if !alone("core_bin::tests::other_programs_called_apc_are_passed_over", &[("PATH", &path), ("HOME", root.as_os_str()), ("SPACED", spaced.as_os_str())]) {
            std::fs::remove_dir_all(root).unwrap();
            return;
        }
        let core = PathBuf::from(std::env::var_os("SPACED").unwrap()).join("apollo-core");
        // Also when the settings still name the core from before.
        let old = fixtures().join("old/apollo-core");
        for configured in [None, old.to_str()] {
            assert_eq!(find(configured), Ok(Some(core.clone())), "{configured:?}");
        }
        // SAFETY: this process runs this test only.
        unsafe { std::env::set_var("APOLLO_CORE_DIRS", std::env::join_paths([fixtures().join("other"), fixtures().join("old")]).unwrap()) };
        assert_eq!(find(None), Ok(None), "never one of the others");
        use_core(core.clone());
        let path = std::env::var_os("PATH").unwrap();
        assert!(std::env::split_paths(&path).next().is_some_and(|first| first == core.parent().unwrap()), "programs find ours first: {path:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_check_runs_the_core_and_no_other_program_called_apc() {
        let root = std::env::temp_dir().join(format!("apollo-core-check-{}", std::process::id()));
        let path = std::env::join_paths([fixtures().join("other"), fixtures().join("old"), "/usr/bin".into(), "/bin".into()]).unwrap();
        if std::env::var_os("APOLLO_TEST_ALONE").is_none() { std::fs::create_dir_all(&root).unwrap(); }
        if !alone("core_bin::tests::a_check_runs_the_core_and_no_other_program_called_apc", &[("PATH", &path), ("HOME", root.as_os_str()), ("APOLLO_APP_HOME", root.as_os_str())]) {
            std::fs::remove_dir_all(root).unwrap();
            return;
        }
        let apc = || crate::mods::run_blocking("apc", &["ls".into()], None, Duration::from_secs(20));
        // SAFETY: this process runs this test only.
        unsafe { std::env::set_var("APOLLO_CORE_DIRS", std::env::join_paths([fixtures().join("other"), fixtures().join("old")]).unwrap()) };
        crate::prepare_check().unwrap();
        assert!(apc().is_err(), "no core: nothing answers");
        std::fs::write(crate::settings::path(), serde_json::json!({ "core": fixtures().join("apollo-core") }).to_string()).unwrap();
        crate::prepare_check().unwrap();
        assert_eq!(apc().unwrap().1.trim(), "apollo-core 0.1.1", "the one in the settings, as for the window");
    }

    #[test]
    fn a_release_is_on_github() {
        if std::env::var_os("APC_RELEASES_URL").is_some() { return; }
        let at = "https://github.com/ForYouzi/apollo-core/releases/latest/download";
        assert_eq!(release_file("manifest.json"), format!("{at}/manifest.json"));
        assert_eq!(install_command(), if cfg!(windows) { format!("powershell -c \"irm {at}/install.ps1 | iex\"") } else { format!("curl -fsSL {at}/install.sh | sh") });
    }

    #[cfg(unix)]
    #[test]
    fn installs_with_the_cores_own_installer_or_says_why_not() {
        let root = std::env::temp_dir().join(format!("apollo-core-install-{}", std::process::id()));
        let url = std::ffi::OsString::from(format!("file://{}/", root.display()));
        if std::env::var_os("APOLLO_TEST_ALONE").is_none() { std::fs::create_dir_all(root.join("core")).unwrap(); }
        if !alone("core_bin::tests::installs_with_the_cores_own_installer_or_says_why_not", &[("HOME", root.as_os_str()), ("APC_RELEASES_URL", &url)]) {
            std::fs::remove_dir_all(root).unwrap();
            return;
        }
        let root = crate::mods::home();
        assert_eq!(install_command(), format!("curl -fsSL file://{}/core/install.sh | sh", root.display()));
        let error = install().unwrap_err();
        assert!(error.contains("curl"), "nothing to download: {error}");
        let installer = root.join("core/install.sh");
        for (script, says) in [("echo 'no build for this machine' >&2; exit 1", "no build for this machine"), ("exit 1", "the installer failed"), ("exit 0", "installed, but apollo-core doesn't run")] {
            std::fs::write(&installer, script).unwrap();
            assert_eq!(install(), Err(says.to_owned()));
        }
        std::fs::write(&installer, format!("mkdir -p ~/.local/bin && ln -s '{}' ~/.local/bin/apollo-core", fixtures().join("apollo-core").display())).unwrap();
        assert_eq!(install(), Ok(root.join(".local/bin/apollo-core")));
    }

    /// Folders under a fresh temp root, each holding the named (empty) programs.
    fn bin_dirs(test: &str, dirs: &[(&str, &[&str])]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("apollo-app-core-path-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (dir, programs) in dirs {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            for program in *programs {
                std::fs::write(root.join(dir).join(format!("{program}{}", std::env::consts::EXE_SUFFIX)), "").unwrap();
            }
        }
        root
    }

    fn path_of(root: &Path, dirs: &[&str]) -> std::ffi::OsString {
        std::env::join_paths(dirs.iter().map(|d| if d.is_empty() { PathBuf::new() } else { root.join(d) })).unwrap()
    }

    fn core_in(root: &Path, dir: &str) -> PathBuf {
        root.join(dir).join(format!("apollo-core{}", std::env::consts::EXE_SUFFIX))
    }

    #[test]
    fn path_stays_when_the_core_is_already_first() {
        let root = bin_dirs("first", &[("core", &["apollo-core", "apc"]), ("wrappers", &["sudo"])]);
        assert_eq!(path_for_core(&path_of(&root, &["core", "wrappers"]), &core_in(&root, "core"), &apc_names()), None);
    }

    #[test]
    fn path_keeps_nixos_wrappers_ahead_of_the_core() {
        let root = bin_dirs("nixos", &[("wrappers", &["sudo"]), ("sw", &["apollo-core", "apc", "sudo"])]);
        assert_eq!(path_for_core(&path_of(&root, &["wrappers", "sw"]), &core_in(&root, "sw"), &apc_names()), None);
    }

    #[test]
    fn path_moves_the_core_just_ahead_of_another_apc() {
        let root = bin_dirs("shadow", &[("wrappers", &["sudo"]), ("wm", &["apc"]), ("core", &["apollo-core", "apc"])]);
        let path = path_for_core(&path_of(&root, &["wrappers", "wm", "core"]), &core_in(&root, "core"), &apc_names());
        assert_eq!(path, Some(path_of(&root, &["wrappers", "core", "wm"])));
    }

    #[test]
    fn windows_counts_every_pathext_apc_and_powershell_scripts() {
        assert_eq!(pathext_names(".COM;.EXE;.BAT;.CMD;.PY"), ["apc.com", "apc.exe", "apc.bat", "apc.cmd", "apc.py", "apc.ps1"]);
        assert_eq!(pathext_names(""), ["apc.com", "apc.exe", "apc.bat", "apc.cmd", "apc.ps1"]);
    }

    #[test]
    fn path_moves_the_core_ahead_of_an_earlier_powershell_script() {
        let root = bin_dirs("ps1", &[("tools", &[]), ("core", &["apollo-core"])]);
        std::fs::write(root.join("tools/apc.ps1"), "").unwrap();
        std::fs::write(root.join("core/apc.exe"), "").unwrap();
        let path = path_for_core(&path_of(&root, &["tools", "core"]), &core_in(&root, "core"), &pathext_names(""));
        assert_eq!(path, Some(path_of(&root, &["core", "tools"])));
    }

    #[cfg(unix)]
    #[test]
    fn path_stays_when_an_earlier_apc_is_the_same_core() {
        let root = bin_dirs("link", &[("core", &["apollo-core"]), ("links", &[])]);
        std::os::unix::fs::symlink(core_in(&root, "core"), root.join("links/apc")).unwrap();
        assert_eq!(path_for_core(&path_of(&root, &["links", "core"]), &core_in(&root, "core"), &apc_names()), None);
    }

    /// cmd may run the linked `apc.exe` while PowerShell runs the other `apc.ps1`.
    #[cfg(unix)]
    #[test]
    fn path_moves_the_core_ahead_of_a_link_folder_with_another_apc() {
        let root = bin_dirs("mixed", &[("core", &["apollo-core"]), ("links", &[])]);
        std::os::unix::fs::symlink(core_in(&root, "core"), root.join("links/apc.exe")).unwrap();
        let path = path_of(&root, &["links", "core"]);
        assert_eq!(path_for_core(&path, &core_in(&root, "core"), &pathext_names("")), None);
        std::fs::write(root.join("links/apc.ps1"), "").unwrap();
        assert_eq!(path_for_core(&path, &core_in(&root, "core"), &pathext_names("")), Some(path_of(&root, &["core", "links"])));
    }

    /// `""` and `tools` are a different folder in each pane, so either may hold another `apc`.
    #[test]
    fn path_moves_the_core_ahead_of_relative_entries_and_keeps_them() {
        let root = bin_dirs("relative", &[("wrappers", &["sudo"]), ("core", &["apollo-core", "apc"])]);
        let path_with = |dirs: [&Path; 4]| std::env::join_paths(dirs).unwrap();
        let (wrappers, core) = (root.join("wrappers"), root.join("core"));
        let path = path_for_core(&path_with([&wrappers, "".as_ref(), "tools".as_ref(), &core]), &core_in(&root, "core"), &apc_names());
        assert_eq!(path, Some(path_with([&wrappers, &core, "".as_ref(), "tools".as_ref()])));
    }

    #[test]
    fn path_gets_a_missing_core_first() {
        let root = bin_dirs("missing", &[("wrappers", &["sudo"]), ("other", &[]), ("core", &["apollo-core", "apc"])]);
        let path = path_for_core(&path_of(&root, &["wrappers", "other"]), &core_in(&root, "core"), &apc_names());
        assert_eq!(path, Some(path_of(&root, &["core", "wrappers", "other"])));
    }

    #[test]
    fn path_is_just_the_core_when_empty() {
        let root = bin_dirs("empty", &[("core", &["apollo-core", "apc"])]);
        let path = path_for_core(std::ffi::OsStr::new(""), &core_in(&root, "core"), &apc_names());
        assert_eq!(path, Some(root.join("core").into_os_string()));
    }
}
