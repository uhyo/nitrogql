use crate::base64_vlq::base64_vlq_into;

pub struct MappingWriter {
    buffer: String,
    last_generated_line: usize,
    last_generated_column: usize,
    last_original_line: usize,
    last_original_column: usize,
    last_name_index: usize,
    last_file_index: usize,
}

impl MappingWriter {
    pub fn new() -> Self {
        MappingWriter {
            buffer: String::new(),
            last_generated_line: 0,
            last_generated_column: 0,
            last_original_line: 0,
            last_original_column: 0,
            last_name_index: 0,
            last_file_index: 0,
        }
    }

    pub fn into_buffer(self) -> String {
        self.buffer
    }

    pub fn add_entry(
        &mut self,
        generated_line: usize,
        generated_column: usize,
        original_line: usize,
        original_column: usize,
        source_file_index: usize,
        name_index: Option<usize>,
    ) {
        let is_newline = self.last_generated_line != generated_line;
        for _ in self.last_generated_line..generated_line {
            self.buffer.push(';');
        }

        if is_newline {
            base64_vlq_into(generated_column as isize, &mut self.buffer);
        } else {
            self.buffer.push(',');
            let column_diff = (generated_column as isize) - (self.last_generated_column as isize);
            base64_vlq_into(column_diff, &mut self.buffer);
        }

        let source_file_diff = (source_file_index as isize) - (self.last_file_index as isize);
        base64_vlq_into(source_file_diff, &mut self.buffer);

        let original_line_diff = (original_line as isize) - (self.last_original_line as isize);
        base64_vlq_into(original_line_diff, &mut self.buffer);
        // Seems like this calc is done in a inter-line manner
        let original_column_diff =
            (original_column as isize) - (self.last_original_column as isize);

        base64_vlq_into(original_column_diff, &mut self.buffer);

        if let Some(name_index) = name_index {
            let name_index_diff = (name_index as isize) - (self.last_name_index as isize);
            base64_vlq_into(name_index_diff, &mut self.buffer);
            self.last_name_index = name_index;
        }

        self.last_generated_line = generated_line;
        self.last_generated_column = generated_column;
        self.last_original_line = original_line;
        self.last_original_column = original_column;
        self.last_file_index = source_file_index;
    }
}
