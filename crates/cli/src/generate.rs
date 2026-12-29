use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use graphql_type_system::Schema;
use log::{debug, info};
use nitrogql_ast::{TypeSystemDocument, base::Pos};
use nitrogql_semantics::{ast_to_type_system, type_system_to_ast};

use crate::builtins::remove_builtins;
use crate::context::{CliConfig, ResolvedOperation};
use crate::error::CliError;
use crate::file_store::FileStore;
use crate::output::{CliOutput, OutputFileKind};
use crate::parallel::parallel_map_slow;
use crate::schema_loader::LoadedSchema;
use crate::stdio::print_error_line;
use nitrogql_config_file::GenerateMode;
use nitrogql_error::Result;
use nitrogql_printer::{
    GraphQLPrinter, OperationTypePrinterOptions, ResolverTypePrinter, ResolverTypePrinterOptions,
    SchemaTypePrinter, SchemaTypePrinterOptions, print_types_for_operation_document,
};
use nitrogql_utils::{normalize_path, path_to_slash, relative_path};
use sourcemap_writer::{JsStringWriter, SourceWriter, print_source_map_json};

use super::{check::run_check, context::CliContext};

pub fn run_generate(mut context: CliContext) -> Result<CliContext> {
    if let CliContext::SchemaUnresolved { .. } = context {
        // Seems like check is not run
        context = run_check(context)?;
    }
    match context {
        CliContext::SchemaUnresolved { .. } => panic!("Something went wrong"),
        CliContext::SchemaResolved {
            schema,
            operations,
            config,
            file_store,
            output,
        } => {
            output.command_run("generate".to_owned());
            // Nothing is written if any of the files cannot be generated.
            let files = generate_files(&config, &schema, &operations, file_store)?;
            write_files(files, output)?;
            print_error_line("'generate' finished");
            Ok(CliContext::SchemaResolved {
                config,
                schema,
                operations,
                file_store,
                output,
            })
        }
    }
}

/// Generated file that is not written yet.
struct GeneratedFile {
    kind: OutputFileKind,
    path: PathBuf,
    content: String,
}

/// Unit of work, which can run at the same time as others.
enum Job<'a, 'src> {
    Schema(PathBuf),
    ServerGraphql(PathBuf),
    Resolvers(PathBuf),
    Operation(&'a ResolvedOperation<'src>),
}

/// Generates contents of all files, in the order they should be written.
fn generate_files<'src>(
    config: &CliConfig,
    schema: &LoadedSchema<'src, TypeSystemDocument<'src>>,
    operations: &[ResolvedOperation<'src>],
    file_store: &FileStore,
) -> Result<Vec<GeneratedFile>> {
    let generate = &config.config.generate;
    if generate.schema_output.is_none() && generate.schema_module_specifier.is_none() {
        return Err(CliError::OptionRequired {
            option: String::from("schemaOutput"),
            command: String::from("generate"),
        }
        .into());
    }
    let output_path = |path: &Option<PathBuf>| path.as_ref().map(|p| config.root_dir.join(p));
    let schema_output = output_path(&generate.schema_output);
    // If output contains runtime, prevent .d.ts from being generated
    if generate.emit_schema_runtime
        && schema_output
            .as_ref()
            .and_then(|schema_output| schema_output.file_name())
            .is_some_and(|name| name.to_string_lossy().ends_with(".d.ts"))
    {
        return Err(CliError::CannotEmitRuntimeToDts.into());
    }

    let generator = Generator {
        config,
        schema,
        type_system: schema.map_into(|doc| Cow::Owned(ast_to_type_system(doc)), Cow::Borrowed),
        schema_output: schema_output.as_deref(),
        source_files: SourceFiles::new(file_store),
    };
    // Jobs for the schema take longer than others, so it is important to start them first.
    let jobs: Vec<_> = [
        schema_output.clone().map(Job::Schema),
        output_path(&generate.server_graphql_output).map(Job::ServerGraphql),
        output_path(&generate.resolvers_output).map(Job::Resolvers),
    ]
    .into_iter()
    .flatten()
    .chain(operations.iter().map(Job::Operation))
    .collect();
    let results = parallel_map_slow(&jobs, |job| match job {
        Job::Schema(path) => generator.schema(path),
        Job::ServerGraphql(path) => Ok(generator.server_graphql(path)),
        Job::Resolvers(path) => generator.resolvers(path),
        Job::Operation(operation) => generator.operation(operation),
    });

    let mut files = vec![];
    for result in results {
        files.extend(result?);
    }
    Ok(files)
}

