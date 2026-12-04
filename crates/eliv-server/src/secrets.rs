//! Named credential storage backed by the OS credential store (`keyring`) with `env:` fallback,
//! secret-scrubbing resolution, and UI-token-gated REST handlers (`/api/secrets/*`).
//!
//! Secret values are never stored in SQLite, never returned over HTTP/WS, and always registered
//! with [`SecretScrubber`] upon resolution so logs and step traces cannot leak them.

use crate::routes::ApiError;
use crate::state::AppState;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use eliv_core::db::Db;
use eliv_core::workflows::{
    SecretMetadata, SecretRef, SecretScrubber, extract_secret_placeholders, validate_secret_name,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use thiserror::Error;

pub const KEYRING_SERVICE: &str = "eliv.secrets";
pub const MAX_SECRET_VALUE_BYTES: usize = 16 * 1024;

#[derive(Debug, Error)]
pub enum SecretError {
    #[error("{0}")]
    InvalidInput(String),

    #[error("secret not found: {0}")]
    NotFound(String),

    #[error("credential store error: {0}")]
    Store(String),
}

impl From<SecretError> for ApiError {
    fn from(err: SecretError) -> Self {
        match err {
            SecretError::InvalidInput(msg) => Self::bad_request(msg),
            SecretError::NotFound(msg) => Self::not_found(msg),
            SecretError::Store(msg) => Self::internal(msg),
        }
    }
}

/// Pluggable backing store for named credentials (OS keyring in production, in-memory in tests).
pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError>;
    fn set(&self, name: &str, value: &str) -> Result<(), SecretError>;
    fn delete(&self, name: &str) -> Result<bool, SecretError>;
}

/// OS Credential Store implementation (Windows Credential Manager, macOS Keychain, Linux Secret Service).
#[derive(Debug, Default)]
pub struct KeyringSecretStore;

impl SecretStore for KeyringSecretStore {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, name)
            .map_err(|e| SecretError::Store(e.to_string()))?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(SecretError::Store(err.to_string())),
        }
    }

    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, name)
            .map_err(|e| SecretError::Store(e.to_string()))?;
        entry
            .set_password(value)
            .map_err(|e| SecretError::Store(e.to_string()))
    }

    fn delete(&self, name: &str) -> Result<bool, SecretError> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, name)
            .map_err(|e| SecretError::Store(e.to_string()))?;
        match entry.delete_credential() {
            Ok(()) => Ok(true),
            Err(keyring::Error::NoEntry) => Ok(false),
            Err(err) => Err(SecretError::Store(err.to_string())),
        }
    }
}

/// In-memory store used exclusively in tests so test suites never touch the user's OS keyring.
#[derive(Debug, Default)]
pub struct MemorySecretStore {
    values: Mutex<BTreeMap<String, String>>,
}

impl SecretStore for MemorySecretStore {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        let guard = self
            .values
            .lock()
            .map_err(|_| SecretError::Store("secret store mutex poisoned".to_string()))?;
        Ok(guard.get(name).cloned())
    }

    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        let mut guard = self
            .values
            .lock()
            .map_err(|_| SecretError::Store("secret store mutex poisoned".to_string()))?;
        guard.insert(name.to_string(), value.to_string());
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<bool, SecretError> {
        let mut guard = self
            .values
            .lock()
            .map_err(|_| SecretError::Store("secret store mutex poisoned".to_string()))?;
        Ok(guard.remove(name).is_some())
    }
}

#[derive(Clone)]
pub struct SecretManager {
    store: Arc<dyn SecretStore>,
}

impl SecretManager {
    pub fn new_keyring() -> Self {
        Self {
            store: Arc::new(KeyringSecretStore),
        }
    }

    pub fn new_memory() -> Self {
        Self {
            store: Arc::new(MemorySecretStore::default()),
        }
    }

    pub fn from_store(store: Arc<dyn SecretStore>) -> Self {
        Self { store }
    }

    pub fn list_metadata(&self, db: &Db) -> Result<Vec<SecretMetadata>, SecretError> {
        db.list_secret_metadata()
            .map_err(|e| SecretError::Store(e.to_string()))
    }

    pub fn set_secret(
        &self,
        db: &Db,
        name: &str,
        value: &str,
    ) -> Result<SecretMetadata, SecretError> {
        validate_secret_name(name).map_err(|e| SecretError::InvalidInput(e.to_string()))?;
        if value.is_empty() {
            return Err(SecretError::InvalidInput(
                "Secret value must not be empty".to_string(),
            ));
        }
        if value.len() > MAX_SECRET_VALUE_BYTES {
            return Err(SecretError::InvalidInput(format!(
                "Secret value exceeds maximum size of {} KiB",
                MAX_SECRET_VALUE_BYTES / 1024
            )));
        }
        self.store.set(name, value)?;
        db.upsert_secret_metadata(name)
            .map_err(|e| SecretError::Store(e.to_string()))
    }

    pub fn delete_secret(&self, db: &Db, name: &str) -> Result<bool, SecretError> {
        validate_secret_name(name).map_err(|e| SecretError::InvalidInput(e.to_string()))?;
        let removed_store = self.store.delete(name)?;
        let removed_meta = db
            .delete_secret_metadata(name)
            .map_err(|e| SecretError::Store(e.to_string()))?;
        Ok(removed_store || removed_meta)
    }

