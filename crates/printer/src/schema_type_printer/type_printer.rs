use std::borrow::Borrow;

use crate::{
    ts_types::{
        ObjectField, TSType, print_object_key,
        ts_types_util::ts_union,
        type_to_ts_type::{get_ts_type_of_type_non_null, print_ts_type_of_type},
    },
    utils::interface_implementers,
};
use nitrogql_ast::{
    base::{HasPos, Ident},
    directive::Directive,
    r#type::NamedType,
    type_system::{
        EnumTypeDefinition, InputObjectTypeDefinition, InterfaceTypeDefinition,
        ObjectTypeDefinition, ScalarTypeDefinition, TypeDefinition, TypeSystemDefinition,
        UnionTypeDefinition,
    },
    value::StringValue,
};
use nitrogql_config_file::TypeTarget;
use sourcemap_writer::SourceMapWriter;

use crate::jsdoc::{
    description_with_deprecation, print_description as jsdoc_print_description,
    print_description_with_deprecation,
};

use super::{
    context::SchemaTypePrinterContext,
    error::{SchemaTypePrinterError, SchemaTypePrinterResult},
};

pub trait TypePrinter {
    fn print_type(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()>;
    fn print_representative(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()>;
}

impl TypePrinter for TypeSystemDefinition<'_> {
    fn print_type(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        match self {
            TypeSystemDefinition::SchemaDefinition(_) => Ok(()),
            TypeSystemDefinition::TypeDefinition(def) => def.print_type(context, writer),
            TypeSystemDefinition::DirectiveDefinition(_) => Ok(()),
        }
    }
    fn print_representative(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        match self {
            TypeSystemDefinition::SchemaDefinition(_) => Ok(()),
            TypeSystemDefinition::TypeDefinition(def) => def.print_representative(context, writer),
            TypeSystemDefinition::DirectiveDefinition(_) => Ok(()),
        }
    }
}

impl TypePrinter for TypeDefinition<'_> {
    fn print_type(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        match self {
            TypeDefinition::Scalar(def) => def.print_type(context, writer),
            TypeDefinition::Object(def) => def.print_type(context, writer),
            TypeDefinition::Interface(def) => def.print_type(context, writer),
            TypeDefinition::Union(def) => def.print_type(context, writer),
            TypeDefinition::Enum(def) => def.print_type(context, writer),
            TypeDefinition::InputObject(def) => def.print_type(context, writer),
        }
    }
    fn print_representative(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        match self {
            TypeDefinition::Scalar(def) => def.print_representative(context, writer),
            TypeDefinition::Object(def) => def.print_representative(context, writer),
            TypeDefinition::Interface(def) => def.print_representative(context, writer),
            TypeDefinition::Union(def) => def.print_representative(context, writer),
            TypeDefinition::Enum(def) => def.print_representative(context, writer),
            TypeDefinition::InputObject(def) => def.print_representative(context, writer),
        }
    }
}

impl TypePrinter for ScalarTypeDefinition<'_> {
    fn print_type(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        let scalar_ts_type = context.scalar_types.get(self.name.name);
        let Some(scalar_type_str) = scalar_ts_type else {
            return Err(SchemaTypePrinterError::ScalarTypeNotProvided {
                position: self.position,
                name: self.name.to_string(),
            });
        };

        print_description(&self.description, writer);
        let local_name = context
            .local_type_names
            .get(self.name.name)
            .expect("Local type name not generated");

        export_type(
            writer,
            &self.scalar_keyword,
            &self.name,
            local_name,
            |writer| {
                writer.write(scalar_type_str.get_type(context.type_target));
            },
        );
        Ok(())
    }
    fn print_representative(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        let local_name = context
            .local_type_names
            .get(self.name.name)
            .expect("Local type name not generated");
        export_representative(
            writer,
            &self.scalar_keyword,
            &self.name,
            local_name,
            TypeTarget::OperationOutput,
        );
        Ok(())
    }
}

impl TypePrinter for ObjectTypeDefinition<'_> {
    fn print_type(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        if context.type_target.is_input() {
            // Object type is not used as input type.
            return Ok(());
        }
        print_description(&self.description, writer);
        let local_name = context
            .local_type_names
            .get(self.name.name)
            .expect("Local type name not generated");

        export_type(
            writer,
            &self.type_keyword,
            &self.name,
            local_name,
            |writer| {
                writer.write("{\n");
                writer.indent();
                writer.write("__typename: \"");
                writer.write(self.name.name);
                writer.write("\";\n");
                for field in &self.fields {
                    print_field_description(&field.description, &field.directives, writer);
                    print_object_key(field.name.name, &field.name, writer);
                    writer.write(": ");
                    print_ts_type_of_type(&field.r#type, false, &local_name_of(context), writer);
                    writer.write(";\n");
                }
                writer.dedent();
                writer.write("}");
            },
        );
        Ok(())
    }
    fn print_representative(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        let local_name = context
            .local_type_names
            .get(self.name.name)
            .expect("Local type name not generated");
        export_representative(
            writer,
            &self.type_keyword,
            &self.name,
            local_name,
            TypeTarget::OperationOutput,
        );
        Ok(())
    }
}

