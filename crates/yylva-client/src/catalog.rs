//! Picker data from the daemon's read-only catalog routes.

use crate::{Client, encode_component, ratchet::terminal_text};
use serde_json::Value;
use yylva_core::ModelRef;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Catalog {
    Models,
    Agents,
    Commands,
    Skills,
}

#[derive(Clone, Debug)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub model: Option<ModelRef>,
    /// None means the backend did not advertise input modalities.
    pub images: Option<bool>,
    pub variants: Vec<String>,
}

impl Client {
    pub fn choices(
        &self,
        kind: Catalog,
        directory: &str,
        device: &str,
    ) -> Result<Vec<Choice>, String> {
        let resource = match kind {
            Catalog::Models => "models",
            Catalog::Agents => "agents",
            Catalog::Commands => "commands",
            Catalog::Skills => "skills",
        };
        let mut path = format!("/v1/catalog/{resource}");
        let mut query = Vec::new();
        // Models are device-wide. The other catalogs depend on the workspace.
        if kind != Catalog::Models && !directory.is_empty() {
            query.push(format!("directory={}", encode_component(directory)));
        }
        if !device.is_empty() && device != "local" {
            query.push(format!("device={}", encode_component(device)));
        }
        if !query.is_empty() {
            path.push('?');
            path.push_str(&query.join("&"));
        }
        parse(kind, &self.get(&path)?)
    }
}

fn parse(kind: Catalog, response: &Value) -> Result<Vec<Choice>, String> {
    if response["ok"] == false || !response["error"].is_null() {
        return Err("catalog request failed".into());
    }
    let entries = response
        .get("data")
        .unwrap_or(response)
        .as_array()
        .ok_or("expected a catalog list")?;
    Ok(entries.iter().filter_map(|row| choice(kind, row)).collect())
}

// Preserve exact wire IDs. Skip unsafe identifiers instead of transforming them
// into the names of different resources.
fn identifier(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|id| !id.trim().is_empty() && id.len() <= 512 && terminal_text(id) == *id)
}

fn choice(kind: Catalog, row: &Value) -> Option<Choice> {
    let name = row["name"].as_str().filter(|name| !name.trim().is_empty());
    let id = match kind {
        Catalog::Commands => identifier(&row["name"])?,
        Catalog::Models => identifier(&row["id"]).or_else(|| identifier(&row["modelID"]))?,
        Catalog::Agents | Catalog::Skills => identifier(&row["id"])?,
    };
    let mut entry = Choice {
        id: id.into(),
        label: if kind == Catalog::Commands {
            format!("/{id}")
        } else {
            terminal_text(name.unwrap_or(id))
        },
        detail: terminal_text(row["description"].as_str().unwrap_or_default()),
        model: None,
        images: None,
        variants: Vec::new(),
    };
    if kind == Catalog::Models {
        let provider = identifier(&row["providerID"])?;
        entry.id = format!("{provider}/{id}");
        entry.detail = entry.id.clone();
        entry.model = Some(ModelRef {
            provider_id: provider.into(),
            id: id.into(),
            variant: None,
        });
        entry.images = row["capabilities"]["input"]
            .as_array()
            .map(|inputs| inputs.iter().any(|v| v == "image"));
        if let Some(variants) = row["variants"].as_array() {
            for id in variants.iter().filter_map(|item| identifier(&item["id"])) {
                if !entry.variants.iter().any(|item| item == id) {
                    entry.variants.push(id.into());
                }
            }
        }
    }
    Some(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        time::Duration,
    };
    use yylva_core::RuntimeInfo;

    #[test]
    fn catalogs_follow_device_and_workspace_scope() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let info = RuntimeInfo::new(listener.local_addr().unwrap().port());
        let auth = format!("authorization: Bearer {}", info.token);
        let client = Client::from_runtime(info, Duration::from_secs(3)).unwrap();
        let server = std::thread::spawn(move || {
            for (route, response) in [
                (
                    "models?device=Lab%26East",
                    json!({"data":[{
                        "providerID":"Lab", "id":"Chat/V2", "name":"Chat",
                        "capabilities":{"input":["text","image"]},
                        "variants":[{"id":"High"},{"id":"Low"},{"id":"High"}]
                    }]}),
                ),
                ("agents?directory=%2Fa%20b", json!({"data":[{"id":"plan"}]})),
                (
                    "commands?directory=%2Fa%20b&device=Lab%26East",
                    json!([{"name":"Check","description":"Run checks"}]),
                ),
                (
                    "skills",
                    json!({"data":[{"id":"s1","name":"Review","description":"Look\nhere"}]}),
                ),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(&socket).lines().map(Result::unwrap);
                assert_eq!(
                    lines.next().unwrap(),
                    format!("GET /v1/catalog/{route} HTTP/1.1")
                );
                assert!(
                    lines
                        .take_while(|line| !line.is_empty())
                        .any(|line| line.eq_ignore_ascii_case(&auth))
                );
                let body = response.to_string();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let models = client.choices(Catalog::Models, "/a b", "Lab&East").unwrap();
        assert_eq!(models[0].id, "Lab/Chat/V2");
        assert_eq!(models[0].label, "Chat");
        assert_eq!(models[0].images, Some(true));
        assert_eq!(models[0].variants, ["High", "Low"]);
        assert_eq!(
            models[0].model,
            Some(ModelRef {
                provider_id: "Lab".into(),
                id: "Chat/V2".into(),
                variant: None
            })
        );
        let agents = client.choices(Catalog::Agents, "/a b", "local").unwrap();
        assert_eq!(agents[0].label, "plan");
        let commands = client
            .choices(Catalog::Commands, "/a b", "Lab&East")
            .unwrap();
        assert_eq!(commands[0].id, "Check");
        assert_eq!(commands[0].label, "/Check");
        let skills = client.choices(Catalog::Skills, "", "").unwrap();
        assert_eq!(skills[0].id, "s1");
        assert_eq!(skills[0].label, "Review");
        assert_eq!(skills[0].detail, "Look here");
        server.join().unwrap();
    }

    #[test]
    fn missing_metadata_never_fabricates_a_capability_or_id() {
        let models = parse(
            Catalog::Models,
            &json!([
                {"providerID":"local","id":"native"},
                {"providerID":"local","modelID":"text","capabilities":{"input":["text"]}},
                {"id":"missing-provider"}, {"providerID":"missing-model"}, null
            ]),
        )
        .unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].images, None);
        assert_eq!(models[1].images, Some(false));
        assert!(
            parse(Catalog::Skills, &json!([{"name":"No ID"},{"id":"a\rb"}]))
                .unwrap()
                .is_empty()
        );
        assert!(parse(Catalog::Agents, &json!({"ok":false,"data":[]})).is_err());
        assert!(parse(Catalog::Commands, &json!({"data":{}})).is_err());
    }
}
