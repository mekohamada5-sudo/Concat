// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! The link token: 32 bytes of the platform's entropy, written base64url so
//! it survives a URL and a QR code without escaping.
//!
//! The app mints it and the person copies it into their AI's connector; the
//! relay never stores it (its objects are named by the token's SHA-256), so a
//! leaked relay database is not a set of working links. "New link" mints
//! another, and the old one is revoked at the relay, which is what makes it
//! stop working.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// A fresh link token: 43 characters, no padding.
pub fn mint() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes)
        .map_err(|error| format!("the phone gave no random bytes: {error}"))?;
    Ok(encode(&bytes))
}

/// Whether a string can be a link token at all. The relay applies the same
/// rule, so a typo is refused at the app instead of at the worker.
pub fn looks_like_token(token: &str) -> bool {
    let token = token.trim();
    (32..=128).contains(&token.len())
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// base64url without padding.
fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0] as u32;
        let b = *chunk.get(1).unwrap_or(&0) as u32;
        let c = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (a << 16) | (b << 8) | c;
        out.push(ALPHABET[(triple >> 18) as usize & 0x3f] as char);
        out.push(ALPHABET[(triple >> 12) as usize & 0x3f] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(triple >> 6) as usize & 0x3f] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[triple as usize & 0x3f] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minted_token_is_43_url_safe_characters() {
        let token = mint().expect("the platform has entropy");
        assert_eq!(token.len(), 43);
        assert!(looks_like_token(&token), "{token}");
        assert!(!token.contains('='));
    }

    #[test]
    fn every_minted_token_is_different() {
        let first = mint().unwrap();
        let second = mint().unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn a_short_or_foreign_token_is_refused() {
        assert!(!looks_like_token("short"));
        assert!(!looks_like_token(""));
        assert!(!looks_like_token(&"a".repeat(31)));
        assert!(looks_like_token(&"a".repeat(32)));
        assert!(looks_like_token(&"a".repeat(128)));
        assert!(!looks_like_token(&"a".repeat(129)));
        assert!(!looks_like_token(&format!("{}+", "a".repeat(43))));
    }

    #[test]
    fn encoding_matches_the_known_vectors() {
        assert_eq!(encode(b""), "");
        assert_eq!(encode(b"f"), "Zg");
        assert_eq!(encode(b"fo"), "Zm8");
        assert_eq!(encode(b"foo"), "Zm9v");
        assert_eq!(encode(b"foob"), "Zm9vYg");
        assert_eq!(encode(b"fooba"), "Zm9vYmE");
        assert_eq!(encode(b"foobar"), "Zm9vYmFy");
        // The two characters plain base64 spells `+` and `/`.
        assert_eq!(encode(&[0xfb, 0xff]), "-_8");
    }
}
