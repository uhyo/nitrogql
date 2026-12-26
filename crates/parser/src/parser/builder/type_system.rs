use nitrogql_ast::{
    base::Ident,
    operation::OperationType,
    type_system::{
        ArgumentsDefinition, DirectiveDefinition, EnumTypeDefinition, EnumTypeExtension,
        EnumValueDefinition, FieldDefinition, InputObjectTypeDefinition, InputObjectTypeExtension,
        InputValueDefinition, InterfaceTypeDefinition, InterfaceTypeExtension,
        ObjectTypeDefinition, ObjectTypeExtension, ScalarTypeDefinition, ScalarTypeExtension,
        SchemaDefinition, SchemaExtension, TypeDefinition, TypeExtension,
        TypeSystemDefinitionOrExtension, TypeSystemOrExtensionDocument, UnionTypeDefinition,
        UnionTypeExtension,
    },
    value::Value,
};
use oxc_graphql_parser::ast as raw;

use super::{Builder, Result, operation::operation_type};

/// <https://spec.graphql.org/draft/#DirectiveLocation>
const DIRECTIVE_LOCATIONS: [&str; 19] = [
    "QUERY",
    "MUTATION",
    "SUBSCRIPTION",
    "FIELD",
    "FRAGMENT_DEFINITION",
    "FRAGMENT_SPREAD",
    "INLINE_FRAGMENT",
    "VARIABLE_DEFINITION",
    "SCHEMA",
    "SCALAR",
    "OBJECT",
    "FIELD_DEFINITION",
    "ARGUMENT_DEFINITION",
    "INTERFACE",
    "UNION",
    "ENUM",
    "ENUM_VALUE",
    "INPUT_OBJECT",
    "INPUT_FIELD_DEFINITION",
];

