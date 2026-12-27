use mesh_connect::{
    Error,
    protocol::{Envelope, RESPONSE_CHUNK_BYTES, ResponsePart, decode, encode, response_chunk},
};
use serde_json::{Value, json};

fn read(wire: &[u8]) -> Result<Option<Vec<u8>>, Error> {
    decode::<Envelope<ResponsePart>>(wire)?.into_chunk()
}

#[test]
fn v1_parts_are_compatible_with_existing_senders_and_receivers() {
    for len in [0, 1, 255, RESPONSE_CHUNK_BYTES] {
        let bytes: Vec<_> = (0..len).map(|i| i as u8).collect();
        let original = json!({"version":1,"body":{"type":"response_chunk","bytes":bytes}});
        let wire = encode(&response_chunk(&bytes)).unwrap();
        assert_eq!(decode::<Value>(&wire).unwrap(), original);
        assert_eq!(read(&wire).unwrap(), Some(bytes.clone()));
        assert_eq!(read(&encode(&original).unwrap()).unwrap(), Some(bytes));
    }
    let end = br#"{"version":1,"body":{"type":"response_end"}}"#;
    assert_eq!(read(end).unwrap(), None);
}

#[test]
fn invalid_parts_cannot_be_treated_as_media_or_eof() {
    for frame in [
        json!({"version":2,"body":{"type":"response_end"}}),
        json!({"version":1,"body":{"type":"response_chunk"}}),
        json!({"version":1,"body":{"type":"response_chunk","bytes":null}}),
        json!({"version":1,"body":{"type":"response_chunk","bytes":[256]}}),
        json!({"version":1,"body":{"type":"response_chunk","bytes":[-1]}}),
        json!({"version":1,"body":{"type":"response_chunk","bytes":"abc"}}),
        json!({"version":1,"body":{"type":"response_head","bytes":[1]}}),
        json!({"version":1,"body":{"type":"response_end","bytes":[1]}}),
    ] {
        assert!(matches!(
            read(&encode(&frame).unwrap()),
            Err(Error::InvalidMessage)
        ));
    }
    let oversized = vec![0; RESPONSE_CHUNK_BYTES + 1];
    assert!(matches!(
        read(&encode(&response_chunk(&oversized)).unwrap()),
        Err(Error::TooLarge)
    ));
}

// cargo test --release -p mesh-connect --test response_parts -- --ignored --nocapture
#[test]
#[ignore = "measures JSON processing only, no network or encryption"]
fn response_part_runtime() {
    use std::{hint::black_box, time::Instant};
    let bytes: Vec<_> = (0..RESPONSE_CHUNK_BYTES).map(|i| i as u8).collect();
    let data = bytes.as_slice();
    let legacy_send = || {
        encode(&json!({"version":1,"body":{"type":"response_chunk","bytes":black_box(data)}}))
            .unwrap()
    };
    let direct_send = || encode(&response_chunk(black_box(data))).unwrap();
    let wire = legacy_send();
    let legacy_receive = || {
        let frame: Value = decode(black_box(&wire)).unwrap();
        assert_eq!(frame["version"], 1);
        assert_eq!(frame["body"]["type"], "response_chunk");
        serde_json::from_value::<Vec<u8>>(frame["body"]["bytes"].clone()).unwrap()
    };
    let direct_receive = || read(black_box(&wire)).unwrap().unwrap();
    assert_eq!(legacy_receive(), direct_receive());
    assert_eq!(read(&direct_send()).unwrap().unwrap(), bytes);
    let cases: [&dyn Fn() -> Vec<u8>; 4] =
        [&legacy_send, &direct_send, &legacy_receive, &direct_receive];
    let mut times = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for round in 0..21 {
        for j in 0..4 {
            let i = if round % 2 == 0 { j } else { 3 - j };
            let start = Instant::now();
            for _ in 0..128 {
                black_box(cases[i]());
            }
            if round > 0 {
                times[i].push(start.elapsed());
            }
        }
    }
    for (name, mut samples) in ["old send", "send", "old receive", "receive"]
        .into_iter()
        .zip(times)
    {
        samples.sort_unstable();
        eprintln!(
            "{name} per MiB median {:?} p90 {:?}",
            samples[10], samples[17]
        );
    }
}


#[test]
fn compact_negotiation_preserves_specific_accept_and_rejects_ambiguous_modes() {
    use mesh_connect::protocol::{offer_compact_response, ResponseEncoding, COMPACT_ACCEPT, FRAME_HEADER};
    let mut headers = vec![("If-Match".into(), "revision".into())];
    offer_compact_response(&mut headers);
    assert_eq!(headers[1], ("accept".into(), COMPACT_ACCEPT.into()));
    offer_compact_response(&mut headers);
    assert_eq!(headers.len(), 2);
    let mut specific = vec![("Accept".into(), "image/webp".into())];
    offer_compact_response(&mut specific);
    assert_eq!(specific, [("Accept".into(), "image/webp".into())]);
    specific[0].1 = " */* ".into();
    offer_compact_response(&mut specific);
    assert_eq!(specific[0].1, COMPACT_ACCEPT);
    assert_eq!(ResponseEncoding::from_headers(&[]).unwrap(), ResponseEncoding::Legacy);
    for (mode, expected) in [("binary-v1", ResponseEncoding::Binary), ("zlib-v1", ResponseEncoding::Zlib)] {
        let header = ("X-Bluefin-Frames".into(), mode.into());
        assert_eq!(ResponseEncoding::from_headers(&[header.clone()]).unwrap(), expected);
        assert!(ResponseEncoding::from_headers(&[header.clone(), header]).is_err());
    }
    for mode in ["", "unknown", "binary-v1,zlib-v1", "binary-v1\n"] {
        assert!(ResponseEncoding::from_headers(&[(FRAME_HEADER.into(), mode.into())]).is_err());
    }
}

#[test]
fn compact_catalog_checks_decoded_limit_checksum_truncation_and_trailing_data() {
    use mesh_connect::protocol::ResponseEncoding;
    use std::io::Write;
    let compress = |data: &[u8]| {
        let mut writer = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        writer.write_all(data).unwrap(); writer.finish().unwrap()
    };
    for data in [Vec::new(), vec![7], b"catalog entry ".repeat(8192)] {
        let encoded = compress(&data);
        let limit = data.len().max(encoded.len());
        assert_eq!(ResponseEncoding::Zlib.decode_body(encoded.clone(), limit).unwrap(), data);
        let mut trailing = encoded.clone(); trailing.push(0);
        assert!(ResponseEncoding::Zlib.decode_body(trailing, limit + 1).is_err());
        for end in [0, 1, encoded.len() / 2, encoded.len() - 1] {
            assert!(ResponseEncoding::Zlib.decode_body(encoded[..end].to_vec(), limit).is_err());
        }
        let mut corrupt = encoded; *corrupt.last_mut().unwrap() ^= 0x80;
        assert!(ResponseEncoding::Zlib.decode_body(corrupt, limit).is_err());
    }
    let encoded = compress(&vec![0; 65537]);
    assert!(matches!(ResponseEncoding::Zlib.decode_body(encoded, 65536), Err(Error::TooLarge)));
    for encoding in [ResponseEncoding::Legacy, ResponseEncoding::Binary] {
        assert_eq!(encoding.decode_body(vec![1, 2], 2).unwrap(), [1, 2]);
        assert!(matches!(encoding.decode_body(vec![1, 2], 1), Err(Error::TooLarge)));
    }
}
