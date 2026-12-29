#![cfg(test)]

use insta::assert_snapshot;
use nitrogql_ast::type_system::TypeSystemDocument;
use nitrogql_config_file::ScalarTypeConfig;

use crate::schema_type_printer::{
    error::SchemaTypePrinterResult,
    printer::{SchemaTypePrinter, SchemaTypePrinterOptions},
};
use nitrogql_parser::parse_type_system_document;
use nitrogql_semantics::resolve_schema_extensions;
use sourcemap_writer::JustWriter;

#[test]
fn type_printing() {
    let doc = parse_type_system_document(
        "
            scalar ID
            scalar String
            scalar Int

            type User implements HasID {
                id: ID!
                name: String!
                type: UserType!
                age: Int
                posts: [Post!]!
            }
            interface HasID {
                id: ID!
            }
            enum UserType {
                NormalUser
                PremiumUser
            }
            type Bot implements HasID {
                id: ID!
            }

            type Post {
                id: ID!
                title: String!
                tags: [String!]
                body: String!
            }

            input UserSearchQuery {
                age: Int
                name: String
                keywords: [String!]
            }

            type Query {
                me: User!
            }
            ",
        0,
    )
    .unwrap();
    let doc = resolve_schema_extensions(doc).unwrap();
    let printed = print_document(&doc, Default::default()).unwrap();
    assert_snapshot!(printed);
}

#[test]
fn type_printing_with_desc() {
    let doc = parse_type_system_document(
        r#"
            scalar ID
            scalar String
            scalar Int

            "This is User."
            type User implements HasID {
                id: ID!
                "Name of user."
                name: String!
                type: UserType!
                "Age of user. User may choose to not register their age."
                age: Int
                posts: [Post!]!
            }
            """
            Node that has an id field.
            """
            interface HasID {
                "ID of node that is globally unique."
                id: ID!
            }
            enum UserType {
                "Stands for free plan users."
                NormalUser
                "Stands for paid plan users."
                PremiumUser
            }
            type Bot implements HasID {
                id: ID!
            }

            type Post {
                id: ID!
                title: String!
                tags: [String!]
                body: String!
            }

            input UserSearchQuery {
                age: Int
                name: String
            }

            type Query {
                """
                Returns my account.
                Note that query without authorization header results in a error.
                """
                me: User!
            }
            "#,
        0,
    )
    .unwrap();
    let doc = resolve_schema_extensions(doc).unwrap();
    let printed = print_document(&doc, Default::default()).unwrap();
    assert_snapshot!(printed);
}

#[test]
fn scalar_printing() {
    let doc = parse_type_system_document(
        "
        scalar BigInt
        scalar URL
        ",
        0,
    )
    .unwrap();
    let doc = resolve_schema_extensions(doc).unwrap();
    let mut options = SchemaTypePrinterOptions::default();
    options.scalar_types.extend(vec![
        (
            "BigInt".to_owned(),
            ScalarTypeConfig::Single("bigint".to_owned()),
        ),
        (
            "URL".to_owned(),
            ScalarTypeConfig::Single("string".to_owned()),
        ),
    ]);
    let printed = print_document(&doc, options).unwrap();
    assert_snapshot!(printed);
}

#[test]
fn avoid_circular_reference_1() {
    let doc = parse_type_system_document(
        "
        scalar BigInt
        scalar Date
        type Obj {
            bigint: BigInt
            date: Date!
        }
        ",
        0,
    )
    .unwrap();
    let doc = resolve_schema_extensions(doc).unwrap();
    let mut options = SchemaTypePrinterOptions::default();
    options.scalar_types.extend(vec![
        (
            "BigInt".to_owned(),
            ScalarTypeConfig::Single("bigint".to_owned()),
        ),
        (
            "Date".to_owned(),
            ScalarTypeConfig::Single("Date".to_owned()),
        ),
    ]);
    let printed = print_document(&doc, options).unwrap();
    // Date should be emitted as __tmp_Date
    assert_snapshot!(printed);
}

