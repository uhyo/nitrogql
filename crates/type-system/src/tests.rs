use crate::{
    Field, InterfaceDefinition, NamedType, Node, ObjectDefinition, OriginalNodeRef, Schema,
    SchemaBuilder, Type, TypeDefinition,
};

fn node<T>(inner: T) -> Node<T, usize> {
    Node::from(inner, 0)
}

/// Creates a field whose original node is `id`.
fn field(name: String, id: usize) -> Field<String, usize> {
    Field {
        name: Node::from(name, id),
        description: None,
        r#type: Type::Named(NamedType::from(node("Int".to_owned()))),
        arguments: vec![],
        deprecation: None,
    }
}

fn object(name: &str, interfaces: &[&str], fields: Vec<Field<String, usize>>) -> Definition {
    TypeDefinition::Object(ObjectDefinition {
        name: node(name.to_owned()),
        description: None,
        fields,
        interfaces: interfaces.iter().map(|i| node((*i).to_owned())).collect(),
    })
}

fn interface(name: &str, interfaces: &[&str], fields: Vec<Field<String, usize>>) -> Definition {
    TypeDefinition::Interface(InterfaceDefinition {
        name: node(name.to_owned()),
        description: None,
        fields,
        interfaces: interfaces.iter().map(|i| node((*i).to_owned())).collect(),
    })
}

type Definition = TypeDefinition<String, usize>;

fn schema(definitions: Vec<Definition>) -> Schema<String, usize> {
    let mut builder = SchemaBuilder::with_capacity(definitions.len(), 0);
    for def in definitions {
        builder.insert_type(def.name().clone(), node(def));
    }
    builder.into()
}

/// Returns `count` fields named `f0`, `f1`, ... and then another `f0`.
fn fields_with_duplicate(count: usize) -> Vec<Field<String, usize>> {
    (0..count)
        .map(|idx| field(format!("f{idx}"), idx))
        .chain([field("f0".to_owned(), count)])
        .collect()
}

fn implementers(schema: &Schema<String, usize>, name: &str) -> Vec<String> {
    schema
        .interface_implementers(name)
        .map(|def| def.name.to_string())
        .collect()
}

#[test]
fn find_field() {
    // around the number of fields from which the index is used
    for count in [1, 15, 16, 17, 100] {
        let schema = schema(vec![
            object("Object", &[], fields_with_duplicate(count)),
            interface("Interface", &[], fields_with_duplicate(count)),
        ]);
        for schema in [schema.map_str(|str| str.clone()), schema] {
            for type_name in ["Object", "Interface"] {
                for idx in 0..count {
                    let field = schema.find_field(type_name, &format!("f{idx}")).unwrap();
                    // The first one is found if there are duplicates
                    assert_eq!(*field.original_node_ref(), idx);
                }
                assert!(schema.find_field(type_name, "unknown").is_none());
            }
            assert!(schema.find_field("Unknown", "f0").is_none());
        }
    }
}

#[test]
fn interface_implementers() {
    let schema = schema(vec![
        object("C", &["Node", "Other", "Node"], vec![]),
        interface("Other", &["Node"], vec![]),
        object("A", &["Node"], vec![]),
        interface("Node", &[], vec![]),
        object("D", &[], vec![]),
        object("B", &["Other"], vec![]),
    ]);
    assert_eq!(implementers(&schema, "Node"), ["C", "A"]);
    assert_eq!(implementers(&schema, "Other"), ["C", "B"]);
    assert!(implementers(&schema, "Unknown").is_empty());

    let mapped = schema.map_str(|str| str.to_lowercase());
    assert_eq!(implementers(&mapped, "node"), ["c", "a"]);
}

#[test]
fn first_definition_is_kept() {
    let schema = schema(vec![
        object("A", &["Node"], vec![field("first".to_owned(), 0)]),
        object("B", &["Node"], vec![]),
        object("A", &[], vec![field("second".to_owned(), 0)]),
    ]);
    let names: Vec<_> = schema.iter_types().map(|(name, _)| &name[..]).collect();
    assert_eq!(names, ["A", "B"]);
    assert_eq!(implementers(&schema, "Node"), ["A", "B"]);
    assert!(schema.find_field("A", "first").is_some());
    assert!(schema.find_field("A", "second").is_none());
}

#[test]
fn map_str_preserves_index_when_names_collide() {
    let mut fields: Vec<_> = (0..17).map(|idx| field(format!("f{idx}"), idx)).collect();
    fields.push(field("F0".to_owned(), 17));
    let schema = schema(vec![
        interface("I", &[], vec![]),
        interface("J", &[], vec![]),
        object("A", &["I", "J", "i"], fields),
        object("B", &["i"], vec![]),
    ]);
    let mapped = schema.map_str(|str| str.to_lowercase());
    assert_eq!(implementers(&mapped, "i"), ["a", "b"]);
    assert_eq!(implementers(&mapped, "j"), ["a"]);
    let found = mapped.find_field("a", "f0").unwrap();
    assert_eq!(*found.original_node_ref(), 0);
}
