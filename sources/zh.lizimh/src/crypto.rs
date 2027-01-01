use alloc::{format, string::String, vec::Vec};

pub const SIGN_PREFIX: &str = "q2sIObYXCp2uBZgCNBlY93J3z67hK0wS";
pub const OBFUSCATED_BYTES: usize = 65536;

const DEFAULT_VERSION: &str = "v7";
const OBFUSCATION_SCHEME: &str = "imgio-fast-obfuscation-v7";
const FNV1A_OFFSET_BASIS: u32 = 0x811C_9DC5;
const FNV1A_PRIME: u32 = 0x0100_0193;
const ZERO_SEED_FALLBACK: u32 = 0x9E37_79B9;

const KNOWN_HEADERS: &[&[(usize, u8)]] = &[
    // WebP: RIFF....WEBPVP8
    &[
        (0, 0x52),
        (1, 0x49),
        (2, 0x46),
        (3, 0x46),
        (8, 0x57),
        (9, 0x45),
        (10, 0x42),
        (11, 0x50),
        (12, 0x56),
        (13, 0x50),
        (14, 0x38),
    ],
    // JPEG (JFIF)
    &[
        (0, 0xFF),
        (1, 0xD8),
        (2, 0xFF),
        (6, 0x4A),
        (7, 0x46),
        (8, 0x49),
        (9, 0x46),
        (10, 0x00),
    ],
    // JPEG (Exif)
    &[
        (0, 0xFF),
        (1, 0xD8),
        (2, 0xFF),
        (6, 0x45),
        (7, 0x78),
        (8, 0x69),
        (9, 0x66),
        (10, 0x00),
    ],
    // PNG
    &[
        (0, 0x89),
        (1, 0x50),
        (2, 0x4E),
        (3, 0x47),
        (4, 0x0D),
        (5, 0x0A),
        (6, 0x1A),
        (7, 0x0A),
    ],
    // GIF87a / GIF89a
    &[(0, 0x47), (1, 0x49), (2, 0x46), (3, 0x38), (5, 0x61)],
];

pub fn sign_api_path(path: &str, timestamp_secs: i64) -> String {
    format!(
        "{:x}",
        md5::compute(format!("{SIGN_PREFIX}{path}{timestamp_secs}"))
    )
}

/// 伪造广告奖励回执用的 transId：16 字节伪随机 hex _ 8 位随机数 _ 毫秒时间戳
pub fn build_trans_id(now_secs: i64, seq: u64) -> String {
    let mut state = (now_secs as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ seq.wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ 0x94D0_49BB_1331_11EB;
    let mut hex = String::new();
    for _ in 0..16 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        hex.push_str(&format!("{:02x}", (state & 0xFF) as u8));
    }
    let rand = 10_000_000 + (state % 90_000_000);
    let millis = now_secs * 1000 + (state % 1000) as i64;
    format!("{hex}_{rand}_{millis}")
}

/// 服务端拒访时用于判定「阅读时长不足」的关键词
pub fn is_reading_time_error(msg: &str) -> bool {
    ["阅读时间", "阅读时长", "观看广告"].iter().any(|k| msg.contains(k))
}

