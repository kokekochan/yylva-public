//! Write-ahead reservations for external effects. Never keep a SQLite write
//! transaction across an await. A missing receipt is ambiguous, not permission
//! to repeat an operation. The response and local projections commit together.
use crate::{error_response, state};
use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use ring::digest::{SHA256, digest};
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    InvalidKey,
    Conflict,
    Uncertain,
    Unavailable,
}

impl Failure {
    pub fn message(&self) -> &'static str {
        match self {
            Self::InvalidKey => {
                "a request ID is required (1 to 512 bytes, no outer whitespace or control characters)"
            }
            Self::Conflict => "request ID was used for another operation",
            Self::Uncertain => {
                "operation may have run. Inspect the result before using a new request ID."
            }
            Self::Unavailable => "operation log unavailable. Check the result before retrying.",
        }
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let status = match self {
            Self::InvalidKey => StatusCode::BAD_REQUEST,
            Self::Conflict | Self::Uncertain => StatusCode::CONFLICT,
            Self::Unavailable => StatusCode::INTERNAL_SERVER_ERROR,
        };
        error_response(status, self.message())
    }
}

pub(crate) enum Start {
    Replay(Value),
    New(Intent),
}

pub(crate) struct Intent {
    key: String,
    kind: String,
    fingerprint: Value,
}

// Tests in a separate process can stop at transaction boundaries. The
// non-test build has no hooks, environment variables or marker paths.
#[inline]
fn checkpoint(_kind: &str, _step: &str) {
    #[cfg(all(test, target_os = "linux"))]
    crate::crash_tests::checkpoint(_kind, _step);
}

pub(crate) fn validate_key(id: &str) -> Result<(), Failure> {
    if id.is_empty() || id.len() > 512 || id.trim() != id || id.chars().any(char::is_control) {
        return Err(Failure::InvalidKey);
    }
    Ok(())
}

/// Use the original Git fingerprint format so v9 retries still match. Only a
/// digest of text, prompts, MCP arguments and form replies belongs in SQLite.
pub(crate) fn begin(
    db: &Connection,
    namespace: &str,
    id: &str,
    kind: &str,
    request: &impl Serialize,
) -> Result<Start, Failure> {
    use Failure::*;
    validate_key(id)?;
    let bytes = serde_json::to_vec(request).map_err(|_| Unavailable)?;
    let fingerprint = json!({"sha256":digest(&SHA256,&bytes).as_ref()});
    let key = format!("{namespace}:{id}");
    // Older session and automation writers used an unqualified key. Their
    // payloads did not bind every routing field. Fail closed on upgrade
    // instead of executing the old request a second time.
    if matches!(namespace, "session" | "automation")
        && db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM operations WHERE idempotency_key=?1)",
                [id],
                |row| row.get::<_, bool>(0),
            )
            .map_err(|_| Unavailable)?
    {
        return Err(Conflict);
    }
    checkpoint(kind, "before");
    if state::reserve_operation(
        db,
        &uuid::Uuid::new_v4().to_string(),
        &key,
        kind,
        &fingerprint,
    )
    .map_err(|_| Unavailable)?
        == 1
    {
        checkpoint(kind, "reserved");
        return Ok(Start::New(Intent {
            key,
            kind: kind.into(),
            fingerprint,
        }));
    }
    let same = db
        .query_row(
            "SELECT kind=?2 AND request=?3 FROM operations WHERE idempotency_key=?1",
            params![key, kind, fingerprint.to_string()],
            |row| row.get::<_, bool>(0),
        )
        .map_err(|_| Unavailable)?;
    if !same {
        return Err(Conflict);
    }
    match state::operation_result(db, &key).map_err(|_| Unavailable)? {
        Some(receipt) => Ok(Start::Replay(receipt)),
        None => Err(Uncertain),
    }
}

#[cfg(test)]
mod tests;

/// Poll the side effect only after the durable reservation succeeds. Used
/// when the handler has no additional local projection to commit.
pub(crate) async fn run(
    database: &std::path::Path,
    namespace: &str,
    id: &str,
    kind: &str,
    input: &impl Serialize,
    operation: impl Future<Output = Result<Value, String>>,
) -> Result<Value, String> {
    let db = Connection::open(database).map_err(|_| Failure::Unavailable.message())?;
    let intent = match begin(&db, namespace, id, kind, input).map_err(|e| e.message())? {
        Start::Replay(value) => return Ok(value),
        Start::New(intent) => intent,
    };
    let value = operation.await?;
    intent
        .finish(&db, &value, |_| Ok(()))
        .map_err(|e| e.message())?;
    Ok(value)
}

impl Intent {
    pub fn finish(
        self,
        db: &Connection,
        value: &Value,
        advance: impl FnOnce(&Connection) -> Result<(), String>,
    ) -> Result<(), Failure> {
        checkpoint(&self.kind, "effect");
        let tx = db
            .unchecked_transaction()
            .map_err(|_| Failure::Unavailable)?;
        state::record_operation(&tx, &self.key, &self.kind, &self.fingerprint, value)
            .map_err(|_| Failure::Unavailable)?;
        checkpoint(&self.kind, "receipt");
        advance(&tx).map_err(|_| Failure::Unavailable)?;
        tx.commit().map_err(|_| Failure::Unavailable)?;
        checkpoint(&self.kind, "committed");
        Ok(())
    }
}
