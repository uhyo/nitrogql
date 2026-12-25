use serde::Deserialize;

use crate::{Config, GenerateConfig, parsing_utils::StringOrVecString};

#[derive(Default, Deserialize)]
struct ConfigParser {
    schema: Option<StringOrVecString>,
    documents: Option<StringOrVecString>,
    extensions: Option<Extensions>,
}

#[derive(Deserialize)]
struct Extensions {
    nitrogql: Option<NitrogqlConfigParser>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct NitrogqlConfigParser {
    plugins: Vec<String>,
    generate: Option<GenerateConfig>,
}

/// Parse config file from given string.
/// An empty source or `null` (e.g. a JavaScript file without a default export) is an empty config.
/// Returns an error if the source is not valid YAML or does not have the expected shape.
pub fn parse_config(source: &str) -> Result<Config, serde_yaml::Error> {
    let parsed: Option<ConfigParser> = serde_yaml::from_str(source)?;
    let ConfigParser {
        schema,
        documents,
        extensions,
    } = parsed.unwrap_or_default();
    let nitrogql = extensions.and_then(|e| e.nitrogql);
    let (plugins, generate) = nitrogql
        .map(|n| (n.plugins, n.generate.unwrap_or_default()))
        .unwrap_or_default();
    Ok(Config {
        schema: schema.map(|s| s.into_vec()).unwrap_or_default(),
        operations: documents.map(|s| s.into_vec()).unwrap_or_default(),
        plugins,
        generate,
    })
}
