use std::borrow::Cow;

use graphql_type_system::Schema;
use nitrogql_ast::{
    base::Pos,
    operation::OperationType,
    type_system::{
        DirectiveDefinition, SchemaDefinition, TypeDefinition, TypeSystemDefinition,
        TypeSystemDocument,
    },
};
use rustc_hash::FxHashMap;

use crate::ast_to_type_system;

#[derive(Debug)]
pub struct DefinitionMap<'a> {
    pub type_system: Cow<'a, Schema<Cow<'a, str>, Pos>>,
    pub schema: Option<&'a SchemaDefinition<'a>>,
    pub types: FxHashMap<&'a str, &'a TypeDefinition<'a>>,
    pub directives: FxHashMap<&'a str, &'a DirectiveDefinition<'a>>,
}

impl DefinitionMap<'_> {
    /// Returns a TypeDefinition for the root type of given OperationType.
    pub fn root_type(&self, op: OperationType) -> Option<&TypeDefinition<'_>> {
        let op_type_name = match self.schema {
            Some(schema) => schema
                .definitions
                .iter()
                .find(|(o, _)| *o == op)
                .map(|(_, ty)| ty.name),
            None => Some(match op {
                OperationType::Query => "Query",
                OperationType::Mutation => "Mutation",
                OperationType::Subscription => "Subscription",
            }),
        };
        let op_type_name = op_type_name?;
        self.types.get(op_type_name).cloned()
    }
}

pub fn generate_definition_map<'a, 'src>(
    document: &'a TypeSystemDocument<'src>,
) -> DefinitionMap<'src>
where
    'a: 'src,
{
    from_document_and_schema(document, Cow::Owned(ast_to_type_system(document)))
}

/// Same as [`generate_definition_map`], but uses a schema
/// that is already generated from the document.
pub fn generate_definition_map_with_schema<'a>(
    document: &'a TypeSystemDocument<'a>,
    schema: &'a Schema<Cow<'a, str>, Pos>,
) -> DefinitionMap<'a> {
    from_document_and_schema(document, Cow::Borrowed(schema))
}

fn from_document_and_schema<'a>(
    document: &'a TypeSystemDocument<'a>,
    type_system: Cow<'a, Schema<Cow<'a, str>, Pos>>,
) -> DefinitionMap<'a> {
    let mut result = DefinitionMap {
        type_system,
        schema: None,
        types: FxHashMap::with_capacity_and_hasher(document.definitions.len(), Default::default()),
        directives: FxHashMap::default(),
    };
    for def in document.definitions.iter() {
        match def {
            TypeSystemDefinition::SchemaDefinition(schema) => {
                result.schema = Some(schema);
            }
            TypeSystemDefinition::TypeDefinition(def) => {
                result.types.insert(def.name().name, def);
            }
            TypeSystemDefinition::DirectiveDefinition(def) => {
                result.directives.insert(def.name.name, def);
            }
        }
    }

    result
}
