use super::*;
use gpui::AnimationExt;
mod art;

// The high-contrast Connect scan theme renders eight source pixels per
// module, including the quiet zone. Give each module a whole number of
// device pixels. A fixed 180-point thumbnail blurred dense invitations.
fn scan_size(source: i32, scale: f32, available: f32) -> f32 {
    let modules = (source / 8).max(1) as f32;
    let pixels = (available * scale / modules).floor().max(1.);
    pixels * modules / scale
}

#[test]
fn scan_modules_survive_standard_and_high_density_screens() {
    for scale in [1., 1.25, 2., 3.] {
        for modules in [73, 77, 81] {
            let size = scan_size(modules * 8, scale, 344.);
            assert!(size <= 344.);
            let pitch = size * scale / modules as f32;
            assert!(pitch >= 4. && (pitch - pitch.round()).abs() < 0.001);
        }
    }
}

// Android keeps A and B as Enter and Back. GpuiActivity sends X and Y
// through the cartridge's keyboard path for independent action buttons.
const ANDROID_TV_PAD: &str =
    "Phone or controller  ·  D-pad to move  ·  X / Y for A / B  ·  A for Start  ·  B for Menu";

pub(super) const MINT: u32 = 0x85f2cc;
pub(super) const WHITE: u32 = 0xf3f8ff;
pub(super) const MUTED: u32 = 0xb5c9de;
pub(super) const PANEL: u32 = 0x16334b;
pub(super) const COLORS: [u32; 8] = [
    MINT, 0xffaf81, 0xb4a5ff, 0x84d9ff, 0xf8da7f, 0xff99c7, 0xb7ea87, 0xf4f6ff,
];

