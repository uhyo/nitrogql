use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{HashMap, HashSet},
    convert::Infallible,
};

use graphql_type_system::{NamedType, Node, NonNullType, RootTypes, Schema, Type};
use nitrogql_ast::{
    OperationDocument,
    base::Pos,
    operation::{ExecutableDefinition, FragmentDefinition, OperationDefinition, OperationType},
    selection_set::{Selection, SelectionSet},
};
use sourcemap_writer::SourceMapWriter;

use crate::ts_types::TSType;

use super::{
    error::OperationTypePrinterError,
    fragment_imports::{exported_fragment_tree, is_imported_fragment},
    selection_tree::{
        GenerateSelectionTreeTypeContext, SelectionTree, generate_selection_tree_type,
        generate_unrendered_branches_type, print_selection_tree_type, render_type,
    },
    type_printer::{
        QueryTypePrinterContext, get_type_for_selection_set, get_type_for_variable_definitions,
    },
    visitor::OperationTypePrinterOptions,
};

/// Provides TypeScript types of operations and fragments to the operation type printer.
///
/// The printer itself decides which declarations are emitted and how they are named;
/// a type source only decides what their types are.
pub trait OperationTypeSource {
    type Error;
    /// Whether printed types refer to the schema types namespace,
    /// which then needs to be imported.
    fn uses_schema_types(&self) -> bool;
    /// Type of the result of given operation.
    fn operation_result_type(&self, operation: &OperationDefinition)
    -> Result<TSType, Self::Error>;
    /// Type of the variables of given operation.
    fn operation_variables_type(
        &self,
        operation: &OperationDefinition,
    ) -> Result<TSType, Self::Error>;
    /// Types of given fragment.
    /// With `export_tree`, its selection tree is computed too,
    /// and the type of its data may refer to the tree exported from the module.
    fn fragment_types(
        &self,
        fragment: &FragmentDefinition,
        export_tree: bool,
    ) -> Result<FragmentTypes, Self::Error>;
    /// Prints the type of the result of given operation.
    /// The output is the same as that of the type returned by `operation_result_type`.
    fn print_operation_result_type(
        &self,
        operation: &OperationDefinition,
        writer: &mut impl SourceMapWriter,
    ) -> Result<(), Self::Error>
    where
        Self: Sized,
    {
        self.operation_result_type(operation)?.print_type(writer);
        Ok(())
    }
    /// Prints the type of the data of given fragment, and returns its selection tree.
    /// The output and the tree are the same as those returned by `fragment_types`.
    fn print_fragment_data_type(
        &self,
        fragment: &FragmentDefinition,
        export_tree: bool,
        writer: &mut impl SourceMapWriter,
    ) -> Result<Option<TSType>, Self::Error>
    where
        Self: Sized,
    {
        let types = self.fragment_types(fragment, export_tree)?;
        types.data.print_type(writer);
        Ok(types.tree)
    }
}

/// Types of a fragment.
pub struct FragmentTypes {
    /// Type of the data of the fragment.
    pub data: TSType,
    /// Selection tree of the fragment, which other modules merge into their selections.
    /// `None` if the tree is not exported.
    pub tree: Option<TSType>,
}

impl FragmentTypes {
    /// Types of a fragment in which all types are `any`.
    fn any(export_tree: bool) -> Self {
        Self {
            data: TSType::Any,
            tree: export_tree.then_some(TSType::Any),
        }
    }
}

/// Type source that computes types from the schema.
/// The document must be valid against the schema; otherwise an error is returned.
pub struct SchemaTypeSource<'a, 'src> {
    options: &'a OperationTypePrinterOptions,
    schema: &'a Schema<Cow<'src, str>, Pos>,
    fragment_definitions: HashMap<&'src str, &'a FragmentDefinition<'src>>,
    /// Whether any fragment definition in the document may have `@skip` or `@include`.
    fragments_have_skip_or_include: bool,
}

