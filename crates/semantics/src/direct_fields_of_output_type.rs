use std::borrow::Cow;

use graphql_type_system::{Field, NamedType, Node, NonNullType, Text, Type, TypeDefinition};
use nitrogql_ast::base::Pos;

const TYPENAME_META_FIELD: &str = "__typename";

fn get_typename_meta_field<'a, S: From<&'a str>, D: Default>() -> Field<S, D> {
    Field {
        description: None,
        name: Node::from(TYPENAME_META_FIELD, D::default()),
        arguments: vec![],
        r#type: Type::NonNull(Box::new(NonNullType::from(Type::Named(NamedType::from(
            Node::from("String", D::default()),
        ))))),
        deprecation: None,
    }
}

/// Returns whether given type is an output type that has fields to select,
/// including `__typename`.
pub fn is_composite_output_type<S, OriginalNode>(ty: &TypeDefinition<S, OriginalNode>) -> bool {
    match ty {
        TypeDefinition::Object(_) | TypeDefinition::Interface(_) | TypeDefinition::Union(_) => true,
        TypeDefinition::Scalar(_) | TypeDefinition::Enum(_) | TypeDefinition::InputObject(_) => {
            false
        }
    }
}

/// Finds a field of given name among the fields returned by [`direct_fields_of_output_type`],
/// without collecting them.
pub fn find_field_of_output_type<'a, 'b, S: Text<'a>>(
    ty: &'b TypeDefinition<S, Pos>,
    field_name: &str,
) -> Option<Cow<'b, Field<S, Pos>>> {
    let fields = match ty {
        TypeDefinition::Object(obj) => &obj.fields[..],
        TypeDefinition::Interface(obj) => &obj.fields[..],
        TypeDefinition::Union(_) => &[],
        TypeDefinition::Scalar(_) | TypeDefinition::Enum(_) | TypeDefinition::InputObject(_) => {
            return None;
        }
    };
    fields
        .iter()
        .find(|field| field.name.inner_ref().borrow() == field_name)
        .map(Cow::Borrowed)
        .or_else(|| {
            (field_name == TYPENAME_META_FIELD).then(|| Cow::Owned(get_typename_meta_field()))
        })
}

pub fn direct_fields_of_output_type<'a, 'b, S: From<&'a str> + Clone>(
    ty: &'b TypeDefinition<S, Pos>,
) -> Option<Vec<Cow<'b, Field<S, Pos>>>> {
    let meta_field: Field<S, Pos> = get_typename_meta_field();
    match ty {
        TypeDefinition::Object(obj) => Some(
            obj.fields
                .iter()
                .map(Cow::Borrowed)
                .chain(vec![Cow::Owned(meta_field)])
                .collect(),
        ),
        TypeDefinition::Interface(obj) => Some(
            obj.fields
                .iter()
                .map(Cow::Borrowed)
                .chain(vec![Cow::Owned(meta_field)])
                .collect(),
        ),
        TypeDefinition::Union(_) => Some(vec![Cow::Owned(meta_field)]),
        TypeDefinition::Scalar(_) | TypeDefinition::Enum(_) | TypeDefinition::InputObject(_) => {
            None
        }
    }
}