pub(super) fn text(label: impl Into<gpui::SharedString>, size: f32, color: u32) -> gpui::Div {
    div()
        .text_size(px(size))
        .line_height(px(size * 1.3))
        .text_color(rgb(color))
        .child(label.into())
}
pub(super) fn action(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    primary: bool,
    key: &'static str,
    cx: &mut Context<Bluefin>,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .px_4()
        .h(px(44.))
        .rounded_full()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(16.))
        .text_color(rgb(if primary { NAVY } else { WHITE }))
        .bg(rgb(if primary { MINT } else { PANEL }))
        .cursor_pointer()
        .hover(|d| d.opacity(0.82))
        .child(label.into())
        .on_click(cx.listener(move |app, _, _, cx| app.game_key(key, cx)))
}
fn cover(index: usize, s: f32) -> gpui::Div {
    let (start, end, art) = match index {
        0 => (
            0x006961,
            0x103553,
            "M0 12h22v20h20V0M0 44h22v20M42 32h22M42 45v19M15 32h14M22 25v14",
        ),
        1 => (
            0x943462,
            0x43246b,
            "M10 13h19v31H10zM35 20h19v31H35zM15 28l5-6 5 6-5 6zM40 35l5-6 5 6-5 6z",
        ),
        2 => (
            0x6048b2,
            0x152965,
            "M10 18h18M19 9v18M38 11l16 16M54 11L38 27M10 45h18M38 40h16M38 50h16",
        ),
        3 => (
            0x0e689f,
            0x142664,
            "M7 8l-7 46M57 8l7 46M17 12h12M45 12h5M13 24h7M36 24h17M23 54l9-18 9 18-9-3z",
        ),
        4 => (
            0x9a397f,
            0x431d6a,
            "M6 9h52v20H6zM6 19h52M23 9v10M41 9v10M14 19v10M32 19v10M50 19v10M28 54h25M33 41a4 4 0 1 0 8 0a4 4 0 1 0-8 0",
        ),
        5 => (
            0x03657c,
            0x103455,
            "M8 42h16V16h20v23h10M7 47v-9M50 15h6v6h-6z",
        ),
        6 => (
            0x9f5626,
            0x552469,
            "M32 7l7 15 16 2-12 12 3 15-14-8-14 8 3-15L9 24l16-2z",
        ),
        7 => (
            0x2b7066,
            0x0f3e49,
            "M16 54h32l-4-8H20zM22 46l3-15-8-10 6-5 9 4 9-4 6 5-8 10 3 15M24 31h16M32 5v14M26 11h12",
        ),
        8 => (
            0xb04a42,
            0x552648,
            "M25 29a12 12 0 1 1 .1 0M39 57a12 12 0 1 1 .1 0M31 45h16M17 17h16",
        ),
        9 => (
            0x3f5caa,
            0x16274d,
            "M15 56V9l32 8-32 10M25 54l12-19 14 19zM5 55h20",
        ),
        BEACON => (
            0x176681,
            0x08253e,
            "M18 55h28l-4-24H22zM16 31h32M23 30V16h18v14M17 16h30L32 4zM14 21l-9-3M50 21l9-3M22 41h20",
        ),
        MAKER => (
            0x5870c5,
            0x16485b,
            "M9 7h46v50H9zM18 47V17h21v10H28v10h17V17M28 47h27",
        ),
        i if (EXTRAS..MAKER).contains(&i) => [
            (
                0x276153,
                0x103353,
                "M32 8a18 18 0 0 0-10 33v7h20v-7A18 18 0 0 0 32 8M25 55h14M32 39V26M25 22l7 6 7-6",
            ),
            (
                0x236ab1,
                0x29325d,
                "M6 6h52v52H6zM15 49h.1M26 38h.1M37 27h.1M48 16h.1M12 52l40-40M16 22h.1M45 46h.1",
            ),
            (
                0x764475,
                0x352443,
                "M12 55V9l36 10-36 9M5 55h54M35 46l10-14 10 14z",
            ),
            (
                0xa45732,
                0x512d50,
                "M9 9h19v19H9zM36 9h19v19H36zM9 36h19v19H9zM37 45h17M48 39l6 6-6 6",
            ),
        ][i - EXTRAS],
        i if (PARTIES..BUILTINS).contains(&i) => (
            0xb13c74,
            0x49228a,
            if i == PARTIES {
                "M7 9h50v32H31L17 53V41H7zM19 25h1M31 25h1M43 25h1"
            } else {
                "M9 15l8 8 13-14M36 17h17M9 40l8 8 13-14M36 42h17"
            },
        ),
        i if (CLASSICS..PARTIES).contains(&i) => (
            [
                0x367256, 0x6f419d, 0x495ace, 0x816121, 0x486344, 0x9a3358, 0x9a4a24,
            ][i - CLASSICS],
            0x132644,
            "M8 9h48v45H8zM18 9v17h28V9M18 41h11M23 36v10M39 44h.2M46 38h.2",
        ),
        _ => (
            0x485978,
            0x172943,
            "M9 10h46v36H9zM21 54h22M32 46v8M16 27h12M22 21v12M39 31h1M47 24h1",
        ),
    };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><path d="{art}" stroke="black" stroke-width="3" fill="none" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    div()
        .flex_none()
        .size(px(s))
        .rounded(px(s * 0.2))
        .overflow_hidden()
        .bg(linear_gradient(
            145.,
            linear_color_stop(rgb(start), 0.),
            linear_color_stop(rgb(end), 1.),
        ))
        .child(
            gpui::svg()
                .data(svg.as_bytes())
                .size_full()
                .text_color(rgb(COLORS[index.min(4)])),
        )
}
fn pipe(size: f32, bits: u8, lit: bool, source: bool) -> gpui::Div {
    let color = if lit { MINT } else { 0x7393ac };
    let w = (size * 0.085).max(4.);
    let half = size * 0.5;
    let mut tile = div().relative().size(px(size));
    for (i, (x, y, dx, dy)) in [
        (half - w / 2., 0., w, half),
        (half - w / 2., half, w, half),
        (0., half - w / 2., half, w),
        (half, half - w / 2., half, w),
    ]
    .into_iter()
    .enumerate()
    {
        if bits & (1 << i) != 0 {
            tile = tile.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(dx))
                    .h(px(dy))
                    .bg(rgb(color)),
            );
        }
    }
    let radius = if source { w * 1.8 } else { w };
    tile.child(
        div()
            .absolute()
            .left(px(half - radius))
            .top(px(half - radius))
            .size(px(radius * 2.))
            .rounded_full()
            .bg(rgb(if source { 0xffd781 } else { color })),
    )
}
impl Bluefin {
    pub(crate) fn games_page(
        &self,
        width: f32,
        insets: Option<(gpui::Pixels, gpui::Pixels)>,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let g = &self.games;
        let rows = g.shelf();
        let wide = width > 660.;
        let tv = cfg!(target_os = "tvos") || android_tv();
        let touch = !tv && search_input::touch_first();
        let primary = if tv {
            "Remote"
        } else if touch {
            "Touch"
        } else {
            "Keyboard"
        };
        let controls: String = if g.pad.status & 128 != 0 {
            format!("{primary}  +  Controller connected")
        } else if cfg!(target_os = "tvos") {
            format!("{BUILTINS} games   ·   Siri Remote ready   ·   Right changes category")
        } else if tv {
            format!(
                "{} games + Game Maker   ·   TV remote ready   ·   Right changes category",
                BUILTINS - 1
            )
        } else {
            format!(
                "{} games + Game Maker   ·   {primary} or controller",
                BUILTINS - 1
            )
        };
        let secondary = if ink == NAVY { 0x405470 } else { MUTED };
        let mut header = div().flex().flex_col().gap_1().flex_none().px_1().py_2();
        if !self.browse_header() {
            header = header.child(
                text("Games", if wide { 34. } else { 26. }, ink).font_weight(FontWeight::BOLD),
            )
        }
        header = header.child(text(controls, 14., secondary));
        if g.group == Group::Emulators {
            let label = if let Some(system) = g.system {
                format!("{}  ·  {}", system.name(), system.files())
            } else {
                "Nine built-in systems. Choose one, or scan this screen to play from a phone."
                    .into()
            };
            header = header.child(text(label, 16., ink));
        }
        let mut tabs = div().flex().flex_wrap().gap_1().mt_1();
        for (id, (group, label)) in Group::TABS.into_iter().enumerate() {
            let active = group == g.group.tab();
            tabs = tabs.child(
                div()
                    .id(("game-group", id))
                    .px(px(if wide { 15. } else { 9. }))
                    .h(px(if wide { 42. } else { 34. }))
                    .flex_none()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .cursor_pointer()
                    .bg(if active {
                        rgb(if ink == NAVY { 0x116659 } else { MINT })
                    } else {
                        rgba((ink << 8) | 19)
                    })
                    .hover(|d| d.opacity(0.8))
                    .child(
                        text(
                            label,
                            if wide { 16. } else { 13. },
                            if active {
                                if ink == NAVY { WHITE } else { NAVY }
                            } else {
                                ink
                            },
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| app.game_group(group, cx))),
            );
        }
        if g.group == Group::Emulators && g.system.is_none() && !tv {
            for (row, label) in [
                (Row::PhonePlay, "Play with phone"),
                (Row::Receive, "Receive game"),
            ] {
                if let Some(index) = rows.iter().position(|r| *r == row) {
                    tabs = tabs.child(
                        div()
                            .id(("phone-game", index))
                            .flex_none()
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .rounded_full()
                            .px(px(if wide { 14. } else { 9. }))
                            .h(px(if wide { 42. } else { 34. }))
                            .bg(rgba((ink << 8) | 19))
                            .hover(|d| d.opacity(0.8))
                            .child(
                                text(label, if wide { 16. } else { 13. }, ink)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .on_click(cx.listener(move |app, _, _, cx| app.launch_game(index, cx))),
                    );
                }
            }
        }
        header = header.child(tabs);
        #[cfg(not(target_os = "tvos"))]
        if g.group == Group::Homebrew {
            header = header
                .child(text("Free homebrew", 22., ink).font_weight(FontWeight::BOLD))
                .child(text(
                    "Choose a game to review its download page. Check the creator’s terms. Compatibility varies.",
                    15.,
                    secondary,
                ));
        }
        // Keep the feature inside the single header. Directional navigation
        // scrolls to shelf index + 1 on every client.
        if wide {
            if let Some(entry) = rows.get(self.selected).copied() {
                let feature = match entry {
                    Row::Game(i) => {
                        Some((g.rows[i].title.clone(), g.rows[i].description.clone(), i))
                    }
                    Row::Choose(system) => {
                        Some((system.name().into(), system.files().into(), BUILTINS))
                    }
                    Row::Example(system) => system
                        .example()
                        .map(|(name, tip)| (name.into(), tip.into(), BUILTINS)),
                    _ => None,
                };
                if let Some((title, description, index)) = feature {
                    let last = g
                        .suspended
                        .as_ref()
                        .filter(|(slot, _)| matches!(entry,Row::Game(i) if i == *slot))
                        .and_then(|(_, console)| {
                            g.preview.as_ref().map(|image| (image, console.aspect()))
                        });
                    let picture = if let Some((frame, aspect)) = last {
                        div()
                            .flex_none()
                            .overflow_hidden()
                            .rounded(px(10.))
                            .child(img(frame.clone()).w(px(84. * aspect)).h(px(84.)))
                    } else {
                        art::for_entry(entry, g)
                            .map(|system| art::system(system, 84.))
                            .unwrap_or_else(|| cover(index, 84.))
                    };
                    let picture = if motion::reduced(cx) {
                        picture.into_any_element()
                    } else {
                        picture
                            .with_animation(
                                ("console-focus", self.selected),
                                gpui::Animation::new(std::time::Duration::from_millis(180)),
                                |picture, t| picture.opacity(0.4 + 0.6 * t),
                            )
                            .into_any_element()
                    };
                    header = header.child(
                        div()
                            .id("game-feature")
                            .flex()
                            .items_center()
                            .gap_4()
                            .mt_2()
                            .p_3()
                            .rounded(px(20.))
                            .bg(linear_gradient(
                                110.,
                                linear_color_stop(rgb(0x193d54), 0.),
                                linear_color_stop(rgb(0x102638), 1.),
                            ))
                            .child(picture)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .child(
                                        text(
                                            if last.is_some() {
                                                "RESUME FROM THIS FRAME"
                                            } else if g.group == Group::Retro {
                                                "RETRO COLLECTION"
                                            } else if g.group == Group::Emulators {
                                                "YOUR CONSOLE COLLECTION"
                                            } else {
                                                "READY TO PLAY"
                                            },
                                            11.,
                                            MINT,
                                        )
                                        .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(
                                        text(title, 26., WHITE)
                                            .font_weight(FontWeight::BOLD)
                                            .line_clamp(1)
                                            .text_ellipsis(),
                                    )
                                    .child(text(description, 14., MUTED).line_clamp(2)),
                            ),
                    );
                }
            }
        }
        if g.group == Group::Library && !g.personal.is_empty() {
            header = header.child(text(
                format!(
                    "{} personal games   ·   Page {} of {}",
                    g.personal.len(),
                    g.offset / shelf::PAGE + 1,
                    g.personal.len().div_ceil(shelf::PAGE)
                ),
                14.,
                secondary,
            ))
        }
        if g.sharing() {
            header = header.child(text(
                "Screen mirroring or recording detected. Keep using this device to play.",
                15.,
                secondary,
            ))
        }
        // A successful import scrolls the header off small screens. Keep the
        // result next to the game the user can now select.
        let notice_on_row = !g.notice.is_empty()
            && g.group == Group::Library
            && matches!(rows.get(self.selected), Some(Row::Game(id)) if *id >= BUILTINS);
        if !g.notice.is_empty() && !notice_on_row {
            header = header.child(text(g.notice.clone(), 15., secondary))
        }
        let mut page = div()
            .id("games")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_2()
            .px_2()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            // Keep the visible scroll viewport above floating tabs. Bottom padding only
            // affects the last item and can leave a newly focused game behind a tab.
            .when_some(insets, |d, (a, b)| d.pt(a).mb(b))
            .child(header);
        for (i, entry) in rows.into_iter().enumerate() {
            let selected = !cfg!(target_os = "tvos") && !self.in_menu && self.selected == i;
            let mut row = div()
                .id(("game", i))
                .flex()
                .items_center()
                .flex_none()
                .gap_3()
                .p_3()
                .rounded(px(18.))
                .border_2()
                .border_color(if selected {
                    rgb(if ink == NAVY { 0x147d77 } else { MINT })
                } else {
                    rgba(0)
                })
                .bg(if selected {
                    rgba(0x3aa6a825)
                } else {
                    rgba((ink << 8) | 14)
                })
                .cursor_pointer()
                .hover(|d| d.bg(rgba(0x7297bb30)))
                .on_click(cx.listener(move |app, _, _, cx| app.launch_game(i, cx)));
            if let Some(system) = art::for_entry(entry, g) {
                row = row.child(art::system(system, if wide { 80. } else { 60. }));
            }
            if g.group == Group::Retro {
                row = row.rounded(px(9.)).bg(if selected {
                    rgba(0x47a38e40)
                } else {
                    rgba(0x3357501c)
                });
            }
            let (title,hint,tag):(String,String,String) = match entry {
                Row::Choose(system)=>{
                    let included = system.example().map(|(name,_)|format!("Play {name}")).unwrap_or_else(||format!("{} games included",collection::CATALOG.len()));
                    let count=g.games_for(system).count();
                    let hint=if count>0 {format!("{included}  ·  {count} in My games")}else{included};
                    (system.name().into(),hint,format!("Built in  ·  {}",system.input(tv,touch)))
                }
                Row::Systems=>("All emulators".into(),"Choose another system.".into(),String::new()),
                Row::SystemPage(n)=>(if n<g.offset{"Previous games"}else{"More games"}.into(), format!("Page {}",n/shelf::PAGE+1),String::new()),
                Row::Example(system)=>{
                    let (name,tip)=system.example().expect("sample row");
                    (format!("Play {name}"),tip.into(),format!("Included  ·  {}",system.input(tv,touch)))
                }
                Row::Game(id)=>{
                    let t=&g.rows[id];
                    let input=if cfg!(target_os="tvos") {"Siri Remote or controller"}else if tv {"TV remote or controller"}else if touch {"Touch or controller"}else{"Keyboard or controller"};
                    let mode=match id{
                        0 if !g.saved.is_null()=>"Resume",
                        1|9=>"2 players here",
                        i if i==EXTRAS+1=>"Solo or 2 players",
                        MAKER=>"Create and play",
                        i if i==CLASSICS+4=>"2 players here",
                        2 if CONNECT=>"Solo or invite phones",
                        3..=6 | BEACON if CONNECT=>"Phone controller available",
                        7|8 if CONNECT=>"2 players here or online",
                        7|8=>"2 players here",
                        _=>"Play",
                    };
                    let tag=if id>=BUILTINS{g.personal_status(id)}
                    else if id>=PARTIES{"2–4 phones required   ·   Scan to join".into()}
                    else{format!("{mode}  ·  {input}")};
                    if art::for_entry(entry,g).is_none() {
                        row=row.child(cover(id,if wide{72.}else{54.}));
                    }
                    (t.title.clone(),t.description.clone(),tag)
                }
                #[cfg(not(target_family="wasm"))]
                Row::CancelSource=>("Cancel".into(),"Return without connecting.".into(),"No files added".into()),
                #[cfg(not(target_family="wasm"))]
                Row::Source if g.network.host().is_some()=>("Import from this source?".into(),g.network.host().unwrap_or_default(),"Download and check up to 64 MiB  ·  This session".into()),
                Row::RememberLink=>("Remember this source".into(),bookmarks::label(g.bookmarks.candidate.as_deref()), "Save on this device. You can turn on automatic sync next.".into()),
                Row::Reload(i)=>(format!("Refresh source {}",i+1),bookmarks::label(g.bookmarks.links.get(i).map(String::as_str)),"Check for new games  ·  Review before download".into()),
                Row::Harbor=>("Get Harbor Lights".into(),"Six editable mazes and two CHIP-8 games from Bluefin.".into(),"Review bluefin.mov  ·  8 free games".into()),
                Row::SyncLink(i)=>{
                    let link=g.bookmarks.links.get(i).map(String::as_str);
                    let enabled=link.is_some_and(|s|g.bookmarks.automatic.contains(s));
                    (format!("{} source {}",if enabled {"Stop syncing"} else {"Auto-sync"},i+1),bookmarks::label(link),
                        if enabled {"Automatic updates on  ·  Keep current games this session"} else {"Read this source when Games opens and every 5 minutes here"}.into())
                },
                Row::ForgetLink(i)=>(format!("Forget source {}",i+1),bookmarks::label(g.bookmarks.links.get(i).map(String::as_str)),"Remove this saved address only".into()),
                Row::Source=>("Add game source".into(),if cfg!(target_os="tvos"){"Enter an HTTPS address for a .bluefin-games library using the remote or your phone."}else if cfg!(target_family="wasm"){"Enter an HTTPS address for a .bluefin-games library. The server must allow this app to read the files."}else{"Copy the HTTPS address of a .bluefin-games library. Choose this to review the source before connecting."}.into(),"Verified files  ·  Duplicates kept once".into()),
                Row::Remote=>("Bluefin Remote".into(),"Choose a linked screen or open a paired Moonlight Web gateway to control your gaming PC.".into(),"Desktop play needs a paired gateway".into()),
                Row::Receive=>("Receive a cartridge from a phone".into(),"Scan a private code. Send a cartridge or CHIP-8 game to this screen and use the phone to play.".into(),"Only send games you are allowed to transfer".into()),
                Row::PhonePlay=>("Play with a phone".into(),"Scan this screen, choose one of seven included games on your phone and use it as your controller.".into(),"1 player  ·  No download or game file needed".into()),
                Row::Phone=>("Run a game on another device".into(),"Choose an arcade game or a .ch8 file on a phone or tablet. Watch here and invite a second phone to control it.".into(),"Bluefin Connect  ·  The file stays on the other device".into()),
                #[cfg(not(target_os="tvos"))]
                Row::Discover=>("Find free games".into(),"Get homebrew ROMs from their creators, then add the files here.".into(),"NES  ·  Game Boy  ·  Game Gear  ·  CHIP-8".into()),
                #[cfg(not(target_os="tvos"))]
                Row::Library=>("Back to My games".into(),"View your games and manage sources.".into(),String::new()),
                #[cfg(not(target_os="tvos"))]
                Row::Route(shelf::Route::Homebrew(pick))=>(pick.title.into(),pick.summary.into(),pick.system.files().into()),
                Row::Route(r)=>(r.title().into(),r.explanation().into(),r.action().into()),
                #[cfg(not(target_os="tvos"))]
                Row::Files if g.group == Group::Homebrew=>("Add game files".into(),"Choose the .nes, .gb, .gg or .ch8 file from your downloads. Extract any ZIP first.".into(),"Files stay on this device".into()),
                #[cfg(not(target_os="tvos"))]
                Row::Files if g.system.is_some()=>("Add game files".into(),g.system.unwrap().files().into(),"Choose files from this device".into()),
                #[cfg(not(target_os="tvos"))]
                Row::Files=>("Add game files".into(),if shelf::browser_desktop(){"Play .nes, .gb, .gbc, .sms, .gg, .sg, .sg1000, .pce, .ch8, .sc8, .sch8 or .bluefin-level files here. Add .acf for Steam."}else if cfg!(target_family="wasm"){"Play your own .nes, .gb, .gbc, .sms, .gg, .sg, .sg1000, .pce, .ch8, .sc8, .sch8 or .bluefin-level files here."}else{"Play cartridges, CHIP-8 programs or Bluefin mazes here. Choose your own emulator for other systems."}.into(),"Use only games you have permission to play".into()),
                #[cfg(not(target_os="tvos"))]
                Row::Folder=>("Add a folder".into(),if shelf::browser_desktop(){"Select a folder of .nes, .gb, .gbc, .sms, .gg, .sg, .sg1000, .pce, .ch8, .sc8, .sch8 or .bluefin-level games or Steam’s steamapps folder. Files stay here."}else if cfg!(target_family="wasm"){"Choose a folder of .nes, .gb, .gbc, .sms, .gg, .sg, .sg1000, .pce, .ch8, .sc8, .sch8 or .bluefin-level games. Files stay on your device."}else{"Scan a ROM library, mounted NAS share or Steam library including subfolders."}.into(),"Up to 5,000 games  ·  This session".into()),
                #[cfg(not(any(target_os="tvos",target_family="wasm")))]
                Row::Remember=>if g.library.remembered{("Forget this source".into(),"Stop loading it on future launches. Games stay available until you close Bluefin.".into(),"This device only".into())}else{("Remember this source".into(),"Add a folder first, then choose this to reload its games automatically.".into(),"This device only".into())},
                Row::Page(n)=>(if n<g.offset{"Previous games"}else{"More games"}.into(),format!("Page {} of {}",n/shelf::PAGE+1,g.personal.len().div_ceil(shelf::PAGE)),String::new()),
            };
            let mut copy = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    text(title, if wide { 22. } else { 18. }, ink)
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_clamp(2)
                        .text_ellipsis(),
                )
                .child(text(hint, if wide { 16. } else { 14. }, secondary));
            if !tag.is_empty() {
                copy = copy.child(
                    text(
                        tag,
                        if wide { 15. } else { 13. },
                        if ink == NAVY { 0x0a675e } else { MINT },
                    )
                    .font_weight(FontWeight::SEMIBOLD),
                )
            }
            if notice_on_row && self.selected == i {
                copy = copy.child(text(g.notice.clone(), 14., secondary));
            }
            page = page.child(row.child(copy));
        }
        page
    }
    fn game_grid(&self, s: f32, cx: &mut Context<Self>) -> gpui::Div {
        let g = &self.games;
        let mut grid = div().flex().flex_col().gap(px(4.)).flex_none();
        let lit = match g.play.as_ref() {
            Some(Play::Light(b)) => b.lit(),
            _ => 0,
        };
        for y in 0..4 {
            let mut row = div().flex().gap(px(4.));
            for i in y * 4..y * 4 + 4 {
                let focus = i == g.cursor;
                let mut cell = div()
                    .id(("game-cell", i))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(s))
                    .flex_none()
                    .rounded(px(s * 0.14))
                    .bg(rgb(PANEL))
                    .border_2()
                    .border_color(if focus { rgb(WHITE) } else { rgba(0) })
                    .cursor_pointer()
                    .hover(|d| d.border_color(rgb(MINT)))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.games.cursor = i;
                        app.game_key("enter", cx)
                    }));
                cell = match g.play.as_ref().unwrap() {
                    Play::Light(b) => cell
                        .when(lit & (1 << i) != 0, |d| d.bg(rgb(0x145451)))
                        .child(pipe(s - 4., b.pipes[i], lit & (1 << i) != 0, i == 5)),
                    Play::Pairs(b) => {
                        let shown = b.one == Some(i) || b.miss == Some(i) || b.seen & (1 << i) != 0;
                        let card = b.cards[i] as usize;
                        if shown {
                            cell.bg(rgb(COLORS[card]))
                                .child(text(
                                    format!("{}", (b'A' + card as u8) as char),
                                    s * 0.46,
                                    NAVY,
                                ))
                                .when(b.seen & (1 << i) != 0, |d| d.opacity(0.55))
                        } else {
                            cell.child(fin(s * 0.57, WHITE))
                        }
                    }
                    Play::Chip(_) | Play::Display => {
                        cell.child(text(format!("{:X}", chip::KEYS[i]), s * 0.5, WHITE))
                    }
                    _ => unreachable!(),
                };
                row = row.child(cell);
            }
            grid = grid.child(row);
        }
        grid
    }
    fn course(&self, r: &Run, s: f32, cx: &mut Context<Self>) -> gpui::Div {
        let mut grid = div().flex().flex_col().gap(px(4.)).flex_none();
        for y in 0..7 {
            let mut row = div().flex().gap(px(4.));
            for x in 0..5 {
                let mut lane = div()
                    .w(px(s))
                    .h(px(s * 0.65))
                    .rounded(px(7.))
                    .flex()
                    .justify_center()
                    .items_center()
                    .bg(rgb(if y == 6 {
                        PANEL
                    } else if r.gates[y] == x {
                        0x145451
                    } else {
                        0x2e4a65
                    }));
                if y == 6 && x == r.lane {
                    lane = lane
                        .bg(rgb(if r.lost { 0xff946a } else { MINT }))
                        .child(fin(s * 0.6, NAVY))
                }
                if y < 6 && r.gates[y] != x {
                    lane = lane.child(
                        div()
                            .rounded_full()
                            .w(px(s * 0.6))
                            .h(px(s * 0.13))
                            .bg(rgb(0x8eafcc)),
                    )
                }
                row = row.child(lane.id(("reef-lane", y * 5 + x)).cursor_pointer().on_click(
                    cx.listener(move |app, _, _, cx| app.game_key(&format!("lane-{x}"), cx)),
                ))
            }
            grid = grid.child(row)
        }
        grid.child(
            div()
                .flex()
                .justify_center()
                .gap_2()
                .mt_1()
                .child(action("run-left", "Left", false, "left", cx))
                .child(action(
                    "run-start",
                    if r.lost {
                        "Retry"
                    } else if r.running {
                        "Pause"
                    } else if r.score > 0 {
                        "Resume"
                    } else {
                        "Start"
                    },
                    true,
                    "enter",
                    cx,
                ))
                .child(action("run-right", "Right", false, "right", cx)),
        )
    }
    fn answers(&self, q: &Quiz, s: f32, cx: &mut Context<Self>) -> gpui::Div {
        let mut board = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(text(q.question.clone(), s * 0.6, WHITE).font_weight(FontWeight::SEMIBOLD));
        for y in 0..2 {
            let mut row = div().flex().gap_2();
            for i in y * 2..y * 2 + 2 {
                let chosen = q.host == Some(i);
                let correct = q.revealed && q.correct == i;
                let label = format!("{}   {}", (b'A' + i as u8) as char, q.choices[i]);
                let tile = div()
                    .id(("answer", i))
                    .flex()
                    .justify_center()
                    .items_center()
                    .cursor_pointer()
                    .h(px(s))
                    .w(px(s * 1.72))
                    .rounded(px(14.))
                    .border_2()
                    .border_color(if self.games.cursor == i {
                        rgb(WHITE)
                    } else {
                        rgba(0)
                    })
                    .bg(rgb(if correct {
                        MINT
                    } else if chosen {
                        0x47618b
                    } else {
                        PANEL
                    }))
                    .child(
                        text(label, s * 0.38, if correct { NAVY } else { WHITE })
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(Play::Quiz(q)) = app.games.play.as_mut()
                            && !q.revealed
                        {
                            app.games.cursor = i;
                            q.host = Some(i);
                            cx.notify()
                        }
                    }));
                row = row.child(tile)
            }
            board = board.child(row);
        }
        if q.revealed {
            board = board.child(text(
                if self.games.room.is_some() {
                    format!(
                        "Host {}   A {}   B {}   C {}   D {}",
                        q.scores[0], q.scores[1], q.scores[2], q.scores[3], q.scores[4]
                    )
                } else {
                    format!("Score  {} / {}", q.scores[0], q.round)
                },
                16.,
                MINT,
            ))
        }
        if q.host.is_some() {
            board = board.child(action(
                "quiz-next",
                if q.revealed {
                    if q.round == 8 {
                        "Play again"
                    } else {
                        "Next round"
                    }
                } else {
                    "Reveal answer"
                },
                true,
                "enter",
                cx,
            ))
        }
        board
    }
    pub(crate) fn game_screen(&self, w: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let g = &self.games;
        let area = visible_area(w);
        let (width, height): (f32, f32) = (area.size.width.into(), area.size.height.into());
        let android_tv = android_tv();
        let tv = cfg!(target_os = "tvos") || android_tv || self.television;
        let tight = height < 490.;
        let side = width > 680. && width > height;
        let size = ((width - 44.) / 4.)
            .min((height - if tight { 106. } else { 190. }) / 4.)
            .clamp(39., 126.);
        let play = g.play.as_ref().unwrap();
        let title = match play {
            Play::Receive => "Receive a cartridge".to_string(),
            Play::Lobby => "Play with a phone".to_string(),
            Play::Display => "Game display".to_string(),
            Play::Setup(route) => route.title().to_string(),
            _ => g.rows[g.index].title.clone(),
        };
        let mut root = div()
            .size_full()
            .bg(linear_gradient(
                160.,
                linear_color_stop(rgb(0x112f47), 0.),
                linear_color_stop(rgb(0x061321), 1.),
            ))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|app, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "r"
                    && !event.is_held
                    && matches!(app.games.play, Some(Play::Nes(_)))
                {
                    app.games.theater = !app.games.theater;
                    cx.notify();
                } else {
                    Self::key(app, event, window, cx);
                }
            }))
            .flex()
            .flex_col()
            .text_color(rgb(WHITE))
            .when(cfg!(target_family = "wasm"), |d| d.font_family("Inter"))
            .pt(area.origin.y)
            .pl(area.origin.x);
        if matches!(play, Play::Nes(_)) {
            root = root.on_key_up(cx.listener(|app, event: &gpui::KeyUpEvent, _, _| {
                if let Some(Play::Nes(game)) = &mut app.games.play {
                    game.key(&event.keystroke.key, false)
                }
            }));
        }
        let mut content = div()
            .id("playfield")
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .overflow_y_scroll()
            .w(area.size.width)
            .h(area.size.height)
            .flex_none()
            .px_3()
            .py_2();
        if g.guiding {
            let controls = if tv {
                "Use the direction ring. Press the center to select. Back opens Menu."
            } else if g.pad.status & 128 != 0 {
                "Use the D-pad and the bottom face button to select. Back opens Menu."
            } else if search_input::touch_first() {
                "Tap the board or the labeled controls. Tap Menu to pause."
            } else {
                "Use the arrow keys. Enter selects. Escape opens Menu."
            };
            let size = if tv {
                23.
            } else if tight {
                15.
            } else {
                17.
            };
            let mut guide = div()
                .flex()
                .flex_col()
                .gap_3()
                .flex_none()
                .my_auto()
                .w(px((width - 48.).clamp(220., 580.)))
                .child(text("How to play", size, MINT))
                .child(text(title, size * 1.45, WHITE).font_weight(FontWeight::BOLD))
                .child(text(g.instructions(), size, WHITE));
            if android_tv && matches!(play, Play::Nes(_)) {
                guide = guide.child(text(ANDROID_TV_PAD, size - 1., MINT));
            }
            if !matches!(play, Play::Maker(_))
                && g.index != MAKER
                && !matches!(play, Play::Display | Play::Receive | Play::Lobby)
                && g.index < BUILTINS
                && (g.index < CLASSICS || g.index >= PARTIES)
            {
                guide = guide.child(text(controls, size - 1., MUTED));
            }
            if g.can_control() {
                guide = guide.child(text(
                    if matches!(play, Play::Display) {
                        "Use the phone controls or select a key here. In arcade games, 2, 4, 6 and 8 move and 5 is the action button."
                    } else {
                        "Menu → Invite controller. On the phone, use 2, 4, 6 and 8 to move and 5 to select."
                    }, size - 1., MINT,
                ));
            } else if g.can_invite() && g.room.is_none() {
                guide = guide.child(text(
                    if matches!(play, Play::Nes(_)) {
                        "Open Menu and choose a phone controller. Scan the QR code on the phone."
                    } else {
                        "To play together, open Menu and choose Invite."
                    },
                    size - 1.,
                    MINT,
                ));
            }
            return root.child(content.child(guide.child(action(
                "guide-done",
                "Return to game",
                true,
                "enter",
                cx,
            ))));
        }
        if let Some(i) = g.pause {
            let mut menu = div()
                .id("game-pause-options")
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .flex_none()
                .max_h(px((height - 32.).max(100.)))
                .overflow_y_scroll()
                .track_scroll(&g.menu_scroll)
                .py_2()
                .child(
                    text("Paused", if tight { 22. } else { 30. }, WHITE)
                        .font_weight(FontWeight::BOLD),
                );
            if !g.notice.is_empty() {
                menu = menu.child(
                    text(g.notice.clone(), 15., MINT)
                        .max_w(px((width - 48.).min(400.)))
                        .text_center(),
                );
            }
            for (j, name) in g.options().into_iter().enumerate() {
                menu = menu.child(
                    div()
                        .id(("game-option", j))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(rgb(if i == j { MINT } else { PANEL }))
                        .w(px(228.))
                        .h(px(46.))
                        .cursor_pointer()
                        .child(text(name, 18., if i == j { NAVY } else { WHITE }))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.game_option(j, cx);
                            cx.notify();
                        })),
                );
            }
            if let Play::Nes(game) = play {
                menu = menu
                    .child(text(
                        if game.is_portable() {
                            "Game Boy · Saves on the connected phone"
                        } else {
                            game.engine()
                        },
                        14.,
                        MINT,
                    ))
                    .child(
                        div()
                            .id("engine-license")
                            .w(px((width - 48.).clamp(220., 600.)))
                            .max_h(px(110.))
                            .overflow_y_scroll()
                            .child(text(game.notices(), 13., MUTED)),
                    );
            }
            if let Play::Chip(_) = play
                && (CLASSICS..PARTIES).contains(&g.index)
            {
                menu = menu.child(
                    text(
                        format!(
                            "{}   ·   CC0   ·   CHIP-8 Community Archive",
                            collection::author(g.index - CLASSICS)
                        ),
                        14.,
                        MUTED,
                    )
                    .text_center(),
                );
            }
            if matches!(play, Play::Table(_)) && g.index == 7 {
                menu = menu.child(
                    div()
                        .id("chess-license")
                        .w(px((width - 48.).clamp(220., 600.)))
                        .max_h(px(95.))
                        .overflow_y_scroll()
                        .child(text(
                            include_str!("table/COZY-CHESS-LICENSE-MIT"),
                            12.,
                            MUTED,
                        )),
                );
            }
            if g.can_control() {
                menu = menu.child(text(
                    if matches!(play, Play::Display) {
                        "Invite controller allows game keys only. Invite a keypad also shares the game picture."
                    } else {
                        "This device runs the game. One phone can send movement and Select over Connect."
                    }, 14., MUTED,
                ).max_w(px(290.)).text_center());
            } else if g.can_invite() {
                menu = menu.child(
                    text(
                        if matches!(play,Play::Table(_)){ "Share a private code. You play first and your opponent plays on their phone." }else if matches!(play, Play::Chip(_)) {
                            "Connect shares this game screen and keypad with one phone."
                        } else if matches!(play, Play::Nes(_)) {
                            "Each phone controls only its assigned player."
                        } else {
                            "Up to four phones can answer over Bluefin Connect."
                        },
                        14.,
                        MUTED,
                    )
                    .max_w(px(290.))
                    .text_center(),
                )
            }
            return root.child(content.child(menu));
        }
        if let Play::Setup(r) = play {
            #[allow(unused_mut)]
            let mut label = r.title().to_owned();
            #[cfg(not(target_os = "tvos"))]
            let destination = match r {
                shelf::Route::Homebrew(pick) => url::Url::parse(pick.page)
                    .ok()
                    .and_then(|url| url.host_str().map(str::to_owned)),
                _ => None,
            };
            #[cfg(target_os = "tvos")]
            let destination: Option<String> = None;
            #[cfg(target_family = "wasm")]
            if let shelf::Route::LocalSteam(id) = r {
                label = format!("{}  ·  Steam app {id}", g.rows[g.index].title)
            }
            return root.child(
                content.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .my_auto()
                        .items_center()
                        .max_w(px(590.))
                        .child(
                            text(label, if tv { 32. } else { 24. }, WHITE)
                                .font_weight(FontWeight::BOLD),
                        )
                        .child(
                            text(r.explanation(), if tv { 22. } else { 17. }, MUTED).text_center(),
                        )
                        .when_some(destination, |d, host| d.child(text(host, 14., MINT)))
                        .child(action("activate-service", r.action(), true, "enter", cx))
                        .child(action("cancel-service", "Back", false, "escape", cx)),
                ),
            );
        }
        let (status, help) = match play {
            Play::Maker(_)
            | Play::Extra(_)
            | Play::Setup(_)
            | Play::Table(_)
            | Play::Party(_)
            | Play::Arcade(_) => (String::new(), ""),
            Play::Chip(_) if (CLASSICS..PARTIES).contains(&g.index) => (
                format!("{}  ·  CC0", collection::author(g.index - CLASSICS)),
                collection::help(g.index - CLASSICS),
            ),
            Play::Light(b) => (
                format!(
                    "{} / 16 lit   ·   {} {}",
                    b.lit().count_ones(),
                    b.moves,
                    if b.moves == 1 { "turn" } else { "turns" }
                ),
                "Rotate each tile to connect it to the gold light.",
            ),
            Play::Pairs(b) => (
                format!("Player 1   {}      Player 2   {}", b.score[0], b.score[1]),
                if b.miss.is_some() {
                    "No match. Select to pass the turn."
                } else if b.player == 0 {
                    "Player 1, pick a pair."
                } else {
                    "Player 2, pick a pair."
                },
            ),
            Play::Run(b) => (
                format!("{} gates   ·   Best {}", b.score, g.best),
                if g.sharing() {
                    "Slower pace for screen sharing"
                } else if tv {
                    "Select starts or pauses. Move left or right to reach the next gap."
                } else {
                    "Select to start or pause. Tap a lane or use Left and Right to reach the next gap."
                },
            ),
            Play::Quiz(q) => (
                format!("Round {} / 8", q.round),
                if q.revealed {
                    "Correct answer in green"
                } else if q.host.is_some() && g.room.is_none() {
                    "Select again to reveal the answer."
                } else if q.host.is_some() {
                    "Wait for all phones before revealing."
                } else {
                    if CONNECT {
                        "Pick the answer. Invite phones from Menu."
                    } else {
                        "Choose the correct answer."
                    }
                },
            ),
            Play::Receive => (
                "From your phone".into(),
                "Only accept your own game. Choose phone or screen saves for Game Boy before sending.",
            ),
            Play::Lobby => (
                "Play on this screen".into(),
                "Choose a game on your phone. Keep the page open to control it.",
            ),
            Play::Display if g.image.is_none() => (
                "Bluefin Connect".into(),
                "Choose an arcade game or .ch8 file on your phone. Keep that page open.",
            ),
            Play::Display => ("Running on the other device".into(), ""),
            Play::Chip(b) => {
                let profile = if b.is_super() { "Super-CHIP" } else { "CHIP-8" };
                let hint = if tv && g.current_example().is_some() {
                    "Select 5 to start. Select 5 again when the square is inside the frame."
                } else if tv {
                    "Move to a key and press Select. Back opens Menu."
                } else {
                    "Tap a key or press 0–9 and A–F."
                };
                (
                    if b.sound > 0 {
                        format!("{profile}  ·  Pulse")
                    } else {
                        profile.into()
                    },
                    hint,
                )
            }
            Play::Nes(game) => (
                if game.save_failed() {
                    "Battery save failed · Previous save kept".into()
                } else if g.room.is_some() && !g.room.as_ref().unwrap().inviting() {
                    format!("{}  ·  Phone connected", game.system())
                } else if game.sound() {
                    game.system().into()
                } else {
                    format!("{}  ·  Audio unavailable", game.system())
                },
                if game.is_portable() {
                    "Pause and confirm the save on your phone before exiting."
                } else if g.room.is_some() {
                    "Menu pauses all controllers. Choose Close room to disconnect."
                } else if cfg!(target_os = "tvos") {
                    "Use a paired controller or choose a phone in Menu."
                } else if android_tv {
                    ANDROID_TV_PAD
                } else if search_input::touch_first() {
                    g.current_example()
                        .map_or_else(|| game.controls(), |(_, tip)| tip)
                } else if g.pad.status & 128 != 0 {
                    "D-pad to move  ·  A / B  ·  Start / Select  ·  Y for menu"
                } else {
                    "Arrows to move  ·  X / Z for A / B  ·  Enter to start  ·  Space to select  ·  Esc for menu"
                },
            ),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Play::External => (
                "Open another app?".into(),
                "Controls and saves are managed outside Bluefin.",
            ),
        };
        let heading = div()
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                text(title.clone(), if tv { 28. } else { 19. }, WHITE)
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::BOLD)
                    .truncate(),
            )
            .when(!tv && g.has_help(), |row| {
                row.child(action(
                    "game-help",
                    if width < 440. { "Help" } else { "How to play" },
                    false,
                    "how-to",
                    cx,
                ))
            })
            .child(action(
                "game-menu",
                if g.can_control() && g.controller.is_none() && width > 460. {
                    "Menu · Invite controller"
                } else if matches!(play, Play::Table(_)) && g.can_invite() && g.room.is_none() {
                    "Menu · Invite"
                } else if matches!(play, Play::Nes(_))
                    && g.room.is_none()
                    && g.can_invite()
                    && width > 480.
                {
                    "Menu · Phone controller"
                } else if matches!(play, Play::Chip(_) | Play::Quiz(_))
                    && g.room.is_none()
                    && g.can_invite()
                    && width > 460.
                {
                    "Menu  ·  Invite phones"
                } else {
                    "Menu"
                },
                false,
                "escape",
                cx,
            ));
        let heading = if matches!(play, Play::Nes(_)) && width >= 580. {
            heading.child(
                div()
                    .id("game-room")
                    .h(px(44.))
                    .px_3()
                    .rounded_full()
                    .bg(rgb(PANEL))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .child(text(
                        if self.games.theater {
                            "Flat"
                        } else {
                            "Theater"
                        },
                        16.,
                        WHITE,
                    ))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.games.theater = !app.games.theater;
                        cx.notify();
                    })),
            )
        } else {
            heading
        };
        content = content.child(heading);
        let mut body = div().flex().flex_col().items_center().flex_none().gap_2();
        if !status.is_empty() {
            body = body.child(
                text(status, if tv { 24. } else { 16. }, MINT).font_weight(FontWeight::SEMIBOLD),
            );
        }
        let done = g.finished();
        if !tight && !done && !help.is_empty() {
            body = body.child(text(help, if tv { 20. } else { 15. }, MUTED).text_center())
        }
        let invitation = g.invitation_room().filter(|room| room.inviting());
        let inviting = invitation.is_some();
        let phone = g.controller.as_ref().is_some_and(room::Room::connected);
        if phone {
            body = body.child(text(
                if matches!(play, Play::Display) {
                    "Phone keypad connected"
                } else {
                    "Phone controller  ·  2 ↑   4 ←   6 →   8 ↓   5 Select"
                },
                16.,
                MINT,
            ));
        }
        let inner_width = if side && inviting {
            (width - if tv { 304. } else { 242. }).max(260.)
        } else {
            width
        };
        let inner_height = (height - 78.).max(165.);
        body = match play {
            Play::Setup(_) => unreachable!(),
            Play::Maker(m) => body.child(m.view(inner_width, inner_height, cx)),
            Play::Extra(m) => body.child(m.view(inner_width, inner_height, cx)),
            Play::Arcade(a) => body.child(a.view(inner_width, inner_height, g.cursor, cx)),
            Play::Table(t) => body.child(t.view(inner_width, inner_height, g.cursor, cx)),
            Play::Party(p) => {
                body.child(p.view(inner_width, inner_height, g.cursor, g.room.as_ref(), cx))
            }
            Play::Chip(_) if (CLASSICS..PARTIES).contains(&g.index) => {
                let i = g.index - CLASSICS;
                let picture = (inner_width - if side { 294. } else { 36. })
                    .min(if side {
                        (inner_height - 85.) * 2.
                    } else {
                        (inner_height - 267.) * 2.
                    })
                    .clamp(164., 820.);
                let mut panel = div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .when(!side, |d| d.flex_col());
                if let Some(frame) = &g.image {
                    panel = panel.child(img(frame.clone()).w(px(picture)).h(px(picture * 0.5)))
                }
                body.child(panel.child(collection::controls_at(i, g.cursor, cx)))
            }
            Play::Light(_) | Play::Pairs(_) => body.child(self.game_grid(size, cx)),
            Play::Run(r) => body.child(
                self.course(
                    r,
                    ((inner_width - 46.) / 5.)
                        .min((height - if tight { 175. } else { 244. }) / 4.55)
                        .clamp(26., 100.),
                    cx,
                ),
            ),
            Play::Quiz(q) => body.child(self.answers(q, size.min(92.), cx)),
            Play::Receive => {
                if let Some(r) = &g.room
                    && !inviting
                {
                    let d = body.child(text(r.label(), 18., MINT));
                    if r.received() {
                        d.child(action("accept-cart", "Add and play", true, "enter", cx))
                            .child(text("Back to cancel", 14., MUTED))
                    } else {
                        d
                    }
                } else {
                    body
                }
            }
            Play::Lobby => body,
            Play::Display if inviting || g.image.is_none() => body,
            Play::Display if phone => {
                let size = (inner_width - 36.).min((height - 172.) * 2.).max(160.);
                body.child(
                    img(g.image.as_ref().unwrap().clone())
                        .w(px(size))
                        .h(px(size / 2.)),
                )
            }
            Play::Chip(_) | Play::Display => {
                let display = (inner_width - if side { 284. } else { 36. })
                    .min(if side {
                        (height - 157.) * 2.
                    } else {
                        height * 0.53
                    })
                    .clamp(160., 570.);
                let keys = if side {
                    ((height - 184.) / 4.).clamp(38., 56.)
                } else {
                    ((height - display / 2. - 190.) / 4.).clamp(40., 62.)
                };
                let mut panel = div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .when(!side, |d| d.flex_col());
                if let Some(frame) = &g.image {
                    panel = panel.child(img(frame.clone()).w(px(display)).h(px(display / 2.)))
                }
                body.child(panel.child(self.game_grid(keys, cx)))
            }
            Play::Nes(game) => {
                let controls = !inviting
                    && !g.room.as_ref().is_some_and(room::Room::phone_one)
                    && !android_tv
                    && !cfg!(target_os = "tvos")
                    && (search_input::touch_first()
                        || cfg!(target_family = "wasm") && g.pad.status & 128 == 0);
                let ratio = game.aspect();
                let horizontal = controls && width > 600. && height < 570.;
                let h = (height
                    - if tight { 121. } else { 165. }
                    - if controls && !horizontal { 158. } else { 0. })
                .min((inner_width - if horizontal { 306. } else { 32. }) / ratio)
                .max(100.);
                let mut panel = div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .when(!horizontal, |d| d.flex_col());
                if let Some(frame) = &g.image
                    && !inviting
                {
                    panel = panel.child(if self.games.theater {
                        self.room.game_picture(frame.clone(), h * ratio, h, ratio)
                    } else {
                        div().child(img(frame.clone()).w(px(h * ratio)).h(px(h)))
                    })
                }
                if controls {
                    panel = panel.child(console_pad(cx))
                }
                body.child(panel)
            }
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Play::External => body
                .max_w(px(inner_width))
                .child(text(g.rows[g.index].description.clone(), 18., WHITE))
                .when_some(
                    g.personal
                        .get(g.index.saturating_sub(BUILTINS))
                        .and_then(|game| match game {
                            Personal::Nes(path)
                            | Personal::Handheld(path)
                            | Personal::Cart(_, path)
                            | Personal::Emulator(path) => Some(path),
                            _ => None,
                        }),
                    |d, path| {
                        d.child(
                            text(emulator::label(path), 15., MUTED)
                                .max_w_full()
                                .text_center(),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .justify_center()
                                .gap_2()
                                .child(action(
                                    "choose-emulator",
                                    "Choose emulator",
                                    false,
                                    "choose-emulator",
                                    cx,
                                ))
                                .child(action(
                                    "default-emulator",
                                    "Use default app",
                                    false,
                                    "default-emulator",
                                    cx,
                                )),
                        )
                    },
                )
                .when(!g.notice.is_empty(), |d| {
                    d.child(text(g.notice.clone(), 15., MINT).text_center())
                })
                .child(action("handoff", "Open", true, "enter", cx))
                .child(action("cancel-handoff", "Cancel", false, "escape", cx)),
        };
        if done && !matches!(play, Play::Quiz(_)) {
            let msg = match play {
                Play::Light(_) => "All lights connected",
                Play::Pairs(b) => match b.score[0].cmp(&b.score[1]) {
                    std::cmp::Ordering::Equal => "Tie game",
                    std::cmp::Ordering::Greater => "Player 1 wins",
                    _ => "Player 2 wins",
                },
                Play::Chip(_) => "Stopped. Check CHIP-8 compatibility.",
                Play::Nes(_) => "Program stopped. Check game compatibility.",
                _ => "End of run",
            };
            body = body.child(text(msg, 18., MINT));
            if !matches!(play, Play::Run(_)) {
                body = body.child(action("replay", "Play again", true, "enter", cx))
            }
        }
        let mut stage = div()
            .flex()
            .flex_none()
            .gap_3()
            .items_center()
            .my_auto()
            .when(!side, |d| d.flex_col())
            .child(body);
        if let Some(room) = invitation {
            let mut invite = div().flex().flex_col().gap_2().items_center().child(
                text(room.label(), 16., MINT)
                    .max_w(px(if tv { 250. } else { 184. }))
                    .text_center(),
            );
            if let Some(qr) = &room.qr {
                let size = if matches!(
                    play,
                    Play::Lobby | Play::Receive | Play::Nes(_) | Play::Display
                ) {
                    // These rooms hide the game until all requested ports are present.
                    let reserve = if side { 170. } else { 264. };
                    let available = (height - reserve).max(224.).min(width - 46.).min(if tv {
                        464.
                    } else {
                        344.
                    });
                    scan_size(qr.size(0).width.0, w.scale_factor(), available)
                } else if tv {
                    244.
                } else {
                    180.
                };
                invite = invite
                    .child(img(qr.clone()).flex_none().size(px(size)))
                    .child(text("Scan to join  ·  Keep this private", 14., WHITE))
            }
            if side
                && matches!(
                    play,
                    Play::Lobby | Play::Receive | Play::Nes(_) | Play::Display
                )
            {
                stage = stage.max_w(px(width - 38.));
                invite = invite.flex_none();
            }
            stage = stage.child(invite);
        }
        root = root.child(content.child(stage));
        root
    }
}

