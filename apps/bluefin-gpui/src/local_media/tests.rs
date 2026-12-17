use super::*;
use futures_util::FutureExt;
use std::future::Future;

impl Source for &[u8] {
    fn len(&self) -> u64 {
        <[u8]>::len(self) as u64
    }
    async fn read(&self, at: u64, count: usize) -> Option<Vec<u8>> {
        assert!(count <= LIMIT);
        Some(
            self.get(usize::try_from(at).ok()?..)?
                .iter()
                .take(count)
                .copied()
                .collect(),
        )
    }
}
fn ready<T>(f: impl Future<Output = T>) -> T {
    f.now_or_never().expect("in-memory read")
}
fn read(file: &[u8], extra: Option<&[u8]>) -> Value {
    ready(lyrics(Some(&file), extra.as_ref()))
}
fn format(file: &[u8]) -> Value {
    ready(quality(&file)).unwrap_or_else(|| json!({}))
}
fn atom(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&((body.len() + 8) as u32).to_be_bytes()[..], name, body].concat()
}
fn frame(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [
        name.as_slice(),
        &(body.len() as u32).to_be_bytes(),
        &[0, 0],
        body,
    ]
    .concat()
}
fn song() -> Vec<u8> {
    let text = [
        b"\x03eng\x02\x01\0Sea\0".as_slice(),
        &2250u32.to_be_bytes(),
        b"Wind\0",
        &90000u32.to_be_bytes(),
    ]
    .concat();
    let frames = [
        frame(b"TIT2", b"\x03Offshore"),
        frame(b"TPE1", b"\x03The Tides"),
        frame(b"USLT", b"\x03eng\0Plain lyrics"),
        frame(b"TXXX", b"\x03lyrics\0[00:01.25]Under the moon"),
        frame(b"SYLT", &text),
    ]
    .concat();
    [
        b"ID3\x03\0\0\0\0".as_slice(),
        &[(frames.len() >> 7) as u8, (frames.len() & 127) as u8],
        &frames,
    ]
    .concat()
}
#[test]
fn sidecars_survive_bad_tags_and_keep_precedence() {
    let song = song();
    let sidecar = b"\xef\xbb\xbfOther";
    assert_eq!(
        read(&song, Some(sidecar)),
        json!({"title":"Offshore","artist":"The Tides",
       "lyrics":["Other","Plain lyrics","[00:01.25]Under the moon","[0:02.250]Sea\n[1:30.000]Wind"]})
    );
    assert_eq!(
        read(&song[..12], Some(b"\xff\xfeA\0")),
        json!({"lyrics":["A"]})
    );
    assert_eq!(read(&[], Some(b"\xfe\xff\0A")), json!({"lyrics":["A"]}));
    assert_eq!(
        read(&[], Some(&vec![b'a'; TEXT * 2 + 1])),
        json!({"lyrics":[]})
    );
}

fn samples() -> [Vec<u8>; 3] {
    let mut notes = [0u32.to_le_bytes(), 3u32.to_le_bytes()].concat();
    for line in [
        "ARTIST=Band",
        "TITLE=Song",
        "LYRICS=[00:01.25]Under the moon",
    ] {
        notes.extend((line.len() as u32).to_le_bytes());
        notes.extend(line.as_bytes());
    }
    let flac = [
        b"fLaC".as_slice(),
        &(0x84000000u32 + notes.len() as u32).to_be_bytes(),
        &notes,
    ]
    .concat();
    let opus = [
        b"OggS".as_slice(),
        &[0; 22],
        &[2, 8, notes.len() as u8 + 8],
        b"OpusHeadOpusTags",
        &notes,
    ]
    .concat();
    let entry = |key, value: &[u8]| {
        atom(
            key,
            &atom(
                b"data",
                &[1u32.to_be_bytes().as_slice(), &[0; 4], value].concat(),
            ),
        )
    };
    let list = atom(
        b"ilst",
        &[
            entry(b"\xa9nam", b"Song"),
            entry(b"\xa9ART", b"Band"),
            entry(b"\xa9lyr", b"[00:01.25]Under the moon"),
        ]
        .concat(),
    );
    let m4a = [
        atom(b"ftyp", &[0; 4]),
        atom(b"mdat", &[0; 90]),
        atom(
            b"moov",
            &atom(b"udta", &atom(b"meta", &[&[0; 4][..], &list].concat())),
        ),
    ]
    .concat();
    [flac, opus, m4a]
}
#[test]
fn flac_opus_and_m4a_preserve_lyrics() {
    for file in samples() {
        assert_eq!(
            read(&file, None),
            json!({"artist":"Band","title":"Song","lyrics":["[00:01.25]Under the moon"]})
        );
    }
}
#[test]
fn hostile_offsets_and_truncation_do_not_panic_or_invent_codecs() {
    for bad in [
        &[][..],
        &[255, 251, 144],
        &[0, 0, 0, 7, 102, 116, 121, 112],
        b"ID3\x03\0\0\x7f\x7f\x7f\x7f",
        b"\0\0\0\x08ftyp\0\0\0\x01moov\xff\xff\xff\xff\xff\xff\xff\xff",
    ] {
        assert_eq!(format(bad), json!({}));
        assert_eq!(read(bad, None), json!({"lyrics":[]}));
    }
    for mut file in samples().into_iter().chain([song()]) {
        for n in 0..file.len() {
            let _ = read(&file[..n], None);
            let _ = format(&file[..n]);
            file[n] ^= 255;
            let _ = read(&file, None);
            let _ = format(&file);
            file[n] ^= 255;
        }
    }
}
#[test]
fn leaves_large_payloads_in_the_browser() {
    struct Sparse;
    const END: u64 = (1u64 << 33) + 32;
    impl Source for Sparse {
        fn len(&self) -> u64 {
            END + 8
        }
        async fn read(&self, at: u64, n: usize) -> Option<Vec<u8>> {
            let first = [
                atom(b"ftyp", &[0; 8]),
                1u32.to_be_bytes().to_vec(),
                b"mdat".to_vec(),
                (END - 16).to_be_bytes().to_vec(),
            ]
            .concat();
            assert!(n <= 512);
            match at {
                0 | 16 => Some(
                    first[at as usize..]
                        .iter()
                        .copied()
                        .chain(std::iter::repeat(0))
                        .take(n)
                        .collect(),
                ),
                END => Some(atom(b"moov", &[])),
                _ => panic!("read media payload"),
            }
        }
    }
    assert_eq!(ready(quality(&Sparse)), Some(json!({})));
    assert_eq!(ready(lyrics(Some(&Sparse), None)), json!({"lyrics":[]}));
}

