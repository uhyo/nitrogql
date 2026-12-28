#[cfg(test)]
mod operation {
    use insta::assert_snapshot;

    use crate::parser::parse_operation_document;
    use nitrogql_printer::GraphQLPrinter;
    use sourcemap_writer::JustWriter;

    #[test]
    fn simple_query() {
        assert_snapshot!(print_graphql(
            parse_operation_document("query { foo bar }", 0).unwrap()
        ))
    }
    #[test]
    fn shorthand_query() {
        assert_snapshot!(print_graphql(
            parse_operation_document("{ foo bar }", 0).unwrap()
        ))
    }
    #[test]
    fn query_with_name() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                "
                query sample {
                    foo
                    bar {
                        nested1
                        nested2
                    }
                 }
",
                0
            )
            .unwrap()
        ))
    }
    #[test]
    fn query_with_variables() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                "
                query sample($foo: Int!, $bar: Int!) {
                    foo @dedede(foo: $foo)
                 }
",
                0
            )
            .unwrap()
        ))
    }

    #[test]
    fn query_with_directives() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                "
                query sample($foo: [Int!]!) @a @b(c: D) {
                    foo
                    bar
                 }
",
                0
            )
            .unwrap()
        ))
    }

    #[test]
    fn mutation_with_fragment() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                "
                mutation($foo: Boolean) {
                    foo
                    ...Fragment
                }
                ",
                0
            )
            .unwrap()
        ))
    }
    #[test]
    fn subscription_with_inline_fragment() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                "
                subscription a {
                    foo
                    ... on F {
                        bar
                        baz
                    }
                }
                ",
                0
            )
            .unwrap()
        ));
    }
    #[test]
    fn descriptions() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                r#"
                "This is a query."
                query sample(
                    "This is a variable."
                    $foo: Int!
                    """
                    This is another variable.
                    """
                    $bar: String = "bar" @deprecated
                ) {
                    foo
                    ...F
                }
                """
                This is a fragment.
                """
                fragment F on Foo {
                    bar
                }
                "#,
                0
            )
            .unwrap()
        ));
    }

    #[test]
    fn comments() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                "# Comment
query #comment
sample#comment
($foo: Int!, #comment
# # # # #
     $bar: Int!) {
    # comment
    foo
    # comment
    bar
} # comment
",
                0
            )
            .unwrap()
        ));
    }

    fn print_graphql<T: GraphQLPrinter>(value: T) -> String {
        let mut result = String::new();
        let mut writer = JustWriter::new(&mut result);
        value.print_graphql(&mut writer);
        result
    }
}

#[cfg(test)]
mod import_syntax {
    use insta::assert_snapshot;

    use crate::parser::parse_operation_document;
    use nitrogql_ast::operation_ext::ExecutableDefinitionExt;
    use nitrogql_printer::GraphQLPrinter;
    use sourcemap_writer::JustWriter;

