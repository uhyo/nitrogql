/// Gets length of UTF-16 code units for given string.
pub fn utf16_len(s: &str) -> usize {
    if s.is_ascii() {
        s.len()
    } else {
        s.chars().map(|c| c.len_utf16()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::utf16_len;

    #[test]
    fn counts_utf16_code_units() {
        assert_eq!(utf16_len(""), 0);
        assert_eq!(utf16_len("abc"), 3);
        assert_eq!(utf16_len("aäあ"), 3);
        assert_eq!(utf16_len("a😀"), 3);
    }
}
