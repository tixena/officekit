//! The validator's error record: which check found it, where, its code, and its message, with the two forms
//! `officekit validate` prints.

use alloc::borrow::ToOwned as _;
use alloc::string::String;
use alloc::vec::Vec;

use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::part_name::PartName;
use serde_json::{Value, json};

#[cfg(test)]
mod tests;

/// Writes `ErrorCode` from rows of a code, its finding, its severity and its message template: the
/// enum, `ALL`, and each code's name, finding, severity, parse from its name, and template.
macro_rules! codes {
    ($($code:ident, $kind:ident, $severity:ident, $template:literal;)*) => {
        /// What a validation found.
        ///
        /// One code per error the Open XML SDK 3.5.1 can report, three for a file that declares
        /// Strict and holds content only Transitional allows, and officekit's own for Word's list,
        /// style and range references and for a workbook's cells, rows, merged ranges and
        /// calculation chain.
        ///
        /// Each code has a message template, a name, and the [`Finding`] that reports it. Match on it
        /// with a wildcard arm; more codes may come.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[non_exhaustive]
        pub enum ErrorCode {
            $($code),*
        }

        impl ErrorCode {
            /// Every code, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$code),*];

            /// The variant's name.
            #[must_use = "this only returns the value"]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$code => stringify!($code)),*
                }
            }

            /// Whether the code's findings are on an element's list of children.
            pub(crate) const fn is_on_children(self) -> bool {
                matches!(
                    self,
                    Self::ChildOfWrongType
                        | Self::InvalidChild
                        | Self::MissingChild
                        | Self::RepeatedChildInAllGroup
                        | Self::UnexpectedChild
                )
            }

            /// The check that reports this code.
            #[must_use = "this only returns the value"]
            pub const fn kind(self) -> Finding {
                match self {
                    $(Self::$code => Finding::$kind),*
                }
            }

            /// The code named `text`, as [`ErrorCode::as_str`] writes it; `None` for any other text.
            #[must_use = "this only returns the value"]
            pub fn parse(text: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|code| code.as_str() == text)
            }

            /// Whether the code's findings break the standard or name something the reader ignores.
            #[must_use = "this only returns the value"]
            pub const fn severity(self) -> Severity {
                match self {
                    $(Self::$code => Severity::$severity),*
                }
            }

            /// officekit's message, with `{name}` placeholders the validator fills.
            #[must_use = "this only returns the value"]
            pub const fn template(self) -> &'static str {
                match self {
                    $(Self::$code => $template),*
                }
            }
        }
    };
}

/// The arguments the key of a code leaves out of its message: what an unrelated edit changes, such
/// as a cell's reference when a row is inserted above it.
const LEFT_OUT: &[(ErrorCode, &[&str])] = &[
    (
        ErrorCode::CalculationChainCellWithoutFormula,
        &["cell", "sheet"],
    ),
    (ErrorCode::CellOutOfOrder, &["cell", "previous"]),
    (ErrorCode::CellOutsideRow, &["cell", "row"]),
    (ErrorCode::CommentWithoutShape, &["cell"]),
    (ErrorCode::IndexedElementNotFound, &["part"]),
    (ErrorCode::NumberCellNotNumber, &["cell"]),
    (ErrorCode::OverlappingMergedRanges, &["other", "range"]),
    (ErrorCode::RangesOverlap, &["other"]),
    (ErrorCode::ReferencedElementNotFound, &["part"]),
    (ErrorCode::ReferencedStyleNotFound, &["part"]),
    (ErrorCode::RowOutOfOrder, &["previous", "row"]),
    (ErrorCode::TwoCommentsOnOneCell, &["cell"]),
];

/// The errors a validation has found, up to a cap.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Errors {
    /// `0` means no limit.
    cap: usize,
    found: Vec<ValidationError>,
}

impl Errors {
    /// Whether the cap is reached, so no further error is kept.
    #[must_use = "this only answers the question"]
    pub const fn full(&self) -> bool {
        self.cap != 0 && self.found.len() >= self.cap
    }

