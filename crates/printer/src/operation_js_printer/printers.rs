use std::collections::HashMap;

use crate::{
    json_printer::{ExecutableDefinitionRef, print_to_json_string},
    utils::fragment_names_in_selection_set,
};
use nitrogql_ast::operation::{FragmentDefinition, OperationDefinition};
use sourcemap_writer::SourceMapWriter;

/// Print the runtime value of given operation.
pub fn print_operation_runtime(
    writer: &mut impl SourceMapWriter,
    operation: &OperationDefinition,
    fragments: &HashMap<&str, &FragmentDefinition>,
    json_shadowed: bool,
) {
    let fragments_to_include = fragment_names_in_selection_set(&operation.selection_set, |name| {
        fragments.get(name).copied()
    })
    .into_iter()
    .map(|name| {
        ExecutableDefinitionRef::FragmentDefinition(
            fragments.get(name).expect("fragment not found"),
        )
    });
    let this_document = vec![ExecutableDefinitionRef::OperationDefinition(operation)]
        .into_iter()
        .chain(fragments_to_include)
        .collect::<Vec<_>>();
    write_runtime_value(
        writer,
        &print_to_json_string(&this_document[..]),
        json_shadowed,
    );
}

/// Print the runtime value of given fragment.
pub fn print_fragment_runtime(
    writer: &mut impl SourceMapWriter,
    fragment: &FragmentDefinition,
    fragments: &HashMap<&str, &FragmentDefinition>,
    json_shadowed: bool,
) {
    let fragments_to_include = fragment_names_in_selection_set(&fragment.selection_set, |name| {
        fragments.get(name).copied()
    })
    .into_iter()
    .filter(|f| {
        // Filter out the fragment we are currently processing
        *f != fragment.name.name
    })
    .map(|name| {
        ExecutableDefinitionRef::FragmentDefinition(
            fragments.get(name).expect("fragment not found"),
        )
    });
    // Generated document is the collection of all relevant fragments,
    // and the fragment we are currently processing
    // comes first in the list
    let this_document = vec![ExecutableDefinitionRef::FragmentDefinition(fragment)]
        .into_iter()
        .chain(fragments_to_include)
        .collect::<Vec<_>>();
    write_runtime_value(
        writer,
        &print_to_json_string(&this_document[..]),
        json_shadowed,
    );
}

/// Writes a JavaScript expression that evaluates to the value of given JSON.
///
/// The value is emitted as a `JSON.parse` call of a string literal instead of an object literal,
/// because JavaScript engines parse JSON much faster than object literals.
/// The call is marked as pure so that bundlers can still remove unused documents.
/// webpack emits JSON modules in the same form.
///
/// If the global `JSON` is shadowed in the module (e.g. by a variable from `fragment JSON on ...`),
/// the value is emitted as an object literal instead.
fn write_runtime_value(writer: &mut impl SourceMapWriter, json: &str, json_shadowed: bool) {
    if json_shadowed {
        writer.write(json);
        return;
    }
    writer.write("/*#__PURE__*/JSON.parse('");
    writer.write(&escape_string_literal(json));
    writer.write("')");
}

/// Escapes given string for the content of a single-quoted JavaScript string literal.
/// The input is JSON, so it does not contain raw line feeds or other control characters.
fn escape_string_literal(str: &str) -> String {
    let mut literal = String::with_capacity(str.len() + 32);
    for c in str.chars() {
        match c {
            '\\' | '\'' => {
                literal.push('\\');
                literal.push(c);
            }
            // Line terminators that were not allowed in string literals before ES2019
            '\u{2028}' => literal.push_str("\\u2028"),
            '\u{2029}' => literal.push_str("\\u2029"),
            _ => literal.push(c),
        }
    }
    literal
}

#[cfg(test)]
mod tests {
    use super::escape_string_literal;

    #[test]
    fn escape_string_literal_escapes_quotes_backslashes_and_line_terminators() {
        assert_eq!(
            escape_string_literal(
                "{\"a\":\"it's \\\"q\\\" \\\\ \\n \u{e9} \u{1F600} \\u2028 \u{2028}\u{2029}\"}"
            ),
            "{\"a\":\"it\\'s \\\\\"q\\\\\" \\\\\\\\ \\\\n \u{e9} \u{1F600} \\\\u2028 \\u2028\\u2029\"}"
        );
    }
}
