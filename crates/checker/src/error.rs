use std::fmt::Display;

use thiserror::Error;

use nitrogql_ast::{base::Pos, operation::OperationType};
use nitrogql_error::{ErrorCode, PositionedError};

#[derive(Debug)]
pub struct CheckError {
    pub position: Pos,
    pub message: CheckErrorMessage,
    pub additional_info: Vec<(Pos, CheckErrorMessage)>,
}

impl CheckError {
    pub fn with_additional_info(
        mut self,
        infos: impl IntoIterator<Item = (Pos, CheckErrorMessage)>,
    ) -> Self {
        self.additional_info.extend(infos);
        self
    }
}

#[derive(Error, Debug)]
pub enum CheckErrorMessage {
    // errors for both
    #[error("Directive '{name}' is not defined")]
    UnknownDirective { name: String },
    #[error("Directive '{name}' is not allowed for this location")]
    DirectiveLocationNotAllowed { name: String },
    #[error("Repeated application of directive '{name}' is not allowed")]
    RepeatedDirective { name: String },
    #[error("This {kind} does not accept arguments")]
    ArgumentsNotNeeded { kind: &'static str },
    #[error("Required argument '{name}' is not specified")]
    RequiredArgumentNotSpecified { name: String },
    #[error("This value does not match expected type '{type}' ")]
    TypeMismatch { r#type: String },
    #[error("Variable '${name}' is not defined")]
    UnknownVariable { name: String },
    #[error("'{member}' is a member of enum {enum}")]
    UnknownEnumMember { member: String, r#enum: String },
    #[error("Argument '{name}' is not defined")]
    UnknownArgument { name: String },
    #[error("Field '{name}' is required")]
    RequiredFieldNotSpecified { name: String },
    #[error("Field '{name}' is not defined")]
    UnknownField { name: String },
    // errors for type system
    #[error("Name that starts with '__' is reserved")]
    UnscoUnsco,
    #[error("Name '{name}' is duplicated")]
    DuplicatedName { name: String },
    #[error("Type '{name}' is not defined")]
    UnknownType { name: String },
    #[error("Directive '{name}' is recursing")]
    RecursingDirective { name: String },
    #[error("Output type '{name}' is not allowed here")]
    NoOutputType { name: String },
    #[error("Input type '{name}' is not allowed here")]
    NoInputType { name: String },
    #[error("'{name}' is not an interface")]
    NotInterface { name: String },
    #[error("This type must implement interface '{name}'")]
    InterfaceNotImplemented { name: String },
    #[error("Interface must not implement itself")]
    NoImplementSelf,
    #[error("This type must have a field '{field_name}' from interface '{interface_name}'")]
    InterfaceFieldNotImplemented {
        field_name: String,
        interface_name: String,
    },
    #[error("Type of this field does not match the same field from interface '{interface_name}'")]
    FieldTypeMisMatchWithInterface { interface_name: String },
    #[error("This field must have an argument '{argument_name}' from interface '{interface_name}'")]
    InterfaceArgumentNotImplemented {
        argument_name: String,
        interface_name: String,
    },
    #[error(
        "Type of this argument does not match the same argument from interface '{interface_name}'"
    )]
    ArgumentTypeMisMatchWithInterface { interface_name: String },
    #[error(
        "Type of this argument must be nullable because it is not in the same field from interface '{interface_name}'"
    )]
    ArgumentTypeNonNullAgainstInterface { interface_name: String },
    #[error("'{member_name}' is not an object type")]
    NonObjectTypeUnionMember { member_name: String },
    #[error("Field of @oneOf input object must not be of non-null type")]
    OneOfFieldNotNullable,
    #[error("Field of @oneOf input object must not have a default value")]
    OneOfFieldWithDefaultValue,
    #[error("Type '{name}' must have at least one field")]
    TypeWithoutFields { name: String },
    #[error("Union '{name}' must have at least one member")]
    UnionWithoutMembers { name: String },
    // errors for operation
    #[error("Unnamed operation must be the only operation in this document")]
    UnNamedOperationMustBeSingle,
    #[error("Duplicate {} name", operation_type.as_str())]
    DuplicateOperationName { operation_type: OperationType },
    #[error("Duplicate fragment name")]
    DuplicateFragmentName { other_position: Pos },
    #[error("Root type for {} operation is not defined", operation_type.as_str())]
    NoRootType { operation_type: OperationType },
    #[error("Cannot select fields of {kind} '{name}'")]
    SelectionOnInvalidType { kind: TypeKind, name: String },
    #[error("Must specify selection set for field '{name}'")]
    MustSpecifySelectionSet { name: String },
    #[error("Field '{field_name}' is not found on type '{type_name}'")]
    FieldNotFound {
        field_name: String,
        type_name: String,
    },
    #[error("Duplicated variable name '{name}'")]
    DuplicatedVariableName { name: String },
    #[error("Type '{name}' is not a valid fragment target")]
    InvalidFragmentTarget { name: String },
    #[error("Fragment '{name}' is not defined")]
    UnknownFragment { name: String },
    #[error("Fragment condition '{condition}' never matches scope type '{scope}'")]
    FragmentConditionNeverMatches { condition: String, scope: String },
    #[error("Recursing application of fragment '{name}'")]
    RecursingFragmentSpread { name: String },
    #[error("Subscription operation must have exactly one root field")]
    SubscriptionMustHaveExactlyOneRootField,
    #[error("Value of @oneOf input object '{name}' must have exactly one field")]
    OneOfInputNotExactlyOneField { name: String },
    #[error("Field '{field}' of @oneOf input object must not be null")]
    OneOfInputNullValue { field: String },
    #[error("Variable '${name}' used for a field of @oneOf input object must be of non-null type")]
    OneOfInputNullableVariable { name: String },
    #[error("Fields '{name}' conflict because {reason}")]
    FieldsConflict {
        name: String,
        reason: FieldConflictReason,
    },
    // Error that should be checked in type system check phase
    #[error("Type system error. This is a bug of checker")]
    TypeSystemError,
    // For additional info
    #[error("Another definition of '{name}'")]
    AnotherDefinitionPos { name: String },
    #[error("Definition of '{name}'")]
    DefinitionPos { name: String },
    #[error("Root types are defined here")]
    RootTypesAreDefinedHere,
    #[error("Conflicting selection of '{name}'")]
    ConflictingField { name: String },
    // Error from plugin
    #[error("{message}")]
    Plugin { message: String },
}

