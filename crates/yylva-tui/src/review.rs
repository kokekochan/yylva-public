//! The daemon owns review history, patches and workspace mutations.
use crate::git::GitView;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui_textarea::TextArea;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::HashSet;
use yylva_client::{Client, encode_component, ratchet::terminal_text};
use yylva_core::{Diff, Review, ReviewComment, ReviewStatus as Status};

mod draw;
#[cfg(test)]
mod tests;

#[derive(serde::Deserialize)]
struct History {
    reviews: Vec<Review>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decision {
    Approve,
    RequestChanges,
    Apply,
    Undo,
    Decline,
}

impl Decision {
    fn request(self, review: &Review) -> Result<(String, Value), String> {
        use Decision::*;
        use Status::*;
        let (suffix, body) = match (self, review.status) {
            (Approve, Open | ChangesRequested) => ("status", json!({"status":Approved})),
            (RequestChanges, Open | Approved) => ("status", json!({"status":ChangesRequested})),
            (Apply, Approved) => ("apply", json!({"tree_hash":review.tree_hash})),
            (Undo, Applied) => ("undo", json!({})),
            (Decline, Open | Approved | ChangesRequested) => ("decline", json!({})),
            _ => return Err(format!("{self:?} unavailable for {:?}", review.status)),
        };
        Ok((format!("{}/{suffix}", path(review)), body))
    }
}

fn path(review: &Review) -> String {
    format!("/v1/reviews/{}", encode_component(&review.id))
}

#[derive(serde::Deserialize)]
struct Receipt {
    review: Review,
    tree_hash: Option<String>,
}

fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && !matches!(id, "." | "..") && terminal_text(id) == id
}

fn valid_review(review: &Review, run_id: &str) -> bool {
    review.run_id == run_id
        && valid_id(&review.id)
        && !review.tree_hash.trim().is_empty()
        && review.tree_hash == terminal_text(&review.tree_hash)
        && review.comments.iter().all(|c| c.review_id == review.id)
}

fn editable(status: Status) -> bool {
    matches!(
        status,
        Status::Open | Status::Approved | Status::ChangesRequested
    )
}

#[derive(Default)]
enum Overlay {
    #[default]
    None,
    Confirm(Decision),
    Comments(u16),
    Editor(Box<TextArea<'static>>),
}

struct Retry {
    url: String,
    body: Value,
    id: String,
}

#[derive(Default)]
pub(crate) struct Browser {
    run_id: String,
    reviews: Vec<Review>,
    index: usize,
    diff: Option<GitView>,
    overlay: Overlay,
    retry: Option<Retry>,
    error: String,
}

impl Browser {
    pub(crate) fn open(&mut self, client: &Client, run_id: &str) {
        *self = Self {
            run_id: run_id.to_owned(),
            ..Self::default()
        };
        if let Err(error) = self.reload(client) {
            self.error = error;
        }
    }

    fn endpoint(&self) -> Result<String, String> {
        if !valid_id(&self.run_id) {
            return Err("Invalid run ID".into());
        }
        Ok(format!(
            "/v1/runs/{}/reviews",
            encode_component(&self.run_id)
        ))
    }

    fn reload(&mut self, client: &Client) -> Result<(), String> {
        let history: History = client.get(&self.endpoint()?)?;
        let mut ids = HashSet::new();
        if history
            .reviews
            .iter()
            .any(|r| !valid_review(r, &self.run_id) || !ids.insert(&r.id))
        {
            return Err("Unexpected review or run in history".into());
        }
        let current = self.reviews.get(self.index);
        self.index = history
            .reviews
            .iter()
            .position(|r| current.is_some_and(|old| old.id == r.id))
            .unwrap_or(0);
        self.reviews = history.reviews;
        self.diff = None;
        self.overlay = Overlay::None;
        Ok(())
    }

