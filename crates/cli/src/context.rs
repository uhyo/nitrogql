use std::{path::PathBuf, str::FromStr};

use nitrogql_ast::{
    operation::OperationDocument,
    type_system::{TypeSystemDocument, TypeSystemOrExtensionDocument},
};
use nitrogql_config_file::Config;
use nitrogql_operation_set::OperationSet;
use nitrogql_plugin::Plugin;
use nitrogql_semantics::OperationExtension;
use thiserror::Error;

use crate::{file_store::FileStore, output::CliOutput, schema_loader::LoadedSchema};

pub enum CliContext<'src> {
    SchemaUnresolved {
        config: CliConfig,
        schema: LoadedSchema<'src, TypeSystemOrExtensionDocument<'src>>,
        operations: OperationSet<'src>,
        file_store: &'src FileStore<'src>,
        output: &'src mut CliOutput,
    },
    SchemaResolved {
        config: CliConfig,
        schema: LoadedSchema<'src, TypeSystemDocument<'src>>,
        operations: Vec<ResolvedOperation<'src>>,
        file_store: &'src FileStore<'src>,
        output: &'src mut CliOutput,
    },
}

/// Path, document with imported fragments, extension and index of an operation file.
pub type ResolvedOperation<'src> = (
    PathBuf,
    OperationDocument<'src>,
    OperationExtension<'src>,
    usize,
);

#[derive(Debug)]
pub struct CliConfig {
    /// Root directory for other paths.
    pub root_dir: PathBuf,
    pub config: Config,
    /// Loaded plugins.
    pub plugins: Vec<Plugin>,
}

#[derive(Copy, Clone, Debug)]
pub enum OutputFormat {
    Human,
    Json,
    Rdjson,
}

#[derive(Debug, Error)]
#[error("invalid output format {0}")]
pub struct FromStrError(String);

impl FromStr for OutputFormat {
    type Err = FromStrError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "human" => Ok(OutputFormat::Human),
            "json" => Ok(OutputFormat::Json),
            "rdjson" => Ok(OutputFormat::Rdjson),
            s => Err(FromStrError(s.to_owned())),
        }
    }
}
