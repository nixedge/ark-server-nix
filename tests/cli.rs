use std::process::Command;

#[test]
fn cli_rejects_unknown_commands_and_internal_upgrade_dispatch() {
    for args in [
        vec!["unknown-command"],
        vec!["upgrade-service"],
        vec!["supervise", "../../bad"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkctl"))
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(!output.stderr.is_empty());
    }
}
