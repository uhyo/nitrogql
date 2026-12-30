use std::{
    fs,
    path::{Path, PathBuf},
};

use insta::assert_snapshot;
use typed_arena::Arena;

use crate::{Args, context::OutputFormat, file_store::FileStore, output::CliOutput};

use super::{report_result, run_cli_impl};

/// Creates a project directory with given files.
fn setup(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("nitrogql-cli-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for (path, content) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    root
}

/// Runs CLI with given commands in given project.
/// Returns the exit code and the output in given format.
fn run(root: &Path, commands: &[&str], output_format: OutputFormat) -> (i32, String) {
    let args = Args {
        config_file: Some(root.join("graphql.config.yaml")),
        schema: vec![],
        operation: vec![],
        schema_output: None,
        output_format,
        commands: commands.iter().map(|c| c.to_string()).collect(),
    };
    let sources = Arena::new();
    let mut file_store = FileStore::new(&sources);
    let mut output = CliOutput::new();
    let res = run_cli_impl(args, &mut file_store, &mut output);
    let code = report_result(res, &file_store, &mut output);
    let printed = match output_format {
        OutputFormat::Json => output.json_string(&file_store),
        OutputFormat::Rdjson => output.rdjson_string(&file_store),
        OutputFormat::Human => unimplemented!(),
    };
    // Paths are escaped in JSON output.
    let root = root.to_string_lossy().replace('/', "\\/");
    (code, printed.replace(&root, "<root>"))
}

const CONFIG: &str = "
schema: ./schema/*.graphql
documents: ./app/**/*.graphql
";

const BROKEN_SCHEMA: &str = "type Query {
  me: User
}
type User {
  id: ID! !
}
";

const SCHEMA: &str = "type Query {
  me: String
}
";

const BROKEN_OPERATION: &str = "query Me {
  me { ) }
}
";

#[test]
fn syntax_errors_json() {
    let root = setup(
        "syntax-errors-json",
        &[
            ("graphql.config.yaml", CONFIG),
            ("schema/schema.graphql", BROKEN_SCHEMA),
            ("app/me.graphql", BROKEN_OPERATION),
        ],
    );
    let (code, output) = run(&root, &["check"], OutputFormat::Json);
    assert_eq!(code, 1);
    assert_snapshot!(output);
}

#[test]
fn syntax_errors_rdjson() {
    let root = setup(
        "syntax-errors-rdjson",
        &[
            ("graphql.config.yaml", CONFIG),
            ("schema/schema.graphql", BROKEN_SCHEMA),
            ("app/me.graphql", BROKEN_OPERATION),
        ],
    );
    let (code, output) = run(&root, &["check"], OutputFormat::Rdjson);
    assert_eq!(code, 1);
    assert_snapshot!(output);
}

#[test]
fn syntax_errors_json_without_check() {
    let root = setup(
        "syntax-errors-json-without-check",
        &[
            ("graphql.config.yaml", CONFIG),
            ("schema/schema.graphql", SCHEMA),
            ("app/me.graphql", BROKEN_OPERATION),
        ],
    );
    let (code, output) = run(&root, &["generate"], OutputFormat::Json);
    assert_eq!(code, 1);
    assert_snapshot!(output);
}

#[test]
fn schema_and_glob_errors() {
    let root = setup(
        "schema-and-glob-errors",
        &[
            (
                "graphql.config.yaml",
                "
schema: ./schema/*.graphql
documents: ./app/{
",
            ),
            ("schema/schema.graphql", BROKEN_SCHEMA),
        ],
    );
    let (code, output) = run(&root, &["check"], OutputFormat::Json);
    assert_eq!(code, 1);
    assert_snapshot!(output);
}

/// The first operation file is numbered after all schema files.
#[test]
fn source_map_of_operation() {
    let root = setup(
        "source-map-of-operation",
        &[
            (
                "graphql.config.yaml",
                "
schema: ./schema/*.graphql
documents: ./app/**/*.graphql
extensions:
  nitrogql:
    generate:
      schemaOutput: ./schema.d.ts
",
            ),
            ("schema/a.graphql", SCHEMA),
            (
                "schema/b.graphql",
                "extend type Query {\n  you: String\n}\n",
            ),
            ("app/me.graphql", "query Me {\n  me\n}\n"),
            ("app/you.graphql", "query You {\n  you\n}\n"),
        ],
    );
    let (code, _) = run(&root, &["check", "generate"], OutputFormat::Json);
    assert_eq!(code, 0);
    let source_map = fs::read_to_string(root.join("app/you.d.graphql.ts.map")).unwrap();
    assert_snapshot!(source_map);
}