impl Games {
    fn has_help(&self) -> bool {
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        if matches!(self.play, Some(Play::External)) {
            return false;
        }
        true
    }
}

fn console_pad(cx: &mut Context<Bluefin>) -> gpui::Div {
    let mut panel = div().flex().flex_col().items_center().gap_1();
    for row in [
        vec![("↑", "up"), ("Start", "enter"), ("Select", "space")],
        vec![
            ("←", "left"),
            ("↓", "down"),
            ("→", "right"),
            ("B", "z"),
            ("A", "x"),
        ],
    ] {
        let mut strip = div().flex().gap_1();
        for (label, key) in row {
            strip = strip.child(
                div()
                    .id(key)
                    .min_w(px(48.))
                    .px_2()
                    .h(px(48.))
                    .rounded(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(if key == "x" || key == "z" {
                        0x216964
                    } else {
                        PANEL
                    }))
                    .child(text(label, 19., WHITE))
                    .cursor_pointer()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |app, _, _, cx| app.game_key(key, cx)),
                    )
                    .on_mouse_up(
                        gpui::MouseButton::Left,
                        cx.listener(move |app, _, _, _| {
                            if let Some(Play::Nes(game)) = &mut app.games.play {
                                game.key(key, false)
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        gpui::MouseButton::Left,
                        cx.listener(move |app, _, _, _| {
                            if let Some(Play::Nes(game)) = &mut app.games.play {
                                game.key(key, false)
                            }
                        }),
                    ),
            )
        }
        panel = panel.child(strip);
    }
    panel
}

#[cfg(all(test, feature = "render-tests"))]
mod theater_tests {
    use super::*;
    use gpui::{HeadlessAppContext, KeyDownEvent, Keystroke, PlatformInput};

    #[test]
    fn theater_switch_preserves_cartridge_and_menu_selection_stays_visible() {
        for (width, height) in [(390., 844.), (844., 390.), (1280., 720.)] {
            let mut app = HeadlessAppContext::new(gpui_platform::bench_text_system());
            let window = app
                .open_window(gpui::size(px(width), px(height)), |w, cx| {
                    cx.new(|cx| {
                        let mut root = Bluefin::new(w, cx);
                        root.browse(Shelf::Games);
                        root.in_menu = false;
                        root.games.play_example(samples::System::Nes);
                        root
                    })
                })
                .unwrap();
            let original = window
                .update(&mut app, |root, _, _| {
                    let Some(Play::Nes(game)) = &root.games.play else {
                        panic!()
                    };
                    &**game as *const _ as usize
                })
                .unwrap();
            app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
            // Send the actual focused input event so the presentation shortcut
            // runs through the same listener as an external keyboard.
            for _ in 0..2 {
                app.update_window(window.into(), |_, w, cx| {
                    w.dispatch_event(
                        PlatformInput::KeyDown(KeyDownEvent {
                            keystroke: Keystroke::parse("r").unwrap(),
                            is_held: false,
                            prefer_character_input: false,
                        }),
                        cx,
                    );
                    w.draw(cx).clear(cx)
                })
                .unwrap();
                window
                    .update(&mut app, |root, _, _| {
                        let Some(Play::Nes(game)) = &root.games.play else {
                            panic!()
                        };
                        assert_eq!(&**game as *const _ as usize, original);
                    })
                    .unwrap();
            }
            window
                .update(&mut app, |root, _, cx| {
                    assert!(!root.games.theater);
                    root.game_key("escape", cx);
                })
                .unwrap();
            app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
            // Moving to every menu action must scroll its actual hit bounds
            // into view on both phone orientations and a TV viewport.
            for _ in 0..12 {
                window
                    .update(&mut app, |root, _, cx| root.game_key("down", cx))
                    .unwrap();
                app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                    .unwrap();
                window
                    .update(&mut app, |root, _, _| {
                        let selected = root.games.pause.unwrap();
                        let child = selected + 1 + usize::from(!root.games.notice.is_empty());
                        let scroll = &root.games.menu_scroll;
                        let bounds = scroll.bounds_for_item(child).unwrap();
                        let y = bounds.bottom() + scroll.offset().y;
                        assert!(y <= px(height), "option below viewport at {y:?}");
                    })
                    .unwrap();
            }
            let (point, before) = window
                .update(&mut app, |root, _, _| {
                    let index = root
                        .games
                        .options()
                        .iter()
                        .position(|label| *label == "Switch flat / theater")
                        .unwrap();
                    root.games
                        .menu_scroll
                        .scroll_to_item(index + 1 + usize::from(!root.games.notice.is_empty()));
                    (index, root.games.theater)
                })
                .unwrap();
            app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
            let center = window
                .update(&mut app, |root, _, _| {
                    root.games
                        .menu_scroll
                        .bounds_for_item(point + 1 + usize::from(!root.games.notice.is_empty()))
                        .unwrap()
                        .center()
                        + root.games.menu_scroll.offset()
                })
                .unwrap();
            for phase in [gpui::TouchPhase::Started, gpui::TouchPhase::Ended] {
                app.update_window(window.into(), |_, w, cx| {
                    w.dispatch_event(
                        PlatformInput::Touch(gpui::TouchEvent {
                            id: gpui::TouchId(1),
                            phase,
                            position: center,
                            predicted_position: None,
                            force: None,
                        }),
                        cx,
                    );
                    w.draw(cx).clear(cx);
                })
                .unwrap();
            }
            window
                .update(&mut app, |root, _, _| {
                    assert_ne!(root.games.theater, before)
                })
                .unwrap();
        }
    }
}
