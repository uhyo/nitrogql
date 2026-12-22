//! Stdio connection to TypeScript.

use std::io::{ErrorKind, Read, Write, stdin, stdout};

use super::framing::{MessageReader, header};

/// Connection to TypeScript.
#[derive(Default)]
pub struct Connection {
    reader: MessageReader,
}

impl Connection {
    /// Receives the next JSON-RPC message.
    /// Returns None if the connection is closed.
    pub fn receive(&mut self) -> Option<String> {
        loop {
            if let Some(message) = self.reader.next_message() {
                return Some(message);
            }
            let chunk = read_chunk()?;
            self.reader.push(&chunk);
        }
    }

    /// Sends a JSON-RPC message.
    pub fn send(&mut self, message: &str) {
        write(&[header(message).as_bytes(), message.as_bytes()]);
    }
}

/// Reads the next chunk of input.
/// Returns None if the input is closed.
fn read_chunk() -> Option<Vec<u8>> {
    // Blocking is fine, as there is no other work to do while waiting for a message.
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match stdin().read(&mut buffer) {
            Ok(0) => return None,
            Ok(len) => {
                buffer.truncate(len);
                return Some(buffer);
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(err) => {
                log::error!("Failed to read stdin: {err}");
                return None;
            }
        }
    }
}

/// Writes given parts to the output in order.
fn write(parts: &[&[u8]]) {
    let mut stdout = stdout().lock();
    let result = parts
        .iter()
        .try_for_each(|part| stdout.write_all(part))
        .and_then(|()| stdout.flush());
    if let Err(err) = result {
        log::error!("Failed to write stdout: {err}");
    }
}
