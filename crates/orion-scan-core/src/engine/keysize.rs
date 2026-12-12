//! Key-size extraction ported from the legacy ECDAT detector.
//!
//! The rule's `key_size_regex` is searched on the *same line* as the match,
//! whether or not it appears near the match. The first capture group that is
//! purely digits wins; if no capture group is numeric, the digits of the whole
//! match are joined.

use regex::Regex;

/// Extract a key size in bits from `line`, or `None` when not determinable.
#[must_use]
pub fn extract_key_size(key_size_regex: Option<&Regex>, line: &str) -> Option<u32> {
    let regex = key_size_regex?;
    let captures = regex.captures(line)?;
    digits_from_groups(&captures)
}

/// Return the first all-digit capture group, else the digits of the whole
/// match.
fn digits_from_groups(captures: &regex::Captures<'_>) -> Option<u32> {
    for group in captures.iter().skip(1) {
        let Some(group) = group else {
            continue;
        };
        let text = group.as_str();
        if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) {
            return text.parse().ok();
        }
    }

    let whole = captures.get(0)?.as_str();
    let digits: String = whole.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use regex::Regex;

    use super::extract_key_size;

    fn regex(pattern: &str) -> Regex {
        Regex::new(pattern).expect("test regex must compile")
    }

    #[test]
    fn extracts_the_aes_suffix_size() {
        let aes = regex(
            r"(?:AES_set_(?:en|de)crypt_key\s*\([^,]+,\s*(\d{3})\s*,|(?:aes|AES)[-_](\d{3})(?:[-_][a-z0-9]+)?)",
        );

        assert_eq!(
            extract_key_size(Some(&aes), "cipher = AES-256-GCM(key)"),
            Some(256)
        );
        assert_eq!(
            extract_key_size(Some(&aes), "aes_128_cbc = get_cipher()"),
            Some(128)
        );
        assert_eq!(
            extract_key_size(Some(&aes), "AES_set_encrypt_key(ctx, 192, key);"),
            Some(192)
        );
        assert_eq!(extract_key_size(Some(&aes), "aesgcm = AESGCM(key)"), None);
    }

    #[test]
    fn prefers_the_first_all_digit_capture_group() {
        let pair = regex(r"(\d+)-(\d+)");

        assert_eq!(extract_key_size(Some(&pair), "key = 128-256"), Some(128));
    }

    #[test]
    fn falls_back_to_digits_in_the_whole_match() {
        let mixed = regex(r"AES[^\d]*(\d+[a-z]?)");

        assert_eq!(extract_key_size(Some(&mixed), "AES-256x"), Some(256));
    }

    #[test]
    fn missing_regex_pattern_or_digits_returns_none() {
        let aes = regex(r"AES[-_](\d+)");

        assert_eq!(extract_key_size(None, "AES-256"), None);
        assert_eq!(extract_key_size(Some(&aes), "AES-GCM"), None);
        assert_eq!(extract_key_size(Some(&aes), "nothing here"), None);
    }

    #[test]
    fn empty_or_oversized_groups_do_not_parse() {
        let empty = regex(r"key()(\d+)");
        assert_eq!(extract_key_size(Some(&empty), "key4096"), Some(4096));

        let oversized = regex(r"(\d{20})");
        assert_eq!(
            extract_key_size(Some(&oversized), "12345678901234567890"),
            None
        );
    }
}
