//! `src/lib/classroom/wav.ts`; unit `shared:lib/classroom#9`, note `shared-lib_classroom-9.md`.
//!
//! The one audio format a learner's turn travels in: WAV, PCM 16-bit, mono, 16 kHz. The browser also reads and writes it, with
//! the TypeScript, so both must agree. Resampling and levelling are the browser's alone and stay there.

pub const SAMPLE_RATE: u32 = 16_000;

/// The one header we write and accept: no other chunks.
const HEADER: usize = 44;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WavInfo {
    pub ms: u32,
    /// The loudest sample, 0 to 32767.
    pub peak: u16,
}

/// 16-bit samples as a WAV file. A size or rate that does not fit its field wraps, as in JavaScript's `DataView`.
#[must_use]
pub fn encode_wav(pcm: &[i16], sample_rate: u32) -> Vec<u8> {
    let data = (pcm.len() * 2) as u32;
    let mut out = Vec::with_capacity(HEADER + pcm.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&data.wrapping_add(36).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1_u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&sample_rate.wrapping_mul(2).to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    out.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
    out
}

/// Is this exactly the format we send, at `rate`, and how long and how loud is it? `None` for anything else, also for a
/// header that contradicts itself or the real length.
#[must_use]
pub fn parse_wav(bytes: &[u8], rate: u32) -> Option<WavInfo> {
    let (header, samples) = bytes.split_first_chunk::<HEADER>()?;
    let u16_at = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
    let u32_at = |at: usize| {
        u64::from(u32::from_le_bytes([
            header[at],
            header[at + 1],
            header[at + 2],
            header[at + 3],
        ]))
    };
    let rate = u64::from(rate);
    let ours = header.starts_with(b"RIFF")
        && header[8..16] == *b"WAVEfmt "
        && header[36..40] == *b"data"
        && u32_at(16) == 16
        && u16_at(20) == 1
        && u16_at(22) == 1
        && u32_at(24) == rate
        && u16_at(34) == 16
        && u32_at(28) == rate * 2
        && u16_at(32) == 2
        && u32_at(4) == bytes.len() as u64 - 8
        && u32_at(40) == samples.len() as u64
        && samples.len().is_multiple_of(2);
    if !ours {
        return None;
    }
    let peak = samples
        .as_chunks()
        .0
        .iter()
        .map(|s| i16::from_le_bytes(*s).saturating_abs().unsigned_abs())
        .max()
        .unwrap_or(0);
    Some(WavInfo {
        ms: millis(samples.len(), rate),
        peak,
    })
}

/// The order of the divisions is JavaScript's: `samples * 1000 / rate` rounds the other way for some lengths.
fn millis(data_len: usize, rate: u64) -> u32 {
    js_compat::number::round(data_len as f64 / 2.0 / rate as f64 * 1000.0) as u32
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// The recording's generator, the same as in the oracle.
    fn pcm(n: u64, amplitude: i64, seed: i64) -> Vec<i16> {
        let mut x = seed as i32;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (i64::from(x >> 16) * amplitude / 32_768) as i16
            })
            .collect()
    }

    fn fnv(bytes: &[u8]) -> u32 {
        bytes.iter().fold(0x811c_9dc5, |h, b| {
            (h ^ u32::from(*b)).wrapping_mul(16_777_619)
        })
    }

    fn parsed(bytes: &[u8], rate: u32) -> Value {
        parse_wav(bytes, rate).map_or(Value::Null, |w| json!([w.ms, w.peak]))
    }

    fn rate_of(v: &Value) -> u32 {
        v.as_u64().unwrap().try_into().unwrap()
    }

    /// Written by `w/shared-lib_classroom-9/oracle/wav.ts`, which runs the TypeScript.
    #[test]
    fn files_are_written_and_read_as_by_the_typescript() {
        let cases = include_str!("../tests/fixtures/shared-lib_classroom-9-wav.jsonl");
        let (mut files, mut lengths) = (0, 0);
        for line in cases.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            if case[0] == "ms" {
                let rate = rate_of(&case[1]);
                let len = case[2].as_u64().unwrap() as usize;
                assert_eq!(case[3], millis(len, u64::from(rate)), "{line}");
                lengths += 1;
                continue;
            }
            assert_eq!(case[0], "case");
            let mut file = encode_wav(
                &pcm(
                    case[1].as_u64().unwrap(),
                    case[2].as_i64().unwrap(),
                    case[3].as_i64().unwrap(),
                ),
                rate_of(&case[4]),
            );
            assert_eq!(case[8], fnv(&file), "{line}");
            if let Some(hex) = case[9].as_str() {
                let ours: String = file.iter().map(|b| format!("{b:02x}")).collect();
                assert_eq!(ours, hex);
            }
            if let Some(len) = case[6].as_u64() {
                file.resize(len as usize, 0);
            }
            for patch in case[5].as_array().unwrap() {
                file[patch[0].as_u64().unwrap() as usize] =
                    patch[1].as_u64().unwrap().try_into().unwrap();
            }
            assert_eq!(case[10], parsed(&file, rate_of(&case[7])), "{line}");
            files += 1;
        }
        assert!(files > 350 && lengths > 600, "{files} {lengths}");
    }

    /// The cases of `wav-invite.test.ts` that are not a recipe of the recording.
    #[test]
    fn what_is_not_our_file_is_refused() {
        let mut one_second = vec![0; 16_000];
        one_second[100] = 12_000;
        one_second[200] = -20_000;
        let file = encode_wav(&one_second, SAMPLE_RATE);
        let info = WavInfo {
            ms: 1000,
            peak: 20_000,
        };
        assert_eq!(parse_wav(&file, SAMPLE_RATE), Some(info));
        assert_eq!(parse_wav(&file, 24_000), None);
        let text = b"RIFF....WAVEfmt nonsense that is long enough to pass the size check";
        assert_eq!(parse_wav(text, SAMPLE_RATE), None);
        assert_eq!(parse_wav(&[], SAMPLE_RATE), None);
    }
}
