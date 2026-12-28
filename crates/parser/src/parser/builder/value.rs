use std::borrow::Cow;

use nitrogql_ast::{
    value::{
        Arguments, BooleanValue, EnumValue, FloatValue, IntValue, ListValue, NullValue,
        ObjectValue, StringValue, Value,
    },
    variable::Variable,
};
use oxc_graphql_parser::ast::{self as raw, Span};

use super::{Builder, Result};

impl<'a> Builder<'a> {
    /// Builds the value of a node with given span.
    fn value_of(&self, node: Span, value: Option<&raw::Value>) -> Result<Value<'a>> {
        match value {
            Some(value) => self.value(value),
            None => Err(self.error(node, "expected a valid Value")),
        }
    }

    pub fn value(&self, value: &raw::Value) -> Result<Value<'a>> {
        let position = self.pos(value.span());
        let text = self.text(value.span());
        Ok(match value {
            raw::Value::Variable(variable) => Value::Variable(self.variable(variable)),
            raw::Value::Int(_) => Value::IntValue(IntValue {
                position,
                value: text,
            }),
            raw::Value::Float(_) => Value::FloatValue(FloatValue {
                position,
                value: text,
            }),
            raw::Value::String(value) => Value::StringValue(self.string(value.span)),
            raw::Value::Boolean(value) => Value::BooleanValue(BooleanValue {
                position,
                keyword: text,
                value: value.value,
            }),
            raw::Value::Null(_) => Value::NullValue(NullValue {
                position,
                keyword: text,
            }),
            raw::Value::Enum(_) => Value::EnumValue(EnumValue {
                position,
                value: text,
            }),
            raw::Value::List(list) => Value::ListValue(ListValue {
                position,
                values: list
                    .values
                    .iter()
                    .map(|value| self.value(value))
                    .collect::<Result<_>>()?,
            }),
            raw::Value::Object(object) => Value::ObjectValue(ObjectValue {
                position,
                fields: object
                    .fields
                    .iter()
                    .map(|field| {
                        let value = self.value_of(field.span, field.value.as_ref())?;
                        Ok((self.ident(field.name.span), value))
                    })
                    .collect::<Result<_>>()?,
            }),
            raw::Value::Missing(span) => {
                return Err(self.error(*span, "expected a valid Value"));
            }
        })
    }

    pub fn variable(&self, variable: &raw::Variable) -> Variable<'a> {
        Variable {
            name: self.text(variable.name.span),
            position: self.pos(variable.span),
        }
    }

    pub fn arguments(&self, arguments: Option<&raw::Arguments>) -> Result<Option<Arguments<'a>>> {
        let Some(arguments) = arguments else {
            return Ok(None);
        };
        // The parser accepts `()`.
        if arguments.items.is_empty() {
            return Err(self.error(arguments.span, "expected an Argument"));
        }
        Ok(Some(Arguments {
            position: self.pos(arguments.span),
            arguments: arguments
                .items
                .iter()
                .map(|argument| {
                    let value = self.value_of(argument.span, argument.value.as_ref())?;
                    Ok((self.ident(argument.name.span), value))
                })
                .collect::<Result<_>>()?,
        }))
    }

    pub fn description(&self, description: Option<&raw::StringValue>) -> Option<StringValue> {
        description.map(|description| self.string(description.span))
    }

    /// Builds a string value from its span, which includes the quotes.
    pub fn string(&self, span: Span) -> StringValue {
        let text = self.text(span);
        let value = match text.strip_prefix("\"\"\"") {
            Some(rest) => decode_block_string_value(&rest[..rest.len() - 3]),
            None => decode_string_value(&text[1..text.len() - 1]),
        };
        StringValue {
            position: self.pos(span),
            value,
        }
    }
}

/// Returns the value of a block string from the raw text between its delimiters.
/// See `BlockStringValue()` in the GraphQL specification.
fn decode_block_string_value(raw: &str) -> String {
    // Without line breaks and escape sequences, it is the text itself unless it is blank.
    if !raw.contains(['\n', '\r', '\\']) {
        return match raw.trim_start_matches([' ', '\t']) {
            "" => String::new(),
            _ => raw.to_owned(),
        };
    }
    let mut raw = Cow::Borrowed(raw);
    if raw.contains('\\') {
        raw = raw.replace("\\\"\"\"", "\"\"\"").into();
    }
    if raw.contains('\r') {
        raw = raw.replace("\r\n", "\n").replace('\r', "\n").into();
    }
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

    let mut value = String::with_capacity(raw.len());
    // Length of `value` without blank lines at the end
    let mut len = 0;
    for (i, line) in raw.split('\n').enumerate() {
        let is_blank = is_blank(line);
        // Blank lines at the beginning are removed, too.
        if is_blank && len == 0 {
            continue;
        }
        if len > 0 {
            value.push('\n');
        }
        value.push_str(match i {
            0 => line,
            _ => line.get(common_indent..).unwrap_or(""),
        });
        if !is_blank {
            len = value.len();
        }
    }
    value.truncate(len);
    value
}

/// Returns the value of a string from the raw text between its quotes.
/// Its escape sequences are valid, as the parser checks them.
fn decode_string_value(raw: &str) -> String {
    if !raw.contains('\\') {
        return raw.to_owned();
    }
    let mut value = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some((before, escape)) = rest.split_once('\\') {
        value.push_str(before);
        let mut chars = escape.chars();
        value.push(match chars.next() {
            Some('b') => '\u{0008}',
            Some('f') => '\u{000c}',
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some('u') => {
                let (code, after) = decode_unicode_escape(chars.as_str());
                chars = after.chars();
                char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
            }
            // `"`, `\` and `/`
            Some(c) => c,
            None => break,
        });
        rest = chars.as_str();
    }
    value.push_str(rest);
    value
}

/// Decodes a Unicode escape sequence after its `\u`, along with the trailing surrogate
/// if it is a leading one. Returns the code point and the rest of the text.
fn decode_unicode_escape(text: &str) -> (u32, &str) {
    let hex = |digits: &str| u32::from_str_radix(digits, 16).unwrap_or(u32::MAX);
    if let Some((digits, rest)) = text.strip_prefix('{').and_then(|t| t.split_once('}')) {
        return (hex(digits), rest);
    }
    let (digits, rest) = text.split_at(4);
    match hex(digits) {
        leading @ 0xD800..=0xDBFF => {
            let (trailing, rest) = rest.split_at("\\uXXXX".len());
            let trailing = hex(&trailing[2..]);
            (
                0x10000 + ((leading - 0xD800) << 10) + (trailing - 0xDC00),
                rest,
            )
        }
        code => (code, rest),
    }
}
