use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

use nitrogql_ast::{
    OperationDocument,
    base::Pos,
    operation::ExecutableDefinition,
    selection_set::{Selection, SelectionSet},
};
use nitrogql_config_file::Config;
use nitrogql_error::{ErrorCode, PositionedError, Result};
use nitrogql_operation_set::OperationSet;
use thiserror::Error;

use crate::{
    js_printer::print_js,
    tasks::{Task, Tasks},
};

#[derive(Debug, Error)]
pub enum LoaderError {
    #[error("Task not found")]
    TaskNotFound,
    #[error("Fragment '{name}' is not defined")]
    UnknownFragment { name: String },
    // Loaders show only the message, so it has to tell where the fragments are.
    #[error("Duplicate fragment name '{name}': defined in '{file}' and '{other_file}'")]
    DuplicateFragmentName {
        name: String,
        file: String,
        other_file: String,
    },
}

/// Initiates a task.
/// Returns the task id.
pub fn initiate_task(tasks: &mut Tasks, file_name: PathBuf, input_source: String) -> Result<usize> {
    let mut task = Task::new(file_name.clone());
    task.register_file(file_name, input_source)?;
    let task_id = tasks.add_task(task);
    Ok(task_id)
}

/// Get the list of additionally required files for the given task.
pub fn get_required_files(tasks: &mut Tasks, task_id: usize) -> Result<Vec<PathBuf>> {
    let task = tasks
        .get_task_mut(task_id)
        .ok_or_else(|| PositionedError::new(LoaderError::TaskNotFound.into(), None, vec![]))?;

    let required_files = task
        .operations()
        .missing_imports()
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    Ok(required_files)
}

/// Load an additional file.
pub fn load_file(
    tasks: &mut Tasks,
    task_id: usize,
    file_name: PathBuf,
    input_source: String,
) -> Result<()> {
    let task = tasks
        .get_task_mut(task_id)
        .ok_or_else(|| PositionedError::new(LoaderError::TaskNotFound.into(), None, vec![]))?;
    task.register_file(file_name, input_source)?;
    Ok(())
}

/// Emit JavaScript for the given task.
pub fn emit_js(tasks: &Tasks, task_id: usize, config: &Config) -> Result<String> {
    let task = tasks
        .get_task(task_id)
        .ok_or_else(|| PositionedError::new(LoaderError::TaskNotFound.into(), None, vec![]))?;
    let document = task
        .operations()
        .resolve_imports(&task.root_file_name)
        .expect("Root file should be present")?;
    check_duplicate_fragments(&document, task.operations())?;
    check_fragment_spreads(&document)?;
    let js = print_js(&document, config);
    Ok(js)
}

/// Checks that every fragment spread refers to a fragment in the document
/// (defined in the file or imported), which the JS printer relies on.
/// Unlike the CLI, the loader does not check operations against the schema,
/// so this is the only place to catch a typo in a fragment name.
fn check_fragment_spreads(document: &OperationDocument) -> Result<()> {
    let fragment_names = document
        .definitions
        .iter()
        .filter_map(|def| match def {
            ExecutableDefinition::FragmentDefinition(fragment) => Some(fragment.name.name),
            ExecutableDefinition::OperationDefinition(_) => None,
        })
        .collect::<HashSet<_>>();
    for def in document.definitions.iter() {
        let selection_set = match def {
            ExecutableDefinition::OperationDefinition(operation) => &operation.selection_set,
            ExecutableDefinition::FragmentDefinition(fragment) => &fragment.selection_set,
        };
        check_selection_set(selection_set, &fragment_names)?;
    }
    return Ok(());

    fn check_selection_set(
        selection_set: &SelectionSet,
        fragment_names: &HashSet<&str>,
    ) -> Result<()> {
        for selection in selection_set.selections.iter() {
            match selection {
                Selection::Field(field) => {
                    if let Some(selection_set) = &field.selection_set {
                        check_selection_set(selection_set, fragment_names)?;
                    }
                }
                Selection::FragmentSpread(spread) => {
                    let name = spread.fragment_name.name;
                    if !fragment_names.contains(name) {
                        return Err(PositionedError::new(
                            LoaderError::UnknownFragment { name: name.into() }.into(),
                            Some(spread.fragment_name.position),
                            vec![],
                        )
                        .with_code(ErrorCode::UnknownFragment));
                    }
                }
                Selection::InlineFragment(inline_fragment) => {
                    check_selection_set(&inline_fragment.selection_set, fragment_names)?;
                }
            }
        }
        Ok(())
    }
}