#[test]
fn import_errors_do_not_hide_other_errors() {
    let root = setup(
        "import-errors-do-not-hide-other-errors",
        &[
            ("graphql.config.yaml", CONFIG),
            ("schema/schema.graphql", SCHEMA),
            // imports a file that does not exist
            (
                "app/frag.graphql",
                "#import Moved from \"./moved.graphql\"
fragment Frag on Query {
  ...Moved
}
",
            ),
            // depends on the missing file through frag.graphql
            (
                "app/user.graphql",
                "#import Frag from \"./frag.graphql\"
query User {
  ...Frag
}
",
            ),
            // has invalid imports, so it cannot be loaded
            (
                "app/invalid.graphql",
                "#import * from \"./frag.graphql\"
#import * from \"./frag.graphql\"
fragment Invalid on Query {
  me
}
",
            ),
            // the error is reported in invalid.graphql, not here
            (
                "app/uses-invalid.graphql",
                "#import Invalid from \"./invalid.graphql\"
query UsesInvalid {
  ...Invalid
}
",
            ),
            // unrelated to the broken imports
            (
                "app/other.graphql",
                "query Other {
  unknown
}
",
            ),
        ],
    );
    let (code, output) = run(&root, &["check"], OutputFormat::Json);
    assert_eq!(code, 1);
    assert_snapshot!(output);
}

/// Source of an operation that is large enough for differences in timing to matter.
fn large_operation(name: &str) -> String {
    let fields: String = (0..200).map(|n| format!("  {name}{n}: me\n")).collect();
    format!("query {name} {{\n{fields}}}\n")
}

