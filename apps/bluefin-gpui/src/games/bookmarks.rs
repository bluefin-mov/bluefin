//! Explicitly remembered source addresses. No source executes on profile restore.
use super::*;
use std::collections::BTreeSet;
#[derive(Default)]
pub(super) struct Bookmarks {
    pub(super) candidate: Option<String>,
    pub(super) links: Vec<String>,
    pub(super) automatic: BTreeSet<String>,
}
pub(super) fn address(raw: &str) -> Option<String> {
    if raw.len() > 2048
        || raw
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none())
    .then(|| url.to_string())
}
pub(super) fn label(raw: Option<&str>) -> String {
    let Some(url) = raw.and_then(|u| url::Url::parse(u).ok()) else {
        return String::new();
    };
    let name = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or_default();
    format!("{}  ·  {}", url.origin().ascii_serialization(), name)
}
impl Bookmarks {
    pub(super) fn load(value: &Value) -> Self {
        let mut saved = Self::default();
        if let Some(rows) = value.as_array() {
            for value in rows.iter().take(16) {
                let enabled = value.as_object().is_some_and(|m| {
                    m.len() == 2 && m.get("automatic") == Some(&Value::Bool(true))
                });
                let raw = if enabled {
                    value["address"].as_str()
                } else {
                    value.as_str()
                };
                if let Some(link) = raw.and_then(address) {
                    if !saved.links.contains(&link) {
                        if enabled && raw == Some(link.as_str()) {
                            saved.automatic.insert(link.clone());
                        }
                        saved.links.push(link)
                    }
                }
            }
        }
        saved
    }
    pub(super) fn save(&self) -> Value {
        Value::Array(
            self.links
                .iter()
                .map(|link| {
                    if self.automatic.contains(link) {
                        json!({"address":link,"automatic":true})
                    } else {
                        json!(link)
                    }
                })
                .collect(),
        )
    }
    pub(super) fn remember(&mut self) -> bool {
        let Some(link) = self.candidate.as_deref().and_then(address) else {
            return false;
        };
        if self.links.len() >= 16 || self.links.contains(&link) {
            return false;
        }
        self.links.push(link);
        true
    }
    pub(super) fn forget(&mut self, index: usize) -> bool {
        if index >= self.links.len() {
            return false;
        }
        self.automatic.remove(&self.links.remove(index));
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bookmarks_are_explicit_bounded_private_and_inert() {
        let mut state = Bookmarks::load(&json!([
            "https://source.example.org/games.bluefin-games",
            "https://user:password@source.example.org/games",
            "http://source.example.org/games",
            "https://source.example.org/games.bluefin-games"
        ]));
        assert_eq!(state.links.len(), 1);
        assert!(state.candidate.is_none());
        assert!(!state.remember());
        state.candidate = Some("https://other.example.org/games.bluefin-games".into());
        assert!(state.remember());
        assert!(!state.remember());
        assert_eq!(Bookmarks::load(&state.save()).links, state.links);
        assert!(!state.forget(5));
        assert!(state.forget(0));
        assert_eq!(state.links.len(), 1);
        assert!(address("https://source.example.org/?token=private").is_none());
        assert!(address("https://source.example.org/#private").is_none());
        state.links = vec!["https://source.example.org/games".into(); 16];
        assert!(!state.remember());
    }
}
