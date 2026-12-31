//! Original platform illustrations. These are drawn from simple geometry and
//! contain no manufacturer marks, game screenshots or downloaded artwork.
use super::*;

fn palette(system: System) -> (u32, u32, &'static str) {
    match system {
        System::Nes => (0xb65b51, 0x3d263d, "8 BIT"),
        System::GameBoy => (0x69854b, 0x1d433f, "POCKET"),
        System::Color => (0x7960bc, 0x24335e, "COLOR"),
        System::Chip => (0x218778, 0x123b48, "CLASSIC"),
        System::SuperChip => (0xa37537, 0x382c4d, "SUPER"),
        System::Cart(cartridge::Kind::MasterSystem) => (0xb64f66, 0x382a4d, "8 BIT"),
        System::Cart(cartridge::Kind::GameGear) => (0x497fbb, 0x163c5e, "POCKET"),
        System::Cart(cartridge::Kind::Sg1000) => (0x877eaa, 0x273451, "ARCADE"),
        System::Cart(cartridge::Kind::PcEngine) => (0xcf8c49, 0x5a3443, "HUCARD"),
    }
}

pub(super) fn caption(system: System) -> &'static str {
    palette(system).2
}

pub(super) fn system(system: System, size: f32) -> gpui::Div {
    let (start, end, _) = palette(system);
    let handheld = matches!(system, System::GameBoy | System::Color);
    let path = match system {
        System::Nes => {
            "M12 39h72v36H12zM12 49h72M22 57h16v10H22zM49 42h25M49 46h25M60 63h15M69 59v8M19 43h7M39 75v6M60 75v6"
        }
        System::GameBoy | System::Color => {
            "M28 12h40v67l-9 9H28zM34 20h28v29H34zM40 58v18M31 67h18M56 58h1M63 65h1M39 81h10"
        }
        System::Chip | System::SuperChip => {
            "M17 18h62v47H17zM22 23h52v36H22zM33 40h9M51 40h9M44 32v16M35 65v7M61 65v7M13 75h70l5 9H8zM21 79h8M34 79h8M47 79h8M60 79h8"
        }
        System::Cart(cartridge::Kind::MasterSystem) => {
            "M11 42h74v31H11zM20 47h35M20 52h35M20 57h35M66 50h9M66 57h9M26 73v8M70 73v8M18 32h60l-8 10H26z"
        }
        System::Cart(cartridge::Kind::GameGear) => {
            "M12 29h72v40H12zM32 35h30v27H32zM22 43v13M16 49h13M71 43h1M78 51h1M39 28v-6h16v6"
        }
        System::Cart(cartridge::Kind::Sg1000) => {
            "M12 38h72v36H12zM29 42h39v13H29zM18 63h16M26 56v14M66 62h1M75 67h1M21 38V28h51v10"
        }
        System::Cart(cartridge::Kind::PcEngine) => {
            "M19 30h58v42H19zM28 37h27v18H28zM62 40h8M62 46h8M30 63h25M19 48h-8v32h74V48h-8M30 21h38v9H30z"
        }
    };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96"><g stroke="black" fill="none" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M10 17h8M14 13v8M80 19h4M82 17v4M8 86h80" opacity=".35"/><path d="{path}"/></g></svg>"#
    );
    div()
        .flex_none()
        .size(px(size))
        .rounded(px(size * if handheld { 0.16 } else { 0.20 }))
        .overflow_hidden()
        .bg(linear_gradient(
            140.,
            linear_color_stop(rgb(start), 0.),
            linear_color_stop(rgb(end), 1.),
        ))
        .child(
            gpui::svg()
                .data(svg.as_bytes())
                .size_full()
                .text_color(rgb(WHITE)),
        )
}

pub(super) fn for_entry(entry: Row, games: &Games) -> Option<System> {
    match entry {
        #[cfg(not(target_os = "tvos"))]
        Row::Route(shelf::Route::Homebrew(pick)) => Some(pick.system),
        Row::Choose(s) | Row::Example(s) => Some(s),
        Row::Game(i) if i >= CLASSICS && i < PARTIES => Some(System::Chip),
        Row::Game(i) if i >= BUILTINS => match games.personal.get(i - BUILTINS)? {
            Personal::MemoryNes(_) => Some(System::Nes),
            Personal::MemoryCart(k, _) => Some(System::Cart(*k)),
            Personal::MemoryHandheld(data) => {
                Some(if matches!(data.get(0x143), Some(0x80 | 0xc0)) {
                    System::Color
                } else {
                    System::GameBoy
                })
            }
            Personal::Chip(_) => Some(System::Chip),
            Personal::SuperChip(_) => Some(System::SuperChip),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Nes(_) => Some(System::Nes),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Cart(k, _) => Some(System::Cart(*k)),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Handheld(path) => Some(
                if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("gbc"))
                {
                    System::Color
                } else {
                    System::GameBoy
                },
            ),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(all(test, feature = "render-tests"))]
mod tests {
    use super::*;
    use gpui::HeadlessAppContext;

    #[test]
    fn illustrated_system_collections_keep_every_controller_destination_visible() {
        for (width, height, television) in [
            (320., 568., false),
            (390., 844., false),
            (1280., 720., true),
        ] {
            let mut app = HeadlessAppContext::new(gpui_platform::bench_text_system());
            let window = app
                .open_window(size(px(width), px(height)), |w, cx| {
                    cx.set_reduce_motion(true);
                    cx.new(|cx| {
                        let mut root = Bluefin::new(w, cx);
                        root.television = television;
                        root.browse(Shelf::Games);
                        root.in_menu = false;
                        root.game_group(Group::Emulators, cx);
                        root
                    })
                })
                .unwrap();
            for expected in 0..9 {
                app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                    .unwrap();
                window
                    .update(&mut app, |root, _, _| {
                        assert_eq!(root.selected, expected);
                        assert!(matches!(root.games.shelf()[expected], Row::Choose(_)));
                        let row = root.scroll.bounds_for_item(expected + 1).unwrap();
                        let bottom = row.bottom() + root.scroll.offset().y;
                        assert!(
                            bottom
                                <= px(height
                                    - if television {
                                        0.
                                    } else {
                                        player_layout::NAV_CLEARANCE
                                    }
                                    + 1.),
                            "{width} wide, system {expected} bottom {bottom:?}"
                        );
                    })
                    .unwrap();
                if expected < 8 {
                    window
                        .update(&mut app, |root, w, cx| {
                            root.key(
                                &KeyDownEvent {
                                    keystroke: gpui::Keystroke::parse("down").unwrap(),
                                    is_held: false,
                                    prefer_character_input: false,
                                },
                                w,
                                cx,
                            );
                        })
                        .unwrap();
                }
            }
        }
    }
}
