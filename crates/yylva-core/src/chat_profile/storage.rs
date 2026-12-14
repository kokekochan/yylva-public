use super::{
    CHANGED, ChatKind, ChatProfile, ChatProfileInput, INVALID, InstructionPreview, REVIEW,
    gateway_url, instructions, local, valid_key, valid_provider,
};
use crate::FileSecretStore;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

const UNAVAILABLE: &str =
    "Private chat settings unavailable. Check ownership and access permissions.";
const NAME: &str = "chat-profile.secrets.json";

pub(super) struct Store(pub(super) PathBuf);

#[derive(Default)]
pub(super) struct State {
    pub(super) profile: Option<ChatProfile>,
    key: Option<String>,
    pending: Option<Pending>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    provider_id: String,
    digest: String,
}

impl Store {
    pub(super) fn local() -> Self {
        Self(crate::config_dir())
    }

    fn secrets(&self) -> FileSecretStore {
        FileSecretStore::new(self.0.join(NAME))
    }

    // Serialize local writers on the directory. Readers see either the entire
    // old file or the entire new file through FileSecretStore's atomic rename.
    fn lock(&self) -> Result<File, String> {
        let dir = self.directory(true).map_err(|_| UNAVAILABLE)?;
        dir.lock().map_err(|_| UNAVAILABLE)?;
        Ok(dir)
    }

