use super::*;
use bluefin_contract::music_services::{ImportFormat, ImportRequest, import_playlist};

#[test]
fn apple_xml_follows_playlist_order_counts_missing_and_drops_paths() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>Tracks</key><dict>
<key>10</key><dict><key>Name</key><string>Open</string><key>Artist</key><string>A</string><key>Location</key><string>file:///omit</string></dict>
<key>11</key><dict><key>Name</key><string>Sun &amp; Moon</string><key>Artist</key><string>B</string><key>Total Time</key><integer>124000</integer></dict>
</dict><key>Playlists</key><array>
<dict><key>Name</key><string>Mix</string><key>Playlist Items</key><array>
<dict><key>Track ID</key><integer>11</integer></dict><dict><key>Track ID</key><integer>99</integer></dict>
<dict><key>Track ID</key><integer>10</integer></dict><dict><key>Track ID</key><integer>11</integer></dict>
</array></dict></array></dict></plist>"#;
    let list = read(xml.as_bytes(), "Ignored").unwrap().remove(0);
    let text = encode(&list).unwrap();
    assert!(!text.contains("omit"));
    let result = import_playlist(&ImportRequest {
        format: ImportFormat::Json,
        text,
    })
    .unwrap();
    assert_eq!(result.name, "Mix");
    assert_eq!(result.skipped, 1);
    assert_eq!(
        result
            .tracks
            .iter()
            .map(|t| t.title.as_str())
            .collect::<Vec<_>>(),
        ["Sun & Moon", "Open", "Sun & Moon"]
    );
    assert_eq!(result.tracks[0].duration_ms, Some(124000));
    assert_eq!(result.tracks[1].id, "import-2");
}

#[test]
fn xspf_uses_creator_and_title_and_never_a_location() {
    let xml = r#"<playlist xmlns="http://xspf.org/ns/0/"><title>List</title><trackList>
<track><title>Song</title><creator>Singer</creator><location>https://invalid.example/omit</location><duration>210999</duration></track>
<track><location>file:///omit</location></track></trackList></playlist>"#;
    let list = read(xml.as_bytes(), "Ignored").unwrap().remove(0);
    assert_eq!(list.name, "List");
    assert_eq!(list.tracks[0].duration_ms, Some(210999));
    assert_eq!(list.skipped, 1);
    assert!(!encode(&list).unwrap().contains("omit"));
}

#[test]
fn both_utf16_byte_orders_and_spotify_json_reach_strict_import() {
    for code in [u16::to_le_bytes, u16::to_be_bytes] {
        let text = "\u{feff}Name\tArtist\tLocation\rBlue\tBjörk\tfile:///omit\r";
        let bytes = text.encode_utf16().flat_map(code).collect::<Vec<_>>();
        let list = read(&bytes, "Mix").unwrap().remove(0);
        assert_eq!(list.tracks[0].artists, ["Björk"]);
        assert!(!encode(&list).unwrap().contains("omit"));
    }
    let json = r#"{"playlists":[{"name":"A","items":[{"track":{"trackName":"One","artistName":"B","trackUri":"omit"}}]},{"name":"B","items":[{"track":{"trackName":"Two","artistName":"A"}}]}]}"#;
    let lists = read(json.as_bytes(), "").unwrap();
    assert_eq!(lists.len(), 2);
    assert!(!encode(&lists[0]).unwrap().contains("omit"));
    assert_eq!(lists[1].tracks[0].title, "Two");
}

#[test]
fn invalid_encoding_dtd_and_oversized_exports_fail() {
    for text in [
        "<!DOCTYPE plist [<!ENTITY file SYSTEM 'file:///private'>]><plist/>",
        "<!DOCTYPE playlist SYSTEM 'https://invalid.example/omit'><playlist/>",
        "<plist><dict><key>Tracks</key></dict></plist>",
        "<other/>",
    ] {
        assert!(read(text.as_bytes(), "").is_err());
    }
    for bytes in [
        vec![255],
        vec![255, 254, 0],
        vec![255, 254, 0, 216],
        vec![0; MAX_EXPORT_BYTES + 1],
    ] {
        assert!(read(&bytes, "").is_err());
    }
}
