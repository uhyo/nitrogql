#![cfg(test)]

use super::extension_list::ExtensionErrorMessage;
use crate::resolve_schema_extensions;
use insta::assert_snapshot;
use nitrogql_ast::base::HasPos;
use nitrogql_parser::parse_type_system_document;
use nitrogql_printer::GraphQLPrinter;
use sourcemap_writer::JustWriter;

#[test]
fn resolve() {
    let doc = parse_type_system_document(
        "
            schema { query: Query }

            extend schema { mutation: Mutation }

            type Query {
                foo: Int!
                bar(arg: String): Bar!
            }

            interface I {
                foo: Int!
            }

            extend type Query {
                baz: Baz!
            }

            extend interface I @heyhey

            union XYZ = | X | Y 
            enum ABC {A B}

            extend union XYZ = Z
            extend enum ABC @wow { C }

            extend input Input1 {
                p: Boolean!
            }

            input Input1 {
                i: Boolean!
                n: Boolean!
            }

            extend input Input1 {
                u: Boolean!
                t: Boolean!
            }

            ",
        0,
    )
    .unwrap();
    let resolved = resolve_schema_extensions(doc).unwrap();

    assert_snapshot!(print_graphql(resolved));
}

#[test]
fn error_handling() {
    let doc = parse_type_system_document(
        "
            extend schema { mutation: Mutation }
            type A { foo: Int! }
            ",
        0,
    )
    .unwrap();

    let resolved = resolve_schema_extensions(doc).unwrap_err();
    assert_snapshot!(resolved.message.to_string());
}

#[test]
fn error_handling2() {
    let doc = parse_type_system_document(
        "
            type A { foo: Int! }
            type A { bar: Int! }
            ",
        0,
    )
    .unwrap();

    let resolved = resolve_schema_extensions(doc).unwrap_err();
    assert_snapshot!(resolved.message.to_string());
}

fn print_graphql<T: GraphQLPrinter>(value: T) -> String {
    let mut result = String::new();
    let mut writer = JustWriter::new(&mut result);
    value.print_graphql(&mut writer);
    result
}

#[test]
fn order_of_definitions() {
    // Definitions at the same position, such as built-in ones, are kept in order of appearance.
    let mut doc = parse_type_system_document("scalar C", 0).unwrap();
    doc.extend(
        parse_type_system_document("scalar A", 1)
            .unwrap()
            .definitions,
    );
    doc.extend(
        parse_type_system_document("scalar B", 2)
            .unwrap()
            .definitions,
    );
    let resolved = resolve_schema_extensions(doc).unwrap();
    let names: Vec<_> = resolved
        .definitions
        .iter()
        .map(|def| def.name().unwrap())
        .collect();
    assert_eq!(names, ["C", "A", "B"]);
}

#[test]
fn first_extension_without_original_is_reported() {
    let source: String = (0..20)
        .map(|idx| format!("extend type T{idx} {{ a: Int }}\n"))
        .collect();
    let doc = parse_type_system_document(&source, 0).unwrap();
    let err = resolve_schema_extensions(doc).unwrap_err();
    let ExtensionErrorMessage::NoOriginal {
        first_extension, ..
    } = *err.message
    else {
        panic!("unexpected error: {err:?}");
    };
    assert_eq!(first_extension.line, 0);
}