    fn directory(&self, create: bool) -> std::io::Result<File> {
        let dir = super::files::directory(&self.0, create)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let meta = dir.metadata()?;
            if meta.uid() != rustix::process::geteuid().as_raw() || meta.mode() & 0o022 != 0 {
                return Err(std::io::ErrorKind::PermissionDenied.into());
            }
        }
        Ok(dir)
    }

    fn open(&self) -> Result<Option<File>, String> {
        let file = match self
            .directory(false)
            .and_then(|dir| super::files::regular(&dir, NAME))
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(UNAVAILABLE.into()),
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let meta = file.metadata().map_err(|_| UNAVAILABLE)?;
            if meta.uid() != rustix::process::geteuid().as_raw() || meta.mode() & 0o7777 != 0o600 {
                return Err(UNAVAILABLE.into());
            }
        }
        Ok(Some(file))
    }

    pub(super) fn read(&self) -> Result<State, String> {
        use std::io::Read;
        const LIMIT: u64 = 64 * 1024;
        let Some(file) = self.open()? else {
            return Ok(State::default());
        };
        let mut contents = String::new();
        file.take(LIMIT + 1)
            .read_to_string(&mut contents)
            .map_err(|_| UNAVAILABLE)?;
        if contents.len() as u64 > LIMIT {
            return Err(UNAVAILABLE.into());
        }
        let mut values = FileSecretStore::decode_values(&contents).map_err(|_| UNAVAILABLE)?;
        let mut state = State::default();
        if let Some(raw) = values.remove("profile") {
            let profile: ChatProfile = serde_json::from_str(&raw).map_err(|_| INVALID)?;
            // The key entry's name includes the exact service, host, API base,
            // model and connection. An edited destination cannot reuse a key.
            let key = values.remove(&profile.binding()).ok_or(INVALID)?;
            validate_saved(&profile, &key)?;
            state.key = profile.has_key.then_some(key);
            state.profile = Some(profile);
        }
        if let Some(raw) = values.remove("preview") {
            state.pending = Some(serde_json::from_str(&raw).map_err(|_| INVALID)?);
        }
        if !values.is_empty() {
            return Err(INVALID.into());
        }
        Ok(state)
    }

    fn write(&self, state: &State) -> Result<(), String> {
        let mut entries = HashMap::new();
        if let Some(profile) = &state.profile {
            entries.insert(
                "profile".into(),
                serde_json::to_string(profile).map_err(|_| INVALID)?,
            );
            entries.insert(profile.binding(), state.key.clone().unwrap_or_default());
        }
        if let Some(pending) = &state.pending {
            entries.insert(
                "preview".into(),
                serde_json::to_string(pending).map_err(|_| INVALID)?,
            );
        }
        self.secrets()
            .write_values(&entries)
            .map_err(|_| UNAVAILABLE.into())
    }

    pub(super) fn clear(&self) -> Result<(), String> {
        if self.open()?.is_some() {
            let dir = self.lock()?;
            if self.open()?.is_some() {
                #[cfg(unix)]
                rustix::fs::unlinkat(&dir, NAME, rustix::fs::AtFlags::empty())
                    .map_err(|_| UNAVAILABLE)?;
                dir.sync_all().map_err(|_| UNAVAILABLE)?;
            }
        }
        Ok(())
    }

    pub(super) fn current_key(&self, profile: &ChatProfile) -> Result<Option<String>, String> {
        let state = self.read()?;
        if state.profile.as_ref() != Some(profile) {
            return Err(CHANGED.into());
        }
        Ok(state.key)
    }

    pub(super) fn preview(&self, input: ChatProfileInput) -> Result<InstructionPreview, String> {
        if !input.api_key.is_empty() || input.digest.as_deref().is_some_and(|s| !s.is_empty()) {
            return Err("Preview needs a destination and project only.".into());
        }
        let _dir = self.lock()?;
        let mut state = self.read()?;
        let selected = input.selection(state.profile.as_ref())?;
        let review = instructions::review(&selected, input.project.as_deref().ok_or(REVIEW)?)?;
        if state
            .key
            .as_ref()
            .is_some_and(|key| review.text.contains(key) || review.project.contains(key))
        {
            return Err(
                "Remove the saved credential from the project before previewing it.".into(),
            );
        }
        // Persist only the pending connection and digest. A new gateway needs
        // its own identity *before* display, so a clear can invalidate review.
        state.pending = Some(Pending {
            provider_id: selected.provider_id,
            digest: review.digest.clone(),
        });
        self.write(&state)?;
        Ok(review)
    }

    pub(super) fn save(&self, input: ChatProfileInput) -> Result<ChatProfile, String> {
        let _dir = self.lock()?;
        let state = self.read()?;
        let mut profile = input.selection(state.profile.as_ref())?;
        let same = state
            .profile
            .as_ref()
            .filter(|old| old.same_route(&profile));
        let key = if !input.api_key.is_empty() {
            if state.key.as_ref() == Some(&input.api_key)
                && state
                    .profile
                    .as_ref()
                    .is_some_and(|old| old.base_url != profile.base_url || old.kind != profile.kind)
            {
                return Err("Use a separate key for a different endpoint.".into());
            }
            if !valid_key(&input.api_key) {
                return Err(
                    "Enter a key without spaces or control characters (up to 4096 bytes).".into(),
                );
            }
            Some(input.api_key)
        } else if same.is_some() {
            state.key
        } else {
            None
        };
        if profile.kind != ChatKind::Managed
            && key.is_none()
            && !local(&gateway_url(&profile.base_url)?)
        {
            return Err(
                "Enter a key for this connection. Keys never follow a changed route.".into(),
            );
        }
        profile.has_key = key.is_some();
        let project = input.project.as_deref().filter(|s| !s.is_empty());
        let approved = input.digest.as_deref().filter(|s| !s.is_empty());
        match (project, approved) {
            (None, None) => {}
            (Some(project), Some(approved)) => {
                if same.and_then(|old| old.digest.as_deref()) != Some(approved) {
                    let pending = state
                        .pending
                        .filter(|p| p.digest == approved)
                        .ok_or(REVIEW)?;
                    if same.is_none() && profile.kind != ChatKind::Managed {
                        if !valid_provider(&pending.provider_id) {
                            return Err(REVIEW.into());
                        }
                        profile.provider_id = pending.provider_id;
                    }
                }
                let review = instructions::review(&profile, project)?;
                if review.digest != approved
                    || key.as_ref().is_some_and(|key| review.text.contains(key))
                {
                    return Err(REVIEW.into());
                }
                profile.project = Some(review.project);
                profile.digest = Some(review.digest);
            }
            _ => return Err(REVIEW.into()),
        }
        validate_saved(&profile, key.as_deref().unwrap_or_default())?;
        self.write(&State {
            profile: Some(profile.clone()),
            key,
            pending: None,
        })?;
        Ok(profile)
    }

    pub(super) fn instructions(
        &self,
        profile: &ChatProfile,
        workspace: &Path,
    ) -> Result<Option<String>, String> {
        let Some(project) = &profile.project else {
            return Ok(None);
        };
        if workspace.as_os_str() != Path::new(project).as_os_str() {
            return Ok(None);
        }
        self.current_key(profile)?;
        let review = instructions::review(profile, project)?;
        if Some(review.digest) != profile.digest {
            return Err(REVIEW.into());
        }
        Ok(Some(review.text))
    }
}

fn validate_saved(profile: &ChatProfile, key: &str) -> Result<(), String> {
    let checked = ChatProfileInput {
        kind: profile.kind,
        model: profile.model.clone(),
        provider_id: profile.provider_id.clone(),
        service_id: profile.service_id.clone(),
        base_url: profile.base_url.clone(),
        project: None,
        digest: None,
        api_key: String::new(),
    }
    .selection(Some(profile))?;
    if checked.display_name != profile.display_name
        || checked.base_url != profile.base_url
        || checked.service_id != profile.service_id
        || profile.project.is_some() != profile.digest.is_some()
        || profile.has_key == key.is_empty()
        || (profile.kind == ChatKind::Managed && profile.has_key)
        || (profile.kind != ChatKind::Managed
            && (!valid_provider(&profile.provider_id)
                || (!profile.has_key && !local(&gateway_url(&profile.base_url)?))))
        || (profile.has_key
            && (!valid_key(key)
                || profile.model.contains(key)
                || profile.base_url.contains(key)
                || profile.project.as_ref().is_some_and(|p| p.contains(key))))
    {
        return Err(INVALID.into());
    }
    Ok(())
}
