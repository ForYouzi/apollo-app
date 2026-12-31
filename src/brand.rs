//! Apollo's identity. Internal apollo ids (apollo-core, ~/.config/apollo-app, APOLLO_*) stay.

/// A literal: scripts/brand-plist reads it with sed.
pub const NAME: &str = "Apollo";
/// `NAME` as a literal, for `concat!` where a `&'static str` is required (a test keeps them equal).
macro_rules! name {
    () => {
        "Apollo"
    };
}
pub(crate) use name;
/// Shared by system notifications and scripts/brand-plist for the macOS Info.plist.
pub const BUNDLE_ID: &str = "apollo.dev.tools.apollo";
/// What it was up to 1.0.0. Windows still has the app's name under it, for notifications.
#[cfg(windows)]
const OLD_BUNDLE_ID: &str = "com.foryouzi.apollo";

/// Takes the entry of the old id away: nothing shows notifications under it any more.
#[cfg(windows)]
pub fn forget_old_id() { forget(OLD_BUNDLE_ID); }

#[cfg(windows)]
fn forget(id: &str) {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};
    let path: Vec<u16> = format!(r"Software\Classes\AppUserModelId\{id}").encode_utf16().chain([0]).collect();
    // SAFETY: the path ends with a zero and outlives the call. An entry that isn't there is no fault.
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr()) };
}