impl<'a, 'src> SchemaTypeSource<'a, 'src> {
    pub fn new(
        options: &'a OperationTypePrinterOptions,
        schema: &'a Schema<Cow<'src, str>, Pos>,
        operation: &'a OperationDocument<'src>,
    ) -> Self {
        let fragment_definitions: HashMap<_, _> = operation
            .definitions
            .iter()
            .filter_map(|def| match def {
                ExecutableDefinition::OperationDefinition(_) => None,
                ExecutableDefinition::FragmentDefinition(fragment_def) => {
                    Some((fragment_def.name.name, fragment_def))
                }
            })
            .collect();
        // Unknown fragments may have the directives, too.
        // Errors for them are reported when looking for the directives.
        let fragments_have_skip_or_include = fragment_definitions.values().any(|def| {
            has_skip_or_include(&def.selection_set, &|name| {
                is_unknown_fragment(&fragment_definitions, options, name)
            })
        });
        Self {
            options,
            schema,
            fragment_definitions,
            fragments_have_skip_or_include,
        }
    }

    fn type_printer_context(
        &self,
        has_skip_or_include: bool,
    ) -> QueryTypePrinterContext<'_, 'src, Cow<'src, str>> {
        QueryTypePrinterContext {
            options: self.options,
            schema: self.schema,
            fragment_definitions: &self.fragment_definitions,
            has_skip_or_include,
        }
    }

    fn type_printer_context_for(
        &self,
        selection_set: &SelectionSet,
    ) -> QueryTypePrinterContext<'_, 'src, Cow<'src, str>> {
        let has_skip_or_include = self.fragments_have_skip_or_include
            || has_skip_or_include(selection_set, &|name| {
                is_unknown_fragment(&self.fragment_definitions, self.options, name)
            });
        self.type_printer_context(has_skip_or_include)
    }

    fn selection_tree_type_context(&self) -> GenerateSelectionTreeTypeContext<'_, Cow<'src, str>> {
        GenerateSelectionTreeTypeContext {
            schema: self.schema,
            schema_root_namespace: &self.options.schema_root_namespace,
            fragment_imports: &self.options.fragment_imports,
        }
    }

    /// Selection tree of the result of given operation.
    fn operation_selection_tree<'op>(
        &self,
        operation: &OperationDefinition<'op>,
    ) -> Result<SelectionTree<Cow<'op, str>>, OperationTypePrinterError>
    where
        'src: 'op,
    {
        let root_types = self.schema.root_types().unwrap_or_default();
        let parent_type = select_root_type(&root_types, operation.operation_type);
        let parent_type = Type::NonNull(Box::new(NonNullType::from(Type::Named(NamedType::from(
            parent_type.clone(),
        )))));
        get_type_for_selection_set(
            &self.type_printer_context_for(&operation.selection_set),
            &operation.selection_set,
            &parent_type,
        )
    }

    /// Selection tree of the data of given fragment,
    /// and the type of the tree to export if `export_tree` is true.
    fn fragment_selection_tree<'op>(
        &self,
        fragment: &FragmentDefinition<'op>,
        export_tree: bool,
    ) -> Result<(SelectionTree<Cow<'op, str>>, Option<TSType>), OperationTypePrinterError>
    where
        'src: 'op,
    {
        let parent_type = Type::Named(NamedType::from(Node::from(
            fragment.type_condition.name,
            fragment.type_condition.position,
        )));
        let SelectionTree::Object(branches) = get_type_for_selection_set(
            &self.type_printer_context_for(&fragment.selection_set),
            &fragment.selection_set,
            &parent_type,
        )?
        else {
            unreachable!("selection tree of a named type is an object");
        };
        let exported_tree = export_tree.then(|| {
            generate_unrendered_branches_type(&self.selection_tree_type_context(), &branches)
        });
        // Data of a fragment is never null.
        let selection = SelectionTree::NonNull(Box::new(SelectionTree::Object(branches)));
        Ok((selection, exported_tree))
    }
}

/// Type of the data of given fragment, which refers to the tree exported from the module.
fn rendered_exported_tree(fragment: &FragmentDefinition) -> TSType {
    render_type(TSType::Raw(exported_fragment_tree(fragment.name.name)))
}

fn is_unknown_fragment(
    fragment_definitions: &HashMap<&str, &FragmentDefinition>,
    options: &OperationTypePrinterOptions,
    name: &str,
) -> bool {
    !fragment_definitions.contains_key(name)
        && !is_imported_fragment(&options.fragment_imports, name)
}

