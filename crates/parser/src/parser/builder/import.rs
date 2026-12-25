//! Parser of `#import`, which is a comment in the GraphQL specification.

use nitrogql_ast::operation_ext::{ImportDefinition, ImportTarget};
use oxc_graphql_parser::{Lexer, TokenKind, ast::Span};

use super::{Builder, Result, is_ignored};
use crate::parser::ParseError;

impl<'a> Builder<'a> {
    /// Returns `#import` in given comments.
    /// What only resembles it is just a comment.
    pub fn imports(&self, comments: &[Span]) -> Result<Vec<ImportDefinition<'a>>> {
        let mut imports = vec![];
        for &comment in comments {
            let content = self.text(comment)[1..].trim_start_matches(' ');
            if !content.starts_with("import") {
                continue;
            }
            let mut tokens = import_tokens(content, comment.end - content.len() as u32);
            let Some((targets, path)) = self.import(&mut tokens) else {
                continue;
            };
            // Not a comment, as the import would be lost without notice.
            if let Some((_, _, span)) = tokens.find(|(kind, ..)| *kind != Some(TokenKind::Eof)) {
                return Err(self.error(span, "expected the end of the line after `#import`"));
            }
            imports.push(ImportDefinition {
                position: self.pos(Span::new(comment.start, path.end)),
                targets,
                path: self.string(path),
            });
        }
        Ok(imports)
    }

    /// Reads `import (Name | *)+ from "path"`.
    /// Returns the targets and the span of the path.
    fn import(
        &self,
        tokens: &mut impl Iterator<Item = ImportToken<'a>>,
    ) -> Option<(Vec<ImportTarget<'a>>, Span)> {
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
        match tokens.next()? {
            (Some(TokenKind::StringValue), _, path) if !targets.is_empty() => Some((targets, path)),
            _ => None,
        }
    }

    pub fn misplaced_import(&self, import: &ImportDefinition) -> ParseError {
        ParseError {
            position: import.position,
            message: "`#import` can only be used in the top level of an operation document"
                .to_owned(),
        }
    }
}

/// A token in `#import`. The kind is `None` if it is not a token of GraphQL.
type ImportToken<'a> = (Option<TokenKind>, &'a str, Span);

/// Returns tokens in the content of a comment, which starts at given offset of the source.
fn import_tokens(content: &str, start: u32) -> impl Iterator<Item = ImportToken<'_>> {
    Lexer::new(content)
        .map(|token| match token {
            Ok(token) => (Some(token.kind()), token.data(), token.index()),
            // `*` is not a token of GraphQL.
            Err(error) => {
                let index = error.index();
                (None, &content[index..index + error.data().len()], index)
            }
        })
        .filter(|(kind, ..)| !kind.is_some_and(is_ignored))
        .map(move |(kind, text, index)| {
            let start = start + index as u32;
            (kind, text, Span::new(start, start + text.len() as u32))
        })
}
