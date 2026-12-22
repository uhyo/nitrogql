use json_writer::{JSONObjectWriter, JSONWriter};

use nitrogql_ast::{
    directive::Directive,
    operation::{ExecutableDefinition, FragmentDefinition, OperationDefinition, OperationDocument},
    selection_set::{Field, FragmentSpread, InlineFragment, Selection, SelectionSet},
    r#type::{NamedType, Type},
    value::{Arguments, Value},
    variable::{VariableDefinition, VariablesDefinition},
};

use super::helpers::{Argument, JSONValue, Name, Variable};

/// Value that can be printed into JSON.
pub trait JsonPrintable {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>);
}

impl JsonPrintable for OperationDocument<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        writer.value("kind", "Document");

        let mut definitions_writer = writer.array("definitions");
        for d in &self.definitions {
            d.print_json(&mut definitions_writer.object());
        }
    }
}

impl JsonPrintable for [ExecutableDefinitionRef<'_>] {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        writer.value("kind", "Document");

        let mut definitions_writer = writer.array("definitions");
        for d in self {
            d.print_json(&mut definitions_writer.object());
        }
    }
}

impl JsonPrintable for [&FragmentDefinition<'_>] {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        writer.value("kind", "Document");

        let mut definitions_writer = writer.array("definitions");
        for d in self {
            d.print_json(&mut definitions_writer.object());
        }
    }
}

impl JsonPrintable for ExecutableDefinition<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        match self {
            ExecutableDefinition::OperationDefinition(op) => {
                op.print_json(writer);
            }
            ExecutableDefinition::FragmentDefinition(fragment) => {
                fragment.print_json(writer);
            }
        }
    }
}

pub enum ExecutableDefinitionRef<'a> {
    OperationDefinition(&'a OperationDefinition<'a>),
    FragmentDefinition(&'a FragmentDefinition<'a>),
}

impl JsonPrintable for ExecutableDefinitionRef<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        match self {
            ExecutableDefinitionRef::OperationDefinition(op) => {
                op.print_json(writer);
            }
            ExecutableDefinitionRef::FragmentDefinition(fragment) => {
                fragment.print_json(writer);
            }
        }
    }
}

impl JsonPrintable for OperationDefinition<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        writer.value("kind", "OperationDefinition");
        writer.value("operation", self.operation_type.as_str());
        if let Some(name) = &self.name {
            writer.value("name", JSONValue(&Name(name.name)));
        }
        write_variable_definitions(self.variables_definition.as_ref(), writer);
        write_directives(&self.directives, writer);
        write_selection_set(&self.selection_set, writer);
    }
}

impl JsonPrintable for FragmentDefinition<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        writer.value("kind", "FragmentDefinition");
        writer.value("name", JSONValue(&Name(self.name.name)));
        Type::Named(NamedType {
            name: self.type_condition,
        })
        .print_json(&mut writer.object("typeCondition"));
        write_directives(&self.directives, writer);
        write_selection_set(&self.selection_set, writer);
    }
}

impl JsonPrintable for VariableDefinition<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        writer.value("kind", "VariableDefinition");
        writer.value("variable", JSONValue(&Variable::new(Name(self.name.name))));
        writer.value("type", JSONValue(&self.r#type));
        if let Some(ref value) = self.default_value {
            value.print_json(&mut writer.object("defaultValue"));
        }
        write_directives(&self.directives, writer);
    }
}

impl JsonPrintable for Directive<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        writer.value("kind", "Directive");
        writer.value("name", JSONValue(&Name(self.name.name)));
        write_arguments(self.arguments.as_ref(), writer);
    }
}

impl JsonPrintable for Type<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        match self {
            Type::NonNull(inner) => {
                writer.value("kind", "NonNullType");
                inner.r#type.print_json(&mut writer.object("type"));
            }
            Type::Named(inner) => {
                writer.value("kind", "NamedType");
                writer.value("name", JSONValue(&Name(inner.name.name)));
            }
            Type::List(inner) => {
                writer.value("kind", "ListType");
                inner.r#type.print_json(&mut writer.object("type"));
            }
        }
    }
}

