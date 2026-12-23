mod config;
#[cfg(feature = "fs")]
mod error;
#[cfg(all(feature = "execute_js", target_os = "wasi"))]
mod execute;
#[cfg(feature = "fs")]
mod load_config;
#[cfg(feature = "execute_js")]
mod node;
mod parse_config;
mod parsing_utils;
mod scalar_type;
#[cfg(test)]
mod tests;
mod type_target;

pub use config::{Config, GenerateConfig, GenerateMode};
#[cfg(feature = "fs")]
pub use error::ConfigFileError;
#[cfg(all(feature = "execute_js", target_os = "wasi"))]
pub use execute::execute_js;
#[cfg(feature = "fs")]
pub use load_config::load_config;
#[cfg(all(feature = "execute_js", not(target_os = "wasi")))]
pub use node::{NodeHost, set_node_host};
#[cfg(feature = "execute_js")]
pub use node::{NodeSession, load_default_from_js_file, run_node};
pub use parse_config::parse_config;
pub use scalar_type::{ScalarTypeConfig, SendReceiveScalarTypeConfig, SeparateScalarTypeConfig};
pub use type_target::TypeTarget;
