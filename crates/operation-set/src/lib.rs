//! Loading operation files and resolving `#import`s between them.
//!
//! This is shared by the CLI, the content mapper and the webpack loader,
//! which differ only in how files are found and read.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use nitrogql_ast::{OperationDocument, base::Pos};
use nitrogql_error::{ErrorCode, PositionedError};
use nitrogql_parser::parse_operation_document;
use nitrogql_semantics::{
    OperationExtension, OperationResolver, directly_imported_fragments,
    resolve_operation_extensions, resolve_operation_imports,
};
use nitrogql_utils::{normalize_path, resolve_relative_path};

#[cfg(test)]
mod tests;

/// A set of operation files that can import each other.
///
/// Each file is parsed and its extensions are resolved once, when it is added.
/// Errors found while loading files are collected in the set.
/// Paths are compared after normalization.
#[derive(Debug, Default)]
pub struct OperationSet<'src> {
    /// Added files, in order of addition.
    files: Vec<Entry<'src>>,
    /// Index of each file in `files`, by normalized path.
    by_path: HashMap<PathBuf, usize>,
    syntax_errors: Vec<PositionedError>,
    errors: Vec<PositionedError>,
}

#[derive(Debug)]
struct Entry<'src> {
    path: PathBuf,
    file_index: usize,
    /// None if the file could not be loaded.
    content: Option<(OperationDocument<'src>, OperationExtension<'src>)>,
}

/// An operation file that is parsed, but not in a set yet.
pub struct ParsedOperationFile<'src> {
    path: PathBuf,
    file_index: usize,
    content: Result<(OperationDocument<'src>, OperationExtension<'src>), ParseFileError>,
}

enum ParseFileError {
    Syntax(PositionedError),
    Extension(PositionedError),
}

impl<'src> ParsedOperationFile<'src> {
    /// Parses a file and resolves its extensions.
    /// `file_index` is recorded in positions of the parsed document.
    pub fn parse(path: &Path, source: &'src str, file_index: usize) -> Self {
        let content = parse_operation_document(source, file_index)
            .map_err(|err| ParseFileError::Syntax(err.into()))
            .and_then(|document| {
                resolve_operation_extensions(document)
                    .map_err(|err| ParseFileError::Extension(err.into()))
            });
        Self {
            path: path.to_owned(),
            file_index,
            content,
        }
    }
}

/// A successfully loaded file in an operation set.
#[derive(Debug, Clone, Copy)]
pub struct OperationFile<'a, 'src> {
    /// Path of the file as it was added.
    pub path: &'a Path,
    /// Index of the file, used in positions.
    pub file_index: usize,
    pub document: &'a OperationDocument<'src>,
    pub extension: &'a OperationExtension<'src>,
}

impl<'a> OperationFile<'a, '_> {
    /// Returns files imported by this file (normalized paths), along with positions of the imports.
    pub fn imports(self) -> impl Iterator<Item = (PathBuf, Pos)> + 'a {
        self.extension.imports.iter().map(|import| {
            (
                resolve_relative_path(self.path, Path::new(&import.path.value)),
                import.path.position,
            )
        })
    }
}