/// Returns whether given selection set has `@skip` or `@include`.
/// Fragment spreads are not followed, but ones of unknown fragments are regarded as having them.
fn has_skip_or_include(
    selection_set: &SelectionSet,
    is_unknown_fragment: &impl Fn(&str) -> bool,
) -> bool {
    selection_set.selections.iter().any(|selection| {
        selection
            .directives()
            .iter()
            .any(|directive| matches!(directive.name.name, "skip" | "include"))
            || match selection {
                Selection::Field(field) => field
                    .selection_set
                    .as_ref()
                    .is_some_and(|set| has_skip_or_include(set, is_unknown_fragment)),
                Selection::InlineFragment(fragment) => {
                    has_skip_or_include(&fragment.selection_set, is_unknown_fragment)
                }
                Selection::FragmentSpread(spread) => is_unknown_fragment(spread.fragment_name.name),
            }
    })
}

impl OperationTypeSource for SchemaTypeSource<'_, '_> {
    type Error = OperationTypePrinterError;

    fn uses_schema_types(&self) -> bool {
        true
    }

    fn operation_result_type(
        &self,
        operation: &OperationDefinition,
    ) -> Result<TSType, Self::Error> {
        Ok(generate_selection_tree_type(
            &self.selection_tree_type_context(),
            &self.operation_selection_tree(operation)?,
        ))
    }

    fn operation_variables_type(
        &self,
        operation: &OperationDefinition,
    ) -> Result<TSType, Self::Error> {
        Ok(operation
            .variables_definition
            .as_ref()
            .map_or(TSType::empty_object(), |v| {
                get_type_for_variable_definitions(&self.type_printer_context(false), v)
            }))
    }

    fn fragment_types(
        &self,
        fragment: &FragmentDefinition,
        export_tree: bool,
    ) -> Result<FragmentTypes, Self::Error> {
        let (selection, tree) = self.fragment_selection_tree(fragment, export_tree)?;
        let data = match tree {
            // The data is the rendered tree, which would print the exported tree again.
            Some(_) if selection.has_fragment_refs() => rendered_exported_tree(fragment),
            _ => generate_selection_tree_type(&self.selection_tree_type_context(), &selection),
        };
        Ok(FragmentTypes { data, tree })
    }

    fn print_operation_result_type(
        &self,
        operation: &OperationDefinition,
        writer: &mut impl SourceMapWriter,
    ) -> Result<(), Self::Error> {
        print_selection_tree_type(
            &self.selection_tree_type_context(),
            &self.operation_selection_tree(operation)?,
            writer,
        );
        Ok(())
    }

    fn print_fragment_data_type(
        &self,
        fragment: &FragmentDefinition,
        export_tree: bool,
        writer: &mut impl SourceMapWriter,
    ) -> Result<Option<TSType>, Self::Error> {
        let (selection, tree) = self.fragment_selection_tree(fragment, export_tree)?;
        match tree {
            Some(_) if selection.has_fragment_refs() => {
                rendered_exported_tree(fragment).print_type(writer)
            }
            _ => print_selection_tree_type(&self.selection_tree_type_context(), &selection, writer),
        }
        Ok(tree)
    }
}

/// Type source that chooses between the schema and `any` per definition.
///
/// Definitions for which `use_fallback` returns true (given the position of the definition)
/// get `any` types. So do definitions whose types cannot be computed from the schema;
/// errors for them are collected instead of aborting the printing.
pub struct PerDefinitionTypeSource<'a, 'src, F> {
    schema: SchemaTypeSource<'a, 'src>,
    use_fallback: F,
    uses_schema_types: bool,
    /// Definitions that failed to print with the schema.
    failed: RefCell<HashSet<Pos>>,
    errors: RefCell<Vec<OperationTypePrinterError>>,
}

impl<'a, 'src, F: Fn(&Pos) -> bool> PerDefinitionTypeSource<'a, 'src, F> {
    pub fn new(
        options: &'a OperationTypePrinterOptions,
        schema: &'a Schema<Cow<'src, str>, Pos>,
        operation: &'a OperationDocument<'src>,
        use_fallback: F,
    ) -> Self {
        let uses_schema_types = operation.definitions.iter().any(|def| {
            !use_fallback(match def {
                ExecutableDefinition::OperationDefinition(def) => &def.position,
                ExecutableDefinition::FragmentDefinition(def) => &def.position,
            })
        });
        Self {
            schema: SchemaTypeSource::new(options, schema, operation),
            use_fallback,
            uses_schema_types,
            failed: RefCell::new(HashSet::new()),
            errors: RefCell::new(vec![]),
        }
    }

    /// Returns errors from definitions that fell back to `any` because they failed to print.
    pub fn into_errors(self) -> Vec<OperationTypePrinterError> {
        self.errors.into_inner()
    }

