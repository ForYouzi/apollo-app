//! Updates. Apollo never replaces itself: a release build (`APOLLO_RELEASE` set at build
//! time) looks up the latest Apollo release on GitHub and says when a newer one is out;
//! the person downloads it from the Releases page.
//!
//! The core (apollo-core) is updated in place: a release build reads `manifest.json` of its
//! latest release a little after it opens and every hour; a build from source only when
//! `APC_RELEASES_URL` points at a test's folder. A newer core of the same generation
//! is offered, unless a package manager owns it. Within a generation a newer core
//! only adds. Auto and Notify both check without downloading the app; Off waits
//! for a manual check. APOLLO_APP_NO_UPDATE also disables manual checks and core updates.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::settings::UpdateMode;

const EVERY: Duration = Duration::from_secs(60 * 60);
/// After a failed check (offline, a damaged file).
const RETRY: Duration = Duration::from_secs(30 * 60);

/// GitHub's API, or a test server (`APOLLO_GITHUB_API`).
fn github() -> String {
    std::env::var("APOLLO_GITHUB_API").unwrap_or_else(|_| "https://api.github.com".into())
}

/// The latest Apollo release, from GitHub.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct AppRelease {
    pub version: String,
    /// Its page on GitHub (the Releases page if GitHub gave none of ours).
    pub url: String,
}

/// The core the app runs, from its `server.status`, and a newer release waiting.
#[derive(Clone, Default, serde::Serialize)]
pub struct CoreInfo {
    pub version: Option<String>,
    /// A package manager that owns it (homebrew, nix, mise): never updated by the app.
    pub managed: Option<String>,
    pub ready: Option<String>,
    pub updating: bool,
    pub error: Option<String>,
}

static CORE: Mutex<CoreInfo> = Mutex::new(CoreInfo { version: None, managed: None, ready: None, updating: false, error: None });

#[derive(Clone, Default)]
struct State {
    mode: UpdateMode,
    checks: bool,
    checking: bool,
    checked: Option<u64>,
    check_failed: bool,
    refresh: bool,
    manual_check: bool,
    latest: Option<AppRelease>,
}

#[derive(Default)]
struct Updater {
    state: Mutex<State>,
    wake: Condvar,
}

static UPDATER: LazyLock<Updater> = LazyLock::new(Updater::default);

static OFF_BY_ENV: LazyLock<bool> = LazyLock::new(|| {
    env_disables_updates(std::env::var_os("APOLLO_APP_NO_UPDATE").as_deref())
});

fn env_disables_updates(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|value| {
        let value = value.to_string_lossy();
        !value.is_empty() && value != "0" && !value.eq_ignore_ascii_case("false")
    })
}

pub fn disabled_by_env() -> bool {
    *OFF_BY_ENV
}

pub fn set_mode(mode: UpdateMode) {
    UPDATER.set_mode(mode);
}

/// A newer Apollo than this one, if the last check found one.
pub fn latest() -> Option<AppRelease> {
    UPDATER.state().latest.clone()
}

/// What `app.update` opens: the newer release's page, else the Releases page.
pub fn download_page(latest: Option<AppRelease>) -> String {
    latest.map_or_else(|| crate::brand::RELEASES_PAGE.to_owned(), |r| r.url)
}

/// `app.update`: opens the download page and nothing else (no download, no restart).
pub fn open_download(opener: &dyn crate::links::Opener, latest: Option<AppRelease>) {
    opener.open_url(&download_page(latest));
}

/// `release`, if it is newer than `running`.
fn newer_release(release: Option<AppRelease>, running: &str) -> Option<AppRelease> {
    release.filter(|r| newer(&r.version, running))
}

