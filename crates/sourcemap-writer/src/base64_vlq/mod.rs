const BASE64_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Appends the Base64 VLQ representation of given number to the buffer.
pub fn base64_vlq_into(input: isize, out: &mut String) {
    let sign_bit = input < 0;
    let mut value = input.unsigned_abs();

    if value < 16 {
        // one char exception (first character has 4 bit value space)
        let base64_code = (sign_bit as usize) | (value << 1);
        out.push(BASE64_CHARS[base64_code] as char);
        return;
    }

    let first_byte_code = (sign_bit as usize) | ((value & 0b1111) << 1) | 0b100000;
    out.push(BASE64_CHARS[first_byte_code] as char);
    value >>= 4;

    while value > 0 {
        let this_char_value = value & 0b11111;
        value >>= 5;
        let continuation_bit = if value > 0 { 0b100000 } else { 0 };
        let byte_code = continuation_bit | this_char_value;
        out.push(BASE64_CHARS[byte_code] as char);
    }
}

#[cfg(test)]
mod test {
    use super::base64_vlq_into;

    fn base64_vlq(input: isize) -> String {
        let mut out = String::new();
        base64_vlq_into(input, &mut out);
        out
    }

    #[test]
    fn base64() {
        assert_eq!(base64_vlq(0), "A");
        assert_eq!(base64_vlq(1), "C");
        assert_eq!(base64_vlq(2), "E");
        assert_eq!(base64_vlq(3), "G");
        assert_eq!(base64_vlq(4), "I");
        assert_eq!(base64_vlq(5), "K");
        assert_eq!(base64_vlq(6), "M");
        assert_eq!(base64_vlq(7), "O");
        assert_eq!(base64_vlq(8), "Q");
        assert_eq!(base64_vlq(9), "S");
        assert_eq!(base64_vlq(10), "U");
        assert_eq!(base64_vlq(11), "W");
        assert_eq!(base64_vlq(12), "Y");
        assert_eq!(base64_vlq(13), "a");
        assert_eq!(base64_vlq(14), "c");
        assert_eq!(base64_vlq(15), "e");
        assert_eq!(base64_vlq(16), "gB");
        assert_eq!(base64_vlq(17), "iB");

        assert_eq!(base64_vlq(175), "+K");

        assert_eq!(base64_vlq(-1), "D");
        assert_eq!(base64_vlq(-15), "f");
        assert_eq!(base64_vlq(-16), "hB");
    }

    #[test]
    fn multiple_continuation_characters() {
        assert_eq!(base64_vlq(511), "+f");
        assert_eq!(base64_vlq(512), "ggB");
        assert_eq!(base64_vlq(-512), "hgB");
        assert_eq!(base64_vlq(123456), "gkxH");
        assert_eq!(base64_vlq(i32::MAX as isize), "+/////D");
    }

    #[test]
    fn appends_to_existing_content() {
        let mut out = String::from(";");
        for value in [0, 16, -1] {
            base64_vlq_into(value, &mut out);
        }
        assert_eq!(out, ";AgBD");
    }
}