pub const APP_ID: &str = "apollo-app";
#[cfg(any(target_os = "macos", test))]
pub const BUNDLE: &str = "Apollo.app";
#[cfg(any(target_os = "macos", test))]
pub const EXECUTABLE: &str = "Apollo";
/// Where Apollo's releases are: the update check asks GitHub for its latest one.
pub const GITHUB_REPO: &str = "apollo-dev-tools/apollo-app";
pub const RELEASES_PAGE: &str = "https://github.com/apollo-dev-tools/apollo-app/releases";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_names() {
        assert_eq!((NAME, BUNDLE_ID, APP_ID, BUNDLE, EXECUTABLE), ("Apollo", "apollo.dev.tools.apollo", "apollo-app", "Apollo.app", "Apollo"));
        assert_eq!(name!(), NAME);
        assert!(include_str!("main.rs").contains("cx.set_app_identity(brand::BUNDLE_ID, brand::NAME)"));
        assert_eq!(RELEASES_PAGE, format!("https://github.com/{GITHUB_REPO}/releases"));
        assert!(crate::HELP.starts_with("apollo-app: the Apollo desktop app. With no arguments"), "{}", crate::HELP);
    }

    /// Uninstalled, or with a new id: Windows doesn't keep the app's name for notifications.
    #[test]
    fn the_entry_for_notifications_goes() {
        let uninstall = include_str!("../distribution/uninstall.ps1");
        assert!(uninstall.contains(&format!("'Software\\Classes\\AppUserModelId\\{BUNDLE_ID}'")));
        #[cfg(windows)]
        {
            let id = format!("apollo.test.{}", std::process::id());
            let key = format!(r"HKCU\Software\Classes\AppUserModelId\{id}");
            let reg = |args: &[&str]| std::process::Command::new("reg").args(args).output().unwrap().status.success();
            assert!(reg(&["add", &key, "/v", "DisplayName", "/d", "x", "/f"]) && reg(&["query", &key]));
            forget(&id);
            assert!(!reg(&["query", &key]));
            forget(&id);
        }
    }

    #[test]
    fn icons_are_valid() {
        assert!(image::load_from_memory(include_bytes!("../assets/icons/apollo-ui-icon.png")).is_ok());
        assert!(include_bytes!("../assets/icons/Apollo.icns").starts_with(b"icns"));
        assert!(include_bytes!("../assets/icons/apollo-app.ico").starts_with(&[0, 0, 1, 0]));
    }

    /// The welcome and the sidebar show `frame/welcome/apollo.png`: the icon at 160x160.
    #[test]
    fn shipped_welcome_image_is_the_apollo_icon() {
        let bytes = include_bytes!("../defaults/frame/welcome/apollo.png");
        let shipped = image::load_from_memory(bytes).unwrap().to_rgba8();
        assert_eq!(shipped.dimensions(), (160, 160));
        let icon = image::load_from_memory(include_bytes!("../assets/icons/apollo-ui-icon.png")).unwrap();
        let icon = icon.resize_exact(160, 160, image::imageops::FilterType::Triangle).to_rgba8();
        let diff: u64 = shipped.as_raw().iter().zip(icon.as_raw()).map(|(a, b)| a.abs_diff(*b) as u64).sum();
        let mean = diff as f64 / shipped.as_raw().len() as f64;
        assert!(mean < 6.0, "not the Apollo icon: mean channel difference {mean:.1}");
    }

    #[cfg(unix)]
    #[test]
    fn info_plist_renders_from_brand() {
        let out = std::process::Command::new("bash").args(["scripts/brand-plist", "9.8.7"]).current_dir(env!("CARGO_MANIFEST_DIR")).output().unwrap();
        let plist = String::from_utf8(out.stdout).unwrap();
        for want in [BUNDLE_ID, "<string>Apollo</string>", "<string>9.8.7</string>"] {
            assert!(plist.contains(want), "{want}");
        }
        assert!(!plist.contains('@'));
        // scripts/package and install-macos name the bundle from these.
        for (name, want) in [("NAME", NAME), ("BUNDLE_ID", BUNDLE_ID), ("EXECUTABLE", EXECUTABLE), ("BUNDLE", BUNDLE), ("APP_ID", APP_ID)] {
            let out = std::process::Command::new("bash").args(["scripts/brand-plist", "--const", name]).current_dir(env!("CARGO_MANIFEST_DIR")).output().unwrap();
            assert_eq!(String::from_utf8(out.stdout).unwrap().trim_end(), want, "brand-plist --const {name}");
        }
        for key in ["CFBundleName", "CFBundleDisplayName"] {
            assert!(plist.contains(&format!("<key>{key}</key><string>Apollo</string>")), "{key}: {plist}");
        }
    }

    /// With macOS's Dark icon style, an icon without its own dark look is darkened to black.
    /// `Apollo.icon` keeps the yellow in Dark; `scripts/mac-icon` compiles it into `Assets.car`,
    /// which the bundle names by `CFBundleIconName` (`Apollo.icns` stays for older macOS).
    #[test]
    fn mac_icon_stays_yellow_in_dark() {
        let icon: serde_json::Value = serde_json::from_str(include_str!("../assets/icons/Apollo.icon/icon.json")).unwrap();
        let fills = icon["fill-specializations"].as_array().unwrap();
        let fill = |appearance: Option<&str>| fills.iter().find(|f| f["appearance"].as_str() == appearance).map(|f| &f["value"]);
        let light = fill(None).expect("no default fill");
        assert_eq!(light["linear-gradient"][0], "srgb:0.98431,0.78824,0.29020,1.00000", "not apollo.svg's #fbc94a");
        assert_eq!(fill(Some("dark")), Some(light), "Dark must keep the yellow fill");
        assert!(include_bytes!("../assets/icons/Assets.car").starts_with(b"BOMStore"));
        let plist = include_str!("../packaging/Info.plist.in");
        assert!(plist.contains("<key>CFBundleIconName</key><string>Apollo</string>") && plist.contains("<key>CFBundleIconFile</key><string>Apollo</string>"));
        for (script, src) in [("package", include_str!("../scripts/package")), ("install-macos", include_str!("../scripts/install-macos"))] {
            assert!(src.contains("cp assets/icons/Assets.car \"$app/Contents/Resources/Assets.car\""), "{script} doesn't ship Assets.car");
        }
    }

    /// The window's app id (Wayland app_id, X11 WM_CLASS) is `APP_ID`: the launcher entry
    /// must be named after it and claim it, or the window shows up as a separate, iconless app.
    #[test]
    fn linux_launcher_entry_matches_the_app_id() {
        // A Windows checkout has CRLF line endings: normalize, then check both forms.
        let src = include_str!("../scripts/install-linux").replace("\r\n", "\n");
        for src in [src.clone(), src.replace('\n', "\r\n")] {
            let src = src.replace("\r\n", "\n");
            for want in ["id=$(scripts/brand-plist --const APP_ID)", "name=$(scripts/brand-plist --const NAME)", "\"$data/applications/$id.desktop\"", "Name=$name\n", "Icon=$id\n", "StartupWMClass=$id\n"] {
                assert!(src.contains(want), "install-linux lacks {want}");
            }
        }
    }

    /// Windows installs hold one program, `apollo-app.exe`: the zip, and the source
    /// install that replaces its folder whole (so an old `apollo-app.exe` goes with it).
    #[test]
    fn windows_installs_ship_only_apollo_app() {
        // The Windows zip and its release check, word for word: any edit to either is reviewed here.
        let package = include_str!("../scripts/package").replace("\r\n", "\n");
        // From the line that drops an older zip: 7z would add to it, keeping files it had.
        let start = package.find("rm -f \"$out\"\nif [[ $os == windows ]]; then\n").expect("scripts/package has no Windows branch after rm -f \"$out\"");
        let windows = &package[start..start + package[start..].find("\nelse\n").unwrap()];
        assert_eq!(windows, r#"rm -f "$out"
if [[ $os == windows ]]; then
  dir="$work/apollo-app"
  mkdir -p "$dir"
  cp "$bin/apollo-app.exe" "$dir/apollo-app.exe"
  cp assets/icons/apollo.svg "$dir/apollo-app.svg"
  cp LICENSE NOTICE THIRD-PARTY-NOTICES "$dir/"
  cmp "$dir/THIRD-PARTY-NOTICES" THIRD-PARTY-NOTICES
  (cd "$work" && 7z a -tzip "$out" apollo-app >/dev/null)"#, "scripts/package's Windows branch: only apollo-app.exe, its icon, LICENSE and notices");
        // The release checks the zip holds exactly these files and runs the version it was tagged with.
        let release = include_str!("../.github/workflows/release.yml").replace("\r\n", "\n");
        let check = &release[release.find("- name: Check the Windows zip").unwrap()..];
        let check = &check[..check.find("- uses:").unwrap()];
        assert_eq!(check, r#"- name: Check the Windows zip (no window)
        if: runner.os == 'Windows'
        run: |
          x=$(mktemp -d); 7z x -o"$x" dist/apollo-app-*-windows-x86_64.zip >/dev/null
          # Exactly these files: on Windows the command is apollo-app, with no second copy.
          diff <(printf '%s\n' apollo-app/apollo-app.exe apollo-app/apollo-app.svg apollo-app/LICENSE apollo-app/NOTICE apollo-app/THIRD-PARTY-NOTICES | sort) <(cd "$x" && find . -type f | sed 's|^\./||' | sort)
          APOLLO_APP_HOME="$x/home" "$x/apollo-app/apollo-app.exe" --version > "$x/version"
          cmp "$x/version" <(printf 'apollo-app %s\n' "$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)")
      "#, "release.yml's Windows zip check");
        // Whole lines, so a commented-out line doesn't count.
        let has_line = |text: &str, line: &str| text.lines().any(|l| l.trim() == line);
        let build = &release[release.find("\n  build:\n").unwrap()..release.find("- name: Check the Windows zip").unwrap()];
        assert!(has_line(build, "defaults: { run: { shell: bash } }"), "the Windows zip check is bash: the build job must keep its bash default");
        let install = include_str!("../scripts/install-windows.ps1").replace("\r\n", "\n");
        for want in [
            "Copy-Item -LiteralPath $Binary -Destination \"$stage\\apollo-app.exe\"",
            "Copy-Item -LiteralPath $Icon -Destination \"$stage\\apollo-app.svg\"",
            "$link.TargetPath = Join-Path $dir \"apollo-app.exe\"",
            "Write-Host \"Installed Apollo (apollo-app). Quit and reopen Apollo to use the new build.\"",
        ] {
            assert!(has_line(&install, want), "scripts/install-windows.ps1 lacks the line {want}");
        }
        // Upgrades keep the folder already on PATH, and the installer test replaces that same folder.
        let install_test = include_str!("../scripts/test-install-windows.ps1").replace("\r\n", "\n");
        assert!(has_line(&install, "$dir = Join-Path $env:LOCALAPPDATA \"Programs\\apollo-app\""), "scripts/install-windows.ps1 must keep Programs\\apollo-app");
        assert!(has_line(&install_test, "$destination = Join-Path $tmp \"Programs\\apollo-app\""), "scripts/test-install-windows.ps1 must upgrade the installer's folder");
        // The icon beside the exe marks the install folder (src/install_folder.rs): every
        // Windows install must ship one the app recognises.
        let icon = |line: &str| line.rsplit(['/', '\\']).next().map(|n| n.trim_end_matches('"').to_owned());
        let zip_icons: Vec<_> = windows.lines().filter(|l| l.contains(".svg\"") && l.trim_start().starts_with("cp ")).filter_map(icon).collect();
        let script = include_str!("../scripts/install-windows.ps1").replace("\r\n", "\n");
        let script_icons: Vec<_> = script.lines().filter(|l| l.contains("Copy-Item") && l.contains(".svg\"")).filter_map(icon).collect();
        for (from, icons) in [("scripts/package", &zip_icons), ("scripts/install-windows.ps1", &script_icons)] {
            assert!(!icons.is_empty(), "{from} copies no icon beside the exe");
            for i in icons {
                assert!(crate::install_folder::ICON == i, "{from} ships {i}, which install_folder doesn't recognise");
            }
        }
        let readme = include_str!("../wiki/Install.md").replace("\r\n", "\n");
        for want in ["`apollo-app.exe` opens the app", "gives you the `apollo-app` command", "replace the whole `apollo-app` folder"] {
            assert!(readme.contains(want), "wiki/Install.md's Windows install text lacks {want}");
        }
    }

    /// Only a pushed version tag runs a release (nothing by hand, like SonicTerm), and
    /// nothing builds or publishes before the tag is on main and ci passed on its commit.
    #[test]
    fn release_runs_only_on_tags_after_ci() {
        let release = include_str!("../.github/workflows/release.yml").replace("\r\n", "\n");
        assert!(release.contains("\non:\n  push:\n    tags: [\"v[0-9]+.[0-9]+.[0-9]+*\"]\npermissions:"), "release.yml must run only on version tags");
        assert!(!release.contains("workflow_dispatch"), "release.yml must not run by hand");
        assert!(release.contains("git merge-base --is-ancestor \"$GITHUB_SHA^{commit}\" refs/remotes/origin/main"), "release.yml must check the tag is on main");
        assert!(release.contains("\n  build:\n    needs: [validate, ci-passed]\n"), "builds must wait for ci");
        assert!(release.contains("\n  publish:\n    needs: [build, ci-passed]\n"), "publishing must wait for ci");
        assert!(!release.contains("needs.ci-passed.result == 'skipped'"), "ci-passed must never be skipped");
        // What it does is tested in scripts/publish.test.ts.
        assert!(release.contains("scripts/publish \"$GITHUB_REF_NAME\" dist ") && !release.contains("gh release"), "one script publishes, a draft first");
    }

    /// macOS builds sign with a Developer ID and notarize once the secrets exist, and
    /// the release says which: ad hoc, Developer ID, or Developer ID and notarized.
    /// Only the macOS package step gets the signing secrets.
    #[test]
    fn release_signs_macos_when_the_secrets_exist_and_says_so() {
        let release = include_str!("../.github/workflows/release.yml").replace("\r\n", "\n");
        for secret in ["APPLE_CERTIFICATE_P12", "APPLE_CERTIFICATE_PASSWORD", "APPLE_API_KEY", "APPLE_API_KEY_ID", "APPLE_API_ISSUER"] {
            let want = format!("          {secret}: ${{{{ runner.os == 'macOS' && secrets.{secret} || '' }}}}\n");
            assert!(release.contains(&want), "release.yml must pass {secret} to scripts/package on macOS only");
        }
        let package = release.find("      - run: scripts/package\n").expect("release.yml runs scripts/package");
        assert!(release[package..].starts_with("      - run: scripts/package\n        env:\n"), "the secrets belong to the package step");
        assert!(release.contains("if [[ $SIGNED == true ]]; then s=$(codesign -dvv \"$a\" 2>&1); [[ $s == *\"Authority=Developer ID Application:\"* ]]; fi"), "a signed build must be checked for its Developer ID");
        assert!(!release.contains("codesign -dvv \"$a\" 2>&1 | grep -q"), "grep -q after codesign's long output fails the step with SIGPIPE under pipefail");
        assert!(release.contains("if [[ $NOTARIZED == true ]]; then xcrun stapler validate \"$a\"; fi"), "a notarized build must carry its ticket");
        let page = include_str!("../scripts/release-notes");
        for notes in ["The Mac app is signed with a Developer ID and notarized", "The Mac app is signed with a Developer ID, but not notarized", "The Mac app is signed ad hoc"] {
            assert!(page.contains(notes), "release notes lack {notes:?}");
        }
        assert!(release.contains("      SIGNED: ${{ secrets.APPLE_CERTIFICATE_P12 != '' }}\n") && release.contains("          scripts/release-notes \"$GITHUB_REF_NAME\" > "), "the page says how the app is signed");
        let package_script = include_str!("../scripts/package").replace("\r\n", "\n");
        assert!(package_script.contains("  scripts/mac-sign \"$app\"\n  scripts/mac-notarize \"$app\"\n  ditto "), "scripts/package must notarize the signed app before zipping it");
    }

    /// The string literals in `src`'s code, skipping comments, char literals and
    /// `#[cfg(test)]` modules anywhere in the file. Nothing else is skipped (a test-only fn,
    /// a `cfg(test)` parameter): a wrong guess can only report too much, never hide code.
    fn string_literals(src: &str) -> Vec<String> {
        let b = src.as_bytes();
        let (mut i, mut out) = (0, Vec::new());
        // Brace depth; a pending `#[cfg(test)]` item; the depth its body closes at;
        // the last byte of code (not whitespace or a comment): items follow `{`, `}`, `;` or `]`.
        let (mut depth, mut pending, mut skip, mut last) = (0usize, false, None::<usize>, b';');
        while i < b.len() {
            match b[i] {
                b'/' if b.get(i + 1) == Some(&b'/') => i = src[i..].find('\n').map_or(b.len(), |n| i + n),
                b'/' if b.get(i + 1) == Some(&b'*') => i = src[i + 2..].find("*/").map_or(b.len(), |n| i + n + 4),
                b'#' if src[i..].starts_with("#[cfg(test)]") && matches!(last, b'{' | b'}' | b';' | b']') && mod_follows(&src[i + "#[cfg(test)]".len()..]) => {
                    pending = skip.is_none();
                    i += "#[cfg(test)]".len();
                    last = b']';
                }
                b';' if pending => {
                    (pending, last) = (false, b';');
                    i += 1;
                }
                b'{' => {
                    if pending {
                        (pending, skip) = (false, Some(depth));
                    }
                    depth += 1;
                    (i, last) = (i + 1, b'{');
                }
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if skip == Some(depth) {
                        skip = None;
                    }
                    (i, last) = (i + 1, b'}');
                }
                b'\'' if b.get(i + 2) == Some(&b'\'') || (b.get(i + 1) == Some(&b'\\') && b.get(i + 3) == Some(&b'\'')) => {
                    i += if b[i + 1] == b'\\' { 4 } else { 3 };
                    last = b'\'';
                }
                b'r' if (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) && matches!(b.get(i + 1), Some(b'"' | b'#')) => {
                    let hashes = b[i + 1..].iter().take_while(|&&c| c == b'#').count();
                    let start = i + 1 + hashes;
                    if b.get(start) != Some(&b'"') {
                        (i, last) = (i + 1, b'r');
                        continue;
                    }
                    let close = format!("\"{}", "#".repeat(hashes));
                    let end = src[start + 1..].find(&close).map_or(b.len(), |n| start + 1 + n);
                    if skip.is_none() && !pending {
                        out.push(src[start + 1..end.min(b.len())].to_owned());
                    }
                    (i, last) = (end + close.len(), b'"');
                }
                b'"' => {
                    let mut j = i + 1;
                    while j < b.len() && b[j] != b'"' {
                        j += if b[j] == b'\\' { 2 } else { 1 };
                    }
                    if skip.is_none() && !pending {
                        out.push(src[i + 1..j.min(b.len())].to_owned());
                    }
                    (i, last) = (j + 1, b'"');
                }
                c => {
                    if !c.is_ascii_whitespace() {
                        last = c;
                    }
                    i += 1;
                }
            }
        }
        out
    }

    /// After `#[cfg(test)]`: does a `mod` follow, past more attributes, comments and `pub(…)`?
    fn mod_follows(mut s: &str) -> bool {
        loop {
            s = s.trim_start();
            if s.starts_with("//") {
                s = s.find('\n').map_or("", |n| &s[n..]);
            } else if s.starts_with("/*") {
                s = s.find("*/").map_or("", |n| &s[n + 2..]);
            } else if s.starts_with("#[") {
                let mut open = 0;
                let end = s.char_indices().find(|&(_, c)| {
                    open += (c == '[') as i32 - (c == ']') as i32;
                    c == ']' && open == 0
                });
                s = end.map_or("", |(k, _)| &s[k + 1..]);
            } else {
                let word = &s[..s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(s.len())];
                match word {
                    "pub" => {
                        s = s[3..].trim_start();
                        if s.starts_with('(') {
                            s = s.find(')').map_or("", |n| &s[n + 1..]);
                        }
                    }
                    _ => return word == "mod",
                }
            }
        }
    }

    #[test]
    fn string_literals_skip_comments_and_tests() {
        let src = "let a = \"x Apollo\"; // \"Apollo in a comment\"\n/* \"no\" */ let c = '\"'; let r = r#\"raw \"q\"\"#; let d = \"e\\\"f\";";
        assert_eq!(string_literals(src), ["x Apollo", "raw \"q\"", "e\\\"f"]);
        let src = "fn a() { \"1\" }\n#[cfg(test)]\nuse x;\n#[cfg(test)]\nmod tests { fn t() { if x { \"no }\" } } }\nfn b() { \"2\" }";
        assert_eq!(string_literals(src), ["1", "2"]);
        // Only a `#[cfg(test)]` module is hidden: not a parameter, field, statement, generic or other item.
        assert_eq!(string_literals("fn f(#[cfg(test)] x: ()) { let _ = \"Apollo\"; }"), ["Apollo"]);
        assert_eq!(string_literals("struct S { #[cfg(test)] x: u8 }\nfn g() { \"Apollo\" }"), ["Apollo"]);
        assert_eq!(string_literals("fn h() {\n    #[cfg(test)]\n    let t = 1;\n    \"Apollo\"\n}"), ["Apollo"]);
        assert_eq!(string_literals("#[cfg(test)] mod tests { \"Apollo\" }"), Vec::<String>::new());
        assert_eq!(string_literals("fn label<\n    #[allow(unused)]\n    #[cfg(test)]\n    const N: usize,\n>() -> &'static str {\n    \"Apollo\"\n}"), ["Apollo"]);
        assert_eq!(string_literals("#[cfg(test)]\n#[allow(dead_code)]\nfn t() { \"Apollo\" }"), ["Apollo"]);
        assert_eq!(string_literals("fn a() {}\n/// Docs.\n#[cfg(test)]\n#[allow(dead_code)]\npub(crate) mod t { \"Apollo\" }\n\"3\""), ["3"]);
    }

    /// The app's name in its Rust strings comes from `NAME` / `name!()`: no "Apollo"
    /// literal outside this file, test modules and test-only files. Not the app's name: the key
    /// context (keys.json binds to it), apollo-core's bundle, and the lock WSL's keeper takes.
    #[test]
    fn no_apollo_literal_outside_brand() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![root.clone()];
        let mut found = Vec::new();
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).unwrap().flatten() {
                let p = e.path();
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                if p.is_dir() {
                    stack.push(p);
                } else if name.ends_with(".rs") && name != "brand.rs" && !name.ends_with("_tests.rs") {
                    let src = std::fs::read_to_string(&p).unwrap();
                    for lit in string_literals(&src).into_iter().filter(|l| l.replace("Apollo Core.app", "").replace("ApolloAppWsl", "").contains("Apollo") && l != "Apollo" && !l.starts_with("Apollo && ")) {
                        found.push(format!("{}: {lit:?}", p.strip_prefix(&root).unwrap().display()));
                    }
                }
            }
        }
        assert!(found.is_empty(), "use crate::brand::NAME:\n{}", found.join("\n"));
    }
}
