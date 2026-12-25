use std::{
    pin::pin,
    task::{Context, Poll, Waker},
};

use runtime::Runtime;

mod runtime;
// Tickets let the wasm build wait on results from the JavaScript host.
// The native build waits with blocking calls instead.
#[cfg(target_os = "wasi")]
mod ticket;

#[cfg(target_os = "wasi")]
pub use ticket::{Ticket, issue_ticket};

thread_local! {
    static RUNTIME: Runtime = Runtime::new();
}

/// Spawn a future onto the runtime.
pub fn spawn<F>(future: F)
where
    F: std::future::Future<Output = ()> + 'static,
{
    RUNTIME.with(|runtime| runtime.spawn(future));
}

/// Drive the runtime until there is no more work to do.
pub fn drive() {
    RUNTIME.with(|runtime| runtime.drive());
}

/// Runs a future that never waits, and returns its output.
/// The native build blocks instead of waiting, so this can run it.
pub fn run_blocking<F: std::future::Future>(future: F) -> F::Output {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(output) => output,
        Poll::Pending => unreachable!("only the wasm build waits for futures"),
    }
}
