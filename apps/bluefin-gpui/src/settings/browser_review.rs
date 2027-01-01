//! A foreground decision belongs to one linked peer and one live request.
//! The native device owner retains the ledger, signing keys and channel.
use super::{Bluefin, DeviceAction, Op, Page, Row, Settings, Shelf, pairing::Pairing};
use bluefin_universal::{
    connect::{BrowserReview, LinkedPeer, View},
    desktop_device_links::label,
};
use gpui::{FontWeight, div, prelude::*, px};

#[derive(Clone, Copy)]
pub(super) enum Action {
    Start(LinkedPeer),
    Approve(LinkedPeer, [u8; 32]),
}

fn fingerprint(id: &[u8; 32]) -> String {
    id[..6].iter().map(|byte| format!("{byte:02x}")).collect()
}

fn can_start(pairing: &Pairing) -> bool {
    let view = &pairing.view;
    !pairing.preparing
        && !view.busy
        && !view.pending
        && !view.issuing
        && view.browser_review.is_none()
}

pub(super) fn linked_devices(pairing: &Pairing, rows: &mut Vec<Row>) {
    for (index, peer) in pairing.view.linked_peers.iter().enumerate() {
        let name = format!(
            "{} · {}",
            label(peer),
            fingerprint(&peer.certificate_sha256)
        );
        let mut row = if can_start(pairing) {
            Row::action("Review browser", &name, Op::Browser(Action::Start(*peer)))
        } else {
            Row::text(&name, "Linked")
        };
        if index == 0 {
            row.section = Some("Linked devices");
        }
        rows.push(row);
    }
}

pub(super) struct Panel {
    peer: LinkedPeer,
    submitted: Option<[u8; 32]>,
}

impl Panel {
    fn current(&self, view: &View) -> Option<BrowserReview> {
        let (peer, review) = view.browser_review?;
        (self.submitted.is_none() && peer == self.peer && view.linked_peers.contains(&peer))
            .then_some(review)
    }

    pub(super) fn rows(&self, view: &View) -> Vec<Row> {
        let current = self.current(view);
        let back = if self.submitted.is_some() || (current.is_none() && !view.busy) {
            "Back to Connect"
        } else {
            "Cancel review"
        };
        let mut rows = vec![Row::action(back, "", Op::Back)];
        if let Some(BrowserReview::Requested { decision, .. }) = current {
            rows.push(Row::action(
                "Approve this browser",
                "Membership only",
                Op::Browser(Action::Approve(self.peer, decision)),
            ));
        }
        rows
    }

    fn message(&self, view: &View) -> String {
        if let Some(decision) = self.submitted {
            return if view.browser_receipt == Some((self.peer, decision)) {
                "Browser approved. Receipt sent. Check the browser for confirmation.".into()
            } else if view.busy {
                "Saving the signed change and sending the receipt…".into()
            } else {
                "Receipt unconfirmed. Request approval again from the same browser to retry safely."
                    .into()
            };
        }
        match self.current(view) {
            Some(review @ BrowserReview::Requested { .. }) => format!(
                "{}\nApprove only if you just requested membership from this browser.",
                review.context().unwrap_or_default(),
            ),
            Some(BrowserReview::Waiting) =>
                "On the linked browser, choose Request browser approval for this computer. Keep both screens open.".into(),
            Some(BrowserReview::Starting) => "Checking this computer’s administrator identity…".into(),
            None if view.busy => "Opening browser review…".into(),
            None if !view.message.is_empty() => view.message.clone(),
            None => "Review closed. Start a new review and request approval again.".into(),
        }
    }

    pub(super) fn summary(&self, view: &View) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .w_full()
            .min_w_0()
            .px_4()
            .py_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label(&self.peer)),
            )
            .child(div().text_sm().child(format!(
                "Linked device fingerprint · {}",
                fingerprint(&self.peer.certificate_sha256)
            )))
            .child(div().line_height(px(23.)).child(self.message(view)))
            .child(div().text_sm().line_height(px(20.)).child(
                "Membership grants no library access, Remote control or administrator rights.",
            ))
    }
}

