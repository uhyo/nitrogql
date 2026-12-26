use nitrogql_ast::{
    base::Pos,
    operation::{FragmentDefinition, OperationDefinition, OperationType},
    operation_ext::{ExecutableDefinitionExt, ImportDefinition, OperationDocumentExt},
    selection_set::{Field, FragmentSpread, InlineFragment, Selection, SelectionSet},
    variable::{VariableDefinition, VariablesDefinition},
};
use oxc_graphql_parser::ast::{self as raw, Span};

use super::{Builder, Result};

impl<'a> Builder<'a> {
    pub fn operation_document(
        &self,
        document: &raw::Document,
        imports: Vec<ImportDefinition<'a>>,
    ) -> Result<OperationDocumentExt<'a>> {
        let end = document.definitions.last().map_or(0, |def| def.span().end);
        let mut definitions = Vec::with_capacity(document.definitions.len() + imports.len());
        let mut imports = imports.into_iter().peekable();
        for definition in document.definitions {
            let start = definition.span().start as usize;
            let end = definition.span().end as usize;
            while let Some(import) = imports.next_if(|import| import.position.start < end) {
                if import.position.start > start {
                    return Err(self.misplaced_import(&import));
                }
                definitions.push(ExecutableDefinitionExt::Import(import));
            }
            definitions.push(self.executable_definition(definition)?);
        }
        definitions.extend(imports.map(ExecutableDefinitionExt::Import));
        Ok(OperationDocumentExt {
            position: Pos::new(0, 0, 0..end as usize, self.file),
            definitions,
        })
    }

    fn executable_definition(
        &self,
        definition: &raw::Definition,
    ) -> Result<ExecutableDefinitionExt<'a>> {
        match definition {
            raw::Definition::Operation(def) => Ok(ExecutableDefinitionExt::OperationDefinition(
                OperationDefinition {
                    position: self.pos(def.span),
                    description: self.description(def.description.as_deref()),
                    operation_type: operation_type(def.operation_type),
                    name: def.name.map(|name| self.ident(name.span)),
                    variables_definition: def
                        .variable_definitions
                        .as_ref()
                        .map(|definitions| self.variables_definition(definitions))
                        .transpose()?,
                    directives: self.directives(def.directives)?,
                    selection_set: self.selection_set_of(def.span, def.selection_set.as_deref())?,
                },
            )),
            raw::Definition::Fragment(def) => {
                // The parser accepts `on`, but it cannot be spread.
                if self.text(def.name.span) == "on" {
                    return Err(self.error(def.name.span, "a fragment cannot be named `on`"));
                }
                Ok(ExecutableDefinitionExt::FragmentDefinition(
                    FragmentDefinition {
                        position: self.pos(def.span),
                        description: self.description(def.description.as_deref()),
                        name: self.ident(def.name.span),
                        type_condition: self.ident(def.type_condition.named_type.name.span),
                        directives: self.directives(def.directives)?,
                        selection_set: self
                            .selection_set_of(def.span, def.selection_set.as_deref())?,
                    },
                ))
            }
            _ => Err(self.error(definition.span(), "expected an operation or a fragment")),
        }
    }

    fn variables_definition(
        &self,
        definitions: &raw::VariableDefinitions,
    ) -> Result<VariablesDefinition<'a>> {
        Ok(VariablesDefinition {
            position: self.pos(definitions.span),
            definitions: definitions
                .items
                .iter()
                .map(|def| {
                    Ok(VariableDefinition {
                        pos: self.pos(def.span),
                        description: self.description(def.description.as_deref()),
                        name: self.variable(&def.variable),
                        r#type: self.type_of(def.span, def.ty.as_ref())?,
                        default_value: self.default_value(def.default_value.as_ref())?,
                        directives: self.directives(def.directives)?,
                    })
                })
                .collect::<Result<_>>()?,
        })
    }

    /// Builds the selection set of a node with given span.
    fn selection_set_of(
        &self,
        node: Span,
        selection_set: Option<&raw::SelectionSet>,
    ) -> Result<SelectionSet<'a>> {
        match selection_set {
            Some(selection_set) => self.selection_set(selection_set),
            None => Err(self.error(node, "expected a Selection Set")),
        }
    }

    fn selection_set(&self, selection_set: &raw::SelectionSet) -> Result<SelectionSet<'a>> {
        // The parser accepts `{}`, which most servers do not.
        if selection_set.selections.is_empty() {
            return Err(self.error(selection_set.span, "expected a Selection"));
        }
        Ok(SelectionSet {
            position: self.pos(selection_set.span),
            selections: selection_set
                .selections
                .iter()
                .map(|selection| self.selection(selection))
                .collect::<Result<_>>()?,
        })
    }

    fn selection(&self, selection: &raw::Selection) -> Result<Selection<'a>> {
        Ok(match selection {
            raw::Selection::Field(field) => Selection::Field(Field {
                alias: field.alias.map(|alias| self.ident(alias.span)),
                name: self.ident(field.name.span),
                arguments: self.arguments(field.arguments.as_ref())?,
                directives: self.directives(field.directives)?,
                selection_set: field
                    .selection_set
                    .as_deref()
                    .map(|selection_set| self.selection_set(selection_set))
                    .transpose()?,
            }),
            raw::Selection::FragmentSpread(spread) => Selection::FragmentSpread(FragmentSpread {
                position: self.pos(spread.span),
                fragment_name: self.ident(spread.name.span),
                directives: self.directives(spread.directives)?,
            }),
            raw::Selection::InlineFragment(fragment) => Selection::InlineFragment(InlineFragment {
                position: self.pos(fragment.span),
                type_condition: fragment
                    .type_condition
                    .map(|condition| self.ident(condition.named_type.name.span)),
                directives: self.directives(fragment.directives)?,
                selection_set: self
                    .selection_set_of(fragment.span, fragment.selection_set.as_deref())?,
            }),
        })
    }
}

pub fn operation_type(operation_type: raw::OperationType) -> OperationType {
    match operation_type {
        raw::OperationType::Query => OperationType::Query,
        raw::OperationType::Mutation => OperationType::Mutation,
        raw::OperationType::Subscription => OperationType::Subscription,
    }
}