    // Retrying the same unresolved operation must not generate another write.
    // Keep the ID until its typed result has been checked against the request.
    fn post<T: DeserializeOwned>(
        &mut self,
        client: &Client,
        url: String,
        mut body: Value,
    ) -> Result<T, String> {
        let retry = self
            .retry
            .take()
            .filter(|last| last.url == url && last.body == body)
            .unwrap_or_else(|| Retry {
                url,
                body: body.clone(),
                id: uuid::Uuid::new_v4().to_string(),
            });
        let request = self.retry.insert(retry);
        body["request_id"] = json!(request.id);
        client.post(&request.url, &body)
    }

    fn create(&mut self, client: &Client) -> Result<(), String> {
        let review: Review = self.post(client, self.endpoint()?, json!({}))?;
        if !valid_review(&review, &self.run_id) {
            return Err("Unexpected review run".into());
        }
        self.retry = None;
        self.reviews.retain(|r| r.id != review.id);
        self.reviews.insert(0, review);
        self.index = 0;
        self.inspect(client)
    }

    fn inspect(&mut self, client: &Client) -> Result<(), String> {
        let review = self
            .reviews
            .get(self.index)
            .ok_or("Press n to create a review")?;
        let diff: Diff = client.get(&format!("{}/diff", path(review)))?;
        let mut paths = HashSet::new();
        if diff.tree_hash != review.tree_hash
            || diff.files.is_empty()
            || diff.files.iter().any(|file| {
                file.path.is_empty()
                    || !paths.insert(&file.path)
                    || (file.rows.is_empty() && file.patch.is_empty() && !file.is_binary)
            })
        {
            return Err("Missing or mismatched diff. Refresh history.".into());
        }
        self.diff = Some(GitView::for_review(diff));
        Ok(())
    }

    // Both decisions and comments refer to the displayed artifact. Check the
    // potentially large diff first, then read the current review before POST.
    fn current(&self, client: &Client) -> Result<Option<Review>, String> {
        let review = &self.reviews[self.index];
        let inspected = self.diff.as_ref().ok_or("Inspect the review first")?.diff();
        if client.get::<Diff>(&format!("{}/diff", path(review)))? != *inspected {
            return Ok(None);
        }
        let current: Review = client.get(&path(review))?;
        Ok((current.id == review.id
            && current.tree_hash == review.tree_hash
            && valid_review(&current, &self.run_id))
        .then_some(current))
    }

    fn confirm(&mut self, client: &Client, decision: Decision) -> Result<(), String> {
        let review = &self.reviews[self.index];
        let (url, body) = decision.request(review)?;
        let Some(current) = self.current(client)?.filter(|r| r == review) else {
            self.diff = None;
            self.retry = None;
            self.reload(client)?;
            return Err("Review changed. Inspect the latest diff before deciding.".into());
        };
        let updated: Review = match decision {
            Decision::Approve | Decision::RequestChanges => self.post(client, url, body)?,
            _ => {
                let receipt: Receipt = self.post(client, url, body)?;
                if decision != Decision::Decline
                    && receipt.tree_hash.as_ref() != Some(&current.tree_hash)
                {
                    return Err("Unexpected checkout receipt. Refresh before continuing.".into());
                }
                receipt.review
            }
        };
        let expected = match decision {
            Decision::Approve | Decision::Undo => Status::Approved,
            Decision::RequestChanges => Status::ChangesRequested,
            Decision::Apply => Status::Applied,
            Decision::Decline => Status::Declined,
        };
        if !valid_review(&updated, &self.run_id)
            || updated.id != current.id
            || updated.tree_hash != current.tree_hash
            || updated.status != expected
        {
            return Err("Unexpected review result. Refresh before continuing.".into());
        }
        self.retry = None;
        self.reviews[self.index] = updated;
        Ok(())
    }

