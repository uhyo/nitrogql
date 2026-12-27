//! Finds files matched by globs in the config.

use std::{
    fs,
    path::{Path, PathBuf, is_separator},
    sync::{
        Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use globmatch::{
    Matcher, is_hidden_entry,
    wrappers::{build_matchers, match_paths},
};

/// Maximum number of threads that walk directories. More of them hardly make it faster.
const MAX_THREADS: usize = 8;

/// Threads share their directories while the queue has fewer than this.
const MIN_QUEUED_DIRS: usize = MAX_THREADS * 2;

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
        // On Windows, `globmatch` matches case-insensitively, so a case-sensitive suffix check
        // would skip matching files.
        let suffix = if cfg!(windows) {
            ""
        } else {
            literal_suffix(matcher.rest())
        };
        let walk = Walk {
            root: &root,
            max_depth,
            matcher,
            suffix,
            is_suffix_enough: !cfg!(windows) && is_recursive_suffix(matcher.rest()),
        };
        paths.extend(walk.run());
    }
    // Stable sort keeps the representation from the earlier glob when globs overlap
    // (for example, `./app/**/*.gql` and `app/**/*.gql`).
    paths.sort();
    paths.dedup();
    Ok(paths)
}

/// Walk of the directory a glob is resolved to.
struct Walk<'a> {
    root: &'a Path,
    /// Number of path components below `root` that matching paths can have.
    max_depth: usize,
    matcher: &'a Matcher<'a, PathBuf>,
    /// What names of matching files end with. Checking it first is cheaper than the matcher.
    suffix: &'a str,
    /// Whether all files whose names end with `suffix` match.
    is_suffix_enough: bool,
}

/// Directory to read, along with its depth below the root.
type Dir = (PathBuf, usize);

/// Directories shared by the threads of a walk.
///
/// Each thread keeps the directories it finds to itself, and only shares some of them
/// when there are few here, so that threads rarely wait for each other.
struct Queue {
    state: Mutex<QueueState>,
    /// Notified when directories are added, or when there will be no more of them.
    changed: Condvar,
    /// Length of `QueueState::dirs`, to see whether there are few of them without locking.
    len: AtomicUsize,
}

struct QueueState {
    dirs: Vec<Dir>,
    /// Number of threads that have directories to read, and can add some of them to `dirs`.
    active: usize,
}

impl Queue {
    fn new(dirs: Vec<Dir>) -> Self {
        Self {
            len: AtomicUsize::new(dirs.len()),
            state: Mutex::new(QueueState { dirs, active: 0 }),
            changed: Condvar::new(),
        }
    }

    /// Returns a guard for taking directories from the queue.
    /// If the thread panics while active, dropping the guard decrements `active`
    /// so waiting threads are not left blocked.
    fn worker(&self) -> ActiveGuard<'_> {
        ActiveGuard {
            queue: self,
            active: false,
        }
    }

    /// Moves half of given directories to the queue if there are few in it.
    /// The calling thread must be counted in `QueueState::active`.
    fn share(&self, dirs: &mut Vec<Dir>) {
        if dirs.len() < 2 || self.len.load(Ordering::Relaxed) >= MIN_QUEUED_DIRS {
            return;
        }
        // If another thread is using the queue, try again after the next directory.
        let Ok(mut state) = self.state.try_lock() else {
            return;
        };
        // The first ones are closer to the root, so there tends to be more in them.
        state.dirs.extend(dirs.drain(..dirs.len() / 2));
        self.len.store(state.dirs.len(), Ordering::Relaxed);
        drop(state);
        self.changed.notify_all();
    }
}

/// Tracks whether a worker thread is counted in `QueueState::active`.
struct ActiveGuard<'a> {
    queue: &'a Queue,
    active: bool,
}

impl ActiveGuard<'_> {
    /// Takes a directory, waiting for other threads to share one if there is none.
    /// Returns `None` if all threads ran out of directories.
    fn take(&mut self) -> Option<Dir> {
        let mut state = self.queue.state.lock().unwrap();
        if std::mem::take(&mut self.active) {
            state.active -= 1;
        }
        loop {
            if let Some(dir) = state.dirs.pop() {
                self.queue.len.store(state.dirs.len(), Ordering::Relaxed);
                state.active += 1;
                self.active = true;
                return Some(dir);
            }
            if state.active == 0 {
                self.queue.changed.notify_all();
                return None;
            }
            state = self.queue.changed.wait(state).unwrap();
        }
    }
}

impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            let mut state = self.queue.state.lock().unwrap_or_else(|e| e.into_inner());
            state.active -= 1;
            if state.active == 0 {
                self.queue.changed.notify_all();
            }
        }
    }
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
        if threads == 1 {
            while let Some(dir) = dirs.pop() {
                self.read_dir(&dir, &mut dirs, &mut paths);
            }
            return paths;
        }
        let queue = Queue::new(dirs);
        thread::scope(|scope| {
            // If a thread cannot be started, go on with the ones that are there.
            let others: Vec<_> = (1..threads)
                .map_while(|_| {
                    thread::Builder::new()
                        .spawn_scoped(scope, || self.read_queued_dirs(&queue))
                        .ok()
                })
                .collect();
            paths.extend(self.read_queued_dirs(&queue));
            for thread in others {
                paths.extend(thread.join().unwrap());
            }
        });
        paths
    }

    /// Reads directories until all threads run out of them.
    fn read_queued_dirs(&self, queue: &Queue) -> Vec<PathBuf> {
        let mut paths = vec![];
        let mut local_dirs = vec![];
        let mut worker = queue.worker();
        while let Some(dir) = local_dirs.pop().or_else(|| worker.take()) {
            self.read_dir(&dir, &mut local_dirs, &mut paths);
            queue.share(&mut local_dirs);
        }
        paths
    }

    /// Reads a directory, and adds directories to read next and matching paths.
    /// What cannot be read is ignored. Symbolic links are not followed.
    fn read_dir(&self, (dir, depth): &Dir, dirs: &mut Vec<Dir>, paths: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let depth = depth + 1;
        for entry in entries.flatten() {
            let name = entry.file_name();
            if is_hidden_entry(&name) {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let is_dir = file_type.is_dir();
            let is_walked = is_dir && depth < self.max_depth;
            let has_suffix = name.as_encoded_bytes().ends_with(self.suffix.as_bytes());
            // Most files end here, before their paths are built.
            if !is_walked && !has_suffix {
                continue;
            }
            let path = entry.path();
            let is_match = has_suffix
                && (self.is_suffix_enough && !is_dir
                    || path
                        .strip_prefix(self.root)
                        .is_ok_and(|relative| self.matcher.is_match(relative.to_owned())));
            if is_match && is_walked {
                paths.push(path.clone());
                dirs.push((path, depth));
            } else if is_match {
                paths.push(path);
            } else if is_walked {
                dirs.push((path, depth));
            }
        }
    }
}

