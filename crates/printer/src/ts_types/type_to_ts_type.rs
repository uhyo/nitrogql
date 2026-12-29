use nitrogql_ast::r#type::{NamedType, Type};
use sourcemap_writer::SourceMapWriter;

use super::super::ts_types::TSType;

pub fn get_ts_type_of_type(ty: &Type, map_name: impl FnOnce(&NamedType) -> TSType) -> TSType {
    let (ty, nullable) = get_ts_type_of_type_impl(ty, map_name);
    if nullable {
        TSType::Union(vec![ty, TSType::Null])
    } else {
        ty
    }
}

/// Variant of `get_ts_type_of_type` that does not add `| null`
/// even if given type is nullable.
pub fn get_ts_type_of_type_non_null(
    ty: &Type,
    map_name: impl FnOnce(&NamedType) -> TSType,
) -> TSType {
    let (ty, _) = get_ts_type_of_type_impl(ty, map_name);
    ty
}

/// Prints the TypeScript type of given type. Arrays in it are readonly if `readonly` is true.
/// The output is the same as printing the result of `get_ts_type_of_type`,
/// but this does not allocate the type.
pub fn print_ts_type_of_type<'a>(
    ty: &Type,
    readonly: bool,
    map_name: &impl Fn(&NamedType) -> &'a str,
    writer: &mut impl SourceMapWriter,
) {
    if print_ts_type_of_type_impl(ty, readonly, map_name, writer) {
        writer.write(" | null");
    }
}

/// Returns the nullability flag
fn print_ts_type_of_type_impl<'a>(
    ty: &Type,
    readonly: bool,
    map_name: &impl Fn(&NamedType) -> &'a str,
    writer: &mut impl SourceMapWriter,
) -> bool {
    match ty {
        Type::Named(name) => {
            writer.write(map_name(name));
            true
        }
        Type::List(ty) => {
            writer.write(if readonly { "readonly (" } else { "(" });
            print_ts_type_of_type(&ty.r#type, readonly, map_name, writer);
            writer.write(")[]");
            true
        }
        Type::NonNull(ty) => {
            print_ts_type_of_type_impl(&ty.r#type, readonly, map_name, writer);
            false
        }
    }
}

/// With nullability flag
fn get_ts_type_of_type_impl(
    ty: &Type,
    map_name: impl FnOnce(&NamedType) -> TSType,
) -> (TSType, bool) {
    match ty {
        Type::Named(name) => (map_name(name), true),
        Type::List(ty) => (
            TSType::Array(Box::new(get_ts_type_of_type(&ty.r#type, map_name))),
            true,
        ),
        Type::NonNull(ty) => {
            let (tsty, _) = get_ts_type_of_type_impl(&ty.r#type, map_name);
            (tsty, false)
        }
    }
}
