//! The checks of the semantic constraints.
//!
//! They run on each element the schema walk visits. A run (`Run`) keeps what
//! the checks read across the parts of one validation: the package, the
//! target, the document's application, and the trees of the parts index and
//! reference constraints point into, each loaded once per run with what those
//! constraints read from it. A part's checks (`PartChecks`) see each element
//! through the walk's `Observer`, and keep the values each unique-value
//! constraint meets until the walk of the part ends, when a value held twice
//! is reported once, on the element SDK 3.5.1 reports: its traversal goes
//! through siblings last to first, so it meets first the element the walk
//! shows last. The starts and ends of ranges a part holds are paired when its
//! walk ends, and the counterparts officekit's move rows name are matched when
//! the run's last part is walked. The rows that name the ancestors an element may
//! not have also read the branch of an `mc:AlternateContent` the application takes
//! and the walk does not. A workbook's own checks (`workbook`) run on the
//! same elements after the rows.

mod workbook;

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use officekit_xml::element::{Document, Element};
use officekit_xml::name::table::NAMESPACES;
use officekit_xml::name::{Namespace, NamespaceId, OfficeVersion};
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelatedPart, Target};
use regex::Regex;

use super::constraint::{
    Application, AttributeName, Constraint, ElementName, Registration, Slot, TargetType,
};
use crate::validation::error::{ErrorCode, Errors, Step, ValidationError};
use crate::validation::generated::{PART_RULES, SCHEMA_TYPES, SEMANTIC_CONSTRAINTS};
use crate::validation::package::{DATA_PART_REFERENCES, HYPERLINK};
use crate::validation::schema::simple_types::has_value;
use crate::validation::schema::types::{
    AttributeConstraint, ChildKind, PartRule, SchemaType, TypeId, ValueClass,
};
use crate::validation::schema::walk::{Observer, traverse};
use crate::validation::validator::{document_rule, transitional_type};

/// The elements counted in a part, by folded part name and the parent they need.
type CountKey = (String, Option<ElementName>);

/// A part path from a part, by the folded name of the part it starts from.
type PathKey = (String, &'static str);

/// An element by namespace and local name, read from a tree or a row.
type NameKey = (NamespaceId, String);

/// The values an attribute takes on the elements of a name in a part, with
/// the value of a second attribute each holds, by folded part name.
type ValueKey = (String, ElementName, AttributeName, Option<AttributeName>);

/// Counts the elements a traversal yields whose parent is `parent`, or all
/// of them.
struct Counter {
    count: usize,
    parent: Option<ElementName>,
}

/// One element a counterpart constraint met, kept for the end of the run.
struct CounterpartEvent {
    /// The element's counterpart's name.
    counterpart: NameKey,
    /// The counterpart's name with the table's prefix, for the message.
    counterpart_shown: String,
    /// The folded name of the Word document part that holds the element.
    document: String,
    key: NameKey,
    part: PartName,
    path: Vec<Step>,
    /// The element's name with the table's prefix, for the message.
    shown: String,
    value: String,
}

/// Gathers the non-empty values of an attribute on the elements of one name,
/// each with the value of `typed` on the same element, empty when absent.
struct Gatherer {
    attribute: AttributeName,
    element: ElementName,
    target: OfficeVersion,
    typed: Option<AttributeName>,
    values: BTreeMap<String, String>,
}

/// One element a unique-value constraint met, with its value.
struct Occurrence {
    /// The attribute's name, for the message.
    attribute: String,
    /// The value as the constraint compares it.
    key: String,
    path: Vec<Step>,
    /// Its place in the order the walk shows elements.
    seen: usize,
    value: String,
}

/// The semantic checks of one part, fed by the schema walk.
pub struct PartChecks<'checks, 'package> {
    /// Where the walk showed each element a range must enclose, by name.
    enclosed: BTreeMap<ElementName, Vec<usize>>,
    errors: Vec<ValidationError>,
    /// The ancestors an element may not have, by element, of the rows that apply to the run.
    not_within: Vec<(ElementName, &'static [ElementName])>,
    part: &'checks PartName,
    /// The starts and ends of ranges the walk met, in its order.
    ranges: Vec<RangeEvent>,
    /// The part's relationships, read on first use.
    relationships: Option<Vec<RelatedPart>>,
    rule: &'static PartRule,
    run: &'checks mut Run<'package>,
    /// How many elements the walk has shown.
    seen: usize,
    /// What the workbook checks keep of this part.
    sheet: workbook::SheetChecks,
    /// What each unique-value constraint met, by type and the registration's
    /// index among the type's.
    unique: BTreeMap<(TypeId, usize), Vec<Occurrence>>,
}

/// An error a check found: its code and the message's arguments.
struct Problem {
    arguments: Vec<(&'static str, String)>,
    code: ErrorCode,
}

/// One start or end of a range the walk met.
struct RangeEvent {
    /// For a start, the element its range must enclose.
    encloses: Option<ElementName>,
    end: bool,
    /// For a start, whether it may not open inside another range of its kind.
    exclusive: bool,
    id: String,
    /// The range's start element, which names its kind.
    kind: NameKey,
    /// The other end's name with the table's prefix, for the message.
    partner: String,
    path: Vec<Step>,
    seen: usize,
    /// The element's name with the table's prefix, for the message.
    shown: String,
    /// For a start, the start of the range it must lie inside.
    within: Option<ElementName>,
}

/// What the semantic checks read across the parts of one validation.
pub struct Run<'package> {
    application: Option<Application>,
    counterparts: Vec<CounterpartEvent>,
    counts: BTreeMap<CountKey, usize>,
    /// The rule of the package's own document type.
    document: Option<&'static PartRule>,
    package: &'package Package,
    /// The parts validated, in the order the relationships reach them.
    parts: &'package [(PartName, &'static PartRule)],
    /// The part each part path names from a part, by the folded name of the
    /// part it starts from.
    referenced: BTreeMap<PathKey, Option<(PartName, &'static PartRule)>>,
    /// Each referenced part's tree, by folded name; `None` when it does not load.
    trees: BTreeMap<String, Option<Document>>,
    values: BTreeMap<ValueKey, BTreeMap<String, String>>,
    version: OfficeVersion,
    /// What the workbook checks keep across the parts.
    workbook: workbook::BookChecks,
}

/// An element's attributes as its schema type declares them.
struct Slots<'element> {
    element: &'element Element,
    /// The element's parent; `None` for a part's root.
    parent: Option<&'element Element>,
    schema_type: &'static SchemaType,
    target: OfficeVersion,
}

impl Observer for Counter {
    fn element(
        &mut self,
        _element: &Element,
        _type_id: Option<TypeId>,
        parent: Option<&Element>,
        _path: &[Step],
    ) {
        let counted = self
            .parent
            .is_none_or(|wanted| parent.is_some_and(|holder| named(holder, wanted)));
        if counted {
            self.count += 1;
        }
    }
}

