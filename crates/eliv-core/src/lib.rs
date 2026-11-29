pub mod config;
pub mod db;
pub mod drafts;
pub mod error;
pub mod git;
pub mod git_base;
pub mod git_refs;
pub mod github;
pub mod preferences;
pub mod profiles;
pub mod search;
pub mod transcript;
pub mod types;
pub mod workspace;

pub use config::ElivConfig;
pub use db::Db;
pub use drafts::{DraftPatch, DraftRecord, NewDraft};
pub use error::{CoreError, Result};
pub use preferences::{
    EffortChoice, ExpiringSessionInfo, ModelCatalog, ModelChoice, PreferenceConfigKeys,
    PreferencePatchError, PreferencesPatch, PreferencesView, SessionAttention, SessionUiPatch,
    SessionUiState, StoredPreferences, TerminalPreferences, WorkbenchState, WorkbenchStatePatch,
};
pub use profiles::ProfileRecord;
pub use transcript::{
    CompactionTail, TranscriptBlock, TranscriptDocument, TranscriptItem, TranscriptRole, compaction_tail,
};
pub use types::*;
