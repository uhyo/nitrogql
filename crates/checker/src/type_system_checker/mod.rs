use std::borrow::Cow;

use graphql_type_system::Schema;
use nitrogql_ast::{
    base::{HasPos, Ident, Pos},
    type_system::{
        ArgumentsDefinition, DirectiveDefinition, EnumTypeDefinition, InputObjectTypeDefinition,
        InterfaceTypeDefinition, ObjectTypeDefinition, ScalarTypeDefinition, SchemaDefinition,
        TypeDefinition, TypeSystemDefinition, TypeSystemDocument, UnionTypeDefinition,
    },
};
use rustc_hash::FxHashSet;

use self::{
    check_directive_recursion::check_directive_recursion, interfaces::check_valid_implementation,
};

use super::{
    common::check_directives,
    error::{CheckError, CheckErrorMessage},
    types::inout_kind_of_type,
};
use nitrogql_semantics::{
    DefinitionMap, generate_definition_map, generate_definition_map_with_schema,
};

mod check_directive_recursion;
mod interfaces;
#[cfg(test)]
mod tests;

/// Checks for invalid type system definition document.
pub fn check_type_system_document(document: &TypeSystemDocument) -> Vec<CheckError> {
    check_with_definition_map(document, &generate_definition_map(document))
}

/// Same as [`check_type_system_document`], but uses a schema
/// that is already generated from the document.
pub fn check_type_system_document_with_schema<'a>(
    document: &'a TypeSystemDocument<'a>,
    schema: &'a Schema<Cow<'a, str>, Pos>,
) -> Vec<CheckError> {
    check_with_definition_map(
        document,
        &generate_definition_map_with_schema(document, schema),
    )
}

fn check_with_definition_map(
    document: &TypeSystemDocument,
    definition_map: &DefinitionMap,
) -> Vec<CheckError> {
    let mut result = vec![];

    for def in document.definitions.iter() {
        match def {
            TypeSystemDefinition::SchemaDefinition(d) => {
                check_schema(d, definition_map, &mut result);
            }
            TypeSystemDefinition::TypeDefinition(d) => match d {
                TypeDefinition::Scalar(d) => {
                    check_scalar(d, definition_map, &mut result);
                }
                TypeDefinition::Object(d) => {
                    check_object(d, definition_map, &mut result);
                }
                TypeDefinition::Interface(d) => {
                    check_interface(d, definition_map, &mut result);
                }
                TypeDefinition::Union(d) => {
                    check_union(d, definition_map, &mut result);
                }
                TypeDefinition::Enum(d) => {
                    check_enum(d, definition_map, &mut result);
                }
                TypeDefinition::InputObject(d) => {
                    check_input_object(d, definition_map, &mut result);
                }
            },
            TypeSystemDefinition::DirectiveDefinition(d) => {
                check_directive(d, definition_map, &mut result);
            }
        }
    }

    // result.append(&mut validate_scalars(
    //     &scalar_definitions[..],
    //     &directive_by_name,
    // ));

    result
}

fn check_schema(d: &SchemaDefinition, definitions: &DefinitionMap, result: &mut Vec<CheckError>) {
    check_directives(
        &definitions.type_system,
        None,
        &d.directives,
        "SCHEMA",
        result,
    );
}

fn check_directive(
    d: &DirectiveDefinition,
    definitions: &DefinitionMap,
    result: &mut Vec<CheckError>,
) {
    check_directive_recursion(definitions, d, result);

    if name_starts_with_unscounsco(&d.name) {
        result.push(CheckErrorMessage::UnscoUnsco.with_pos(*d.name.position()));
    }
    if let Some(ref arg) = d.arguments {
        check_arguments_definition(arg, definitions, result);
    }
}

fn check_scalar(
    scalar: &ScalarTypeDefinition,
    definition_map: &DefinitionMap,
    result: &mut Vec<CheckError>,
) {
    if name_starts_with_unscounsco(&scalar.name) {
        result.push(CheckErrorMessage::UnscoUnsco.with_pos(scalar.name.position))
    }
    check_directives(
        &definition_map.type_system,
        None,
        &scalar.directives,
        "SCALAR",
        result,
    );
}

