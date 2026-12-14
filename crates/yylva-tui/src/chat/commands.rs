//! Desktop aliases are plain data. Keep the implementation of terminal
//! commands in Rust and delegate full CLI invocations to the sibling binary.
use std::collections::HashMap;
use std::sync::LazyLock;

const SHARED: &str = include_str!("../../../../apps/desktop/Slash.js");
static ALIASES: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let (_, data) = SHARED
        .split_once("var aliases = ")
        .expect("checked alias declaration");
    serde_json::from_str(data).expect("checked desktop slash table")
});

pub(super) const HELP: &[(&str, &str)] = &[
    ("new", "New local chat"),
    ("setup", "How to set up chat on the desktop"),
    ("sessions", "Resume a chat on this device"),
    ("workspace", "PATH  ·  switch folder and start fresh"),
    ("model", "Pick a model or enter provider/model"),
    ("effort", "Choose a reasoning variant"),
    ("agent", "Pick a session agent"),
    ("skill", "Choose a skill in this project"),
    ("paste-image", "Paste a picture from the clipboard"),
    ("attach", "PATH  ·  attach PNG, JPEG or WebP"),
    ("detach", "NUMBER or all  ·  remove attachments"),
    ("history", "Recall a local prompt"),
    ("background", "PROMPT  ·  queue in a separate local chat"),
    ("watch", "PROMPT  ·  queue a single Watch prompt"),
    ("jobs", "Open recent Background and Watch sessions"),
    ("inbox", "See what needs you"),
    ("runs", "Runs and task graphs  ·  optional RUN_ID"),
    ("chat", "Return to chat"),
    ("review", "RUN_ID  ·  inspect the exact tree"),
    ("changes", "Browse Git changes in this folder"),
    ("plan", "GOAL  ·  read-only planning"),
    ("goal", "GOAL  ·  start a team with one approval"),
    ("boost", "GOAL  ·  start a Boost run with one approval"),
    ("usage", "Provider usage"),
    ("ratchet", "Rozenregen dashboard"),
    ("service", "Show the service on the selected device"),
    ("config", "List configuration sources"),
    ("mcp", "Check MCP servers"),
    ("integrations", "List integrations and connection counts"),
    ("plugins", "See installed plugins and status"),
    ("worktrees", "List worktrees for this project"),
    ("vcs", "Inspect branch and file changes"),
    ("diff", "Current session changes"),
    ("stats", "Session context usage"),
    ("safety", "Inspect permissions"),
    ("allow", "ID  ·  allow one pending permission once"),
    ("deny", "ID  ·  reject a pending permission"),
    ("answer", "Inspect questions or send ID and a JSON answer"),
    ("stop", "Interrupt the current session"),
    ("retry", "Retry the last unconfirmed request with its ID"),
    ("compact", "Compact this session"),
    ("rename", "TITLE  ·  rename this session"),
    ("archive", "Archive this session"),
    ("fork", "Open a copy of the project chat"),
    ("delete", "Delete the current chat after confirmation"),
    ("export", "Save visible messages as private Markdown"),
    ("export-json", "Save a full private OpenCode session export"),
    ("clear", "Clear the visible transcript locally"),
    ("commands", "Browse this workspace’s OpenCode commands"),
    ("command", "NAME TEXT  ·  send an OpenCode command"),
    ("cancel-form", "ID  ·  decline an open question"),
    ("clip", "Paste clipboard text or an image"),
    ("refresh", "Reload the transcript"),
    ("cli", "Run a Yylva CLI command with literal arguments"),
    ("connect", "Reconnect to the matched daemon"),
    ("help", "Search commands"),
    ("quit", "Exit Yylva"),
];

pub(super) fn resolve(name: &str) -> &str {
    ALIASES.get(name).copied().unwrap_or(name)
}

pub(super) fn desktop(name: &str) -> bool {
    ALIASES.contains_key(name)
}

pub(super) fn aliases(name: &str) -> impl Iterator<Item = &'static str> {
    let id = resolve(name);
    ALIASES
        .iter()
        .filter_map(move |(&alias, &action)| (id == action && alias != name).then_some(alias))
}

pub(super) fn completions(filter: &str) -> Vec<&'static str> {
    let mut matches: Vec<_> = HELP
        .iter()
        .map(|&(name, _)| name)
        .chain(ALIASES.iter().filter_map(|(&alias, &id)| {
            HELP.iter()
                .any(|&(name, _)| resolve(name) == id)
                .then_some(alias)
        }))
        .filter(|name| name.starts_with(filter))
        .collect();
    matches.sort_unstable();
    matches.dedup();
    matches
}

pub(super) fn cli_args(line: &str) -> Result<Vec<String>, String> {
    let args = shlex::split(line).ok_or("Unclosed quote in /cli arguments.")?;
    // Never run a shell or select an executable from user-supplied tokens.
    match args.first().map(String::as_str) {
        None => Ok(vec!["--help".into()]),
        Some(
            "help" | "--help" | "--version" | "doctor" | "status" | "run" | "ratchet" | "manager"
            | "projects" | "opencode" | "git" | "review" | "usage" | "attention" | "automation"
            | "diagnostics" | "sessions" | "messages" | "continue" | "devices",
        ) => Ok(args),
        _ => Err(
            "Use /cli help to see Yylva commands. Install and profile commands run outside chat."
                .into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_use_the_same_identifiers_as_the_desktop() {
        assert_eq!(resolve("image"), resolve("attach"));
        assert_eq!(resolve("model"), "models.pick");
        assert_eq!(resolve("goal"), "orchestrator.team");
        assert_eq!(resolve("paste-image"), "clipboard.image");
        assert_eq!(completions("mod"), ["model", "models"]);
        assert!(desktop("shell"));
        assert!(!desktop("user-defined"));
    }

    #[test]
    fn cli_reuses_quoted_arguments_without_command_substitution() {
        assert_eq!(
            cli_args("run plan '$(false)' --workspace '/a b'").unwrap(),
            ["run", "plan", "$(false)", "--workspace", "/a b"]
        );
        for input in [
            "migrate",
            "install",
            "terminal",
            "tui",
            "sh -c test",
            "run '",
        ] {
            assert!(cli_args(input).is_err());
        }
    }
}