impl Observer for Gatherer {
    fn element(
        &mut self,
        element: &Element,
        type_id: Option<TypeId>,
        _parent: Option<&Element>,
        _path: &[Step],
    ) {
        let Some(schema_type) = type_id
            .filter(|_| named(element, self.element))
            .and_then(|found| SCHEMA_TYPES.get(usize::from(found)))
        else {
            return;
        };
        let slots = Slots {
            element,
            parent: None,
            schema_type,
            target: self.target,
        };
        if let Some((_, text)) = slots.value(find_slot(schema_type, self.attribute))
            && !text.is_empty()
        {
            let typed = self
                .typed
                .and_then(|name| slots.value(find_slot(schema_type, name)))
                .map_or("", |(_, found)| found);
            self.values
                .entry(text.to_owned())
                .or_insert_with(|| typed.to_owned());
        }
    }
}

impl Observer for PartChecks<'_, '_> {
    fn element(
        &mut self,
        element: &Element,
        type_id: Option<TypeId>,
        parent: Option<&Element>,
        path: &[Step],
    ) {
        self.seen += 1;
        for (name, places) in &mut self.enclosed {
            if named(element, *name) {
                places.push(self.seen);
            }
        }
        if let Some(found) = type_id {
            self.check((element, parent), found, path);
        }
    }

    fn unwalked(&mut self, element: &Element, path: &[Step], block: usize) {
        let problem = self
            .not_within
            .iter()
            .filter(|(name, _)| named(element, *name))
            .find_map(|(name, ancestors)| not_within(*name, ancestors, path));
        if let Some(found) = problem
            && !self.reported_in_walked_branch(path, block)
        {
            self.errors.push(found.into_error(self.part, path));
        }
    }
}

impl<'checks, 'package> PartChecks<'checks, 'package> {
    /// Every constraint of the element's type that applies, in SDK 3.5.1's order.
    fn check(
        &mut self,
        (element, parent): (&Element, Option<&Element>),
        type_id: TypeId,
        path: &[Step],
    ) {
        let Some(schema_type) = SCHEMA_TYPES.get(usize::from(type_id)) else {
            return;
        };
        let slots = Slots {
            element,
            parent,
            schema_type,
            target: self.run.version,
        };
        for (index, registration) in registrations(type_id).iter().enumerate() {
            if !self.run.applies(registration) {
                continue;
            }
            let found = self.problem(&slots, registration.constraint, (type_id, index), path);
            if let Some(problem) = found {
                self.errors.push(problem.into_error(self.part, path));
            }
        }
        if self.run.application == Some(Application::Excel) {
            self.workbook_element(schema_type.name, (element, parent), path);
        }
    }

    /// Keep the element's value for the counterpart match at the end of the run; it finds no
    /// error here.
    fn counterpart(
        &mut self,
        slots: &Slots<'_>,
        attribute: Option<Slot>,
        counterpart: ElementName,
        path: &[Step],
    ) -> Option<Problem> {
        let (_, value) = slots.value(attribute)?;
        let key = name_key(slots.element)?;
        let document = self
            .run
            .owning_document(self.part, self.rule)
            .map_or_else(String::new, |(found, _)| found.folded());
        self.run.counterparts.push(CounterpartEvent {
            counterpart: (counterpart.namespace, counterpart.local.to_owned()),
            counterpart_shown: element_name(counterpart),
            document,
            key,
            part: self.part.clone(),
            path: path.to_vec(),
            shown: shown(slots.element),
            value: value.to_owned(),
        });
        None
    }

    /// Keep what the walk found in `errors`: a workbook's overlapping merged
    /// ranges, each check's errors, then one `DuplicateAttributeValue` per
    /// value two elements of a type hold, then the errors of the part's ranges.
    pub fn finish(mut self, errors: &mut Errors) {
        if self.run.application == Some(Application::Excel) {
            self.finish_sheet(errors);
        }
        for error in self.errors {
            errors.push(error);
        }
        for occurrences in self.unique.values() {
            let mut by_value: BTreeMap<&str, (usize, &Occurrence)> = BTreeMap::new();
            for occurrence in occurrences {
                let entry = by_value
                    .entry(occurrence.key.as_str())
                    .or_insert((0, occurrence));
                entry.0 += 1;
                if occurrence.seen > entry.1.seen {
                    entry.1 = occurrence;
                }
            }
            for (count, occurrence) in by_value.values() {
                if *count > 1 && !occurrence.value.is_empty() {
                    let mut error = ValidationError::new(
                        ErrorCode::DuplicateAttributeValue,
                        Some(self.part.clone()),
                        Some(occurrence.path.clone()),
                        &[
                            ("attribute", occurrence.attribute.as_str()),
                            ("value", occurrence.value.as_str()),
                        ],
                    );
                    error.holders = *count;
                    errors.push(error);
                }
            }
        }
        for problem in pair_ranges(self.part, &self.ranges, &self.enclosed) {
            errors.push(problem);
        }
    }

