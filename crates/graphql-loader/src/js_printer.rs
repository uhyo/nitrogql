use nitrogql_ast::OperationDocument;
use nitrogql_config_file::Config;
use nitrogql_printer::{OperationJSPrinterOptions, print_js_for_operation_document};
use sourcemap_writer::JustWriter;

pub fn print_js(document: &OperationDocument, config: &Config) -> String {
    let mut buffer = String::new();
    let mut writer = JustWriter::new(&mut buffer);
    let options = OperationJSPrinterOptions::from_config(config);
    print_js_for_operation_document(options, document, &mut writer);
    if buffer.is_empty() {
        // Nothing is emitted for a file that only has imports. Vite ignores an empty string
        // returned from plugins and uses the GraphQL source as the module, so emit an empty module.
        return "export {};\n".to_owned();
    }
    buffer
}
