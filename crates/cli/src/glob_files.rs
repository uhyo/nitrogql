//! Finds files matched by globs in the config.

use std::{
    fs,
    path::{Path, PathBuf, is_separator},
    sync::{Condvar, Mutex},
    thread,
};

use globmatch::{
    Matcher, is_hidden_entry,
    wrappers::{build_matchers, match_paths},
};

/// Maximum number of threads that walk directories. More of them hardly make it faster.
const MAX_THREADS: usize = 8;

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
    for matcher in &matchers {
        let root = PathBuf::from(matcher.root());
        // Without a limit, the walk is the same as the one of `globmatch`.
        let max_depth = max_depth(matcher.rest()).unwrap_or(usize::MAX);
        let walk = Walk {
            root: &root,
            max_depth,
            matcher,
        };
        paths.extend(walk.run());
    }
    paths.sort_unstable();
    paths.dedup();
    Ok(paths)
}

/// Walk of the directory a glob is resolved to.
struct Walk<'a> {
    root: &'a Path,
    /// Number of path components below `root` that matching paths can have.
    max_depth: usize,
    matcher: &'a Matcher<'a, PathBuf>,
}

/// Directory to read, along with its depth below the root.
type Dir = (PathBuf, usize);

/// Directories shared by the threads of a walk.
struct Queue {
    dirs: Vec<Dir>,
    /// Number of threads that are reading a directory, and can add more to `dirs`.
    reading: usize,
}

impl Walk<'_> {
    /// Returns matching paths in no particular order.
    fn run(&self) -> Vec<PathBuf> {
        let mut paths = vec![];
        if is_hidden_entry(self.root) {
            // As in `globmatch`, a hidden symbolic link is skipped, but not what is in it.
            if !self.root.is_symlink() {
                return paths;
            }
        } else if self.matcher.is_match(PathBuf::new()) {
            // `**` matches the root, too.
            paths.push(self.root.to_owned());
        }
        let mut dirs = vec![(self.root.to_owned(), 0)];
        // Starting threads takes time, so do it only if there are enough directories for them.
        while dirs.len() < MAX_THREADS {
            let Some(dir) = dirs.pop() else {
                return paths;
            };
            self.read_dir(&dir, &mut dirs, &mut paths);
        }

        // This is an error on platforms without threads.
        let threads = thread::available_parallelism().map_or(1, |n| n.get().min(MAX_THREADS));
        let queue = Mutex::new(Queue { dirs, reading: 0 });
        let changed = Condvar::new();
        thread::scope(|scope| {
            // If a thread cannot be started, go on with the ones that are there.
            let others: Vec<_> = (1..threads)
                .map_while(|_| {
                    thread::Builder::new()
                        .spawn_scoped(scope, || self.read_queued_dirs(&queue, &changed))
                        .ok()
                })
                .collect();
            paths.extend(self.read_queued_dirs(&queue, &changed));
            for thread in others {
                paths.extend(thread.join().unwrap());
            }
        });
        paths
    }

    /// Reads directories in the queue until all threads run out of them.
    fn read_queued_dirs(&self, queue: &Mutex<Queue>, changed: &Condvar) -> Vec<PathBuf> {
        let mut paths = vec![];
        let mut found = vec![];
        let mut state = queue.lock().unwrap();
        loop {
            if let Some(dir) = state.dirs.pop() {
                state.reading += 1;
                drop(state);
                self.read_dir(&dir, &mut found, &mut paths);
                state = queue.lock().unwrap();
                state.dirs.append(&mut found);
                state.reading -= 1;
                changed.notify_all();
            } else if state.reading > 0 {
                state = changed.wait(state).unwrap();
            } else {
                return paths;
            }
        }
    }

    /// Reads a directory, and adds directories to read next and matching paths.
    /// What cannot be read is ignored. Symbolic links are not followed.
    fn read_dir(&self, (dir, depth): &Dir, dirs: &mut Vec<Dir>, paths: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let depth = depth + 1;
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if is_hidden_entry(&path) {
                continue;
            }
            let is_match = path
                .strip_prefix(self.root)
                .is_ok_and(|relative| self.matcher.is_match(relative.to_owned()));
            if file_type.is_dir() && depth < self.max_depth {
                dirs.push((path.clone(), depth));
            }
            if is_match {
                paths.push(path);
            }
        }
    }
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
    fn matches_files_in_many_directories() {
        let files = (0..500)
            .map(|i| format!("app/{}/{}/x/{i}.gql", i % 20, i % 100))
            .collect::<Vec<_>>();
        let root = setup(
            "many_directories",
            &files.iter().map(String::as_str).collect::<Vec<_>>(),
        );
        for (glob, count) in [
            ("./app/**/*.gql", 500),
            ("./app/*/*/x/*.gql", 500),
            ("./app/1/**/*.gql", 25),
            // `app`, and 20 + 100 + 100 directories in it, along with the files
            ("./app/**", 721),
            ("./app/*/*", 100),
            ("./app/**/*.graphql", 0),
        ] {
            let paths = match_glob_files(&root, &[glob]).unwrap();
            assert_eq!(paths.len(), count, "{glob}");
            assert_eq!(paths, matched_by_globmatch(&root, &[glob]), "{glob}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn matches_files_in_linked_directories() {
        let root = setup("linked_directories", &["a/x.gql", "a/b/y.gql"]);
        for link in ["link", ".link"] {
            std::os::unix::fs::symlink("a", root.join(link)).unwrap();
        }
        for (glob, count) in [
            ("./link/*.gql", 1),
            ("./.link/*.gql", 1),
            ("./link/**", 4),
            // without the hidden link itself
            ("./.link/**", 3),
            // Links below the root are not followed.
            ("./**/*.gql", 2),
        ] {
            let paths = match_glob_files(&root, &[glob]).unwrap();
            assert_eq!(paths.len(), count, "{glob}");
            assert_eq!(paths, matched_by_globmatch(&root, &[glob]), "{glob}");
        }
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