pub fn core() -> CoreInfo {
    CORE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// What the connected core says about itself (on connect and every reconnect).
pub fn set_core(version: Option<String>, managed: Option<String>) {
    set_core_in(&CORE, version, managed);
}

fn set_core_in(core: &Mutex<CoreInfo>, version: Option<String>, managed: Option<String>) {
    let mut c = core.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // A core updated elsewhere (its package manager, a terminal) is no longer offered.
    if let (Some(have), Some(ready)) = (&version, &c.ready)
        && !newer(ready, have)
    {
        c.ready = None;
    }
    c.version = version;
    c.managed = managed;
    if c.managed.is_some() {
        c.error = None;
    }
}

#[derive(Debug, PartialEq)]
enum Product {
    /// The latest Apollo release on GitHub: looked up, never downloaded.
    App,
    Core,
}

/// What each check (hourly, or "Check now") looks for.
fn to_check(app: bool, core: bool) -> Vec<Product> {
    [(app, Product::App), (core, Product::Core)].into_iter().filter_map(|(on, p)| on.then_some(p)).collect()
}

/// A release build checks both; a build from source only what a test server stands in for.
fn plan(release: bool, releases_url: bool, github_url: bool) -> Vec<Product> {
    to_check(release || github_url, release || releases_url)
}

/// For the settings screen: both programs, what's out, when we last looked.
pub fn status() -> serde_json::Value {
    UPDATER.status()
}

pub fn check_now() -> Result<(), &'static str> {
    UPDATER.check_now()
}

/// Starts checking in the background: the latest Apollo release and apollo-core.
pub fn start() {
    if disabled_by_env() {
        return;
    }
    let products = plan(
        option_env!("APOLLO_RELEASE").is_some(),
        std::env::var_os("APC_RELEASES_URL").is_some(),
        std::env::var_os("APOLLO_GITHUB_API").is_some(),
    );
    if products.is_empty() {
        crate::logs::debug!("a build from source: no updates");
        return;
    }
    {
        let mut state = UPDATER.state();
        state.checks = true;
        state.refresh = false;
    }
    std::thread::spawn(move || {
        let mut deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let manual = UPDATER.wait_for_check(deadline);
            let succeeded = UPDATER.check_pass(&products, &github(), &crate::core_bin::release_file("manifest.json"), &CORE, manual);
            deadline = Instant::now() + if succeeded { EVERY } else { RETRY };
        }
    });
}

impl Updater {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn status(&self) -> serde_json::Value {
        let state = self.state().clone();
        let version = state.latest.as_ref().map(|r| &r.version);
        serde_json::json!({
            "app": {
                "version": env!("CARGO_PKG_VERSION"),
                "latest": version,
                "available": version,
                "url": state.latest.as_ref().map_or(crate::brand::RELEASES_PAGE, |r| r.url.as_str()),
                // Older mods read these: Apollo never stages an app update.
                "ready": null,
                "updates": false,
                "downloading": false,
                "error": null,
            },
            // Older mods read it: what changed is on the Releases page.
            "notes": [],
            "core": core(),
            "mode": state.mode,
            "off_because": disabled_by_env().then_some("APOLLO_APP_NO_UPDATE"),
            "checked": state.checked,
            "check_failed": state.check_failed,
            "checks": state.checks,
            "checking": state.checking || state.manual_check,
        })
    }

    fn set_mode(&self, mode: UpdateMode) {
        let mut state = self.state();
        if state.mode != mode {
            state.mode = mode;
            state.refresh = mode != UpdateMode::Off;
            self.wake.notify_one();
        }
    }