impl CheckErrorMessage {
    pub fn with_pos(self, position: Pos) -> CheckError {
        CheckError {
            position,
            message: self,
            additional_info: vec![],
        }
    }

    /// Returns the code of this error.
    /// Messages that are only used as additional info do not have codes.
    pub fn code(&self) -> Option<ErrorCode> {
        use CheckErrorMessage::*;
        let code = match self {
            UnknownDirective { .. } => ErrorCode::UnknownDirective,
            DirectiveLocationNotAllowed { .. } => ErrorCode::DirectiveLocationNotAllowed,
            RepeatedDirective { .. } => ErrorCode::RepeatedDirective,
            ArgumentsNotNeeded { .. } => ErrorCode::ArgumentsNotNeeded,
            RequiredArgumentNotSpecified { .. } => ErrorCode::RequiredArgumentNotSpecified,
            TypeMismatch { .. } => ErrorCode::TypeMismatch,
            UnknownVariable { .. } => ErrorCode::UnknownVariable,
            UnknownEnumMember { .. } => ErrorCode::UnknownEnumMember,
            UnknownArgument { .. } => ErrorCode::UnknownArgument,
            RequiredFieldNotSpecified { .. } => ErrorCode::RequiredInputFieldNotSpecified,
            UnknownField { .. } => ErrorCode::UnknownInputField,
            UnscoUnsco => ErrorCode::ReservedName,
            DuplicatedName { .. } => ErrorCode::DuplicatedName,
            UnknownType { .. } => ErrorCode::UnknownType,
            RecursingDirective { .. } => ErrorCode::RecursingDirective,
            NoOutputType { .. } => ErrorCode::OutputTypeNotAllowed,
            NoInputType { .. } => ErrorCode::InputTypeNotAllowed,
            NotInterface { .. } => ErrorCode::NotInterface,
            InterfaceNotImplemented { .. } => ErrorCode::InterfaceNotImplemented,
            NoImplementSelf => ErrorCode::InterfaceImplementsItself,
            InterfaceFieldNotImplemented { .. } => ErrorCode::InterfaceFieldNotImplemented,
            FieldTypeMisMatchWithInterface { .. } => ErrorCode::FieldTypeMismatchWithInterface,
            InterfaceArgumentNotImplemented { .. } => ErrorCode::InterfaceArgumentNotImplemented,
            ArgumentTypeMisMatchWithInterface { .. } => {
                ErrorCode::ArgumentTypeMismatchWithInterface
            }
            ArgumentTypeNonNullAgainstInterface { .. } => {
                ErrorCode::ArgumentTypeNonNullAgainstInterface
            }
            NonObjectTypeUnionMember { .. } => ErrorCode::NonObjectUnionMember,
            OneOfFieldNotNullable => ErrorCode::OneOfFieldNotNullable,
            OneOfFieldWithDefaultValue => ErrorCode::OneOfFieldWithDefaultValue,
            TypeWithoutFields { .. } => ErrorCode::TypeWithoutFields,
            UnionWithoutMembers { .. } => ErrorCode::UnionWithoutMembers,
            UnNamedOperationMustBeSingle => ErrorCode::UnnamedOperationNotSingle,
            DuplicateOperationName { .. } => ErrorCode::DuplicatedOperationName,
            DuplicateFragmentName { .. } => ErrorCode::DuplicatedFragmentName,
            NoRootType { .. } => ErrorCode::NoRootType,
            SelectionOnInvalidType { .. } => ErrorCode::SelectionOnInvalidType,
            MustSpecifySelectionSet { .. } => ErrorCode::MissingSelectionSet,
            FieldNotFound { .. } => ErrorCode::FieldNotFound,
            DuplicatedVariableName { .. } => ErrorCode::DuplicatedVariableName,
            InvalidFragmentTarget { .. } => ErrorCode::InvalidFragmentTarget,
            UnknownFragment { .. } => ErrorCode::UnknownFragment,
            FragmentConditionNeverMatches { .. } => ErrorCode::FragmentConditionNeverMatches,
            RecursingFragmentSpread { .. } => ErrorCode::RecursingFragmentSpread,
            SubscriptionMustHaveExactlyOneRootField => ErrorCode::SubscriptionNotSingleRootField,
            OneOfInputNotExactlyOneField { .. } => ErrorCode::OneOfInputNotExactlyOneField,
            OneOfInputNullValue { .. } => ErrorCode::OneOfInputNullValue,
            OneOfInputNullableVariable { .. } => ErrorCode::OneOfInputNullableVariable,
            FieldsConflict { .. } => ErrorCode::FieldsConflict,
            TypeSystemError => ErrorCode::InternalError,
            AnotherDefinitionPos { .. }
            | DefinitionPos { .. }
            | RootTypesAreDefinedHere
            | ConflictingField { .. } => {
                return None;
            }
            Plugin { .. } => ErrorCode::PluginError,
        };
        Some(code)
    }
}

