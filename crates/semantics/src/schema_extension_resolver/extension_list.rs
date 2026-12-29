use rustc_hash::FxHashMap;
use thiserror::Error;

use nitrogql_ast::base::{HasPos, Pos};
use nitrogql_error::{ErrorCode, PositionedError};

pub struct ExtensionList<'a, OriginalType: HasPos, ExtensionType: HasPos> {
    name_of_elem: &'a str,
    /// Items in order of first appearance.
    items: Vec<ExtensionItem<OriginalType, ExtensionType>>,
    /// Indices of `items` by name.
    indices: FxHashMap<Option<&'a str>, usize>,
}

struct ExtensionItem<OriginalType, ExtensionType> {
    original: Option<OriginalType>,
    extensions: Vec<ExtensionType>,
}

impl<OriginalType, ExtensionType> Default for ExtensionItem<OriginalType, ExtensionType> {
    fn default() -> Self {
        ExtensionItem {
            original: None,
            extensions: vec![],
        }
    }
}

#[derive(Error, Debug)]
pub enum ExtensionErrorMessage {
    #[error("Duplicated declaration of {name_of_elem} '{name}'")]
    DuplicateOriginal {
        name_of_elem: String,
        name: String,
        first: Pos,
        second: Pos,
    },
    #[error("{name_of_elem} is extended, but there is no original declaration of {name_of_elem}")]
    NoOriginal {
        name_of_elem: String,
        first_extension: Pos,
    },
}

#[derive(Debug)]
pub struct ExtensionError {
    // boxed to keep `Result`s small
    pub message: Box<ExtensionErrorMessage>,
}

impl From<ExtensionError> for PositionedError {
    fn from(value: ExtensionError) -> Self {
        let position = match &*value.message {
            ExtensionErrorMessage::DuplicateOriginal { first, .. } => *first,
            ExtensionErrorMessage::NoOriginal {
                first_extension, ..
            } => *first_extension,
        };
        let additional_info = match &*value.message {
            ExtensionErrorMessage::DuplicateOriginal { name, second, .. } => {
                vec![(*second, format!("Another declaration of '{name}'"))]
            }
            ExtensionErrorMessage::NoOriginal { .. } => vec![],
        };

        let code = match &*value.message {
            ExtensionErrorMessage::DuplicateOriginal { .. } => ErrorCode::DuplicatedDeclaration,
            ExtensionErrorMessage::NoOriginal { .. } => ErrorCode::ExtensionWithoutDeclaration,
        };

        PositionedError::new((*value.message).into(), Some(position), additional_info)
            .with_code(code)
    }
}

impl<'a, OriginalType: HasPos, ExtensionType: HasPos>
    ExtensionList<'a, OriginalType, ExtensionType>
{
    pub fn new(name_of_elem: &'a str) -> Self {
        ExtensionList {
            name_of_elem,
            items: vec![],
            indices: FxHashMap::default(),
        }
    }

    /// `name` is the name of the element, or None if it has no name.
    pub fn set_original(
        &mut self,
        name: Option<&'a str>,
        original: OriginalType,
    ) -> Result<(), ExtensionError> {
        let name_of_elem = self.name_of_elem;
        let item = self.item_mut(name);
        if let Some(ref first) = item.original {
            return Err(ExtensionError {
                message: Box::new(ExtensionErrorMessage::DuplicateOriginal {
                    name_of_elem: name_of_elem.to_owned(),
                    name: name.unwrap_or_default().to_owned(),
                    first: *first.position(),
                    second: *original.position(),
                }),
            });
        }
        item.original = Some(original);
        Ok(())
    }
    /// `name` is the name of the extended element, or None if it has no name.
    pub fn add_extension(&mut self, name: Option<&'a str>, extension: ExtensionType) {
        self.item_mut(name).extensions.push(extension);
    }

    fn item_mut(
        &mut self,
        name: Option<&'a str>,
    ) -> &mut ExtensionItem<OriginalType, ExtensionType> {
        let idx = *self.indices.entry(name).or_insert_with(|| {
            self.items.push(ExtensionItem::default());
            self.items.len() - 1
        });
        &mut self.items[idx]
    }

    pub fn into_original_and_extensions(
        self,
    ) -> Result<Vec<(OriginalType, Vec<ExtensionType>)>, ExtensionError> {
        let result: Result<Vec<_>, _> = self
            .items
            .into_iter()
            .filter_map(|item| match item.original {
                None => match item.extensions.into_iter().next() {
                    None => None,
                    Some(first) => Some(Err(ExtensionError {
                        message: Box::new(ExtensionErrorMessage::NoOriginal {
                            name_of_elem: self.name_of_elem.to_owned(),
                            first_extension: *first.position(),
                        }),
                    })),
                },
                Some(orig) => Some(Ok((orig, item.extensions))),
            })
            .collect();
        let mut result = result?;
        // Sort by AST position for stable results.
        // Built-in definitions have the same position, so they are kept in order of appearance.
        result.sort_by_key(|(orig, _)| *orig.position());
        Ok(result)
    }
}
