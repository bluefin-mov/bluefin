//! Pinned original CC0 games from the CHIP-8 Community Archive.
//! Provenance, full source and the archive's grant accompany the ROM arrays.
use super::view::{MINT, PANEL, WHITE, text};
use super::*;
mod roms;
pub(super) const CATALOG: [(&str, &str, &str); 7] = [
    (
        "caveexplorer",
        "Cave Explorer",
        "Explore caves, move crates and solve an interconnected world.",
    ),
    (
        "glitchghost",
        "Glitch Ghost",
        "Guide trespassers through a cemetery with a friendly ghost.",
    ),
    (
        "flightrunner",
        "Flight Runner",
        "Steer a plane through an endless flight course.",
    ),
    (
        "knumberknower",
        "Knumber Knower",
        "Compare numbers in an increasingly surprising typeface.",
    ),
    (
        "tank",
        "Tank!",
        "Two players adjust aim and trade artillery shots.",
    ),
    (
        "masquer8",
        "Masquer8",
        "Match cuttlefish patterns and hide from a shark.",
    ),
    (
        "danm8ku",
        "Danm8ku",
        "Dodge eight waves of bullet patterns.",
    ),
];
const ROMS: [&[u8]; 7] = [
    roms::ROM0,
    roms::ROM1,
    roms::ROM2,
    roms::ROM3,
    roms::ROM4,
    roms::ROM5,
    roms::ROM6,
];
pub(super) fn start(i: usize) -> Box<chip::Machine> {
    let mut vm = chip::Machine::new(ROMS[i]).expect("validated built-in CHIP-8 program");
    vm.configure(
        [20, 200, 15, 15, 200, 15, 1000][i],
        false,
        true,
        i == 3,
        i == 3,
        i == 3,
    );
    Box::new(vm)
}
pub(super) fn author(i: usize) -> &'static str {
    [
        "John Earnest",
        "Jackie Kircher",
        "TodPunk",
        "John Earnest",
        "Rectus",
        "Chromatophore",
        "buffi",
    ][i]
}
pub(super) fn help(i: usize) -> &'static str {
    [
        "Move with arrows. Select picks up or drops a crate. Reset restarts a puzzle. Select advances dialogs.",
        "Move with arrows. Select starts the game or haunts a trespasser.",
        "Steer with all four directions. Stay inside the tunnel and avoid the walls.",
        "Left means greater, Select means equal, Right means less. Select advances dialogs.",
        "Pass the controls each turn. Left/Right adjust angle, Up/Down adjust power, Select fires.",
        "Use the pattern keypad to change your camouflage. F checks your match or continues. Arrows move the keypad focus and Select presses it.",
        "Move with arrows to dodge. Select starts and advances dialogs.",
    ][i]
}
pub(super) fn key(i: usize, vm: &mut chip::Machine, key: &str, cursor: &mut usize) {
    if let Some(k) = key
        .strip_prefix("hex")
        .and_then(|s| u8::from_str_radix(s, 16).ok())
        .filter(|k| *k < 16)
    {
        vm.press(k);
        return;
    }
    if i == 5 {
        if let Some(d) = ["up", "down", "left", "right"]
            .iter()
            .position(|s| *s == key)
        {
            *cursor = super::boards::step(*cursor, d).unwrap_or(*cursor)
        } else if matches!(key, "enter" | "space") {
            vm.press(chip::KEYS[(*cursor).min(15)])
        }
        return;
    }
    let k = match key {
        "left" => Some(7),
        "right" => Some(9),
        "up" => Some(5),
        "down" => Some(8),
        "enter" | "space" => Some(match i {
            0 | 1 => 6,
            4 => 14,
            _ => 5,
        }),
        "reset" => Some(4),
        _ => None,
    };
    if let Some(k) = k {
        vm.press(k)
    }
}
fn button(
    label: &'static str,
    key: &'static str,
    cx: &mut Context<Bluefin>,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(key)
        .flex_none()
        .min_w(px(44.))
        .h(px(42.))
        .px_3()
        .rounded(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(PANEL))
        .cursor_pointer()
        .child(text(label, 16., WHITE))
        .on_click(cx.listener(move |app, _, _, cx| app.game_key(key, cx)))
}
pub(super) fn controls_at(i: usize, cursor: usize, cx: &mut Context<Bluefin>) -> gpui::Div {
    let mut out = div().flex().flex_col().items_center().gap_1();
    if i == 5 {
        for y in 0..4 {
            let mut row = div().flex().gap_1();
            for x in 0..4 {
                let k = chip::KEYS[y * 4 + x] as usize;
                let label = [
                    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "A", "B", "C", "D", "E", "F",
                ][k];
                let key = [
                    "hex0", "hex1", "hex2", "hex3", "hex4", "hex5", "hex6", "hex7", "hex8", "hex9",
                    "hexa", "hexb", "hexc", "hexd", "hexe", "hexf",
                ][k];
                row = row.child(button(label, key, cx).when(y * 4 + x == cursor, |d| {
                    d.border_2().border_color(rgb(MINT))
                }));
            }
            out = out.child(row);
        }
        return out;
    }
    if matches!(i, 0 | 1 | 2 | 4 | 6) {
        out = out.child(button(if i == 4 { "Power +" } else { "Up" }, "up", cx))
    }
    let mut row = div().flex().gap_1();
    row = row.child(button(
        if i == 3 {
            "Greater"
        } else if i == 4 {
            "Angle +"
        } else {
            "Left"
        },
        "left",
        cx,
    ));
    row = row.child(button(
        if i == 3 {
            "Equal / Start"
        } else if i == 4 {
            "Fire"
        } else if i == 0 {
            "Lift / drop"
        } else if i == 1 {
            "Haunt"
        } else if i == 2 {
            "Climb"
        } else {
            "Start"
        },
        "enter",
        cx,
    ));
    row = row.child(button(
        if i == 3 {
            "Less"
        } else if i == 4 {
            "Angle −"
        } else {
            "Right"
        },
        "right",
        cx,
    ));
    out = out.child(row);
    if matches!(i, 0 | 1 | 2 | 4 | 6) {
        out = out.child(button(if i == 4 { "Power −" } else { "Down" }, "down", cx))
    }
    if i == 0 {
        out = out.child(button("Reset puzzle", "reset", cx))
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_curated_game_runs_with_its_archive_profile() {
        for i in 0..7 {
            let mut vm = start(i);
            for t in 0..1200 {
                if t % 30 == 0 {
                    key(i, &mut vm, "enter", &mut 0)
                }
                if t % 17 == 0 {
                    key(
                        i,
                        &mut vm,
                        ["left", "up", "right", "down"][t / 17 % 4],
                        &mut 0,
                    )
                }
                vm.tick(1000. / 60.);
                assert!(!vm.stopped, "{} stopped on frame {t}", CATALOG[i].1);
            }
            assert!(
                vm.screen.iter().any(|r| *r != 0),
                "{} produced no picture",
                CATALOG[i].1
            );
        }
    }
}
