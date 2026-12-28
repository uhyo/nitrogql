//! This module builds our AST from the one of `oxc_graphql_parser`.
//!
//! Nodes of the latter only have byte ranges, so names and values are read from the source.
//! It also accepts some syntax that ours cannot express or that is not in the specification,
//! which is reported as errors here.

use std::cell::Cell;

use nitrogql_ast::{
    base::{Ident, Keyword, Pos},
    directive::Directive,
    r#type::{ListType, NamedType, NonNullType, Type},
};
use oxc_graphql_parser::{
    Lexer, TokenKind,
    ast::{self as raw, Span},
};

use super::{ParseError, to_range};

mod import;
mod operation;
mod type_system;
mod value;

type Result<T> = std::result::Result<T, ParseError>;

pub struct Builder<'a> {
    source: &'a str,
    /// Byte offsets of the beginning of each line.
    line_starts: Vec<usize>,
    /// Line of the last position. Nodes are mostly visited in the order of
    /// the source, so the next position is usually on this line or shortly after it.
    last_line: Cell<usize>,
    is_ascii: bool,
    file: usize,
}

impl<'a> Builder<'a> {
    pub fn new(source: &'a str, file: usize) -> Self {
        let next_lines = memchr::memchr_iter(b'\n', source.as_bytes()).map(|index| index + 1);
        Self {
            source,
            line_starts: std::iter::once(0).chain(next_lines).collect(),
            last_line: Cell::new(0),
            is_ascii: source.is_ascii(),
            file,
        }
    }

    /// Converts an error of the parser.
    pub fn syntax_error(&self, error: &oxc_graphql_parser::Error) -> ParseError {
        // The source of the token at the error. An unterminated string has
        // the rest of the document, so take only the first line.
        let token = error.data().lines().next().unwrap_or_default();
        let start = error.index() as u32;
        self.error(
            Span::new(start, start + token.len() as u32),
            error.message(),
        )
    }

    fn error(&self, span: Span, message: impl Into<String>) -> ParseError {
        ParseError {
            position: self.pos(span),
            message: message.into(),
        }
    }

    fn text(&self, span: Span) -> &'a str {
        &self.source[to_range(span)]
    }

    /// Returns the position with 0-based line and column. Columns are counted in characters.
    fn pos(&self, span: Span) -> Pos {
        let range = to_range(span);
        let line = self.line_at(range.start);
        let before = self.line_starts[line]..range.start;
        let column = if self.is_ascii {
            before.len()
        } else {
            self.source[before].chars().count()
        };
        Pos::new(line, column, range, self.file)
    }

    /// Returns the 0-based line that has given byte offset.
    fn line_at(&self, offset: usize) -> usize {
        let starts = &self.line_starts;
        let last = self.last_line.get();
        let line = if starts[last] <= offset {
            // Look at a few lines before searching all of them.
            (last..last + 4).find(|line| starts.get(line + 1).is_none_or(|&next| offset < next))
        } else {
            None
        };
        let line = line.unwrap_or_else(|| starts.partition_point(|&start| start <= offset) - 1);
        self.last_line.set(line);
        line
    }

    fn ident(&self, span: Span) -> Ident<'a> {
        Ident {
            name: self.text(span),
            position: self.pos(span),
        }
    }

    /// Returns the first token at or after given byte offset, which must not be in a token.
    fn token_at(&self, offset: u32) -> Ident<'a> {
        // It is a name in most cases, so read it without the lexer.
        let start = self.skip_ignored(offset as usize);
        let rest = &self.source.as_bytes()[start..];
        let len = rest
            .iter()
            .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
            .count();
        if len > 0 && !rest[0].is_ascii_digit() {
            return self.ident(Span::new(start as u32, (start + len) as u32));
        }
        let token = Lexer::new(&self.source[offset as usize..])
            .flatten()
            .find(|token| !is_ignored(token.kind()));
        let span = token.map_or(Span::new(offset, offset), |token| {
            let start = offset + token.index() as u32;
            Span::new(start, start + token.data().len() as u32)
        });
        self.ident(span)
    }

    /// Returns the byte offset after whitespace, commas and comments at given one.
    fn skip_ignored(&self, mut offset: usize) -> usize {
        const BOM: &[u8] = "\u{feff}".as_bytes();
        let bytes = self.source.as_bytes();
        loop {
            let rest = &bytes[offset..];
            offset += match rest.first() {
                Some(b' ' | b'\t' | b'\n' | b'\r' | b',') => 1,
                Some(b'#') => memchr::memchr2(b'\n', b'\r', rest).unwrap_or(rest.len()),
                Some(_) if rest.starts_with(BOM) => BOM.len(),
                _ => return offset,
            };
        }
    }

    /// Returns the first keyword of a definition.
    fn keyword(&self, definition: Span, description: Option<&raw::StringValue>) -> Keyword<'a> {
        let start = description.map_or(definition.start, |description| description.span.end);
        let Ident { name, position } = self.token_at(start);
        Keyword { name, position }
    }

    fn directives(&self, directives: &[raw::Directive]) -> Result<Vec<Directive<'a>>> {
        directives
            .iter()
            .map(|directive| {
                Ok(Directive {
                    position: self.pos(directive.span),
                    name: self.ident(directive.name.span),
                    arguments: self.arguments(directive.arguments.as_ref())?,
                })
            })
            .collect()
    }

    fn named_types(&self, types: &[raw::NamedType]) -> Vec<Ident<'a>> {
        types
            .iter()
            .map(|named_type| self.ident(named_type.name.span))
            .collect()
    }

    /// Builds the type of a node with given span.
    fn type_of(&self, node: Span, ty: Option<&raw::Type>) -> Result<Type<'a>> {
        match ty {
            Some(ty) => self.r#type(ty),
            None => Err(self.error(node, "expected a type")),
        }
    }

    fn r#type(&self, ty: &raw::Type) -> Result<Type<'a>> {
        Ok(match ty {
            raw::Type::Named(ty) => Type::Named(NamedType {
                name: self.ident(ty.name.span),
            }),
            raw::Type::List(ty) => Type::List(Box::new(ListType {
                position: self.pos(ty.span),
                r#type: self.r#type(&ty.ty)?,
            })),
            raw::Type::NonNull(ty) => Type::NonNull(Box::new(NonNullType {
                r#type: self.r#type(&ty.ty)?,
            })),
            raw::Type::Missing(span) => return Err(self.error(*span, "expected a type")),
        })
    }
}

fn is_ignored(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Whitespace | TokenKind::Comma | TokenKind::Comment
    )
}
