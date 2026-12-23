//! Finds files matched by globs in the config.

use std::path::{Path, PathBuf, is_separator};

use globmatch::{
    is_hidden_entry,
    wrappers::{build_matchers, match_paths},
};
use walkdir::WalkDir;

/// Returns paths of files matched by given globs, which are relative to `root`.
/// Paths are sorted and without duplicates.
///
/// Each glob is matched by walking the directory its leading existing components resolve to.
/// Hidden files and directories are skipped, and unreadable entries are ignored.
///
/// The walk only goes as deep as a matching path can be. Without this, a glob
/// that names a file, such as `./schema.graphql`, walks everything under the
/// directory of the file, `node_modules` included.
pub fn match_glob_files(root: &Path, globs: &[&str]) -> Result<Vec<PathBuf>, String> {
    let matchers = build_matchers(globs, root)?;
    // `Matcher::root` panics if the path is not valid UTF-8.
    // Its components after `root` come from the glob, so checking `root` suffices.
    if root.to_str().is_none() {
        return Ok(match_paths(matchers, None, None).0);
    }
    let mut paths = vec![];
    for matcher in matchers {
        // The same walk as `globmatch` does, except for the depth limit.
        let walk_root = PathBuf::from(matcher.root());
        let mut walk = WalkDir::new(&walk_root);
        if let Some(depth) = max_depth(matcher.rest()) {
            walk = walk.max_depth(depth);
        }
        let entries = walk
            .into_iter()
            .filter_entry(|entry| !is_hidden_entry(entry.path()))
            .flatten();
        for entry in entries {
            let Ok(relative) = entry.path().strip_prefix(&walk_root) else {
                continue;
            };
            if matcher.is_match(relative.to_owned()) {
                paths.push(entry.into_path());
            }
        }
    }
    paths.sort_unstable();
    paths.dedup();
    Ok(paths)
}

