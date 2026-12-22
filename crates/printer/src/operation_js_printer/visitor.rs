use std::convert::Infallible;

use sourcemap_writer::SourceMapWriter;

use crate::operation_base_printer::{
    OperationPrinterVisitor, PrintFragmentContext, PrintOperationContext,
};

use super::printers::{print_fragment_runtime, print_operation_runtime};

pub struct OperationJSPrinterVisitor {}

impl OperationJSPrinterVisitor {
    pub fn new() -> Self {
        Self {}
    }
}

impl OperationPrinterVisitor for OperationJSPrinterVisitor {
    type Error = Infallible;
    fn print_header(&self, _writer: &mut impl SourceMapWriter) {}
    fn print_trailer(&self, _writer: &mut impl SourceMapWriter) {}
    fn print_operation_definition(
        &self,
        context: PrintOperationContext,
        writer: &mut impl SourceMapWriter,
    ) -> Result<(), Self::Error> {
        let operation = &context.operation;
        if context.exported {
            writer.write("export ");
        }
        writer.write("const ");
        writer.write_for(
            &context.operation_names.operation_variable_name,
            &operation.name_pos(),
        );
        writer.write(" = ");
        print_operation_runtime(writer, operation, context.fragments, context.json_shadowed);
        writer.write(";\n\n");
        Ok(())
    }

    fn print_fragment_definition(
        &self,
        context: PrintFragmentContext,
        writer: &mut impl SourceMapWriter,
    ) -> Result<(), Self::Error> {
        let fragment = context.fragment;
        if !context.exported {
            // Fragments imported from other files are not exported from this module,
            // and documents that use them already include their definitions.
            // Their runtime values would be dead code, so we do not emit them.
            return Ok(());
        }
        // TODO: implementation is duplicated from operation_type_printer
        writer.write("export ");
        writer.write("const ");

        writer.write_for(context.var_name, &fragment.name);
        writer.write(" = ");
        print_fragment_runtime(writer, fragment, context.fragments, context.json_shadowed);
        writer.write(";\n\n");
        Ok(())
    }
    fn print_default_exported_operation_definition(
        &self,
        context: PrintOperationContext,
        writer: &mut impl SourceMapWriter,
    ) {
        writer.write("export { ");
        writer.write(&context.operation_names.operation_variable_name);
        writer.write(" as default };\n\n");
    }
}
