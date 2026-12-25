//! The gate: a batch works on a copy of the file, and the copy is kept when it adds no finding.

use alloc::collections::{BTreeMap, BTreeSet};
use core::slice;

use officekit_xml::element::{Document, Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;

use super::address::Address;
use super::file::EditedFile;
use super::session::Session;
use super::tree::{Loc, MC, at, find};
use super::{Applied, Refused};
use crate::validation::error::{Finding, Severity, Step, ValidationError};
use crate::validation::validator::Validator;

#[cfg(test)]
mod tests;

/// The places of an element's child elements, by their local name and namespace, in order.
type ByName = BTreeMap<(String, Namespace), Vec<usize>>;

/// The names of an element's children, in order, an `mc:AlternateContent` with its branches'.
type ChildNames = Vec<(Namespace, String)>;

/// A part's tree, and the children of each element a path went through.
struct Read {
    children: BTreeMap<Loc, ByName>,
    document: Document,
}

impl Read {
    /// The place [`find`] gives for `path`, each element's children looked through once whatever
    /// the number of paths.
    fn find(&mut self, path: &[Step]) -> Option<Loc> {
        let (first, rest) = path.split_first()?;
        let mut element = &self.document.root;
        let mut loc = find(element, slice::from_ref(first))?;
        for step in rest {
            let index = if step.namespace.is_empty() {
                let own = Step::new(&element.name.prefix, "", &element.name.local, 1);
                *find(element, &[own, step.clone()])?.first()?
            } else {
                let places = self
                    .children
                    .entry(loc.clone())
                    .or_insert_with(|| by_name(element));
                let name = (step.local.clone(), Namespace::from_uri(&step.namespace));
                let before = usize::try_from(step.index).ok()?.checked_sub(1)?;
                *places.get(&name)?.get(before)?
            };
            element = at(element, &[index])?;
            loc.push(index);
        }
        Some(loc)
    }

    const fn new(document: Document) -> Self {
        Self {
            children: BTreeMap::new(),
            document,
        }
    }
}

/// The trees of the parts findings are on, each read once.
struct Trees<R> {
    read: R,
    seen: BTreeMap<String, Option<Read>>,
}

impl<R> Trees<R>
where
    R: FnMut(&PartName) -> Option<Document>,
{
    /// The child names of the element `finding` is on; `None` when it cannot be read.
    fn children_of(&mut self, finding: &ValidationError) -> Option<ChildNames> {
        let part = finding.part.as_ref()?;
        let read = &mut self.read;
        let tree = self
            .seen
            .entry(part.folded())
            .or_insert_with(|| read(part).map(Read::new))
            .as_mut()?;
        let loc = tree.find(finding.path.as_ref()?)?;
        let mut names = ChildNames::new();
        child_names(at(&tree.document.root, &loc)?, &mut names);
        Some(names)
    }

    const fn new(read: R) -> Self {
        Self {
            read,
            seen: BTreeMap::new(),
        }
    }
}

/// A file open for editing.
#[derive(Debug)]
pub struct Gate<F>
where
    F: EditedFile,
{
    pub fail_on_warnings: bool,
    pub file: F,
    /// What the validator reports on `file`.
    pub findings: Vec<ValidationError>,
    /// What every refresh is given.
    pub given: F::Given,
    pub validator: Validator,
}

impl<F> Gate<F>
where
    F: EditedFile,
{
    /// A session over a copy of the file, which knows the lists of children already broken.
    pub fn begin(&self) -> Result<Session<F>, Box<Refused>> {
        let broken = self
            .findings
            .iter()
            .filter(|finding| finding.code.is_on_children())
            .filter_map(|finding| Some(Address::new(finding.part.clone()?, finding.path.clone()?)))
            .collect();
        self.file
            .file_package()
            .duplicate()
            .and_then(|package| F::file_from_package(package, self.file.file_options()))
            .map(|file| Session::new(file).with_broken(broken))
            .map_err(|error| Refused::of(error.into()))
    }

    /// Refresh the session's file, build it again from its package, validate it once, and keep it
    /// when it has no finding the held ones do not account for, unless `dry_run`.
    pub fn finish(
        &mut self,
        mut session: Session<F>,
        dry_run: bool,
    ) -> Result<Applied, Box<Refused>> {
        F::refresh(&mut session, &self.file, &self.given).map_err(Refused::of)?;
        let changed = session.changed_addresses().map_err(Refused::of)?;
        let stored = session.into_file().map_err(Refused::of)?;
        // The validator reports nothing on a package with no main part; opening it again fails.
        let result = stored
            .file_package()
            .duplicate()
            .and_then(|package| F::file_from_package(package, stored.file_options()))
            .map_err(|error| Refused::of(error.into()))?;
        let findings = self
            .validator
            .validate(result.file_package(), self.fail_on_warnings)
            .errors;
        let refused = added(
            (self.file.file_package(), &self.findings),
            (result.file_package(), &findings),
            &changed,
            self.fail_on_warnings,
        );
        if !refused.is_empty() {
            return Err(Box::new(Refused {
                error: None,
                findings: refused,
                operation: None,
            }));
        }
        let warnings = findings
            .iter()
            .filter(|finding| finding.code.severity() == Severity::Warning)
            .cloned()
            .collect();
        if !dry_run {
            self.file = result;
            self.findings = findings;
        }
        Ok(Applied { changed, warnings })
    }

    /// The gate over `file`, holding every finding `validator` reports on it as it is, whatever
    /// limit `validator` has.
    pub fn open(file: F, validator: Validator, fail_on_warnings: bool) -> Self {
        let unlimited = validator.with_max_errors(0);
        let findings = unlimited
            .validate(file.file_package(), fail_on_warnings)
            .errors;
        Self {
            fail_on_warnings,
            file,
            findings,
            given: F::Given::default(),
            validator: unlimited,
        }
    }
}

/// The findings of `after` that `before` does not account for, each part read from its package.
fn added(
    before: (&Package, &[ValidationError]),
    after: (&Package, &[ValidationError]),
    changed: &[Address],
    fail_on_warnings: bool,
) -> Vec<ValidationError> {
    unaccounted(
        (|part: &PartName| before.0.tree_at(part).ok(), before.1),
        (|part: &PartName| after.0.tree_at(part).ok(), after.1),
        changed,
        fail_on_warnings,
    )
}

/// The findings of `after` that `before` does not account for, each side with the function that
/// reads its parts.
///
/// A finding on a list of children is accounted for by a held one of its key whose element has
/// the same child names, each held one once. Any other is accounted for while the elements that
/// share its key are no more than before. Findings on or under an element of `changed` are the
/// last to be accounted for, so they are the ones named.
fn unaccounted<B, A>(
    before: (B, &[ValidationError]),
    after: (A, &[ValidationError]),
    changed: &[Address],
    fail_on_warnings: bool,
) -> Vec<ValidationError>
where
    B: FnMut(&PartName) -> Option<Document>,
    A: FnMut(&PartName) -> Option<Document>,
{
    let mut held_trees = Trees::new(before.0);
    let mut result_trees = Trees::new(after.0);
    let mut allowed: BTreeMap<&str, usize> = BTreeMap::new();
    let mut lists: BTreeMap<(&str, ChildNames), usize> = BTreeMap::new();
    for finding in counted(before.1, fail_on_warnings) {
        if finding.code.is_on_children() {
            if let Some(names) = held_trees.children_of(finding) {
                *lists.entry((&finding.key, names)).or_default() += 1;
            }
        } else {
            *allowed.entry(&finding.key).or_default() += finding.holders;
        }
    }
    let mut left: Vec<(usize, &ValidationError)> = counted(after.1, fail_on_warnings)
        .into_iter()
        .enumerate()
        .collect();
    left.sort_by_key(|(_, finding)| is_under(finding, changed));
    left.retain(|(_, finding)| {
        if finding.code.is_on_children() {
            result_trees
                .children_of(finding)
                .and_then(|names| lists.get_mut(&(finding.key.as_str(), names)))
                .filter(|count| **count > 0)
                .map(|count| *count -= 1)
                .is_none()
        } else {
            let room = allowed.entry(&finding.key).or_default();
            if *room >= finding.holders {
                *room -= finding.holders;
                false
            } else {
                true
            }
        }
    });
    left.sort_by_key(|(index, _)| *index);
    left.into_iter()
        .map(|(_, finding)| finding.clone())
        .collect()
}

fn by_name(element: &Element) -> ByName {
    let mut places = ByName::new();
    for (index, node) in element.children.iter().enumerate() {
        if let Node::Element(child) = node {
            places
                .entry((child.name.local.to_string(), child.name.namespace.clone()))
                .or_default()
                .push(index);
        }
    }
    places
}

fn child_names(element: &Element, names: &mut ChildNames) {
    for child in element.child_elements() {
        names.push((child.name.namespace.clone(), child.name.local.to_string()));
        if child.name.namespace == Namespace::from_uri(MC) {
            child_names(child, names);
        }
    }
}

/// The findings the gate counts: errors, warnings too when they fail, and a
/// markup-compatibility finding once for its element.
fn counted(findings: &[ValidationError], fail_on_warnings: bool) -> Vec<&ValidationError> {
    let mut seen = BTreeSet::new();
    findings
        .iter()
        .filter(|finding| fail_on_warnings || finding.code.severity() == Severity::Error)
        .filter(|finding| {
            finding.code.kind() != Finding::MarkupCompatibility
                || seen.insert((finding.key.as_str(), finding.path_text()))
        })
        .collect()
}

/// Whether `finding` is on or under an element of `changed`.
fn is_under(finding: &ValidationError, changed: &[Address]) -> bool {
    let (Some(part), Some(path)) = (&finding.part, &finding.path) else {
        return false;
    };
    changed.iter().any(|address| {
        address.part.folded() == part.folded()
            && address.path.len() <= path.len()
            && address
                .path
                .iter()
                .zip(path)
                .all(|(left, right)| left.local == right.local && left.index == right.index)
    })
}
