//! Parser of `#import`, which is a comment in the GraphQL specification.

use nitrogql_ast::operation_ext::{ImportDefinition, ImportTarget};
use oxc_graphql_parser::{
    Lexer, TokenKind,
    ast::{self as raw, Span},
};

use super::{Builder, Result};
use crate::parser::ParseError;

/// Result of inspecting a comment for `#import`.
enum ParsedImport<'a> {
    /// A valid `#import` on a single line.
    Import {
        targets: Vec<ImportTarget<'a>>,
        path: Span,
    },
    /// A `#import` broken across multiple lines.
    Multiline,
    /// An ordinary comment.
    Comment,
}

/// Where a line ended inside an incomplete `#import`.
enum Continuation {
    /// Ended before `from`.
    Targets { has_any: bool },
    /// Ended right after `from` (with at least one target).
    Path,
}

impl<'a> Builder<'a> {
    /// Returns `#import` in given comments of an operation document.
    /// What only resembles it is just a comment, except that top-level multi-line `#import`
    /// and malformed path strings are reported as errors.
    pub fn imports(
        &self,
        comments: &[Span],
        document: &raw::Document,
    ) -> Result<Vec<ImportDefinition<'a>>> {
        self.parse_imports(comments, Some(document.definitions))
    }

    /// Rejects `#import` in a type system document.
    /// Multi-line lookahead and malformed-string errors are disabled so ordinary comments
    /// in SDL are not misreported.
    pub fn reject_imports(&self, comments: &[Span]) -> Result<()> {
        if let Some(import) = self.parse_imports(comments, None)?.first() {
            return Err(self.misplaced_import(import));
        }
        Ok(())
    }

    fn parse_imports(
        &self,
        comments: &[Span],
        definitions: Option<&[raw::Definition]>,
    ) -> Result<Vec<ImportDefinition<'a>>> {
        let mut imports = vec![];
        let mut defs = definitions.unwrap_or_default().iter().peekable();
        for &comment in comments {
            let text = self.text(comment);
            if !is_import_comment(text) {
                continue;
            }
            let report_invalid = definitions.is_some() && {
                while defs
                    .next_if(|def| def.span().end <= comment.start)
                    .is_some()
                {}
                defs.peek()
                    .is_none_or(|def| comment.start < def.span().start)
            };
            let content = text[1..].trim_start_matches(' ');
            let mut tokens = import_tokens(content, comment.end - content.len() as u32);
            let (targets, path) = match self.import(comment, &mut tokens, report_invalid)? {
                ParsedImport::Import { targets, path } => (targets, path),
                ParsedImport::Multiline => {
                    return Err(self.error(comment, "`#import` must be on one line"));
                }
                ParsedImport::Comment => continue,
            };
            // Trailing `# ...` is a comment, but other tokens would be lost without notice.
            if let Some(token) = tokens.find(|token| {
                !matches!(
                    token.kind.as_ref().ok(),
                    Some(TokenKind::Eof | TokenKind::Comment)
                )
            }) {
                return Err(self.error(token.span, "expected the end of the line after `#import`"));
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
    /// Returns the targets and the span of the path, or detects a multi-line `#import`
    /// or malformed path string when `report_invalid` is true.
    fn import(
        &self,
        comment: Span,
        tokens: &mut impl Iterator<Item = ImportToken<'a>>,
        report_invalid: bool,
    ) -> Result<ParsedImport<'a>> {
        // The caller already verified `is_import_comment`, so the first token is `import`.
        let first = tokens.next();
        debug_assert!(
            first.as_ref().is_some_and(
                |t| t.kind.as_ref().ok() == Some(&TokenKind::Name) && t.text == "import"
            )
        );
        let mut targets = vec![];
        let mut saw_from = false;
        for token in tokens.by_ref() {
            match (&token.kind, token.text) {
                (Ok(TokenKind::Name), "from") => {
                    saw_from = true;
                    break;
                }
                (Ok(TokenKind::Name), _) => {
                    targets.push(ImportTarget::Name(self.ident(token.span)));
                }
                (Err(_), "*") => targets.push(ImportTarget::Wildcard),
                (Ok(TokenKind::Eof), _) => break,
                // Another `#` on the same line (or any other unexpected token) means this is an ordinary comment.
                _ => return Ok(ParsedImport::Comment),
            }
        }
        if saw_from {
            if targets.is_empty() {
                return Ok(ParsedImport::Comment);
            }
            let Some(token) = tokens.next() else {
                return Ok(ParsedImport::Comment);
            };
            return match token.kind {
                Ok(TokenKind::StringValue) => Ok(ParsedImport::Import {
                    targets,
                    path: token.span,
                }),
                // Report malformed string literals (e.g. invalid Unicode escape or unterminated string)
                // rather than silently dropping a top-level `#import`.
                Err(error) if report_invalid && token.text.starts_with('"') => {
                    Err(self.error(token.span, error.message()))
                }
                Ok(TokenKind::Eof)
                    if report_invalid
                        && self.continues_as_import(comment.end, Continuation::Path) =>
                {
                    Ok(ParsedImport::Multiline)
                }
                _ => Ok(ParsedImport::Comment),
            };
        }
        if report_invalid
            && self.continues_as_import(
                comment.end,
                Continuation::Targets {
                    has_any: !targets.is_empty(),
                },
            )
        {
            Ok(ParsedImport::Multiline)
        } else {
            Ok(ParsedImport::Comment)
        }
    }

    /// Returns whether the source starting at `offset` completes a `#import` across lines.
    /// Ordinary comments are skipped, while another `#import` comment stops lookahead
    /// so we neither cross into it nor rescan consecutive `#import` comments quadratically.
    fn continues_as_import(&self, offset: u32, continuation: Continuation) -> bool {
        let rest = &self.source[offset as usize..];
        let mut tokens = Lexer::new(rest)
            .map(|token| match token {
                Ok(token) => (Ok(token.kind()), token.data()),
                Err(error) => {
                    let index = error.index();
                    (Err(()), &rest[index..index + error.data().len()])
                }
            })
            .filter(|(kind, text)| match kind {
                Ok(TokenKind::Whitespace | TokenKind::Comma) => false,
                Ok(TokenKind::Comment) => is_import_comment(text),
                _ => true,
            });
        if let Continuation::Targets { mut has_any } = continuation {
            let mut saw_from = false;
            for (kind, text) in tokens.by_ref() {
                match (kind, text) {
                    (Ok(TokenKind::Name), "from") => {
                        saw_from = true;
                        break;
                    }
                    (Ok(TokenKind::Name), _) | (Err(()), "*") => {
                        has_any = true;
                    }
                    _ => return false,
                }
            }
            if !saw_from || !has_any {
                return false;
            }
        }
        match tokens.next() {
            Some((Ok(TokenKind::StringValue), _)) => true,
            Some((Err(()), text)) if text.starts_with('"') => true,
            _ => false,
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

/// Returns whether a `#...` comment starts with the `import` keyword (after optional ASCII spaces).
fn is_import_comment(comment: &str) -> bool {
    let content = comment[1..].trim_start_matches(' ');
    content.strip_prefix("import").is_some_and(|rest| {
        rest.is_empty() || !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// A token in `#import`. The kind is `Err` if the lexer rejected it (such as `*` or a malformed string).
struct ImportToken<'a> {
    kind: std::result::Result<TokenKind, oxc_graphql_parser::Error>,
    text: &'a str,
    span: Span,
}

/// Returns tokens in the single-line comment `content`, which starts at given byte offset of the source.
/// Comments (`#...`) are kept so `import()` does not look past an inline comment on the same line.
fn import_tokens(content: &str, start: u32) -> impl Iterator<Item = ImportToken<'_>> {
    Lexer::new(content)
        .map(|token| match token {
            Ok(token) => (Ok(token.kind()), token.data(), token.index()),
            // `*` is not a token of GraphQL, and malformed strings produce lexer errors.
            Err(error) => {
                let index = error.index();
                let len = error.data().len();
                (Err(error), &content[index..index + len], index)
            }
        })
        .filter(|(kind, ..)| {
            !matches!(
                kind.as_ref().ok(),
                Some(TokenKind::Whitespace | TokenKind::Comma)
            )
        })
        .map(move |(kind, text, index)| {
            let start = start + index as u32;
            ImportToken {
                kind,
                text,
                span: Span::new(start, start + text.len() as u32),
            }
        })
}
