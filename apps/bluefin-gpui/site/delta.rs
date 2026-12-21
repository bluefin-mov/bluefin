//! Build-time only. Align old and new code, then store sparse corrections.
//! The decoder in startup.js checks all ranges and verifies the entire result.
use std::{
    env, fs,
    io::{self, Write},
};

/// A heuristic for a common Wasm instruction (call + unsigned LEB128).
/// False positives, including data bytes, are corrected by the final pass.
fn call(bytes: &[u8]) -> Option<(usize, usize)> {
    if bytes[0] != 0x10 || bytes[1] < 128 {
        return None;
    }
    let lo = (bytes[1] & 127) as usize;
    if bytes[2] < 128 {
        return Some((lo + ((bytes[2] as usize) << 7), 2));
    }
    if bytes[3] >= 4 {
        return None;
    }
    Some((
        lo + (((bytes[2] & 127) as usize) << 7) + ((bytes[3] as usize) << 14),
        3,
    ))
}

fn word(out: &mut Vec<u8>, value: usize) {
    out.extend_from_slice(&u32::try_from(value).unwrap().to_le_bytes());
}

fn hash(s: &[u8]) -> usize {
    let word = u64::from_le_bytes(s[..8].try_into().unwrap());
    (word.wrapping_mul(0x9e3779b97f4a7c15) >> 41) as usize
}
fn put(v: &mut Vec<u8>, mut n: usize) {
    while n >= 128 {
        v.push(n as u8 | 128);
        n >>= 7;
    }
    v.push(n as u8)
}
fn main() -> io::Result<()> {
    let old = fs::read(env::args_os().nth(1).unwrap())?;
    let new = fs::read(env::args_os().nth(2).unwrap())?;
    assert!(old.len() <= u32::MAX as usize && new.len() <= u32::MAX as usize);
    // Sample several offsets for each prefix. Keep nearly identical code
    // aligned through isolated operand changes. Look ahead for insertions
    // and deletions before re-synchronizing on a longer matching string.
    let mut table = vec![[u32::MAX; 4]; 1 << 23];
    for i in (0..old.len().saturating_sub(7)).step_by(2) {
        let a = &mut table[hash(&old[i..])];
        *a = [i as u32, a[0], a[1], a[2]];
    }
    let mut spans: Vec<(usize, usize, usize)> = Vec::new();
    let mut at = 0;
    let mut b = 0;
    while at < new.len() {
        let z = new[at..].len().min(old[b..].len());
        if z > 0
            && (old[b] == new[at]
                || (z >= 12
                    && old[b..b + 12]
                        .iter()
                        .zip(&new[at..])
                        .filter(|(a, b)| a == b)
                        .count()
                        >= 8))
        {
            let n = old[b..]
                .iter()
                .zip(&new[at..])
                .take_while(|(a, b)| a == b)
                .count()
                .max(1);
            at += n;
            b += n;
            continue;
        }
        let mut next = None;
        if z >= 16 {
            for shift in 1..=5 {
                if old[b + shift..b + shift + 8] == new[at..at + 8] {
                    next = Some((at, b + shift));
                    break;
                }
                if old[b..b + 8] == new[at + shift..at + shift + 8] {
                    next = Some((at + shift, b));
                    break;
                }
            }
        }
        if next.is_none() {
            'find: for i in at..new.len().saturating_sub(15) {
                let mut best = 15;
                for j in table[hash(&new[i..])] {
                    let j = j as usize;
                    if let Some(base) = old.get(j..) {
                        let k = base
                            .iter()
                            .zip(&new[i..])
                            .take(256)
                            .take_while(|(a, b)| a == b)
                            .count();
                        if k > best {
                            best = k;
                            next = Some((i, j));
                            if k >= 128 {
                                break 'find;
                            }
                        }
                    }
                }
                if next.is_some() {
                    break;
                }
            }
        }
        let Some((to, src)) = next else { break };
        let mut from = to;
        let mut init = src;
        while from > at && init > 0 && new[from - 1] == old[init - 1] {
            from -= 1;
            init -= 1;
        }
        let take = from - at;
        spans.push((at, take, init));
        at = to;
        b = src;
    }
    spans.push((at, new.len() - at, 0));

    // Each span is (source, copy length, literal length, literal bytes).
    let mut out = Vec::new();
    let mut predicted = Vec::with_capacity(new.len());
    let mut start = 0;
    for (end, count, src) in spans {
        let n = end - predicted.len();
        if n + count > 0 {
            word(&mut out, start);
            word(&mut out, n);
            word(&mut out, count);
            predicted.extend_from_slice(&old[start..start + n]);
            predicted.extend_from_slice(&new[end..end + count]);
            out.extend_from_slice(&new[end..end + count]);
        }
        start = src;
    }
    // A small code change can renumber hundreds of thousands of calls.
    // Record a likely displacement per old index. Sending displacements
    // keeps long runs of identically shifted indices highly compressible.
    let mut moves = vec![0i32; 65536];
    for (a, b) in predicted.windows(4).zip(new.windows(4)).rev() {
        if let Some((before, len)) = call(a)
            && let Some((after, width)) = call(b)
            && len == width
        {
            moves[before] = after as i32 - before as i32;
        }
    }
    for offset in &moves {
        out.extend_from_slice(&offset.to_le_bytes());
    }
    let mut i = 0;
    while i + 3 < predicted.len() {
        if let Some((id, len)) = call(&predicted[i..]) {
            let next = (id as i32 + moves[id]) as usize;
            predicted[i + 1] = 128 | ((next & 127) as u8);
            predicted[i + 2] = (next >> 7) as u8;
            if len == 3 {
                predicted[i + 2] |= 128;
                predicted[i + 3] = (next >> 14) as u8;
            }
            i += len;
        }
        i += 1;
    }
    // Group distances separately from the differences for better gzip ratios.
    let mut vals = Vec::new();
    let mut last = 0;
    let count = out.len();
    word(&mut out, 0);
    for (i, (&a, &b)) in predicted.iter().zip(&new).enumerate() {
        if a != b {
            put(&mut out, i - last);
            last = i + 1;
            vals.push(b.wrapping_sub(a));
        }
    }
    out[count..count + 4].copy_from_slice(&(vals.len() as u32).to_le_bytes());
    out.extend_from_slice(&vals);
    io::stdout().lock().write_all(&out)
}
