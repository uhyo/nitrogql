#![cfg(test)]

use insta::assert_snapshot;
use nitrogql_ast::OperationDocument;
use nitrogql_parser::parse_operation_document;
use nitrogql_semantics::resolve_operation_extensions;
use sourcemap_writer::JustWriter;

use crate::{OperationJSPrinterOptions, print_js_for_operation_document};

#[test]
fn print_query() {
    let document = parse(
        r#"
        query MyQuery {
            user {
                id
                name
            }
        }
    "#,
    );

    assert_snapshot!(print_js(&document));
}

#[test]
fn print_fragment_only() {
    let document = parse(
        r#"
        fragment Foo on User {
            id name
        }
    "#,
    );

    assert_snapshot!(print_js(&document));
}

#[test]
fn print_fragment_and_query() {
    let document = parse(
        r#"
        query MyQuery {
            user {
                ...Foo
            }
        }

        fragment Foo on User {
            id name
        }
    "#,
    );

    assert_snapshot!(print_js(&document))
}

#[test]
fn print_query_with_variables() {
    let document = parse(
        r#"
        query MyQuery($id: ID!) {
            user(id: $id) {
                id
                name
            }
        }
    "#,
    );

    assert_snapshot!(print_js(&document));
}

#[test]
fn print_nested_fragments() {
    let document = parse(
        r#"
        query MyQuery {
            user {
                ...Foo
            }
        }

        fragment Foo on User {
            id
            ...Bar
        }

        fragment Bar on User {
            name
        }
    "#,
    );

    assert_snapshot!(print_js(&document));
}

#[test]
fn omit_unused_fragment() {
    let document = parse(
        r#"
        query MyQuery {
            user {
                id
            }
        }

        fragment Foo on User {
            id
            name
        }
    "#,
    );

    assert_snapshot!(print_js(&document));
}

#[test]
fn can_print_recursive_fragments() {
    let document = parse(
        r#"
        query MyQuery {
            user {
                ...Foo
            }
        }

        fragment Foo on User {
            id
            user {
                ...Foo
            }
        }
    "#,
    );

    assert_snapshot!(print_js(&document));
}

#[test]
fn can_print_mutually_recursive_fragments() {
    let document = parse(
        r#"
        query MyQuery {
            user {
                ...Foo
            }
        }

        fragment Foo on User {
            id
            user {
                ...Bar
            }
        }

        fragment Bar on User {
            name
            user {
                ...Foo
            }
        }
    "#,
    );

    assert_snapshot!(print_js(&document));
}

#[test]
fn print_empty_list_and_object_values() {
    // Empty `arguments`, `directives` and `variableDefinitions` are omitted,
    // but empty list and object values are kept.
    let document = parse(
        r#"
        query MyQuery($a: [Int!] = [], $b: Filter = {}) {
            users(ids: [], filter: {}) {
                id
            }
        }
    "#,
    );

    assert_snapshot!(print_js(&document));
}

#[test]
fn print_query_with_special_characters_in_strings() {
    let document = parse(
        r#"
        query MyQuery {
            user(name: "it's a \"quoted\" \\ string \u00e9 </script> \u2028") {
                id
                bio(format: "line 1\nline 2 / \t")
            }
        }
    "#,
    );

    assert_snapshot!(print_js(&document));
}

#[test]
fn print_fragment_named_json() {
    // `const JSON` would shadow the global `JSON`, so values are printed as object literals.
    let document = parse(
        r#"
        query MyQuery {
            user {
                ...JSON
            }
        }

        fragment JSON on User {
            id
        }
    "#,
    );

    let js = print_js(&document);
    assert!(!js.contains("JSON.parse"));
    assert_snapshot!(js);
}

#[test]
fn print_query_with_variable_directives() {
    let document = parse(
        r#"
        query MyQuery($id: ID! @foo, $name: String = "a" @bar(baz: 1)) {
            user(id: $id, name: $name) {
                id
            }
        }
    "#,
    );

    assert_snapshot!(print_js(&document));
}

fn parse(str: &str) -> OperationDocument<'_> {
    let doc = parse_operation_document(str, 0).unwrap();
    let (document, _) = resolve_operation_extensions(doc).unwrap();
    document
}

fn print_js(document: &OperationDocument) -> String {
    let mut buffer = String::new();
    let mut writer = JustWriter::new(&mut buffer);
    let options = OperationJSPrinterOptions::default();
    print_js_for_operation_document(options, document, &mut writer);
    buffer
}
