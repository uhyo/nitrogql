use std::{
    borrow::Cow,
    cell::OnceCell,
    collections::{BTreeMap, HashMap},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
};

use graphql_type_system::Schema;
use log::{debug, info};
use nitrogql_ast::{TypeSystemDocument, base::Pos};
use nitrogql_config_file::{Config, ConfigFileError, NodeSession, load_config};
use nitrogql_error::PositionedError;
use nitrogql_plugin::Plugin;
use nitrogql_semantics::ast_to_type_system;
use nitrogql_utils::normalize_path;
use self_cell::self_cell;
use sourcemap_writer::RecordedSpan;
use thiserror::Error;
use typed_arena::Arena;

use crate::{
    CommandError, SchemaSource,
    check::resolve_schema,
    error::CliError,
    file_store::{FileKind, FileStore},
    load_plugins, parse_schema_files, read_schema_files,
    schema_loader::{LoadedSchema, SchemaFileKind, schema_kind_by_path},
};

use super::protocol::SpanMapping;

/// Options given to the content mapper via the `options` field of tsconfig's `contentMappers` entry.
#[derive(Debug, Default)]
pub struct MapperOptions {
    /// Path to nitrogql config file, relative to tsconfig.json.
    pub config_file: Option<PathBuf>,
}

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("nitrogql content mapper requires a tsconfig.json file")]
    NoTsConfig,
    #[error(
        "nitrogql config file was not found in {0}. Specify the 'configFile' option of the content mapper to use a config file in another location."
    )]
    ConfigNotFound(PathBuf),
}

/// A project opened by TypeScript.
pub struct Project {
    /// tsconfig.json given by TypeScript.
    pub ts_config_file: PathBuf,
    /// Directory that contains the nitrogql config file.
    pub root_dir: PathBuf,
    pub config: Config,
    /// Fingerprint of everything that affects transform results except for the transformed file itself.
    pub config_identity: String,
    /// Files whose changes should cause the project to be reloaded.
    pub watched_files: Vec<PathBuf>,
    /// Loaded schema and everything derived from it.
    /// A reopened project reuses it as a whole.
    files: LoadedFiles,
}

/// Schema types printed for the file that provides them.
pub struct SchemaModule {
    pub text: String,
    pub spans: Vec<RecordedSpan>,
    /// Mappings to the loaded schema file, indexed by position encoding and computed on first request.
    /// The encoding is fixed for the server's lifetime, so only one of them is computed in practice.
    pub mappings: [OnceCell<Vec<SpanMapping>>; 2],
}

self_cell!(
    /// Sources of loaded files, along with data that borrows from them.
    struct LoadedFiles {
        owner: Arena<String>,
        #[covariant]
        dependent: ProjectFiles,
    }
);

struct ProjectFiles<'src> {
    file_store: FileStore<'src>,
    /// Absolute paths of loaded schema files, mapped to their indices in the file store.
    schema_files: HashMap<PathBuf, usize>,
    state: ProjectState<'src>,
}

impl<'src> ProjectFiles<'src> {
    fn new(file_store: FileStore<'src>, state: ProjectState<'src>) -> Self {
        let mut schema_files = HashMap::new();
        for (idx, (path, _, _)) in file_store.iter_kind(FileKind::Schema) {
            // The first one is used if a file is loaded twice.
            schema_files.entry(normalize_path(path)).or_insert(idx);
        }
        ProjectFiles {
            file_store,
            schema_files,
            state,
        }
    }
}

impl LoadedFiles {
    /// Parses given schema sources.
    fn load(
        schema_sources: Vec<Result<SchemaSource, PositionedError>>,
        plugins: &[Plugin],
    ) -> Self {
        LoadedFiles::new(Arena::new(), |sources| {
            let mut file_store = FileStore::new(sources);
            let state = match parse_schema(schema_sources, &mut file_store, plugins) {
                Ok(schema) => ProjectState::Loaded(Box::new(schema)),
                Err(errors) => ProjectState::Error(errors),
            };
            ProjectFiles::new(file_store, state)
        })
    }

    /// Creates a project that could not be loaded.
    fn from_errors(errors: Vec<PositionedError>) -> Self {
        LoadedFiles::new(Arena::new(), |sources| {
            ProjectFiles::new(FileStore::new(sources), ProjectState::Error(errors))
        })
    }
}

enum ProjectState<'src> {
    Loaded(Box<LoadedProjectSchema<'src>>),
    /// Project could not be loaded. Errors are reported on transform.
    Error(Vec<PositionedError>),
}

pub struct LoadedProjectSchema<'src> {
    pub schema: LoadedSchema<'src, TypeSystemDocument<'src>>,
    pub type_system: Schema<Cow<'src, str>, Pos>,
    /// The first GraphQL schema file, along with its index in the file store.
    /// It provides schema types unless the config specifies other means.
    pub schema_module_file: Option<(PathBuf, usize)>,
    /// Schema types printed for the schema module, computed on first request.
    /// They also depend on the config, but a schema is only reused with the same config.
    pub schema_module: OnceCell<Result<SchemaModule, PositionedError>>,
}

