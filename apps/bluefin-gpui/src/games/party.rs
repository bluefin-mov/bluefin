//! Original social games. Every round is controlled by the shared screen.
use super::view::{MINT, MUTED, PANEL, WHITE, action, text};
use super::*;
use gpui::prelude::*;

const CAPTIONS: [&str; 12] = [
    "The worst name for a luxury submarine",
    "A suspicious item on a mermaid's shopping list",
    "The announcement nobody wants to hear on a spaceship",
    "A terrible new feature for a smart refrigerator",
    "The secret reason the lighthouse keeper quit",
    "A rejected slogan for a very slow taxi company",
    "The first rule of the underwater book club",
    "A useless superpower that would still be fun",
    "What your houseplants say when you leave",
    "The least convincing excuse for being late to the moon",
    "A surprising warning on a time machine",
    "The password the pirate keeps forgetting",
];
const CHOICES: [(&str, &str, &str); 12] = [
    (
        "Where would this group take a surprise holiday?",
        "A mountain cabin",
        "A tropical island",
    ),
    (
        "Which power would most people here choose?",
        "Talk to animals",
        "Speak every language",
    ),
    (
        "Which would this group give up for a week?",
        "Coffee",
        "The internet",
    ),
    (
        "What would most people order first?",
        "A savoury snack",
        "Something sweet",
    ),
    (
        "Which trip would the group book?",
        "A year into the future",
        "A year into the past",
    ),
    (
        "What would this group watch tonight?",
        "A mystery",
        "A comedy",
    ),
    (
        "Which would most people keep as a pet?",
        "A tiny dragon",
        "A giant friendly snail",
    ),
    (
        "What is this group's ideal Saturday?",
        "An adventure outside",
        "A quiet day at home",
    ),
    (
        "Which would the group try first?",
        "A flying bicycle",
        "An underwater train",
    ),
    (
        "Which chore would most people automate?",
        "Cooking",
        "Cleaning",
    ),
    ("What would most people pack first?", "A book", "Headphones"),
    (
        "Which would most people explore?",
        "The ocean floor",
        "Another planet",
    ),
];
pub(super) struct Party {
    state: room::PartyState,
    seed: usize,
    notice: String,
}
impl Party {
    pub(super) fn new(kind: usize, seed: u64) -> Self {
        Self {
            state: room::PartyState {
                kind: kind.min(1) as u8,
                epoch: 1,
                ..Default::default()
            },
            seed: seed as usize,
            notice: String::new(),
        }
    }
    pub(super) fn service(&self) -> room::Service {
        room::Service::Party
    }
    pub(super) fn tick(&mut self, room: Option<&room::Room>) {
        if let Some(room) = room {
            room.party_present(&self.state);
            self.state = room.party_snapshot();
        }
    }
    fn next_round(&mut self) {
        let p = &mut self.state;
        p.round += 1;
        p.texts = Default::default();
        p.votes = [0; 4];
        p.authors.clear();
        p.options.clear();
        let i = (self.seed % 12 + p.round as usize - 1) % 12;
        p.phase = if p.round > 5 {
            4
        } else if p.kind == 0 {
            1
        } else {
            2
        };
        p.prompt = if p.kind == 0 {
            CAPTIONS[i].into()
        } else {
            p.options = vec![CHOICES[i].1.into(), CHOICES[i].2.into()];
            CHOICES[i].0.into()
        };
    }
    pub(super) fn key(&mut self, key: &str, _cursor: &mut usize, room: Option<&room::Room>) {
        if !matches!(key, "enter" | "space") {
            return;
        }
        self.tick(room);
        let count = self.state.online.iter().filter(|&&v| v).count();
        self.notice.clear();
        match self.state.phase {
            0 => {
                if count < 2 {
                    self.notice = "Join at least two phones to start.".into();
                    return;
                }
                self.next_round()
            }
            1 => {
                let eligible: Vec<usize> = (0..4)
                    .filter(|&i| self.state.online[i] && !self.state.texts[i].is_empty())
                    .collect();
                if eligible.len() < 2 {
                    self.notice = "Wait for at least two captions before voting.".into();
                    return;
                }
                // Rotate display order every round so seat labels do not reveal authors.
                let shift = (self.seed % 4 + self.state.round as usize) % eligible.len();
                let authors: Vec<usize> = eligible
                    .iter()
                    .cycle()
                    .skip(shift)
                    .take(eligible.len())
                    .copied()
                    .collect();
                self.state.options = authors
                    .iter()
                    .map(|&i| self.state.texts[i].clone())
                    .collect();
                self.state.authors = authors;
                self.state.votes = [0; 4];
                self.state.phase = 2;
            }
            2 => {
                let votes: Vec<u8> = (0..4)
                    .filter(|&i| self.state.online[i])
                    .map(|i| self.state.votes[i])
                    .collect();
                if votes.iter().filter(|&&v| v > 0).count() < 2 {
                    self.notice = "Wait for at least two votes before revealing.".into();
                    return;
                }
                let mut counts = [0u16; 4];
                for &v in &votes {
                    if v > 0 {
                        counts[v as usize - 1] += 1
                    }
                }
                if self.state.kind == 0 {
                    for (slot, &author) in self.state.authors.iter().enumerate() {
                        self.state.scores[author] += counts[slot]
                    }
                } else {
                    let best = *counts.iter().max().unwrap();
                    for i in 0..4 {
                        let v = self.state.votes[i];
                        if self.state.online[i] && v > 0 && counts[v as usize - 1] == best {
                            self.state.scores[i] += 1
                        }
                    }
                }
                self.state.phase = 3;
            }
            3 => self.next_round(),
            _ => {
                self.state.scores = [0; 4];
                self.state.round = 0;
                self.state.phase = 0
            }
        }
        self.state.epoch = self.state.epoch.wrapping_add(1).max(1);
        self.tick(room);
    }
    pub(super) fn view(
        &self,
        width: f32,
        _height: f32,
        _cursor: usize,
        room: Option<&room::Room>,
        cx: &mut Context<Bluefin>,
    ) -> gpui::Div {
        let p = &self.state;
        let mut body = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .w(px((width - 36.).clamp(240., 800.)));
        if p.phase == 0 {
            body=body.child(text("Everyone plays on their own phone",24.,WHITE).text_center())
                .child(text(if p.kind==0 {"Write a funny answer, then vote for your favourite. Five rounds. Each vote earns its author a point."}else{"Pick the answer you think most people in this room will choose. Match the majority to earn a point. Ties reward both sides."},18.,MUTED).text_center())
                .child(text("1. Scan the QR code below.  2. Tap Join game.  3. Start when everyone is here.",17.,MINT).text_center());
        } else {
            body = body
                .child(text(format!("Round {} / 5", p.round.min(5)), 18., MINT))
                .child(
                    text(
                        if p.phase == 4 {
                            "Final scores".to_string()
                        } else {
                            p.prompt.clone()
                        },
                        26.,
                        WHITE,
                    )
                    .text_center(),
                );
            if p.phase == 1 {
                body = body.child(text(
                    "Write your caption on your phone. Keep it friendly.",
                    18.,
                    MUTED,
                ));
            }
            if p.phase == 2 || p.phase == 3 {
                for (i, option) in p.options.iter().enumerate() {
                    let votes = p.votes.iter().filter(|&&v| v == i as u8 + 1).count();
                    body =
                        body.child(div().w_full().rounded_lg().p_3().bg(rgb(PANEL)).child(text(
                            format!(
                                "{}   {}{}",
                                (b'A' + i as u8) as char,
                                option,
                                if p.phase == 3 {
                                    format!("    ·    {votes} votes")
                                } else {
                                    String::new()
                                }
                            ),
                            20.,
                            WHITE,
                        )));
                }
            }
        }
        if p.phase != 0 {
            let waiting = (0..4)
                .filter(|&i| {
                    p.online[i]
                        && if p.phase == 1 {
                            p.texts[i].is_empty()
                        } else {
                            p.votes[i] == 0
                        }
                })
                .count();
            body = body.child(
                text(
                    if matches!(p.phase, 1 | 2) {
                        format!(
                            "Waiting for {waiting} phone{}",
                            if waiting == 1 { "" } else { "s" }
                        )
                    } else {
                        (0..4)
                            .map(|i| format!("Player {}  {}", i + 1, p.scores[i]))
                            .collect::<Vec<_>>()
                            .join("    ")
                    },
                    17.,
                    MINT,
                )
                .text_center(),
            );
        }
        if !self.notice.is_empty() {
            body = body.child(text(self.notice.clone(), 16., 0xffaf81));
        }
        body = body.child(action(
            "party-next",
            match p.phase {
                0 => "Start game",
                1 => "Open voting",
                2 => "Reveal results",
                3 => "Next round",
                _ => "Play again",
            },
            true,
            "enter",
            cx,
        ));
        if let Some(room) = room {
            body = body.child(text(room.label(), 16., MUTED));
            if let Some(qr) = &room.qr {
                body = body.child(
                    gpui::img(qr.clone())
                        .size(px(if p.phase == 0 { 200. } else { 120. }))
                        .bg(gpui::white())
                        .rounded_lg(),
                );
            }
        } else {
            body=body.child(text("Host this party on your TV, computer or bluefin.mov. Each player joins with a phone.",17.,MUTED).text_center());
        }
        body
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn majority_ties_reward_both_sides() {
        let mut p = Party::new(1, 3);
        p.state.online = [true; 4];
        p.key("enter", &mut 0, None);
        p.state.votes = [1, 1, 2, 2];
        p.key("enter", &mut 0, None);
        assert_eq!(p.state.scores, [1; 4]);
        assert_eq!(p.state.phase, 3);
    }
    #[test]
    fn captions_require_two_and_votes_score_authors() {
        let mut p = Party::new(0, 3);
        p.key("enter", &mut 0, None);
        assert_eq!(p.state.phase, 0);
        p.state.online = [true, true, false, false];
        p.key("enter", &mut 0, None);
        p.state.texts = [
            "first".into(),
            "second".into(),
            String::new(),
            String::new(),
        ];
        p.key("enter", &mut 0, None);
        let a = p.state.authors[0];
        let b = p.state.authors[1];
        p.state.votes[a] = 2;
        p.state.votes[b] = 1;
        p.key("enter", &mut 0, None);
        assert_eq!(p.state.scores[a], 1);
        assert_eq!(p.state.scores[b], 1);
    }
}
