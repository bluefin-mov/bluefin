//! Account-scoped Sports presentation, using existing persistence and authority.
use crate::{
    auth::{RequireAuth, RequireLiveTvAccess},
    error::ApiError,
    extract::Query,
    state::AppState,
};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use bluefin_contract::sports::{
    Home, LocalBroadcast, MAX_BODY_BYTES, MAX_SELECTIONS, Preferences, Saved, SignalState,
};
use chrono::{DateTime, Utc};
use ferrofin_traits::{
    error::ServiceError,
    options::{AuthorizationInfo, DtoOptions, InternalItemsQuery},
};
use std::collections::HashMap;
use uuid::Uuid;

#[path = "sports_feed.rs"]
mod feed;
#[path = "sports_signal.rs"]
pub(super) mod signal;

pub(crate) const CLIENT: &str = "bluefin-sports-v1";
const ITEM: Uuid = Uuid::from_u128(0x626c_7565_6669_6e73_706f_7274_7300_0001);
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct NoSelection {}
impl crate::extract::QueryParameters for NoSelection {
    const COLLECTIONS: &'static [(&'static str, char)] = &[];
}
fn viewer(auth: &AuthorizationInfo) -> Result<Uuid, ApiError> {
    if auth.is_api_key || !auth.is_authenticated || auth.user_id().is_nil() || auth.user.is_none() {
        return Err(ApiError::Forbidden(
            "a current user session is required".into(),
        ));
    }
    Ok(auth.user_id())
}
fn valid(preferences: &Preferences) -> bool {
    preferences.is_valid()
        && serde_json::to_vec(preferences).is_ok_and(|bytes| bytes.len() <= MAX_BODY_BYTES)
}
fn merge_preferences(
    mut incoming: Preferences,
    stored: Preferences,
) -> Result<Preferences, ApiError> {
    if incoming.follow_targets.is_none() {
        incoming.follow_targets = stored.follow_targets;
    }
    if !valid(&incoming) {
        return Err(ApiError::BadRequest(
            "invalid merged Sports preference limits".into(),
        ));
    }
    Ok(incoming)
}
fn valid_counts(value: &serde_json::Value) -> bool {
    ["sports", "leagues", "conferences", "teams", "players"]
        .iter()
        .all(|field| {
            value
                .get(field)
                .and_then(serde_json::Value::as_array)
                .is_some_and(|ids| ids.len() <= MAX_SELECTIONS)
        })
        && value.get("followTargets").is_none_or(|targets| {
            targets
                .as_array()
                .is_some_and(|targets| targets.len() <= MAX_SELECTIONS)
        })
}
fn corrupt() -> ApiError {
    ServiceError::backend("invalid stored Sports preferences").into()
}
fn decode(raw: &HashMap<String, Option<String>>) -> Result<Saved, ApiError> {
    if raw.is_empty() {
        return Ok(Saved::default());
    }
    let Some(Some(value)) = raw.get("record") else {
        return Err(corrupt());
    };
    if raw.len() != 1 || value.len() > MAX_BODY_BYTES + 256 {
        return Err(corrupt());
    }
    let wire: serde_json::Value = serde_json::from_str(value).map_err(|_| corrupt())?;
    if !wire.get("preferences").is_some_and(valid_counts) {
        return Err(corrupt());
    }
    let saved: Saved = serde_json::from_str(value).map_err(|_| corrupt())?;
    if !valid(&saved.preferences) {
        return Err(corrupt());
    }
    Ok(saved)
}
async fn load(state: &AppState, user: Uuid) -> Result<HashMap<String, Option<String>>, ApiError> {
    Ok(state
        .display_preferences
        .list_custom_item_display_preferences(user, ITEM, CLIENT)
        .await?)
}
fn saved_response(saved: Saved) -> Response {
    (
        [
            (header::ETAG, format!("\"{}\"", saved.version)),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        Json(saved),
    )
        .into_response()
}
fn revision(headers: &axum::http::HeaderMap) -> Result<u64, StatusCode> {
    let mut values = headers.get_all(header::IF_MATCH).iter();
    let value = values.next().ok_or(StatusCode::PRECONDITION_REQUIRED)?;
    if values.next().is_some() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let text = value.to_str().map_err(|_| StatusCode::BAD_REQUEST)?;
    let digits = text
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .ok_or(StatusCode::BAD_REQUEST)?;
    let number: u64 = digits.parse().map_err(|_| StatusCode::BAD_REQUEST)?;
    if number.to_string() != digits {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(number)
}
async fn preferences(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(_): Query<NoSelection>,
) -> Result<Response, ApiError> {
    let user = viewer(&auth)?;
    Ok(saved_response(decode(&load(&state, user).await?)?))
}
async fn save(
    State(state): State<AppState>,
    RequireAuth(auth): RequireAuth,
    Query(_): Query<NoSelection>,
    request: Request,
) -> Result<Response, ApiError> {
    // Actual viewer and normal auth policy are checked before reading a byte.
    let user = viewer(&auth)?;
    let expected = match revision(request.headers()) {
        Ok(n) => n,
        Err(status) => return Ok(status.into_response()),
    };
    let Ok(bytes) = axum::body::to_bytes(request.into_body(), MAX_BODY_BYTES).await else {
        return Ok(StatusCode::PAYLOAD_TOO_LARGE.into_response());
    };
    let value: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|_| ApiError::BadRequest("invalid preferences JSON".into()))?;
    // Count the wire entries before set deserialization removes duplicates.
    if !valid_counts(&value) {
        return Err(ApiError::BadRequest(
            "invalid selection arrays or counts".into(),
        ));
    }
    let preferences: Preferences = serde_json::from_slice(&bytes)
        .map_err(|_| ApiError::BadRequest("invalid preferences fields".into()))?;
    if !valid(&preferences) {
        return Err(ApiError::BadRequest(
            "invalid preferences limits or schema".into(),
        ));
    }
    // Keep ownership through commit after HTTP cancellation. No timers/actions.
    tokio::spawn(async move {
        let raw = load(&state, user).await?;
        let current = decode(&raw)?;
        if expected != current.version {
            return Ok(StatusCode::PRECONDITION_FAILED.into_response());
        }
        let preferences = merge_preferences(preferences, current.preferences)?;
        let next = Saved {
            version: current
                .version
                .checked_add(1)
                .ok_or_else(|| ServiceError::backend("Sports revision exhausted"))?,
            preferences,
        };
        let replacement = HashMap::from([(
            "record".into(),
            Some(serde_json::to_string(&next).map_err(|_| corrupt())?),
        )]);
        if !state
            .display_preferences
            .compare_exchange_custom_item_display_preferences(
                user,
                ITEM,
                CLIENT,
                &raw,
                &replacement,
            )
            .await?
        {
            return Ok(StatusCode::PRECONDITION_FAILED.into_response());
        }
        Ok(saved_response(next))
    })
    .await
    .map_err(|_| ServiceError::backend("Sports write task failed"))?
}
fn listing_kind(
    start: Option<DateTime<Utc>>,
    end: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> &'static str {
    match (start, end) {
        (Some(start), Some(end)) if end > start && start <= now && now < end => "ON_NOW",
        (Some(start), Some(end)) if end > start && start > now => "UPCOMING",
        _ => "UNKNOWN",
    }
}
async fn home(
    State(state): State<AppState>,
    RequireLiveTvAccess(auth): RequireLiveTvAccess,
    Query(_): Query<NoSelection>,
) -> Result<Response, ApiError> {
    let user = viewer(&auth)?;
    let preferences = decode(&load(&state, user).await?)?.preferences;
    let now = Utc::now();
    let mut feed = Home {
        schema: 1,
        sports_only: preferences.sports_only,
        games: vec![],
        local_broadcasts: vec![],
        presentation_only: true,
        providers: vec![],
    };
    if let Some(manager) = &state.live_tv {
        // Query the present first. A busy day of finished events used to
        // consume the entire page before the first current broadcast.
        const LIMIT: i32 = 400;
        let current = InternalItemsQuery {
            user: auth.user.clone(),
            is_sports: Some(true),
            min_end_date: Some(now),
            max_start_date: Some(now),
            limit: Some(LIMIT),
            enable_total_record_count: false,
            order_by: vec![(
                ferrofin_model::live_tv::ItemSortBy::StartDate,
                ferrofin_model::dto::SortOrder::Ascending,
            )],
            ..Default::default()
        };
        let options = DtoOptions {
            fields: vec![ferrofin_model::querying::ItemFields::ChannelInfo],
            ..Default::default()
        };
        let mut programs = manager.get_programs(&current, &options).await?.items;
        let remaining = LIMIT.saturating_sub(i32::try_from(programs.len()).unwrap_or(LIMIT));
        if remaining > 0 {
            let future = InternalItemsQuery {
                min_start_date: Some(now),
                max_start_date: Some(now + chrono::Duration::days(7)),
                min_end_date: None,
                limit: Some(remaining),
                ..current
            };
            programs.extend(manager.get_programs(&future, &options).await?.items);
        }
        let signals = signal::Signals::current(now.timestamp()).await;
        let mut seen = std::collections::HashSet::new();
        // This cache lasts one response for one viewer. Tune and DVR requests
        // still perform their own current authorization.
        let mut visible = HashMap::new();
        for program in programs {
            if program.is_sports != Some(true)
                || program.id.is_nil()
                || program.end_date.is_some_and(|end| end <= now)
                || !seen.insert(program.id)
            {
                continue;
            }
            let Some(channel) = program.channel_id.filter(|id| !id.is_nil()) else {
                continue;
            };
            let allowed = match visible.get(&channel) {
                Some(&allowed) => allowed,
                None => {
                    let allowed = state
                        .library
                        .get_item_by_id_for_user(channel, auth.user.as_deref())
                        .await?
                        .is_some();
                    visible.insert(channel, allowed);
                    allowed
                }
            };
            if !allowed
                || state
                    .library
                    .get_item_by_id_for_user(program.id, auth.user.as_deref())
                    .await?
                    .is_none()
            {
                continue;
            }
            let verified_until = signals.valid_until(&program);
            let signal_state = SignalState::from_labels(
                [
                    program.channel_name.as_deref(),
                    program.name.as_deref(),
                    program.episode_title.as_deref(),
                ]
                .into_iter()
                .flatten(),
            );
            let kind = listing_kind(program.start_date, program.end_date, now);
            // Earlier clients tune ON_NOW automatically. Keep schedule details
            // while withholding that action for pending or unavailable channels.
            let kind = if kind == "ON_NOW" && signal_state.is_some() {
                "UNKNOWN"
            } else {
                kind
            };
            feed.local_broadcasts.push(LocalBroadcast {
                kind,
                signal_state,
                item_id: program.id.to_string(),
                channel_id: channel.to_string(),
                channel_name: program.channel_name,
                native_title: program.name,
                native_start: program.start_date.map(|date| date.to_rfc3339()),
                native_end: program.end_date.map(|date| date.to_rfc3339()),
                provenance: "local_guide",
                playback_verified: verified_until.is_some(),
                verified_until,
                coverage: bluefin_catalog::sports::connected_guide_evidence(
                    program.id.to_string(),
                    channel.to_string(),
                ),
            });
        }
    }
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(feed)).into_response())
}
/// Mount Sports alongside the normal authenticated API.
pub fn register(router: Router<AppState>) -> Router<AppState> {
    feed::register(
        router
            .route("/sports/api/v1/preferences", get(preferences).put(save))
            .route("/sports/api/v1/home", get(home)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use bluefin_catalog::sports::discovery::FollowTarget;

    fn team_target(competition_id: &str, participant_id: &str) -> FollowTarget {
        FollowTarget {
            competition_id: competition_id.into(),
            participant_kind: "team".into(),
            participant_id: participant_id.into(),
        }
    }

    fn opaque_teams(count: usize) -> Preferences {
        Preferences {
            teams: (1..=count).map(|id| id.to_string()).collect(),
            ..Preferences::default()
        }
    }

    #[test]
    fn preferences_limit_the_canonical_union_without_aliasing_opaque_selectors() {
        let mut preferences = opaque_teams(255);
        preferences.teams.insert("espn:nfl:1".into());
        let nfl = team_target("espn:football:nfl", "1");
        preferences.follow_targets = Some(vec![nfl.clone()]);
        assert!(valid(&preferences));

        preferences
            .follow_targets
            .as_mut()
            .unwrap()
            .push(team_target("espn:basketball:nba", "1"));
        assert!(!valid(&preferences));

        preferences.teams.remove("espn:nfl:1");
        assert!(!valid(&preferences));
        preferences.teams.remove("255");
        assert!(valid(&preferences));
        preferences.follow_targets = Some(vec![nfl.clone(), nfl]);
        assert!(!valid(&preferences));
        preferences.follow_targets = Some(vec![team_target("nfl", "1")]);
        assert!(!valid(&preferences));
    }

    #[test]
    fn omitted_follow_targets_preserve_stored_targets_and_recheck_the_union() {
        let stored = Preferences {
            follow_targets: Some(vec![team_target("espn:football:nfl", "1")]),
            ..Preferences::default()
        };
        let incoming = opaque_teams(255);
        let wire = serde_json::to_value(&incoming).unwrap();
        assert!(wire.get("followTargets").is_none() && valid_counts(&wire));
        let decoded = serde_json::from_value(wire).unwrap();
        let merged = merge_preferences(decoded, stored.clone()).unwrap();
        assert_eq!(merged.follow_targets, stored.follow_targets);
        assert_eq!(merged.teams, incoming.teams);

        let mut full = opaque_teams(256);
        assert!(valid(&full));
        assert!(matches!(
            merge_preferences(full.clone(), stored.clone()),
            Err(ApiError::BadRequest(_))
        ));

        full.follow_targets = Some(vec![]);
        let wire = serde_json::to_value(&full).unwrap();
        assert_eq!(wire["followTargets"], serde_json::json!([]));
        assert!(valid_counts(&wire));
        let decoded = serde_json::from_value(wire).unwrap();
        let merged = merge_preferences(decoded, stored).unwrap();
        assert_eq!(merged, full);
    }
}