    /// `IndexedElementNotFound` when the attribute, a whole number, is not
    /// below the count of elements in the referenced part plus the index base.
    fn index_reference(
        &mut self,
        slots: &Slots<'_>,
        attribute: Option<Slot>,
        element: ElementName,
        parent: Option<ElementName>,
        (part, index_base): (&'static str, u8),
    ) -> Option<Problem> {
        let (declared, text) = slots.value(attribute)?;
        if text.is_empty() {
            return None;
        }
        let index = whole_number(text)?;
        let referenced = self.run.referenced(self.part, self.rule, part);
        let count = referenced
            .as_ref()
            .map_or(0, |(target, rule)| self.run.count(target, rule, parent));
        let limit = i64::try_from(count)
            .unwrap_or(i64::MAX)
            .saturating_add(i64::from(index_base));
        if i64::from(index) < limit {
            return None;
        }
        Some(Problem {
            arguments: vec![
                ("attribute", attribute_name(declared)),
                ("element", element_name(element)),
                ("index", text.to_owned()),
                (
                    "part",
                    self.run.part_shown(self.part, self.rule, referenced, part),
                ),
            ],
            code: ErrorCode::IndexedElementNotFound,
        })
    }

    /// The checks of the part `part`, whose part rule is `rule`, reading across parts through `run`.
    #[must_use = "the result is returned and kept nowhere else"]
    pub fn new(
        run: &'checks mut Run<'package>,
        part: &'checks PartName,
        rule: &'static PartRule,
    ) -> Self {
        let enclosed = SEMANTIC_CONSTRAINTS
            .iter()
            .filter_map(|row| {
                if let Constraint::RangeStart {
                    attribute: _attribute,
                    encloses,
                    end: _end,
                    exclusive: _exclusive,
                    within: _within,
                } = row.constraint
                {
                    encloses
                } else {
                    None
                }
            })
            .map(|name| (name, Vec::new()))
            .collect();
        let not_within = SEMANTIC_CONSTRAINTS
            .iter()
            .filter(|row| run.applies(row))
            .filter_map(|row| {
                if let Constraint::NotWithin { ancestors, element } = row.constraint {
                    Some((element, ancestors))
                } else {
                    None
                }
            })
            .collect();
        Self {
            enclosed,
            errors: Vec::new(),
            not_within,
            part,
            ranges: Vec::new(),
            relationships: None,
            rule,
            run,
            seen: 0,
            sheet: workbook::SheetChecks::default(),
            unique: BTreeMap::new(),
        }
    }

    /// The error one constraint finds on the element, if any; a unique-value
    /// constraint keeps the value for `finish` and finds none here.
    fn problem(
        &mut self,
        slots: &Slots<'_>,
        constraint: Constraint,
        key: (TypeId, usize),
        path: &[Step],
    ) -> Option<Problem> {
        match constraint {
            Constraint::AbsentUnlessValue {
                attribute,
                other,
                values,
            } => absent_unless_value(slots, attribute, other, values),
            Constraint::AbsentWhenValue {
                attribute,
                other,
                values,
            } => absent_when_value(slots, attribute, other, values),
            Constraint::CannotBeOmitted { attribute } => cannot_be_omitted(slots, attribute),
            Constraint::Counterpart {
                attribute,
                counterpart,
                counterpart_attribute: _counterpart_attribute,
            } => self.counterpart(slots, attribute, counterpart, path),
            Constraint::IndexReference {
                attribute,
                element: name,
                index_base,
                parent,
                part,
            } => self.index_reference(slots, attribute, name, parent, (part, index_base)),
            Constraint::LessOrEqual {
                attribute,
                can_equal,
                other,
            } => less_or_equal(slots, attribute, other, can_equal),
            Constraint::MutuallyExclusive { attributes } => mutually_exclusive(slots, attributes),
            Constraint::NotWithin { ancestors, element } => not_within(element, ancestors, path),
            Constraint::RangeEnd { attribute, start } => {
                self.range_end(slots, attribute, start, path)
            }
            Constraint::RangeStart {
                attribute,
                encloses,
                end,
                exclusive,
                within,
            } => self.range_start(slots, (attribute, end, path), (encloses, exclusive, within)),
            Constraint::ReferenceExists {
                attribute,
                code,
                element,
                element_attribute,
                ignored,
                part,
                target_type,
            } => self.reference_exists(
                slots,
                (attribute, ignored, code),
                (element, element_attribute, target_type, part),
            ),
            Constraint::RelationshipExists { attribute } => {
                self.relationship_exists(slots, attribute)
            }
            Constraint::RelationshipType {
                attribute,
                relationship_type,
            } => self.relationship_type(slots, attribute, relationship_type),
            Constraint::RequiredWhenValue {
                attribute,
                other,
                value,
            } => required_when_value(slots, attribute, other, value),
            Constraint::UniqueValue {
                attribute,
                case_sensitive,
                parent,
            } => self.record(key, slots, (attribute, case_sensitive, parent), path),
            Constraint::ValueConditioned {
                attribute,
                other,
                other_values,
                values,
            } => value_conditioned(slots, (attribute, values), (other, other_values)),
            Constraint::ValueLength {
                attribute,
                max,
                min,
            } => value_length(slots, attribute, min, max),
            Constraint::ValuePattern { attribute, pattern } => {
                value_pattern(slots, attribute, pattern)
            }
            Constraint::ValueRange {
                attribute,
                max,
                max_inclusive,
                min,
                min_inclusive,
            } => value_range(slots, attribute, (min, min_inclusive), (max, max_inclusive)),
            Constraint::ValueSet {
                attribute,
                valid,
                values,
            } => value_set(slots, attribute, valid, values),
        }
    }

    /// Keep the end's id for the pairing at the end of the walk; it finds no error here.
    fn range_end(
        &mut self,
        slots: &Slots<'_>,
        attribute: Option<Slot>,
        start: ElementName,
        path: &[Step],
    ) -> Option<Problem> {
        let (_, id) = slots.value(attribute)?;
        self.ranges.push(RangeEvent {
            encloses: None,
            end: true,
            exclusive: false,
            id: id.to_owned(),
            kind: (start.namespace, start.local.to_owned()),
            partner: element_name(start),
            path: path.to_vec(),
            seen: self.seen,
            shown: shown(slots.element),
            within: None,
        });
        None
    }

    /// Keep the start of a range the element opens, with its id, for the pairing at the end of
    /// the walk; an element that holds no id opens none. It finds no error here.
    fn range_start(
        &mut self,
        slots: &Slots<'_>,
        (attribute, end, path): (Option<Slot>, ElementName, &[Step]),
        (encloses, exclusive, within): (Option<ElementName>, bool, Option<ElementName>),
    ) -> Option<Problem> {
        let (_, id) = slots.value(attribute)?;
        let kind = name_key(slots.element)?;
        self.ranges.push(RangeEvent {
            encloses,
            end: false,
            exclusive,
            id: id.to_owned(),
            kind,
            partner: element_name(end),
            path: path.to_vec(),
            seen: self.seen,
            shown: shown(slots.element),
            within,
        });
        None
    }

    /// Keep the value a unique-value constraint with no parent scope meets;
    /// SDK 3.5.1 checks none with a parent scope. It finds no error here.
    fn record(
        &mut self,
        key: (TypeId, usize),
        slots: &Slots<'_>,
        (attribute, case_sensitive, parent): (Option<Slot>, bool, Option<ElementName>),
        path: &[Step],
    ) -> Option<Problem> {
        if parent.is_some() {
            return None;
        }
        let (declared, text) = slots.value(attribute)?;
        self.unique.entry(key).or_default().push(Occurrence {
            attribute: attribute_name(declared),
            key: if case_sensitive {
                text.to_owned()
            } else {
                folded(text)
            },
            path: path.to_vec(),
            seen: self.seen,
            value: text.to_owned(),
        });
        None
    }

    /// The row's `code` when no element of the name in the referenced part holds the attribute's
    /// value, which is not one of `ignored`; the target type's code when the one that holds it
    /// is of another type.
    fn reference_exists(
        &mut self,
        slots: &Slots<'_>,
        (attribute, ignored, code): (Option<Slot>, &[&str], ErrorCode),
        (element, element_attribute, target_type, part): (
            ElementName,
            AttributeName,
            Option<TargetType>,
            &'static str,
        ),
    ) -> Option<Problem> {
        let (declared, text) = slots.value(attribute)?;
        if text.is_empty() || ignored.contains(&text) {
            return None;
        }
        if let Some(wanted) = target_type
            && wanted.parent
            && slots.parent.map(|holder| {
                holder
                    .attribute(&namespace_of(wanted.attribute), wanted.attribute.local)
                    .unwrap_or(wanted.absent)
            }) != Some(wanted.value)
        {
            return None;
        }
        let referenced = self.run.referenced(self.part, self.rule, part);
        let typed = target_type.map(|wanted| wanted.attribute);
        let held = referenced.as_ref().and_then(|(target, rule)| {
            self.run
                .held(target, rule, (element, element_attribute, typed), text)
        });
        match (held, target_type) {
            (Some(found), Some(wanted))
                if found != wanted.value
                    && !(found.is_empty() && wanted.absent == wanted.value) =>
            {
                Some(Problem {
                    arguments: vec![
                        ("attribute", attribute_name(declared)),
                        ("expected", wanted.value.to_owned()),
                        (
                            "found",
                            if found.is_empty() {
                                wanted.absent.to_owned()
                            } else {
                                found
                            },
                        ),
                        ("value", text.to_owned()),
                    ],
                    code: wanted.code,
                })
            }
            (Some(_), _) => None,
            (None, _) => Some(Problem {
                arguments: vec![
                    ("attribute", attribute_name(declared)),
                    ("element", element_name(element)),
                    (
                        "part",
                        self.run.part_shown(self.part, self.rule, referenced, part),
                    ),
                    ("value", text.to_owned()),
                ],
                code,
            }),
        }
    }

    /// `RelationshipNotFound` when the part has no relationship of the id.
    fn relationship_exists(
        &mut self,
        slots: &Slots<'_>,
        attribute: Option<Slot>,
    ) -> Option<Problem> {
        let (declared, id) = slots.value(attribute)?;
        if id.is_empty() || self.relationships().iter().any(|related| related.id == id) {
            return None;
        }
        Some(Problem {
            arguments: vec![
                ("attribute", attribute_name(declared)),
                ("id", id.to_owned()),
            ],
            code: ErrorCode::RelationshipNotFound,
        })
    }

    /// `WrongRelationshipType` when the id names an external relationship or
    /// a part of another type. An id that names neither (a hyperlink, a data
    /// part reference, a part the archive lacks, or nothing) makes SDK 3.5.1
    /// throw, and gets no error here.
    fn relationship_type(
        &mut self,
        slots: &Slots<'_>,
        attribute: Option<Slot>,
        relationship_type: &str,
    ) -> Option<Problem> {
        let (declared, id) = slots.value(attribute)?;
        if id.is_empty() {
            return None;
        }
        let package = self.run.package;
        let related = self
            .relationships()
            .iter()
            .find(|related| related.id == id)?
            .clone();
        let type_uri = transitional_type(&related.type_uri).into_owned();
        if type_uri == HYPERLINK || type_uri == relationship_type {
            return None;
        }
        if let Target::Part(part) = &related.target
            && (DATA_PART_REFERENCES
                .iter()
                .any(|(_, data_type)| *data_type == type_uri)
                || !package.contains(part))
        {
            return None;
        }
        Some(Problem {
            arguments: vec![
                ("attribute", attribute_name(declared)),
                ("id", id.to_owned()),
                ("type", relationship_type.to_owned()),
            ],
            code: ErrorCode::WrongRelationshipType,
        })
    }

    /// The part's relationships, read once.
    fn relationships(&mut self) -> &[RelatedPart] {
        let package = self.run.package;
        let part = self.part;
        self.relationships.get_or_insert_with(|| {
            package
                .relationships_of(Some(part))
                .into_iter()
                .filter_map(Result::ok)
                .collect()
        })
    }

    /// Whether an `ElementNotAllowedWithin` was found in the other branch of the block whose path
    /// is the first `block` steps of `path`.
    fn reported_in_walked_branch(&self, path: &[Step], block: usize) -> bool {
        self.errors.iter().any(|error| {
            error.code == ErrorCode::ElementNotAllowedWithin
                && error.path.as_ref().is_some_and(|found| {
                    found.get(..block) == path.get(..block) && found.get(block) != path.get(block)
                })
        })
    }
}

impl Problem {
    fn into_error(self, part: &PartName, path: &[Step]) -> ValidationError {
        let filled: Vec<(&str, &str)> = self
            .arguments
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        ValidationError::new(self.code, Some(part.clone()), Some(path.to_vec()), &filled)
    }
}

impl<'package> Run<'package> {
    /// Whether a registration applies at the run's target and to its document.
    fn applies(&self, registration: &Registration) -> bool {
        registration.versions.contains(self.version)
            && self
                .application
                .is_some_and(|application| registration.applications.contains(application))
    }

