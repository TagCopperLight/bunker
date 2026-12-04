const COMMANDS: [(&str, &str, &str); 4] = [
    (
        "backup",
        " [target...]",
        "back up all targets, or only the named ones",
    ),
    (
        "restore",
        " <target> | --all [options]",
        "restore one target or all targets safely",
    ),
    (
        "status",
        " [--json] [--offline]",
        "show configured repositories, targets and latest snapshots",
    ),
    ("version", "", "print bunker's version"),
];

pub fn text() -> String {
    let width = COMMANDS
        .iter()
        .map(|(name, args, _)| name.len() + args.len())
        .max()
        .unwrap_or(0);
    let mut out = String::from("usage: bunker [--config <path>] <command>\n");
    for (name, args, about) in COMMANDS {
        out.push_str(&format!("  {:width$}  {about}\n", format!("{name}{args}")));
    }
    out.push_str("`bunker restore --help` lists restore's options.");
    out
}

pub fn restore() -> String {
    [
        "usage: bunker [--config <path>] restore <target> [--snapshot <id>] [--repo <name>] [--overwrite]",
        "       bunker [--config <path>] restore --all [--repo <name>] [--overwrite]",
        "",
        "  --all            restore every configured target",
        "  --snapshot <id>  restore a specific snapshot ID (single target only)",
        "  --repo <name>    query only this repository instead of primary + fallbacks",
        "  --overwrite      replace existing data without prompting",
    ]
    .join("\n")
}

pub fn of(name: &str) -> String {
    let (_, args, _) = COMMANDS
        .iter()
        .find(|(command, ..)| *command == name)
        .expect("only a known command has wrong arguments");
    format!("bunker {name}{args}")
}

#[cfg(test)]
#[path = "../tests/usage.rs"]
mod tests;