fn check_object(
    object: &ObjectTypeDefinition,
    definitions: &DefinitionMap,
    result: &mut Vec<CheckError>,
) {
    if name_starts_with_unscounsco(&object.name) {
        result.push(CheckErrorMessage::UnscoUnsco.with_pos(*object.name.position()));
    }
    check_directives(
        &definitions.type_system,
        None,
        &object.directives,
        "OBJECT",
        result,
    );
    // Valid syntax, as fields may be added by extensions, which are already merged here.
    if object.fields.is_empty() {
        result.push(
            CheckErrorMessage::TypeWithoutFields {
                name: object.name.to_string(),
            }
            .with_pos(*object.name.position()),
        );
    }

    let mut seen_fields = FxHashSet::default();
    for f in object.fields.iter() {
        if !seen_fields.insert(f.name.name) {
            result.push(
                CheckErrorMessage::DuplicatedName {
                    name: f.name.to_string(),
                }
                .with_pos(*f.name.position()),
            );
        }
        if name_starts_with_unscounsco(&f.name) {
            result.push(CheckErrorMessage::UnscoUnsco.with_pos(*f.name.position()));
        }

        check_directives(
            &definitions.type_system,
            None,
            &f.directives,
            "FIELD_DEFINITION",
            result,
        );

        match inout_kind_of_type(
            &definitions.type_system,
            f.r#type.unwrapped_type().name.name,
        )
        .map(|k| k.is_output_type())
        {
            Some(true) => {}
            Some(false) => {
                result.push(
                    CheckErrorMessage::NoInputType {
                        name: f.r#type.unwrapped_type().name.to_string(),
                    }
                    .with_pos(*f.r#type.position()),
                );
            }
            None => {
                result.push(
                    CheckErrorMessage::UnknownType {
                        name: f.r#type.unwrapped_type().name.to_string(),
                    }
                    .with_pos(*f.r#type.position()),
                );
            }
        }
        if let Some(ref arg) = f.arguments {
            check_arguments_definition(arg, definitions, result)
        }
    }
    for interface in object.implements.iter() {
        let Some(interface_def) = definitions.types.get(interface.name) else {
            result.push(
                CheckErrorMessage::UnknownType {
                    name: interface.name.to_owned(),
                }
                .with_pos(*interface.position()),
            );
            continue;
        };
        let TypeDefinition::Interface(def) = interface_def else {
            result.push(
                CheckErrorMessage::NotInterface {
                    name: interface.name.to_owned(),
                }
                .with_pos(*interface.position()),
            );
            continue;
        };
        check_valid_implementation(
            definitions,
            &object.name,
            &object.fields,
            &object.implements,
            def,
            result,
        );
    }
}

fn check_interface(
    interface: &InterfaceTypeDefinition,
    definitions: &DefinitionMap,
    result: &mut Vec<CheckError>,
) {
    if name_starts_with_unscounsco(&interface.name) {
        result.push(CheckErrorMessage::UnscoUnsco.with_pos(*interface.name.position()));
    }
    check_directives(
        &definitions.type_system,
        None,
        &interface.directives,
        "INTERFACE",
        result,
    );

    let mut seen_fields = FxHashSet::default();
    for f in interface.fields.iter() {
        if !seen_fields.insert(f.name.name) {
            result.push(
                CheckErrorMessage::DuplicatedName {
                    name: f.name.to_string(),
                }
                .with_pos(*f.name.position()),
            );
        }
        if name_starts_with_unscounsco(&f.name) {
            result.push(CheckErrorMessage::UnscoUnsco.with_pos(*f.name.position()));
        }

        check_directives(
            &definitions.type_system,
            None,
            &f.directives,
            "FIELD",
            result,
        );

        if inout_kind_of_type(
            &definitions.type_system,
            f.r#type.unwrapped_type().name.name,
        )
        .is_some_and(|k| !k.is_output_type())
        {
            result.push(
                CheckErrorMessage::NoInputType {
                    name: f.r#type.unwrapped_type().name.to_string(),
                }
                .with_pos(*f.r#type.position()),
            );
        }
        if let Some(ref arg) = f.arguments {
            check_arguments_definition(arg, definitions, result)
        }
    }
    for other_interface in interface.implements.iter() {
        if interface.name.name == other_interface.name {
            result.push(CheckErrorMessage::NoImplementSelf.with_pos(other_interface.position));
            continue;
        }
        let Some(interface_def) = definitions.types.get(other_interface.name) else {
            result.push(
                CheckErrorMessage::UnknownType {
                    name: other_interface.name.to_owned(),
                }
                .with_pos(*other_interface.position()),
            );
            continue;
        };
        let TypeDefinition::Interface(def) = interface_def else {
            result.push(
                CheckErrorMessage::NotInterface {
                    name: other_interface.name.to_owned(),
                }
                .with_pos(*other_interface.position()),
            );
            continue;
        };
        check_valid_implementation(
            definitions,
            &interface.name,
            &interface.fields,
            &interface.implements,
            def,
            result,
        );
    }
}

fn check_union(
    union: &UnionTypeDefinition,
    definitions: &DefinitionMap,
    result: &mut Vec<CheckError>,
) {
    if name_starts_with_unscounsco(&union.name) {
        result.push(CheckErrorMessage::UnscoUnsco.with_pos(*union.name.position()));
    }
    check_directives(
        &definitions.type_system,
        None,
        &union.directives,
        "UNION",
        result,
    );
    // Valid syntax, as members may be added by extensions, which are already merged here.
    if union.members.is_empty() {
        result.push(
            CheckErrorMessage::UnionWithoutMembers {
                name: union.name.to_string(),
            }
            .with_pos(*union.name.position()),
        );
    }

    let mut seen_members = FxHashSet::default();
    for member in union.members.iter() {
        if !seen_members.insert(member.name) {
            result.push(
                CheckErrorMessage::DuplicatedName {
                    name: member.name.to_owned(),
                }
                .with_pos(member.position),
            );
        }
        // The member types of a Union type must all be Object base types;
        let member_type_def = definitions.types.get(member.name);
        match member_type_def {
            None => {
                result.push(
                    CheckErrorMessage::UnknownType {
                        name: member.name.to_owned(),
                    }
                    .with_pos(member.position),
                );
            }
            Some(member_type_def) => {
                if !matches!(member_type_def, TypeDefinition::Object(_)) {
                    result.push(
                        CheckErrorMessage::NonObjectTypeUnionMember {
                            member_name: member.name.to_owned(),
                        }
                        .with_pos(member.position),
                    );
                }
            }
        }
    }
}

fn check_enum(
    enum_def: &EnumTypeDefinition,
    definitions: &DefinitionMap,
    result: &mut Vec<CheckError>,
) {
    if name_starts_with_unscounsco(&enum_def.name) {
        result.push(CheckErrorMessage::UnscoUnsco.with_pos(*enum_def.name.position()));
    }
    check_directives(
        &definitions.type_system,
        None,
        &enum_def.directives,
        "ENUM",
        result,
    );

    let mut seen_values = FxHashSet::default();
    for v in enum_def.values.iter() {
        if !seen_values.insert(v.name.name) {
            result.push(
                CheckErrorMessage::DuplicatedName {
                    name: v.name.to_string(),
                }
                .with_pos(v.name.position),
            );
        }
        check_directives(
            &definitions.type_system,
            None,
            &v.directives,
            "ENUM_VALUE",
            result,
        )
    }
}

fn check_input_object(
    input: &InputObjectTypeDefinition,
    definitions: &DefinitionMap,
    result: &mut Vec<CheckError>,
) {
    if name_starts_with_unscounsco(&input.name) {
        result.push(CheckErrorMessage::UnscoUnsco.with_pos(*input.name.position()));
    }
    check_directives(
        &definitions.type_system,
        None,
        &input.directives,
        "INPUT_OBJECT",
        result,
    );

    let is_one_of = input.directives.iter().any(|d| d.name.name == "oneOf");
    let mut seen_fields = FxHashSet::default();
    for f in input.fields.iter() {
        if !seen_fields.insert(f.name.name) {
            result.push(
                CheckErrorMessage::DuplicatedName {
                    name: f.name.to_string(),
                }
                .with_pos(f.name.position),
            )
        }
        if name_starts_with_unscounsco(&f.name) {
            result.push(CheckErrorMessage::UnscoUnsco.with_pos(f.name.position));
        }
        check_directives(
            &definitions.type_system,
            None,
            &f.directives,
            "INPUT_FIELD_DEFINITION",
            result,
        );

        let type_is_not_input_type = inout_kind_of_type(
            &definitions.type_system,
            f.r#type.unwrapped_type().name.name,
        )
        .map(|k| !k.is_input_type());
        match type_is_not_input_type {
            None => {
                result.push(
                    CheckErrorMessage::UnknownType {
                        name: f.r#type.unwrapped_type().name.to_string(),
                    }
                    .with_pos(*f.r#type.position()),
                );
            }
            Some(true) => {
                result.push(
                    CheckErrorMessage::NoOutputType {
                        name: f.r#type.unwrapped_type().name.to_string(),
                    }
                    .with_pos(*f.r#type.position()),
                );
            }
            Some(false) => {}
        }

        if is_one_of {
            if f.r#type.is_nonnull() {
                result
                    .push(CheckErrorMessage::OneOfFieldNotNullable.with_pos(*f.r#type.position()));
            }
            if let Some(ref default_value) = f.default_value {
                result.push(
                    CheckErrorMessage::OneOfFieldWithDefaultValue
                        .with_pos(*default_value.position()),
                );
            }
        }
    }
}

fn check_arguments_definition(
    def: &ArgumentsDefinition,
    definitions: &DefinitionMap,
    result: &mut Vec<CheckError>,
) {
    let mut argument_names = vec![];
    for v in def.input_values.iter() {
        if name_starts_with_unscounsco(&v.name) {
            result.push(CheckErrorMessage::UnscoUnsco.with_pos(*v.name.position()));
        }
        if argument_names.contains(&v.name.name) {
            result.push(
                CheckErrorMessage::DuplicatedName {
                    name: v.name.to_string(),
                }
                .with_pos(v.name.position),
            );
        } else {
            argument_names.push(v.name.name);
        }

        match inout_kind_of_type(
            &definitions.type_system,
            v.r#type.unwrapped_type().name.name,
        ) {
            None => {
                result.push(
                    CheckErrorMessage::UnknownType {
                        name: v.r#type.unwrapped_type().name.to_string(),
                    }
                    .with_pos(*v.r#type.position()),
                );
            }
            Some(k) if !k.is_input_type() => {
                result.push(
                    CheckErrorMessage::NoOutputType {
                        name: v.r#type.unwrapped_type().name.to_string(),
                    }
                    .with_pos(*v.r#type.position()),
                );
            }
            Some(_) => {}
        }

        check_directives(
            &definitions.type_system,
            None,
            &v.directives,
            "ARGUMENT_DEFINITION",
            result,
        )
    }
}

fn name_starts_with_unscounsco(name: &Ident) -> bool {
    name.name.starts_with("__")
}