    #[test]
    fn specific_import() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                r#"
                #import Frag1 from "./frag1.graphql"
                query Foo {
                    foo {
                        ...Frag1
                    }
                }
                "#,
                0
            )
            .unwrap()
        ));
    }

    #[test]
    fn wildcard_import() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                r#"
                #import * from "./frag1.graphql"
                query Foo {
                    foo {
                        ...Frag1
                    }
                }
                "#,
                0
            )
            .unwrap()
        ));
    }

    #[test]
    fn multiple_imports() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                r#"
                #import Frag1, Frag2 from "./frag1.graphql"
                query Foo {
                    foo {
                        ...Frag1
                        ...Frag2
                    }
                }
                "#,
                0
            )
            .unwrap()
        ));
    }

    #[test]
    fn multiple_imports_with_wildcard() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                r#"
                #import Frag1, * from "./frag1.graphql"
                query Foo {
                    foo {
                        ...Frag1
                        ...Frag2
                    }
                }
                "#,
                0
            )
            .unwrap()
        ));
    }
    #[test]
    fn multiple_import_statements() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                r#"
                #import Frag1 from "./frag1.graphql"
                #import Frag2 from "./frag2.graphql"
                query Foo {
                    foo {
                        ...Frag1
                        ...Frag2
                    }
                }
                "#,
                0
            )
            .unwrap()
        ));
    }

    #[test]
    fn space_before_import() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                r#"
                # import Frag1 from "./frag1.graphql"
                query Foo {
                    foo {
                        ...Frag1
                    }
                }
                "#,
                0
            )
            .unwrap()
        ));
    }

    #[test]
    fn document_only_with_imports() {
        let source = r#"
            #import A from "./a.graphql"
            #import *, B from "./b.graphql""#;
        let doc = parse_operation_document(source, 0).unwrap();
        assert_eq!(doc.definitions.len(), 2);
        for rest in ["\"description\"", "\"unclosed", "?", "é"] {
            let source = format!("{source}\n{rest}");
            assert!(parse_operation_document(&source, 0).is_err(), "{rest}");
        }
    }

    #[test]
    fn imports_between_definitions() {
        let source = r#"{ a }
#import A from "./a.graphql"
{ b }
# import B from "./b.graphql" # comment
"#;
        let doc = parse_operation_document(source, 0).unwrap();
        let texts: Vec<_> = doc
            .definitions
            .iter()
            .map(|definition| match definition {
                ExecutableDefinitionExt::OperationDefinition(def) => def.position,
                ExecutableDefinitionExt::FragmentDefinition(def) => def.position,
                ExecutableDefinitionExt::Import(def) => def.position,
            })
            .map(|position| &source[position.span()])
            .collect();
        assert_eq!(
            texts,
            [
                "{ a }",
                r#"#import A from "./a.graphql""#,
                "{ b }",
                r#"# import B from "./b.graphql""#,
            ]
        );
    }

    #[test]
    fn resembling_comments() {
        assert_snapshot!(print_graphql(
            parse_operation_document(
                r#"
                #IMPORT * from "./frag1.graphql"
                #import Frag2 from './frag2.graphql'
                # import something!
                #import * from
                query Foo {
                    foo {
                        id
                    }
                }
                "#,
                0
            )
            .unwrap()
        ));
    }

    fn print_graphql<T: GraphQLPrinter>(value: T) -> String {
        let mut result = String::new();
        let mut writer = JustWriter::new(&mut result);
        value.print_graphql(&mut writer);
        result
    }
}

#[cfg(test)]
mod definition {
    use crate::parser::parse_type_system_document;
    use insta::assert_snapshot;
    use nitrogql_printer::GraphQLPrinter;
    use sourcemap_writer::JustWriter;

    #[test]
    fn scalar_definition() {
        assert_snapshot!(print_graphql(
            parse_type_system_document(
                "
                scalar Int
                \"Description\"
                scalar String @string

                extend scalar Int @heyhey(foo: \"bar\")
                ",
                0
            )
            .unwrap()
        ));
    }

    #[test]
    fn object_definition() {
        assert_snapshot!(print_graphql(
            parse_type_system_document(
                "
                type Foo {
                    foo: String!
                    bar: String!
                }
                type Bar implements I @wow {
                    \"this is foo\" foo: String @wow 
                }
                \"\"\"
                Description of type
                \"\"\"
                type Baz implements I & J {
                    func(arg1: Int): Int
                }

                extend type Foo {
                    foo2: String!
                }
                extend type Bar implements J & K & L
                extend type Baz @wow
                ",
                0
            )
            .unwrap()
        ));
    }

    #[test]
    fn interface_definition() {
        assert_snapshot!(print_graphql(
            parse_type_system_document(
                "
                interface MyI {
                    foo: String!
                    bar: [Int!]!
                }
                \"Gaooo 🦁\" interface _Lion implements MyI {
                    foobar: [[[Int]]]
                }
                interface aiu implements MyI & _Lion @wow

                extend interface MyI {
                    hey: Hey!
                }
                extend interface _Lion implements MyI2 @abc
                extend interface aiu @heyhey
                ",
                0
            )
            .unwrap()
        ));
    }