impl<'src> OperationSet<'src> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses a file and adds it to the set.
    /// `file_index` is recorded in positions of the parsed document.
    /// Adding a file that is already in the set has no effect.
    pub fn add_file(&mut self, path: &Path, source: &'src str, file_index: usize) {
        if !self.contains(path) {
            self.add_parsed_file(ParsedOperationFile::parse(path, source, file_index));
        }
    }

    /// Adds a parsed file to the set.
    /// If it could not be parsed or has invalid extensions, the error is collected
    /// and the file is not available for resolution.
    /// Adding a file that is already in the set has no effect.
    pub fn add_parsed_file(&mut self, file: ParsedOperationFile<'src>) {
        let normalized = normalize_path(&file.path);
        if self.by_path.contains_key(&normalized) {
            return;
        }
        let content = match file.content {
            Ok(content) => Some(content),
            Err(ParseFileError::Syntax(err)) => {
                self.syntax_errors.push(err);
                None
            }
            Err(ParseFileError::Extension(err)) => {
                self.errors.push(err);
                None
            }
        };
        self.push_entry(normalized, file.path, file.file_index, content);
    }

    fn push_entry(
        &mut self,
        normalized: PathBuf,
        path: PathBuf,
        file_index: usize,
        content: Option<(OperationDocument<'src>, OperationExtension<'src>)>,
    ) {
        self.by_path.insert(normalized, self.files.len());
        self.files.push(Entry {
            path,
            file_index,
            content,
        });
    }

    /// Returns imported files that are not in the set, along with the position of the first import of each.
    pub fn missing_imports(&self) -> Vec<(PathBuf, Pos)> {
        let mut result: Vec<(PathBuf, Pos)> = vec![];
        for file in self.files() {
            for (path, position) in file.imports() {
                if !self.by_path.contains_key(&path)
                    && !result.iter().any(|(missing, _)| *missing == path)
                {
                    result.push((path, position));
                }
            }
        }
        result
    }

    /// Adds files imported from files in the set, transitively.
    /// `read` returns the source and the file index of given (normalized) path.
    /// If it fails, the error is collected, positioned at the import.
    pub fn load_imports<E: Into<anyhow::Error>>(
        &mut self,
        mut read: impl FnMut(&Path) -> Result<(&'src str, usize), E>,
    ) {
        loop {
            let missing = self.missing_imports();
            if missing.is_empty() {
                return;
            }
            for (path, position) in missing {
                match read(&path) {
                    Ok((source, file_index)) => self.add_file(&path, source, file_index),
                    Err(err) => {
                        self.errors.push(
                            PositionedError::new(err.into(), Some(position), vec![])
                                .with_code(ErrorCode::ImportFileNotFound),
                        );
                        // remember the file so that it is not read again
                        self.push_entry(path.clone(), path, usize::MAX, None);
                    }
                }
            }
        }
    }

    /// Returns whether given file has been added to the set, whether it was loaded successfully or not.
    pub fn contains(&self, path: &Path) -> bool {
        self.by_path.contains_key(&normalize_path(path))
    }

    /// Gets a successfully loaded file.
    pub fn get(&self, path: &Path) -> Option<OperationFile<'_, 'src>> {
        let idx = *self.by_path.get(&normalize_path(path))?;
        to_file(&self.files[idx])
    }

    /// Iterates over successfully loaded files, in order of addition.
    pub fn files(&self) -> impl Iterator<Item = OperationFile<'_, 'src>> {
        self.files.iter().filter_map(to_file)
    }

    /// Returns the path of the file with given file index, whether it was loaded successfully or not.
    pub fn file_path(&self, file_index: usize) -> Option<&Path> {
        self.files
            .iter()
            .find(|entry| entry.file_index == file_index)
            .map(|entry| entry.path.as_path())
    }

    /// Returns given file with imported fragments appended.
    /// Returns None if the file is not loaded successfully.
    pub fn resolve_imports(
        &self,
        path: &Path,
    ) -> Option<Result<OperationDocument<'src>, PositionedError>> {
        let file = self.get(path)?;
        Some(
            resolve_operation_imports((file.path, file.document, file.extension), self)
                .map_err(PositionedError::from),
        )
    }

    /// Returns whether given file imports, directly or transitively, a file that is in the set
    /// but could not be loaded. Such a file has its own error collected in the set.
    pub fn imports_unloaded_file(&self, path: &Path) -> bool {
        let mut visited = HashSet::from([normalize_path(path)]);
        let mut stack: Vec<_> = self.get(path).into_iter().collect();
        while let Some(file) = stack.pop() {
            for (imported_path, _) in file.imports() {
                if !visited.insert(imported_path.clone()) {
                    continue;
                }
                // files not in the set at all are reported by `resolve_imports`
                let Some(&idx) = self.by_path.get(&imported_path) else {
                    continue;
                };
                match to_file(&self.files[idx]) {
                    None => return true,
                    Some(imported) => stack.push(imported),
                }
            }
        }
        false
    }

    /// Returns names of fragments that given file imports by itself, not through imported files.
    /// Returns None if the file is not loaded successfully.
    pub fn directly_imported_fragments(&self, path: &Path) -> Option<HashSet<&'src str>> {
        let file = self.get(path)?;
        Some(directly_imported_fragments(
            (file.path, file.extension),
            self,
        ))
    }

    /// Syntax errors in added files.
    pub fn syntax_errors(&self) -> &[PositionedError] {
        &self.syntax_errors
    }

    /// Other errors found while loading files: invalid extensions, and imported files that could not be read.
    pub fn errors(&self) -> &[PositionedError] {
        &self.errors
    }

    /// Takes collected syntax errors out of the set.
    pub fn take_syntax_errors(&mut self) -> Vec<PositionedError> {
        std::mem::take(&mut self.syntax_errors)
    }

    /// Takes collected errors other than syntax errors out of the set.
    pub fn take_errors(&mut self) -> Vec<PositionedError> {
        std::mem::take(&mut self.errors)
    }
}

fn to_file<'a, 'src>(entry: &'a Entry<'src>) -> Option<OperationFile<'a, 'src>> {
    let (document, extension) = entry.content.as_ref()?;
    Some(OperationFile {
        path: &entry.path,
        file_index: entry.file_index,
        document,
        extension,
    })
}

impl<'src> OperationResolver<'src> for OperationSet<'src> {
    fn resolve(
        &self,
        path: &Path,
    ) -> Option<(&OperationDocument<'src>, &OperationExtension<'src>)> {
        let file = self.get(path)?;
        Some((file.document, file.extension))
    }
}
