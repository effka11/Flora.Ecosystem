//! Thin-binary smoke: `--check` validates policy without opening a listener.

use std::process::Command;

#[test]
fn check_mode_reports_social_policy() {
    let output = Command::new(env!("CARGO_BIN_EXE_social-web-server"))
        .arg("--check")
        .output()
        .expect("run social-web-server --check");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("utf8");
    assert!(stdout.starts_with("social ok:"), "{stdout}");
    assert!(stdout.contains("form_token_ttl=1800s"), "{stdout}");
    assert!(stdout.contains("epoch_limit=60/min"), "{stdout}");
}