#[test]
fn avoid_circular_reference_2() {
    let doc = parse_type_system_document(
        "
        scalar BigInt
        scalar Date
        type Obj {
            bigint: BigInt
            date: Date!
        }
        ",
        0,
    )
    .unwrap();
    let doc = resolve_schema_extensions(doc).unwrap();
    let mut options = SchemaTypePrinterOptions::default();
    options.scalar_types.extend(vec![
        (
            "BigInt".to_owned(),
            ScalarTypeConfig::Single("bigint".to_owned()),
        ),
        (
            "Date".to_owned(),
            ScalarTypeConfig::Single("Date | string".to_owned()),
        ),
    ]);
    let printed = print_document(&doc, options).unwrap();
    // Date should be emitted as __tmp_Date
    assert_snapshot!(printed);
}

#[test]
fn avoid_circular_reference_3() {
    let doc = parse_type_system_document(
        "
        scalar Rec1
        scalar Rec2
        type Obj {
            rec1: Rec1!
            rec2: Rec2!
        }
        ",
        0,
    )
    .unwrap();
    let doc = resolve_schema_extensions(doc).unwrap();
    let mut options = SchemaTypePrinterOptions::default();
    options.scalar_types.extend(vec![
        (
            "Rec1".to_owned(),
            ScalarTypeConfig::Single("string | Rec2".to_owned()),
        ),
        (
            "Rec2".to_owned(),
            ScalarTypeConfig::Single("Rec1 | number".to_owned()),
        ),
    ]);
    let printed = print_document(&doc, options).unwrap();
    assert_snapshot!(printed);
}

#[test]
fn deprecated_items() {
    let doc = parse_type_system_document(
        r#"
        scalar ID
        scalar String
        scalar Int

        type User {
            id: ID!
            name: String!
            "Age of user."
            age: Int @deprecated
            gender: String @deprecated(reason: "Deprecated for political reasons")
        }

        input UserSearchQuery {
            age: Int @deprecated
            name: String
        }

        type Query {
            me: User!
        }
        "#,
        0,
    )
    .unwrap();
    let doc = resolve_schema_extensions(doc).unwrap();
    let options = SchemaTypePrinterOptions::default();
    let printed = print_document(&doc, options).unwrap();
    assert_snapshot!(printed);
}

#[test]
fn one_of_input_object() {
    let doc = parse_type_system_document(
        r#"
        scalar ID
        scalar String
        scalar Int

        input UserBy @oneOf {
            id: ID
            "Email address of user."
            email: String
            registrationNumber: Int @deprecated(reason: "Use id instead")
        }

        type Query {
            me: String!
        }
        "#,
        0,
    )
    .unwrap();
    let doc = resolve_schema_extensions(doc).unwrap();
    let printed = print_document(&doc, SchemaTypePrinterOptions::default()).unwrap();
    assert_snapshot!(printed);
}

#[test]
fn one_of_input_object_with_input_nullable_field_is_optional_false() {
    let doc = parse_type_system_document(
        r#"
        scalar ID
        scalar String

        input UserBy @oneOf {
            id: ID
            email: String
        }

        type Query {
            me: String!
        }
        "#,
        0,
    )
    .unwrap();
    let doc = resolve_schema_extensions(doc).unwrap();
    let options = SchemaTypePrinterOptions {
        input_nullable_field_is_optional: false,
        ..SchemaTypePrinterOptions::default()
    };
    let printed = print_document(&doc, options).unwrap();
    assert_snapshot!(printed);
}

#[test]
fn enum_runtime() {
    let doc = parse_type_system_document(
        r#"
        enum UserType {
            NormalUser
            PremiumUser
            AdminUser
        }
        "#,
        0,
    )
    .unwrap();
    let doc = resolve_schema_extensions(doc).unwrap();
    let options = SchemaTypePrinterOptions {
        emit_schema_runtime: true,
        ..SchemaTypePrinterOptions::default()
    };
    let printed = print_document(&doc, options).unwrap();
    assert_snapshot!(printed);
}