/// Returns paths of all files in given directory.
fn list_files(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .flat_map(|entry| {
            let path = entry.unwrap().path();
            if path.is_dir() {
                list_files(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}

#[test]
fn generate_creates_directories() {
    let root = setup(
        "generate-creates-directories",
        &[
            (
                "graphql.config.yaml",
                "
schema: ./schema/*.graphql
documents: ./app/**/*.graphql
extensions:
  nitrogql:
    generate:
      schemaOutput: ./generated/types/schema.d.ts
      serverGraphqlOutput: ./generated/server/schema.ts
      resolversOutput: ./generated/types/resolvers.d.ts
",
            ),
            ("schema/schema.graphql", SCHEMA),
            ("app/b.graphql", "query B {\n  me\n}\n"),
            ("app/a.graphql", "query A {\n  me\n}\n"),
        ],
    );
    let (code, output) = run(&root, &["generate"], OutputFormat::Json);
    assert_eq!(code, 0, "{output}");
    assert_snapshot!(output);
    let declaration = fs::read_to_string(root.join("app/a.d.graphql.ts")).unwrap();
    assert!(declaration.ends_with("\n\n//# sourceMappingURL=a.d.graphql.ts.map\n"));
    assert_snapshot!(fs::read_to_string(root.join("app/a.d.graphql.ts.map")).unwrap());
    for path in [
        "generated/types/schema.d.ts",
        "generated/types/schema.d.ts.map",
        "generated/server/schema.ts",
        "generated/types/resolvers.d.ts",
        "generated/types/resolvers.d.ts.map",
    ] {
        assert!(root.join(path).is_file(), "{path}");
    }
}

#[test]
fn generate_last_of_colliding_files_remains() {
    let mut files = vec![
        (
            "graphql.config.yaml".to_owned(),
            "
schema: ./schema/*.graphql
documents: ./app/**/*.{gql,graphql}
extensions:
  nitrogql:
    generate:
      schemaOutput: ./schema.d.ts
"
            .to_owned(),
        ),
        ("schema/schema.graphql".to_owned(), SCHEMA.to_owned()),
    ];
    for n in 0..20 {
        // Writing the first one takes longer.
        files.push((format!("app/f{n}.gql"), large_operation("Gql")));
        files.push((
            format!("app/f{n}.graphql"),
            "query GraphQL {\n  me\n}\n".to_owned(),
        ));
    }
    let files: Vec<_> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    let root = setup("generate-colliding", &files);
    let (code, output) = run(&root, &["generate"], OutputFormat::Json);
    assert_eq!(code, 0, "{output}");
    for n in 0..20 {
        // Both are reported.
        assert_eq!(output.matches(&format!("f{n}.d.graphql.ts\"")).count(), 2);
        let declaration = fs::read_to_string(root.join(format!("app/f{n}.d.graphql.ts"))).unwrap();
        let source_map =
            fs::read_to_string(root.join(format!("app/f{n}.d.graphql.ts.map"))).unwrap();
        assert!(declaration.contains("GraphQLResult"), "{declaration}");
        assert!(
            source_map.contains(&format!("f{n}.graphql\"")),
            "{source_map}"
        );
    }
}

#[test]
fn generate_writes_nothing_on_error() {
    // The name of the source map cannot be calculated from this path.
    for output in ["resolversOutput: ..", "schemaOutput: .."] {
        let config = format!(
            "{CONFIG}
extensions:
  nitrogql:
    generate:
      schemaModuleSpecifier: \"@/schema\"
      serverGraphqlOutput: ./server.ts
      {output}
"
        );
        let files = [
            ("graphql.config.yaml", config.as_str()),
            ("schema/schema.graphql", SCHEMA),
            ("app/a.graphql", "query A {\n  me\n}\n"),
        ];
        let root = setup("generate-writes-nothing-on-error", &files);
        let (code, output) = run(&root, &["generate"], OutputFormat::Json);
        assert_eq!(code, 1);
        assert!(output.contains("Failed to calculate source map file name"));
        assert!(output.contains(r#""generate":{"files":[]}"#), "{output}");
        assert_eq!(list_files(&root).len(), files.len());
    }
}

#[test]
fn generate_reports_only_written_files() {
    let root = setup(
        "generate-reports-only-written-files",
        &[
            (
                "graphql.config.yaml",
                &format!(
                    "{CONFIG}
extensions:
  nitrogql:
    generate:
      schemaOutput: ./schema.d.ts
"
                ),
            ),
            ("schema/schema.graphql", SCHEMA),
            ("app/a.graphql", "query A {\n  me\n}\n"),
            ("app/b.graphql", "query B {\n  me\n}\n"),
            ("app/c.graphql", "query C {\n  me\n}\n"),
            // There is a directory at the path of an output.
            ("app/b.d.graphql.ts/file", ""),
        ],
    );
    let (code, output) = run(&root, &["generate"], OutputFormat::Json);
    assert_eq!(code, 1);
    let reported = |path: &str| output.contains(&format!("{path}\""));
    assert!(!reported("b.d.graphql.ts"), "{output}");
    for path in ["a.d.graphql.ts", "b.d.graphql.ts.map", "c.d.graphql.ts"] {
        assert!(reported(path), "{output}");
        assert!(root.join("app").join(path).is_file());
    }
}

#[test]
fn generate_ancestor_output_path_is_deterministic() {
    let root = setup(
        "generate-ancestor-output",
        &[
            (
                "graphql.config.yaml",
                &format!(
                    "{CONFIG}
extensions:
  nitrogql:
    generate:
      schemaOutput: ./generated
      serverGraphqlOutput: ./generated/server.ts
"
                ),
            ),
            ("schema/schema.graphql", SCHEMA),
            ("app/a.graphql", "query A {\n  me\n}\n"),
        ],
    );
    let (code, output) = run(&root, &["generate"], OutputFormat::Json);
    assert_eq!(code, 1, "{output}");
    // schemaOutput is written first as a file, so serverGraphqlOutput fails deterministically.
    assert!(root.join("generated").is_file());
    assert!(output.contains(r#"generated""#), "{output}");
    assert!(!output.contains("server.ts"), "{output}");
}

#[cfg(unix)]
#[test]
fn generate_symlink_output_is_deterministic() {
    let root = setup(
        "generate-symlink-output",
        &[
            (
                "graphql.config.yaml",
                &format!(
                    "{CONFIG}
extensions:
  nitrogql:
    generate:
      schemaOutput: ./schema.d.ts
"
                ),
            ),
            ("schema/schema.graphql", SCHEMA),
            ("app/a.graphql", &large_operation("First")),
            ("app/b.graphql", "query Second {\n  me\n}\n"),
        ],
    );
    std::os::unix::fs::symlink(
        root.join("app/b.d.graphql.ts"),
        root.join("app/a.d.graphql.ts"),
    )
    .unwrap();
    let (code, output) = run(&root, &["generate"], OutputFormat::Json);
    assert_eq!(code, 0, "{output}");
    let contents = fs::read_to_string(root.join("app/b.d.graphql.ts")).unwrap();
    assert!(contents.contains("SecondResult"), "{contents}");
}

#[test]
fn generate_reports_first_of_multiple_generation_errors() {
    let config = format!(
        "{CONFIG}
extensions:
  nitrogql:
    generate:
      schemaOutput: ..
      resolversOutput: ../..
"
    );
    let root = setup(
        "generate-multiple-errors",
        &[
            ("graphql.config.yaml", config.as_str()),
            ("schema/schema.graphql", SCHEMA),
            ("app/a.graphql", "query A {\n  me\n}\n"),
        ],
    );
    let (code, output) = run(&root, &["generate"], OutputFormat::Json);
    assert_eq!(code, 1, "{output}");
    // Both schemaOutput and resolversOutput fail; the first one (`..`, not `../..`) is reported.
    assert!(
        output.contains("Failed to calculate source map file name"),
        "{output}"
    );
    assert!(
        output.contains(r"<root>\/..'") || output.contains(r"<root>\\..'"),
        "{output}"
    );
    assert!(!output.contains(r"..\/.."), "{output}");
    assert!(!output.contains(r"..\\.."), "{output}");
    assert!(output.contains(r#""generate":{"files":[]}"#), "{output}");
}

/// A matched file that cannot be read reports which file failed.
#[cfg(unix)]
#[test]
fn unreadable_matched_file_error_names_the_file() {
    let root = setup(
        "unreadable-matched-file",
        &[
            ("graphql.config.yaml", CONFIG),
            ("schema/schema.graphql", SCHEMA),
            ("app/b.graphql", "query B {\n  me\n}\n"),
        ],
    );
    std::os::unix::fs::symlink("nowhere", root.join("app/old.graphql")).unwrap();
    let (code, output) = run(&root, &["check"], OutputFormat::Json);
    assert_eq!(code, 1);
    assert!(output.contains("old.graphql"), "{output}");
    assert!(output.contains("No such file or directory"), "{output}");
}