    /// How many elements SDK 3.5.1's traversal yields in `part` whose parent
    /// is `parent`, or in all, counted once per run.
    fn count(
        &mut self,
        part: &PartName,
        rule: &'static PartRule,
        parent: Option<ElementName>,
    ) -> usize {
        let key = (part.folded(), parent);
        if let Some(found) = self.counts.get(&key) {
            return *found;
        }
        let mut counter = Counter { count: 0, parent };
        self.walk_part(part, rule, &mut counter);
        self.counts.insert(key, counter.count);
        counter.count
    }

    /// Keep, in `errors`, one `CounterpartNotFound` per element whose counterpart no part of its
    /// Word document holds with the same value, then the errors of the calculation chain and of
    /// a Strict workbook's comments.
    pub fn finish(&mut self, errors: &mut Errors) {
        for event in &self.counterparts {
            let matched = self.counterparts.iter().any(|other| {
                (&other.key, &other.document, &other.value)
                    == (&event.counterpart, &event.document, &event.value)
            });
            if !matched {
                errors.push(ValidationError::new(
                    ErrorCode::CounterpartNotFound,
                    Some(event.part.clone()),
                    Some(event.path.clone()),
                    &[
                        ("counterpart", event.counterpart_shown.as_str()),
                        ("element", event.shown.as_str()),
                        ("value", event.value.as_str()),
                    ],
                ));
            }
        }
        self.finish_chain(errors);
        self.finish_comments(errors);
    }

    /// The value of `typed` on the element named `element` in `part` whose `attribute` holds
    /// `value`, empty when it has none or none is asked for; `None` when no such element is
    /// there. Each part's values are gathered once per run.
    fn held(
        &mut self,
        part: &PartName,
        rule: &'static PartRule,
        (element, attribute, typed): (ElementName, AttributeName, Option<AttributeName>),
        value: &str,
    ) -> Option<String> {
        let key = (part.folded(), element, attribute, typed);
        if !self.values.contains_key(&key) {
            let mut gatherer = Gatherer {
                attribute,
                element,
                target: self.version,
                typed,
                values: BTreeMap::new(),
            };
            self.walk_part(part, rule, &mut gatherer);
            self.values.insert(key.clone(), gatherer.values);
        }
        self.values
            .get(&key)
            .and_then(|values| values.get(value))
            .cloned()
    }