    /// The errors kept, in the order they were pushed.
    #[must_use = "the value moves into the one returned"]
    pub fn into_vec(self) -> Vec<ValidationError> {
        self.found
    }

    /// Keeps up to `cap` errors; `0` means no limit.
    #[must_use = "this only builds the value"]
    pub const fn new(cap: usize) -> Self {
        Self {
            cap,
            found: Vec::new(),
        }
    }

    /// Keeps `error` unless the cap is already reached; the error that
    /// reaches it is kept.
    pub fn push(&mut self, error: ValidationError) {
        if !self.full() {
            self.found.push(error);
        }
    }
}

/// Which check produced an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Finding {
    /// A rule of markup compatibility, such as the attributes of `mc:AlternateContent`.
    MarkupCompatibility,
    /// A rule of the package: its relationships and the parts they name.
    Package,
    /// A rule of the schema: which elements, attributes and values an element allows.
    Schema,
    /// A rule the schema cannot say, such as an attribute that depends on another.
    Semantic,
}

impl Finding {
    /// The word the printed line and the JSON record use.
    #[must_use = "this only returns the value"]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MarkupCompatibility => "markup-compatibility",
            Self::Package => "package",
            Self::Schema => "schema",
            Self::Semantic => "semantic",
        }
    }
}

/// Whether a finding breaks ECMA-376 or names something the reader ignores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Severity {
    /// ECMA-376 makes the document non-conformant.
    Error,
    /// ECMA-376 allows it, and the reader ignores it.
    Warning,
}

impl Severity {
    /// The word the JSON record uses.
    #[must_use = "this only returns the value"]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

/// One step of an error's path.
///
/// The element's namespace URI and local name, and its 1-based place among the siblings before it with the same
/// namespace and local name; `prefix` is the file's, for printing only.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub struct Step {
    /// The 1-based place among the earlier siblings with the same namespace and local name.
    pub index: u32,
    /// The local name of the element.
    pub local: String,
    /// The namespace URI of the element.
    pub namespace: String,
    /// The prefix the file gives the namespace; empty for none.
    pub prefix: String,
}

impl Step {
    /// A step on the element `local` of `namespace`, written with `prefix`, the `index`-th of its name.
    #[must_use = "this only builds the value"]
    pub fn new(prefix: &str, namespace: &str, local: &str, index: u32) -> Self {
        Self {
            index,
            local: local.to_owned(),
            namespace: namespace.to_owned(),
            prefix: prefix.to_owned(),
        }
    }
}