impl JsonPrintable for Value<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        match self {
            Value::Variable(v) => {
                Variable::new(Name(v.name)).print_json(writer);
            }
            Value::BooleanValue(b) => {
                writer.value("kind", "BooleanValue");
                writer.value("value", b.value);
            }
            Value::IntValue(i) => {
                writer.value("kind", "IntValue");
                writer.value("value", i.value);
            }
            Value::FloatValue(f) => {
                writer.value("kind", "FloatValue");
                writer.value("value", f.value);
            }
            Value::StringValue(s) => {
                writer.value("kind", "StringValue");
                writer.value("value", &s.value);
            }
            Value::NullValue(_) => {
                writer.value("kind", "NullValue");
            }
            Value::ListValue(list) => {
                writer.value("kind", "ListValue");
                let mut values_writer = writer.array("values");
                for v in list.values.iter() {
                    v.print_json(&mut values_writer.object());
                }
            }
            Value::ObjectValue(obj) => {
                writer.value("kind", "ObjectValue");
                let mut fields_writer = writer.array("fields");
                for (key, value) in obj.fields.iter() {
                    let mut field_writer = fields_writer.object();
                    field_writer.value("kind", "ObjectField");
                    field_writer.value("name", JSONValue(&Name(key.name)));
                    value.print_json(&mut field_writer.object("value"));
                }
            }
            Value::EnumValue(e) => {
                writer.value("kind", "EnumValue");
                writer.value("value", e.value);
            }
        }
    }
}

impl JsonPrintable for SelectionSet<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        writer.value("kind", "SelectionSet");
        let mut selections_writer = writer.array("selections");
        for selection in self.selections.iter() {
            selection.print_json(&mut selections_writer.object());
        }
    }
}

impl JsonPrintable for Selection<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        match self {
            Selection::Field(field) => {
                field.print_json(writer);
            }
            Selection::FragmentSpread(frag) => {
                frag.print_json(writer);
            }
            Selection::InlineFragment(frag) => {
                frag.print_json(writer);
            }
        }
    }
}

impl JsonPrintable for Field<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        writer.value("kind", "Field");
        writer.value("name", JSONValue(&Name(self.name.name)));
        if let Some(ref alias) = self.alias {
            writer.value("alias", JSONValue(&Name(alias.name)));
        }
        write_arguments(self.arguments.as_ref(), writer);
        write_directives(&self.directives, writer);
        if let Some(ref selection_set) = self.selection_set {
            write_selection_set(selection_set, writer);
        }
    }
}

impl JsonPrintable for FragmentSpread<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        writer.value("kind", "FragmentSpread");
        writer.value("name", JSONValue(&Name(self.fragment_name.name)));
        write_directives(&self.directives, writer);
    }
}

impl JsonPrintable for InlineFragment<'_> {
    fn print_json<W: JSONWriter>(&self, writer: &mut JSONObjectWriter<W>) {
        writer.value("kind", "InlineFragment");
        if let Some(ref cond) = self.type_condition {
            let mut type_condition_writer = writer.object("typeCondition");
            Type::Named(NamedType { name: *cond }).print_json(&mut type_condition_writer);
        }
        write_directives(&self.directives, writer);
        write_selection_set(&self.selection_set, writer);
    }
}

fn write_selection_set<W: JSONWriter>(set: &SelectionSet<'_>, writer: &mut JSONObjectWriter<W>) {
    if set.selections.is_empty() {
        return;
    }
    let mut selection_set_writer = writer.object("selectionSet");
    set.print_json(&mut selection_set_writer);
}

// Empty `variableDefinitions`, `arguments` and `directives` are omitted in the same way as
// `parse` of graphql-js 17 does. These fields are typed as optional in graphql-js 15, 16 and 17.

/// Writes the `variableDefinitions` field. It is omitted when there are no variables.
fn write_variable_definitions<W: JSONWriter>(
    variables_definition: Option<&VariablesDefinition<'_>>,
    writer: &mut JSONObjectWriter<W>,
) {
    let Some(def) = variables_definition.filter(|d| !d.definitions.is_empty()) else {
        return;
    };
    let mut variable_definitions_writer = writer.array("variableDefinitions");
    for v in def.definitions.iter() {
        v.print_json(&mut variable_definitions_writer.object());
    }
}

/// Writes the `arguments` field. It is omitted when there are no arguments.
fn write_arguments<W: JSONWriter>(
    arguments: Option<&Arguments<'_>>,
    writer: &mut JSONObjectWriter<W>,
) {
    let Some(arguments) = arguments.filter(|a| !a.arguments.is_empty()) else {
        return;
    };
    let mut arguments_writer = writer.array("arguments");
    for (name, value) in arguments.arguments.iter() {
        Argument::new(name.name, value).print_json(&mut arguments_writer.object());
    }
}

/// Writes the `directives` field. It is omitted when there are no directives.
fn write_directives<W: JSONWriter>(directives: &[Directive<'_>], writer: &mut JSONObjectWriter<W>) {
    if directives.is_empty() {
        return;
    }
    let mut directives_writer = writer.array("directives");
    for d in directives {
        d.print_json(&mut directives_writer.object());
    }
}