    #[test]
    fn union_definition() {
        assert_snapshot!(print_graphql(
            parse_type_system_document(
                "
                union ABC = A | B | C,
                \"XYZ Dragon Cannon\"union XYZ @x @y @z = | X | Y
                | Z

                extend union ABC = D
                extend union XYZ @xyz
                ",
                0
            )
            .unwrap()
        ));
    }

    #[test]
    fn enum_definition() {
        assert_snapshot!(print_graphql(
            parse_type_system_document(
                "
                enum Ehh { E H h }
                \"This\\nis\\nenum\" enum EEE {
                    E @desc(message: \"Hello\")
                    E2 @desc(message: null)
                    E3 @desc(message: false)
                }

                extend enum Ehh { EEEEE, EEEE, \"heyhey\" EEE }
                extend enum EEE @eeeee
                ",
                0
            )
            .unwrap()
        ));
    }

    #[test]
    fn input_object_definition() {
        assert_snapshot!(print_graphql(
            parse_type_system_document(
                "
                input Foo {
                    foo: String!
                    bar: String!
                }
                input Bar @wow {
                    \"this is foo\" foo: String = \"aaa\"  @wow
                    bar: Bar
                }
                \"\"\"
                Description of type
                \"\"\"
                input Baz {
                    baz: Int! = 3
                }

                extend input Foo {
                    foo2: String! @foo(num: 2)
                }
                extend input Bar @barber
                ",
                0
            )
            .unwrap()
        ));
    }

    #[test]
    fn directive_definition() {
        assert_snapshot!(print_graphql(
            parse_type_system_document(
                "
                directive @foo on QUERY | MUTATION | SUBSCRIPTION
                \"\"\"
                Hey \"\"hey\"\" \\\"\"\"Hey\\\"\"\"
                \"\"\"
                directive @bar repeatable on INPUT_FIELD_DEFINITION
                directive @baz(arg1: Int! @arg, arg2: Int! @arg) on INPUT_OBJECT
                ",
                0
            )
            .unwrap()
        ));
    }

    #[test]
    fn printed_definitions_without_body() {
        for source in [
            "type A\n",
            "interface A\n",
            "union A\n",
            "enum A\n",
            "input A\n",
            "extend schema @a\n",
            "extend scalar A @a\n",
            "extend type A @a\n",
            "extend interface A @a\n",
            "extend union A @a\n",
            "extend enum A @a\n",
            "extend input A @a\n",
        ] {
            let printed = print_graphql(parse_type_system_document(source, 0).unwrap());
            assert_eq!(printed.trim_end(), source.trim_end());
        }
    }

    #[test]
    fn comments() {
        assert_snapshot!(print_graphql(
            parse_type_system_document(
                "# Comment
scalar Date # Comment
# Comment
# comment # comment ### comment

type #comment
Foo # comment
# comment
{
    # comment
    foo: String! # comment
    # comment
    bar: String! # comment
}
",
                0
            )
            .unwrap()
        ));
    }

    fn print_graphql<T: GraphQLPrinter>(value: T) -> String {
        let mut result = String::new();
        let mut writer = JustWriter::new(&mut result);
        value.print_graphql(&mut writer);
        result
    }
}

#[cfg(test)]
mod file_index {
    use crate::parser::{parse_operation_document, parse_type_system_document};
    use nitrogql_ast::{
        operation_ext::ExecutableDefinitionExt,
        selection_set::Selection,
        type_system::{TypeDefinition, TypeSystemDefinitionOrExtension},
    };
    use nitrogql_error::PositionedError;

    #[test]
    fn operation_positions_have_given_file() {
        let doc = parse_operation_document("query Q { foo }", 3).unwrap();
        assert_eq!(doc.position.file, 3);
        let ExecutableDefinitionExt::OperationDefinition(op) = &doc.definitions[0] else {
            panic!("expected an operation");
        };
        assert_eq!(op.position.file, 3);
        assert_eq!(op.name.unwrap().position.file, 3);
        let Selection::Field(field) = &op.selection_set.selections[0] else {
            panic!("expected a field");
        };
        assert_eq!(field.name.position.file, 3);
        assert!(!field.name.position.builtin);
    }