    fn comment(&mut self, client: &Client, text: String) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Comment cannot be empty".into());
        }
        let (file, line) = self
            .diff
            .as_ref()
            .and_then(GitView::comment_target)
            .ok_or("Select a file to comment")?;
        let current = self
            .current(client)?
            .filter(|r| editable(r.status))
            .ok_or("Review changed. Refresh before commenting.")?;
        let target = file.to_owned();
        let reply: ReviewComment = self.post(
            client,
            format!("{}/comments", path(&current)),
            json!({"path":target,"line":line,"body":text}),
        )?;
        if reply.review_id != current.id
            || reply.path != target
            || reply.line != line
            || reply.body != text
        {
            return Err("Unexpected comment result. Refresh the review.".into());
        }
        self.retry = None;
        let mut updated = current;
        if !updated.comments.iter().any(|c| c.id == reply.id) {
            updated.comments.push(reply);
        }
        self.reviews[self.index] = updated;
        self.overlay = Overlay::None;
        Ok(())
    }

    pub(crate) fn paste(&mut self, text: &str) {
        match &mut self.overlay {
            Overlay::Editor(editor) => {
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                let lines: Vec<_> = text.split('\n').map(terminal_text).collect();
                editor.insert_str(lines.join("\n"));
                self.error.clear();
            }
            Overlay::None => {
                if let Some(diff) = &mut self.diff {
                    diff.paste(text);
                }
            }
            _ => {}
        }
    }

    // Return true only when leaving the review browser.
    pub(crate) fn key(&mut self, key: KeyEvent, client: &Client) -> bool {
        if key.kind != KeyEventKind::Press {
            return false;
        }
        self.error.clear();
        match self.handle(client, key) {
            Ok(close) => close,
            Err(error) => {
                self.error = error;
                false
            }
        }
    }

    fn handle(&mut self, client: &Client, key: KeyEvent) -> Result<bool, String> {
        use KeyCode::*;
        if let Overlay::Editor(editor) = &mut self.overlay {
            match key.code {
                Esc => self.overlay = Overlay::None,
                Enter if key.modifiers.is_empty() => {
                    let text = editor.lines().join("\n");
                    self.comment(client, text)?;
                }
                Enter => editor.insert_newline(),
                _ => {
                    editor.input(key);
                }
            }
            return Ok(false);
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return Ok(false);
        }
        if let Overlay::Confirm(decision) = self.overlay {
            self.overlay = Overlay::None;
            if key.code == Enter {
                self.confirm(client, decision)?;
            }
            return Ok(false);
        }
        if let Overlay::Comments(scroll) = &mut self.overlay {
            match key.code {
                Esc | Char('c' | 'q') => self.overlay = Overlay::None,
                Up | Char('k') => *scroll = scroll.saturating_sub(1),
                Down | Char('j') => *scroll = scroll.saturating_add(1),
                PageUp => *scroll = scroll.saturating_sub(10),
                PageDown => *scroll = scroll.saturating_add(10),
                Home => *scroll = 0,
                End => *scroll = u16::MAX,
                _ => {}
            }
            return Ok(false);
        }
        let Some(diff) = &mut self.diff else {
            match key.code {
                Esc | Char('q') => return Ok(true),
                Char('r') => self.reload(client)?,
                Up | Char('k') => self.index = self.index.saturating_sub(1),
                Down | Char('j') if self.index + 1 < self.reviews.len() => self.index += 1,
                Home => self.index = 0,
                End => self.index = self.reviews.len().saturating_sub(1),
                Enter => self.inspect(client)?,
                Char('n') => self.create(client)?,
                _ => {}
            }
            return Ok(false);
        };
        if diff.browse_key(key) {
            return Ok(false);
        }
        let review = &self.reviews[self.index];
        match key.code {
            Esc | Char('q') => self.diff = None,
            Char('c') => self.overlay = Overlay::Comments(0),
            Char('m') if editable(review.status) => {
                diff.comment_target().ok_or("Select a file to comment")?;
                self.overlay = Overlay::Editor(Box::default());
            }
            Char(c) => {
                let decision = match c {
                    'a' => Decision::Approve,
                    'x' => Decision::RequestChanges,
                    'A' => Decision::Apply,
                    'u' => Decision::Undo,
                    'd' => Decision::Decline,
                    _ => return Ok(false),
                };
                decision.request(review)?;
                self.overlay = Overlay::Confirm(decision);
            }
            _ => {}
        }
        Ok(false)
    }
}