pub fn is_valid_image_header(bytes: &[u8]) -> bool {
    bytes.len() >= 12
        && (bytes.starts_with(&[0xFF, 0xD8, 0xFF])
            || bytes.starts_with(b"\x89PNG")
            || bytes.starts_with(b"GIF")
            || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")))
}

#[inline]
pub fn xorshift32(mut x: u32) -> u32 {
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    x
}

pub fn derive_seed(normalized_path_and_query: &str, version: Option<&str>) -> u32 {
    let effective_version = version
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(DEFAULT_VERSION);
    let mut hash = FNV1A_OFFSET_BASIS;
    for part in [
        effective_version,
        "\n",
        OBFUSCATION_SCHEME,
        "\n",
        normalized_path_and_query,
    ] {
        for &byte in part.as_bytes() {
            hash ^= byte as u32;
            hash = hash.wrapping_mul(FNV1A_PRIME);
        }
    }
    if hash == 0 { ZERO_SEED_FALLBACK } else { hash }
}

pub fn decode_image(
    bytes: &[u8],
    header_seed: Option<u32>,
    derived_seed: Option<u32>,
    max_bytes: usize,
) -> Option<Vec<u8>> {
    if bytes.len() < 16 || is_valid_image_header(bytes) {
        return None;
    }
    let limit = bytes.len().min(max_bytes.max(16));
    let header = header_seed.filter(|&seed| seed != 0);
    if let Some(seed) = header
        && let Some(decoded) = decode_with_seed(bytes, seed, limit)
    {
        return Some(decoded);
    }
    if let Some(seed) = derived_seed.filter(|&seed| seed != 0 && Some(seed) != header)
        && let Some(decoded) = decode_with_seed(bytes, seed, limit)
    {
        return Some(decoded);
    }
    let recovered = recover_seed_gf2(bytes)?;
    decode_with_seed(bytes, recovered, limit)
}

pub fn recover_seed_gf2(bytes: &[u8]) -> Option<u32> {
    for &known in KNOWN_HEADERS {
        let Some(seed) = solve_seed(bytes, known) else {
            continue;
        };
        if seed == 0 {
            continue;
        }
        let Some(max_offset) = known.iter().map(|&(offset, _)| offset).max() else {
            continue;
        };
        if max_offset >= bytes.len() {
            continue;
        }
        let head_len = 16.max(max_offset + 1);
        let mut head = Vec::with_capacity(head_len);
        let mut state = seed;
        for &byte in &bytes[..head_len] {
            state = xorshift32(state);
            head.push(byte ^ (state as u8));
        }
        let all_matched = known
            .iter()
            .all(|&(offset, expected)| head.get(offset) == Some(&expected));
        if all_matched && is_valid_image_header(&head) {
            return Some(seed);
        }
    }
    None
}

fn decode_with_seed(bytes: &[u8], seed: u32, limit: usize) -> Option<Vec<u8>> {
    if seed == 0 || bytes.len() < 16 {
        return None;
    }
    let mut head = [0u8; 16];
    let mut state = seed;
    for (i, slot) in head.iter_mut().enumerate() {
        state = xorshift32(state);
        *slot = bytes[i] ^ (state as u8);
    }
    if !matches_known_header(&head) {
        return None;
    }
    let mut out = bytes.to_vec();
    out[..16].copy_from_slice(&head);
    for byte in out.iter_mut().take(limit).skip(16) {
        state = xorshift32(state);
        *byte ^= state as u8;
    }
    Some(out)
}

fn matches_known_header(head: &[u8]) -> bool {
    KNOWN_HEADERS.iter().any(|known| {
        known
            .iter()
            .all(|&(offset, expected)| head.get(offset) == Some(&expected))
    })
}

fn solve_seed(bytes: &[u8], known: &[(usize, u8)]) -> Option<u32> {
    let mut rows: Vec<u64> = Vec::with_capacity(known.len() * 8);
    for &(offset, plain) in known {
        let cipher = *bytes.get(offset)?;
        let keystream = plain ^ cipher;
        let mut basis = [0u8; 32];
        for (bit, slot) in basis.iter_mut().enumerate() {
            let mut x = 1u32 << bit;
            for _ in 0..=offset {
                x = xorshift32(x);
            }
            *slot = x as u8;
        }
        for bit_pos in 0..8 {
            let mut coeff = 0u64;
            for (seed_bit, &val) in basis.iter().enumerate() {
                if ((val >> bit_pos) & 1) == 1 {
                    coeff |= 1u64 << seed_bit;
                }
            }
            if ((keystream >> bit_pos) & 1) == 1 {
                coeff |= 1u64 << 32;
            }
            rows.push(coeff);
        }
    }

    let mut pivot_row = [usize::MAX; 32];
    let mut rank = 0usize;
    for col in 0..32 {
        let Some(selected) = (rank..rows.len()).find(|&r| ((rows[r] >> col) & 1) == 1) else {
            continue;
        };
        rows.swap(rank, selected);
        let pivot_val = rows[rank];
        for (i, row) in rows.iter_mut().enumerate() {
            if i != rank && ((*row >> col) & 1) == 1 {
                *row ^= pivot_val;
            }
        }
        pivot_row[col] = rank;
        rank += 1;
    }
    if rank < 32 {
        return None;
    }
    for &row in &rows[rank..] {
        if row == (1u64 << 32) {
            return None;
        }
    }

    let mut seed = 0u32;
    for (col, &row_idx) in pivot_row.iter().enumerate() {
        if ((rows[row_idx] >> 32) & 1) == 1 {
            seed |= 1u32 << col;
        }
    }
    Some(seed)
}
