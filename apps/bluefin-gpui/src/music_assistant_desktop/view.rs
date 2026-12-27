use super::*;

struct View<'a> {
    panel: &'a Panel,
    focus: &'a FocusHandle,
    ink: u32,
    narrow: bool,
    cx: &'a Context<'a, Bluefin>,
}

fn line() -> gpui::Div {
    div().flex().items_center().gap_2().flex_wrap()
}

fn stack() -> gpui::Div {
    div().flex().flex_col().gap_2().min_w_0().flex_none()
}

impl Panel {
    pub(super) fn view(&self, focus: &FocusHandle, w: &Window, cx: &Context<Bluefin>) -> gpui::Div {
        let dark = matches!(
            w.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let (ink, paper) = if dark {
            (material::PAPER, NAVY)
        } else {
            (NAVY, material::PAPER)
        };
        let narrow = w.viewport_size().width < px(680.);
        let v = View {
            panel: self,
            focus,
            ink,
            narrow,
            cx,
        };
        let mut heading = stack().flex_1().child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_xl()
                .child("Music Assistant"),
        );
        if let Some(server) = &self.server {
            let name = if let Some(account) = &self.account {
                format!("{}  ·  {}", server.name, account.user)
            } else {
                server.name.clone()
            };
            heading = heading.child(div().text_sm().truncate().child(name));
        }
        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .child(heading)
            .child(v.button(
                if self.account.is_some() {
                    "Disconnect"
                } else {
                    "Close"
                },
                0,
                Event::Close,
                false,
            ));
        let body = if self.owner.is_none() {
            stack().child("Sign in to a Bluefin library before connecting Music Assistant.")
        } else if let Some(account) = &self.account {
            v.connected(account)
        } else {
            v.login()
        };
        let page = div()
            .flex()
            .flex_col()
            .gap_3()
            .size_full()
            .max_w(px(if self.account.is_some() { 1024. } else { 640. }))
            .child(header)
            .when(!self.status.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .rounded_lg()
                        .px_3()
                        .py_2()
                        .bg(rgba((PERIWINKLE << 8) | 45))
                        .child(self.status.clone()),
                )
            })
            .child(
                div()
                    .id("ma-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(body.pb_6()),
            );
        div()
            .track_focus(focus)
            .on_key_down(cx.listener(Bluefin::ma_key))
            .size_full()
            .overflow_hidden()
            .bg(rgb(paper))
            .text_color(rgb(ink))
            .flex()
            .justify_center()
            .p(px(if narrow { 12. } else { 24. }))
            .child(page)
    }
}