impl TypePrinter for InterfaceTypeDefinition<'_> {
    fn print_type(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        if context.type_target.is_input() {
            // Interface is not used as input type.
            return Ok(());
        }
        print_description(&self.description, writer);
        let local_name = context
            .local_type_names
            .get(self.name.name)
            .expect("Local type name not generated");
        export_type(
            writer,
            &self.interface_keyword,
            &self.name,
            local_name,
            |writer| {
                // In generated type definitions, an interface is expressed as a union of all possible concrete types.
                print_union(
                    interface_implementers(context.schema, self.name.name),
                    writer,
                    |obj, writer| writer.write(obj.name.inner_ref().borrow()),
                );
            },
        );
        Ok(())
    }
    fn print_representative(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        let local_name = context
            .local_type_names
            .get(self.name.name)
            .expect("Local type name not generated");
        export_representative(
            writer,
            &self.interface_keyword,
            &self.name,
            local_name,
            TypeTarget::OperationOutput,
        );
        Ok(())
    }
}

impl TypePrinter for UnionTypeDefinition<'_> {
    fn print_type(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        if context.type_target.is_input() {
            // Union is not used as input type.
            return Ok(());
        }
        print_description(&self.description, writer);
        let local_name = context
            .local_type_names
            .get(self.name.name)
            .expect("Local type name not generated");
        export_type(
            writer,
            &self.union_keyword,
            &self.name,
            local_name,
            |writer| {
                print_union(&self.members, writer, |member, writer| {
                    writer.write_for(member.name, member)
                });
            },
        );
        Ok(())
    }
    fn print_representative(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        let local_name = context
            .local_type_names
            .get(self.name.name)
            .expect("Local type name not generated");
        export_representative(
            writer,
            &self.union_keyword,
            &self.name,
            local_name,
            TypeTarget::OperationOutput,
        );
        Ok(())
    }
}

impl TypePrinter for EnumTypeDefinition<'_> {
    fn print_type(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        print_description(&self.description, writer);
        let local_name = context
            .local_type_names
            .get(self.name.name)
            .expect("Local type name not generated");
        export_type(
            writer,
            &self.enum_keyword,
            &self.name,
            local_name,
            |writer| {
                print_union(&self.values, writer, |value, writer| {
                    writer.write("\"");
                    writer.write(value.name.name);
                    writer.write("\"");
                });
            },
        );
        Ok(())
    }
    fn print_representative(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        let local_name = context
            .local_type_names
            .get(self.name.name)
            .expect("Local type name not generated");
        export_representative(
            writer,
            &self.enum_keyword,
            &self.name,
            local_name,
            TypeTarget::OperationOutput,
        );
        if context.options.emit_schema_runtime {
            writer.write_for("export const ", &self.enum_keyword);
            writer.write_for(self.name.name, &self.name);
            writer.write(" = {\n");
            writer.indent();
            for value in &self.values {
                writer.write_for(value.name.name, &value.name);
                writer.write(": \"");
                writer.write_for(value.name.name, &value.name);
                writer.write("\",\n");
            }
            writer.dedent();
            writer.write("} as const;\n")
        }
        Ok(())
    }
}

impl TypePrinter for InputObjectTypeDefinition<'_> {
    fn print_type(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        if context.type_target.is_output() {
            // Input object is not used as output type.
            return Ok(());
        }
        print_description(&self.description, writer);
        let local_name = context
            .local_type_names
            .get(self.name.name)
            .expect("Local type name not generated");
        let is_one_of = self.directives.iter().any(|d| d.name.name == "oneOf");
        export_type(
            writer,
            &self.input_keyword,
            &self.name,
            local_name,
            |writer| {
                if is_one_of {
                    one_of_input_type(self, context).print_type(writer);
                } else {
                    print_input_fields(self, context, writer);
                }
            },
        );
        Ok(())
    }
    fn print_representative(
        &self,
        context: &SchemaTypePrinterContext,
        writer: &mut impl SourceMapWriter,
    ) -> SchemaTypePrinterResult<()> {
        let local_name = context
            .local_type_names
            .get(self.name.name)
            .expect("Local type name not generated");
        export_representative(
            writer,
            &self.input_keyword,
            &self.name,
            local_name,
            TypeTarget::ResolverInput,
        );
        Ok(())
    }
}