    fn should_fallback(&self, position: &Pos) -> bool {
        (self.use_fallback)(position) || self.failed.borrow().contains(position)
    }

    fn record_error(&self, position: &Pos, err: OperationTypePrinterError) {
        self.failed.borrow_mut().insert(*position);
        self.errors.borrow_mut().push(err);
    }

    /// Returns `get_type()` for the definition at given position, or `fallback` if the
    /// definition falls back to `any`.
    fn type_for<T>(
        &self,
        position: &Pos,
        fallback: T,
        get_type: impl FnOnce() -> Result<T, OperationTypePrinterError>,
    ) -> T {
        if self.should_fallback(position) {
            return fallback;
        }
        get_type().unwrap_or_else(|err| {
            self.record_error(position, err);
            fallback
        })
    }
}

impl<F: Fn(&Pos) -> bool> OperationTypeSource for PerDefinitionTypeSource<'_, '_, F> {
    type Error = Infallible;

    fn uses_schema_types(&self) -> bool {
        self.uses_schema_types
    }

    fn operation_result_type(
        &self,
        operation: &OperationDefinition,
    ) -> Result<TSType, Self::Error> {
        Ok(self.type_for(&operation.position, TSType::Any, || {
            self.schema.operation_result_type(operation)
        }))
    }

    fn operation_variables_type(
        &self,
        operation: &OperationDefinition,
    ) -> Result<TSType, Self::Error> {
        Ok(self.type_for(&operation.position, TSType::Any, || {
            self.schema.operation_variables_type(operation)
        }))
    }

    fn fragment_types(
        &self,
        fragment: &FragmentDefinition,
        export_tree: bool,
    ) -> Result<FragmentTypes, Self::Error> {
        Ok(
            self.type_for(&fragment.position, FragmentTypes::any(export_tree), || {
                self.schema.fragment_types(fragment, export_tree)
            }),
        )
    }

    fn print_operation_result_type(
        &self,
        operation: &OperationDefinition,
        writer: &mut impl SourceMapWriter,
    ) -> Result<(), Self::Error> {
        if !self.should_fallback(&operation.position) {
            // `SchemaTypeSource` computes the selection tree before writing, so on error
            // nothing has been written to `writer` yet.
            match self.schema.print_operation_result_type(operation, writer) {
                Ok(()) => return Ok(()),
                Err(err) => self.record_error(&operation.position, err),
            }
        }
        TSType::Any.print_type(writer);
        Ok(())
    }

    fn print_fragment_data_type(
        &self,
        fragment: &FragmentDefinition,
        export_tree: bool,
        writer: &mut impl SourceMapWriter,
    ) -> Result<Option<TSType>, Self::Error> {
        if !self.should_fallback(&fragment.position) {
            match self
                .schema
                .print_fragment_data_type(fragment, export_tree, writer)
            {
                Ok(tree) => return Ok(tree),
                Err(err) => self.record_error(&fragment.position, err),
            }
        }
        TSType::Any.print_type(writer);
        Ok(export_tree.then_some(TSType::Any))
    }
}

/// Type source in which all types are `any`.
///
/// Unlike `SchemaTypeSource`, this does not require the document to be valid
/// against the schema. This is useful for providing the same set of exports as usual
/// for documents that have errors.
pub struct AnyTypeSource;

impl OperationTypeSource for AnyTypeSource {
    type Error = Infallible;

    fn uses_schema_types(&self) -> bool {
        false
    }

    fn operation_result_type(
        &self,
        _operation: &OperationDefinition,
    ) -> Result<TSType, Self::Error> {
        Ok(TSType::Any)
    }

    fn operation_variables_type(
        &self,
        _operation: &OperationDefinition,
    ) -> Result<TSType, Self::Error> {
        Ok(TSType::Any)
    }

    fn fragment_types(
        &self,
        _fragment: &FragmentDefinition,
        export_tree: bool,
    ) -> Result<FragmentTypes, Self::Error> {
        Ok(FragmentTypes::any(export_tree))
    }
}

fn select_root_type<T>(root_types: &RootTypes<T>, operation_type: OperationType) -> &T {
    match operation_type {
        OperationType::Query => &root_types.query_type,
        OperationType::Mutation => &root_types.mutation_type,
        OperationType::Subscription => &root_types.subscription_type,
    }
}