    /// The checks' state for one validation of `package` at `version`;
    /// `parts` are the parts it validates, in the order it reaches them.
    #[must_use = "this only builds the value"]
    pub fn new(
        package: &'package Package,
        version: OfficeVersion,
        parts: &'package [(PartName, &'static PartRule)],
    ) -> Self {
        let document = document_rule(package);
        let application = document.and_then(|rule| match rule.name {
            "PresentationDocument" => Some(Application::PowerPoint),
            "SpreadsheetDocument" => Some(Application::Excel),
            "WordprocessingDocument" => Some(Application::Word),
            _ => None,
        });
        Self {
            application,
            counterparts: Vec::new(),
            counts: BTreeMap::new(),
            document,
            package,
            parts,
            referenced: BTreeMap::new(),
            trees: BTreeMap::new(),
            values: BTreeMap::new(),
            version,
            workbook: workbook::BookChecks::default(),
        }
    }

    /// The Word document part that holds `current`: `current` when it is a main or a glossary
    /// document part, else the document part of the first validated part that relates to it.
    fn owning_document(
        &self,
        current: &PartName,
        rule: &'static PartRule,
    ) -> Option<(PartName, &'static PartRule)> {
        let mut found = (current.clone(), rule);
        for _ in 0..=self.parts.len() {
            if matches!(found.1.name, "MainDocumentPart" | "GlossaryDocumentPart") {
                return Some(found);
            }
            found = self
                .parts
                .iter()
                .find(|(candidate, _)| relates(self.package, candidate, &found.0))
                .cloned()?;
        }
        None
    }

    /// How a message names the part a constraint points into: its name, or, when no part is
    /// there, the constraint's path, a `~/` path as its last part type and the document part.
    fn part_shown(
        &self,
        current: &PartName,
        rule: &'static PartRule,
        referenced: Option<(PartName, &'static PartRule)>,
        path: &str,
    ) -> String {
        if let Some((part, _)) = referenced {
            return part.to_string();
        }
        let Some(within) = path.strip_prefix("~/") else {
            return path.to_owned();
        };
        let last = within.rsplit('/').next().unwrap_or(within);
        self.owning_document(current, rule).map_or_else(
            || last.to_owned(),
            |(document, _)| format!("{last} of {document}"),
        )
    }

    /// The part a constraint's path names from `current`, resolved once per
    /// run: `.` is `current`, `..` the first part validated that relates to
    /// it, `~/A/B` the chain of part types from the Word document part that
    /// holds `current`, `/A/B` the chain from the package, and `A/B` the chain
    /// from `current`.
    fn referenced(
        &mut self,
        current: &PartName,
        rule: &'static PartRule,
        path: &'static str,
    ) -> Option<(PartName, &'static PartRule)> {
        let key = (current.folded(), path);
        if let Some(found) = self.referenced.get(&key) {
            return found.clone();
        }
        let found = match path {
            "." => Some((current.clone(), rule)),
            ".." => self
                .parts
                .iter()
                .find(|(candidate, _)| relates(self.package, candidate, current))
                .cloned(),
            _ => {
                if let Some(within) = path.strip_prefix("~/") {
                    self.owning_document(current, rule)
                        .and_then(|(document, document_rule)| {
                            descend(self.package, Some(&document), document_rule, within)
                        })
                } else if let Some(absolute) = path.strip_prefix('/') {
                    self.document
                        .and_then(|document| descend(self.package, None, document, absolute))
                } else {
                    descend(self.package, Some(current), rule, path)
                }
            }
        };
        self.referenced.insert(key, found.clone());
        found
    }

    /// Walk `part`'s tree, loaded once per run, for `observer`.
    fn walk_part(&mut self, part: &PartName, rule: &'static PartRule, observer: &mut dyn Observer) {
        let Some(root_type) = rule.root else {
            return;
        };
        let package = self.package;
        let version = self.version;
        let tree = self
            .trees
            .entry(part.folded())
            .or_insert_with(|| package.load_tree(part, OpenOptions::default()).ok());
        if let Some(document) = tree {
            traverse(&document.root, root_type, version, part, observer);
        }
    }
}

impl<'element> Slots<'element> {
    fn declared(&self, slot: Option<Slot>) -> Option<&'static AttributeConstraint> {
        self.schema_type.attributes.get(usize::from(slot?))
    }

    /// The attribute declared in `slot`, and the element's value of it when
    /// present.
    fn value(&self, slot: Option<Slot>) -> Option<(&'static AttributeConstraint, &'element str)> {
        let declared = self.declared(slot)?;
        let namespace = declared.namespace.map_or(Namespace::None, Namespace::Known);
        Some((declared, self.element.attribute(&namespace, declared.name)?))
    }
}

/// `AttributeMustBeAbsentUnlessValue` when both attributes are present and
/// the other holds none of the values.
fn absent_unless_value(
    slots: &Slots<'_>,
    attribute: Option<Slot>,
    other: Option<Slot>,
    values: &[&str],
) -> Option<Problem> {
    let (declared, _) = slots.value(attribute)?;
    let (other_declared, other_text) = slots.value(other)?;
    if values
        .iter()
        .any(|value| equals(&other_declared.class, other_text, value))
    {
        return None;
    }
    Some(Problem {
        arguments: vec![
            ("attribute", attribute_name(declared)),
            ("other", attribute_name(other_declared)),
            ("value", values.join(" or ")),
        ],
        code: ErrorCode::AttributeMustBeAbsentUnlessValue,
    })
}

/// `AttributeMustBeAbsentForValue` when both attributes are present and the
/// other holds one of the values.
fn absent_when_value(
    slots: &Slots<'_>,
    attribute: Option<Slot>,
    other: Option<Slot>,
    values: &[&str],
) -> Option<Problem> {
    let (declared, _) = slots.value(attribute)?;
    let (other_declared, other_text) = slots.value(other)?;
    if !values
        .iter()
        .any(|value| equals(&other_declared.class, other_text, value))
    {
        return None;
    }
    Some(Problem {
        arguments: vec![
            ("attribute", attribute_name(declared)),
            ("other", attribute_name(other_declared)),
            ("value", other_text.to_owned()),
        ],
        code: ErrorCode::AttributeMustBeAbsentForValue,
    })
}