codes! {
    RepeatedChildInAllGroup, Schema, Error, "the child {child} appears more than once in a group that allows each child once";
    ValueNotInUnion, Schema, Error, "the attribute {attribute} has the value \"{value}\", which none of its type's member types accepts";
    InvalidAttributeValue, Schema, Error, "the attribute {attribute} has the value \"{value}\": {detail}";
    InvalidElementValue, Schema, Error, "the element {element} holds the value \"{value}\": {detail}";
    MissingChild, Schema, Error, "the element ends before a child it requires{expected}";
    ChildInLeafElement, Schema, Error, "the element {element} cannot hold child elements";
    InvalidChild, Schema, Error, "the element holds {child}, which it does not allow anywhere{expected}";
    ChildOfWrongType, Schema, Error, "the element holds {child} of type {type}, which it does not allow";
    MissingRequiredAttribute, Schema, Error, "the attribute {attribute} is required and missing";
    MissingRootElement, Schema, Error, "the part {part} has no root element";
    UndeclaredAttribute, Schema, Error, "the attribute {attribute} is not declared for this element in the target version";
    UnexpectedChild, Schema, Error, "the element holds {child} where it does not expect it{expected}";
    AttributeMustBeAbsentUnlessValue, Semantic, Error, "the attribute {attribute} must be absent unless {other} is {value}";
    AttributeMustBeAbsentForValue, Semantic, Error, "the attribute {attribute} must be absent when {other} is {value}";
    AttributeCannotBeOmitted, Schema, Error, "the attribute {attribute} is missing and cannot be omitted";
    MutuallyExclusiveAttributes, Semantic, Error, "the attributes {attributes} cannot appear together";
    AttributeRequiredForValue, Semantic, Error, "the attribute {attribute} is required when {other} is {value}";
    AttributeValueConflictsWithAnother, Semantic, Error, "the attribute {attribute} must be {allowed} when {other} is {value}; it is \"{actual}\"";
    AttributeValueOutsideConstraint, Schema, Error, "the attribute {attribute} has the value \"{value}\": {detail}";
    AttributeValueExceedsAnother, Semantic, Error, "the attribute {attribute} is {value}, more than {other}, which is {limit}";
    IndexedElementNotFound, Semantic, Error, "{attribute} refers to {element} number {index} of the part {part}, which does not exist";
    ReferencedElementNotFound, Semantic, Error, "{attribute} refers to the {element} \"{value}\" in the part {part}, which does not exist";
    RelationshipNotFound, Semantic, Error, "{attribute} refers to the relationship {id}, which does not exist";
    WrongRelationshipType, Semantic, Error, "{attribute} refers to the relationship {id}, whose type is not {type}";
    DuplicateAttributeValue, Semantic, Error, "the attribute {attribute} has the value \"{value}\", which another element already has";
    UnprefixedAttributeOnAlternateContent, MarkupCompatibility, Error, "the attribute {attribute} on mc:AlternateContent has no prefix";
    UndeclaredPrefixInIgnorable, MarkupCompatibility, Error, "mc:Ignorable \"{value}\" names a prefix that is not declared";
    UndeclaredPrefixInMustUnderstand, MarkupCompatibility, Error, "mc:MustUnderstand \"{value}\" names a prefix that is not declared";
    InvalidPreserveAttributes, MarkupCompatibility, Error, "mc:PreserveAttributes \"{value}\" names an attribute outside the ignorable namespaces";
    InvalidPreserveElements, MarkupCompatibility, Error, "mc:PreserveElements \"{value}\" names an element outside the ignorable namespaces";
    InvalidProcessContent, MarkupCompatibility, Error, "mc:ProcessContent \"{value}\" names an element outside the ignorable namespaces";
    UndeclaredPrefixInRequires, MarkupCompatibility, Error, "mc:Choice Requires \"{value}\" names a prefix that is not declared";
    XmlAttributeOnCompatibilityElement, MarkupCompatibility, Error, "the element {element} cannot carry xml:lang or xml:space";
    XmlAttributeOnProcessedElement, MarkupCompatibility, Error, "an element that mc:ProcessContent names cannot carry xml:lang or xml:space";
    ChoiceWithoutRequires, MarkupCompatibility, Error, "an mc:Choice has no Requires attribute";
    AlternateContentWithoutChoice, MarkupCompatibility, Error, "an mc:AlternateContent holds no mc:Choice, or its first child is not an mc:Choice";
    UnexpectedChildInAlternateContent, MarkupCompatibility, Error, "an mc:AlternateContent holds a child after its mc:Fallback, or one that is neither mc:Choice nor mc:Fallback";
    NestedAlternateContent, MarkupCompatibility, Error, "an mc:AlternateContent sits directly inside another";
    DataPartNotAllowed, Package, Error, "the part {part} cannot relate to the data part {target}";
    UnknownPartOfStandardType, Package, Error, "the part {part} has a relationship type of the standard, which officekit expects a part module for";
    DuplicatePart, Package, Error, "the part {part} can relate to only one {target}";
    PartNotAllowed, Package, Error, "the part {part} cannot relate to the part {target}";
    MissingRequiredPart, Package, Error, "the required part {part} is missing";
    // Only for a file that declares Strict; SDK 3.5.1 has none of these.
    TransitionalOnlyElement, Schema, Error, "the element {element} exists only in Transitional, and the file declares Strict";
    TransitionalOnlyAttribute, Schema, Error, "the attribute {attribute} exists only in Transitional, and the file declares Strict";
    TransitionalOnlyValue, Schema, Error, "the value \"{value}\" of {attribute} exists only in Transitional, and the file declares Strict";
    // officekit's own; SDK 3.5.1 has none of these either.
    ReferencedStyleNotFound, Semantic, Warning, "{attribute} refers to the style \"{value}\" in the part {part}, which does not exist, so the reference is ignored";
    ReferencedStyleWrongType, Semantic, Warning, "{attribute} refers to the style \"{value}\", whose type is {found} and not {expected}, so the reference is ignored";
    RangeStartWithoutEnd, Semantic, Error, "the {element} with the id {id} has no {end} after it in the part";
    RangeEndWithoutStart, Semantic, Error, "the {element} with the id {id} has no {start} before it in the part";
    RangeWithoutMarkup, Semantic, Error, "the {element} with the id {id} and its {end} enclose no {encloses}";
    RangesOverlap, Semantic, Error, "the {element} with the id {id} starts inside the {element} with the id {other}, so both surround the same content";
    RangeOutsideMove, Semantic, Error, "the {element} with the id {id} is not inside a {within} range";
    CounterpartNotFound, Semantic, Error, "the {element} named \"{value}\" has no {counterpart} with that name in the document";
    RowOutOfOrder, Semantic, Error, "the row {row} follows the row {previous}";
    CellOutsideRow, Semantic, Error, "the cell {cell} is in the row {row}";
    CellOutOfOrder, Semantic, Error, "the cell {cell} follows a cell of the column {previous}";
    OverlappingMergedRanges, Semantic, Error, "the merged range {range} overlaps the merged range {other}";
    NumberCellNotNumber, Semantic, Error, "the cell {cell} holds \"{value}\", which is no number";
    CalculationChainCellWithoutFormula, Semantic, Error, "the calculation chain names the cell {cell} of the sheet {sheet}, which holds no formula";
    CommentWithoutShape, Semantic, Error, "the comment on {cell} names {shape}";
    TwoCommentsOnOneCell, Semantic, Error, "the cell {cell} has a comment before this one";
    ElementNotAllowedWithin, Semantic, Error, "Word allows no {element} inside {ancestor}";
}

