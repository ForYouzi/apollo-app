use std::process::Command;

#[test]
fn skill_prints_the_window_manual() {
    let output = Command::new(env!("CARGO_BIN_EXE_apollo-app")).arg("--skill").output().unwrap();
    assert!(output.status.success());
    let skill = String::from_utf8(output.stdout).unwrap();
    assert_eq!(skill, include_str!("../src/SKILL.md"));
    assert!(skill.lines().count() < 500, "skill must stay under 500 lines");
    assert!(skill.starts_with("# apollo-app:"));
    assert!(skill.contains("apc --skill"));
}

/// The app started to write a report to a pane's console (src/resume/windows.rs) looks for
/// the process it is for. Only it ends with 4: an unknown argument ends with 2.
#[cfg(windows)]
#[test]
fn a_report_for_a_process_that_is_gone_is_refused() {
    use std::io::Write;
    let mut app = Command::new(env!("CARGO_BIN_EXE_apollo-app")).args(["__report", "4294967292", "1", "4"]).stdin(std::process::Stdio::piped()).spawn().unwrap();
    app.stdin.take().unwrap().write_all(b"x").unwrap();
    assert_eq!(app.wait().unwrap().code(), Some(4));
}