/// Returns the maximum number of path components that paths matched by a given glob have,
/// or `None` if it is not limited.
///
/// `*`, `?` and character classes (e.g. `[!x]`) do not match separators, so a path
/// matched by a glob has at most as many separators as the glob has. For alternatives
/// in braces, the one with the most separators counts. `**` can match separators, so
/// globs with it have no limit. Globs with character classes are not limited either,
/// since braces and commas in them are literal.
fn max_depth(glob: &str) -> Option<usize> {
    if glob.contains("**") || glob.contains('[') {
        return None;
    }
    // Braces and commas can be escaped with `\`. Such globs are rare, so do not limit them.
    if glob.contains('{') && glob.contains('\\') {
        return None;
    }
    let mut depth = 1;
    // In braces, the depth before them and the depth of the deepest alternative so far.
    // Globs with nested braces are rare, so do not limit them.
    let mut braces: Option<(usize, usize)> = None;
    for c in glob.chars() {
        match (c, &mut braces) {
            ('{', None) => braces = Some((depth, depth)),
            ('{', Some(_)) => return None,
            (',', Some((start, deepest))) => {
                *deepest = depth.max(*deepest);
                depth = *start;
            }
            ('}', Some((_, deepest))) => {
                depth = depth.max(*deepest);
                braces = None;
            }
            (c, _) if is_separator(c) => depth += 1,
            _ => {}
        }
    }
    Some(depth)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use nitrogql_utils::normalize_path;

    use super::*;

    fn setup(name: &str, files: &[&str]) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "nitrogql-glob-files-test-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        for path in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        root
    }

    /// Files matched by the walk of `globmatch`, which walks every glob without depth limits.
    fn matched_by_globmatch(root: &Path, globs: &[&str]) -> Vec<PathBuf> {
        let matchers = build_matchers(globs, root).unwrap();
        match_paths(matchers, None, None).0
    }

    #[test]
    fn matches_files() {
        let root = setup(
            "matches_files",
            &[
                "schema.graphql",
                "b.graphql",
                ".hidden.graphql",
                "schema/a.graphql",
                "schema/nested/b.graphql",
                "app/a.gql",
                "app/x/b.gql",
                "app/x/c.graphql",
                "app/.hidden/d.gql",
                "app/x/.e.gql",
                "node_modules/pkg/schema.graphql",
            ],
        );
        let cases: &[(&[&str], &[&str])] = &[
            (&["./schema.graphql"], &["schema.graphql"]),
            (&["schema.graphql"], &["schema.graphql"]),
            (&["./schema/*.graphql"], &["schema/a.graphql"]),
            (&["./*.graphql"], &["b.graphql", "schema.graphql"]),
            (&["./app/**/*.gql"], &["app/a.gql", "app/x/b.gql"]),
            (
                &["**/schema.graphql"],
                &["node_modules/pkg/schema.graphql", "schema.graphql"],
            ),
            (
                &["./app/{a.gql,x/*.graphql}"],
                &["app/a.gql", "app/x/c.graphql"],
            ),
            (
                &["./{schema,b}.{graphql,gql}"],
                &["b.graphql", "schema.graphql"],
            ),
            (
                &["./{app/x/b,app/a,schema/nested/b}.{gql,graphql}"],
                &["app/a.gql", "app/x/b.gql", "schema/nested/b.graphql"],
            ),
            (
                &["./{app/{a,x/b}.gql,schema.graphql}"],
                &["app/a.gql", "app/x/b.gql", "schema.graphql"],
            ),
            (
                &["./{schema/{a,nested/b},b}.graphql"],
                &["b.graphql", "schema/a.graphql", "schema/nested/b.graphql"],
            ),
            (&["./schema/*/*.graphql"], &["schema/nested/b.graphql"]),
            (&["./app/x/../a.gql"], &["app/a.gql"]),
            (&["app/x/b.gql"], &["app/x/b.gql"]),
            (&["./app/x/*.gql"], &["app/x/b.gql"]),
            (&["./app/*/b.gql"], &["app/x/b.gql"]),
            (
                &["./app/**"],
                &[
                    "app",
                    "app/a.gql",
                    "app/x",
                    "app/x/b.gql",
                    "app/x/c.graphql",
                ],
            ),
            (&["./.hidden.graphql"], &[]),
            (&["./app/.hidden/d.gql"], &[]),
            // Character classes do not match separators.
            (&["./app[!y]a.gql"], &[]),
            (&["./app[.-0]x/b.gql"], &[]),
            (&["./app/[!y]/[a-b].gql"], &["app/x/b.gql"]),
            // The remaining pattern is taken from the glob by its length after
            // normalization, so its components can differ from the glob's.
            (&["*/{b.graphql,b///c}"], &["b.graphql"]),
            (&["*/{b.graphql,b/./c}"], &["b.graphql"]),
            (&["./missing.graphql"], &[]),
            (&["./missing/*.graphql"], &[]),
            (&["./app/missing/*.graphql"], &[]),
            // Sorted and deduplicated across globs.
            (
                &["./schema.graphql", "./b.graphql", "./*.graphql"],
                &["b.graphql", "schema.graphql"],
            ),
        ];
        // Compared as strings, as paths that differ only in `.` components are equal.
        let as_strings = |paths: &[PathBuf]| {
            paths
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        for (globs, expected) in cases {
            let paths = match_glob_files(&root, globs).unwrap();
            assert_eq!(
                as_strings(&paths),
                as_strings(&matched_by_globmatch(&root, globs)),
                "{globs:?}"
            );
            let paths = paths
                .iter()
                .map(|path| normalize_path(path.strip_prefix(&root).unwrap()))
                .collect::<Vec<_>>();
            let expected = expected.iter().map(PathBuf::from).collect::<Vec<_>>();
            assert_eq!(paths, expected, "{globs:?}");
        }
        // Relative components that cannot be resolved are rejected as in `globmatch`.
        assert!(match_glob_files(&root, &["./app/missing/x/../*.graphql"]).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn max_depth_of_globs() {
        assert_eq!(max_depth("schema.graphql"), Some(1));
        assert_eq!(max_depth("*.graphql"), Some(1));
        assert_eq!(max_depth("a/*/b.graphql"), Some(3));
        assert_eq!(max_depth("**/*.graphql"), None);
        assert_eq!(max_depth("a/**"), None);
        assert_eq!(max_depth("schema.{graphql,gql}"), Some(1));
        assert_eq!(max_depth("{a,b/c}.graphql"), Some(2));
        assert_eq!(max_depth("{b/c,a}.graphql"), Some(2));
        assert_eq!(max_depth("x/{a,b/c/d,e/f}/*.graphql"), Some(5));
        assert_eq!(max_depth("{a/b,c}/{d,e/f}"), Some(4));
        assert_eq!(max_depth("{a,b/**}/c.graphql"), None);
        assert_eq!(max_depth("{a/b/{c,d/e},f}.graphql"), None);
        assert_eq!(max_depth(r"{a\,b/c,d}.graphql"), None);
        assert_eq!(max_depth("a[!x]b.graphql"), None);
    }
}
