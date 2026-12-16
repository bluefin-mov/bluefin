//! The same provider operations and identities are used on native and web.
//! Keep an exact cursor chain for the current selection, never an offset guessed by the UI.
use super::*;
use bluefin_catalog::sports::{discovery, prepare};
use std::collections::HashSet;

pub(super) const DIRECTORY: &str = "publicSportsDirectory";
pub(super) const INFO: &str = "publicSportsCompetitionInfo";
pub(super) const BOARD: &str = "publicSportsCompetition";
pub(super) const EVENT: &str = "publicSportsEventContests";
pub(super) const CONTEST: &str = "publicSportsContest";

pub(super) fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

pub(super) fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}

pub(super) fn directory(sport: Option<&str>) -> Value {
    let mut request = json!({"operation":DIRECTORY});
    if let Some(sport) = sport {
        request["sport"] = json!(sport);
    }
    request
}

pub(super) fn board(id: &str, day: NaiveDate) -> Value {
    json!({"operation":BOARD, "competitionId":id, "date":day.to_string()})
}

pub(super) fn event(board: &Value, id: &str) -> Value {
    json!({"operation":EVENT, "competitionId":board["competitionId"], "date":board["date"], "eventId":id})
}

pub(super) fn contest(event: &Value, row: &Value) -> Value {
    let mut input = json!({"operation":CONTEST, "competitionId":event["competitionId"],
        "date":event["date"], "eventId":event["eventId"], "contestId":row["id"]});
    if matches!(text(row, "kind"), "teamMatch" | "athleteMatch") {
        // The shared adapter returns home then away for teams, provider order for athletes.
        input["participantIds"] = json!(
            list(row, "participants")
                .iter()
                .map(|p| &p["id"])
                .collect::<Vec<_>>()
        );
    }
    input
}

fn page_rows<'a>(op: &str, value: &'a Value) -> Option<&'a Vec<Value>> {
    match op {
        DIRECTORY => &value["items"],
        BOARD => &value["events"],
        EVENT => &value["contests"],
        _ => &value["contest"]["participants"],
    }
    .as_array()
}

pub(super) fn matches_selection(input: &Value, v: &Value) -> bool {
    let Ok(expected) = prepare(input) else {
        return false;
    };
    if v["provider"] != "ESPN"
        || v["schema"] != 1
        || v["sourceUrl"] != expected["url"]
        || v["stale"] != false
        || DateTime::parse_from_rfc3339(text(v, "fetchedAt")).is_err()
        || !matches!(
            text(v, "availability"),
            "ready" | "empty" | "unsupported" | "partial"
        )
    {
        return false;
    }
    let op = text(input, "operation");
    if op == DIRECTORY {
        if v["sport"] != input["sport"]
            || v["kind"]
                != if input["sport"].is_null() {
                    "sports"
                } else {
                    "competitions"
                }
        {
            return false;
        }
    } else {
        let Ok(key) = CompetitionKey::parse(text(input, "competitionId")) else {
            return false;
        };
        if v["competition"]["id"] != input["competitionId"]
            || v["date"] != input["date"]
            || v["competition"]["sport"] != key.sport
            || v["competition"]["slug"] != key.slug
        {
            return false;
        }
    }
    if op == INFO {
        return v["competition"]["name"].is_string();
    }
    if matches!(op, EVENT | CONTEST) && v["event"]["id"] != input["eventId"] {
        return false;
    }
    let Some(rows) = page_rows(op, v) else {
        return false;
    };
    let mut ids = HashSet::new();
    if rows.len() > discovery::PAGE_SIZE
        || rows.iter().any(|r| {
            let id = text(r, "id");
            id.is_empty() || !ids.insert(id)
        })
    {
        return false;
    }
    if op == DIRECTORY {
        return rows.iter().all(|r| {
            if input["sport"].is_null() {
                r["id"] == format!("espn:{}", text(r, "sport"))
                    && prepare(&directory(Some(text(r, "sport")))).is_ok()
            } else {
                CompetitionKey::parse(text(r, "id"))
                    .is_ok_and(|k| k.id() == r["id"] && k.sport == input["sport"])
            }
        });
    }
    if op != CONTEST {
        return true;
    }
    let c = &v["contest"];
    if c["id"] != input["contestId"]
        || v["identity"]["providerId"] != "espn"
        || ["competitionId", "eventId", "contestId", "participantIds"]
            .iter()
            .any(|key| v["identity"][*key] != input[*key])
        || (input["detail"] == true) != (c["detailCapabilities"]["source"] == "summary")
    {
        return false;
    }
    if matches!(text(c, "kind"), "teamMatch" | "athleteMatch") {
        if rows.len() != 2 || input["participantIds"] != json!([rows[0]["id"], rows[1]["id"]]) {
            return false;
        }
        if c["kind"] == "teamMatch" && (rows[0]["side"] != "home" || rows[1]["side"] != "away") {
            return false;
        }
    } else if !input["participantIds"].is_null() {
        return false;
    }
    let plays = list(c, "plays");
    plays.len() <= 1000 && plays.last().unwrap_or(&Value::Null) == &c["latestPlay"]
}

fn phase(c: &Value) -> u8 {
    match text(&c["status"], "state") {
        "pre" => 1,
        "in" => 2,
        "post" => 3,
        _ => 0,
    }
}

pub(super) fn current_enough(old: &Value, new: &Value) -> bool {
    let stamp = |v: &Value| DateTime::parse_from_rfc3339(text(v, "fetchedAt")).ok();
    stamp(new) >= stamp(old) && phase(&new["contest"]) >= phase(&old["contest"])
}

pub(super) fn refresh_interval(v: &Value, error: bool) -> Option<u64> {
    if error {
        return Some(45);
    }
    let statuses = list(v, "events")
        .iter()
        .chain(list(v, "contests"))
        .chain(v.get("contest"));
    if statuses.clone().any(|v| phase(v) == 2) {
        return Some(15);
    }
    if statuses.clone().all(|v| phase(v) == 3) && statuses.count() > 0 {
        return None;
    }
    let today = Local::now().date_naive();
    let date = text(v, "date").parse::<NaiveDate>().ok()?;
    (date == today || date.succ_opt() == Some(today)).then_some(60)
}