impl View<'_> {
    fn button(
        &self,
        label: &'static str,
        index: usize,
        event: Event,
        active: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let enabled = self.panel.job.is_none() || matches!(event, Event::Close | Event::Reset);
        let revision = self.panel.revision;
        div()
            .id((label, index))
            .rounded(px(17.))
            .min_h(px(36.))
            .px_3()
            .flex()
            .flex_none()
            .justify_center()
            .items_center()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .bg(rgba((self.ink << 8) | 18))
            .when(active, |d| {
                d.bg(rgb(self.ink)).text_color(rgb(if self.ink == NAVY {
                    material::PAPER
                } else {
                    NAVY
                }))
            })
            .when(!enabled, |d| d.opacity(0.5))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(|d| d.bg(rgba((PERIWINKLE << 8) | 96)).text_color(rgb(self.ink)))
                    .active(|d| d.opacity(0.66))
                    .on_click(
                        self.cx
                            .listener(move |app, _, _, cx| app.ma_event(revision, event, cx)),
                    )
            })
            .child(label)
    }

    fn field(&self, prompt: &'static str) -> gpui::Div {
        let p = self.panel;
        if p.editing() {
            Input::field(&p.input, self.focus, prompt, self.ink, self.cx)
        } else {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(p.input.read(self.cx).value.clone())
        }
    }

    fn login(&self) -> gpui::Div {
        let p = self.panel;
        let mut card = stack()
            .mt_4()
            .p_4()
            .rounded_xl()
            .gap_4()
            .bg(rgba((self.ink << 8) | 10));
        if let Some(server) = &p.server {
            let paste = if p.token.is_empty() {
                "Paste token"
            } else {
                "Replace token"
            };
            let token = line()
                .child(self.button(paste, 0, Event::Paste, false))
                .when(!p.token.is_empty(), |d| {
                    d.child("••••••••")
                        .child(self.button("Clear", 0, Event::Clear, false))
                });
            let actions = line()
                .child(self.button("Change server", 0, Event::Reset, false))
                .when(!p.token.is_empty(), |d| {
                    d.child(self.button("Connect", 0, Event::Submit, true))
                });
            let help = "In Music Assistant, open Settings → Profile. Create a long-lived access token and copy it here.";
            card = card
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Confirm your server"),
                )
                .child(server.address().to_owned())
                .child(help)
                .child(token)
                .child(actions);
        } else {
            let help = "Enter your Music Assistant HTTPS address to browse your library and control your players.";
            card = card
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Connect to your server"),
                )
                .child(help)
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(self.field("https://music.example.org"))
                        .child(self.button("Paste", 0, Event::Paste, false)),
                )
                .child(line().child(self.button("Check server", 0, Event::Submit, true)));
        }
        card.child(div().text_sm().opacity(0.75).child(
            "Bluefin uses the token only while this panel is open. Closing the panel disconnects Music Assistant.",
        ))
    }

    fn connected(&self, account: &Account) -> gpui::Div {
        let p = self.panel;
        let mut body = stack().gap_3().child(
            div()
                .text_sm()
                .opacity(0.75)
                .truncate()
                .child(account.server.address().to_owned()),
        );
        let mut tabs = line();
        for (tab, label, enabled) in [
            (Tab::Players, "Players", true),
            (Tab::Songs, "Songs", true),
            (
                Tab::Favorites,
                "Favorites",
                account.supports(Command::Favorites),
            ),
            (Tab::Playlists, "Playlists", account.can_import()),
            (Tab::Queue, "Queue", p.player.is_some()),
        ] {
            if enabled {
                tabs = tabs.child(self.button(label, 0, Event::Show(tab, 0), p.tab == tab));
            }
        }
        body = body.child(tabs);
        if let Some(player) = &p.player {
            let mut card = stack()
                .rounded_xl()
                .p_3()
                .bg(rgba((PERIWINKLE << 8) | 32))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(player.name.clone()),
                        )
                        .child(self.button("Refresh", 0, Event::Refresh, false)),
                );
            if let Some(now) = &p.now {
                card = card.child(
                    div()
                        .truncate()
                        .child(format!("{}  ·  {}", now.state, now.current)),
                );
                let mut controls = line();
                for (op, label) in Command::CONTROLS {
                    if now.active && account.supports(op) {
                        controls = controls.child(self.button(label, 0, Event::Control(op), false));
                    }
                }
                if let Some(level) = now.volume {
                    controls = controls.child(div().text_sm().child(format!("Volume {level}%")));
                    for (op, label) in [(Command::Down, "−"), (Command::Up, "+")] {
                        if account.supports(op) {
                            controls =
                                controls.child(self.button(label, 0, Event::Control(op), false));
                        }
                    }
                }
                card = card.child(controls);
            }
            body = body.child(card);
        }
        match p.tab {
            Tab::Players => {
                if !account.supports(Command::Queue) || !account.supports(Command::Items) {
                    return body.child("This server does not support queue control. You can still browse the library.");
                }
                if p.players.is_empty() && p.job.is_none() {
                    return body.child("No available players. Check Music Assistant and select Players to refresh.");
                }
                for (i, player) in p.players.iter().enumerate() {
                    body = body.child(self.row(
                        player.name.clone(),
                        None,
                        self.button("Choose", i, Event::Select(i), false),
                    ));
                }
            }
            Tab::Songs | Tab::Favorites => {
                if p.tab == Tab::Songs && account.supports(Command::Search) {
                    body = body.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(self.field("Search library"))
                            .when(!p.input.read(self.cx).value.is_empty(), |d| {
                                d.child(self.button("Clear", 0, Event::Clear, false))
                            })
                            .child(self.button("Search", 0, Event::Submit, true)),
                    );
                }
                if p.player.is_none() {
                    body = body.child(
                        div()
                            .text_sm()
                            .child("Choose a player in Players to play songs."),
                    );
                }
                if let Some(page) = &p.songs {
                    if page.rows.is_empty() {
                        body = body.child("No songs found.");
                    }
                    for (i, song) in page.rows.iter().enumerate() {
                        let mut actions = line();
                        let favorite = if song.favorite {
                            Command::Unlike
                        } else {
                            Command::Like
                        };
                        if account.supports(favorite) {
                            actions = actions.child(self.button(
                                if song.favorite {
                                    "Unfavorite"
                                } else {
                                    "Favorite"
                                },
                                i,
                                Event::Favorite(i),
                                false,
                            ));
                        }
                        if p.now.is_some() && account.supports(Command::Media) && song.available {
                            for (label, mode) in [
                                ("Play", Mode::Play),
                                ("Play next", Mode::Next),
                                ("Add", Mode::Add),
                            ] {
                                actions = actions.child(self.button(
                                    label,
                                    i,
                                    Event::Track(i, mode),
                                    false,
                                ));
                            }
                        } else if !song.available {
                            actions = actions.child(div().text_sm().child("Unavailable"));
                        }
                        body = body.child(self.row(
                            song.name.clone(),
                            Some(song.artist.clone()),
                            actions,
                        ));
                    }
                    body = body.child(self.pages(page.offset, page.more));
                }
            }
            Tab::Playlists => {
                let help = "Choose an authorized playlist with up to 200 entries. Bluefin matches song metadata with your library and lets you review the matches before saving.";
                body = body.child(div().text_sm().child(help));
                if let Some(page) = &p.lists {
                    if page.rows.is_empty() {
                        body = body.child("No playlists found.");
                    }
                    for (i, list) in page.rows.iter().enumerate() {
                        body = body.child(self.row(
                            list.name.clone(),
                            None,
                            self.button("Import to Bluefin", i, Event::Import(i), false),
                        ));
                    }
                    body = body.child(self.pages(page.offset, page.more));
                }
            }
            Tab::Queue => {
                if let Some(now) = &p.now {
                    if now.items.is_empty() {
                        body = body.child("Queue is empty.");
                    }
                    if now.items.len() == 50 {
                        body = body.child("Showing the first 50 queue items.");
                    }
                    for (i, entry) in now.items.iter().enumerate() {
                        let mut actions = line();
                        if entry.editable() {
                            for (op, label) in [
                                (Command::Jump, "Play"),
                                (Command::MoveNext, "Play next"),
                                (Command::Remove, "Remove"),
                            ] {
                                if account.supports(op) {
                                    actions = actions.child(self.button(
                                        label,
                                        i,
                                        Event::QueueItem(i, op),
                                        false,
                                    ));
                                }
                            }
                        }
                        body = body.child(self.row(
                            entry.title.clone(),
                            entry.current.then(|| "Current".into()),
                            actions,
                        ));
                    }
                }
            }
        }
        body
    }

    fn row(&self, name: String, detail: Option<String>, actions: impl IntoElement) -> gpui::Div {
        div()
            .flex()
            .flex_none()
            .gap_2()
            .py_2()
            .border_b_1()
            .border_color(rgba((self.ink << 8) | 22))
            .when(self.narrow, |d| d.flex_col())
            .when(!self.narrow, |d| d.items_center())
            .child(
                stack()
                    .gap_1()
                    .when(!self.narrow, |d| d.flex_1())
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                    .when_some(detail.filter(|v| !v.is_empty()), |d, v| {
                        d.child(div().truncate().text_sm().opacity(0.74).child(v))
                    }),
            )
            .child(actions)
    }

    fn pages(&self, offset: usize, more: bool) -> gpui::Div {
        let tab = self.panel.tab;
        line()
            .justify_center()
            .when(offset > 0, |d| {
                d.child(self.button(
                    "Previous page",
                    0,
                    Event::Show(tab, offset.saturating_sub(api::PAGE)),
                    false,
                ))
            })
            .when(offset > 0 || more, |d| {
                d.child(
                    div()
                        .text_sm()
                        .child(format!("Page {}", offset / api::PAGE + 1)),
                )
            })
            .when(more, |d| {
                d.child(self.button("Next page", 0, Event::Show(tab, offset + api::PAGE), false))
            })
    }
}