struct Generator<'a, 'src> {
    config: &'a CliConfig,
    schema: &'a LoadedSchema<'src, TypeSystemDocument<'src>>,
    /// Same as `schema`, in the form needed for operations.
    type_system: Cow<'a, Schema<Cow<'src, str>, Pos>>,
    schema_output: Option<&'a Path>,
    source_files: SourceFiles<'a>,
}

impl Generator<'_, '_> {
    fn schema(&self, output_path: &Path) -> Result<Vec<GeneratedFile>> {
        debug!("Processing schema");
        let sources = self.source_files.schema();
        let mut writer = sources.writer();
        let options = SchemaTypePrinterOptions::from_config(&self.config.config);
        SchemaTypePrinter::new(options, &mut writer).print_document(&self.schema_document())?;
        with_source_map(
            OutputFileKind::SchemaTypeDefinition,
            output_path,
            writer,
            &sources,
        )
    }

    fn server_graphql(&self, output_path: &Path) -> Vec<GeneratedFile> {
        info!("Emitting processed GraphQL sources");
        // apply plugins
        let schema = self.config.plugins.iter().fold(
            remove_builtins(&self.schema_document()),
            |schema, plugin| {
                plugin
                    .transform_document_for_runtime_server(&schema)
                    .unwrap_or(schema)
            },
        );

        let mut content = String::new();
        content.push_str("// generated by nitrogql\n");
        content.push_str("export const schema = ");
        let mut writer = JsStringWriter::new(&mut content);
        schema.print_graphql(&mut writer);
        drop(writer);
        content.push_str(";\n");
        vec![GeneratedFile {
            kind: OutputFileKind::GraphqlSource,
            path: output_path.to_owned(),
            content,
        }]
    }

    fn resolvers(&self, output_path: &Path) -> Result<Vec<GeneratedFile>> {
        info!("Processing resolvers");
        let sources = self.source_files.schema();
        let mut writer = sources.writer();
        let mut options = ResolverTypePrinterOptions::from_config(&self.config.config);
        options.schema_source = self.schema_module_specifier(output_path);
        ResolverTypePrinter::new(options, &mut writer)
            .print_document(&self.schema_document(), &self.config.plugins)?;
        with_source_map(
            OutputFileKind::ResolversTypeDefinition,
            output_path,
            writer,
            &sources,
        )
    }

    fn operation(
        &self,
        (path, doc, _, file_index): &ResolvedOperation,
    ) -> Result<Vec<GeneratedFile>> {
        debug!("Processing {}", path.to_string_lossy());
        let output_path = path.with_extension(match self.config.config.generate.mode {
            GenerateMode::WithLoaderTS5_0 => "d.graphql.ts",
            GenerateMode::WithLoaderTS4_0 => "graphql.d.ts",
            GenerateMode::StandaloneTS4_0 => "graphql.ts",
        });
        let sources = self.source_files.operation(*file_index);
        let mut writer = sources.writer();
        let mut options = OperationTypePrinterOptions::from_config(&self.config.config);
        options.schema_source = self.schema_module_specifier(&output_path);
        print_types_for_operation_document(options, &self.type_system, doc, &mut writer)?;
        with_source_map(
            OutputFileKind::OperationTypeDefinition,
            &output_path,
            writer,
            &sources,
        )
    }

    fn schema_document(&self) -> Cow<'_, TypeSystemDocument<'_>> {
        self.schema.map_into(Cow::Borrowed, |schema| {
            Cow::Owned(type_system_to_ast(schema))
        })
    }

    /// Returns the module specifier to import schema types from given file.
    fn schema_module_specifier(&self, from: &Path) -> String {
        self.config
            .config
            .generate
            .schema_module_specifier
            .clone()
            .unwrap_or_else(|| {
                path_to_slash(&path_to_ts(relative_path(
                    from,
                    self.schema_output
                        .expect("This should be prevented by config validation"),
                )))
            })
    }
}