impl<'a> Builder<'a> {
    pub fn type_system_document(
        &self,
        document: &raw::Document,
    ) -> Result<TypeSystemOrExtensionDocument<'a>> {
        Ok(TypeSystemOrExtensionDocument {
            definitions: document
                .definitions
                .iter()
                .map(|definition| self.type_system_definition(definition))
                .collect::<Result<_>>()?,
        })
    }

    fn type_system_definition(
        &self,
        definition: &raw::Definition,
    ) -> Result<TypeSystemDefinitionOrExtension<'a>> {
        use TypeSystemDefinitionOrExtension as Def;
        use raw::Definition as Raw;

        // The first keyword, which is `extend` for extensions
        let keyword =
            |description: Option<&raw::StringValue>| self.keyword(definition.span(), description);
        Ok(match definition {
            Raw::Schema(def) => {
                if def.root_operations.is_empty() {
                    let message = "expected Root Operation Type Definition";
                    return Err(self.error(def.span, message));
                }
                Def::SchemaDefinition(SchemaDefinition {
                    description: self.description(def.description.as_deref()),
                    position: self.pos(def.span),
                    directives: self.directives(def.directives)?,
                    definitions: self.root_operations(def.root_operations),
                })
            }
            Raw::SchemaExtension(def) => {
                // The parser accepts `{}` after directives, which end with a name or `)`.
                if def.root_operations.is_empty() && self.text(def.span).ends_with('}') {
                    let message = "expected Root Operation Type Definition";
                    return Err(self.error(def.span, message));
                }
                Def::SchemaExtension(SchemaExtension {
                    position: self.pos(def.span),
                    directives: self.directives(def.directives)?,
                    definitions: self.root_operations(def.root_operations),
                })
            }
            Raw::Directive(def) => Def::DirectiveDefinition(self.directive_definition(def)?),
            Raw::ScalarType(def) => {
                let keyword = keyword(def.description.as_deref());
                Def::TypeDefinition(TypeDefinition::Scalar(ScalarTypeDefinition {
                    description: self.description(def.description.as_deref()),
                    position: keyword.position,
                    name: self.ident(def.name.span),
                    directives: self.directives(def.directives)?,
                    scalar_keyword: keyword,
                }))
            }
            Raw::ObjectType(def) => {
                let keyword = keyword(def.description.as_deref());
                Def::TypeDefinition(TypeDefinition::Object(ObjectTypeDefinition {
                    description: self.description(def.description.as_deref()),
                    position: keyword.position,
                    name: self.ident(def.name.span),
                    implements: self.implements(def.implements.as_ref()),
                    directives: self.directives(def.directives)?,
                    fields: self.fields(def.fields.as_ref())?,
                    type_keyword: keyword,
                }))
            }
            Raw::InterfaceType(def) => {
                let keyword = keyword(def.description.as_deref());
                Def::TypeDefinition(TypeDefinition::Interface(InterfaceTypeDefinition {
                    description: self.description(def.description.as_deref()),
                    position: keyword.position,
                    name: self.ident(def.name.span),
                    implements: self.implements(def.implements.as_ref()),
                    directives: self.directives(def.directives)?,
                    fields: self.fields(def.fields.as_ref())?,
                    interface_keyword: keyword,
                }))
            }
            Raw::UnionType(def) => {
                let keyword = keyword(def.description.as_deref());
                Def::TypeDefinition(TypeDefinition::Union(UnionTypeDefinition {
                    description: self.description(def.description.as_deref()),
                    position: keyword.position,
                    name: self.ident(def.name.span),
                    directives: self.directives(def.directives)?,
                    members: self.union_members(def.members.as_ref()),
                    union_keyword: keyword,
                }))
            }
            Raw::EnumType(def) => {
                let keyword = keyword(def.description.as_deref());
                Def::TypeDefinition(TypeDefinition::Enum(EnumTypeDefinition {
                    description: self.description(def.description.as_deref()),
                    position: keyword.position,
                    name: self.ident(def.name.span),
                    directives: self.directives(def.directives)?,
                    values: self.enum_values(def.values.as_ref())?,
                    enum_keyword: keyword,
                }))
            }
            Raw::InputObjectType(def) => {
                let keyword = keyword(def.description.as_deref());
                Def::TypeDefinition(TypeDefinition::InputObject(InputObjectTypeDefinition {
                    description: self.description(def.description.as_deref()),
                    position: keyword.position,
                    name: self.ident(def.name.span),
                    directives: self.directives(def.directives)?,
                    fields: self.input_fields(def.fields.as_ref())?,
                    input_keyword: keyword,
                }))
            }
            Raw::ScalarTypeExtension(def) => {
                Def::TypeExtension(TypeExtension::Scalar(ScalarTypeExtension {
                    position: keyword(None).position,
                    name: self.ident(def.name.span),
                    directives: self.directives(def.directives)?,
                }))
            }
            Raw::ObjectTypeExtension(def) => {
                Def::TypeExtension(TypeExtension::Object(ObjectTypeExtension {
                    position: keyword(None).position,
                    name: self.ident(def.name.span),
                    implements: self.implements(def.implements.as_ref()),
                    directives: self.directives(def.directives)?,
                    fields: self.fields(def.fields.as_ref())?,
                }))
            }
            Raw::InterfaceTypeExtension(def) => {
                Def::TypeExtension(TypeExtension::Interface(InterfaceTypeExtension {
                    position: keyword(None).position,
                    name: self.ident(def.name.span),
                    implements: self.implements(def.implements.as_ref()),
                    directives: self.directives(def.directives)?,
                    fields: self.fields(def.fields.as_ref())?,
                }))
            }
            Raw::UnionTypeExtension(def) => {
                Def::TypeExtension(TypeExtension::Union(UnionTypeExtension {
                    position: keyword(None).position,
                    name: self.ident(def.name.span),
                    directives: self.directives(def.directives)?,
                    members: self.union_members(def.members.as_ref()),
                }))
            }
            Raw::EnumTypeExtension(def) => {
                Def::TypeExtension(TypeExtension::Enum(EnumTypeExtension {
                    position: keyword(None).position,
                    name: self.ident(def.name.span),
                    directives: self.directives(def.directives)?,
                    values: self.enum_values(def.values.as_ref())?,
                }))
            }
            Raw::InputObjectTypeExtension(def) => {
                Def::TypeExtension(TypeExtension::InputObject(InputObjectTypeExtension {
                    position: keyword(None).position,
                    name: self.ident(def.name.span),
                    directives: self.directives(def.directives)?,
                    fields: self.input_fields(def.fields.as_ref())?,
                }))
            }
            Raw::DirectiveExtension(def) => {
                return Err(self.error(def.span, "extending a directive is not supported"));
            }
            Raw::Operation(_) | Raw::Fragment(_) => {
                let message = "expected a type system definition or extension";
                return Err(self.error(definition.span(), message));
            }
        })
    }

    fn directive_definition(
        &self,
        def: &raw::DirectiveDefinition,
    ) -> Result<DirectiveDefinition<'a>> {
        // Our AST does not have them.
        if let Some(directive) = def.directives.first() {
            let message = "directives on a directive definition are not supported";
            return Err(self.error(directive.span, message));
        }
        let keyword = self.keyword(def.span, def.description.as_deref());
        Ok(DirectiveDefinition {
            description: self.description(def.description.as_deref()),
            position: keyword.position,
            name: self.ident(def.name.span),
            arguments: self.arguments_definition(def.arguments.as_ref())?,
            repeatable: def.repeatable.then(|| {
                let before = def.arguments.as_ref().map_or(def.name.span, |a| a.span);
                self.token_at(before.end)
            }),
            locations: def
                .locations
                .iter()
                .map(|location| {
                    let location = self.ident(location.span);
                    if DIRECTIVE_LOCATIONS.contains(&location.name) {
                        Ok(location)
                    } else {
                        Err(super::ParseError {
                            position: location.position,
                            message: "expected valid Directive Location".to_owned(),
                        })
                    }
                })
                .collect::<Result<_>>()?,
            directive_keyword: keyword,
        })
    }

    fn root_operations(
        &self,
        definitions: &[raw::RootOperationTypeDefinition],
    ) -> Vec<(OperationType, Ident<'a>)> {
        definitions
            .iter()
            .map(|def| {
                (
                    operation_type(def.operation_type),
                    self.ident(def.named_type.name.span),
                )
            })
            .collect()
    }

    fn implements(&self, implements: Option<&raw::ImplementsInterfaces>) -> Vec<Ident<'a>> {
        implements.map_or(vec![], |implements| self.named_types(implements.interfaces))
    }

    fn union_members(&self, members: Option<&raw::UnionMemberTypes>) -> Vec<Ident<'a>> {
        members.map_or(vec![], |members| self.named_types(members.members))
    }

    fn fields(&self, fields: Option<&raw::FieldsDefinition>) -> Result<Vec<FieldDefinition<'a>>> {
        fields
            .iter()
            .flat_map(|fields| fields.fields)
            .map(|field| {
                Ok(FieldDefinition {
                    description: self.description(field.description.as_deref()),
                    name: self.ident(field.name.span),
                    arguments: self.arguments_definition(field.arguments.as_ref())?,
                    r#type: self.type_of(field.span, field.ty.as_ref())?,
                    directives: self.directives(field.directives)?,
                })
            })
            .collect()
    }

    fn enum_values(
        &self,
        values: Option<&raw::EnumValuesDefinition>,
    ) -> Result<Vec<EnumValueDefinition<'a>>> {
        values
            .iter()
            .flat_map(|values| values.values)
            .map(|value| {
                Ok(EnumValueDefinition {
                    description: self.description(value.description.as_deref()),
                    name: self.ident(value.value.name.span),
                    directives: self.directives(value.directives)?,
                })
            })
            .collect()
    }

    fn input_fields(
        &self,
        fields: Option<&raw::InputFieldsDefinition>,
    ) -> Result<Vec<InputValueDefinition<'a>>> {
        fields.map_or(Ok(vec![]), |fields| self.input_values(fields.fields))
    }

    fn arguments_definition(
        &self,
        arguments: Option<&raw::ArgumentsDefinition>,
    ) -> Result<Option<ArgumentsDefinition<'a>>> {
        let Some(arguments) = arguments else {
            return Ok(None);
        };
        // The parser accepts `()`.
        if arguments.items.is_empty() {
            return Err(self.error(arguments.span, "expected an Argument Definition"));
        }
        Ok(Some(ArgumentsDefinition {
            input_values: self.input_values(arguments.items)?,
        }))
    }

    fn input_values(
        &self,
        definitions: &[raw::InputValueDefinition],
    ) -> Result<Vec<InputValueDefinition<'a>>> {
        definitions
            .iter()
            .map(|def| {
                let name = self.ident(def.name.span);
                Ok(InputValueDefinition {
                    description: self.description(def.description.as_deref()),
                    position: name.position,
                    name,
                    r#type: self.type_of(def.span, def.ty.as_ref())?,
                    default_value: self.default_value(def.default_value.as_ref())?,
                    directives: self.directives(def.directives)?,
                })
            })
            .collect()
    }

    pub fn default_value(&self, value: Option<&raw::DefaultValue>) -> Result<Option<Value<'a>>> {
        value.map(|value| self.value(&value.value)).transpose()
    }
}
