//! Build-time only. Index the previous uncompressed Wasm at four-byte
//! intervals. A record is [literal length, bytes..., source offset, length].
//! The browser verifies the complete reconstructed module before compiling.
use std::{
    env, fs,
    io::{self, Write},
};

fn hash(s: &[u8]) -> usize {
    let word = u64::from_le_bytes(s[..8].try_into().unwrap());
    (word.wrapping_mul(0x9e3779b97f4a7c15) >> 42) as usize
}

fn main() -> io::Result<()> {
    let old = fs::read(env::args_os().nth(1).unwrap())?;
    let new = fs::read(env::args_os().nth(2).unwrap())?;
    assert!(old.len() <= u32::MAX as usize && new.len() <= u32::MAX as usize);
    let mut table = vec![[u32::MAX; 2]; 1 << 22];
    for i in (0..old.len().saturating_sub(7)).step_by(4) {
        let bucket = &mut table[hash(&old[i..])];
        *bucket = [i as u32, bucket[0]];
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut pos = 0;
    let mut start = 0;
    while pos < new.len() {
        let (mut src, mut len) = (0, 0);
        if pos + 8 <= new.len() {
            for offset in table[hash(&new[pos..])] {
                if let Some(base) = old.get(offset as usize..) {
                    let same = base
                        .iter()
                        .zip(&new[pos..])
                        .take_while(|(a, b)| a == b)
                        .count();
                    if same > len {
                        (src, len) = (offset as usize, same);
                    }
                }
            }
            if len < 16 {
                pos += 1;
                continue;
            }
            while pos > start && src > 0 && new[pos - 1] == old[src - 1] {
                pos -= 1;
                src -= 1;
                len += 1;
            }
        } else {
            pos = new.len();
        }
        out.write_all(&((pos - start) as u32).to_le_bytes())?;
        out.write_all(&new[start..pos])?;
        out.write_all(&(src as u32).to_le_bytes())?;
        out.write_all(&(len as u32).to_le_bytes())?;
        pos += len;
        start = pos;
    }
    out.flush()
}