#[test]
fn input_nullable_nested_lists_and_deprecated() {
    let doc = parse_type_system_document(
        r#"
        scalar String

        input Filter {
            requiredMatrix: [[String!]!]!
            nullableMatrix: [[String]]
            "Old filter"
            oldList: [String] @deprecated(reason: "Use nullableMatrix")
            legacy: String @deprecated
        }

        type Query {
            search(filter: Filter): [[String]]
        }
        "#,
        0,
    )
    .unwrap();
    let doc = resolve_schema_extensions(doc).unwrap();

    let optional_true = print_document(
        &doc,
        SchemaTypePrinterOptions {
            input_nullable_field_is_optional: true,
            ..SchemaTypePrinterOptions::default()
        },
    )
    .unwrap();
    assert!(
        optional_true.contains(
            r#"  export type Filter = {
    readonly requiredMatrix: readonly (readonly (String)[])[];
    readonly nullableMatrix?: readonly (readonly (String | null)[] | null)[] | null | undefined;
    /**
     * Old filter
     * @deprecated Use nullableMatrix
     */
    readonly oldList?: readonly (String | null)[] | null | undefined;
    /**
     * @deprecated No longer supported
     */
    readonly legacy?: String | null | undefined;
  };"#
        ),
        "{optional_true}"
    );
    assert!(
        optional_true.contains("    search: ((String | null)[] | null)[] | null;"),
        "{optional_true}"
    );

    let optional_false = print_document(
        &doc,
        SchemaTypePrinterOptions {
            input_nullable_field_is_optional: false,
            ..SchemaTypePrinterOptions::default()
        },
    )
    .unwrap();
    assert!(
        optional_false.contains(
            r#"  export type Filter = {
    readonly requiredMatrix: readonly (readonly (String)[])[];
    readonly nullableMatrix: readonly (readonly (String | null)[] | null)[] | null;
    /**
     * Old filter
     * @deprecated Use nullableMatrix
     */
    readonly oldList: readonly (String | null)[] | null;
    /**
     * @deprecated No longer supported
     */
    readonly legacy: String | null;
  };"#
        ),
        "{optional_false}"
    );
}

#[test]
fn print_document_with_schema_matches_introspection() {
    use nitrogql_semantics::{ast_to_type_system, type_system_to_ast};

    let doc = parse_type_system_document(
        r#"
        scalar ID
        scalar String
        interface Node { id: ID! }
        type User implements Node { id: ID! name: String! }
        type Post implements Node { id: ID! title: String! }
        type Query { node: Node }
        "#,
        0,
    )
    .unwrap();
    let doc = resolve_schema_extensions(doc).unwrap();
    let schema = ast_to_type_system(&doc);
    let round_tripped = type_system_to_ast(&schema);

    let mut via_print_document = String::new();
    SchemaTypePrinter::new(
        SchemaTypePrinterOptions::default(),
        &mut JustWriter::new(&mut via_print_document),
    )
    .print_document(&round_tripped)
    .unwrap();

    let mut via_with_schema = String::new();
    SchemaTypePrinter::new(
        SchemaTypePrinterOptions::default(),
        &mut JustWriter::new(&mut via_with_schema),
    )
    .print_document_with_schema(&round_tripped, &schema)
    .unwrap();

    assert_eq!(via_with_schema, via_print_document);
}

fn print_document(
    document: &TypeSystemDocument,
    options: SchemaTypePrinterOptions,
) -> SchemaTypePrinterResult<String> {
    let mut result = String::new();
    let mut writer = JustWriter::new(&mut result);
    let mut printer = SchemaTypePrinter::new(options, &mut writer);
    printer.print_document(document)?;
    Ok(result)
}
