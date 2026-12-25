use std::process::Command;

#[test]
fn skill_prints_the_window_manual() {
    let output = Command::new(env!("CARGO_BIN_EXE_herdr-app")).arg("--skill").output().unwrap();
    assert!(output.status.success());
    let skill = String::from_utf8(output.stdout).unwrap();
    assert_eq!(skill, include_str!("../src/SKILL.md"));
    assert!(skill.lines().count() < 500, "skill must stay under 500 lines");
    assert!(skill.starts_with("# herdr-app:"));
    assert!(skill.contains("hc --skill"));
}

/// The app started to write a report to a pane's console (src/resume/windows.rs): it ends
/// there, without a window.
#[cfg(windows)]
#[test]
fn a_report_without_its_terminal_is_refused() {
    let status = Command::new(env!("CARGO_BIN_EXE_herdr-app")).arg("__report").stdin(std::process::Stdio::null()).status().unwrap();
    assert_eq!(status.code(), Some(2));
}