/// A declared attribute's name with the table's prefix, `w:id`.
fn attribute_name(declared: &AttributeConstraint) -> String {
    declared
        .namespace
        .and_then(|id| NAMESPACES.get(usize::from(id)))
        .map_or_else(
            || declared.name.to_owned(),
            |row| format!("{}:{}", row.prefix, declared.name),
        )
}

/// A boolean class's value of `text`; `None` when the text is not one.
fn boolean(class: &ValueClass, text: &str) -> Option<bool> {
    let trimmed = text.trim_matches([' ', '\t', '\n', '\r']);
    match (class, trimmed, text) {
        (ValueClass::Boolean, "true" | "1", _)
        | (ValueClass::OnOff, _, "true" | "on" | "1")
        | (ValueClass::TrueFalse | ValueClass::TrueFalseBlank, _, "t" | "true") => Some(true),
        (ValueClass::Boolean, "false" | "0", _)
        | (ValueClass::OnOff, _, "false" | "off" | "0")
        | (ValueClass::TrueFalse, _, "f" | "false")
        | (ValueClass::TrueFalseBlank, _, "f" | "false" | "") => Some(false),
        _ => None,
    }
}

/// `AttributeCannotBeOmitted` when a declared attribute is absent.
fn cannot_be_omitted(slots: &Slots<'_>, attribute: Option<Slot>) -> Option<Problem> {
    let declared = slots.declared(attribute)?;
    if slots.value(attribute).is_some() {
        return None;
    }
    Some(Problem {
        arguments: vec![("attribute", attribute_name(declared))],
        code: ErrorCode::AttributeCannotBeOmitted,
    })
}

/// The part reached from `container` (`None`: the package), typed `rule`,
/// through the part types `path` names one after another, each by the first
/// relationship of its type.
fn descend(
    package: &Package,
    container: Option<&PartName>,
    rule: &'static PartRule,
    path: &str,
) -> Option<(PartName, &'static PartRule)> {
    let mut source = container.cloned();
    let mut source_rule = rule;
    for name in path.split('/') {
        let child_rule = source_rule
            .children
            .iter()
            .filter(|child| child.kind != ChildKind::DataPart && child.name == name)
            .find_map(|child| PART_RULES.get(usize::from(child.part?)))?;
        let relationship_type = child_rule.relationship_type?;
        let found = package
            .relationships_of(source.as_ref())
            .into_iter()
            .filter_map(Result::ok)
            .find_map(|related| {
                if let Target::Part(part) = related.target
                    && transitional_type(&related.type_uri) == relationship_type
                {
                    Some(part)
                } else {
                    None
                }
            })?;
        source = Some(found);
        source_rule = child_rule;
    }
    source.map(|part| (part, source_rule))
}

/// An element's name with the table's prefix, `w:footnote`.
fn element_name(name: ElementName) -> String {
    NAMESPACES.get(usize::from(name.namespace)).map_or_else(
        || name.local.to_owned(),
        |row| format!("{}:{}", row.prefix, name.local),
    )
}

/// Whether the attribute's `text` equals a constraint's `value`, as SDK
/// 3.5.1 compares them: hexadecimal numbers by value, a boolean class's value
/// by its reading or by its text, any other by its text.
fn equals(class: &ValueClass, text: &str, value: &str) -> bool {
    match class {
        ValueClass::HexBinary => hex_bits(text)
            .zip(hex_bits(value))
            .is_some_and(|(left, right)| left == right),
        ValueClass::Boolean
        | ValueClass::OnOff
        | ValueClass::TrueFalse
        | ValueClass::TrueFalseBlank => boolean(class, text).is_some_and(|reading| {
            text == value || parse_boolean(value).is_some_and(|constant| constant == reading)
        }),
        ValueClass::Base64Binary
        | ValueClass::Byte
        | ValueClass::DateTime
        | ValueClass::Decimal
        | ValueClass::Double
        | ValueClass::Enum(_)
        | ValueClass::Int16
        | ValueClass::Int32
        | ValueClass::Int64
        | ValueClass::Integer
        | ValueClass::List(_)
        | ValueClass::SByte
        | ValueClass::Single
        | ValueClass::String
        | ValueClass::UInt16
        | ValueClass::UInt32
        | ValueClass::UInt64 => text == value,
    }
}

/// The slot SDK 3.5.1 finds for `attribute` among a type's attributes: the
/// one of its namespace and local name, else the last of its local name.
fn find_slot(schema_type: &SchemaType, attribute: AttributeName) -> Option<Slot> {
    let mut found = None;
    for (index, declared) in schema_type.attributes.iter().enumerate() {
        if declared.name == attribute.local {
            found = Some(index);
            if declared.namespace == attribute.namespace {
                break;
            }
        }
    }
    Slot::try_from(found?).ok()
}

/// A text folded as .NET's ordinal comparison without case folds it: each
/// character to its single upper-case form, when it has one.
fn folded(text: &str) -> String {
    text.chars()
        .map(|character| {
            let mut upper = character.to_uppercase();
            match (upper.next(), upper.next()) {
                (Some(single), None) => single,
                _ => character,
            }
        })
        .collect()
}

/// The 64 bits of a hexadecimal number as .NET's `Convert.ToInt64(text, 16)`
/// reads it: an optional `0x`, then one to sixteen digits.
fn hex_bits(text: &str) -> Option<u64> {
    let digits = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    if digits.is_empty() || digits.len() > 16 {
        return None;
    }
    u64::from_str_radix(digits, 16).ok()
}

/// `AttributeValueExceedsAnother` when both attributes read as numbers and
/// the first is above the other, or equal to it where that is refused.
fn less_or_equal(
    slots: &Slots<'_>,
    attribute: Option<Slot>,
    other: Option<Slot>,
    can_equal: bool,
) -> Option<Problem> {
    let (declared, text) = slots.value(attribute)?;
    let value = number(&declared.class, text)?;
    let (other_declared, other_text) = slots.value(other)?;
    let limit = number(&other_declared.class, other_text)?;
    if (can_equal && value <= limit) || (!can_equal && value < limit) {
        return None;
    }
    Some(Problem {
        arguments: vec![
            ("attribute", attribute_name(declared)),
            ("limit", other_text.to_owned()),
            ("other", attribute_name(other_declared)),
            ("value", text.to_owned()),
        ],
        code: ErrorCode::AttributeValueExceedsAnother,
    })
}

/// `MutuallyExclusiveAttributes` when two or more of the attributes are present.
fn mutually_exclusive(slots: &Slots<'_>, attributes: &[Slot]) -> Option<Problem> {
    let present: Vec<String> = attributes
        .iter()
        .filter_map(|slot| slots.value(Some(*slot)))
        .map(|(declared, _)| attribute_name(declared))
        .collect();
    if present.len() < 2 {
        return None;
    }
    Some(Problem {
        arguments: vec![("attributes", present.join(", "))],
        code: ErrorCode::MutuallyExclusiveAttributes,
    })
}

