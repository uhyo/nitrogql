//! Input and output of the CLI.
//!
//! Do not use `println!` and `eprintln!`, as they panic in cases that are not errors for the CLI:
//!
//! - The reader closes the pipe early, like `nitrogql check | head`.
//!   This does not end the process, as Node.js ignores SIGPIPE.
//! - The pipe is full (or empty for stdin) and non-blocking. Any process that shares the pipe
//!   can make it so at any time. Node.js does it when `process.stdout` and others are used.

use std::io::{self, ErrorKind, Write, stderr, stdout};

/// Writes to stdout.
pub fn write_stdout(data: &[u8]) -> io::Result<()> {
    write_all(stdout().lock(), Stream::Stdout, data)
}

/// Writes a line to stderr.
pub fn print_error_line(line: &str) {
    // There is nowhere to report an error to.
    let _ = write_all(
        stderr().lock(),
        Stream::Stderr,
        format!("{line}\n").as_bytes(),
    );
}

/// Reads from stdin. Returns 0 if it is closed.
#[cfg(not(target_os = "wasi"))]
pub fn read_stdin(buffer: &mut [u8]) -> io::Result<usize> {
    use std::io::{Read, stdin};

    retry(Stream::Stdin, || stdin().read(buffer))
}

#[derive(Clone, Copy)]
enum Stream {
    #[cfg(not(target_os = "wasi"))]
    Stdin,
    Stdout,
    Stderr,
}

/// Writes all data and flushes. It is not an error if the reader has closed the stream.
fn write_all(mut writer: impl Write, stream: Stream, mut data: &[u8]) -> io::Result<()> {
    let mut write = || {
        while !data.is_empty() {
            match retry(stream, || writer.write(data))? {
                0 => return Err(ErrorKind::WriteZero.into()),
                len => data = &data[len..],
            }
        }
        retry(stream, || writer.flush())
    };
    match write() {
        Err(err) if err.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

/// Repeats an operation on a stream until it is done, even if the stream is non-blocking.
fn retry<T>(stream: Stream, mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match operation() {
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            Err(err) if err.kind() == ErrorKind::WouldBlock && cfg!(unix) => wait(stream),
            result => return result,
        }
    }
}

/// Waits until a stream is ready.
#[cfg(unix)]
fn wait(stream: Stream) {
    use std::{thread::sleep, time::Duration};

    let (fd, events) = match stream {
        Stream::Stdin => (libc::STDIN_FILENO, libc::POLLIN),
        Stream::Stdout => (libc::STDOUT_FILENO, libc::POLLOUT),
        Stream::Stderr => (libc::STDERR_FILENO, libc::POLLOUT),
    };
    let mut poll_fd = libc::pollfd {
        fd,
        events,
        revents: 0,
    };
    // Safety: `poll_fd` is valid during the call.
    let result = unsafe { libc::poll(&mut poll_fd, 1, -1) };
    // Some devices do not support `poll`.
    if result == -1 || poll_fd.revents & libc::POLLNVAL != 0 {
        sleep(Duration::from_millis(5));
    }
}

/// Streams are always blocking.
#[cfg(not(unix))]
fn wait(_: Stream) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Accepts a few bytes at a time, and returns given error before each write.
    struct Writer {
        written: Vec<u8>,
        error: ErrorKind,
        failed: bool,
    }

    impl Writer {
        fn new(error: ErrorKind) -> Self {
            Writer {
                written: vec![],
                error,
                failed: false,
            }
        }
    }

    impl Write for Writer {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.failed = !self.failed;
            if self.failed {
                return Err(self.error.into());
            }
            let len = data.len().min(3);
            self.written.extend(&data[..len]);
            Ok(len)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn retries_interrupted_writes() {
        let mut writer = Writer::new(ErrorKind::Interrupted);
        write_all(&mut writer, Stream::Stdout, b"0123456789").unwrap();
        assert_eq!(writer.written, b"0123456789");
    }

    #[test]
    fn ignores_closed_pipe() {
        let mut writer = Writer::new(ErrorKind::BrokenPipe);
        write_all(&mut writer, Stream::Stdout, b"0123456789").unwrap();
        assert_eq!(writer.written, b"");
    }

    #[test]
    fn reports_other_errors() {
        let mut writer = Writer::new(ErrorKind::StorageFull);
        let err = write_all(&mut writer, Stream::Stdout, b"0123456789").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::StorageFull);
    }
}
