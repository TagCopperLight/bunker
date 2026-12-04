use super::*;

#[test]
fn usage_lists_all_commands() {
    let help = text();
    for (name, ..) in COMMANDS {
        assert!(help.contains(name), "missing {name} in {help}");
    }
    let restore_help = restore();
    assert!(restore_help.contains("--overwrite"));
    assert!(restore_help.contains("--snapshot"));
    assert!(restore_help.contains("--repo"));
    assert!(restore_help.contains("--all"));
}