impl Project {
    /// Opens a project for given tsconfig.json.
    ///
    /// `previous` is a closed project for the same tsconfig.json.
    /// Its schema is reused if the config and schema files are the same.
    pub async fn open(
        ts_config_file: &Path,
        options: &MapperOptions,
        previous: Option<Project>,
    ) -> Project {
        let ts_config_dir = ts_config_file
            .parent()
            .map(normalize_path)
            .unwrap_or_default();
        // A JavaScript config file and JavaScript schema files are loaded by one worker,
        // and loaded again by a new one when the project is reopened.
        let session = NodeSession::begin();
        // The project is rooted at the directory of the config file if it is found.
        let (config_path, config) = find_config(ts_config_file, &ts_config_dir, options).await;
        let root_dir = match config_path {
            Some(ref config_path) => normalize_path(config_path.parent().unwrap_or(Path::new(""))),
            None => ts_config_dir,
        };
        let (config, config_error, sources) = match config {
            Ok(config) => {
                let sources = load_sources(&root_dir, &config).await;
                (config, None, sources)
            }
            Err(error) => {
                let message = error.inner().to_string();
                (Config::default(), Some(message), Err(vec![error]))
            }
        };
        drop(session);

        let files = match sources {
            Ok((plugins, schema_sources)) => {
                match previous.filter(|previous| previous.has_same_schema(&config, &schema_sources))
                {
                    Some(previous) => {
                        debug!("Reusing the schema of the previous project");
                        previous.files
                    }
                    None => LoadedFiles::load(schema_sources, &plugins),
                }
            }
            Err(errors) => LoadedFiles::from_errors(errors),
        };

        let (watched_files, config_identity) = watched_files_and_identity(
            &config,
            config_path.as_deref(),
            config_error.as_deref(),
            &files.borrow_dependent().file_store,
        );

        Project {
            ts_config_file: ts_config_file.to_owned(),
            root_dir,
            config,
            config_identity,
            watched_files,
            files,
        }
    }

    /// Returns whether this project loaded the same schema as given config and sources would load.
    fn has_same_schema(
        &self,
        config: &Config,
        schema_sources: &[Result<SchemaSource, PositionedError>],
    ) -> bool {
        if self.config != *config {
            return false;
        }
        let mut sources = vec![];
        for source in schema_sources {
            let Ok(source) = source else {
                return false;
            };
            // JavaScript schemas also provide type extensions to plugins, which are not compared.
            if matches!(
                schema_kind_by_path(&source.path),
                SchemaFileKind::SchemaJavaScript
            ) {
                return false;
            }
            sources.push((source.path.as_path(), source.content.as_str()));
        }
        let loaded = self
            .file_store()
            .iter_kind(FileKind::Schema)
            .map(|(_, (path, content, _))| (path, content))
            .collect::<Vec<_>>();
        // A project that failed to load has no files, and is never reused.
        !loaded.is_empty() && loaded == sources
    }

    /// Returns the store of loaded schema files.
    pub fn file_store(&self) -> &FileStore<'_> {
        &self.files.borrow_dependent().file_store
    }

    /// Returns absolute paths of loaded schema files, mapped to their indices in the file store.
    pub fn schema_files(&self) -> &HashMap<PathBuf, usize> {
        &self.files.borrow_dependent().schema_files
    }

    /// Returns the loaded schema, or errors if the project could not be loaded.
    pub fn schema(&self) -> Result<&LoadedProjectSchema<'_>, &[PositionedError]> {
        match &self.files.borrow_dependent().state {
            ProjectState::Loaded(schema) => Ok(schema),
            ProjectState::Error(errors) => Err(errors),
        }
    }

    /// Looks up the given file among loaded schema files.
    /// Returns the index of the file in the file store.
    pub fn schema_file_index(&self, path: &Path) -> Option<usize> {
        self.schema_files().get(path).copied()
    }
}

/// Finds and loads the nitrogql config file for given tsconfig.json.
/// Returns the normalized path of the config file and its contents.
/// The path is also returned if the config file was read but is invalid,
/// so that the project is reloaded when it is corrected.
async fn find_config(
    ts_config_file: &Path,
    ts_config_dir: &Path,
    options: &MapperOptions,
) -> (Option<PathBuf>, Result<Config, PositionedError>) {
    if ts_config_file.as_os_str().is_empty() {
        return (None, Err(ProjectError::NoTsConfig.into()));
    }
    match load_config(ts_config_dir, options.config_file.as_deref()).await {
        Ok(Some((config_path, config))) => {
            info!("Loaded config file from {}", config_path.display());
            (Some(normalize_path(&config_path)), Ok(config))
        }
        Ok(None) => (
            None,
            Err(ProjectError::ConfigNotFound(ts_config_dir.to_owned()).into()),
        ),
        Err(error) => {
            let config_path = match error {
                ConfigFileError::Validation { ref path, .. } => Some(normalize_path(path)),
                _ => None,
            };
            (config_path, Err(error.into()))
        }
    }
}

