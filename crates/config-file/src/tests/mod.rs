use std::path::PathBuf;

use crate::{GenerateMode, ScalarTypeConfig, parse_config};

mod export;
mod name;
mod r#type;

#[test]
fn parse_empty_config() {
    for config in ["", "# comment", "null"] {
        let config = parse_config(config).unwrap();
        assert!(config.schema.is_empty());
        assert!(config.operations.is_empty());
    }
}

#[test]
fn parse_schema_and_documents() {
    let config = r#"
schema: schema.graphql
documents: src/**/*.graphql
"#;
    let config = parse_config(config).unwrap();
    assert_eq!(config.schema, vec!["schema.graphql"]);
    assert_eq!(config.operations, vec!["src/**/*.graphql"]);
}

#[test]
fn parse_schema_and_documents_as_array() {
    let config = r#"
schema:
    - schema.graphql
documents:
    - src/**/*.graphql
    - src/**/*.graphqls
"#;
    let config = parse_config(config).unwrap();
    assert_eq!(config.schema, vec!["schema.graphql"]);
    assert_eq!(
        config.operations,
        vec!["src/**/*.graphql", "src/**/*.graphqls"]
    );
}

#[test]
fn parse_generate_config() {
    let config = r#"
schema: schema.graphql
documents: src/**/*.graphql
extensions:
    nitrogql:
        generate:
            mode: with-loader-ts-5.0
            schemaOutput: src/generated/schema.d.ts
            schemaModuleSpecifier: "@generated/schema"
"#;

    let config = parse_config(config).unwrap();
    assert_eq!(config.generate.mode, GenerateMode::WithLoaderTS5_0);
    assert_eq!(
        config.generate.schema_output,
        Some(PathBuf::from("src/generated/schema.d.ts"))
    );
    assert_eq!(
        config.generate.schema_module_specifier,
        Some("@generated/schema".to_owned())
    );
}

#[test]
fn parse_scalar_types() {
    let config = r#"
schema: schema.graphql
documents: src/**/*.graphql
extensions:
    nitrogql:
        generate:
            type:
                scalarTypes:
                    Date: Date
                    BigInt: bigint
                    Int: number
                    Float: number
                    ID: string
                    String: string
"#;

    let config = parse_config(config).unwrap();
    assert_eq!(
        config.generate.r#type.scalar_types,
        vec![
            (
                "Date".to_owned(),
                ScalarTypeConfig::Single("Date".to_owned())
            ),
            (
                "BigInt".to_owned(),
                ScalarTypeConfig::Single("bigint".to_owned())
            ),
            (
                "Int".to_owned(),
                ScalarTypeConfig::Single("number".to_owned())
            ),
            (
                "Float".to_owned(),
                ScalarTypeConfig::Single("number".to_owned())
            ),
            (
                "ID".to_owned(),
                ScalarTypeConfig::Single("string".to_owned())
            ),
            (
                "String".to_owned(),
                ScalarTypeConfig::Single("string".to_owned())
            ),
        ]
        .into_iter()
        .collect()
    );
}

#[test]
fn json_is_yaml() {
    let config = r#"
{
    "schema": "schema.graphql",
    "documents": "src/**/*.graphql",
    "extensions": {
        "nitrogql": {
            "generate": {
                "mode": "with-loader-ts-5.0",
                "schemaOutput": "src/generated/schema.d.ts",
                "schemaModuleSpecifier": "@generated/schema"
            }
        }
    }
}"#;

    let config = parse_config(config).unwrap();
    assert_eq!(config.schema, vec!["schema.graphql"]);
    assert_eq!(config.operations, vec!["src/**/*.graphql"]);
    assert_eq!(config.generate.mode, GenerateMode::WithLoaderTS5_0);
    assert_eq!(
        config.generate.schema_output,
        Some(PathBuf::from("src/generated/schema.d.ts"))
    );
    assert_eq!(
        config.generate.schema_module_specifier,
        Some("@generated/schema".to_owned())
    );
}

#[test]
fn extra_fields_are_ignored() {
    let config = r#"
schema: schema.graphql
documents: src/**/*.graphql
extensions:
    nitrogql:
        generate:
            mode: standalone-ts-4.0
            schemaOutput: src/generated/schema.d.ts
            schemaModuleSpecifier: "@generated/schema"
            extra: "field"
"#;

    let config = parse_config(config).unwrap();
    assert_eq!(config.generate.mode, GenerateMode::StandaloneTS4_0);
    assert_eq!(
        config.generate.schema_output,
        Some(PathBuf::from("src/generated/schema.d.ts"))
    );
    assert_eq!(
        config.generate.schema_module_specifier,
        Some("@generated/schema".to_owned())
    );
}

#[test]
fn parse_invalid_config() {
    // not valid YAML
    assert!(parse_config("schema: [").is_err());
    // not a mapping
    assert!(parse_config("- schema.graphql").is_err());
    // fields of unexpected types
    assert!(parse_config("schema: 1").is_err());
    let config = r#"
extensions:
  nitrogql:
    generate:
      mode: unknown-mode
"#;
    let err = parse_config(config).unwrap_err();
    assert!(err.to_string().contains("unknown-mode"), "{err}");
}
