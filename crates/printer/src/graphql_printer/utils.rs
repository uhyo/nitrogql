use sourcemap_writer::SourceMapWriter;

/// Print string in the GraphQL string literal format.
pub fn print_string(s: &str, writer: &mut impl SourceMapWriter) {
    let mut result = String::with_capacity(s.len());
    if is_printable_as_block_string(s) {
        // The value starts on a new line because the first line of a block string
        // does not count towards the common indentation.
        result.push_str("\"\"\"\n");
        result.push_str(&s.replace("\"\"\"", "\\\"\"\""));
        result.push_str("\n\"\"\"");
    } else {
        // single line string
        result.push('"');
        for c in s.chars() {
            match c {
                '"' => result.push_str("\\\""),
                '\\' => result.push_str("\\\\"),
                '\r' => result.push_str("\\r"),
                '\n' => result.push_str("\\n"),
                c if c.is_control() => {
                    result.push_str(&format!("\\u{{{:x}}}", c as u32));
                }
                c => result.push(c),
            }
        }
        result.push('"');
    }
    writer.write(&result);
}

/// Whether given string is multiline and keeps its value when printed as a block string.
/// Common indentation, blank first and last lines, and `\r` would be lost.
fn is_printable_as_block_string(s: &str) -> bool {
    let is_blank = |line: &str| line.trim_start_matches([' ', '\t']).is_empty();
    s.contains('\n')
        && !s.contains('\r')
        && !s.split('\n').next().is_some_and(is_blank)
        && !s.rsplit('\n').next().is_some_and(is_blank)
        && s.split('\n')
            .any(|line| !line.is_empty() && !line.starts_with([' ', '\t']))
}
