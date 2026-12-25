//! Parser of `#import`, which is a comment in the GraphQL specification.

use nitrogql_ast::operation_ext::{ImportDefinition, ImportTarget};
use oxc_graphql_parser::{Lexer, TokenKind, ast::Span};

use super::{Builder, is_ignored};
use crate::parser::ParseError;

impl<'a> Builder<'a> {
    /// Returns `#import` in given comments.
    /// What only resembles it is just a comment.
    pub fn imports(&self, comments: &[Span]) -> Vec<ImportDefinition<'a>> {
        comments
            .iter()
            .filter_map(|&comment| self.import(comment))
            .collect()
    }

    /// `# import (Name | *)+ from "path"`
    fn import(&self, comment: Span) -> Option<ImportDefinition<'a>> {
        let text = self.text(comment);
        let content = text[1..].trim_start_matches(' ');
        if !content.starts_with("import") {
            return None;
        }
        let content_start = comment.end - content.len() as u32;
        let mut tokens = Lexer::new(content)
            .map(|token| match token {
                Ok(token) => (Some(token.kind()), token.data(), token.index()),
                // `*` is not a token of GraphQL.
                Err(error) => {
                    let index = error.index();
                    (None, &content[index..index + error.data().len()], index)
                }
            })
            .filter(|(kind, ..)| !kind.is_some_and(is_ignored))
            .map(|(kind, text, index)| {
                let start = content_start + index as u32;
                (kind, text, Span::new(start, start + text.len() as u32))
            });

        tokens.next().filter(|(_, text, _)| *text == "import")?;
        let mut targets = vec![];
        loop {
            match tokens.next()? {
                (Some(TokenKind::Name), "from", _) => break,
                (Some(TokenKind::Name), _, span) => {
                    targets.push(ImportTarget::Name(self.ident(span)));
                }
                (None, "*", _) => targets.push(ImportTarget::Wildcard),
                _ => return None,
            }
        }
        let (Some(TokenKind::StringValue), _, path) = tokens.next()? else {
            return None;
        };
        if targets.is_empty() || !matches!(tokens.next()?, (Some(TokenKind::Eof), ..)) {
            return None;
        }
        Some(ImportDefinition {
            position: self.pos(Span::new(comment.start, path.end)),
            targets,
            path: self.string(path),
        })
    }

    pub fn misplaced_import(&self, import: &ImportDefinition) -> ParseError {
        ParseError {
            position: import.position,
            message: "`#import` can only be used in the top level of an operation document"
                .to_owned(),
        }
    }
}