/// One validation error.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ValidationError {
    /// What was found.
    pub code: ErrorCode,
    /// How many elements share the finding: those that hold a duplicated value, and 1 for any
    /// other finding.
    pub holders: usize,
    /// What two findings share when an edit that touches neither leaves both the same.
    pub key: String,
    /// The code's message with its values filled in.
    pub message: String,
    /// The part the error is in; `None` when it is not in one part.
    pub part: Option<PartName>,
    /// The element the error is on; `None` for a package error.
    pub path: Option<Vec<Step>>,
    /// The second part a package error names.
    pub related_part: Option<PartName>,
}

impl ValidationError {
    /// What `officekit validate` prints: `part path: kind code: message`, with `warning` after the
    /// kind for a warning.
    #[must_use = "this only returns the value"]
    pub fn line(&self) -> String {
        let path = self.path_text();
        let location = match &self.part {
            Some(part) if path.is_empty() => format!("{part}: "),
            Some(part) => format!("{part} {path}: "),
            None => String::new(),
        };
        let warning = match self.code.severity() {
            Severity::Error => "",
            Severity::Warning => " warning",
        };
        format!(
            "{location}{}{warning} {}: {}",
            self.code.kind().as_str(),
            self.code.as_str(),
            self.message
        )
    }

    /// The message from the code's template, each `{name}` filled from `arguments`; an unfilled one is left out.
    #[must_use = "this only builds the value"]
    pub fn new(
        code: ErrorCode,
        part: Option<PartName>,
        path: Option<Vec<Step>>,
        arguments: &[(&str, &str)],
    ) -> Self {
        Self {
            code,
            holders: 1,
            key: key(code, part.as_ref(), path.as_deref(), arguments),
            message: fill(code.template(), arguments),
            part,
            path,
            related_part: None,
        }
    }

