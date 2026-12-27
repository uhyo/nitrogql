//! Stdio connection to TypeScript.

use std::{
    sync::mpsc::{Receiver, channel},
    thread::{sleep, spawn},
    time::Duration,
};

use super::framing::{MessageReader, header};
use crate::stdio::{read_stdin, write_stdout};

/// Connection to TypeScript.
pub struct Connection {
    reader: MessageReader,
    input: Receiver<Vec<u8>>,
}

impl Connection {
    pub fn open() -> Self {
        Connection {
            reader: MessageReader::default(),
            input: start_reading(),
        }
    }

    /// Receives the next JSON-RPC message.
    /// Returns None if the connection is closed.
    pub fn receive(&mut self) -> Option<String> {
        loop {
            if let Some(message) = self.reader.next_message() {
                return Some(message);
            }
            let chunk = self.input.recv().ok()?;
            self.reader.push(&chunk);
        }
    }

    /// Sends a JSON-RPC message.
    pub fn send(&mut self, message: &str) {
        let data = [header(message).as_bytes(), message.as_bytes()].concat();
        if let Err(err) = write_stdout(&data) {
            log::error!("Failed to write stdout: {err}");
        }
    }
}

/// Reads stdin in another thread and returns its chunks.
///
/// This notices that TypeScript has closed the connection even while the content mapper is waiting
/// for a config file that never finishes, or for TypeScript to read the output.
/// Otherwise the process could stay alive forever.
fn start_reading() -> Receiver<Vec<u8>> {
    let (sender, receiver) = channel();
    spawn(move || {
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
        sleep(EXIT_TIMEOUT);
        exit_immediately();
    });
    receiver
}

/// Time to handle the remaining messages after the connection is closed.
const EXIT_TIMEOUT: Duration = Duration::from_secs(1);

/// Exits without waiting for other threads.
/// `process.exit` of Node.js waits for workers, which may be blocked by writing to stderr.
fn exit_immediately() -> ! {
    #[cfg(unix)]
    // Safety: this does not run anything else in this process.
    unsafe {
        libc::_exit(0)
    }
    #[cfg(not(unix))]
    std::process::exit(0)
}
