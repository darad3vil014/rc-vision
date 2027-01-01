use crate::{RcError, RcResult};
use rand::Rng;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

/// Build an HTTP Digest `Authorization` header (RFC 2617 / RFC 7616 MD5 and SHA-256)
/// from a `WWW-Authenticate` challenge header.
pub fn build_digest_header(
    method: &str,
    uri: &str,
    username: &str,
    password: &str,
    challenge: &str,
) -> RcResult<String> {
    let params = parse_digest_params(challenge);
    let realm = params
        .get("realm")
        .ok_or_else(|| RcError::Protocol("digest challenge missing realm".into()))?;
    let nonce = params
        .get("nonce")
        .ok_or_else(|| RcError::Protocol("digest challenge missing nonce".into()))?;
    let qop = params.get("qop").map(String::as_str);
    let algo = params
        .get("algorithm")
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "MD5".to_string());

    let hash_fn: fn(&[u8]) -> String = if algo.starts_with("SHA-256") || algo.starts_with("SHA256")
    {
        sha256_hex
    } else {
        md5_hex
    };

    let mut cnonce_bytes = [0u8; 8];
    rand::rng().fill_bytes(&mut cnonce_bytes);
    let cnonce = hex_lower(&cnonce_bytes);
    let nc = "00000001";

    let mut ha1 = hash_fn(format!("{username}:{realm}:{password}").as_bytes());
    if algo.ends_with("-SESS") {
        ha1 = hash_fn(format!("{ha1}:{nonce}:{cnonce}").as_bytes());
    }
    let ha2 = hash_fn(format!("{method}:{uri}").as_bytes());

    let (response, qop_clause) = if let Some(qop_val) = qop {
        let selected_qop = if qop_val.split(',').any(|s| s.trim() == "auth") {
            "auth"
        } else {
            qop_val.split(',').next().unwrap_or("auth").trim()
        };
        let resp = hash_fn(format!("{ha1}:{nonce}:{nc}:{cnonce}:{selected_qop}:{ha2}").as_bytes());
        (
            resp,
            format!(r#", qop={selected_qop}, nc={nc}, cnonce="{cnonce}""#),
        )
    } else {
        let resp = hash_fn(format!("{ha1}:{nonce}:{ha2}").as_bytes());
        (resp, String::new())
    };

    let opaque_clause = params
        .get("opaque")
        .map(|o| format!(r#", opaque="{o}""#))
        .unwrap_or_default();

    let algo_clause = params
        .get("algorithm")
        .map(|a| format!(", algorithm={a}"))
        .unwrap_or_default();

    Ok(format!(
        r#"Digest username="{username}", realm="{realm}", nonce="{nonce}", uri="{uri}", response="{response}"{algo_clause}{qop_clause}{opaque_clause}"#
    ))
}

fn parse_digest_params(header: &str) -> HashMap<String, String> {
    let body = header
        .strip_prefix("Digest ")
        .or_else(|| header.strip_prefix("digest "))
        .unwrap_or(header);
    let mut map = HashMap::new();
    let mut chars = body.chars().peekable();

    while chars.peek().is_some() {
        let mut key = String::new();
        while let Some(&c) = chars.peek() {
            if c == '=' || c == ',' {
                break;
            }
            if !c.is_whitespace() {
                key.push(c);
            }
            chars.next();
        }
        if chars.peek() == Some(&'=') {
            chars.next();
        } else {
            chars.next();
            continue;
        }
        let mut val = String::new();
        if chars.peek() == Some(&'"') {
            chars.next();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                val.push(c);
            }
            while let Some(&c) = chars.peek() {
                chars.next();
                if c == ',' {
                    break;
                }
            }
        } else {
            for c in chars.by_ref() {
                if c == ',' {
                    break;
                }
                val.push(c);
            }
            val = val.trim().to_string();
        }
        if !key.is_empty() {
            map.insert(key.to_ascii_lowercase(), val);
        }
    }
    map
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn sha256_hex(input: &[u8]) -> String {
    let digest = Sha256::digest(input);
    hex_lower(&digest)
}

/// Pure-Rust RFC 1321 MD5 digest for HTTP Digest Authentication (`WWW-Authenticate`).
pub fn md5_hex(input: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];

    let mut msg = input.to_vec();
    let bit_len = (msg.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0) =
        (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);

    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, word) in m.iter_mut().enumerate() {
            let off = i * 4;
            *word =
                u32::from_le_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        }

        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    hex_lower(&out)
}
