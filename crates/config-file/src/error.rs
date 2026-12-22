use std::{io, path::PathBuf};

use thiserror::Error;

#[derive(Error, Debug)]
pub enum ConfigFileError {
    #[error(transparent)]
    IO(#[from] io::Error),
    #[error("Cannot load config file '{path}': {error}")]
    Parse {
        path: PathBuf,
        error: serde_yaml::Error,
    },
}
