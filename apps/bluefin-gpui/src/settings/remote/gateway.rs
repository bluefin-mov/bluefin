//! No navigation capability comes from an invitation, URL parameter or library.
//! A new review invalidates the previous one even if the new input is invalid.
use url::{Host, Url};

#[derive(Default)]
pub(super) struct Review {
    ticket: u32,
    pending: Option<Desktop>,
}

struct Desktop {
    link: Url,
}

impl Desktop {
    fn parse(value: &str, local: &str) -> Option<Self> {
        if value.len() > 512 || !value.is_ascii() || local.is_empty() {
            return None;
        }
        let link = Url::parse(value).ok()?;
        let Host::Domain(host) = link.host()? else {
            return None;
        };
        if link.as_str() != value
            || link.scheme() != "https"
            || host == local.trim_end_matches('.')
            || host.ends_with(".localhost")
            || !host.contains('.')
            || host.len() > 253
            || !host.split('.').all(valid_label)
            || link.port() == Some(0)
            || !link.username().is_empty()
            || link.password().is_some()
            || link.path() != "/stream.html"
            || link.fragment().is_some()
        {
            return None;
        }
        let (computer, app) = link
            .query()?
            .strip_prefix("hostId=")?
            .split_once("&appId=")?;
        if ![computer, app]
            .iter()
            .all(|s| s.parse::<u32>().is_ok_and(|n| n.to_string() == *s))
        {
            return None;
        }
        Some(Self { link })
    }
}

fn valid_label(label: &str) -> bool {
    (1..=63).contains(&label.len())
        && !label.starts_with('-')
        && !label.ends_with('-')
        && !label.starts_with("xn--")
        && label
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

impl Review {
    pub(super) fn begin(&mut self, value: &str, local: &str) -> Option<(u32, String)> {
        // Clear first so cancellation, a bad link or exhaustion leaves no grant.
        self.pending = None;
        let desktop = Desktop::parse(value, local)?;
        let ticket = self.ticket.checked_add(1)?;
        let origin = desktop.link.origin().ascii_serialization();
        self.ticket = ticket;
        self.pending = Some(desktop);
        Some((ticket, origin))
    }

    // Consume on every attempt. A stale UI callback must not launch a different
    // computer or app at the same origin, even after cancellation and re-review.
    pub(super) fn connect(&mut self, ticket: u32, approved: &str) -> Option<String> {
        let desktop = self.pending.take()?;
        (ticket == self.ticket && desktop.link.origin().ascii_serialization() == approved)
            .then(|| desktop.link.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HOME: &str = "bluefin.example";
    const DESK: &str = "https://desk.home.arpa:8443";
    const LINK: &str = "https://desk.home.arpa:8443/stream.html?hostId=4294967295&appId=0";

    #[test]
    fn review_is_single_use_and_bound_to_the_displayed_origin() {
        let mut pending = Review::default();
        assert_eq!(pending.connect(1, DESK), None);
        assert_eq!(pending.begin(LINK, HOME), Some((1, DESK.to_owned())));
        assert_eq!(pending.connect(1, "https://desk.home.arpa"), None);
        assert_eq!(pending.connect(1, DESK), None);
        let (ticket, origin) = pending.begin(LINK, HOME).unwrap();
        assert_eq!(pending.connect(ticket, &origin).as_deref(), Some(LINK));
        assert_eq!(pending.connect(ticket, &origin), None);
    }

    #[test]
    fn stale_approval_cannot_launch_a_replacement_at_the_same_origin() {
        let mut pending = Review::default();
        let (old, origin) = pending.begin(LINK, HOME).unwrap();
        let other = LINK.replace("appId=0", "appId=1");
        let (new, _) = pending.begin(&other, HOME).unwrap();
        assert_ne!(old, new);
        assert!(pending.connect(old, &origin).is_none());
        assert!(pending.connect(new, DESK).is_none());
        let (before_cancel, _) = pending.begin(LINK, HOME).unwrap();
        assert!(pending.begin("", HOME).is_none());
        let (after_cancel, _) = pending.begin(LINK, HOME).unwrap();
        assert_ne!(before_cancel, after_cancel);
        assert!(pending.connect(before_cancel, DESK).is_none());
    }

    #[test]
    fn exhausting_tickets_revokes_instead_of_wrapping() {
        let mut pending = Review {
            ticket: u32::MAX - 1,
            pending: None,
        };
        let (last, _) = pending.begin(LINK, HOME).unwrap();
        assert_eq!(last, u32::MAX);
        assert!(pending.begin(LINK, HOME).is_none());
        assert!(pending.connect(last, DESK).is_none());
        assert!(pending.begin(LINK, HOME).is_none());
    }

    #[test]
    fn malformed_or_replaced_links_revoke_the_previous_grant() {
        let mut pending = Review::default();
        for bad in [
            "",
            "http://desk.home.arpa",
            "https://desk.home.arpa:0",
            "https://user@desk.test",
            "https://user:pass@desk.test",
            "https://bluefin.example:9443",
            "https://127.0.0.1",
            "https://[::1]",
            "https://desk.test.",
            "https://a.localhost",
            "https://desk..test",
            "https://xn--bcher-kva.test",
            "https://de_sk.test",
            "https://a.test/..",
            "https://desk.test:443",
            "https://demo.test\\@desk.test",
            "https://UPPER.test",
        ] {
            let (ticket, _) = pending.begin(LINK, HOME).unwrap();
            assert_eq!(pending.begin(&LINK.replace(DESK, bad), HOME), None, "{bad}");
            assert_eq!(pending.connect(ticket, DESK), None);
        }
        for bad in ["#fragment", "&token=secret", "&hostId=2", " ", "\n", "0"] {
            assert!(pending.begin(&format!("{LINK}{bad}"), HOME).is_none());
        }
        for bad in ["1.0", "4294967296", "+1", "-1", "01", "1%20", ""] {
            assert!(
                pending
                    .begin(&LINK.replace("4294967295", bad), HOME)
                    .is_none()
            );
        }
        assert!(pending.begin(LINK, "desk.home.arpa.").is_none());
        assert!(pending.begin(LINK, "").is_none());
        let (ticket, _) = pending.begin(LINK, HOME).unwrap();
        assert!(pending.begin("", HOME).is_none());
        assert!(pending.connect(ticket, DESK).is_none());
    }
}