/// Paths of all files in a file store, by their indices.
struct SourceFiles<'a> {
    paths: Vec<&'a Path>,
    /// Number of files before operations.
    schema_len: usize,
}

impl<'a> SourceFiles<'a> {
    fn new(file_store: &'a FileStore) -> Self {
        Self {
            paths: file_store.iter().map(|(_, (path, _, _))| path).collect(),
            schema_len: file_store.schema_len(),
        }
    }

    /// Returns sources of files generated only from the schema.
    fn schema(&self) -> SourceMapSources<'a> {
        let mut indices = vec![usize::MAX; self.paths.len()];
        for (source_index, index) in indices[..self.schema_len].iter_mut().enumerate() {
            *index = source_index;
        }
        SourceMapSources {
            paths: self.paths[..self.schema_len].to_vec(),
            indices,
        }
    }

    /// Returns sources of files generated from the schema and given operation.
    fn operation(&self, file_index: usize) -> SourceMapSources<'a> {
        let mut sources = self.schema();
        sources.indices[file_index] = sources.paths.len();
        sources.paths.push(self.paths[file_index]);
        sources
    }
}

/// Files listed in a source map.
struct SourceMapSources<'a> {
    paths: Vec<&'a Path>,
    /// Mapping from file index in the file store to index in `paths`.
    /// `usize::MAX` for files that are not listed.
    indices: Vec<usize>,
}

impl SourceMapSources<'_> {
    fn writer(&self) -> SourceWriter {
        let mut writer = SourceWriter::new();
        writer.set_file_index_mapper(self.indices.clone());
        writer
    }
}

/// Makes a file from written code, along with its source map.
fn with_source_map(
    kind: OutputFileKind,
    path: &Path,
    writer: SourceWriter,
    sources: &SourceMapSources,
) -> Result<Vec<GeneratedFile>> {
    let Some(file_name) = path.file_name() else {
        return Err(CliError::FailedToCalculateSourceMapFileName {
            path: path.to_owned(),
        }
        .into());
    };
    let mut source_map_name = file_name.to_owned();
    source_map_name.push(".map");

    let buffers = writer.into_buffers();
    let mut content = buffers.buffer;
    content.push_str("\n//# sourceMappingURL=");
    content.push_str(&source_map_name.to_string_lossy());
    content.push('\n');

    let mut source_map = String::new();
    print_source_map_json(
        path,
        &sources.paths,
        &buffers.names,
        &buffers.source_map,
        &mut source_map,
    )?;

    Ok(vec![
        GeneratedFile {
            kind,
            path: path.to_owned(),
            content,
        },
        GeneratedFile {
            kind: kind.to_source_map_kind(),
            path: path.with_file_name(source_map_name),
            content: source_map,
        },
    ])
}

/// Writes files, and adds the ones that are written to the output.
/// In parallel mode, if some files cannot be written, others still are unless the error
/// affects the whole file system (such as a full disk). The error returned is that of the
/// first failure in order.
fn write_files(files: Vec<GeneratedFile>, output: &mut CliOutput) -> Result<()> {
    if must_write_sequentially(&files) {
        for file in files {
            write_file(&file.path, &file.content)?;
            output.generated_file(file.kind, file.path);
        }
        return Ok(());
    }

    // `a.gql` and `a.graphql` generate the same file. The last one should remain,
    // so files that may be the same are in one group, which is written in order.
    let mut groups: HashMap<_, Vec<_>> = HashMap::new();
    for (index, file) in files.iter().enumerate() {
        let group = groups.entry(collision_key(&file.path)).or_default();
        group.push((index, file));
    }
    // Sort groups by first file index so even single-threaded execution is deterministic.
    let mut groups: Vec<_> = groups.into_values().collect();
    groups.sort_unstable_by_key(|group| group[0].0);

    let stop = AtomicBool::new(false);
    let mut results: Vec<_> = parallel_map_slow(&groups, |group| {
        let mut group_results = Vec::with_capacity(group.len());
        for &(index, file) in group {
            if stop.load(Ordering::Relaxed) {
                group_results.push((index, None));
                continue;
            }
            let result = write_file(&file.path, &file.content);
            if let Err(ref err) = result
                && is_filesystem_error(err)
            {
                stop.store(true, Ordering::Relaxed);
            }
            group_results.push((index, Some(result)));
        }
        group_results
    })
    .into_iter()
    .flatten()
    .collect();
    results.sort_unstable_by_key(|(index, _)| *index);

    let mut first_error = None;
    for (file, (_, result)) in files.into_iter().zip(results) {
        match result {
            Some(Ok(())) => output.generated_file(file.kind, file.path),
            Some(Err(err)) => {
                first_error.get_or_insert(err);
            }
            None => {}
        }
    }
    first_error.map_or(Ok(()), |err| Err(err.into()))
}

