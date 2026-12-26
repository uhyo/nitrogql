use nitrogql_ast::{TypeSystemOrExtensionDocument, base::Pos, operation_ext::OperationDocumentExt};
use nitrogql_error::{ErrorCode, PositionedError};
use oxc_graphql_parser::{
    Allocator, Parser,
    ast::{Ast, Document, Span},
};
use thiserror::Error;

use self::builder::Builder;

mod builder;

#[derive(Error, Debug)]
#[error("Parse error: {0}")]
pub struct ParseErrorMessage(String);

/// Struct that expresses parse error.
#[derive(Debug)]
pub struct ParseError {
    position: Pos,
    message: String,
}

impl ParseError {
    /// Extracts error message.
    pub fn into_message(self) -> String {
        self.message
    }
}

impl From<ParseError> for PositionedError {
    fn from(value: ParseError) -> Self {
        let position = value.position;
        let additional_info = vec![];
        let inner = ParseErrorMessage(value.message).into();

        PositionedError::new(inner, Some(position), additional_info)
            .with_code(ErrorCode::SyntaxError)
    }
}

/// Maximum depth of nested selections, values and types.
/// Real documents are far from it. It keeps the stack from overflowing,
/// which aborts the process or breaks the loader until it is created again.
const RECURSION_LIMIT: usize = 200;

/// Parses an operation document.
/// `file` is the index of the file, recorded in every `Pos` of the result.
pub fn parse_operation_document(
    document: &str,
    file: usize,
) -> Result<OperationDocumentExt<'_>, ParseError> {
    let allocator = Allocator::default();
    let ast = parse(&allocator, document);
    let builder = Builder::new(document, file);
    let imports = builder.imports(ast.comments())?;
    if let Some(error) = ast.errors().next() {
        // A document only with `#import` is not empty, though it is to the parser,
        // which regards them as comments.
        let is_empty = error.is_eof() && ast.document().span.start as usize == document.len();
        if !(is_empty && !imports.is_empty()) {
            return Err(builder.syntax_error(error));
        }
    }
    builder.operation_document(ast.document(), imports)
}

/// Parses a type system document.
/// `file` is the index of the file, recorded in every `Pos` of the result.
pub fn parse_type_system_document(
    document: &str,
    file: usize,
) -> Result<TypeSystemOrExtensionDocument<'_>, ParseError> {
    let allocator = Allocator::default();
    let ast = parse(&allocator, document);
    let builder = Builder::new(document, file);
    if let Some(import) = builder.imports(ast.comments())?.first() {
        return Err(builder.misplaced_import(import));
    }
    if let Some(error) = ast.errors().next() {
        return Err(builder.syntax_error(error));
    }
    builder.type_system_document(ast.document())
}

fn parse<'a>(allocator: &'a Allocator, source: &'a str) -> Ast<'a, Document<'a>> {
    Parser::new(allocator, source)
        .recursion_limit(RECURSION_LIMIT)
        .parse()
}

/// Converts a byte range in the AST of the parser.
fn to_range(span: Span) -> std::ops::Range<usize> {
    span.start as usize..span.end as usize
}