    /// Resolves a `{{secret.NAME}}` or `env:VAR_NAME` reference and registers its value in `scrubber`.
    pub fn resolve_ref(
        &self,
        raw_ref: &str,
        scrubber: &mut SecretScrubber,
    ) -> Result<String, SecretError> {
        let parsed = SecretRef::parse(raw_ref)
            .map_err(|e| SecretError::InvalidInput(e.to_string()))?;
        let value = match parsed {
            SecretRef::Keyring(name) => self
                .store
                .get(&name)?
                .ok_or_else(|| SecretError::NotFound(format!("{{{{secret.{name}}}}}")))?,
            SecretRef::Env(var) => std::env::var(&var)
                .ok()
                .filter(|v| !v.is_empty())
                .ok_or_else(|| SecretError::NotFound(format!("env:{var}")))?,
        };
        scrubber.add_secret(value.clone());
        Ok(value)
    }

    /// Expands all `{{secret.NAME}}` placeholders inside `template` and registers every resolved
    /// secret in `scrubber`.
    pub fn render_string_with_secrets(
        &self,
        template: &str,
        scrubber: &mut SecretScrubber,
    ) -> Result<String, SecretError> {
        let names = extract_secret_placeholders(template);
        if names.is_empty() {
            return Ok(template.to_string());
        }
        let mut rendered = template.to_string();
        for name in names {
            let value = self
                .store
                .get(&name)?
                .ok_or_else(|| SecretError::NotFound(format!("{{{{secret.{name}}}}}")))?;
            scrubber.add_secret(value.clone());
            let needle = format!("{{{{secret.{name}}}}}");
            rendered = rendered.replace(&needle, &value);
        }
        Ok(rendered)
    }
}

// ---------------------------------------------------------------------------
// REST handlers (gated behind X-Eliv-Ui-Token)
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub(crate) struct SecretListEntry {
    pub name: String,
    pub secret_ref: String,
    pub updated_at: i64,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PutSecretReq {
    pub value: String,
}

pub(crate) async fn list_secrets(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<SecretListEntry>>, ApiError> {
    let items = state
        .secrets
        .list_metadata(&state.db)
        .map_err(ApiError::from)?;
    let out = items
        .into_iter()
        .map(|meta| SecretListEntry {
            secret_ref: format!("{{{{secret.{}}}}}", meta.name),
            name: meta.name,
            updated_at: meta.updated_at,
        })
        .collect();
    Ok(Json(out))
}

pub(crate) async fn put_secret(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(req): Json<PutSecretReq>,
) -> Result<(StatusCode, Json<SecretListEntry>), ApiError> {
    let st = Arc::clone(&state);
    let secret_name = name.trim().to_string();
    let value = req.value;
    let meta = tokio::task::spawn_blocking(move || st.secrets.set_secret(&st.db, &secret_name, &value))
        .await
        .map_err(|e| ApiError::internal(format!("Secret update task failed: {e}")))?
        .map_err(ApiError::from)?;
    Ok((
        StatusCode::OK,
        Json(SecretListEntry {
            secret_ref: format!("{{{{secret.{}}}}}", meta.name),
            name: meta.name,
            updated_at: meta.updated_at,
        }),
    ))
}

pub(crate) async fn delete_secret(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<StatusCode, ApiError> {
    let st = Arc::clone(&state);
    let secret_name = name.trim().to_string();
    let removed = tokio::task::spawn_blocking(move || st.secrets.delete_secret(&st.db, &secret_name))
        .await
        .map_err(|e| ApiError::internal(format!("Secret delete task failed: {e}")))?
        .map_err(ApiError::from)?;
    if removed {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found(format!("Secret '{name}' not found")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_secret_manager_round_trips_and_never_stores_values_in_sqlite() {
        let db = Db::open_in_memory().unwrap();
        let mgr = SecretManager::new_memory();

        let meta = mgr
            .set_secret(&db, "anthropic_api_key", "sk-ant-test-secret-99999")
            .unwrap();
        assert_eq!(meta.name, "anthropic_api_key");

        // SQLite metadata lists name only and never holds the secret value.
        let listed = mgr.list_metadata(&db).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "anthropic_api_key");
        let serialized_meta = serde_json::to_string(&listed).unwrap();
        assert!(!serialized_meta.contains("sk-ant-test-secret-99999"));

        // Resolution registers secret into scrubber.
        let mut scrubber = SecretScrubber::new();
        let resolved = mgr
            .resolve_ref("{{secret.anthropic_api_key}}", &mut scrubber)
            .unwrap();
        assert_eq!(resolved, "sk-ant-test-secret-99999");
        assert_eq!(
            scrubber.scrub_str("err: sk-ant-test-secret-99999 failed"),
            "err: [REDACTED] failed"
        );

        // Template rendering expands placeholders and adds them to scrubber.
        let mut hdr_scrubber = SecretScrubber::new();
        let hdr = mgr
            .render_string_with_secrets("x-api-key: {{secret.anthropic_api_key}}", &mut hdr_scrubber)
            .unwrap();
        assert_eq!(hdr, "x-api-key: sk-ant-test-secret-99999");
        assert_eq!(hdr_scrubber.scrub_str(&hdr), "x-api-key: [REDACTED]");

        // Delete removes from both store and metadata.
        assert!(mgr.delete_secret(&db, "anthropic_api_key").unwrap());
        assert!(mgr.list_metadata(&db).unwrap().is_empty());
        assert!(
            mgr.resolve_ref("{{secret.anthropic_api_key}}", &mut scrubber)
                .is_err()
        );
    }

    #[test]
    fn secret_manager_rejects_raw_keys_and_invalid_names() {
        let db = Db::open_in_memory().unwrap();
        let mgr = SecretManager::new_memory();
        let mut scrubber = SecretScrubber::new();

        assert!(mgr.set_secret(&db, "1bad", "value").is_err());
        assert!(mgr.set_secret(&db, "valid_name", "").is_err());
        assert!(
            mgr.resolve_ref("sk-ant-raw-key-1234567890", &mut scrubber)
                .is_err()
        );
    }
}
