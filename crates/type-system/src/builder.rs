use std::collections::hash_map::Entry;

use rustc_hash::FxHashMap;

use crate::{
    DirectiveDefinition, Node, Schema, TypeDefinition, root_types::RootTypes, schema::SchemaIndex,
    text::Text,
};

type SchemaRootTypes<Str, OriginalNode> = RootTypes<Option<Node<Str, OriginalNode>>>;

/// Struct for building Schema.
pub struct SchemaBuilder<Str, OriginalNode> {
    description: Option<Node<Str, OriginalNode>>,
    type_definitions: FxHashMap<Str, Node<TypeDefinition<Str, OriginalNode>, OriginalNode>>,
    directive_definitions:
        FxHashMap<Str, Node<DirectiveDefinition<Str, OriginalNode>, OriginalNode>>,
    type_names: Vec<Str>,
    directive_names: Vec<Str>,
    root_types: Option<Node<SchemaRootTypes<Str, OriginalNode>, OriginalNode>>,
}

impl<Str, OriginalNode: Default> SchemaBuilder<Str, OriginalNode> {
    /// Create an empty Schema.
    pub fn new() -> Self {
        Self::default()
    }
    /// Create an empty Schema with space for given number of types and directives.
    pub fn with_capacity(types: usize, directives: usize) -> Self {
        Self {
            type_definitions: FxHashMap::with_capacity_and_hasher(types, Default::default()),
            directive_definitions: FxHashMap::with_capacity_and_hasher(
                directives,
                Default::default(),
            ),
            type_names: Vec::with_capacity(types),
            directive_names: Vec::with_capacity(directives),
            ..Self::default()
        }
    }
    pub fn set_description(&mut self, description: Node<Str, OriginalNode>) {
        self.description = Some(description);
    }
    pub fn set_root_types(
        &mut self,
        node: OriginalNode,
    ) -> &mut RootTypes<Option<Node<Str, OriginalNode>>> {
        match self.root_types {
            None => {
                self.root_types = Some(Node::from(RootTypes::default(), node));
                self.root_types.as_mut().unwrap()
            }
            Some(ref mut root_types) => root_types,
        }
    }
}
impl<Str, OriginalNode> Default for SchemaBuilder<Str, OriginalNode> {
    fn default() -> Self {
        Self {
            description: None,
            type_definitions: FxHashMap::default(),
            directive_definitions: FxHashMap::default(),
            type_names: vec![],
            directive_names: vec![],
            root_types: None,
        }
    }
}

impl<'a, Str: Text<'a>, OriginalNode> SchemaBuilder<Str, OriginalNode> {
    /// Adds a type. If there already is a type of the same name, it is kept.
    pub fn insert_type(
        &mut self,
        name: Str,
        def: Node<TypeDefinition<Str, OriginalNode>, OriginalNode>,
    ) {
        if let Entry::Vacant(entry) = self.type_definitions.entry(name) {
            self.type_names.push(entry.key().clone());
            entry.insert(def);
        }
    }

    /// Adds a directive. If there already is a directive of the same name, it is kept.
    pub fn insert_directive(
        &mut self,
        name: Str,
        def: Node<DirectiveDefinition<Str, OriginalNode>, OriginalNode>,
    ) {
        if let Entry::Vacant(entry) = self.directive_definitions.entry(name) {
            self.directive_names.push(entry.key().clone());
            entry.insert(def);
        }
    }
}

impl<'a, Str: Text<'a>, OriginalNode>
    Extend<(Str, Node<TypeDefinition<Str, OriginalNode>, OriginalNode>)>
    for SchemaBuilder<Str, OriginalNode>
{
    fn extend<
        T: IntoIterator<Item = (Str, Node<TypeDefinition<Str, OriginalNode>, OriginalNode>)>,
    >(
        &mut self,
        iter: T,
    ) {
        for (key, def) in iter {
            self.insert_type(key, def);
        }
    }
}

impl<'a, Str: Text<'a>, OriginalNode>
    Extend<(
        Str,
        Node<DirectiveDefinition<Str, OriginalNode>, OriginalNode>,
    )> for SchemaBuilder<Str, OriginalNode>
{
    fn extend<
        T: IntoIterator<
            Item = (
                Str,
                Node<DirectiveDefinition<Str, OriginalNode>, OriginalNode>,
            ),
        >,
    >(
        &mut self,
        iter: T,
    ) {
        for (key, def) in iter {
            self.insert_directive(key, def);
        }
    }
}

impl<'a, Str: Text<'a>, OriginalNode: Default> From<SchemaBuilder<Str, OriginalNode>>
    for Schema<Str, OriginalNode>
{
    fn from(value: SchemaBuilder<Str, OriginalNode>) -> Self {
        let index = SchemaIndex::new(&value.type_names, &value.type_definitions);
        Schema {
            description: value.description,
            type_definitions: value.type_definitions,
            directive_definitions: value.directive_definitions,
            type_names: value.type_names,
            directive_names: value.directive_names,
            root_types: value
                .root_types
                .unwrap_or(Node::from(RootTypes::default(), OriginalNode::default())),
            index,
        }
    }
}
