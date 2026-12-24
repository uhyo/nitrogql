//! Stdio connection to TypeScript.
//!
//! The native build reads stdin and writes stdout itself.
//! The wasm build relies on the JavaScript host, which owns stdio as the wasm
//! module cannot wait for input without blocking the host.
//! Both builds frame messages here.

use super::framing::{MessageReader, header};
#[cfg(not(target_os = "wasi"))]
use crate::stdio::{read_stdin, write_stdout};

#[cfg(target_os = "wasi")]
#[link(wasm_import_module = "nitrogql_helper/content_mapper")]
unsafe extern "C" {
    /// Requests the next chunk of input. Result is asynchronously provided to given ticket.
    /// Ticket fails when the input is closed.
    fn read_input(ticket_handle: u32);
    /// Writes given bytes to the output.
    fn write_output(data_ptr: *const u8, data_len: usize);
}

/// Connection to TypeScript.
pub struct Connection {
    reader: MessageReader,
    #[cfg(not(target_os = "wasi"))]
    input: std::sync::mpsc::Receiver<Vec<u8>>,
}

impl Connection {
    pub fn open() -> Self {
        Connection {
            reader: MessageReader::default(),
            #[cfg(not(target_os = "wasi"))]
            input: start_reading(),
        }
    }

    /// Receives the next JSON-RPC message.
    /// Returns None if the connection is closed.
    pub async fn receive(&mut self) -> Option<String> {
        loop {
            if let Some(message) = self.reader.next_message() {
                return Some(message);
            }
            let chunk = self.read_chunk().await?;
            self.reader.push(&chunk);
        }
    }

    /// Reads the next chunk of input.
    /// Returns None if the input is closed.
    #[cfg(target_os = "wasi")]
    async fn read_chunk(&self) -> Option<Vec<u8>> {
        let ticket = nitrogql_async_runtime::issue_ticket();
        unsafe { read_input(ticket.id.into()) };
        ticket.await.ok()
    }

    /// Reads the next chunk of input.
    /// Returns None if the input is closed.
    #[cfg(not(target_os = "wasi"))]
    async fn read_chunk(&self) -> Option<Vec<u8>> {
        // Blocking is fine, as there is no other work to do while waiting for a message.
        self.input.recv().ok()
    }

    /// Sends a JSON-RPC message.
    pub fn send(&mut self, message: &str) {
        write(&[header(message).as_bytes(), message.as_bytes()]);
    }
}

/// Reads stdin in another thread and returns its chunks.
///
/// This notices that TypeScript has closed the connection even while the content mapper is waiting
/// for a config file that never finishes, or for TypeScript to read the output.
/// Otherwise the process could stay alive forever.
#[cfg(not(target_os = "wasi"))]
fn start_reading() -> std::sync::mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = vec![0; 64 * 1024];
        loop {
            match read_stdin(&mut buffer) {
                Ok(0) => break,
                Ok(len) => {
                    if sender.send(buffer[..len].to_vec()).is_err() {
                        break;
                    }
                }
                Err(err) => {
                    log::error!("Failed to read stdin: {err}");
                    break;
                }
            }
        }
        // The content mapper finishes by itself when it has handled the remaining messages.
        drop(sender);
        std::thread::sleep(EXIT_TIMEOUT);
        exit_immediately();
    });
    receiver
}

/// Time to handle the remaining messages after the connection is closed.
#[cfg(not(target_os = "wasi"))]
const EXIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(1);

/// Exits without waiting for other threads.
/// `process.exit` of Node.js waits for workers, which may be blocked by writing to stderr.
#[cfg(not(target_os = "wasi"))]
fn exit_immediately() -> ! {
    #[cfg(unix)]
    // Safety: this does not run anything else in this process.
    unsafe {
        libc::_exit(0)
    }
    #[cfg(not(unix))]
    std::process::exit(0)
}

/// Writes given parts to the output in order.
#[cfg(target_os = "wasi")]
fn write(parts: &[&[u8]]) {
    for part in parts {
        unsafe { write_output(part.as_ptr(), part.len()) };
    }
}

/// Writes given parts to the output in order.
#[cfg(not(target_os = "wasi"))]
fn write(parts: &[&[u8]]) {
    if let Err(err) = write_stdout(&parts.concat()) {
        log::error!("Failed to write stdout: {err}");
    }
}