    #[test]
    fn type_system_positions_have_given_file() {
        let doc = parse_type_system_document("type Query { foo: String }", 5).unwrap();
        let TypeSystemDefinitionOrExtension::TypeDefinition(TypeDefinition::Object(def)) =
            &doc.definitions[0]
        else {
            panic!("expected an object type");
        };
        assert_eq!(def.position.file, 5);
        assert_eq!(def.name.position.file, 5);
        assert_eq!(def.fields[0].name.position.file, 5);
    }

    #[test]
    fn parse_error_has_given_file() {
        let err: PositionedError = parse_operation_document("query {", 7).unwrap_err().into();
        assert_eq!(err.position().unwrap().file, 7);
        let err: PositionedError = parse_type_system_document("type {", 2).unwrap_err().into();
        assert_eq!(err.position().unwrap().file, 2);
    }

    #[test]
    fn parses_are_independent() {
        // The file index of one parse does not leak into the next.
        let first = parse_operation_document("{ foo }", 1).unwrap();
        let second = parse_operation_document("{ foo }", 2).unwrap();
        assert_eq!(first.position.file, 1);
        assert_eq!(second.position.file, 2);
    }
}

#[cfg(test)]
mod spans {
    use crate::parser::{parse_operation_document, parse_type_system_document};
    use nitrogql_ast::{
        base::{HasPos, Pos},
        operation_ext::ExecutableDefinitionExt,
        selection_set::Selection,
        type_system::{TypeDefinition, TypeSystemDefinitionOrExtension},
    };
    use nitrogql_error::PositionedError;

