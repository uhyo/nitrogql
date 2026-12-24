use crate::parts;

use super::{Rule, base::build_variable, utils::PairExt};
use pest::iterators::Pair;

use nitrogql_ast::value::{
    Arguments, BooleanValue, EnumValue, FloatValue, IntValue, ListValue, NullValue, ObjectValue,
    StringValue, Value,
};

/// Builds Value from given Pair for Value.
pub fn build_value(pair: Pair<Rule>, file: usize) -> Value {
    let pair = pair.only_child();
    let position = pair.to_pos(file);
    match pair.as_rule() {
        Rule::Variable => Value::Variable(build_variable(pair, file)),
        Rule::IntValue => Value::IntValue(IntValue {
            position,
            value: pair.as_str(),
        }),
        Rule::FloatValue => Value::FloatValue(FloatValue {
            position,
            value: pair.as_str(),
        }),
        Rule::StringValue => Value::StringValue(build_string_value(pair, file)),
        Rule::BooleanValue => {
            let keyword = pair.only_child();
            Value::BooleanValue(BooleanValue {
                position,
                keyword: keyword.as_str(),
                value: match keyword.as_rule() {
                    Rule::KEYWORD_false => false,
                    Rule::KEYWORD_true => true,
                    rule => panic!("Unexpected rule {:?} as a child of BooleanValue", rule),
                },
            })
        }
        Rule::NullValue => Value::NullValue(NullValue {
            position,
            keyword: pair.as_str(),
        }),
        Rule::EnumValue => Value::EnumValue(EnumValue {
            position,
            value: pair.as_str(),
        }),
        Rule::ListValue => {
            let values = pair
                .all_children(Rule::Value)
                .into_iter()
                .map(|pair| build_value(pair, file))
                .collect();
            Value::ListValue(ListValue { position, values })
        }
        Rule::ObjectValue => {
            let fields = pair
                .all_children(Rule::ObjectField)
                .into_iter()
                .map(|field| {
                    let (name, value) = parts!(field, Name, Value);
                    (name.to_ident(file), build_value(value, file))
                })
                .collect();
            Value::ObjectValue(ObjectValue { position, fields })
        }
        rule => panic!("Unexpected rule {:?} as a child of Value", rule),
    }
}

/// Builds Arguments from given Pair for Arguments.
pub fn build_arguments(pair: Pair<Rule>, file: usize) -> Arguments {
    let position = pair.to_pos(file);
    Arguments {
        position,
        arguments: pair
            .all_children(Rule::Argument)
            .into_iter()
            .map(|pair| {
                let (name, value) = parts!(pair, Name, Value);
                (name.to_ident(file), build_value(value, file))
            })
            .collect(),
    }
}

pub fn build_string_value(pair: Pair<Rule>, file: usize) -> StringValue {
    let pair = pair.only_child();
    let position = pair.to_pos(file);
    match pair.as_rule() {
        Rule::EmptyStringValue => StringValue {
            position,
            value: String::new(),
        },
        Rule::BlockStringValue => {
            // multi line literal
            let pair_str = pair.as_str();
            let (_, end) = pair_str.split_at(3);
            let (mid, _) = end.split_at(end.len() - 3);
            StringValue {
                position,
                value: decode_block_string_value(mid),
            }
        }
        Rule::NormalStringValue => StringValue {
            position,
            value: decode_normal_string_value(pair)
                .unwrap_or_else(|_| unreachable!("escape sequences are checked before building")),
        },
        rule => panic!("Unexpected rule as a child of StringValue: {:?}", rule),
    }
}

/// Returns the value of a block string from the raw text between its delimiters.
/// See `BlockStringValue()` in the GraphQL specification.
fn decode_block_string_value(raw: &str) -> String {
    let raw = raw
        .replace("\\\"\"\"", "\"\"\"")
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let indent = |line: &str| line.len() - line.trim_start_matches([' ', '\t']).len();
    let is_blank = |line: &str| indent(line) == line.len();

    // The first line does not count towards the common indentation.
    let common_indent = raw
        .split('\n')
        .skip(1)
        .filter(|line| !is_blank(line))
        .map(indent)
        .min()
        .unwrap_or(0);
    let lines: Vec<&str> = raw
        .split('\n')
        .enumerate()
        .map(|(i, line)| match i {
            0 => line,
            _ => line.get(common_indent..).unwrap_or(""),
        })
        .collect();

    let first = lines.iter().position(|line| !is_blank(line));
    let last = lines.iter().rposition(|line| !is_blank(line));
    match (first, last) {
        (Some(first), Some(last)) => lines[first..=last].join("\n"),
        _ => String::new(),
    }
}

/// Decodes the characters of given NormalStringValue.
/// Returns the escape sequence that does not denote a Unicode scalar value, if any.
pub fn decode_normal_string_value(pair: Pair<'_, Rule>) -> Result<String, Pair<'_, Rule>> {
    let mut value = String::new();
    let mut characters = pair.into_inner().map(|pair| pair.only_child()).peekable();
    while let Some(pair) = characters.next() {
        let character = match pair.as_rule() {
            Rule::EscapedUnicodeBrace => {
                let digits = pair.clone().only_child();
                u32::from_str_radix(digits.as_str(), 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            Rule::EscapedUnicode4 => match escaped_unicode4_value(&pair) {
                leading @ 0xD800..=0xDBFF => {
                    // A leading surrogate must be followed by a trailing surrogate,
                    // and the pair denotes one character.
                    characters
                        .next_if(|next| {
                            next.as_rule() == Rule::EscapedUnicode4
                                && matches!(escaped_unicode4_value(next), 0xDC00..=0xDFFF)
                        })
                        .and_then(|trailing| {
                            let trailing = escaped_unicode4_value(&trailing);
                            char::from_u32(
                                0x10000 + ((leading - 0xD800) << 10) + (trailing - 0xDC00),
                            )
                        })
                }
                // None for a trailing surrogate without a leading one
                code => char::from_u32(code),
            },
            Rule::EscapedCharacter => Some(match pair.as_str() {
                "\\\"" => '"',
                "\\\\" => '\\',
                "\\/" => '/',
                "\\b" => '\u{0008}',
                "\\f" => '\u{000c}',
                "\\n" => '\n',
                "\\r" => '\r',
                "\\t" => '\t',
                c => panic!("Unknown escape sequence '{}'", c),
            }),
            Rule::NormalStringCharacter => pair.as_str().chars().next(),
            rule => panic!("Unexpected rule {:?}", rule),
        };
        match character {
            Some(character) => value.push(character),
            None => return Err(pair),
        }
    }
    Ok(value)
}

/// Returns the value of given EscapedUnicode4 (`\uXXXX`).
fn escaped_unicode4_value(pair: &Pair<'_, Rule>) -> u32 {
    // removes \u
    let (_, code_str) = pair.as_str().split_at(2);
    u32::from_str_radix(code_str, 16).expect("EscapedUnicode4 has 4 hex digits")
}