    fn check_now(&self) -> Result<(), &'static str> {
        let mut state = self.state();
        if !state.checks {
            return Err("this build does not check for updates");
        }
        if !state.checking {
            state.manual_check = true;
            self.wake.notify_one();
        }
        Ok(())
    }

    /// Wait for a check, returning whether it was requested manually (allowed even in Off).
    fn wait_for_check(&self, deadline: Instant) -> bool {
        let mut state = self.state();
        loop {
            if state.manual_check || (state.mode != UpdateMode::Off && (state.refresh || Instant::now() >= deadline)) {
                let manual = std::mem::take(&mut state.manual_check);
                state.refresh = false;
                state.checking = true;
                return manual;
            }
            state = if state.mode == UpdateMode::Off {
                self.wake.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner)
            } else {
                self.wake.wait_timeout(state, deadline.saturating_duration_since(Instant::now())).unwrap_or_else(std::sync::PoisonError::into_inner).0
            };
        }
    }

    /// Recheck the mode between requests in case the user turned checks off mid-pass.
    fn check_pass(&self, products: &[Product], github: &str, manifest: &str, core: &Mutex<CoreInfo>, manual: bool) -> bool {
        let allowed = || manual || self.state().mode != UpdateMode::Off;
        let mut succeeded = true;
        if products.contains(&Product::App) && allowed() {
            match latest_app_from(github) {
                Ok(found) => {
                    crate::logs::ended("app release");
                    let found = newer_release(found, env!("CARGO_PKG_VERSION"));
                    if let Some(release) = &found && crate::logs::began(&format!("news: {}", release.version)) {
                        crate::logs::info!("{} {} is there", crate::brand::NAME, release.version);
                    }
                    self.state().latest = found;
                }
                Err(e) => {
                    crate::logs::failing("app release", crate::logs::Level::Info, format_args!("cannot look for a new {}: {e}", crate::brand::NAME));
                    succeeded = false;
                }
            }
        }
        if products.contains(&Product::Core) && allowed() {
            match check_core(manifest, core) {
                Ok(()) => drop(crate::logs::ended("core release")),
                Err(e) => {
                    crate::logs::failing("core release", crate::logs::Level::Info, format_args!("cannot look for a new apollo-core: {e}"));
                    succeeded = false;
                }
            }
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let mut state = self.state();
        if manual || state.mode != UpdateMode::Off {
            state.checked = checked_at(succeeded, now);
            state.check_failed = !succeeded;
        }
        state.checking = false;
        succeeded
    }
}

fn checked_at(succeeded: bool, now: u64) -> Option<u64> {
    succeeded.then_some(now)
}

/// The latest published Apollo release (`Ok(None)`: none yet, or not one we can name). What went wrong is for the log.
fn latest_app_from(github: &str) -> Result<Option<AppRelease>, String> {
    let url = format!("{github}/repos/{}/releases/latest", crate::brand::GITHUB_REPO);
    let text = curl_text_with(&url, &["-H", "Accept: application/vnd.github+json", "-H", "X-GitHub-Api-Version: 2022-11-28"])?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| crate::logs::why(&e))?;
    Ok(parse_latest(&json))
}

/// What GitHub's `releases/latest` says, if it is a published release with a version
/// tag (`v0.0.6` or `0.0.6`). Only a page of our own repository is linked.
fn parse_latest(json: &serde_json::Value) -> Option<AppRelease> {
    if json["draft"].as_bool() != Some(false) || json["prerelease"].as_bool() != Some(false) {
        return None;
    }
    let version = json["tag_name"].as_str()?.trim();
    let version = version.strip_prefix('v').unwrap_or(version);
    let mut parts = version.split('.');
    let numeric = (0..3).all(|_| parts.next().is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())));
    if !numeric || parts.next().is_some() {
        return None;
    }
    let ours = format!("{}/", crate::brand::RELEASES_PAGE);
    let url = json["html_url"].as_str().filter(|u| u.starts_with(&ours) && !u.contains(['"', '\'', ' ', '\n'])).unwrap_or(crate::brand::RELEASES_PAGE);
    Some(AppRelease { version: version.to_owned(), url: url.to_owned() })
}

/// Looks for a newer core of this app's generation.
fn check_core(manifest: &str, core: &Mutex<CoreInfo>) -> Result<(), String> {
    let have = core.lock().unwrap_or_else(std::sync::PoisonError::into_inner).version.clone();
    let Some(have) = have else { return Ok(()) };
    let latest = latest_core_from(manifest)?;
    let same = latest.generation == Some(crate::apc::GENERATION);
    core.lock().unwrap_or_else(std::sync::PoisonError::into_inner).ready = (same && newer(&latest.version, &have)).then_some(latest.version);
    Ok(())
}

#[derive(serde::Deserialize)]
struct CoreRelease {
    version: String,
    generation: Option<u64>,
}

fn latest_core_from(manifest: &str) -> Result<CoreRelease, String> {
    let text = curl_text(manifest)?;
    serde_json::from_str(&text).map_err(|e| crate::logs::why(&e))
}

