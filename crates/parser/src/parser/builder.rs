//! This module builds our AST from the one of `oxc_graphql_parser`.
//!
//! Nodes of the latter only have byte ranges, so names and values are read from the source.
//! It also accepts some syntax that ours cannot express or that is not in the specification,
//! which is reported as errors here.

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
    is_ascii: bool,
    file: usize,
}

impl<'a> Builder<'a> {
    pub fn new(source: &'a str, file: usize) -> Self {
        let line_ends = source.match_indices('\n').map(|(index, _)| index + 1);
        Self {
            source,
            line_starts: std::iter::once(0).chain(line_ends).collect(),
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
        let line = self
            .line_starts
            .partition_point(|&start| start <= range.start)
            - 1;
        let before = self.line_starts[line]..range.start;
        let column = if self.is_ascii {
            before.len()
        } else {
            self.source[before].chars().count()
        };
        Pos::new(line, column, range, self.file)
    }

    fn ident(&self, span: Span) -> Ident<'a> {
        Ident {
            name: self.text(span),
            position: self.pos(span),
        }
    }

    /// Returns the first token at or after given byte offset, which must not be in a token.
    fn token_at(&self, offset: u32) -> Ident<'a> {
        let token = Lexer::new(&self.source[offset as usize..])
            .flatten()
            .find(|token| !is_ignored(token.kind()));
        let span = token.map_or(Span::new(offset, offset), |token| {
            let start = offset + token.index() as u32;
            Span::new(start, start + token.data().len() as u32)
        });
        self.ident(span)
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