/// The namespace of an attribute a row names.
fn namespace_of(attribute: AttributeName) -> Namespace {
    attribute
        .namespace
        .map_or(Namespace::None, Namespace::Known)
}

/// Whether `element` is named `name`.
fn named(element: &Element, name: ElementName) -> bool {
    element.name.namespace == Namespace::Known(name.namespace) && &*element.name.local == name.local
}

/// An element's name as a key, when its namespace is in the table.
fn name_key(element: &Element) -> Option<NameKey> {
    if let Namespace::Known(id) = element.name.namespace {
        Some((id, element.name.local.to_string()))
    } else {
        None
    }
}

/// `ElementNotAllowedWithin` when a step of `path` before the element's own is one of `ancestors`,
/// naming the nearest.
fn not_within(element: ElementName, ancestors: &[ElementName], path: &[Step]) -> Option<Problem> {
    let (_, above) = path.split_last()?;
    let ancestor = above.iter().rev().find_map(|step| {
        let namespace = Namespace::from_uri(&step.namespace);
        ancestors
            .iter()
            .find(|name| step.local == name.local && namespace == Namespace::Known(name.namespace))
    })?;
    Some(Problem {
        arguments: vec![
            ("ancestor", element_name(*ancestor)),
            ("element", element_name(element)),
        ],
        code: ErrorCode::ElementNotAllowedWithin,
    })
}

/// An attribute's value as a number, as SDK 3.5.1 reads one for a range: a
/// hexadecimal class's text as a signed 64-bit number, any other's as digits
/// with at most one decimal point and nothing else.
fn number(class: &ValueClass, text: &str) -> Option<f64> {
    if *class == ValueClass::HexBinary {
        let trimmed = text.trim_matches(is_white);
        let digits = trimmed.trim_start_matches('0');
        if trimmed.is_empty() || digits.len() > 16 {
            return None;
        }
        let bits = if digits.is_empty() {
            0
        } else {
            u64::from_str_radix(digits, 16).ok()?
        };
        // .NET reads the bits as a signed 64-bit number, two's complement.
        let signed = if bits > i64::MAX.unsigned_abs() {
            i128::from(bits) - (1_i128 << 64_u8)
        } else {
            i128::from(bits)
        };
        return signed.to_string().parse().ok();
    }
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits_only = whole
        .bytes()
        .chain(fraction.bytes())
        .all(|byte| byte.is_ascii_digit());
    if (whole.is_empty() && fraction.is_empty()) || !digits_only {
        return None;
    }
    text.parse().ok()
}

/// The errors of a part's ranges, from their starts and ends in walk order: an end closes the
/// earliest open start of its kind and id. An end with no open start, a start never closed, a
/// closed range with none of the element it must enclose, a range that opens inside another of
/// its kind where that is refused, and one outside the range it must lie inside.
fn pair_ranges(
    part: &PartName,
    events: &[RangeEvent],
    enclosed: &BTreeMap<ElementName, Vec<usize>>,
) -> Vec<ValidationError> {
    let mut found = Vec::new();
    let mut open: BTreeMap<(&NameKey, &str), VecDeque<&RangeEvent>> = BTreeMap::new();
    let mut closed: Vec<(&RangeEvent, &RangeEvent)> = Vec::new();
    for event in events {
        if event.end {
            let start = open
                .get_mut(&(&event.kind, event.id.as_str()))
                .and_then(VecDeque::pop_front);
            match start {
                Some(opened) => closed.push((opened, event)),
                None => found.push(range_error(
                    part,
                    ErrorCode::RangeEndWithoutStart,
                    event,
                    &[("start", event.partner.clone())],
                )),
            }
        } else {
            open.entry((&event.kind, event.id.as_str()))
                .or_default()
                .push_back(event);
        }
    }
    let mut unclosed: Vec<&RangeEvent> = open.into_values().flatten().collect();
    unclosed.sort_by_key(|event| event.seen);
    for start in unclosed {
        found.push(range_error(
            part,
            ErrorCode::RangeStartWithoutEnd,
            start,
            &[("end", start.partner.clone())],
        ));
    }
    closed.sort_by_key(|(start, _)| start.seen);
    let mut furthest: BTreeMap<&NameKey, (usize, &str)> = BTreeMap::new();
    for (start, end) in &closed {
        if let Some(wanted) = start.encloses {
            let holds = enclosed.get(&wanted).is_some_and(|places| {
                places
                    .iter()
                    .any(|place| *place > start.seen && *place < end.seen)
            });
            if !holds {
                found.push(range_error(
                    part,
                    ErrorCode::RangeWithoutMarkup,
                    start,
                    &[
                        ("encloses", element_name(wanted)),
                        ("end", start.partner.clone()),
                    ],
                ));
            }
        }
        if start.exclusive {
            if let Some((reach, other)) = furthest.get(&start.kind)
                && start.seen < *reach
            {
                found.push(range_error(
                    part,
                    ErrorCode::RangesOverlap,
                    start,
                    &[("other", (*other).to_owned())],
                ));
            }
            let entry = furthest
                .entry(&start.kind)
                .or_insert((end.seen, start.id.as_str()));
            if end.seen >= entry.0 {
                *entry = (end.seen, start.id.as_str());
            }
        }
        if let Some(container) = start.within {
            let key = (container.namespace, container.local.to_owned());
            let inside = closed.iter().any(|(outer_start, outer_end)| {
                outer_start.kind == key
                    && outer_start.seen < start.seen
                    && outer_end.seen > end.seen
            });
            if !inside {
                found.push(range_error(
                    part,
                    ErrorCode::RangeOutsideMove,
                    start,
                    &[("within", element_name(container))],
                ));
            }
        }
    }
    found
}

