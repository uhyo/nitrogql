use nitrogql_ast::type_system::{
    EnumTypeDefinition, EnumTypeExtension, InputObjectTypeDefinition, InputObjectTypeExtension,
    InterfaceTypeDefinition, InterfaceTypeExtension, ObjectTypeDefinition, ObjectTypeExtension,
    ScalarTypeDefinition, ScalarTypeExtension, SchemaDefinition, SchemaExtension, TypeDefinition,
    TypeExtension, TypeSystemDefinition, TypeSystemDefinitionOrExtension, TypeSystemDocument,
    TypeSystemOrExtensionDocument, UnionTypeDefinition, UnionTypeExtension,
};

use self::extension_list::{ExtensionError, ExtensionList};

mod extension_list;
mod tests;

pub fn resolve_schema_extensions(
    document: TypeSystemOrExtensionDocument,
) -> Result<TypeSystemDocument, ExtensionError> {
    let mut schema_list = ExtensionList::new("schema");
    let mut scalar_list = ExtensionList::new("scalar");
    let mut object_list = ExtensionList::new("type");
    let mut interface_list = ExtensionList::new("interface");
    let mut union_list = ExtensionList::new("union");
    let mut enum_list = ExtensionList::new("enum");
    let mut input_object_list = ExtensionList::new("input object");
    let mut directive_list = Vec::new();
    for def in document.definitions {
        match def {
            TypeSystemDefinitionOrExtension::SchemaDefinition(schema) => {
                schema_list.set_original(None, schema)?;
            }
            TypeSystemDefinitionOrExtension::TypeDefinition(def) => match def {
                TypeDefinition::Scalar(def) => {
                    scalar_list.set_original(Some(def.name.name), def)?;
                }
                TypeDefinition::Object(def) => {
                    object_list.set_original(Some(def.name.name), def)?;
                }
                TypeDefinition::Interface(def) => {
                    interface_list.set_original(Some(def.name.name), def)?;
                }
                TypeDefinition::Union(def) => {
                    union_list.set_original(Some(def.name.name), def)?;
                }
                TypeDefinition::Enum(def) => {
                    enum_list.set_original(Some(def.name.name), def)?;
                }
                TypeDefinition::InputObject(def) => {
                    input_object_list.set_original(Some(def.name.name), def)?;
                }
            },
            TypeSystemDefinitionOrExtension::DirectiveDefinition(def) => {
                directive_list.push(def);
            }
            TypeSystemDefinitionOrExtension::SchemaExtension(schema) => {
                schema_list.add_extension(None, schema);
            }
            TypeSystemDefinitionOrExtension::TypeExtension(def) => match def {
                TypeExtension::Scalar(def) => {
                    scalar_list.add_extension(Some(def.name.name), def);
                }
                TypeExtension::Object(def) => {
                    object_list.add_extension(Some(def.name.name), def);
                }
                TypeExtension::Interface(def) => {
                    interface_list.add_extension(Some(def.name.name), def);
                }
                TypeExtension::Union(def) => {
                    union_list.add_extension(Some(def.name.name), def);
                }
                TypeExtension::Enum(def) => {
                    enum_list.add_extension(Some(def.name.name), def);
                }
                TypeExtension::InputObject(def) => {
                    input_object_list.add_extension(Some(def.name.name), def);
                }
            },
        }
    }

    let schema_definitions = schema_list
        .into_original_and_extensions()?
        .into_iter()
        .map(merge_schema_definition)
        .map(TypeSystemDefinition::SchemaDefinition);
    let scalar_definitions = scalar_list
        .into_original_and_extensions()?
        .into_iter()
        .map(merge_scalar_definition)
        .map(|def| TypeSystemDefinition::TypeDefinition(TypeDefinition::Scalar(def)));
    let object_definitions = object_list
        .into_original_and_extensions()?
        .into_iter()
        .map(merge_object_type_definition)
        .map(|def| TypeSystemDefinition::TypeDefinition(TypeDefinition::Object(def)));
    let interface_definitions = interface_list
        .into_original_and_extensions()?
        .into_iter()
        .map(merge_interface_definition)
        .map(|def| TypeSystemDefinition::TypeDefinition(TypeDefinition::Interface(def)));
    let union_definitions = union_list
        .into_original_and_extensions()?
        .into_iter()
        .map(merge_union_definition)
        .map(|def| TypeSystemDefinition::TypeDefinition(TypeDefinition::Union(def)));
    let enum_definitions = enum_list
        .into_original_and_extensions()?
        .into_iter()
        .map(merge_enum_definition)
        .map(|def| TypeSystemDefinition::TypeDefinition(TypeDefinition::Enum(def)));
    let input_object_definitions = input_object_list
        .into_original_and_extensions()?
        .into_iter()
        .map(merge_input_object_definition)
        .map(|def| TypeSystemDefinition::TypeDefinition(TypeDefinition::InputObject(def)));

    let new_definitions = directive_list
        .into_iter()
        .map(TypeSystemDefinition::DirectiveDefinition)
        .chain(schema_definitions)
        .chain(scalar_definitions)
        .chain(object_definitions)
        .chain(interface_definitions)
        .chain(union_definitions)
        .chain(enum_definitions)
        .chain(input_object_definitions)
        .collect();
    Ok(TypeSystemDocument {
        definitions: new_definitions,
    })
}