    fn text<'a>(source: &'a str, pos: &Pos) -> &'a str {
        &source[pos.span()]
    }

    #[test]
    fn operation_spans() {
        let source = "# 😀\n\"Description\"\nfragment Foo on User {\n  name\n  ...Bar\n}\n";
        let doc = parse_operation_document(source, 0).unwrap();
        let ExecutableDefinitionExt::FragmentDefinition(fragment) = &doc.definitions[0] else {
            panic!("expected a fragment");
        };
        // names cover exactly the name
        assert_eq!(text(source, &fragment.name.position), "Foo");
        assert_eq!(text(source, &fragment.type_condition.position), "User");
        // other nodes cover the whole node
        assert_eq!(
            text(source, &fragment.position),
            "\"Description\"\nfragment Foo on User {\n  name\n  ...Bar\n}"
        );
        assert_eq!(
            text(source, &fragment.selection_set.position),
            "{\n  name\n  ...Bar\n}"
        );
        let Selection::FragmentSpread(spread) = &fragment.selection_set.selections[1] else {
            panic!("expected a fragment spread");
        };
        assert_eq!(text(source, &spread.position), "...Bar");
        // line and column are kept
        assert_eq!(
            (fragment.name.position.line, fragment.name.position.column),
            (2, 9)
        );
    }

    #[test]
    fn keyword_positions() {
        // The position of a definition is its keyword, without the description.
        let source = r#""""
description
"""
# comment
directive @a(b: Int) # repeatable
 repeatable on FIELD
"#;
        let doc = parse_type_system_document(source, 0).unwrap();
        let TypeSystemDefinitionOrExtension::DirectiveDefinition(def) = &doc.definitions[0] else {
            panic!("expected a directive");
        };
        assert_eq!(text(source, &def.position), "directive");
        assert_eq!((def.position.line, def.position.column), (4, 0));
        let repeatable = def.repeatable.unwrap().position;
        assert_eq!(text(source, &repeatable), "repeatable");
        assert_eq!((repeatable.line, repeatable.column), (5, 1));
    }

    #[test]
    fn keywords_after_ignored_text() {
        // whitespace, commas, byte order marks, and comments with all kinds of line terminators
        let source =
            "\u{feff}\"a\", ,\t#type\r#😀\r\n\u{feff}# b\n,scalar A\n\n\n\n\n\n\n\"b\"scalar B";
        let doc = parse_type_system_document(source, 0).unwrap();
        let keywords = doc.definitions.iter().map(|definition| {
            let TypeSystemDefinitionOrExtension::TypeDefinition(TypeDefinition::Scalar(def)) =
                definition
            else {
                panic!("expected a scalar type");
            };
            let position = def.scalar_keyword.position;
            assert_eq!(text(source, &position), "scalar");
            assert_eq!(def.scalar_keyword.name, "scalar");
            (position.line, position.column)
        });
        assert_eq!(keywords.collect::<Vec<_>>(), [(2, 1), (9, 3)]);
    }

    #[test]
    fn lines_and_columns() {
        // Definitions apart from each other by different numbers of lines
        let source = (0..10)
            .map(|i| {
                let lines = "\n".repeat(i);
                format!("{lines}\"\"\"{lines}é\"\"\" type T{i} {{ a: Int, {lines} b: Int }}")
            })
            .collect::<String>();
        let doc = parse_type_system_document(&source, 0).unwrap();
        assert_eq!(doc.definitions.len(), 10);
        for definition in &doc.definitions {
            let TypeSystemDefinitionOrExtension::TypeDefinition(TypeDefinition::Object(def)) =
                definition
            else {
                panic!("expected an object type");
            };
            let names = def.fields.iter().map(|field| field.name.position);
            for pos in names.chain([def.position, def.name.position, def.type_keyword.position]) {
                let before = &source[..pos.span().start];
                let line_start = before.rfind('\n').map_or(0, |index| index + 1);
                assert_eq!(pos.line, before.matches('\n').count());
                assert_eq!(pos.column, before[line_start..].chars().count());
            }
        }
    }

    #[test]
    fn type_system_spans() {
        let source = "type Query {\n  foo(arg: Int = 1): [String!] @deprecated\n}";
        let doc = parse_type_system_document(source, 0).unwrap();
        let TypeSystemDefinitionOrExtension::TypeDefinition(TypeDefinition::Object(def)) =
            &doc.definitions[0]
        else {
            panic!("expected an object type");
        };
        assert_eq!(text(source, &def.name.position), "Query");
        assert_eq!(text(source, &def.type_keyword.position), "type");
        let field = &def.fields[0];
        assert_eq!(text(source, &field.name.position), "foo");
        assert_eq!(text(source, field.r#type.position()), "[String!]");
        assert_eq!(text(source, &field.directives[0].position), "@deprecated");
        let arguments = field.arguments.as_ref().unwrap();
        assert_eq!(
            text(source, &arguments.input_values[0].name.position),
            "arg"
        );
    }

    #[test]
    fn parse_error_spans() {
        let error_text = |source: &'static str| {
            let err: PositionedError = parse_operation_document(source, 0).unwrap_err().into();
            &source[err.position().unwrap().span()]
        };
        // the token at the error
        assert_eq!(error_text("query Foo { bar } extra"), "extra");
        assert_eq!(error_text("query Foo { bar ) }"), ")");
        // end of input
        assert_eq!(error_text("query Foo {"), "");
    }
}

#[cfg(test)]
mod string_escapes {
    use crate::parser::{parse_operation_document, parse_type_system_document};
    use nitrogql_ast::{
        base::Pos,
        operation_ext::ExecutableDefinitionExt,
        selection_set::Selection,
        value::{StringValue, Value},
    };
    use nitrogql_error::PositionedError;
    use nitrogql_printer::GraphQLPrinter;
    use sourcemap_writer::{JustWriter, SourceMapWriter};

    /// Returns the value of the string argument of the first field.
    fn string_argument(string: &str) -> String {
        let source = format!("{{ foo(arg: {string}) }}");
        let doc = parse_operation_document(&source, 0).unwrap();
        let ExecutableDefinitionExt::OperationDefinition(op) = &doc.definitions[0] else {
            panic!("expected an operation");
        };
        let Selection::Field(field) = &op.selection_set.selections[0] else {
            panic!("expected a field");
        };
        let Value::StringValue(value) = &field.arguments.as_ref().unwrap().arguments[0].1 else {
            panic!("expected a string");
        };
        value.value.clone()
    }

    /// Returns the message and the text at the position of the parse error.
    fn error(source: &str) -> (String, &str) {
        let err: PositionedError = parse_operation_document(source, 0).unwrap_err().into();
        let span = err.position().unwrap().span();
        (err.into_inner().to_string(), &source[span])
    }

    #[test]
    fn unicode_escapes() {
        assert_eq!(string_argument(r#""\u00e9\u{1F600}\u{000041}""#), "é😀A");
        // a surrogate pair denotes one character
        assert_eq!(string_argument(r#""a\uD83D\uDE00b""#), "a😀b");
        assert_eq!(string_argument(r#""\ud83d\ude00""#), "😀");
        // the first and last characters denoted by surrogate pairs
        assert_eq!(string_argument(r#""\uD800\uDC00""#), "\u{10000}");
        assert_eq!(string_argument(r#""\uDBFF\uDFFF""#), "\u{10FFFF}");
        // around the surrogates
        assert_eq!(string_argument(r#""\uD7FF\uE000""#), "\u{D7FF}\u{E000}");
        // an escaped backslash followed by `u`
        assert_eq!(string_argument(r#""\\uD800""#), r"\uD800");
        // escape sequences are not interpreted outside of normal string values
        assert_eq!(string_argument(r#""""\uD800""""#), r"\uD800");
        assert!(parse_operation_document("# \\uD800\n{ foo }", 0).is_ok());
    }

    #[test]
    fn invalid_unicode_escapes() {
        // lone surrogates
        assert_eq!(
            error(r#"{ foo(arg: "a\uD800b") }"#),
            (
                "Parse error: unpaired surrogate in unicode escape sequence".into(),
                r#""a\uD800b""#
            )
        );
        for string in [
            r#""\uDE00""#,
            r#""\udbff""#,
            // a trailing surrogate followed by a leading one
            r#""\uDE00\uD83D""#,
            r#""\uD83D\u0041""#,
            r#""\uD83D\u{DE00}""#,
            // the braced form does not form surrogate pairs
            r#""\u{D83D}\u{DE00}""#,
            // out of range
            r#""\u{110000}""#,
            r#""\u{FFFFFFFFFFFF}""#,
        ] {
            assert_eq!(error(&format!("{{ foo(arg: {string}) }}")).1, string);
        }
        // in the path of an import
        assert_eq!(
            error("#import Foo from \"\\uD800\"\n{ foo }"),
            (
                "Parse error: unpaired surrogate in unicode escape sequence".into(),
                r#""\uD800""#,
            )
        );
        // in type system documents too
        let source = r#"type Query { foo(arg: String = "\uD800"): String }"#;
        let err: PositionedError = parse_type_system_document(source, 0).unwrap_err().into();
        assert_eq!(&source[err.position().unwrap().span()], r#""\uD800""#);
    }

    #[test]
    fn block_strings() {
        // common indentation, blank first and last lines, and the escaped delimiter
        assert_eq!(
            string_argument(
                r#""""
                  hello
                    w \""" z

                  !
                """"#
            ),
            "hello\n  w \"\"\" z\n\n!"
        );
        // the first line does not count towards the common indentation
        assert_eq!(
            string_argument("\"\"\"  a\n    b\n   c\"\"\""),
            "  a\n b\nc"
        );
        // all kinds of line terminators
        assert_eq!(
            string_argument("\"\"\"\r\n\ta\r\tb\n\tc\r\n\"\"\""),
            "a\nb\nc"
        );
        // on a single line
        assert_eq!(string_argument("\"\"\" \ta \"\"\""), " \ta ");
        assert_eq!(string_argument(r#"""" a \n\""" """"#), r#" a \n""" "#);
        assert_eq!(string_argument("\"\"\" \t\"\"\""), "");
        assert_eq!(string_argument("\"\"\"\"\"\""), "");
        assert_eq!(string_argument("\"\"\"\n  \n\"\"\""), "");
    }

    #[test]
    fn printed_strings_keep_the_value() {
        for value in [
            r#"say "hi" \ bye"#,
            "a\nb",
            "a\n  b\n\n   \nc",
            "  a\nb",
            "  a\n  b",
            "\na\nb",
            "a\nb\n",
            "a\nb\n  ",
            "a\r\nb",
            "a\nb\"",
            "a\nb\\",
            "a\n\"\"\"\"\" \\\"\"\"",
        ] {
            let mut printed = String::new();
            let mut writer = JustWriter::new(&mut printed);
            // indentation added by the writer is not a part of the value
            writer.indent();
            StringValue {
                position: Pos::builtin(),
                value: value.into(),
            }
            .print_graphql(&mut writer);
            assert_eq!(string_argument(&printed), value, "printed as {printed}");
        }
    }
}

