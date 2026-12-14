use super::{ChatProfile, InstructionPreview, hash};
use std::path::Path;

const LIMIT: u64 = 32 * 1024;
const PROJECT: &str =
    "Choose a local project outside hidden or sensitive directories, not your home.";
const FILE: &str = "Choose a project with a regular, readable AGENTS.md up to 32 KiB.";

fn sensitive(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.is_empty()
        || name.starts_with('.')
        || matches!(
            name.as_str(),
            "secrets"
                | "secret"
                | "secrets.json"
                | "secret.json"
                | "credentials"
                | "credentials.json"
                | "auth.json"
                | "ssh"
                | "gnupg"
                | "keyrings"
                | "id_rsa"
                | "id_ed25519"
        )
        || name.ends_with(".pem")
        || name.ends_with(".key")
}

fn safe_text(c: char) -> bool {
    !c.is_control()
        && !matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

pub(super) fn review(profile: &ChatProfile, directory: &str) -> Result<InstructionPreview, String> {
    let project = directory.trim_end_matches('/');
    if directory.len() > 4096
        || !project.starts_with('/')
        || !project.chars().all(safe_text)
        || project.split('/').skip(1).any(sensitive)
        || crate::is_home_workspace(Path::new(project))
    {
        return Err(PROJECT.into());
    }
    let (identity, text) = read(project)?;
    if text.trim().is_empty()
        || text
            .chars()
            .any(|c| !safe_text(c) && !matches!(c, '\r' | '\n' | '\t'))
    {
        return Err("AGENTS.md must contain readable UTF-8 text.".into());
    }
    Ok(InstructionPreview {
        digest: hash(&(profile.binding(), project, identity, &text)),
        project: project.to_owned(),
        text,
    })
}

#[cfg(unix)]
fn read(project: &str) -> Result<((u64, u64), String), String> {
    use std::{io::Read, os::unix::fs::MetadataExt};

    // As in the native tool sandbox, pin every directory and never follow
    // replacements. The only possible leaf is the project's own AGENTS.md.
    let open_project = || -> std::io::Result<_> {
        let dir = super::files::directory(Path::new(project), false)?;
        let file = super::files::regular(&dir, "AGENTS.md")?;
        let root = dir.metadata()?;
        let meta = file.metadata()?;
        if meta.len() > LIMIT {
            return Err(std::io::Error::other(FILE));
        }
        let generation = (
            meta.dev(),
            meta.ino(),
            meta.len(),
            meta.mtime(),
            meta.mtime_nsec(),
            meta.ctime(),
            meta.ctime_nsec(),
        );
        Ok((file, (root.dev(), root.ino()), generation))
    };

    let (file, root, before) = open_project().map_err(|_| FILE)?;
    let mut text = String::new();
    file.take(LIMIT + 1)
        .read_to_string(&mut text)
        .map_err(|_| FILE)?;
    let (_, current_root, after) = open_project().map_err(|_| FILE)?;
    if root != current_root || before != after || text.len() as u64 != before.2 {
        return Err("AGENTS.md changed while reading. Preview again.".into());
    }
    Ok((root, text))
}

#[cfg(not(unix))]
fn read(_: &str) -> Result<((u64, u64), String), String> {
    Err("Safe AGENTS.md preview is unavailable on this platform.".into())
}
