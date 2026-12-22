//! Provider-independent discovery data. No provider configuration or authority.
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryCapabilities {
    pub search: bool,
    pub requests: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryPage {
    pub results: Vec<DiscoveryItem>,
    pub page: u32,
    pub total_pages: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryItem {
    pub id: Uuid,
    /// Public TMDB identity scoped by media kind. Request authority stays in the action ticket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmdb_id: Option<u64>,
    pub title: String,
    pub overview: String,
    pub year: Option<String>,
    pub kind: String,
    /// A catalog status, never permission to play a stream.
    pub availability: String,
    pub actions: Vec<DiscoveryAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryAction {
    pub id: Uuid,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionForm {
    pub id: Uuid,
    pub title: String,
    pub notice: String,
    pub choices: Vec<ActionChoice>,
    pub requires_selection: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionChoice {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubmitAction {
    pub action_id: Uuid,
    pub selections: Vec<String>,
    /// Deliberate acknowledgement; it does not establish ownership or rights.
    pub authorized_use_confirmed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionReceipt {
    pub status: String,
    pub message: String,
}

/// The connected account's request for a single movie or series. The
/// server never forwards provider text, release names or transfer identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RequestStage {
    #[default]
    Unknown,
    Pending,
    Approved,
    Searching,
    NoSources,
    SourcesFound,
    WaitingForRelease,
    Queued,
    Downloading,
    WaitingForPeers,
    Paused,
    Importing,
    ImportBlocked,
    Denied,
    Failed,
    Ready,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RequestProgress {
    pub stage: RequestStage,
    pub percent: Option<f64>,
    pub bytes_per_second: Option<u64>,
    pub seconds_remaining: Option<u64>,
    pub estimated_completion_time: Option<String>,
    pub queue_ahead: Option<u32>,
    pub sources: Option<u32>,
    pub active_downloads: Option<u32>,
    pub queued_downloads: Option<u32>,
    pub episodes_ready: Option<u32>,
    pub episodes_total: Option<u32>,
    pub bytes_total: Option<u64>,
    pub bytes_remaining: Option<u64>,
}