fn merge_schema_definition<'a>(
    (mut original, extensions): (SchemaDefinition<'a>, Vec<SchemaExtension<'a>>),
) -> SchemaDefinition<'a> {
    for extension in extensions {
        original.directives.extend(extension.directives);
        original.definitions.extend(extension.definitions);
    }
    original
}

fn merge_scalar_definition<'a>(
    (mut original, extensions): (ScalarTypeDefinition<'a>, Vec<ScalarTypeExtension<'a>>),
) -> ScalarTypeDefinition<'a> {
    for extension in extensions {
        original.directives.extend(extension.directives);
    }
    original
}

fn merge_object_type_definition<'a>(
    (mut original, extensions): (ObjectTypeDefinition<'a>, Vec<ObjectTypeExtension<'a>>),
) -> ObjectTypeDefinition<'a> {
    for extension in extensions {
        original.implements.extend(extension.implements);
        original.fields.extend(extension.fields);
        original.directives.extend(extension.directives);
    }
    original
}

fn merge_interface_definition<'a>(
    (mut original, extensions): (InterfaceTypeDefinition<'a>, Vec<InterfaceTypeExtension<'a>>),
) -> InterfaceTypeDefinition<'a> {
    for extension in extensions {
        original.implements.extend(extension.implements);
        original.fields.extend(extension.fields);
        original.directives.extend(extension.directives);
    }
    original
}

fn merge_union_definition<'a>(
    (mut original, extensions): (UnionTypeDefinition<'a>, Vec<UnionTypeExtension<'a>>),
) -> UnionTypeDefinition<'a> {
    for extension in extensions {
        original.members.extend(extension.members);
        original.directives.extend(extension.directives);
    }
    original
}

fn merge_enum_definition<'a>(
    (mut original, extensions): (EnumTypeDefinition<'a>, Vec<EnumTypeExtension<'a>>),
) -> EnumTypeDefinition<'a> {
    for extension in extensions {
        original.values.extend(extension.values);
        original.directives.extend(extension.directives);
    }
    original
}

fn merge_input_object_definition<'a>(
    (mut original, extensions): (
        InputObjectTypeDefinition<'a>,
        Vec<InputObjectTypeExtension<'a>>,
    ),
) -> InputObjectTypeDefinition<'a> {
    for extension in extensions {
        original.fields.extend(extension.fields);
        original.directives.extend(extension.directives);
    }
    original
}