/// Checks that fragment names are unique in given document with imports resolved.
/// Documents include fragments by name, so a duplicate would silently replace the other one.
/// `nitrogql check` also reports this, but loaders may be used without it.
fn check_duplicate_fragments(
    document: &OperationDocument,
    operations: &OperationSet,
) -> Result<()> {
    let file_of = |position: &Pos| {
        operations
            .file_path(position.file)
            .map(|path| path.display().to_string())
            .unwrap_or_default()
    };
    let mut positions: HashMap<&str, Pos> = HashMap::new();
    for def in document.definitions.iter() {
        let ExecutableDefinition::FragmentDefinition(def) = def else {
            continue;
        };
        let position = def.name.position;
        if let Some(other_position) = positions.insert(def.name.name, position) {
            return Err(PositionedError::new(
                LoaderError::DuplicateFragmentName {
                    name: def.name.name.to_owned(),
                    file: file_of(&other_position),
                    other_file: file_of(&position),
                }
                .into(),
                Some(position),
                vec![(other_position, "Other definition is here".into())],
            )
            .with_code(ErrorCode::DuplicatedFragmentName));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use insta::assert_snapshot;

    use super::*;

    #[test]
    fn test_no_import() {
        let mut tasks = Tasks::new();
        let task_id = initiate_task(
            &mut tasks,
            PathBuf::from("/path/to/op.graphql"),
            r#"
            query Test {
                test
            }
            "#
            .to_string(),
        )
        .unwrap();
        // no imports
        let required_files = get_required_files(&mut tasks, task_id).unwrap();
        assert_eq!(required_files.len(), 0);
        let js = emit_js(&tasks, task_id, &Default::default()).unwrap();
        assert_snapshot!(js);
    }

    #[test]
    fn test_import() {
        let mut tasks = Tasks::new();
        let task_id = initiate_task(
            &mut tasks,
            PathBuf::from("/path/to/op.graphql"),
            r#"
            #import Frag1 from "./frag1.graphql"
            query Test {
                test
                ...Frag1
            }
            "#
            .to_string(),
        )
        .unwrap();
        let required_files = get_required_files(&mut tasks, task_id).unwrap();
        assert_eq!(
            required_files,
            vec![PathBuf::from("/path/to/frag1.graphql"),]
        );
        load_file(
            &mut tasks,
            task_id,
            PathBuf::from("/path/to/frag1.graphql"),
            r#"
            fragment Frag1 on Query {
                test2
            }
            "#
            .to_string(),
        )
        .unwrap();
        let required_files = get_required_files(&mut tasks, task_id).unwrap();
        assert_eq!(required_files.len(), 0);
        let js = emit_js(&tasks, task_id, &Default::default()).unwrap();
        assert_snapshot!(js);
    }

    #[test]
    fn transitive_import() {
        let mut tasks = Tasks::new();
        let task_id = initiate_task(
            &mut tasks,
            PathBuf::from("/path/to/op.graphql"),
            r#"
            #import Frag1 from "./frag1.graphql"
            query Test {
                test
                ...Frag1
            }
            "#
            .to_string(),
        )
        .unwrap();
        let required_files = get_required_files(&mut tasks, task_id).unwrap();
        assert_eq!(
            required_files,
            vec![PathBuf::from("/path/to/frag1.graphql"),]
        );
        load_file(
            &mut tasks,
            task_id,
            PathBuf::from("/path/to/frag1.graphql"),
            r#"
            #import Frag2 from "./frag2.graphql"
            fragment Frag1 on Query {
                test2
                ...Frag2
            }
            "#
            .to_string(),
        )
        .unwrap();
        let required_files = get_required_files(&mut tasks, task_id).unwrap();
        assert_eq!(
            required_files,
            vec![PathBuf::from("/path/to/frag2.graphql"),]
        );
        load_file(
            &mut tasks,
            task_id,
            PathBuf::from("/path/to/frag2.graphql"),
            r#"
            fragment Frag2 on Query {
                test3
            }
            "#
            .to_string(),
        )
        .unwrap();
        let required_files = get_required_files(&mut tasks, task_id).unwrap();
        assert_eq!(required_files.len(), 0);
        let js = emit_js(&tasks, task_id, &Default::default()).unwrap();
        assert_snapshot!(js);
    }

    #[test]
    fn local_fragment_using_import() {
        let mut tasks = Tasks::new();
        let task_id = initiate_task(
            &mut tasks,
            PathBuf::from("/path/to/frag.graphql"),
            r#"
            #import Frag1 from "./frag1.graphql"
            fragment Local on Query {
                test
                ...Frag1
            }
            "#
            .to_string(),
        )
        .unwrap();
        load_file(
            &mut tasks,
            task_id,
            PathBuf::from("/path/to/frag1.graphql"),
            r#"
            fragment Frag1 on Query {
                test2
            }
            "#
            .to_string(),
        )
        .unwrap();
        let required_files = get_required_files(&mut tasks, task_id).unwrap();
        assert_eq!(required_files.len(), 0);
        let js = emit_js(&tasks, task_id, &Default::default()).unwrap();
        assert_snapshot!(js);
    }

    #[test]
    fn unknown_fragment() {
        let mut tasks = Tasks::new();
        let task_id = initiate_task(
            &mut tasks,
            PathBuf::from("/path/to/op.graphql"),
            r#"
            #import Frag1 from "./frag1.graphql"
            query Test {
                ...Frag1
                ... on Query {
                    test { ...Frag2 }
                }
            }
            "#
            .to_string(),
        )
        .unwrap();
        load_file(
            &mut tasks,
            task_id,
            PathBuf::from("/path/to/frag1.graphql"),
            "fragment Frag1 on Query { test2 }".to_string(),
        )
        .unwrap();
        let err = emit_js(&tasks, task_id, &Default::default()).unwrap_err();
        assert_eq!(err.code(), Some(ErrorCode::UnknownFragment));
        let position = err.position().unwrap();
        assert_eq!((position.line, position.column), (5, 30));
        assert_eq!(
            err.into_inner().to_string(),
            "Fragment 'Frag2' is not defined"
        );
    }

    #[test]
    fn unknown_fragment_in_imported_file() {
        let mut tasks = Tasks::new();
        let task_id = initiate_task(
            &mut tasks,
            PathBuf::from("/path/to/op.graphql"),
            r#"
            #import Frag1 from "./frag1.graphql"
            query Test { ...Frag1 }
            "#
            .to_string(),
        )
        .unwrap();
        load_file(
            &mut tasks,
            task_id,
            PathBuf::from("/path/to/frag1.graphql"),
            "fragment Frag1 on Query { ...Frag2 }".to_string(),
        )
        .unwrap();
        let err = emit_js(&tasks, task_id, &Default::default()).unwrap_err();
        assert_eq!(
            err.into_inner().to_string(),
            "Fragment 'Frag2' is not defined"
        );
    }

    /// Runs the loader for `/path/to/root.graphql`, supplying other files as they are required.
    fn load(root: &str, files: &[(&str, &str)]) -> Result<String> {
        let mut tasks = Tasks::new();
        let task_id = initiate_task(
            &mut tasks,
            PathBuf::from("/path/to/root.graphql"),
            root.to_string(),
        )?;
        loop {
            let required_files = get_required_files(&mut tasks, task_id)?;
            if required_files.is_empty() {
                return emit_js(&tasks, task_id, &Default::default());
            }
            for path in required_files {
                let (_, source) = files
                    .iter()
                    .find(|(name, _)| path == Path::new(name))
                    .expect("required file should be given");
                load_file(&mut tasks, task_id, path, source.to_string())?;
            }
        }
    }

    #[test]
    fn imported_fragment_conflicts_with_local_fragment() {
        let err = load(
            r#"
            #import * from "./frag.graphql"
            query Test { ...A }
            fragment A on Query { local }
            "#,
            &[("/path/to/frag.graphql", "fragment A on Query { imported }")],
        )
        .unwrap_err();
        assert_eq!(err.code(), Some(ErrorCode::DuplicatedFragmentName));
        assert_snapshot!(err.into_inner(), @"Duplicate fragment name 'A': defined in '/path/to/root.graphql' and '/path/to/frag.graphql'");
    }

    #[test]
    fn imported_fragments_conflict_with_each_other() {
        let err = load(
            r#"
            #import A from "./frag1.graphql"
            #import * from "./frag2.graphql"
            query Test { ...A }
            "#,
            &[
                ("/path/to/frag1.graphql", "fragment A on Query { one }"),
                ("/path/to/frag2.graphql", "fragment A on Query { two }"),
            ],
        )
        .unwrap_err();
        assert_eq!(err.code(), Some(ErrorCode::DuplicatedFragmentName));
        assert_snapshot!(err.into_inner(), @"Duplicate fragment name 'A': defined in '/path/to/frag1.graphql' and '/path/to/frag2.graphql'");
    }

    #[test]
    fn same_fragment_imported_through_multiple_paths() {
        // not a conflict, because it is one definition
        let js = load(
            r#"
            #import A from "./a.graphql"
            #import B from "./b.graphql"
            query Test { ...A ...B }
            "#,
            &[
                ("/path/to/a.graphql", "fragment A on Query { a }"),
                (
                    "/path/to/b.graphql",
                    "#import A from \"./a.graphql\"\nfragment B on Query { ...A }",
                ),
            ],
        )
        .unwrap();
        assert!(js.contains("export { TestQuery as default };"));
    }

    #[test]
    fn only_imports() {
        let js = load(
            r#"#import A from "./frag.graphql""#,
            &[("/path/to/frag.graphql", "fragment A on Query { a }")],
        )
        .unwrap();
        assert_snapshot!(js, @"export {};");
    }
}
