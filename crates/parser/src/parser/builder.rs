//! This module builds ast from raw parser result.

use self::{
    operation::build_executable_definition, type_system::build_type_system_definition_or_extension,
    utils::PairExt, value::decode_normal_string_value,
};

use super::{ParseError, Rule};
use nitrogql_ast::{
    operation_ext::OperationDocumentExt, type_system::TypeSystemOrExtensionDocument,
};
use pest::iterators::Pairs;

mod base;
mod directives;
mod operation;
mod selection_set;
mod r#type;
mod type_system;
mod utils;
mod value;

/// Checks that `\u` escape sequences in string values denote Unicode scalar values,
/// which the grammar does not check. Builders assume that this check has passed.
pub fn check_escape_sequences(
    pairs: &Pairs<Rule>,
    document: &str,
    file: usize,
) -> Result<(), ParseError> {
    // Looking for string values costs a walk over the whole document,
    // so do it only when the source has an escape sequence that can be invalid.
    if !may_have_invalid_escape_sequence(document) {
        return Ok(());
    }
    for pair in pairs.clone().flatten() {
        if pair.is_rule(Rule::NormalStringValue)
            && let Err(escape) = decode_normal_string_value(pair)
        {
            return Err(ParseError {
                position: escape.to_pos(file),
                message: format!("Invalid Unicode escape sequence '{}'", escape.as_str()),
            });
        }
    }
    Ok(())
}

/// Returns whether given source has a `\u` escape sequence that may not denote
/// a Unicode scalar value: a surrogate (`\uD800` to `\uDFFF`, which is valid
/// in a surrogate pair) or a braced one out of range.
/// The source may include escape sequences outside of string values
/// (e.g. in comments), so this can return true for a valid document.
fn may_have_invalid_escape_sequence(document: &str) -> bool {
    document.match_indices("\\u").any(|(index, _)| {
        let rest = &document[index + 2..];
        match rest.as_bytes() {
            [b'D' | b'd', b'8'..=b'9' | b'A'..=b'F' | b'a'..=b'f', ..] => true,
            [b'{', ..] => {
                let digits = rest[1..]
                    .split(|c: char| !c.is_ascii_hexdigit())
                    .next()
                    .unwrap_or_default();
                u32::from_str_radix(digits, 16)
                    .ok()
                    .and_then(char::from_u32)
                    .is_none()
            }
            _ => false,
        }
    })
}

pub fn build_operation_document(pairs: Pairs<Rule>, file: usize) -> OperationDocumentExt {
    if let Some(pair) = pairs.into_iter().next() {
        match pair.as_rule() {
            Rule::ExecutableDocument => {
                let position = pair.to_pos(file);
                let definitions: Vec<_> = pair
                    .into_inner()
                    .filter(|pair| pair.is_rule(Rule::ExecutableDefinition))
                    .map(|pair| build_executable_definition(pair, file))
                    .collect();
                return OperationDocumentExt {
                    position,
                    definitions,
                };
            }
            rule => panic!("Unexpected Rule {:?}", rule),
        }
    }
    panic!("Empty document")
}

pub fn build_type_system_or_extension_document(
    pairs: Pairs<Rule>,
    file: usize,
) -> TypeSystemOrExtensionDocument {
    if let Some(pair) = pairs.into_iter().next() {
        match pair.as_rule() {
            Rule::TypeSystemExtensionDocument => {
                let definitions: Vec<_> = pair
                    .into_inner()
                    .filter(|pair| pair.is_rule(Rule::TypeSystemDefinitionOrExtension))
                    .map(|pair| build_type_system_definition_or_extension(pair, file))
                    .collect();
                return TypeSystemOrExtensionDocument { definitions };
            }
            rule => panic!("Unexpected Rule {:?}", rule),
        }
    }
    panic!("Empty document")
}
