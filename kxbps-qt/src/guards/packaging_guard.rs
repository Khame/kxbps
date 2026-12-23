const INSTALL: &str = include_str!("../../../packaging/install.sh");
const POLICY: &str = include_str!("../../../packaging/io.github.khame.kxbps.policy");

fn policy_helpers() -> Vec<&'static str> {
    POLICY
        .lines()
        .filter_map(|line| {
            line.split_once("<annotate key=\"org.freedesktop.policykit.exec.path\">/usr/libexec/")
                .and_then(|(_, rest)| rest.split_once("</annotate>"))
                .map(|(name, _)| name)
        })
        .collect()
}

fn installed_helpers() -> Vec<&'static str> {
    INSTALL
        .lines()
        .filter_map(|line| {
            line.split_once("\"$DESTDIR$LIBEXECDIR/")
                .and_then(|(_, rest)| rest.split_once('"'))
                .map(|(name, _)| name)
        })
        .collect()
}

#[test]
fn every_policy_helper_is_installed() {
    let policy = policy_helpers();
    assert!(policy.contains(&"kxbps-transaction-apply"));
    let installed = installed_helpers();
    for helper in policy {
        assert!(
            installed.contains(&helper),
            "install.sh does not install {helper}"
        );
    }
}

#[test]
fn the_installer_requires_the_transaction_helper() {
    assert!(
        INSTALL.contains("require_file \"$transaction_helper_bin\""),
        "install.sh does not require the transaction helper binary"
    );
}

#[test]
fn release_verification_contract() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let script = root.join("packaging/void/test_verify_release.py");
    let output = std::process::Command::new("python3")
        .arg(script)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn the_testing_template_requires_the_transaction_helper() {
    use std::fs;
    use std::process::Command;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let script = root.join("packaging/void/verify-release.py");
    let dir = std::env::temp_dir().join(format!("kxbps-verify-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let template = dir.join("template");
    let body = format!(
        "version={version}\nrevision=9\ndistfiles=\"kxbps-testing-${{version}}.tar.gz\"\nchecksum={checksum}\ndo_install() {{\n\tvinstall target/${{RUST_TARGET}}/release/kxbps-mirror-apply 755 usr/libexec\n\tvinstall target/${{RUST_TARGET}}/release/kxbps-repo-apply 755 usr/libexec\n\tvinstall target/${{RUST_TARGET}}/release/kxbps-transaction-apply 755 usr/libexec\n}}\n",
        version = env!("CARGO_PKG_VERSION"),
        checksum = "0".repeat(64),
    );
    fs::write(&template, &body).unwrap();

    let run = || {
        Command::new("python3")
            .arg(&script)
            .arg("--testing-template")
            .arg(&template)
            .output()
            .unwrap()
    };
    let complete = run();
    assert!(
        complete.status.success(),
        "{}",
        String::from_utf8_lossy(&complete.stderr)
    );

    let missing = body.replace(
        "\tvinstall target/${RUST_TARGET}/release/kxbps-transaction-apply 755 usr/libexec\n",
        "",
    );
    fs::write(&template, missing).unwrap();
    let incomplete = run();
    assert!(!incomplete.status.success());
    assert!(
        String::from_utf8_lossy(&incomplete.stderr).contains("kxbps-transaction-apply"),
        "{}",
        String::from_utf8_lossy(&incomplete.stderr)
    );

    fs::remove_dir_all(&dir).unwrap();
}