impl Settings {
    pub(super) fn dismiss_browser_review(&mut self) -> bool {
        let Some(panel) = self.browser_review.take() else {
            return false;
        };
        if panel.submitted.is_none() {
            self.pairing.dismiss_browser_review();
        }
        true
    }

    fn browser_command(&self, action: Action) -> Option<(DeviceAction, Panel)> {
        let view = &self.pairing.view;
        let (peer, submitted, command) = match action {
            Action::Start(peer)
                if self.browser_review.is_none()
                    && can_start(&self.pairing)
                    && view.linked_peers.contains(&peer) =>
            {
                (peer, None, DeviceAction::ReviewBrowser(peer))
            }
            Action::Approve(peer, decision) => {
                let panel = self.browser_review.as_ref()?;
                if panel.peer != peer || panel.current(view)?.decision()? != decision {
                    return None;
                }
                (
                    peer,
                    Some(decision),
                    DeviceAction::ApproveBrowser(peer, decision),
                )
            }
            _ => return None,
        };
        Some((command, Panel { peer, submitted }))
    }
}

impl Bluefin {
    pub(super) fn browser_action(&mut self, action: Action) {
        let settings = &mut self.settings;
        if self.shelf != Shelf::Settings || settings.page != Page::Pair {
            return;
        }
        let Some((command, next)) = settings.browser_command(action) else {
            return;
        };
        settings.pairing.action(command);
        if !settings.pairing.error.is_empty() {
            // A transient busy error must not stop status checks or retry a decision.
            settings.note = std::mem::take(&mut settings.pairing.error);
            return;
        }
        settings.browser_review = Some(next);
        self.selected = 0;
        self.reset_scroll();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(pin: u8) -> LinkedPeer {
        LinkedPeer {
            endpoint_id: [1; 32],
            certificate_sha256: [pin; 32],
        }
    }

    fn request() -> BrowserReview {
        BrowserReview::Requested {
            account: [5; 32],
            head: [6; 32],
            sequence: 7,
            device: [7; 32],
            installation: [9; 32],
            decision: [8; 32],
        }
    }

    fn open_review(settings: &mut Settings) {
        settings.page = Page::Pair;
        settings.pairing.view.linked_peers = vec![peer(2)];
        settings.pairing.view.browser_review = Some((peer(2), request()));
        settings.browser_review = Some(Panel {
            peer: peer(2),
            submitted: None,
        });
    }

    fn rows(settings: &Settings) -> Vec<Row> {
        settings.rows(false, false, false, Default::default())
    }

    #[test]
    fn paired_devices_offer_only_review_even_without_a_library() {
        let mut settings = Settings::default();
        settings.page = Page::Pair;
        settings.pairing.view.linked_peers = vec![peer(2), peer(3)];
        let choices = rows(&settings)
            .into_iter()
            .filter_map(|row| match row.op {
                Some(Op::Browser(Action::Start(peer))) => Some((peer, row.value)),
                Some(Op::Browser(Action::Approve(..)) | Op::ShareLinked(..)) => {
                    panic!("unexpected grant")
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].0, peer(2));
        assert_eq!(choices[1].0, peer(3));
        assert_ne!(choices[0].1, choices[1].1);
        assert!(matches!(
            settings.browser_command(Action::Start(peer(3))),
            Some((DeviceAction::ReviewBrowser(p), _)) if p == peer(3)
        ));
        for (busy, pending, issuing) in [
            (true, false, false),
            (false, true, false),
            (false, false, true),
        ] {
            settings.pairing.view.busy = busy;
            settings.pairing.view.pending = pending;
            settings.pairing.view.issuing = issuing;
            assert!(
                !rows(&settings)
                    .iter()
                    .any(|r| matches!(r.op, Some(Op::Browser(_))))
            );
        }
    }

    #[test]
    fn consent_binds_the_visible_peer_and_one_request_and_waits_for_its_receipt() {
        let mut settings = Settings::default();
        open_review(&mut settings);
        for snapshot in [
            None,
            Some((peer(2), BrowserReview::Starting)),
            Some((peer(2), BrowserReview::Waiting)),
            Some((peer(3), request())),
        ] {
            settings.pairing.view.browser_review = snapshot;
            let actions = rows(&settings);
            assert!(actions.len() == 1 && matches!(actions[0].op, Some(Op::Back)));
        }
        settings.pairing.view.browser_review = Some((peer(2), request()));
        let actions = rows(&settings);
        assert!(matches!(actions[0].op, Some(Op::Back)));
        assert!(
            matches!(actions[1].op, Some(Op::Browser(Action::Approve(p, id))) if p == peer(2) && id == [8;32])
        );
        assert_eq!(actions.len(), 2);
        let Some(Op::Browser(approve)) = actions[1].op else {
            unreachable!()
        };
        let (command, review) = settings.browser_command(approve).unwrap();
        assert!(
            matches!(command, DeviceAction::ApproveBrowser(p, id) if p == peer(2) && id == [8;32])
        );
        assert!(
            settings
                .browser_review
                .as_ref()
                .unwrap()
                .message(&settings.pairing.view)
                .starts_with(&request().context().unwrap())
        );
        settings.pairing.view.linked_peers.clear();
        assert!(settings.browser_command(approve).is_none());
        settings.pairing.view.linked_peers.push(peer(2));
        settings.browser_review = Some(review);
        assert!(settings.browser_command(approve).is_none());
        let review = settings.browser_review.as_ref().unwrap();
        let view = &mut settings.pairing.view;
        view.busy = true;
        assert_eq!(review.rows(view).len(), 1);
        assert!(review.message(view).contains("sending"));
        view.busy = false;
        view.browser_review = None;
        for receipt in [None, Some((peer(3), [8; 32])), Some((peer(2), [9; 32]))] {
            view.browser_receipt = receipt;
            assert!(review.message(view).contains("unconfirmed"));
        }
        view.browser_receipt = Some((peer(2), [8; 32]));
        assert!(review.message(view).contains("Receipt sent"));
        settings.leave();
        assert!(!settings.reviewing_browser() && settings.pairing.view.browser_receipt.is_none());
    }

    #[cfg(feature = "render-tests")]
    #[test]
    fn native_review_defaults_to_cancel_and_closes_on_escape_and_focus_loss() {
        let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
        let window = app
            .open_window(gpui::size(px(390.), px(520.)), |w, cx| {
                cx.new(|cx| {
                    let mut ui = Bluefin::new(w, cx);
                    ui.browse(Shelf::Settings);
                    ui.settings = Settings::default();
                    ui.selected = 0;
                    ui
                })
            })
            .unwrap();
        window
            .update(&mut app, |_, w, _| w.activate_window())
            .unwrap();
        app.run_until_parked();
        for reduced in [false, true] {
            window
                .update(&mut app, |ui, w, cx| {
                    assert!(w.is_window_active());
                    cx.set_reduce_motion(reduced);
                    open_review(&mut ui.settings);
                    ui.settings_op(Op::Browser(Action::Approve(peer(2), [9; 32])));
                    assert!(
                        ui.settings
                            .browser_review
                            .as_ref()
                            .unwrap()
                            .submitted
                            .is_none()
                    );
                    assert!(ui.settings.note.is_empty());
                })
                .unwrap();
            app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
            window
                .update(&mut app, |ui, _, _| {
                    assert_eq!(ui.settings.title(), "Browser membership");
                    assert_eq!(rows(&ui.settings)[ui.selected].label, "Cancel review");
                    ui.settings_key("down");
                    assert_eq!(
                        rows(&ui.settings)[ui.selected].label,
                        "Approve this browser"
                    );
                    ui.settings_key("escape");
                    assert!(!ui.settings.reviewing_browser() && ui.settings.page == Page::Pair);
                    ui.settings.leave();
                })
                .unwrap();
        }
        window
            .update(&mut app, |ui, _, _| open_review(&mut ui.settings))
            .unwrap();
        let second = app
            .open_window(gpui::size(px(390.), px(520.)), |w, cx| {
                cx.new(|cx| Bluefin::new(w, cx))
            })
            .unwrap();
        second
            .update(&mut app, |_, w, _| w.activate_window())
            .unwrap();
        app.run_until_parked();
        window
            .update(&mut app, |ui, w, _| {
                assert!(!w.is_window_active());
                assert!(!ui.settings.reviewing_browser());
                assert!(ui.settings.note.contains("foreground"));
            })
            .unwrap();
    }
}
