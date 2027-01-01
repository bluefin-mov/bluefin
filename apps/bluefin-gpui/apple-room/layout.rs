//! The embedded hosts need to operate AVPlayer without sending media or
//! credentials to a WebView. Read the action groups from the same static
//! templates the browser embeds. The result lives for the process lifetime.
use super::{Label, catalog, player_layout as ui};
use std::sync::OnceLock;

fn keys(markup: &str, attribute: &str) -> Vec<String> {
    markup
        .split("<button ")
        .skip(1)
        .map(|tag| tag.split_once('>').unwrap().0)
        .filter(|tag| !tag.contains("data-radio"))
        .map(|tag| {
            tag.split_once(attribute)
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap()
                .to_owned()
        })
        .collect()
}

fn layout() -> &'static str {
    static JSON: OnceLock<String> = OnceLock::new();
    JSON.get_or_init(|| {
        let room = include_str!("../assets/room.html");
        let transport = include_str!("../assets/transport.html");
        let section = |start: &str, end: &str| {
            let part = room.split_once(start).unwrap().1.split_once(end).unwrap().0;
            keys(part, "data-key=\"")
        };
        serde_json::json!({
            "outputs": section("class=\"group outputs\"", "class=\"guide\""),
            "transport": keys(transport, "data-action=\""),
            "toolbar": keys(room.split_once("class=\"toolbar\"").unwrap().1, "data-key=\""),
            "view": section("id=\"room-view\"", "id=\"room-lighting\""),
            "lighting": section("id=\"room-lighting\"", "id=\"room-volume\""),
            "rooms": catalog::TV_ORDER,
            "fixtures": (0..6).map(super::geometry::fixtures::names).collect::<Vec<_>>(),
            "interiors": (0..catalog::TELEVISIONS.len()).map(catalog::television_room).collect::<Vec<_>>(),
            "previewWidth": ui::PREVIEW_WIDTH, "previewHeight": ui::PREVIEW_HEIGHT,
            "height": ui::BAR_HEIGHT, "maxWidth": ui::BAR_LIMIT, "clearance": ui::NAV_CLEARANCE,
            "hues": ui::HUES.len()
        })
        .to_string()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn bluefin_room_layout() -> Label {
    let s = layout();
    Label {
        bytes: s.as_ptr(),
        len: s.len(),
    }
}

#[test]
fn web_and_native_controls_share_the_room_templates() {
    let value: serde_json::Value = serde_json::from_str(layout()).unwrap();
    for (group, expected) in [
        ("outputs", "expand pip airplay party mic"),
        ("transport", "restart rewind play forward guide:next tracks cc guide:audio guide:subtitles guide:favorite speed more-local guide:more"),
        ("toolbar", "picture lighting collapse remote view"),
        (
            "view",
            "panel-done rooms-on rooms-off rooms-auto home zoom-tv far near spin skyline receiver walk explore vr ar lines curve native",
        ),
        (
            "lighting",
            "panel-done fade bulb-reset bulb-edit bulb-cancel bulb-delete bulb-save",
        ),
    ] {
        assert_eq!(
            value[group],
            serde_json::json!(expected.split_whitespace().collect::<Vec<_>>())
        );
    }
    let mut order = catalog::TV_ORDER.map(catalog::television_room);
    order.sort_unstable();
    assert_eq!(order, [0, 2, 3, 4, 5]);
}
