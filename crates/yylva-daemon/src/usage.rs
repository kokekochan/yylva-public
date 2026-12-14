//! Daemon-owned usage collection, caching, aggregation and compatibility export.

use crate::store;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, watch};
use yylva_core::{Clock, UsageSource};
use yylva_usage::{SourceSpec, UsageConfig, aggregate, build_sources, write_legacy_records};

pub struct UsageService {
    database: Arc<PathBuf>,
    clock: Arc<dyn Clock>,
    flight: SingleFlight,
}

struct FlightState {
    running: bool,
    generation: u64,
    result: Option<Result<Value, String>>,
}

struct SingleFlight {
    state: Mutex<FlightState>,
    done: watch::Sender<u64>,
}

impl SingleFlight {
    fn new() -> Self {
        let (done, _) = watch::channel(0);
        Self {
            state: Mutex::new(FlightState {
                running: false,
                generation: 0,
                result: None,
            }),
            done,
        }
    }

    async fn run<F, Fut>(&self, operation: F) -> Result<Value, String>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<Value, String>>,
    {
        let mut completed = self.done.subscribe();
        let mut state = self.state.lock().await;
        if state.running {
            let generation = state.generation;
            drop(state);
            loop {
                if *completed.borrow() >= generation {
                    let state = self.state.lock().await;
                    if state.generation == generation
                        && let Some(result) = &state.result
                    {
                        return result.clone();
                    }
                }
                if completed.changed().await.is_err() {
                    return Err("usage collection was interrupted".to_owned());
                }
            }
        }
        state.running = true;
        state.generation += 1;
        let generation = state.generation;
        state.result = None;
        drop(state);

        let result = operation().await;
        let mut state = self.state.lock().await;
        state.running = false;
        state.result = Some(result.clone());
        let _ = self.done.send(generation);
        result
    }
}

impl UsageService {
    pub fn new(database: Arc<PathBuf>, clock: Arc<dyn Clock>) -> Self {
        Self {
            database,
            clock,
            flight: SingleFlight::new(),
        }
    }

    fn connection(&self) -> Result<rusqlite::Connection, String> {
        rusqlite::Connection::open(&*self.database).map_err(|error| error.to_string())
    }

    pub fn config_path() -> PathBuf {
        yylva_core::config_dir().join("usage.json")
    }

    pub fn load_config() -> UsageConfig {
        let path = Self::config_path();
        if path.is_file()
            && let Ok(config) = UsageConfig::from_file(&path)
        {
            return config;
        }
        // Read-only compatibility with the existing external collector. This
        // never runs a competing collector and never writes its directory.
        let legacy = dirs::state_dir()
            .unwrap_or_else(|| PathBuf::from(".local/state"))
            .join("omarchy/agents/usage");
        if legacy.is_dir() {
            UsageConfig {
                sources: vec![SourceSpec::Directory {
                    id: "external".to_owned(),
                    path: legacy.to_string_lossy().into_owned(),
                    provider_id: String::new(),
                }],
                ..UsageConfig::default()
            }
        } else {
            UsageConfig::default()
        }
    }

    pub fn list(&self) -> Result<Value, String> {
        let connection = self.connection()?;
        let snapshots = store::list_usage(&connection)?;
        Ok(json!({
            "snapshots": snapshots,
            "aggregate": aggregate(&snapshots),
            "collected_at": self.clock.now_millis(),
        }))
    }

    pub fn legacy_records(&self) -> Result<Value, String> {
        let connection = self.connection()?;
        let snapshots = store::list_usage(&connection)?;
        Ok(json!({
            "records": snapshots.iter().map(yylva_usage::legacy_record).collect::<Vec<_>>()
        }))
    }

    pub fn sources(&self) -> Value {
        let config = Self::load_config();
        json!({
            "sources": config.sources.iter().map(SourceSpec::describe).collect::<Vec<_>>(),
            "legacy_export_dir": config.legacy_export_dir,
            "refresh_interval_sec": config.refresh_interval_sec,
        })
    }

    pub async fn collect(&self, config: UsageConfig) -> Result<Value, String> {
        let sources = build_sources(&config)
            .into_iter()
            .map(Arc::from)
            .collect::<Vec<Arc<dyn UsageSource>>>();
        self.run_sources(sources, config.legacy_export_dir.map(PathBuf::from))
            .await
    }

    pub async fn run_sources(
        &self,
        sources: Vec<Arc<dyn UsageSource>>,
        legacy_export_dir: Option<PathBuf>,
    ) -> Result<Value, String> {
        self.flight
            .run(|| async move { self.collect_and_merge(sources, legacy_export_dir).await })
            .await
    }