/// Characters that are not always literal in globs, along with separators.
const SPECIAL_CHARS: [char; 9] = ['*', '?', '[', ']', '{', '}', ',', '\\', '/'];

/// Returns the literal text that the last component of paths matched by a given glob ends with.
/// It is empty if there is no such text.
fn literal_suffix(glob: &str) -> &str {
    glob.rsplit(SPECIAL_CHARS).next().unwrap_or_default()
}

/// Returns whether a given glob is `**/*` followed by literal text, such as `**/*.graphql`.
/// It matches all files whose names end with the text.
fn is_recursive_suffix(glob: &str) -> bool {
    glob.strip_prefix("**/*")
        .is_some_and(|suffix| !suffix.contains(SPECIAL_CHARS))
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
            ("./app/**/*", 721),
            ("./app/**/1*.gql", 111),
        ] {
            let paths = match_glob_files(&root, &[glob]).unwrap();
            assert_eq!(paths.len(), count, "{glob}");
            assert_eq!(paths, matched_by_globmatch(&root, &[glob]), "{glob}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn matches_names_with_suffix() {
        let root = setup(
            "names_with_suffix",
            &[
                "app/a.gql",
                "app/.gql",
                "app/agql",
                "app/a.gql.ts",
                // directories that match, too
                "app/dir.gql/b.gql",
                "app/dir.gql/c.ts",
                "app/.dir.gql/d.gql",
                "app/x/日本語.gql",
                "app/x/a,b.gql",
                "app/x/{a}.gql",
                "app/Query.GQL",
                "Schema.graphql",
            ],
        );
        let expected_upper = usize::from(cfg!(windows));
        for (glob, count) in [
            ("./app/**/*.gql", 6 + expected_upper),
            ("./app/**/*gql", 7 + expected_upper),
            ("./app/**/*語.gql", 1),
            ("./app/**/*,b.gql", 1),
            ("./app/**/*.{gql,ts}", 8 + expected_upper),
            ("./app/**/*.gq[k-m]", 6 + expected_upper),
            ("./app/**/?.gql", 2),
            ("./app/*.gql", 2 + expected_upper),
            ("./app/**/*.gql/*", 2),
            ("./schema.graphql", expected_upper),
            #[cfg(unix)]
            (r"./app/**/*\}.gql", 1),
        ] {
            let paths = match_glob_files(&root, &[glob]).unwrap();
            assert_eq!(paths.len(), count, "{glob}");
            assert_eq!(paths, matched_by_globmatch(&root, &[glob]), "{glob}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn matches_names_that_are_not_utf8() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

        let root = setup("not_utf8", &["app/a.gql"]);
        for name in [b"\xff.gql".as_slice(), b".\xff.gql", b"a\n.gql"] {
            fs::write(root.join("app").join(OsStr::from_bytes(name)), "").unwrap();
        }
        for glob in ["./app/**/*.gql", "./app/*.gql", "./app/**/*.{gql,ts}"] {
            let paths = match_glob_files(&root, &[glob]).unwrap();
            // As in `globmatch`, names that are not valid UTF-8 are never hidden.
            assert_eq!(paths.len(), 4, "{glob}");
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
            // but the links themselves match.
            ("./**/*nk", 1),
        ] {
            let paths = match_glob_files(&root, &[glob]).unwrap();
            assert_eq!(paths.len(), count, "{glob}");
            assert_eq!(paths, matched_by_globmatch(&root, &[glob]), "{glob}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn suffix_of_globs() {
        assert_eq!(literal_suffix("schema.graphql"), "schema.graphql");
        assert_eq!(literal_suffix("a/b.graphql"), "b.graphql");
        assert_eq!(literal_suffix("**/*.graphql"), ".graphql");
        assert_eq!(literal_suffix("**"), "");
        assert_eq!(literal_suffix("*.{graphql,gql}"), "");
        assert_eq!(literal_suffix("{a,b}.gql"), ".gql");
        assert_eq!(literal_suffix("[ab].gql"), ".gql");
        assert_eq!(literal_suffix(r"\*.gql"), ".gql");

        assert!(is_recursive_suffix("**/*.graphql"));
        assert!(is_recursive_suffix("**/*"));
        assert!(!is_recursive_suffix("**/a.graphql"));
        assert!(!is_recursive_suffix("**/*/a.graphql"));
        assert!(!is_recursive_suffix("**/*.{graphql,gql}"));
        assert!(!is_recursive_suffix("**/*.gq?"));
        assert!(!is_recursive_suffix("a/**/*.graphql"));
        assert!(!is_recursive_suffix("*.graphql"));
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
