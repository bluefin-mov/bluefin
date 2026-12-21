//! Hosted score data and independent, user-initiated publisher links.
//! Only the competition code goes to the shared cache.
use super::*;
pub(crate) const ROUNDS: &[(&str, &str)] = &[
    ("pl", "Premier League"),
    ("bl1", "Bundesliga"),
    ("bl2", "2. Bundesliga"),
    ("ffb1", "Women’s Bundesliga"),
    ("del", "DEL hockey"),
];
pub(super) const OFFICIAL: &[(&str, &str)] = &[
    ("NFL ↗", "https://www.nfl.com/scores/"),
    ("Watch NFL ↗", "https://www.nfl.com/ways-to-watch/"),
    ("NBA ↗", "https://www.nba.com/games"),
    ("NHL ↗", "https://www.nhl.com/scores"),
    ("MLB ↗", "https://www.mlb.com/scores"),
    ("WNBA ↗", "https://www.wnba.com/schedule"),
    ("NCAA ↗", "https://www.ncaa.com/scoreboard/football/fbs"),
    (
        "Men’s hoops ↗",
        "https://www.ncaa.com/scoreboard/basketball-men/d1",
    ),
    (
        "Women’s hoops ↗",
        "https://www.ncaa.com/scoreboard/basketball-women/d1",
    ),
    ("MLS ↗", "https://www.mlssoccer.com/schedule/"),
    (
        "Premier League ↗",
        "https://www.premierleague.com/en/matches",
    ),
];

fn pair(row: &Value, left: &str, right: &str) -> Option<String> {
    Some(format!("{}–{}", row[left].as_u64()?, row[right].as_u64()?))
}
pub(super) fn result(game: &Value) -> (String, Vec<String>) {
    let mut plays = Vec::new();
    let mut score = None;
    for event in list(game, "goals") {
        if let Some(points) = pair(event, "scoreTeam1", "scoreTeam2") {
            let minute = event["matchMinute"]
                .as_u64()
                .map(|m| format!("{m}′ · "))
                .unwrap_or_default();
            let player = text(event, "goalGetterName");
            let kind = if event["isOwnGoal"] == true {
                " (own goal)"
            } else if event["isPenalty"] == true {
                " (penalty)"
            } else {
                ""
            };
            plays.push(format!("{minute}{points}  {player}{kind}"));
            score = Some(points);
        }
    }
    let done = game["matchIsFinished"] == true;
    // Result type numbers differ by sport. Full-time results carry the highest order.
    if done {
        score = list(game, "matchResults")
            .iter()
            .max_by_key(|r| r["resultOrderID"].as_i64())
            .and_then(|r| pair(r, "pointsTeam1", "pointsTeam2"))
            .or(score);
    }
    let status = if done { " · Final" } else { "" };
    (
        format!(
            "{}  {}  {}{status}",
            text(&game["team1"], "teamName"),
            score.as_deref().unwrap_or("vs"),
            text(&game["team2"], "teamName")
        ),
        plays,
    )
}

impl Sports {
    pub(super) fn open_round(&mut self, code: &'static str) {
        self.switch(Page::new(json!({"operation":"openScores","league":code})));
        self.history.clear();
    }
    pub(super) fn round_tick(&mut self, cx: &mut Context<Bluefin>) {
        if !self.active {
            self.active = true;
            if self.page.operation() != "openScores" {
                self.open_round(ROUNDS[0].0)
            }
            self.load = true;
        }
        if self.timer.as_ref().is_some_and(|t| t.poll().is_some()) {
            self.timer = None;
            self.load = true;
        }
        if let Some((_, job)) = &self.pending
            && let Some(reply) = job.poll()
        {
            self.pending = None;
            self.failed = true;
            if let Ok(v) = reply
                && v["schema"] == 1
                && v["league"] == self.page.request["league"]
                && (1..=32).contains(&list(&v, "matches").len())
            {
                self.page.base = v;
                self.failed = false;
            }
        }
        if self.load {
            self.load = false;
            self.timer = None;
            if self.pending.is_none() {
                match host::sports(self.page.request.clone()) {
                    Ok(job) => self.pending = Some((false, job)),
                    Err(_) => self.failed = true,
                }
            }
        }
        if let Some((_, job)) = &mut self.pending {
            job.notify_on_completion(cx)
        } else if self.timer.is_none()
            && !self.failed
            && self.page.base["stale"] != true
            && self.page.base["active"] == true
        {
            #[cfg(target_family = "wasm")]
            {
                let mut timer = instance::run(async move {
                    host::delay(180_000).await;
                    Ok(())
                });
                timer.notify_on_completion(cx);
                self.timer = Some(timer);
            }
        }
    }
}
#[test]
fn goals_keep_the_reported_score_and_unknown_is_not_zero() {
    let mut v = json!({"team1":{"teamName":"Home"},"team2":{"teamName":"Away"}});
    assert_eq!(result(&v).0, "Home  vs  Away");
    v["goals"] = json!([{"scoreTeam1":1,"scoreTeam2":0,"goalGetterName":"A","matchMinute":12}]);
    assert_eq!(
        result(&v),
        ("Home  1–0  Away".into(), vec!["12′ · 1–0  A".to_string()])
    );
    v["matchIsFinished"] = json!(true);
    v["matchResults"] = json!([{"resultOrderID":2,"pointsTeam1":1,"pointsTeam2":1},{"resultOrderID":1,"pointsTeam1":1,"pointsTeam2":0}]);
    assert_eq!(result(&v).0, "Home  1–1  Away · Final");
}
