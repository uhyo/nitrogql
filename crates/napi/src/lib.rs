//! Node.js addon that runs the nitrogql CLI in the process of Node.js.

use std::{
    io::{self, Write, stdout},
    panic::catch_unwind,
    sync::{
        Mutex, OnceLock,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use napi::{
    Status,
    threadsafe_function::{ThreadsafeFunction, ThreadsafeFunctionCallMode},
};
use napi_derive::napi;
use nitrogql_async_runtime::run_blocking;
use nitrogql_config_file::{NodeHost, set_node_host};

/// The CLI builds large ASTs and exits soon, so much of its time is spent on page faults.
/// mimalloc makes them fewer by using huge pages. The allocator of musl is slow as well.
#[cfg(target_os = "linux")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Function that is called without an error argument.
type Callback<T> = ThreadsafeFunction<T, (), T, Status, false>;

/// Request to the JavaScript side.
#[napi(string_enum = "camelCase")]
pub enum RequestKind {
    BeginSession,
    EndSession,
    /// Runs `code` as an ES module. `reply` must be called with the result.
    Run,
}

#[napi(object)]
pub struct Request {
    pub kind: RequestKind,
    pub code: Option<String>,
}

/// Sends replies to the thread that runs the CLI.
static REPLY: OnceLock<Sender<Result<String, String>>> = OnceLock::new();

struct JsHost {
    on_request: Callback<Request>,
    replies: Mutex<Receiver<Result<String, String>>>,
}

impl JsHost {
    fn request(&self, kind: RequestKind, code: Option<String>) {
        self.on_request.call(
            Request { kind, code },
            ThreadsafeFunctionCallMode::NonBlocking,
        );
    }
}

impl NodeHost for JsHost {
    fn begin_session(&self) {
        self.request(RequestKind::BeginSession, None);
    }

    fn end_session(&self) {
        self.request(RequestKind::EndSession, None);
    }

    fn run(&self, code: &str) -> io::Result<String> {
        self.request(RequestKind::Run, Some(code.to_owned()));
        self.replies
            .lock()
            .map_err(|err| io::Error::other(err.to_string()))?
            .recv()
            .map_err(io::Error::other)?
            .map_err(io::Error::other)
    }
}

/// Makes stdio blocking, as `println!` of dependencies (the logger enabled by `RUST_LOG`) expects.
/// Node.js makes pipes non-blocking if something initializes `process.stdin` and others.
/// This can happen later too, so the CLI itself does not rely on this.
#[cfg(unix)]
fn make_stdio_blocking() {
    for fd in [libc::STDIN_FILENO, libc::STDOUT_FILENO, libc::STDERR_FILENO] {
        // Safety: these only read and write flags of the file descriptor.
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFL);
            if flags != -1 && flags & libc::O_NONBLOCK != 0 {
                libc::fcntl(fd, libc::F_SETFL, flags & !libc::O_NONBLOCK);
            }
        }
    }
}

/// Runs the CLI with given arguments, including the program name, in another thread.
/// `on_exit` is called with the exit code. This can be called only once in a process.
#[napi]
pub fn start(
    args: Vec<String>,
    on_request: Callback<Request>,
    on_exit: Callback<i32>,
) -> napi::Result<()> {
    let (sender, receiver) = channel();
    if REPLY.set(sender).is_err() {
        return Err(napi::Error::from_reason("nitrogql is already started"));
    }
    #[cfg(unix)]
    make_stdio_blocking();
    set_node_host(Box::new(JsHost {
        on_request,
        replies: Mutex::new(receiver),
    }));
    thread::Builder::new()
        // Same as the main thread on Linux and macOS.
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            // 101 is the exit code of Rust programs that panicked.
            let code = catch_unwind(|| run_blocking(nitrogql_cli::run(args))).unwrap_or(101);
            let _ = stdout().flush();
            on_exit.call(code, ThreadsafeFunctionCallMode::NonBlocking);
        })?;
    Ok(())
}

/// Gives the result of a `run` request as JSON, or an error message.
#[napi]
pub fn reply(result: Option<String>, error: Option<String>) {
    if let Some(sender) = REPLY.get() {
        let _ = sender.send(result.ok_or_else(|| error.unwrap_or_default()));
    }
}
