//! The types of the semantic constraint table.
//!
//! The 16 kinds of constraint SDK 3.5.1 registers on element types, the four officekit adds for
//! the start and end of a range, a counterpart, and the ancestors an element may not have, and the
//! row that keys one to its element type, the Office versions, and the applications it applies to.

use officekit_xml::name::NamespaceId;

use crate::validation::error::ErrorCode;
use crate::validation::schema::types::{TypeId, Versions};

/// Index into the attributes of the element type a row keys.
pub type Slot = u8;

/// A document kind a constraint can apply to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Application {
    /// A workbook.
    Excel,
    /// A presentation.
    PowerPoint,
    /// A word-processing document.
    Word,
}

/// The document kinds a row applies to: bit 0 is `Word`, bit 1 `Excel`, bit 2
/// `PowerPoint`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Applications(pub u8);

/// An attribute by namespace and local name, as a constraint names it on an
/// element of another type; `None` is no namespace.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub struct AttributeName {
    /// The local name.
    pub local: &'static str,
    /// The namespace; `None` for an unprefixed attribute.
    pub namespace: Option<NamespaceId>,
}

/// One semantic constraint. An attribute slot is `None` where the element
/// type declares no attribute of the constraint's local name, so the
/// constraint never applies to it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Constraint {
    /// `attribute` must be absent while `other` is present and holds none of `values`.
    AbsentUnlessValue {
        attribute: Option<Slot>,
        other: Option<Slot>,
        values: &'static [&'static str],
    },
    /// `attribute` must be absent while `other` holds one of `values`.
    AbsentWhenValue {
        attribute: Option<Slot>,
        other: Option<Slot>,
        values: &'static [&'static str],
    },
    /// A declared attribute that must be present.
    CannotBeOmitted { attribute: Option<Slot> },
    /// Some `counterpart` in the same Word document, in any of its parts, holds this element's
    /// `attribute` value in its `counterpart_attribute`.
    Counterpart {
        attribute: Option<Slot>,
        counterpart: ElementName,
        counterpart_attribute: AttributeName,
    },
    /// `attribute` is a whole number below the count of `element` items in
    /// the part `part` names, plus `index_base`; with `parent`, the elements
    /// counted are every element whose parent is `parent`.
    IndexReference {
        attribute: Option<Slot>,
        element: ElementName,
        index_base: u8,
        parent: Option<ElementName>,
        part: &'static str,
    },
    /// `attribute`, read as a number, is below `other`, or equal when `can_equal`.
    LessOrEqual {
        attribute: Option<Slot>,
        can_equal: bool,
        other: Option<Slot>,
    },
    /// At most one of the attributes is present.
    MutuallyExclusive { attributes: &'static [Slot] },
    /// `element` is inside none of `ancestors`, at any depth in its part.
    NotWithin {
        ancestors: &'static [ElementName],
        element: ElementName,
    },
    /// The end of a range: an earlier `start` in the part holds the same `attribute`.
    RangeEnd {
        attribute: Option<Slot>,
        start: ElementName,
    },
    /// The start of a range: a later `end` in the part holds the same `attribute`. The range
    /// holds an `encloses` element when one is named, starts inside no other range of its kind
    /// when `exclusive`, and lies inside a range that starts with `within` when one is named.
    RangeStart {
        attribute: Option<Slot>,
        encloses: Option<ElementName>,
        end: ElementName,
        exclusive: bool,
        within: Option<ElementName>,
    },
    /// `attribute`'s value is the `element_attribute` of some `element` in the part `part` names,
    /// unless it is one of `ignored`; a missing one is reported as `code`, and one whose type is
    /// not `target_type`'s as that type's code.
    ReferenceExists {
        attribute: Option<Slot>,
        code: ErrorCode,
        element: ElementName,
        element_attribute: AttributeName,
        ignored: &'static [&'static str],
        part: &'static str,
        target_type: Option<TargetType>,
    },
    /// `attribute` names a relationship of the part.
    RelationshipExists { attribute: Option<Slot> },
    /// The relationship `attribute` names has the type `relationship_type`.
    RelationshipType {
        attribute: Option<Slot>,
        relationship_type: &'static str,
    },
    /// `attribute` must be present while `other` holds `value`.
    RequiredWhenValue {
        attribute: Option<Slot>,
        other: Option<Slot>,
        value: &'static str,
    },
    /// No two elements of the type in the part hold the same value; with
    /// `parent`, the scope SDK 3.5.1 names and never checks.
    UniqueValue {
        attribute: Option<Slot>,
        case_sensitive: bool,
        parent: Option<ElementName>,
    },
    /// `attribute` holds one of `values` while `other` holds one of `other_values`.
    ValueConditioned {
        attribute: Option<Slot>,
        other: Option<Slot>,
        other_values: &'static [&'static str],
        values: &'static [&'static str],
    },
    /// The value's length, in UTF-16 code units, is within the bounds.
    ValueLength {
        attribute: Option<Slot>,
        max: u32,
        min: u32,
    },
    /// The value matches `pattern`, a regular expression anchored at both ends.
    ValuePattern {
        attribute: Option<Slot>,
        pattern: &'static str,
    },
    /// The value, read as a number, is within the bounds.
    ValueRange {
        attribute: Option<Slot>,
        max: f64,
        max_inclusive: bool,
        min: f64,
        min_inclusive: bool,
    },
    /// The value is one of `values` when `valid`, none of them otherwise.
    ValueSet {
        attribute: Option<Slot>,
        valid: bool,
        values: &'static [&'static str],
    },
}

/// An element by namespace and local name.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub struct ElementName {
    /// The local name.
    pub local: &'static str,
    /// The namespace.
    pub namespace: NamespaceId,
}

/// One constraint registered on an element type, and where it applies.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Registration {
    /// The document kinds it applies to.
    pub applications: Applications,
    /// The constraint.
    pub constraint: Constraint,
    /// The element type it is registered on, an index into `SCHEMA_TYPES`.
    pub type_id: TypeId,
    /// The targets it applies at: its version and every later one.
    pub versions: Versions,
}

/// The type a referenced element must have: its `attribute` holds `value`.
///
/// A reference to an element of another type is reported as `code`. With `parent`, the reference
/// is checked only when the referring element's parent holds the same `attribute` and `value`:
/// elsewhere the standard ignores it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct TargetType {
    /// The value an element without `attribute` has, `paragraph` for a style.
    pub absent: &'static str,
    /// The attribute that holds the referenced element's type, `w:type`.
    pub attribute: AttributeName,
    /// What a reference to an element of another type reports.
    pub code: ErrorCode,
    /// Whether the reference is checked only under a parent of the same type.
    pub parent: bool,
    /// The type the referenced element must have, `paragraph`.
    pub value: &'static str,
}

impl Applications {
    /// Whether the row applies to documents of `application`.
    #[must_use = "this only answers the question"]
    pub const fn contains(self, application: Application) -> bool {
        let bit = match application {
            Application::Word => 1,
            Application::Excel => 2,
            Application::PowerPoint => 4,
        };
        self.0 & bit != 0
    }
}
