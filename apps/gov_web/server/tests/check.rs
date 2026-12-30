//! Thin-binary smoke: `--check` validates policy without opening a listener.

use std::process::Command;

#[test]
fn check_mode_reports_gov_policy() {
    let output = Command::new(env!("CARGO_BIN_EXE_gov-web-server"))
        .arg("--check")
        .output()
        .expect("run gov-web-server --check");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("utf8");
    assert!(stdout.starts_with("gov ok:"), "{stdout}");
    assert!(stdout.contains("form_token_ttl=3600s"), "{stdout}");
    assert!(stdout.contains("epoch_limit=60/min"), "{stdout}");
}
