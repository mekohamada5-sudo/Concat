// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! The link as a QR code, as rows of `0` and `1` the settings screen draws
//! square by square.
//!
//! The matrix is made here rather than on the phone so the app needs no image
//! library for it, and so the thing the person scans is the exact URL the
//! socket opens - `wss://<worker>/app?token=<token>` - with nothing between
//! them that could drift.

/// The matrix, top row first: `1` is a dark module, `0` a light one. Empty
/// when the text cannot be encoded (it always can, under a few kilobytes).
pub fn rows(text: &str) -> Vec<String> {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else {
        return Vec::new();
    };
    let width = code.width();
    let colors = code.to_colors();
    colors
        .chunks(width)
        .map(|row| {
            row.iter()
                .map(|color| {
                    if *color == qrcode::Color::Dark {
                        '1'
                    } else {
                        '0'
                    }
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_makes_a_square_matrix_with_a_quiet_zone() {
        let rows = rows("wss://concat-relay.mekohamada5.workers.dev/app?token=abc");
        assert!(!rows.is_empty());
        let width = rows[0].len();
        assert!(rows.iter().all(|row| row.len() == width), "not square");
        assert!(width >= 21, "a QR code is at least 21 modules across");
        // The three finder patterns: a dark ring, a light ring, a dark centre.
        assert!(rows[0].starts_with("1111111"), "{}", rows[0]);
        assert!(rows[3].starts_with("1000100"), "{}", rows[3]);
        assert!(rows[6].starts_with("1011101"), "{}", rows[6]);
    }

    #[test]
    fn the_same_text_makes_the_same_matrix() {
        assert_eq!(rows("hello"), rows("hello"));
        assert_ne!(rows("hello"), rows("hello "));
    }
}
