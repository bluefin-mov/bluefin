//! Render only measured state. A shot marker stays at the reported play,
//! even when a more recent play has no location. Football has one axis.
use super::*;
use gpui::{Animation, AnimationExt, relative};
use std::time::Duration;

const FOOTBALL: &str = r#"<path d="M25 0V150M275 0V150M50 0V150M75 0V150M100 0V150M125 0V150M150 0V150M175 0V150M200 0V150M225 0V150M250 0V150"/><path stroke-dasharray="1 4" stroke-width="4" d="M25 54H275M25 96H275"/>"#;
const BASEBALL: &str = r#"<path d="M150 133 51 34 Q150 -26 249 34Z M150 133 202 81 150 29 98 81Z"/><circle cx="150" cy="81" r="8"/>"#;
const BASKETBALL: &str = r#"<path d="M150 0V150M0 52H58V98H0M300 52H242V98H300M0 9H30A68 68 0 0 1 30 141H0M300 9H270A68 68 0 0 0 270 141H300"/><circle cx="150" cy="75" r="19"/><circle cx="58" cy="75" r="18"/><circle cx="242" cy="75" r="18"/><circle cx="17" cy="75" r="4"/><circle cx="283" cy="75" r="4"/>"#;
const HOCKEY: &str = r#"<path d="M150 0V150M112 0V150M188 0V150M17 0V150M283 0V150M17 63A12 12 0 0 1 17 87M283 63A12 12 0 0 0 283 87"/><circle cx="150" cy="75" r="23"/><circle cx="47" cy="36" r="22"/><circle cx="47" cy="114" r="22"/><circle cx="253" cy="36" r="22"/><circle cx="253" cy="114" r="22"/>"#;
const SOCCER: &str = r#"<path d="M150 0V150M0 30H47V120H0M300 30H253V120H300M0 55H16V95H0M300 55H284V95H300M47 59A25 25 0 0 1 47 91M253 59A25 25 0 0 0 253 91"/><circle cx="150" cy="75" r="23"/>"#;

#[derive(Debug, PartialEq)]
enum Mark {
    Yard(u64, Option<u64>),
    Bases([Option<bool>; 3]),
    Point(f32, f32),
}

struct Field {
    lines: &'static str,
    grass: u32,
    caption: String,
    mark: Mark,
}

fn field(sport: &str, c: &Value) -> Option<Field> {
    let live = c["status"]["state"] == "in";
    let state = &c["state"];
    match sport {
        "football" if live => {
            let f = if c["football"].is_object() {
                &c["football"]
            } else {
                state
            };
            let yards = f["yardsToEndzone"].as_u64().filter(|n| *n <= 100)?;
            let first = &f["firstDown"];
            let line = first["yardsToEndzone"]
                .as_u64()
                .filter(|n| *n < yards && first["yardsToGain"].as_u64() == Some(yards - *n));
            let mut labels = vec![];
            let possession = f["possessionTeamId"]
                .as_str()
                .or_else(|| f["possessionParticipantId"].as_str());
            if let Some(id) = possession {
                let team = list(c, "participants").iter().find(|p| p["id"] == id)?;
                labels.push(text(team, "name").to_owned());
            }
            if let Some(d) = f["downAndDistance"].as_str() {
                labels.push(d.to_owned());
            }
            labels.push(format!("{yards} yd to goal →"));
            if let Some(line) = line {
                labels.push(format!("{} yd to first down", yards - line));
            }
            Some(Field {
                lines: FOOTBALL,
                grass: 0x225945,
                caption: labels.join("  ·  "),
                mark: Mark::Yard(yards, line),
            })
        }
        "baseball" if live => {
            let b = &c["reportedState"]["baseball"];
            let counts = if b.is_object() {
                if !b["playId"].is_string() || b["playId"] != c["latestPlay"]["id"] {
                    return None;
                }
                b
            } else {
                state
            };
            let bases = ["onFirst", "onSecond", "onThird"].map(|key| counts[key].as_bool());
            let mut labels = vec![];
            if let Some(n) = counts["inning"].as_u64() {
                labels.push(format!("{} {n}", text(counts, "half")));
            }
            for (key, label, max) in [("balls", "B", 4), ("strikes", "S", 3), ("outs", "Out", 3)] {
                if let Some(n) = counts[key].as_u64().filter(|n| *n <= max) {
                    labels.push(format!("{label} {n}"));
                }
            }
            if labels.is_empty() && bases.iter().all(Option::is_none) {
                return None;
            }
            if bases.iter().any(Option::is_none) {
                labels.push("Unmarked bases unknown".to_owned());
            }
            Some(Field {
                lines: BASEBALL,
                grass: 0x225945,
                caption: labels.join("  ·  "),
                mark: Mark::Bases(bases),
            })
        }
        "soccer" | "basketball" | "hockey" if live || c["status"]["state"] == "post" => {
            let (lines, grass) = match sport {
                "basketball" => (BASKETBALL, 0x8b502d),
                "hockey" => (HOCKEY, 0x355973),
                _ => (SOCCER, 0x225945),
            };
            let play = list(c, "plays")
                .iter()
                .rev()
                .find(|p| !p["location"].is_null())?;
            let [x, y] = list(play, "location") else {
                return None;
            };
            let x = x.as_u64().filter(|n| *n <= 1000)?;
            let y = y.as_u64().filter(|n| *n <= 1000)?;
            if x == 0 && y == 0 {
                return None;
            }
            let clock = text(play, "clock");
            let caption = format!("Last mapped play  ·  {clock}  {}", text(play, "text"));
            Some(Field {
                lines,
                grass,
                caption,
                mark: Mark::Point(x as f32 / 1000., y as f32 / 1000.),
            })
        }
        _ => None,
    }
}

