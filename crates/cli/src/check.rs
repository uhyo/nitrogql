use std::{borrow::Cow, collections::HashSet};

use graphql_type_system::Schema;
use log::{debug, info};

use nitrogql_ast::{TypeSystemOrExtensionDocument, base::Pos};
use nitrogql_checker::{
    CheckError, CheckErrorMessage, OperationCheckContext, check_operation_document,
    check_type_system_document_with_schema,
};
use nitrogql_error::{PositionedError, Result};
use nitrogql_operation_set::{OperationFile, OperationSet};
use nitrogql_plugin::Plugin;
use nitrogql_semantics::{ast_to_type_system, resolve_schema_extensions};

use crate::{
    context::ResolvedOperation,
    output::InputFileKind,
    parallel::parallel_map,
    schema_loader::{LoadedSchema, ResolvedDocument, ResolvedSchema},
    stdio::print_error_line,
};

use super::{CliContext, error::CliError};

pub fn run_check(context: CliContext) -> Result<CliContext> {
    debug!("Checking");
    match context {
        CliContext::SchemaUnresolved {
            schema,
            operations,
            file_store,
            config,
            output,
        } => {
            output.command_run("check".to_owned());
            let result = check_impl(CheckImplInput {
                schema,
                operations,
                plugins: &config.plugins,
            });
            match result {
                CheckImplOutput::Ok { schema, operations } => {
                    info!("Check succeeded");
                    print_error_line("'check' finished");
                    Ok(CliContext::SchemaResolved {
                        schema: *schema,
                        operations,
                        file_store,
                        config,
                        output,
                    })
                }
                CheckImplOutput::Err { errors } => {
                    output.extend(errors);
                    Err(CliError::CommandNotSuccessful("check".into()).into())
                }
            }
        }
        _ => Err(CliError::InvalidCommand(
            "'check' command cannot be called after another command".into(),
        )
        .into()),
    }
}

struct CheckImplInput<'src, 'a> {
    pub schema: LoadedSchema<'src, TypeSystemOrExtensionDocument<'src>>,
    pub operations: OperationSet<'src>,
    pub plugins: &'a [Plugin],
}

enum CheckImplOutput<'src> {
    Ok {
        schema: Box<ResolvedSchema<'src>>,
        operations: Vec<ResolvedOperation<'src>>,
    },
    Err {
        errors: Vec<(InputFileKind, PositionedError)>,
    },
}

fn check_impl<'src>(input: CheckImplInput<'src, '_>) -> CheckImplOutput<'src> {
    let CheckImplInput {
        schema,
        mut operations,
        plugins,
    } = input;

    let schema = match resolve_schema(schema, plugins) {
        Ok(schema) => schema,
        Err(errors) => {
            return CheckImplOutput::Err {
                errors: errors
                    .into_iter()
                    .map(|err| (InputFileKind::Schema, err))
                    .collect(),
            };
        }
    };
    let type_system = schema.type_system();

    let mut errors = operations.take_errors();
    let files: Vec<_> = operations.files().collect();
    let results = parallel_map(&files, |file| {
        check_operation(file, &operations, type_system)
    });
    let mut resolved_operations = vec![];
    let mut check_errors = vec![];
    for result in results {
        match result {
            Ok((operation, errors)) => {
                resolved_operations.push(operation);
                check_errors.extend(errors);
            }
            // Files whose imports cannot be resolved are not validated, but other files still are.
            Err(error) => errors.extend(error),
        }
    }
    errors.extend(check_errors);
    // Fragments are checked in every document that imports them, so errors may be duplicated.
    // Import errors may be duplicated too, when multiple files depend on the same broken import.
    let mut seen_errors = HashSet::new();
    errors.retain(|err| seen_errors.insert((err.position(), err.inner().to_string())));

    if !errors.is_empty() {
        CheckImplOutput::Err {
            errors: errors
                .into_iter()
                .map(|err| (InputFileKind::Operation, err))
                .collect(),
        }
    } else {
        CheckImplOutput::Ok {
            schema: Box::new(schema),
            operations: resolved_operations,
        }
    }
}

/// Resolves imports of an operation file and checks the resulting document.
/// Returns an error if imports cannot be resolved. It is `None` if the error is reported elsewhere.
fn check_operation<'src>(
    file: &OperationFile<'_, 'src>,
    operations: &OperationSet<'src>,
    schema: &Schema<Cow<'src, str>, Pos>,
) -> std::result::Result<(ResolvedOperation<'src>, Vec<PositionedError>), Option<PositionedError>> {
    let doc = operations
        .resolve_imports(file.path)
        .expect("file should be loaded")
        // A file that failed to load has its own error already,
        // so reporting it as not found would only be confusing.
        .map_err(|err| (!operations.imports_unloaded_file(file.path)).then_some(err))?;
    // Each file can only spread fragments it imports by itself,
    // even though transitively imported fragments are appended to the document.
    let visible_fragments = operations
        .directly_imported_fragments(file.path)
        .expect("file should be loaded");
    let is_visible = |name: &str| visible_fragments.contains(name);
    let context = OperationCheckContext::new(schema).with_visible_fragments(&is_visible);
    let errors = check_operation_document(&doc, &context)
        .into_iter()
        .map(PositionedError::from)
        .collect();
    let operation = (
        file.path.to_owned(),
        doc,
        file.extension.clone(),
        file.file_index,
    );
    Ok((operation, errors))
}

pub(crate) fn resolve_schema<'src>(
    schema: LoadedSchema<'src, TypeSystemOrExtensionDocument<'src>>,
    plugins: &[Plugin],
) -> std::result::Result<ResolvedSchema<'src>, Vec<PositionedError>> {
    match schema {
        LoadedSchema::GraphQL(document) => {
            let document = resolve_schema_extensions(document).map_err(|err| vec![err.into()])?;
            let type_system = ast_to_type_system(&document);
            let mut errors = check_type_system_document_with_schema(&document, &type_system);
            // If basic schema check fails, we don't need to check with plugins.
            if errors.is_empty() {
                // check schema with plugins
                for plugin in plugins {
                    errors.extend(
                        plugin
                            .check_schema(&document)
                            .errors
                            .into_iter()
                            .map(|error| CheckError {
                                position: error.position,
                                message: CheckErrorMessage::Plugin {
                                    message: error.message,
                                },
                                additional_info: error
                                    .additional_info
                                    .into_iter()
                                    .map(|(pos, message)| {
                                        (pos, CheckErrorMessage::Plugin { message })
                                    })
                                    .collect(),
                            }),
                    );
                }
            }

            if !errors.is_empty() {
                return Err(errors.into_iter().map(|err| err.into()).collect());
            }
            Ok(LoadedSchema::GraphQL(ResolvedDocument {
                document,
                type_system,
            }))
        }
        LoadedSchema::Introspection(schema) => Ok(LoadedSchema::Introspection(schema)),
    }
}
