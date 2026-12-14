use super::config::{Native, Remote};
use super::{Outcome, Profile, profile::Backend};
use serde_json::{Value, json};
use uuid::Uuid;
use yylva_core::{
    ContinueSessionResponse, CreateSessionResponse, DeviceListResponse, SessionListResponse,
    SessionMessagesResponse, valid_resource_id,
};

pub(super) fn native(p: &Profile, provider: &Native) -> Outcome<()> {
    let daemon = p.start(Backend::Native, |cmd| {
        cmd.env("YYLVA_NATIVE_BASE_URL", &provider.url)
            .env("YYLVA_NATIVE_MODEL", &provider.model)
            .env("YYLVA_NATIVE_PROVIDER", &provider.provider)
            .env("YYLVA_NATIVE_ALLOW_SHELL", "0");
        if let Some(key) = &provider.api_key {
            cmd.env("YYLVA_NATIVE_API_KEY", key);
        }
    })?;
    let client = &daemon.client;
    let created: CreateSessionResponse = client
        .post(
            "/v1/sessions",
            &json!({
                "workspace": p.workspace,
                "title": "yylva-dev inference",
                "agent": "plan",
                "request_id": Uuid::new_v4(),
            }),
        )
        .map_err(|_| "create read-only Plan")?;
    let id = created.session_id;
    if !valid_resource_id(&id) || created.status != "created" {
        return Err("invalid Plan response");
    }
    let path = format!("/v1/sessions/{id}");
    let marker = format!("yylva-{}", Uuid::new_v4().simple());
    let request_id = Uuid::new_v4().to_string();
    p.timer.check()?;
    let queued: ContinueSessionResponse = client.post(&format!("{path}/continue"), &json!({
        "session_id": id,
        "text": format!("Do not use tools. Reply with exactly this string and nothing else: {marker}"),
        "request_id": request_id,
    })).map_err(|_| "queue synthetic prompt")?;
    if queued.session_id != id || queued.message_id != request_id || queued.status != "queued" {
        return Err("unexpected prompt receipt");
    }
    loop {
        p.timer.poll()?;
        let status: Value = client.get(&path).map_err(|_| "read native session")?;
        match status["data"]["status"].as_str() {
            Some("running") => continue,
            Some("done")
                if status["data"]["id"] == id
                    && status["data"]["outcome"]["status"] == "success" =>
            {
                break;
            }
            _ => return Err("native inference failed"),
        }
    }
    let reply: SessionMessagesResponse = client
        .get(&format!("{path}/messages?order=desc&limit=1"))
        .map_err(|_| "read assistant reply")?;
    if !reply
        .messages
        .first()
        .is_some_and(|m| m.role == "assistant" && m.session_id == id && m.text == marker)
    {
        return Err("assistant nonce mismatch");
    }
    if std::fs::read_dir(&p.workspace)
        .map_err(|_| "inspect Plan workspace")?
        .next()
        .is_some()
    {
        return Err("Plan workspace changed");
    }
    Ok(())
}

pub(super) fn remote(p: &Profile, remote: &Remote) -> Outcome<()> {
    // The local OpenCode descriptor is absent. Only the explicit test device
    // may be routed, and the adapter denies remote session writes.
    let daemon = p.start(Backend::Remote, |_| {})?;
    let client = &daemon.client;
    let mut device = json!({"id":"verify-east", "url":remote.url, "kind":remote.kind});
    let key = if remote.kind == "opencode" {
        "password"
    } else {
        "token"
    };
    device[key] = Value::String(remote.credential.clone());
    let paired: Value = client
        .post("/v1/devices", &device)
        .map_err(|_| "pair test device")?;
    if paired["ok"] != true {
        return Err("pairing was not acknowledged");
    }
    let probe = || {
        p.timer.check()?;
        let info: Value = client
            .get("/v1/info?device=verify-east")
            .map_err(|_| "read remote info")?;
        if !info["version"]
            .as_str()
            .is_some_and(|v| !v.trim().is_empty())
            || !info["error"].is_null()
            || info["ok"] == false
            || info["success"] == false
        {
            return Err("invalid remote info");
        }
        p.timer.check()?;
        let list: SessionListResponse = client
            .get("/v1/sessions?device=verify-east&limit=1")
            .map_err(|_| "list remote test session")?;
        match list.sessions.as_slice() {
            [s] if s.id == remote.session_id && s.device_id == "verify-east" => Ok(()),
            _ => Err("expected synthetic session missing"),
        }
    };
    let result = probe();
    let failed = "remove test pairing";
    let removed: Value = client
        .delete_json("/v1/devices/verify-east", &json!({}))
        .map_err(|_| failed)?;
    let list: DeviceListResponse = client.get("/v1/devices").map_err(|_| failed)?;
    if removed["ok"] != true
        || !matches!(list.devices.as_slice(), [d] if d.local && d.id == "local")
    {
        return Err(failed);
    }
    result
}