fn dot(x: f32, y: f32, on: bool) -> gpui::Div {
    div()
        .absolute()
        .left(relative(x))
        .top(relative(y))
        .ml(px(-7.))
        .mt(px(-7.))
        .size(px(14.))
        .rounded_full()
        .border_2()
        .border_color(rgb(0xffffff))
        .bg(rgb(if on { 0xffab31 } else { NAVY }))
}

pub(super) fn render(sport: &str, c: &Value, reduced: bool) -> Option<gpui::Div> {
    let Field {
        lines,
        grass,
        caption,
        mark,
    } = field(sport, c)?;
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 150"><g fill="none" stroke="black" stroke-width="1.4">{lines}</g></svg>"#
    );
    let mut surface = div()
        .relative()
        .w_full()
        .max_w(px(456.))
        .aspect_ratio(2.)
        .flex_none()
        .rounded_lg()
        .bg(rgb(grass))
        .child(
            gpui::svg()
                .data(svg.as_bytes())
                .absolute()
                .inset_0()
                .size_full()
                .text_color(rgba(0xffffff99)),
        );
    let key = gpui::SharedString::from(format!(
        "field-{}-{}-{mark:?}",
        text(c, "id"),
        text(&c["latestPlay"], "id")
    ));
    let mut marker = div().absolute().inset_0();
    match mark {
        Mark::Point(x, y) => marker = marker.child(dot(x, y, true)),
        Mark::Bases(bases) => {
            for ((x, y), base) in [(202., 81.), (150., 29.), (98., 81.)]
                .into_iter()
                .zip(bases)
            {
                if let Some(on) = base {
                    marker = marker.child(dot(x / 300., y / 150., on));
                }
            }
        }
        Mark::Yard(yards, first) => {
            let line = |n: u64, color| {
                div()
                    .absolute()
                    .h_full()
                    .w(px(3.))
                    .ml(px(-1.5))
                    .left(relative((110. - n as f32) / 120.))
                    .bg(rgb(color))
            };
            marker = marker.child(line(yards, 0x6beaff));
            if let Some(gain) = first {
                marker = marker.child(line(gain, 0xffcd4e));
            }
        }
    }
    // Highlight a new observation once. Never interpolate a ball between two recorded shots.
    surface = if reduced {
        surface.child(marker)
    } else {
        surface.child(marker.with_animation(
            key,
            Animation::new(Duration::from_millis(450)),
            |m, t| m.opacity(0.35 + 0.65 * t),
        ))
    };
    Some(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap_2()
            .p_3()
            .child(surface)
            .child(div().text_sm().child(caption)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn last_reported_location_is_bounded_and_never_extrapolated() {
        let mut c = json!({"status":{"state":"in"},"plays":[{"text":"Shot","location":[279,401]},{"text":"Timeout"}]});
        for sport in ["soccer", "basketball", "hockey"] {
            let mapped = field(sport, &c).unwrap();
            assert_eq!(mapped.mark, Mark::Point(0.279, 0.401));
            assert!(mapped.caption.contains("Shot"));
        }
        for loc in [
            json!(null),
            json!([0, 0]),
            json!([0, 1001]),
            json!([-1, 45]),
            json!([2]),
        ] {
            c["plays"][0]["location"] = loc;
            assert!(field("soccer", &c).is_none());
        }
    }
    #[test]
    fn yard_line_and_base_occupancy_require_live_evidence() {
        let mut c = json!({"status":{"state":"in"},"state":{"yardsToEndzone":41,"firstDown":{"yardsToGain":9,"yardsToEndzone":32},"onFirst":false,"onThird":true}});
        assert_eq!(
            field("football", &c).unwrap().mark,
            Mark::Yard(41, Some(32))
        );
        assert_eq!(
            field("baseball", &c).unwrap().mark,
            Mark::Bases([Some(false), None, Some(true)])
        );
        c["state"]["firstDown"]["yardsToGain"] = json!(8);
        assert_eq!(field("football", &c).unwrap().mark, Mark::Yard(41, None));
        c["status"]["state"] = json!("post");
        assert!(field("football", &c).is_none() && field("baseball", &c).is_none());
    }
}
