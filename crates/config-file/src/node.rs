use std::{cell::Cell, io, path::Path, sync::OnceLock};

/// Node.js that runs JavaScript code for nitrogql.
pub trait NodeHost: Send + Sync {
    /// Runs given string as JavaScript code, and returns the value exported as default export.
    /// Value is serialized as JSON.
    fn run(&self, code: &str) -> io::Result<String>;
    /// Starts a session. Code run in a session shares one worker.
    fn begin_session(&self);
    /// Ends the session started by `begin_session`.
    fn end_session(&self);
}

static HOST: OnceLock<Box<dyn NodeHost>> = OnceLock::new();

/// Sets Node.js used by `run_node`. Only the first call takes effect.
pub fn set_node_host(host: Box<dyn NodeHost>) {
    let _ = HOST.set(host);
}

thread_local! {
    /// Depth of nested sessions. The host only sees the outermost one.
    static SESSION_DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// While a session is alive, code run with `run_node` shares one Node.js worker.
///
/// Otherwise, each code runs in a new worker, so that changed files are loaded again.
/// The content mapper loads a project in a session, and the CLI runs in one session.
/// Sessions can be nested; the session lasts until the outermost one ends.
pub struct NodeSession(());

impl NodeSession {
    pub fn begin() -> Self {
        let depth = SESSION_DEPTH.get();
        SESSION_DEPTH.set(depth + 1);
        if depth == 0
            && let Some(host) = HOST.get()
        {
            host.begin_session();
        }
        NodeSession(())
    }
}

impl Drop for NodeSession {
    fn drop(&mut self) {
        let depth = SESSION_DEPTH.get();
        SESSION_DEPTH.set(depth.saturating_sub(1));
        if depth == 1
            && let Some(host) = HOST.get()
        {
            host.end_session();
        }
    }
}

/// Runs given string as JavaScript code, and returns the value exported as default export.
/// Value is serialized as JSON.
pub fn run_node(code: &str) -> io::Result<String> {
    HOST.get()
        .ok_or_else(|| io::Error::other("Node.js is not available"))?
        .run(code)
}

/// Load the default export of a JS file by executing it and returning the `module.exports` value.
pub fn load_default_from_js_file(path: &Path) -> io::Result<String> {
    run_node(&format!(
        r#"
import {{ pathToFileURL }} from "url";
const config = (await import(pathToFileURL("{}").toString())).default;
export default config?.default ?? config;
"#,
        path.to_string_lossy().escape_default()
    ))
}