#[cfg(test)]
mod errors {
    use crate::parser::{ParseError, parse_operation_document, parse_type_system_document};
    use nitrogql_error::PositionedError;

    fn check<T>(source: &str, result: Result<T, ParseError>, text: &str, message: &str) {
        let Err(error) = result else {
            panic!("expected an error: {source}");
        };
        let error: PositionedError = error.into();
        assert_eq!(&source[error.position().unwrap().span()], text, "{source}");
        assert_eq!(
            error.into_inner().to_string(),
            format!("Parse error: {message}"),
            "{source}"
        );
    }

    #[test]
    fn operation_document() {
        for (source, text, message) in [
            ("", "", "Unexpected <EOF>."),
            ("# comment", "", "Unexpected <EOF>."),
            ("query {\n", "", "expected }"),
            ("{ a: }", "}", "expected a Name"),
            ("{ a(b: ) }", ")", "expected a valid Value"),
            ("{ a(b: é) }", "é", "Unexpected character \"é\""),
            // only the first line of an unterminated string
            (
                "{ a(b: \"abc) }\n{ b }",
                "\"abc) }",
                "unterminated string value",
            ),
            ("query Q($a: ) { a }", ")", "expected a type"),
            // syntax that the parser accepts
            ("{ a {} }", "{}", "expected a Selection"),
            ("{ a() }", "()", "expected an Argument"),
            ("{ a @b() }", "()", "expected an Argument"),
            (
                "fragment on on T { a }",
                "on",
                "a fragment cannot be named `on`",
            ),
            (
                "{ a } type T { a: Int }",
                "type T { a: Int }",
                "expected an operation or a fragment",
            ),
        ] {
            check(source, parse_operation_document(source, 0), text, message);
        }
    }

