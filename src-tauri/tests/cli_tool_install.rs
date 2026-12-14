// Direct functional test of the install/remove cycle.
#[test]
fn install_and_remove_cli_tool() {
    // Simulate the bundled binary next to the current exe by copying upd there.
    let exe = std::env::current_exe().unwrap();
    let dir = exe.parent().unwrap();
    let bundled = dir.join("upd");
    if !bundled.exists() {
        std::fs::copy("target/release/upd", &bundled).unwrap();
    }
    let home = std::env::var("HOME").unwrap();
    let target = std::path::PathBuf::from(&home).join(".local/bin/upd");
    // Clean slate
    let _ = std::fs::remove_file(&target);

    updainium_lib::cli_tool::set_cli_tool_installed(true).unwrap();
    assert!(target.is_symlink() || target.exists(), "symlink created");
    let link = std::fs::read_link(&target).unwrap();
    println!("symlink -> {}", link.display());
    // The installed command runs.
    let out = std::process::Command::new(&target)
        .arg("--version")
        .output()
        .unwrap();
    println!(
        "upd --version: {}",
        String::from_utf8_lossy(&out.stdout).trim()
    );

    updainium_lib::cli_tool::set_cli_tool_installed(false).unwrap();
    assert!(!target.exists(), "removed");
    println!("install/uninstall cycle OK");
}
