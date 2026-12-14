//! Read-only views. Show the fields the desktop lists, never serialize an
//! entire plugin, connection, server or configuration object to the screen.
use serde_json::Value;
use yylva_client::{Client, ratchet::terminal_text};
use yylva_core::OpenCodeOperation as Op;

#[derive(Clone, Copy)]
pub(super) enum View {
    Service,
    Config,
    Mcp,
    Plugins,
    Integrations,
    Vcs,
    Worktrees,
}

fn data(reply: Value) -> Result<Value, String> {
    let value = reply.get("data").unwrap_or(&reply);
    if reply["ok"] == false || !reply["error"].is_null() || value == false || value["ok"] == false {
        return Err("OpenCode could not complete this read.".into());
    }
    Ok(value.clone())
}

fn label(value: &Value) -> String {
    value
        .as_str()
        .map(terminal_text)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "—".into())
}

impl View {
    pub fn load(self, client: &Client, directory: String, device: &str) -> Result<String, String> {
        let read = |op| data(client.opencode_read(device, op)?);
        let (name, rows) = match self {
            Self::Service => {
                let service = data(client.server_info(device)?)?;
                if !service.is_object() {
                    return Err("Expected service information.".into());
                }
                return Ok(format!(
                    "Service  ·  {}\nVersion {}  ·  PID {}",
                    terminal_text(device),
                    label(&service["version"]),
                    service["pid"]
                        .as_u64()
                        .map_or_else(|| "—".into(), |n| n.to_string())
                ));
            }
            Self::Config => (
                "Config sources".into(),
                read(Op::ConfigSources { directory })?,
            ),
            Self::Mcp => ("MCP servers".into(), read(Op::McpList { directory })?),
            Self::Plugins => ("Plugins".into(), read(Op::Plugins { directory })?),
            Self::Integrations => ("Integrations".into(), read(Op::Integrations { directory })?),
            Self::Vcs => {
                let vcs = read(Op::Vcs {
                    directory: directory.clone(),
                })?;
                (
                    format!("Branch  ·  {}", label(&vcs["branch"]["current"])),
                    read(Op::VcsStatus { directory })?,
                )
            }
            Self::Worktrees => {
                let location = read(Op::Location { directory })?;
                let project_id = location["project"]["id"]
                    .as_str()
                    .ok_or("No project in this workspace.")?
                    .to_owned();
                ("Worktrees".into(), read(Op::Worktrees { project_id })?)
            }
        };
        self.list(&name, &rows)
    }

    fn list(self, name: &str, rows: &Value) -> Result<String, String> {
        let rows = rows.as_array().ok_or("Expected a list from OpenCode.")?;
        let mut lines = vec![format!("{name}  ·  {}", rows.len())];
        for row in rows {
            let line = match self {
                Self::Config => format!("{}  {}", label(&row["type"]), label(&row["path"])),
                Self::Mcp => format!(
                    "{}  ·  {}",
                    label(&row["name"]),
                    label(&row["status"]["status"])
                ),
                Self::Plugins => format!(
                    "{}  ·  {}  ·  {}",
                    label(&row["id"]),
                    label(&row["state"]["status"]),
                    label(&row["source"]["type"])
                ),
                Self::Integrations => format!(
                    "{}  ·  {} connections",
                    label(&row["name"]),
                    row["connections"].as_array().map_or(0, Vec::len)
                ),
                Self::Worktrees => label(&row["directory"]),
                Self::Vcs => format!(
                    "{}  {}    +{} −{}",
                    label(&row["status"]),
                    label(&row["file"]),
                    row["additions"].as_u64().unwrap_or(0),
                    row["deletions"].as_u64().unwrap_or(0)
                ),
                Self::Service => return Err("Expected service information.".into()),
            };
            lines.push(line);
        }
        Ok(lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn summaries_never_include_raw_settings_or_credentials() {
        let rows = data(json!({"data":[{
            "name":"Repository","connections":[{"token":"private"}],
            "status":{"status":"ok","error":"private"},
            "source":{"type":"file","url":"private"},
            "path":"config.json","type":"project","content":"private",
            "directory":"/checkout","file":"a.rs","additions":3,"deletions":2
        }]}))
        .unwrap();
        for kind in [
            View::Config,
            View::Mcp,
            View::Integrations,
            View::Plugins,
            View::Worktrees,
            View::Vcs,
        ] {
            let result = kind.list("Summary", &rows).unwrap();
            assert!(!result.contains("private"));
            assert!(kind.list("test", &json!({})).is_err());
        }
        assert!(
            View::Vcs
                .list("Main", &rows)
                .unwrap()
                .contains("a.rs    +3 −2")
        );
        assert!(
            View::Integrations
                .list("Integrations", &rows)
                .unwrap()
                .contains("Repository")
        );
        assert!(data(json!({"data":{"ok":false}})).is_err());
        assert!(data(json!({"error":"bad response"})).is_err());
    }
}