    #[test]
    fn type_system_document() {
        for (source, text, message) in [
            ("type T { a }", "}", "expected a Type"),
            ("scalar A scalar", "", "expected a Name"),
            // syntax that the parser accepts
            (
                "schema @a",
                "schema @a",
                "expected Root Operation Type Definition",
            ),
            (
                "extend schema @a {}",
                "extend schema @a {}",
                "expected Root Operation Type Definition",
            ),
            (
                "type T { a(): Int }",
                "()",
                "expected an Argument Definition",
            ),
            (
                "directive @a on FIELD | FOO",
                "FOO",
                "expected valid Directive Location",
            ),
            (
                "directive @a @b on FIELD",
                "@b",
                "directives on a directive definition are not supported",
            ),
            (
                "extend directive @a @b",
                "extend directive @a @b",
                "extending a directive is not supported",
            ),
            (
                "scalar A query { a }",
                "query { a }",
                "expected a type system definition or extension",
            ),
        ] {
            check(source, parse_type_system_document(source, 0), text, message);
        }
    }

    #[test]
    fn deeply_nested() {
        let nested = |depth| "{ a ".repeat(depth) + &"}".repeat(depth);
        assert!(parse_operation_document(&nested(200), 0).is_ok());
        // An error, not a stack overflow
        let source = nested(100_000);
        let message = "parser recursion limit reached";
        check(&source, parse_operation_document(&source, 0), "", message);
    }

    #[test]
    fn text_after_import() {
        for (rest, text) in [
            (";", ";"),
            ("query Q { a }", "query"),
            ("#import B from \"./b.graphql\"", ""),
        ] {
            let source = format!("#import A from \"./a.graphql\" {rest}\n{{ a }}");
            let result = parse_operation_document(&source, 0);
            if text.is_empty() {
                // The rest is a comment.
                assert_eq!(result.unwrap().definitions.len(), 2);
            } else {
                let message = "expected the end of the line after `#import`";
                check(&source, result, text, message);
            }
        }
    }

