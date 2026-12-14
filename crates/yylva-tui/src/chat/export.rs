//! Explicit exports go into the selected profile's state directory. Use a
//! fresh name, independent of any untrusted session ID or title.
use super::draw::message_text;
use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
};
use uuid::Uuid;
use yylva_client::ratchet::terminal_text;
use yylva_core::SessionMessage;

pub(super) fn markdown(messages: &[SessionMessage]) -> Result<String, String> {
    if messages.is_empty() {
        return Err("No visible messages to export.".into());
    }
    let mut text = String::from("# yylva_ chat\n");
    for message in messages {
        text.push_str("\n## ");
        text.push_str(&terminal_text(&message.role));
        text.push_str("\n\n");
        text.push_str(&message_text(message));
        text.push('\n');
    }
    Ok(text)
}

pub(super) fn save(base: &Path, extension: &str, data: &[u8]) -> Result<String, String> {
    if !base.is_absolute() || !matches!(extension, "md" | "json") {
        return Err("A profile state directory is required for export.".into());
    }
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(base)
        .map_err(|_| "Cannot create profile state directory.")?;
    let path = base.join(format!("chat-{}.{extension}", Uuid::new_v4().simple()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .map_err(|_| "Cannot create a private export file.")?;
    if file.write_all(data).and_then(|_| file.sync_all()).is_err() {
        let _ = fs::remove_file(path);
        return Err("Could not finish export.".into());
    }
    Ok(format!(
        "Saved {}",
        terminal_text(&path.display().to_string())
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn markdown_uses_attachment_names_and_private_unique_files() {
        assert!(markdown(&[]).is_err());
        let message=serde_json::from_value(json!({"id":"m","session_id":"s","role":"user","text":"Question",
            "parts":{"content":[{"type":"file","name":"clipboard.png","uri":"data:image/png;base64,private"}]}})).unwrap();
        let text = markdown(&[message]).unwrap();
        assert!(text.contains("Question\n[clipboard.png]"));
        assert!(!text.contains("private"));
        let dir = tempfile::tempdir().unwrap();
        for ext in ["md", "md", "json"] {
            save(dir.path(), ext, text.as_bytes()).unwrap();
        }
        let files: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(files.len(), 3);
        for file in files {
            let file = file.unwrap();
            assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(fs::read_to_string(file.path()).unwrap(), text);
        }
        assert!(save(Path::new("."), "md", b"").is_err());
        assert!(save(dir.path(), "../bad", b"").is_err());
    }
}
