/*
 * Copyright 2026 Julien Bombled
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

//! Level sharing by link: the level code travels in the URL fragment, which is never sent to a
//! server.

use kinetix_core::level_code::{
    parse_level_code, LevelCodeError, LEVEL_CODE_MAX_LEN, LEVEL_CODE_PREFIX,
};

/// Fragment parameter carrying the level code.
const LEVEL_PARAM: &str = "level=";
const FRAGMENT_MARK: char = '#';
const PARAM_SEPARATOR: char = '&';
const ROW_SEPARATOR: &str = "/";
const ESCAPE: u8 = b'%';
/// Characters needed to encode one byte.
const ENCODED_BYTE_LEN: usize = 3;
/// Longest encoded value that is decoded at all.
const MAX_ENCODED_LEN: usize = LEVEL_CODE_MAX_LEN * ENCODED_BYTE_LEN;

fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

/// Builds `<base>#level=<percent-encoded code>`, replacing any fragment of `base_url`.
pub fn build(base_url: &str, level_code: &str) -> String {
    let base = base_url.split(FRAGMENT_MARK).next().unwrap_or_default();
    let mut link = format!("{base}{FRAGMENT_MARK}{LEVEL_PARAM}");
    for &byte in level_code.as_bytes() {
        if is_unreserved(byte) {
            link.push(char::from(byte));
        } else {
            link.push_str(&format!("%{byte:02X}"));
        }
    }
    link
}

/// Decodes percent sequences; an invalid one is kept as written so that validation rejects it.
fn percent_decode(value: &str) -> String {
    let hex = |b: u8| char::from(b).to_digit(16);
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let pair = bytes.get(i + 1..i + ENCODED_BYTE_LEN);
        let decoded = match (bytes[i], pair) {
            (ESCAPE, Some(&[hi, lo])) => hex(hi).zip(hex(lo)).map(|(h, l)| (h * 16 + l) as u8),
            _ => None,
        };
        match decoded {
            Some(byte) => {
                out.push(byte);
                i += ENCODED_BYTE_LEN;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reads the level code of a URL fragment (with or without the leading `#`). `None` when the
/// fragment carries no level; unknown parameters are ignored. A valid code is returned in its
/// canonical form (prefix and full-width rows).
pub fn parse(fragment: &str) -> Option<Result<String, LevelCodeError>> {
    let fragment = fragment.strip_prefix(FRAGMENT_MARK).unwrap_or(fragment);
    let value = fragment
        .split(PARAM_SEPARATOR)
        .find_map(|param| param.strip_prefix(LEVEL_PARAM))?;
    if value.len() > MAX_ENCODED_LEN {
        return Some(Err(LevelCodeError::TooLong {
            len: value.len(),
            max: MAX_ENCODED_LEN,
        }));
    }
    Some(
        parse_level_code(&percent_decode(value))
            .map(|rows| format!("{LEVEL_CODE_PREFIX}{}", rows.join(ROW_SEPARATOR))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://example.test/play/?x=1";

    fn canonical(rows: &[&str]) -> String {
        format!("{LEVEL_CODE_PREFIX}{}", rows.join(ROW_SEPARATOR))
    }

    fn fragment_of(link: &str) -> &str {
        &link[link.find(FRAGMENT_MARK).unwrap()..]
    }

    #[test]
    fn round_trip_encodes_steel_and_row_separators() {
        let code = canonical(&["1#E#TGMBR000000", "000000000000006"]);
        let link = build(&format!("{BASE}#old"), &code);
        assert!(link.starts_with(&format!("{BASE}#level=KTX1%3A")), "{link}");
        let value = &fragment_of(&link)[1..];
        assert!(!value.contains('#') && !value.contains('/'));
        assert_eq!(parse(fragment_of(&link)), Some(Ok(code.clone())));
        assert_eq!(parse(value), Some(Ok(code)));
    }

    #[test]
    fn the_largest_code_round_trips() {
        let row = "#".repeat(14) + "1";
        let rows: Vec<&str> = std::iter::repeat_n(row.as_str(), 10).collect();
        let code = canonical(&rows);
        assert_eq!(code.len(), LEVEL_CODE_MAX_LEN);
        assert_eq!(parse(fragment_of(&build(BASE, &code))), Some(Ok(code)));
    }

    #[test]
    fn unknown_parameters_are_ignored_and_missing_level_is_none() {
        let code = canonical(&["111111111111111"]);
        let link = build(BASE, &code);
        let mixed = format!("#a=1&{}&z", &fragment_of(&link)[1..]);
        assert_eq!(parse(&mixed), Some(Ok(code)));
        for none in ["", "#", "#a=1&b=2", "#levels=1", "#xlevel=1"] {
            assert_eq!(parse(none), None, "{none}");
        }
    }

    #[test]
    fn hostile_input_is_rejected_without_panicking() {
        let long = format!("#level={}", "1".repeat(MAX_ENCODED_LEN + 1));
        assert!(matches!(
            parse(&long),
            Some(Err(LevelCodeError::TooLong { .. }))
        ));
        for bad in [
            "#level=",
            "#level=%",
            "#level=%2",
            "#level=%zz1",
            "#level=%+1",
            "#level=1%",
            "#level=%FF%FE",
            "#level=%C3",
            "#level=1\u{e9}\u{1f600}",
            "#level=%\u{e9}1",
            "#level=000",
            "#level=%00",
            "#level=<script>",
        ] {
            assert!(matches!(parse(bad), Some(Err(_))), "{bad}");
        }
    }
}