    #[test]
    fn invalid_imports() {
        use nitrogql_ast::operation_ext::ExecutableDefinitionExt;

        let multiline = "`#import` must be on one line";
        for (source, text, message) in [
            (
                "#import A from\n  \"./a.graphql\"\nquery Q { ...A }",
                "#import A from",
                multiline,
            ),
            (
                "#import A from\r\n  \"./a.graphql\"\r\nquery Q { ...A }",
                "#import A from",
                multiline,
            ),
            (
                "#import A from\n# note\n  \"./a.graphql\"\nquery Q { ...A }",
                "#import A from",
                multiline,
            ),
            (
                "#import A,\n  B from \"./a.graphql\"\nquery Q { ...A ...B }",
                "#import A,",
                multiline,
            ),
            (
                "#import *\nfrom \"./a.graphql\"\nquery Q { ...A }",
                "#import *",
                multiline,
            ),
            (
                "#import\n  A from \"./a.graphql\"\nquery Q { ...A }",
                "#import",
                multiline,
            ),
            (
                "#import Foo from \"./foo.graphql\n{ foo }",
                "\"./foo.graphql",
                "unterminated string value",
            ),
        ] {
            check(source, parse_operation_document(source, 0), text, message);
        }
        // An incomplete `#import` comment before another `#import` and a description
        // must not cross the next `#import` and falsely report a multi-line `#import`.
        let doc = parse_operation_document(
            "#import * from\n#import F from \"./f.graphql\"\n\"Fetch Foo\"\nquery Foo { ...F }",
            0,
        )
        .unwrap();
        assert_eq!(doc.definitions.len(), 2);
        assert!(matches!(
            &doc.definitions[0],
            ExecutableDefinitionExt::Import(imp) if imp.path.value == "./f.graphql"
        ));
        assert!(matches!(
            &doc.definitions[1],
            ExecutableDefinitionExt::OperationDefinition(op)
                if op.description.as_ref().is_some_and(|d| d.value == "Fetch Foo")
        ));

        // An inline comment after `from` must not look ahead into a following description.
        let doc = parse_operation_document(
            "#import * from # comment\n\"Fetch Foo\"\nquery Foo { foo }",
            0,
        )
        .unwrap();
        assert_eq!(doc.definitions.len(), 1);
        assert!(matches!(
            &doc.definitions[0],
            ExecutableDefinitionExt::OperationDefinition(op)
                if op.description.as_ref().is_some_and(|d| d.value == "Fetch Foo")
        ));

        // Ordinary comments inside definitions must not trigger multi-line `#import` errors.
        for source in [
            "query Q {\n  shipment(country:\n    # import country it came from\n    \"JP\"\n  )\n}",
            "query Q(\n  # import country it ships from\n  \"ISO code\"\n  $c: String\n) { foo(c: $c) }",
        ] {
            let doc = parse_operation_document(source, 0).unwrap();
            assert_eq!(doc.definitions.len(), 1, "{source}");
        }

        // Ordinary comments resembling `#import` in SDL must remain valid.
        for source in [
            "type Shipment {\n  # import country it came from\n  \"The origin\"\n  origin: String\n}",
            "type Q { a: Int }\n# import the user from \"legacy\n# system\"",
        ] {
            let sdl = parse_type_system_document(source, 0).unwrap();
            assert_eq!(sdl.definitions.len(), 1, "{source}");
        }
    }

    #[test]
    fn misplaced_imports() {
        let import = "#import Foo from \"./foo.graphql\"";
        let message = "`#import` can only be used in the top level of an operation document";
        let source = format!("{{\n  {import} # comment\n  a\n}}");
        check(
            &source,
            parse_operation_document(&source, 0),
            import,
            message,
        );
        for source in [import.to_owned(), format!("{import}\nscalar A")] {
            check(
                &source,
                parse_type_system_document(&source, 0),
                import,
                message,
            );
        }
    }
}