impl From<CheckError> for PositionedError {
    fn from(value: CheckError) -> Self {
        let code = value.message.code();
        PositionedError::new(
            value.message.into(),
            Some(value.position),
            value
                .additional_info
                .into_iter()
                .map(|(pos, err)| (pos, err.to_string()))
                .collect(),
        )
        .with_code(code)
    }
}

/// Reason why two fields with the same response name cannot be merged.
#[derive(Clone, Debug)]
pub enum FieldConflictReason {
    DifferentFields {
        first: String,
        second: String,
    },
    DifferentArguments,
    DifferentTypes {
        first: String,
        second: String,
    },
    Subfields {
        name: String,
        reason: Box<FieldConflictReason>,
    },
}

impl Display for FieldConflictReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FieldConflictReason::DifferentFields { first, second } => {
                write!(f, "'{first}' and '{second}' are different fields")
            }
            FieldConflictReason::DifferentArguments => write!(f, "they have different arguments"),
            FieldConflictReason::DifferentTypes { first, second } => {
                write!(f, "they return conflicting types '{first}' and '{second}'")
            }
            FieldConflictReason::Subfields { name, reason } => {
                write!(f, "subfields '{name}' conflict because {reason}")
            }
        }
    }
}

#[derive(Copy, Clone, Debug)]
pub enum TypeKind {
    Scalar,
    Object,
    Interface,
    Union,
    Enum,
    InputObject,
}

impl Display for TypeKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TypeKind::Scalar => write!(f, "scalar"),
            TypeKind::Object => write!(f, "object"),
            TypeKind::Interface => write!(f, "interface"),
            TypeKind::Union => write!(f, "union"),
            TypeKind::Enum => write!(f, "enum"),
            TypeKind::InputObject => write!(f, "input object"),
        }
    }
}
