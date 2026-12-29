use std::{borrow::Cow, collections::HashMap, io, path::Path};

use graphql_type_system::Schema;
use nitrogql_ast::{TypeSystemDocument, base::Pos};
use nitrogql_config_file::run_node;
use serde::Deserialize;
use serde_yaml::Value;

pub enum SchemaFileKind {
    GraphQL,
    IntrospectionJson,
    SchemaJavaScript,
}

pub fn schema_kind_by_path(path: &Path) -> SchemaFileKind {
    let ext = path.extension().and_then(|ext| ext.to_str());
    match ext {
        Some("graphql") => SchemaFileKind::GraphQL,
        Some("json") => SchemaFileKind::IntrospectionJson,
        Some("js" | "mjs" | "cjs" | "ts" | "mts" | "cts") => SchemaFileKind::SchemaJavaScript,
        _ => SchemaFileKind::GraphQL,
    }
}

pub fn load_schema_js(path: &Path) -> io::Result<LoadSchemaJsResult> {
    let res_json = run_node(&format!(
        r#"
import {{ loadSchemaJs }} from "@nitrogql/core";

const result = await loadSchemaJs("{}");
export default result;
"#,
        path.to_string_lossy().escape_default()
    ))?;
    let parsed: LoadSchemaJsResult = serde_yaml::from_str(&res_json).expect("failed to parse JSON");
    Ok(parsed)
}

#[derive(Deserialize)]
pub struct LoadSchemaJsResult {
    pub schema: String,
    #[serde(rename = "typeExtensions")]
    pub type_extensions: HashMap<String, HashMap<String, Value>>,
}

#[allow(clippy::large_enum_variant)]
pub enum LoadedSchema<'src, Gql> {
    GraphQL(Gql),
    Introspection(Schema<Cow<'src, str>, Pos>),
}

/// Document whose extensions are resolved, along with the type system converted from it.
pub struct ResolvedDocument<'src> {
    pub document: TypeSystemDocument<'src>,
    pub type_system: Schema<Cow<'src, str>, Pos>,
}

/// Schema that is resolved and checked.
pub type ResolvedSchema<'src> = LoadedSchema<'src, ResolvedDocument<'src>>;

impl<'src> ResolvedSchema<'src> {
    pub fn type_system(&self) -> &Schema<Cow<'src, str>, Pos> {
        match self {
            LoadedSchema::GraphQL(resolved) => &resolved.type_system,
            LoadedSchema::Introspection(schema) => schema,
        }
    }
}