/// Returns whether files must be written one by one in order to avoid races:
/// when one output path is an ancestor of another (e.g. `out` and `out/server.ts`),
/// or when an existing output path is a symbolic link (which may point to a differently named file).
fn must_write_sequentially(files: &[GeneratedFile]) -> bool {
    let normalized: Vec<_> = files
        .iter()
        .map(|file| normalize_path(&file.path))
        .collect();
    let mut ancestors = HashSet::new();
    for path in &normalized {
        for ancestor in path.ancestors().skip(1) {
            if !ancestors.insert(ancestor) {
                break;
            }
        }
    }
    normalized.iter().zip(files).any(|(norm, file)| {
        ancestors.contains(norm.as_path())
            || fs::symlink_metadata(&file.path).is_ok_and(|meta| meta.file_type().is_symlink())
    })
}

fn is_filesystem_error(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded | ErrorKind::ReadOnlyFilesystem
    )
}

/// Returns a key that is the same for paths whose file names may refer to the same file
/// (including across symlinked parent directories and case-insensitive file systems).
/// Existing symbolic links at output paths and ancestor/descendant conflicts are handled
/// separately by [`must_write_sequentially`].
fn collision_key(path: &Path) -> Option<String> {
    // File systems may ignore the case, and may normalize names that are not ASCII.
    path.file_name()?
        .to_str()
        .filter(|name| name.is_ascii())
        .map(str::to_ascii_lowercase)
}

/// Writes a file. Its parent directory is created if it does not exist.
fn write_file(path: &Path, content: &str) -> io::Result<()> {
    debug!("Writing {}", path.to_string_lossy());
    match (fs::write(path, content), path.parent()) {
        // In most cases the directory exists, so check it only if writing failed.
        (Err(err), Some(parent)) if err.kind() == ErrorKind::NotFound => {
            fs::create_dir_all(parent)?;
            fs::write(path, content)
        }
        (result, _) => result,
    }
}

static TS_TO_JS: [(&str, &str); 7] = [
    (".d.ts", ".js"),
    (".d.cts", ".cjs"),
    (".d.mts", ".mjs"),
    (".ts", ".js"),
    (".tsx", ".js"),
    (".cts", ".cjs"),
    (".mts", ".mjs"),
];

/// Converts relative path for use with `import` statements.
/// This is done by converting TS extensions to JS extensions.
pub(crate) fn path_to_ts(mut path: PathBuf) -> PathBuf {
    match path.file_name() {
        None => path,
        Some(file_name) => match file_name.to_os_string().into_string() {
            Err(_) => path,
            Ok(mut file_name) => {
                for (ts_ext, js_ext) in TS_TO_JS.iter() {
                    if file_name.ends_with(ts_ext) {
                        file_name.truncate(file_name.len() - ts_ext.len());
                        file_name.push_str(js_ext);
                        path.set_file_name(file_name);
                        return path;
                    }
                }
                path
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collision_key_groups_case_insensitively_and_separates_non_ascii() {
        assert_eq!(
            collision_key(Path::new("a/Foo.d.graphql.ts")),
            collision_key(Path::new("b/foo.d.graphql.ts"))
        );
        assert_eq!(collision_key(Path::new("a/日本語.d.graphql.ts")), None);
        assert_eq!(collision_key(Path::new("a/café.d.graphql.ts")), None);
    }
}
