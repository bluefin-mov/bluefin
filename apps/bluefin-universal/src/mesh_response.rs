//! Decode application responses without confusing a route refusal with a
//! failure of the authenticated PQ channel. The caller independently verifies
//! the channel and current account owner before and after receiving this frame.
use mesh_connect::Error;
use serde_json::Value;

pub(crate) struct Head {
    pub status: u16,
    pub headers: Vec<(String, String)>,
}

pub(crate) fn decode(value: &Value) -> Result<Head, Error> {
    if value["version"] != 1 || value["body"]["type"] != "response_head" {
        return Err(Error::InvalidMessage);
    }
    let status = value["body"]["status"]
        .as_u64()
        .filter(|status| (100..=599).contains(status))
        .ok_or(Error::InvalidMessage)? as u16;
    let headers: Vec<(String, String)> = serde_json::from_value(value["body"]["headers"].clone())
        .map_err(|_| Error::InvalidMessage)?;
    if headers.len() > 64
        || headers.iter().any(|(key, value)| {
            key.len() > 128
                || value.len() > 8192
                || key.chars().any(char::is_control)
                || value.chars().any(char::is_control)
        })
    {
        return Err(Error::InvalidMessage);
    }
    // Every valid HTTP status remains an application result. A 403 can mean
    // this account cannot play an item while its library access is still valid.
    Ok(Head { status, headers })
}

/// Preserve the existing uncompressed response limit. An invalid or
/// truncated stream must not be interpreted as a partial catalog.
pub(crate) fn inflate_catalog(bytes: &[u8], limit: usize) -> Result<Vec<u8>, Error> {
    use flate2::{Decompress, FlushDecompress, Status};
    let mut decoder = Decompress::new(true);
    let mut output = Vec::new();
    let mut block = [0; 8192];
    loop {
        let before = decoder.total_out();
        let status = decoder.decompress(&bytes[decoder.total_in() as usize..], &mut block,
            FlushDecompress::None).map_err(|_| Error::InvalidMessage)?;
        let count = (decoder.total_out() - before) as usize;
        if output.len().saturating_add(count) > limit { return Err(Error::TooLarge); }
        output.extend_from_slice(&block[..count]);
        if status == Status::StreamEnd && decoder.total_in() as usize == bytes.len() {
            return Ok(output);
        }
        if count == 0 || status == Status::StreamEnd { return Err(Error::InvalidMessage); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn head(status: u16) -> Value {
        json!({"version":1,"body":{"type":"response_head","status":status,
            "headers":[["content-type","application/json"]]}})
    }

    #[test]
    fn catalog_limit_applies_to_inflated_bytes_and_requires_a_complete_stream() {
        use std::io::Write;
        let data = b"test".repeat(16384);
        let mut writer = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        writer.write_all(&data).unwrap();
        let mut encoded = writer.finish().unwrap();
        assert_eq!(inflate_catalog(&encoded, data.len()).unwrap(), data);
        assert!(inflate_catalog(&encoded, data.len()-1).is_err());
        encoded.push(0);
        assert!(inflate_catalog(&encoded, data.len()).is_err());
        encoded.truncate(encoded.len()-2);
        assert!(inflate_catalog(&encoded, data.len()).is_err());
    }

    #[test]
    fn denied_actions_remain_application_results_and_do_not_poison_later_reads() {
        for status in [401, 403, 404, 409, 429, 500, 503] {
            let denied = decode(&head(status)).unwrap();
            assert_eq!(denied.status, status);
            assert_eq!(
                denied.headers,
                [("content-type".to_owned(), "application/json".to_owned())]
            );
            let allowed = decode(&head(200)).unwrap();
            assert_eq!(allowed.status, 200);
        }
    }

    #[test]
    fn channel_errors_and_malformed_frames_are_never_application_responses() {
        for value in [
            json!({"version":1,"body":{"type":"error","code":"denied"}}),
            json!({"version":2,"body":{"type":"response_head","status":200,"headers":[]}}),
            json!({"version":1,"body":{"type":"response_chunk","bytes":[]}}),
            json!({"version":1,"body":{"type":"response_head","status":600,"headers":[]}}),
            json!({"version":1,"body":{"type":"response_head","status":-1,"headers":[]}}),
            json!({"version":1,"body":{"type":"response_head","status":"403","headers":[]}}),
        ] {
            assert!(matches!(decode(&value), Err(Error::InvalidMessage)));
        }
    }

    #[test]
    fn a_permission_refusal_does_not_bypass_header_validation() {
        let mut invalid = head(403);
        for headers in [
            json!([["content-type", "text/plain\nInjected: value"]]),
            json!([["invalid\rname", "value"]]),
            json!([["a".repeat(129), "value"]]),
            json!([["content-type", "a".repeat(8193)]]),
            json!(vec![("x", "y"); 65]),
            json!([["content-type"]]),
        ] {
            invalid["body"]["headers"] = headers;
            assert!(matches!(decode(&invalid), Err(Error::InvalidMessage)));
        }
    }
}