    /// `/w:document[1]/w:body[1]`, with the file's prefixes.
    #[must_use = "this only returns the value"]
    pub fn path_text(&self) -> String {
        self.path
            .as_ref()
            .map_or_else(String::new, |steps| steps_text(steps))
    }

    /// What `officekit validate --json` prints for one error.
    #[must_use = "this only returns the value"]
    pub fn record(&self, file: &str, target: OfficeVersion) -> Value {
        let path = self.path.as_ref().map(|steps| {
            steps
                .iter()
                .map(|step| {
                    json!({ "namespace": step.namespace, "local": step.local, "index": step.index })
                })
                .collect::<Vec<_>>()
        });
        json!({
            "file": file,
            "target": target_name(target),
            "kind": self.code.kind().as_str(),
            "severity": self.code.severity().as_str(),
            "code": self.code.as_str(),
            "part": self.part.as_ref().map(PartName::as_str),
            "related_part": self.related_part.as_ref().map(PartName::as_str),
            "path": path,
            "message": self.message,
        })
    }
}

/// The target as the JSON record and the oracle name it.
#[must_use = "this only returns the value"]
pub const fn target_name(target: OfficeVersion) -> &'static str {
    if matches!(target, OfficeVersion::Office2010) {
        "Office2010"
    } else if matches!(target, OfficeVersion::Office2013) {
        "Office2013"
    } else if matches!(target, OfficeVersion::Office2016) {
        "Office2016"
    } else if matches!(target, OfficeVersion::Office2019) {
        "Office2019"
    } else if matches!(target, OfficeVersion::Office2021) {
        "Office2021"
    } else {
        "Microsoft365"
    }
}

fn fill(template: &str, arguments: &[(&str, &str)]) -> String {
    let mut message = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        message.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            message.push_str(&rest[open..]);
            return message;
        };
        let name = &after[..close];
        if let Some((_, value)) = arguments.iter().find(|(key, _)| *key == name) {
            message.push_str(value);
        }
        rest = &after[close + 1..];
    }
    message.push_str(rest);
    message
}

/// Whether a finding is on the `r` of a `c`, a cell's own reference.
fn is_cell_reference(path: Option<&[Step]>, arguments: &[(&str, &str)]) -> bool {
    arguments.contains(&("attribute", "r"))
        && path
            .and_then(<[Step]>::last)
            .is_some_and(|step| step.local == "c")
}

/// The key of a finding: its code, its part, and its message without what an unrelated edit
/// changes.
fn key(
    code: ErrorCode,
    part: Option<&PartName>,
    path: Option<&[Step]>,
    arguments: &[(&str, &str)],
) -> String {
    let within = part.map_or_else(String::new, PartName::folded);
    if code.is_on_children() {
        let element = path
            .and_then(<[Step]>::last)
            .map_or_else(String::new, |step| {
                format!("{} {}", step.namespace, step.local)
            });
        return format!("children {within} {element}");
    }
    let duplicate = code == ErrorCode::DuplicateAttributeValue;
    let left_out = if duplicate && is_cell_reference(path, arguments) {
        &["value"]
    } else {
        LEFT_OUT
            .iter()
            .find(|(listed, _)| *listed == code)
            .map_or(&[][..], |(_, names)| *names)
    };
    let kept: Vec<(&str, &str)> = arguments
        .iter()
        .copied()
        .filter(|(name, _)| !left_out.contains(name))
        .collect();
    let message = fill(code.template(), &kept);
    let name = code.as_str();
    if duplicate {
        format!("{name} {within} {}", message.to_uppercase())
    } else if code == ErrorCode::UnknownPartOfStandardType {
        format!("{name} {message}")
    } else {
        format!("{name} {within} {message}")
    }
}

/// The steps written as `/w:document[1]/w:body[1]`, with the file's prefixes.
pub(crate) fn steps_text(steps: &[Step]) -> String {
    steps
        .iter()
        .map(|step| {
            if step.prefix.is_empty() {
                format!("/{}[{}]", step.local, step.index)
            } else {
                format!("/{}:{}[{}]", step.prefix, step.local, step.index)
            }
        })
        .collect()
}