/// Loads plugins and reads schema files specified in the config.
async fn load_sources(
    root_dir: &Path,
    config: &Config,
) -> Result<(Vec<Plugin>, Vec<Result<SchemaSource, PositionedError>>), Vec<PositionedError>> {
    if config.schema.is_empty() {
        return Err(vec![CliError::NoSchemaSpecified.into()]);
    }
    let mut plugins = load_plugins(&config.plugins).map_err(|err| vec![err.into()])?;
    let schema_sources = read_schema_files(root_dir, &config.schema, &mut plugins)
        .await
        .map_err(CommandError::into_errors)?;
    Ok((plugins, schema_sources))
}

/// Computes files to watch and identity of a project.
///
/// Watched files are the config file and schema files. Operation files are not watched:
/// the output of an operation file only depends on its own contents and the project,
/// and TypeScript tracks the files it imports fragments from.
///
/// The identity is computed from what affects the output of other files: the config,
/// paths of the config file and schema files, contents of schema files, and schema additions of plugins.
/// The config file is represented by the parsed config rather than its text, so it is not read again,
/// and changes that do not affect the config (e.g. comments) keep the identity.
/// If the config could not be loaded, the error is included instead, as it is reported for every file.
/// Additions are included because they can depend on type extensions of JavaScript schemas,
/// which are not part of the printed schema.
fn watched_files_and_identity(
    config: &Config,
    config_path: Option<&Path>,
    config_error: Option<&str>,
    files: &FileStore,
) -> (Vec<PathBuf>, String) {
    // Contents are borrowed from the file store. The config file has none, as its config is hashed instead.
    let mut watched: BTreeMap<PathBuf, Option<&str>> = BTreeMap::new();
    if let Some(config_path) = config_path {
        watched.insert(config_path.to_owned(), None);
    }
    for (_, (path, content, _)) in files.iter_kind(FileKind::Schema) {
        watched.insert(normalize_path(path), Some(content));
    }

    let mut hasher = Fnv1a::new();
    config.hash(&mut hasher);
    if let Some(config_error) = config_error {
        hasher.write(config_error.as_bytes());
        hasher.write(&[0]);
    }
    for (path, content) in watched.iter() {
        hasher.write(path.to_string_lossy().as_bytes());
        hasher.write(&[0]);
        if let Some(content) = content {
            hasher.write(content.as_bytes());
        }
        hasher.write(&[0]);
    }
    for (_, (_, content, _)) in files.iter_kind(FileKind::Plugin) {
        hasher.write(content.as_bytes());
        hasher.write(&[0]);
    }
    (
        watched.into_keys().collect(),
        format!("{:016x}", hasher.finish()),
    )
}

/// Parses schema files and resolves the schema.
fn parse_schema<'src>(
    schema_sources: Vec<Result<SchemaSource, PositionedError>>,
    file_store: &mut FileStore<'src>,
    plugins: &[Plugin],
) -> Result<LoadedProjectSchema<'src>, Vec<PositionedError>> {
    let schema = parse_schema_files(schema_sources, file_store, plugins)
        .map_err(CommandError::into_errors)?;
    let schema = resolve_schema(schema, plugins)?;
    let (type_system, schema_module_file) = match schema {
        LoadedSchema::GraphQL(ref doc) => {
            let schema_module_file = file_store
                .iter_kind(FileKind::Schema)
                .find(|(_, (path, _, _))| {
                    matches!(schema_kind_by_path(path), SchemaFileKind::GraphQL)
                })
                .map(|(idx, (path, _, _))| (normalize_path(path), idx));
            (ast_to_type_system(doc), schema_module_file)
        }
        LoadedSchema::Introspection(ref schema) => (schema.clone(), None),
    };
    Ok(LoadedProjectSchema {
        schema,
        type_system,
        schema_module_file,
        schema_module: OnceCell::new(),
    })
}

/// FNV-1a hash, used for computing project identity.
/// Unlike `DefaultHasher`, results are stable across builds.
struct Fnv1a(u64);

impl Fnv1a {
    fn new() -> Self {
        Fnv1a(0xcbf29ce484222325)
    }
}

impl Hasher for Fnv1a {
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x100000001b3);
        }
    }
    /// Lengths of collections are hashed as `usize`, whose size and byte order depend on the target.
    /// They are widened so that native and wasm builds compute the same identity.
    fn write_usize(&mut self, i: usize) {
        self.write(&(i as u64).to_le_bytes());
    }
    fn finish(&self) -> u64 {
        self.0
    }
}