/// Prints object type of given input object.
fn print_input_fields(
    def: &InputObjectTypeDefinition,
    context: &SchemaTypePrinterContext,
    writer: &mut impl SourceMapWriter,
) {
    if def.fields.is_empty() {
        writer.write("{}");
        return;
    }
    writer.write("{\n");
    writer.indent();
    for field in &def.fields {
        let is_optional =
            context.options.input_nullable_field_is_optional && !field.r#type.is_nonnull();
        print_field_description(&field.description, &field.directives, writer);
        writer.write("readonly ");
        print_object_key(field.name.name, &field.name, writer);
        writer.write(if is_optional { "?: " } else { ": " });
        print_ts_type_of_type(&field.r#type, true, &local_name_of(context), writer);
        if is_optional {
            writer.write(" | undefined");
        }
        writer.write(";\n");
    }
    writer.dedent();
    writer.write("}");
}

/// Type of a @oneOf input object, which is a union of single-field object types.
fn one_of_input_type(
    def: &InputObjectTypeDefinition,
    context: &SchemaTypePrinterContext,
) -> TSType {
    let local_name_of = local_name_of(context);
    ts_union((0..def.fields.len()).map(|selected_index| {
        TSType::Object(
            def.fields
                .iter()
                .enumerate()
                .map(|(index, field)| {
                    if index != selected_index {
                        return ObjectField {
                            key: (&field.name).into(),
                            r#type: TSType::Never,
                            readonly: true,
                            optional: true,
                            description: None,
                        };
                    }
                    // The selected field must be given a non-null value.
                    let ts_type = get_ts_type_of_type_non_null(&field.r#type, |name| {
                        TSType::TypeVariable(local_name_of(name).into())
                    })
                    .into_readonly();
                    ObjectField {
                        key: (&field.name).into(),
                        r#type: ts_type,
                        readonly: true,
                        optional: false,
                        description: description_with_deprecation(
                            field.description.as_ref().map(|d| d.value.as_str()),
                            deprecation_reason(&field.directives),
                        ),
                    }
                })
                .collect(),
        )
    }))
}

/// Returns a function that maps types in the schema to their local type names.
fn local_name_of<'a>(context: &'a SchemaTypePrinterContext) -> impl Fn(&NamedType) -> &'a str {
    |name| {
        context
            .local_type_names
            .get(name.name.name)
            .expect("Local type name not generated")
    }
}

/// Prints a union of given items, or `never` if there are none.
fn print_union<T, Writer: SourceMapWriter>(
    items: impl IntoIterator<Item = T>,
    writer: &mut Writer,
    print_item: impl Fn(T, &mut Writer),
) {
    let mut is_empty = true;
    for item in items {
        if !is_empty {
            writer.write(" | ");
        }
        is_empty = false;
        print_item(item, writer);
    }
    if is_empty {
        writer.write("never");
    }
}

fn export_type<Writer: SourceMapWriter>(
    writer: &mut Writer,
    type_keyword: &impl HasPos,
    schema_name: &Ident,
    local_name: &str,
    print_type: impl FnOnce(&mut Writer),
) {
    if schema_name.name == local_name {
        writer.write_for("export type ", type_keyword);
        writer.write_for(local_name, schema_name);
        writer.write(" = ");
        print_type(writer);
        writer.write(";\n");
    } else {
        writer.write_for("type ", type_keyword);
        writer.write_for(local_name, schema_name);
        writer.write(" = ");
        print_type(writer);
        writer.write(";\nexport type { ");
        writer.write(local_name);
        writer.write(" as ");
        writer.write(schema_name.name);
        writer.write("};\n");
    }
}

fn export_representative(
    writer: &mut impl SourceMapWriter,
    type_keyword: &impl HasPos,
    schema_name: &Ident,
    local_name: &str,
    target: TypeTarget,
) {
    if schema_name.name == local_name {
        writer.write_for("export type ", type_keyword);
        writer.write_for(local_name, schema_name);
        writer.write(" = ");
        writer.write(target.as_str());
        writer.write(".");
        writer.write(local_name);
        writer.write(";\n");
    } else {
        writer.write_for("type ", type_keyword);
        writer.write_for(local_name, schema_name);
        writer.write(" = ");
        writer.write(target.as_str());
        writer.write(".");
        writer.write(schema_name.name);
        writer.write(";\nexport type { ");
        writer.write(local_name);
        writer.write(" as ");
        writer.write(schema_name.name);
        writer.write(" };\n");
    }
}

fn print_description(description: &Option<StringValue>, writer: &mut impl SourceMapWriter) {
    if let Some(description) = description {
        jsdoc_print_description(description, writer);
    }
}

/// Prints description of a field, combined with the reason in its `@deprecated` directive.
fn print_field_description(
    description: &Option<StringValue>,
    directives: &[Directive],
    writer: &mut impl SourceMapWriter,
) {
    print_description_with_deprecation(
        description.as_ref().map(|d| d.value.as_str()),
        deprecation_reason(directives),
        writer,
    );
}

/// Returns the deprecation reason if there is a `@deprecated` directive.
/// This gives the same result as the conversion by `ast_to_type_system`.
fn deprecation_reason<'a>(directives: &'a [Directive]) -> Option<&'a str> {
    let deprecated = directives.iter().find(|d| d.name.name == "deprecated")?;
    let reason = deprecated
        .arguments
        .iter()
        .flatten()
        .find(|(name, _)| name.name == "reason")
        .and_then(|(_, value)| value.as_string());
    // Default value is from the spec
    Some(reason.map_or("No longer supported", |reason| &reason.value))
}
