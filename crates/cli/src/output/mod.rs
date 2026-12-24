use std::{io, path::PathBuf};

use json_writer::JSONObjectWriter;

mod file_kind;

pub use file_kind::{InputFileKind, OutputFileKind};
use nitrogql_error::{PositionedError, print_positioned_error};

use crate::{
    file_store::FileStore,
    stdio::{print_error_line, write_stdout},
};

/// Struct that keeps track of all outputs.
pub struct CliOutput {
    commands_run: Vec<String>,
    command_error: Option<(Option<String>, String)>,
    check_errors: Vec<(file_kind::InputFileKind, PositionedError)>,
    generated_files: Vec<(file_kind::OutputFileKind, PathBuf)>,
}

impl CliOutput {
    /// Create an empty set.
    pub fn new() -> Self {
        Self {
            commands_run: Vec::new(),
            command_error: None,
            check_errors: Vec::new(),
            generated_files: Vec::new(),
        }
    }

    /// Indicates that a command is run.
    pub fn command_run(&mut self, command_name: String) {
        self.commands_run.push(command_name);
    }

    /// Add a command error.
    pub fn command_error(&mut self, command_name: Option<String>, error: String) {
        self.command_error = Some((command_name, error));
    }

    /// Add a generated file.
    pub fn generated_file(&mut self, kind: OutputFileKind, path: PathBuf) {
        self.generated_files.push((kind, path));
    }

    /// Output for human consumption.
    pub fn human_output(self, file_store: &FileStore) {
        if !self.check_errors.is_empty() {
            let (schema_errors, operation_errors): (Vec<_>, Vec<_>) = self
                .check_errors
                .into_iter()
                .partition(|(kind, _)| match kind {
                    InputFileKind::Schema => true,
                    InputFileKind::Operation => false,
                });
            if !schema_errors.is_empty() {
                print_error_line(&format!(
                    "Found {} error{} in schema:",
                    schema_errors.len(),
                    if schema_errors.len() > 1 { "s" } else { "" }
                ));
                for (_, error) in schema_errors {
                    print_error_line(&print_positioned_error(&error, file_store).to_string());
                }
                print_error_line("");
            }
            if !operation_errors.is_empty() {
                print_error_line(&format!(
                    "Found {} error{} in operations:",
                    operation_errors.len(),
                    if operation_errors.len() > 1 { "s" } else { "" }
                ));
                for (_, error) in operation_errors {
                    print_error_line(&print_positioned_error(&error, file_store).to_string());
                }
                print_error_line("");
            }
        }
        if let Some((command_name, error)) = self.command_error {
            match command_name {
                Some(command_name) => {
                    print_error_line(&format!("Error in command '{command_name}':\n{error}"));
                }
                None => print_error_line(&format!("Error:\n{error}")),
            }
        }
    }

    /// Output with JSON format.
    pub fn json_output(self, file_store: &FileStore) -> io::Result<()> {
        write_stdout(format!("{}\n", self.json_string(file_store)).as_bytes())
    }

    /// Returns output in json format.
    pub fn json_string(self, file_store: &FileStore) -> String {
        let mut buffer = String::new();
        let mut writer = JSONObjectWriter::new(&mut buffer);
        if let Some((command, message)) = self.command_error {
            let mut obj = writer.object("error");
            obj.value("command", command.as_ref());
            obj.value("message", &message);
        }
        // Syntax errors are reported as check errors even if the check command is not run.
        if self.commands_run.iter().any(|c| c == "check") || !self.check_errors.is_empty() {
            let mut obj = writer.object("check");
            let mut errors = obj.array("errors");
            for (kind, error) in self.check_errors {
                let position = error.position().unwrap_or_default();
                let file = (!position.builtin)
                    .then(|| file_store.get_file(position.file))
                    .flatten();
                let mut obj = errors.object();
                obj.value("fileType", &kind.to_string());
                match file {
                    Some((path, _, _)) => {
                        let mut obj = obj.object("file");
                        obj.value("path", &path.to_string_lossy());
                        obj.value("line", position.line as u32);
                        obj.value("column", position.column as u32);
                    }
                    None => obj.value("file", None::<&bool>),
                }
                let code = error.code().map(|code| code.to_string());
                obj.value("code", code.as_deref());
                obj.value("message", &error.into_inner().to_string());
            }
        }
        if self.commands_run.iter().any(|c| c == "generate") {
            let mut obj = writer.object("generate");
            let mut files = obj.array("files");
            for (kind, path) in self.generated_files {
                let mut obj = files.object();
                obj.value("fileType", &kind.to_string());
                obj.value("path", &path.to_string_lossy());
            }
        }
        writer.end();
        buffer
    }

    /// Output in rdjson format.
    pub fn rdjson_output(self, file_store: &FileStore) -> io::Result<()> {
        write_stdout(format!("{}\n", self.rdjson_string(file_store)).as_bytes())
    }

    /// Returns output in rdjson format.
    pub fn rdjson_string(self, file_store: &FileStore) -> String {
        let mut buffer = String::new();
        let mut writer = JSONObjectWriter::new(&mut buffer);
        {
            let mut source = writer.object("source");
            source.value("name", "nitrogql");
            source.value("url", "https://nitrogql.vercel.app/");
        }
        writer.value("severity", "ERROR");
        {
            let mut diagnostics = writer.array("diagnostics");
            for (_, error) in self.check_errors {
                let mut obj = diagnostics.object();
                let position = error.position().unwrap_or_default();
                if let Some(code) = error.code() {
                    let mut obj = obj.object("code");
                    obj.value("value", &code.to_string());
                    obj.value("url", &code.url());
                }
                obj.value("message", &error.into_inner().to_string());
                {
                    let mut location = obj.object("location");
                    let file = (!position.builtin)
                        .then(|| file_store.get_file(position.file))
                        .flatten();
                    if let Some((path, _, _)) = file {
                        location.value("path", &path.to_string_lossy());
                        let mut range = location.object("range");
                        let mut start = range.object("start");
                        start.value("line", position.line as u32 + 1);
                        start.value("column", position.column as u32 + 1);
                    }
                }
            }
        }
        writer.end();
        buffer
    }
}

impl Extend<(InputFileKind, PositionedError)> for CliOutput {
    fn extend<T: IntoIterator<Item = (InputFileKind, PositionedError)>>(&mut self, iter: T) {
        self.check_errors.extend(iter);
    }
}