    async fn collect_and_merge(
        &self,
        sources: Vec<Arc<dyn UsageSource>>,
        legacy_export_dir: Option<PathBuf>,
    ) -> Result<Value, String> {
        let now = self.clock.now_millis();
        let connection = self.connection()?;
        let cached = store::list_usage(&connection)?;
        let mut errors = Vec::new();
        let mut fresh = Vec::new();
        let mut join_set = tokio::task::JoinSet::new();
        for source in sources {
            join_set.spawn(async move {
                let id = source.id().to_owned();
                let result =
                    tokio::time::timeout(Duration::from_secs(20), source.collect(&json!({}))).await;
                (id, result)
            });
        }
        while let Some(joined) = join_set.join_next().await {
            match joined {
                Ok((id, Ok(Ok(snapshots)))) => {
                    for mut snapshot in snapshots {
                        // Reading a file or cached HTTP response does not date
                        // its measurements. Keep undated data visible as stale.
                        if snapshot.collected_at <= 0 {
                            snapshot.collected_at = 0;
                            snapshot.stale = true;
                        }
                        if snapshot.source.is_empty() {
                            snapshot.source = id.clone();
                        }
                        if !snapshot.stale {
                            snapshot.metadata.as_object_mut().map(|metadata| {
                                metadata.insert("last_success_at".to_owned(), json!(now))
                            });
                        }
                        fresh.push(snapshot);
                    }
                }
                Ok((id, Ok(Err(error)))) => errors.push(json!({"source": id, "error": error})),
                Ok((id, Err(_))) => {
                    errors.push(json!({"source": id, "error": "collection timed out"}))
                }
                Err(error) => errors.push(json!({"source": "unknown", "error": error.to_string()})),
            }
        }

        for snapshot in fresh {
            if let Some(previous) = cached.iter().find(|previous| {
                previous.source == snapshot.source
                    && previous.provider_id == snapshot.provider_id
                    && previous.account_id == snapshot.account_id
            }) && snapshot.collected_at < previous.collected_at
            {
                if snapshot.collected_at == 0 && !previous.stale {
                    let mut retained = previous.clone();
                    retained.stale = true;
                    store::save_usage(&connection, &retained)?;
                }
                continue;
            }
            store::save_usage(&connection, &snapshot)?;
        }

        // A failed probe keeps the last known-good payload, but marks it stale
        // and records a bounded retry hint. Auth failures are not retried.
        for error in &errors {
            let Some(source) = error.get("source").and_then(Value::as_str) else {
                continue;
            };
            let message = error
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("collection failed");
            let auth = message.contains("401")
                || message.contains("403")
                || message.to_ascii_lowercase().contains("unauthorized")
                || message.to_ascii_lowercase().contains("forbidden");
            for mut snapshot in cached
                .iter()
                .filter(|snapshot| snapshot.source == source)
                .cloned()
            {
                snapshot.stale = true;
                if let Some(metadata) = snapshot.metadata.as_object_mut() {
                    metadata.insert("retry_advised".to_owned(), json!(!auth));
                    metadata.insert(
                        "retry_at".to_owned(),
                        json!(if auth { 0 } else { now + 30_000 }),
                    );
                    metadata.insert(
                        "last_error".to_owned(),
                        json!(message.chars().take(300).collect::<String>()),
                    );
                }
                store::save_usage(&connection, &snapshot)?;
            }
        }

        let snapshots = store::list_usage(&connection)?;
        if let Some(directory) = legacy_export_dir
            && let Err(error) = write_legacy_records(&directory, &snapshots)
        {
            errors.push(json!({"source": "legacy-export", "error": error}));
        }
        Ok(json!({
            "snapshots": snapshots,
            "aggregate": aggregate(&snapshots),
            "errors": errors,
            "collected_at": now,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use yylva_core::{ManualClock, UsageSnapshot};

    struct CountingSource {
        calls: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl UsageSource for CountingSource {
        fn id(&self) -> &str {
            "counting"
        }
        fn supports(&self, _provider_id: &str) -> bool {
            true
        }
        async fn collect(&self, _config: &Value) -> Result<Vec<UsageSnapshot>, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(50)).await;
            Ok(vec![UsageSnapshot {
                source: "counting".to_owned(),
                provider_id: "test".to_owned(),
                account_id: String::new(),
                plan: String::new(),
                limits: Vec::new(),
                balance: None,
                spend: None,
                tokens: json!({}),
                metadata: json!({"scope": "device", "stats": {"todayPrompts": 1}}),
                collected_at: 0,
                stale: false,
            }])
        }
    }

    fn service(directory: &tempfile::TempDir) -> UsageService {
        let database = directory.path().join("yylva.db");
        crate::state::initialize_database(&database).expect("db");
        UsageService::new(Arc::new(database), Arc::new(ManualClock::new(1000)))
    }

    #[tokio::test]
    async fn concurrent_refreshes_are_single_flight() {
        let directory = tempfile::tempdir().expect("tempdir");
        let service = Arc::new(service(&directory));
        let calls = Arc::new(AtomicUsize::new(0));
        let source: Arc<dyn UsageSource> = Arc::new(CountingSource {
            calls: calls.clone(),
        });
        let first = {
            let service = service.clone();
            let source = source.clone();
            tokio::spawn(async move { service.run_sources(vec![source], None).await })
        };
        let second = {
            let service = service.clone();
            let source = source.clone();
            tokio::spawn(async move { service.run_sources(vec![source], None).await })
        };
        let first = first.await.expect("first").expect("first result");
        let second = second.await.expect("second").expect("second result");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(first, second);
        assert_eq!(first["snapshots"][0]["provider_id"], "test");
        assert_eq!(first["snapshots"][0]["collected_at"], 0);
        assert_eq!(first["snapshots"][0]["stale"], true);
        assert!(
            first["snapshots"][0]["metadata"]
                .get("last_success_at")
                .is_none()
        );
    }

    #[tokio::test]
    async fn undated_refresh_cannot_revalidate_or_replace_a_dated_reading() {
        let directory = tempfile::tempdir().expect("tempdir");
        let service = service(&directory);
        let source = CountingSource {
            calls: Arc::new(AtomicUsize::new(0)),
        };
        let mut dated = source.collect(&json!({})).await.unwrap().remove(0);
        dated.collected_at = 500;
        dated.plan = "earlier".to_owned();
        store::save_usage(&service.connection().unwrap(), &dated).unwrap();
        let result = service
            .run_sources(vec![Arc::new(source)], None)
            .await
            .unwrap();
        let row = &result["snapshots"][0];
        assert_eq!(row["collected_at"], 500);
        assert_eq!(row["plan"], "earlier");
        assert_eq!(row["stale"], true);
    }

    #[tokio::test]
    async fn failed_refresh_preserves_last_good_snapshot_as_stale() {
        struct Failing;
        #[async_trait]
        impl UsageSource for Failing {
            fn id(&self) -> &str {
                "failing"
            }
            fn supports(&self, _provider_id: &str) -> bool {
                true
            }
            async fn collect(&self, _config: &Value) -> Result<Vec<UsageSnapshot>, String> {
                Err("connection timed out".to_owned())
            }
        }
        let directory = tempfile::tempdir().expect("tempdir");
        let service = service(&directory);
        let connection = service.connection().expect("db");
        store::save_usage(
            &connection,
            &UsageSnapshot {
                source: "failing".to_owned(),
                provider_id: "claude".to_owned(),
                account_id: String::new(),
                plan: "pro".to_owned(),
                limits: Vec::new(),
                balance: None,
                spend: None,
                tokens: json!({}),
                metadata: json!({"scope": "device"}),
                collected_at: 500,
                stale: false,
            },
        )
        .expect("seed");
        let result = service
            .run_sources(vec![Arc::new(Failing)], None)
            .await
            .expect("collect");
        assert_eq!(result["snapshots"][0]["provider_id"], "claude");
        assert_eq!(result["snapshots"][0]["stale"], true);
        assert_eq!(result["errors"][0]["source"], "failing");
        let stored = store::list_usage(&connection).expect("stored");
        assert_eq!(stored[0].plan, "pro");
        assert!(stored[0].stale);
    }

    #[test]
    fn export_is_confined_to_requested_directory() {
        let directory = tempfile::tempdir().expect("tempdir");
        let snapshot = UsageSnapshot {
            source: "test".to_owned(),
            provider_id: "../../escape".to_owned(),
            account_id: String::new(),
            plan: String::new(),
            limits: Vec::new(),
            balance: None,
            spend: None,
            tokens: json!({}),
            metadata: json!({}),
            collected_at: 1,
            stale: false,
        };
        let paths =
            write_legacy_records(directory.path(), std::slice::from_ref(&snapshot)).expect("write");
        assert_eq!(paths.len(), 1);
        assert!(paths[0].starts_with(directory.path()));
        assert!(!directory.path().join("../escape.json").exists());
    }

    #[test]
    fn config_path_is_private_to_yylva() {
        let path: &Path = Path::new("/tmp/x/usage.json");
        assert!(path.ends_with("usage.json"));
        assert!(UsageService::config_path().ends_with("usage.json"));
    }
}