/// `apc update` (terminals keep running; the app reconnects when the core restarts).
pub fn update_core() {
    if disabled_by_env() {
        return;
    }
    {
        let mut c = CORE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if c.updating || c.managed.is_some() {
            return;
        }
        c.updating = true;
        c.error = None;
    }
    std::thread::spawn(|| {
        let result = crate::core_bin::update();
        let mut c = CORE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        c.updating = false;
        match result {
            Ok(now) => {
                crate::logs::info!("apollo-core is updated to {}", crate::logs::word(&now));
                c.version = Some(now);
                c.ready = None;
            }
            Err(e) => {
                crate::logs::error!("cannot update apollo-core: `apc update` says why");
                c.error = Some(e);
            }
        }
    });
}

/// Plain restart (including WSL settings changes): reopen this exact executable after exit.
pub fn relaunch() -> bool {
    match relaunch_command().and_then(|mut cmd| cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()) {
        Ok(_) => true,
        Err(e) => {
            crate::logs::error!("cannot start the app again: {}", crate::logs::why(&e));
            false
        }
    }
}

#[cfg(windows)]
fn relaunch_command() -> std::io::Result<Command> {
    let exe = std::env::current_exe()?.to_string_lossy().replace('\'', "''");
    let script = format!("Wait-Process -Id {} -ErrorAction SilentlyContinue; Start-Process '{exe}'", std::process::id());
    let mut cmd = crate::spawn::command("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    Ok(cmd)
}

#[cfg(unix)]
fn relaunch_command() -> std::io::Result<Command> {
    let mut cmd = crate::spawn::detached_command("sh");
    cmd.args(["-c", r#"while kill -0 "$0" 2>/dev/null; do sleep 0.1; done; exec "$1""#])
        .arg(std::process::id().to_string())
        .arg(std::env::current_exe()?);
    Ok(cmd)
}

/// curl and tar: on Windows its own (System32), since Git's tar, often first
/// on PATH, takes `C:\...` for a remote host.
pub fn system(name: &str) -> PathBuf {
    match std::env::var_os("SystemRoot").filter(|_| cfg!(windows)) {
        Some(root) => PathBuf::from(root).join("System32").join(format!("{name}.exe")),
        None => PathBuf::from(name),
    }
}

/// Tells what the app wrote or ships from anything else.
pub(crate) fn sha256(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn curl_text(url: &str) -> Result<String, String> {
    curl_text_with(url, &[])
}

/// GitHub's API wants a User-Agent; curl sends its own.
fn curl_text_with(url: &str, headers: &[&str]) -> Result<String, String> {
    let out = crate::spawn::command(system("curl")).args(["-fsSL", "--max-time", "30"]).args(headers).arg(url).stdin(Stdio::null()).output().map_err(|e| format!("no curl: {}", crate::logs::why(&e)))?;
    if !out.status.success() {
        return Err(out.status.code().map_or("curl was ended".into(), |code| format!("curl ended with {code}")));
    }
    String::from_utf8(out.stdout).map_err(|_| "the answer is not text".into())
}

/// `a` is a later version than `b` (semver; `0.2.0-rc.1` comes before `0.2.0`).
pub(crate) fn newer(a: &str, b: &str) -> bool {
    fn parts(v: &str) -> (Vec<u64>, Option<&str>) {
        let (core, pre) = v.trim_start_matches('v').split_once('-').map_or((v.trim_start_matches('v'), None), |(c, p)| (c, Some(p)));
        (core.split('.').map(|n| n.parse().unwrap_or(0)).collect(), pre)
    }
    let ((ca, pa), (cb, pb)) = (parts(a), parts(b));
    match ca.cmp(&cb) {
        std::cmp::Ordering::Equal => match (pa, pb) {
            (None, Some(_)) => true,
            (Some(x), Some(y)) => x > y,
            _ => false,
        },
        o => o == std::cmp::Ordering::Greater,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apollo_never_updates_itself() {
        let s = status();
        for k in ["notes", "core", "checked", "checks", "checking", "check_failed", "mode", "off_because"] {
            assert!(s.get(k).is_some(), "{k}");
        }
        assert_eq!(s["notes"], serde_json::json!([]), "older mods read them; what changed is on the Releases page");
        assert_eq!(s["app"]["updates"], false);
        assert_eq!(s["app"]["downloading"], false);
        assert_eq!(s["app"].get("error"), Some(&serde_json::Value::Null));
        assert_eq!(s["off_because"], serde_json::json!(disabled_by_env().then_some("APOLLO_APP_NO_UPDATE")));
        assert_eq!(s["app"]["ready"], serde_json::Value::Null);
        assert_eq!(s["app"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(s["app"]["url"], crate::brand::RELEASES_PAGE);
    }

    #[test]
    fn no_update_env_matches_package_manager_values() {
        use std::ffi::OsStr;

        assert!(!env_disables_updates(None));
        for value in ["", "0", "false", "False", "FALSE"] {
            assert!(!env_disables_updates(Some(OsStr::new(value))), "{value:?}");
        }
        for value in ["1", "true", "yes", "homebrew", "no"] {
            assert!(env_disables_updates(Some(OsStr::new(value))), "{value:?}");
        }
    }

    #[test]
    fn off_ignores_deadlines_and_enabling_either_mode_wakes_the_checker() {
        use std::sync::{Arc, mpsc};
        let updater = Arc::new(Updater::default());
        assert_eq!(updater.check_now(), Err("this build does not check for updates"));
        updater.state().checks = true;
        for mode in [UpdateMode::Notify, UpdateMode::Auto] {
            updater.set_mode(UpdateMode::Off);
            let (sent, received) = mpsc::channel();
            let worker = updater.clone();
            let check = std::thread::spawn(move || sent.send(worker.wait_for_check(Instant::now())).unwrap());
            assert_eq!(received.recv_timeout(Duration::from_millis(100)), Err(mpsc::RecvTimeoutError::Timeout));
            updater.set_mode(mode);
            assert_eq!(received.recv_timeout(Duration::from_secs(5)), Ok(false));
            check.join().unwrap();
            let status = updater.status();
            assert_eq!(status["mode"], serde_json::json!(mode));
            assert_eq!(status["checking"], true);
            assert_eq!(status["app"]["updates"], false);
            assert!(updater.check_pass(&[], "", "", &CORE, false));
        }
    }

    #[test]
    fn plain_restart_targets_the_current_executable() {
        let command = relaunch_command().unwrap();
        let exe = std::env::current_exe().unwrap();
        #[cfg(unix)]
        assert_eq!(command.get_args().last(), Some(exe.as_os_str()));
        #[cfg(windows)]
        assert!(command.get_args().last().unwrap().to_string_lossy().ends_with(&format!("Start-Process '{}'", exe.to_string_lossy().replace('\'', "''"))));
    }

    #[test]
    fn a_release_checks_github_and_the_core() {
        assert_eq!(plan(true, false, false), [Product::App, Product::Core]);
        assert_eq!(plan(false, false, false), Vec::<Product>::new());
        assert_eq!(plan(false, true, false), [Product::Core]);
        assert_eq!(plan(false, false, true), [Product::App]);
    }

    #[test]
    fn github_latest_release_is_read_strictly() {
        let page = |tag: &str| format!("{}/tag/{tag}", crate::brand::RELEASES_PAGE);
        let release = |tag: &str, draft, pre, url: &str| serde_json::json!({"tag_name": tag, "draft": draft, "prerelease": pre, "html_url": url});
        assert_eq!(parse_latest(&release("v0.0.6", false, false, &page("v0.0.6"))), Some(AppRelease { version: "0.0.6".into(), url: page("v0.0.6") }));
        assert_eq!(parse_latest(&release("1.2.30", false, false, &page("1.2.30"))).map(|r| r.version), Some("1.2.30".into()));
        // Not ours, or not a link at all: the Releases page instead.
        for url in ["https://evil.example/apollo-dev-tools/apollo-app/releases/x", "https://github.com/apollo-dev-tools/apollo-app-evil/releases/x", "javascript:alert(1)"] {
            assert_eq!(parse_latest(&release("v0.0.7", false, false, url)).map(|r| r.url), Some(crate::brand::RELEASES_PAGE.into()), "{url}");
        }
        for (tag, draft, pre) in [("v0.0.7", true, false), ("v0.0.7-rc.1", false, true), ("v0.0.7", false, true), ("nightly", false, false), ("v0.0", false, false), ("v0.0.7.1", false, false), ("v0.0.x", false, false), ("", false, false)] {
            assert_eq!(parse_latest(&release(tag, draft, pre, &page(tag))), None, "{tag} draft={draft} pre={pre}");
        }
        assert_eq!(parse_latest(&serde_json::json!({"message": "Not Found"})), None);
        assert_eq!(parse_latest(&serde_json::json!({"tag_name": "v0.0.7"})), None, "missing draft/prerelease flags");
    }

    #[test]
    fn a_core_updated_elsewhere_is_no_longer_offered() {
        let core = Mutex::new(CoreInfo { version: Some("0.1.18".into()), ready: Some("0.1.20".into()), ..Default::default() });
        set_core_in(&core, Some("0.1.19".into()), None);
        assert_eq!(core.lock().unwrap().ready.as_deref(), Some("0.1.20"), "still newer: still offered");
        set_core_in(&core, Some("0.1.20".into()), None);
        assert_eq!(core.lock().unwrap().ready, None, "installed elsewhere: no longer offered");
        assert_eq!(core.lock().unwrap().version.as_deref(), Some("0.1.20"));
        core.lock().unwrap().ready = Some("0.1.21".into());
        set_core_in(&core, None, Some("homebrew".into()));
        assert_eq!(core.lock().unwrap().version, None, "an unknown version is reported as unknown");
        assert_eq!(core.lock().unwrap().ready.as_deref(), Some("0.1.21"));
    }

    /// Records what `app.update` asked the system to do.
    #[derive(Default)]
    struct Recorder(std::cell::RefCell<Vec<String>>);
    impl crate::links::Opener for Recorder {
        fn reveal(&self, item: &std::path::Path) -> std::io::Result<()> {
            self.0.borrow_mut().push(format!("reveal {}", item.display()));
            Ok(())
        }
        fn open_folder(&self, dir: &std::path::Path) {
            self.0.borrow_mut().push(format!("folder {}", dir.display()));
        }
        fn open_url(&self, url: &str) {
            self.0.borrow_mut().push(format!("url {url}"));
        }
    }

    #[test]
    fn app_update_only_opens_the_download_page() {
        let page = format!("{}/tag/v9.9.9", crate::brand::RELEASES_PAGE);
        let opened = Recorder::default();
        open_download(&opened, Some(AppRelease { version: "9.9.9".into(), url: page.clone() }));
        open_download(&opened, None);
        assert_eq!(*opened.0.borrow(), [format!("url {page}"), format!("url {}", crate::brand::RELEASES_PAGE)]);
    }

    #[test]
    fn download_opens_the_newer_release_or_the_releases_page() {
        let page = format!("{}/tag/v9.9.9", crate::brand::RELEASES_PAGE);
        assert_eq!(download_page(Some(AppRelease { version: "9.9.9".into(), url: page.clone() })), page);
        assert_eq!(download_page(None), crate::brand::RELEASES_PAGE);
    }

    #[test]
    fn only_a_newer_release_is_offered() {
        let r = |v: &str| Some(AppRelease { version: v.into(), url: crate::brand::RELEASES_PAGE.into() });
        assert_eq!(newer_release(r("0.0.7"), "0.0.6"), r("0.0.7"));
        for v in ["0.0.6", "0.0.5"] {
            assert_eq!(newer_release(r(v), "0.0.6"), None);
        }
        assert_eq!(newer_release(None, "0.0.6"), None);
    }

    /// A local server that answers `path` with `body` (404 otherwise) and records
    /// what was asked for, until `/stop`.
    fn serve(answers: Vec<(&'static str, String)>) -> (String, std::sync::Arc<Mutex<Vec<String>>>, impl FnOnce()) {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = std::sync::Arc::new(Mutex::new(Vec::<String>::new()));
        let server = std::thread::spawn({
            let seen = seen.clone();
            move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        let mut byte = [0];
                        stream.read_exact(&mut byte).unwrap();
                        request.push(byte[0]);
                    }
                    let path = String::from_utf8_lossy(&request).split(' ').nth(1).unwrap_or_default().to_owned();
                    if path == "/stop" {
                        return;
                    }
                    seen.lock().unwrap().push(path.clone());
                    match answers.iter().find(|(p, _)| *p == path) {
                        Some((_, body)) => write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap(),
                        None => write!(stream, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap(),
                    }
                }
            }
        });
        let stop = move || {
            use std::io::Write;
            write!(std::net::TcpStream::connect(addr).unwrap(), "GET /stop HTTP/1.1\r\n\r\n").unwrap();
            server.join().unwrap();
        };
        (format!("http://{addr}"), seen, stop)
    }

    /// "Check now" end to end, against local servers: it wakes the checker, whose pass
    /// asks GitHub for the latest release and the core's for its manifest.
    #[test]
    fn check_now_looks_up_github_and_the_core_only() {
        let endpoint = format!("/repos/{}/releases/latest", crate::brand::GITHUB_REPO);
        let release = serde_json::json!({"tag_name": "v99.0.0", "draft": false, "prerelease": false, "html_url": format!("{}/tag/v99.0.0", crate::brand::RELEASES_PAGE)}).to_string();
        let core_body = format!(r#"{{"version":"99.0.0","generation":{}}}"#, crate::apc::GENERATION);
        let (url, seen, stop) = serve(vec![(Box::leak(endpoint.clone().into_boxed_str()), release), ("/manifest.json", core_body)]);

        let products = plan(true, true, true);
        let core = Mutex::new(CoreInfo { version: Some("0.0.1".into()), ..Default::default() });
        let updater = std::sync::Arc::new(Updater::default());
        updater.state().checks = true;
        updater.set_mode(UpdateMode::Off);
        let worker = updater.clone();
        let checker = std::thread::spawn(move || {
            let woke = std::time::Instant::now();
            let manual = worker.wait_for_check(Instant::now() + Duration::from_secs(20));
            assert!(manual);
            let woke = woke.elapsed();
            (woke, worker.check_pass(&products, &url, &format!("{url}/manifest.json"), &core, manual), core.into_inner().unwrap().ready)
        });
        updater.check_now().unwrap();
        let (woke, succeeded, ready) = checker.join().unwrap();
        stop();

        assert!(woke < Duration::from_secs(10), "Check now did not wake the checker ({woke:?})");
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen, [endpoint.as_str(), "/manifest.json"]);
        assert!(succeeded);
        assert_eq!(ready.as_deref(), Some("99.0.0"));
        assert_eq!(updater.state().latest.as_ref().map(|r| r.version.as_str()), Some("99.0.0"));
        let s = updater.status();
        assert_eq!(s["mode"], "off");
        assert_eq!(s["checking"], false);
        assert_eq!(s["check_failed"], false);
        assert_eq!(s["app"]["latest"], "99.0.0");
        assert_eq!(s["app"]["available"], s["app"]["latest"]);
        assert_eq!(s["app"]["updates"], false);
    }

    #[cfg(unix)]
    #[test]
    fn a_newer_core_of_this_generation_is_offered_unless_it_is_managed_and_a_failure_is_told() {
        let root = std::env::temp_dir().join(format!("apollo-core-release-{}", std::process::id()));
        let url = std::ffi::OsString::from(format!("file://{}", root.display()));
        if std::env::var_os("APOLLO_TEST_ALONE").is_none() { std::fs::create_dir_all(root.join("core")).unwrap(); }
        if !crate::core_bin::tests::alone("update::tests::a_newer_core_of_this_generation_is_offered_unless_it_is_managed_and_a_failure_is_told", &[("APC_RELEASES_URL", &url), ("HOME", root.as_os_str())]) {
            std::fs::remove_dir_all(root).unwrap();
            return;
        }
        let manifest = crate::core_bin::release_file("manifest.json");
        let file = crate::mods::home().join("core/latest.json");
        set_core(Some("0.1.1".into()), None);
        assert!(check_core(&manifest, &CORE).is_err(), "no list there");
        for (version, generation, offered) in [("0.1.2", 2, true), ("0.1.1", 2, false), ("0.1.0", 2, false), ("0.2.0", 3, false), ("0.1.2", 2, true)] {
            std::fs::write(&file, format!(r#"{{"version":"{version}","generation":{generation},"notes":"v{version}","targets":{{}}}}"#)).unwrap();
            check_core(&manifest, &CORE).unwrap();
            assert_eq!(core().ready.as_deref(), offered.then_some(version), "{version}, generation {generation}");
        }
        crate::core_bin::use_core(PathBuf::from("/nonexistent/apollo-core"));
        for manager in ["nix", "homebrew", "mise", "system package manager"] {
            CORE.lock().unwrap().error = Some("an earlier update failed".into());
            set_core(Some("0.1.1".into()), Some(manager.into()));
            update_core();
            let state = core();
            assert_eq!((state.managed.as_deref(), state.ready.as_deref()), (Some(manager), Some("0.1.2")), "said, not done");
            assert!(!state.updating && state.error.is_none());
        }
        set_core(Some("0.1.1".into()), None);
        crate::core_bin::use_core(crate::core_bin::tests::fixtures().join("apollo-core"));
        let update = || {
            update_core();
            while core().updating { std::thread::sleep(Duration::from_millis(10)); }
            core()
        };
        // SAFETY: this process runs this test only, and no update runs now.
        unsafe { std::env::set_var("FAILS", "1") };
        let state = update();
        assert_eq!((state.version.as_deref(), state.ready.as_deref(), state.error.as_deref()), (Some("0.1.1"), Some("0.1.2"), Some("the download is damaged (try again)")));
        unsafe { std::env::remove_var("FAILS") };
        let state = update();
        assert_eq!((state.version.as_deref(), state.ready, state.error), (Some("0.1.2"), None, None));
    }

    /// Everything the app fetches or opens is its own project's, not the one it was forked from.
    #[test]
    fn nothing_asks_the_servers_of_the_app_it_was_forked_from() {
        let host = concat!("her", "dr.dev");
        let mut folders = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"), PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("defaults")];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()) {
                if entry.is_dir() { folders.push(entry); continue; }
                assert!(!String::from_utf8_lossy(&std::fs::read(&entry).unwrap()).contains(host), "{}", entry.display());
            }
        }
    }

    #[test]
    fn failed_check_clears_success_and_recovery_records_a_new_time() {
        let endpoint = format!("/repos/{}/releases/latest", crate::brand::GITHUB_REPO);
        let body = serde_json::json!({"tag_name": format!("v{}", env!("CARGO_PKG_VERSION")), "draft": false, "prerelease": false}).to_string();
        // GitHub unreachable: a closed port. Then a server that answers.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let down = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let mut checked = checked_at(true, 100);
        assert_eq!(checked, Some(100));
        let failed = latest_app_from(&down);
        assert!(failed.is_err(), "an unreachable GitHub must fail: {failed:?}");
        // The whole pass fails, so the checker retries sooner and Settings says so.
        let core = Mutex::new(CoreInfo::default());
        let updater = Updater::default();
        let pass = updater.check_pass(&[Product::App], &down, &down, &core, false);
        assert_eq!(updater.status()["check_failed"], true);
        assert!(!pass, "a failed GitHub lookup must fail the check");
        checked = checked_at(pass, 200);
        assert_eq!(checked, None);
        let (url, _, stop) = serve(vec![(Box::leak(endpoint.into_boxed_str()), body)]);
        assert!(updater.check_pass(&[Product::App], &url, &url, &core, false));
        assert_eq!(updater.status()["check_failed"], false);
        let recovered = latest_app_from(&url);
        stop();
        assert_eq!(recovered.map(|r| r.map(|r| r.version)), Ok(Some(env!("CARGO_PKG_VERSION").to_owned())));
        checked = checked_at(true, 300);
        assert_eq!(checked, Some(300));
    }

    #[test]
    fn versions_compare_like_semver() {
        assert!(newer("0.2.0", "0.1.9"));
        assert!(newer("0.10.0", "0.9.0"));
        assert!(newer("1.0.0", "1.0.0-rc.1"));
        assert!(!newer("1.0.0-rc.1", "1.0.0"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.0.9", "0.1.0"));
    }

    #[test]
    fn sha256_is_hex() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