/// A range error on `event` in `part`, its element and id with `more`.
fn range_error(
    part: &PartName,
    code: ErrorCode,
    event: &RangeEvent,
    more: &[(&'static str, String)],
) -> ValidationError {
    let mut arguments: Vec<(&str, &str)> =
        vec![("element", event.shown.as_str()), ("id", event.id.as_str())];
    arguments.extend(more.iter().map(|(name, value)| (*name, value.as_str())));
    ValidationError::new(
        code,
        Some(part.clone()),
        Some(event.path.clone()),
        &arguments,
    )
}

/// .NET's `bool.TryParse`: `true` or `false` in any case, white space around.
fn parse_boolean(text: &str) -> Option<bool> {
    let trimmed =
        text.trim_matches(|character: char| character.is_whitespace() || character == '\0');
    if trimmed.eq_ignore_ascii_case("true") {
        Some(true)
    } else if trimmed.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

/// The semantic constraints registered on an element type, in SDK 3.5.1's order.
#[must_use = "this only returns the value"]
pub fn registrations(type_id: TypeId) -> &'static [Registration] {
    let start = SEMANTIC_CONSTRAINTS.partition_point(|row| row.type_id < type_id);
    let end = SEMANTIC_CONSTRAINTS.partition_point(|row| row.type_id <= type_id);
    SEMANTIC_CONSTRAINTS.get(start..end).unwrap_or_default()
}

/// Whether `source` has a relationship to `target`.
fn relates(package: &Package, source: &PartName, target: &PartName) -> bool {
    package
        .relationships_of(Some(source))
        .into_iter()
        .filter_map(Result::ok)
        .any(|relationship| {
            matches!(&relationship.target, Target::Part(part) if part.folded() == target.folded())
        })
}

/// `AttributeRequiredForValue` when the attribute is absent and the other
/// holds the value.
fn required_when_value(
    slots: &Slots<'_>,
    attribute: Option<Slot>,
    other: Option<Slot>,
    value: &str,
) -> Option<Problem> {
    let declared = slots.declared(attribute)?;
    if slots.value(attribute).is_some() {
        return None;
    }
    let (other_declared, other_text) = slots.value(other)?;
    if !equals(&other_declared.class, other_text, value) {
        return None;
    }
    Some(Problem {
        arguments: vec![
            ("attribute", attribute_name(declared)),
            ("other", attribute_name(other_declared)),
            ("value", value.to_owned()),
        ],
        code: ErrorCode::AttributeRequiredForValue,
    })
}

/// An element's name with the table's prefix, or with the file's when its namespace is not in
/// the table.
fn shown(element: &Element) -> String {
    let prefix = if let Namespace::Known(id) = element.name.namespace {
        NAMESPACES
            .get(usize::from(id))
            .map_or(&*element.name.prefix, |row| row.prefix)
    } else {
        &*element.name.prefix
    };
    if prefix.is_empty() {
        element.name.local.to_string()
    } else {
        format!("{prefix}:{}", element.name.local)
    }
}

/// `AttributeValueOutsideConstraint` on the attribute and its value.
fn outside(declared: &AttributeConstraint, text: &str, detail: String) -> Problem {
    Problem {
        arguments: vec![
            ("attribute", attribute_name(declared)),
            ("detail", detail),
            ("value", text.to_owned()),
        ],
        code: ErrorCode::AttributeValueOutsideConstraint,
    }
}

/// `AttributeValueConflictsWithAnother` when the attribute holds none of its
/// values while the other holds one of its own.
fn value_conditioned(
    slots: &Slots<'_>,
    (attribute, values): (Option<Slot>, &[&str]),
    (other, other_values): (Option<Slot>, &[&str]),
) -> Option<Problem> {
    let (declared, text) = slots.value(attribute)?;
    if values
        .iter()
        .any(|value| equals(&declared.class, text, value))
    {
        return None;
    }
    let (other_declared, other_text) = slots.value(other)?;
    if !other_values
        .iter()
        .any(|value| equals(&other_declared.class, other_text, value))
    {
        return None;
    }
    Some(Problem {
        arguments: vec![
            ("actual", text.to_owned()),
            ("allowed", values.join(" or ")),
            ("attribute", attribute_name(declared)),
            ("other", attribute_name(other_declared)),
            ("value", other_text.to_owned()),
        ],
        code: ErrorCode::AttributeValueConflictsWithAnother,
    })
}

/// A value's length in UTF-16 code units, as .NET counts it, outside the bounds.
fn value_length(slots: &Slots<'_>, attribute: Option<Slot>, min: u32, max: u32) -> Option<Problem> {
    let (declared, text) = slots.value(attribute)?;
    let length = text.encode_utf16().count();
    let detail = if length < usize::try_from(min).unwrap_or(usize::MAX) {
        format!("shorter than {min} characters")
    } else if length > usize::try_from(max).unwrap_or(usize::MAX) {
        format!("longer than {max} characters")
    } else {
        return None;
    };
    Some(outside(declared, text, detail))
}

/// A non-empty value that does not match the pattern; as in .NET, the end
/// anchor also matches before a final line feed.
fn value_pattern(slots: &Slots<'_>, attribute: Option<Slot>, pattern: &str) -> Option<Problem> {
    let (declared, text) = slots.value(attribute)?;
    if text.is_empty() {
        return None;
    }
    let regex = Regex::new(pattern).ok()?;
    let matched = regex.is_match(text)
        || text
            .strip_suffix('\n')
            .is_some_and(|rest| regex.is_match(rest));
    if matched {
        return None;
    }
    Some(outside(
        declared,
        text,
        format!("does not match the pattern {pattern}"),
    ))
}

/// A non-empty value that reads as its class and as a number outside the bounds.
fn value_range(
    slots: &Slots<'_>,
    attribute: Option<Slot>,
    (min, min_inclusive): (f64, bool),
    (max, max_inclusive): (f64, bool),
) -> Option<Problem> {
    let (declared, text) = slots.value(attribute)?;
    if text.is_empty() || !has_value(&declared.class, text, slots.target) {
        return None;
    }
    let value = number(&declared.class, text)?;
    let below = if min_inclusive {
        value < min
    } else {
        value <= min
    };
    let above = if max_inclusive {
        value > max
    } else {
        value >= max
    };
    let detail = match (above, below, max_inclusive, min_inclusive) {
        (true, _, true, _) => format!("above the maximum, {max}"),
        (true, _, false, _) => format!("not below {max}"),
        (false, true, _, true) => format!("below the minimum, {min}"),
        (false, true, _, false) => format!("not above {min}"),
        (false, false, _, _) => return None,
    };
    Some(outside(declared, text, detail))
}

/// A non-empty value outside the values allowed, or among those refused.
fn value_set(
    slots: &Slots<'_>,
    attribute: Option<Slot>,
    valid: bool,
    values: &[&str],
) -> Option<Problem> {
    let (declared, text) = slots.value(attribute)?;
    if text.is_empty() {
        return None;
    }
    let listed = values
        .iter()
        .any(|value| equals(&declared.class, text, value));
    if listed == valid {
        return None;
    }
    let detail = if valid {
        format!("not one of {}", values.join(", "))
    } else {
        format!("one of {}, which it cannot take", values.join(", "))
    };
    Some(outside(declared, text, detail))
}

/// .NET's white space around a number: tab to carriage return, and space.
const fn is_white(character: char) -> bool {
    matches!(character, '\t'..='\r' | ' ')
}

/// A whole number as .NET's `int.TryParse` reads it: white space around, an
/// optional sign, digits, within 32 bits.
fn whole_number(text: &str) -> Option<i32> {
    text.trim_matches(is_white).parse().ok()
}