#[test]
#[ignore = "set BLUEFIN_TEST_FFMPEG to an FFmpeg executable with libx264"]
fn encoded_recordings_use_the_selected_stream() {
    use std::{fs, process::Command};
    struct Output(std::path::PathBuf);
    impl Drop for Output {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&path).unwrap();
    let root = Output(path);
    let encode = |ext: &str, options: &[&str]| {
        let file = root.0.join(format!("fixture.{ext}"));
        let status = Command::new(std::env::var_os("BLUEFIN_TEST_FFMPEG").unwrap())
            .args([
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
            ])
            .args(options)
            .arg(&file)
            .status()
            .unwrap();
        assert!(status.success());
        format(&fs::read(&file).unwrap())
    };
    for (ext, codec) in [
        ("wav", "pcm"),
        ("mp3", "mp3"),
        ("flac", "flac"),
        ("m4a", "mp4a.40.2"),
        ("opus", "opus"),
        ("ogg", "vorbis"),
    ] {
        assert_eq!(encode(ext, &[])["audioCodec"], codec, "{ext}");
    }
    for multi in [false, true] {
        let mut opts = vec![
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=64x64:d=1",
            "-map",
            "1:v",
            "-map",
            "0:a",
        ];
        if multi {
            opts.extend(["-map", "0:a"]);
        }
        opts.extend(["-c:v", "libx264", "-c:a", "aac"]);
        let info = encode("mp4", &opts);
        assert_eq!(info["videoCodec"], "avc1");
        assert_eq!(info["audioCodec"].as_str(), (!multi).then_some("mp4a.40.2"));
    }
}

#[test]
fn embedded_front_cover_stays_a_bounded_file_range() {
    let pixels = b"synthetic-cover";
    let payload = [b"\x00image/jpeg\x00\x03\x00".as_slice(), pixels].concat();
    let raw = frame(b"APIC", &payload);
    let mut id3 = b"ID3\x03\x00\x00\x00\x00\x00".to_vec();
    id3.push(raw.len() as u8);
    id3.extend_from_slice(&raw);
    let mut covr = vec![0, 0, 0, 13, 0, 0, 0, 0];
    covr.extend_from_slice(pixels);
    let mp4 = [
        atom(b"ftyp", b"M4A "),
        atom(
            b"moov",
            &atom(
                b"udta",
                &atom(
                    b"meta",
                    &[
                        vec![0; 4],
                        atom(b"ilst", &atom(b"covr", &atom(b"data", &covr))),
                    ]
                    .concat(),
                ),
            ),
        ),
    ]
    .concat();
    for file in [id3, mp4] {
        let meta = read(&file, None);
        let at = meta["imageOffset"].as_u64().unwrap() as usize;
        let n = meta["imageBytes"].as_u64().unwrap() as usize;
        assert_eq!(&file[at..at + n], pixels);
        assert!(read(&file[..file.len() - 1], None)["imageBytes"].is_null());
    }
}
