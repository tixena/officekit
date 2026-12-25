//! One batch's work on a copy of the file: the parts it reads as element trees, the parts
//! it changes, and the parts a Word document's stories live in.

use alloc::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Document, Element, NamespaceDeclaration, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::package::{DECLARATION, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelatedPart, RelationshipType, Target};
use officekit_xml::write::{Layout, WriteOptions};

use super::address::Address;
use super::file::EditedFile;
use super::tree::{Loc, at, find, path_of, take_marks};
use super::{EditError, stamp};
use crate::docx::Docx;

/// The relationship types of the parts that hold a Word document's text besides its main part.
const STORIES: [RelationshipType; 5] = [
    RelationshipType::HEADER,
    RelationshipType::FOOTER,
    RelationshipType::FOOTNOTES,
    RelationshipType::ENDNOTES,
    RelationshipType::COMMENTS,
];

/// A copy of the file with the element trees of the parts read so far.
#[derive(Debug)]
pub struct Session<F> {
    /// The elements whose list of children had a finding before the batch.
    broken: Vec<Address>,
    changed: BTreeSet<String>,
    file: F,
    /// The GUIDs given out in this batch.
    issued: BTreeSet<String>,
    /// The `Id` of each relationship the batch marked, by the folded name of its relationship
    /// part: the package writes such a part again from its relationships, which keep no mark.
    related: BTreeMap<String, (PartName, BTreeSet<String>)>,
    touched: BTreeMap<String, PartName>,
    trees: BTreeMap<String, (PartName, Document)>,
}

impl<F> Session<F>
where
    F: EditedFile,
{
    /// Add a part with the root `root`, related from `source` with `kind`: named by the first free
    /// number of `template`, such as `/ppt/slides/slide{}.xml`. Its name and its relationship's id.
    pub fn add_numbered_part(
        &mut self,
        source: &PartName,
        kind: &RelationshipType,
        content_type: &str,
        template: &str,
        root: Element,
    ) -> Result<(PartName, String), EditError> {
        let bytes = Document::new(DECLARATION, root).to_xml(write_options());
        let class = self.class();
        Ok(self.file.file_package_mut().add_part(
            Some(source),
            kind.in_class(class),
            content_type,
            template,
            &bytes,
        )?)
    }

    /// Add a part with the root `root`, related from the main part with `kind`: named as
    /// `template` without its number when no part has that name, else by the first free name
    /// `template` gives.
    pub fn add_part(
        &mut self,
        kind: &RelationshipType,
        content_type: &str,
        template: &str,
        root: Element,
    ) -> Result<PartName, EditError> {
        let main = self.file.main_part().clone();
        let class = self.class();
        let document = Document::new(
            r#"xml version="1.0" encoding="UTF-8" standalone="yes""#,
            root,
        );
        let bytes = document.to_xml(write_options());
        let plain = PartName::new(&template.replace("{}", ""))?;
        let package = self.file.file_package_mut();
        if package.contains(&plain) {
            let (name, _) = package.add_part(
                Some(&main),
                kind.in_class(class),
                content_type,
                template,
                &bytes,
            )?;
            return Ok(name);
        }
        package.set_part_bytes(&plain, content_type, &bytes)?;
        package.relate(Some(&main), &plain, kind.in_class(class))?;
        Ok(plain)
    }

    /// The address of the element at `loc` in `part`.
    pub fn address(&mut self, part: &PartName, loc: &[usize]) -> Result<Address, EditError> {
        let class = self.class();
        let document = self.read(part)?;
        Ok(Address::new(
            part.clone(),
            path_of(&document.root, loc, class),
        ))
    }

    /// The addresses of every element the batch marked, its marks removed, then those of the
    /// relationships it marked. A touched part the copy no longer holds has none: the package
    /// deletes a relationship part it empties.
    ///
    /// # Errors
    ///
    /// [`EditError::Package`] when a part stored mid-batch cannot be read again.
    pub fn changed_addresses(&mut self) -> Result<Vec<Address>, EditError> {
        let package = self.file.file_package();
        let parts: Vec<PartName> = self
            .touched
            .values()
            .filter(|part| package.contains(part))
            .cloned()
            .collect();
        for part in &parts {
            self.tree(part)?;
        }
        let class = self.class();
        let mut found = Vec::new();
        for (part, document) in self.trees.values_mut() {
            for loc in take_marks(&mut document.root) {
                found.push(Address::new(
                    part.clone(),
                    path_of(&document.root, &loc, class),
                ));
            }
        }
        let related: Vec<(PartName, BTreeSet<String>)> = self
            .related
            .values()
            .filter(|(part, _)| self.file.file_package().contains(part))
            .cloned()
            .collect();
        for (part, ids) in related {
            let root = &self.read(&part)?.root;
            for (index, node) in root.children.iter().enumerate() {
                if let Node::Element(element) = node
                    && relationship_id(element).is_some_and(|id| ids.contains(id))
                {
                    found.push(Address::new(part.clone(), path_of(root, &[index], class)));
                }
            }
        }
        Ok(found)
    }

    /// The class the copy is written in.
    pub fn class(&self) -> ConformanceClass {
        self.file.file_class()
    }

    /// The copy, its changed trees not yet stored.
    pub const fn file(&self) -> &F {
        &self.file
    }

    /// The copy, to change directly; call [`flush`](Self::flush) first, so that no tree read
    /// before goes stale.
    pub const fn file_mut(&mut self) -> &mut F {
        &mut self.file
    }

    /// Store every changed tree back into the copy's package, and forget every tree read.
    ///
    /// # Errors
    ///
    /// [`EditError::Package`] when a part cannot be stored.
    pub fn flush(&mut self) -> Result<(), EditError> {
        for (key, (part, document)) in &self.trees {
            if !self.changed.contains(key) {
                continue;
            }
            let content_type = self
                .file
                .file_package()
                .content_type(part)
                .unwrap_or("application/xml")
                .to_owned();
            self.file.file_package_mut().store_tree(
                part,
                &content_type,
                document,
                write_options(),
            )?;
        }
        self.trees.clear();
        self.changed.clear();
        Ok(())
    }

    /// Whether this batch gave out `id`, or an XML part of the copy holds it.
    fn holds(&self, id: &str) -> Result<bool, EditError> {
        if self.issued.contains(id) {
            return Ok(true);
        }
        let package = self.file.file_package();
        for name in package.part_names()? {
            if package
                .content_type(&name)
                .is_some_and(|content_type| content_type.ends_with("xml"))
                && package
                    .part_bytes(&name)?
                    .windows(id.len())
                    .any(|window| window == id.as_bytes())
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The copy, every changed tree stored.
    pub fn into_file(mut self) -> Result<F, EditError> {
        self.flush()?;
        Ok(self.file)
    }

    /// Whether the list of children of the element at `address` had a finding before the batch.
    pub fn is_broken(&self, address: &Address) -> bool {
        self.broken.contains(address)
    }

    fn load(&mut self, part: &PartName) -> Result<(), EditError> {
        let key = part.folded();
        if !self.trees.contains_key(&key) {
            let document = self.file.file_package().tree_at(part)?;
            self.trees.insert(key, (part.clone(), document));
        }
        Ok(())
    }

    /// A session over `file`.
    pub const fn new(file: F) -> Self {
        Self {
            broken: Vec::new(),
            changed: BTreeSet::new(),
            file,
            issued: BTreeSet::new(),
            related: BTreeMap::new(),
            touched: BTreeMap::new(),
            trees: BTreeMap::new(),
        }
    }

    /// A GUID for `purpose` (the cell or slide, the author, the text), written `{8-4-4-4-12}` in
    /// upper case, that neither the file nor this batch holds.
    pub fn new_guid(&mut self, now: SystemTime, purpose: &str) -> Result<String, EditError> {
        let time = stamp::instant(now);
        let mut count = 0_u32;
        loop {
            let id = stamp::guid(&time, purpose, count);
            if !self.holds(&id)? {
                self.issued.insert(id.clone());
                return Ok(id);
            }
            count += 1;
        }
    }

    /// The tree of `part`, read on first use, to read.
    pub fn read(&mut self, part: &PartName) -> Result<&Document, EditError> {
        self.load(part)?;
        self.trees
            .get(&part.folded())
            .map(|(_, document)| document)
            .ok_or_else(|| EditError::Part(part.clone()))
    }

    /// The part the main part relates with `kind`.
    pub fn related(&self, kind: &RelationshipType) -> Result<Option<PartName>, EditError> {
        related_part(self.file.file_package(), self.file.main_part(), kind)
    }

    /// The part `source` relates with `kind`.
    ///
    /// # Errors
    ///
    /// [`EditError::Part`] when the copy has no part `source`.
    pub fn related_from(
        &self,
        source: &PartName,
        kind: &RelationshipType,
    ) -> Result<Option<PartName>, EditError> {
        Ok(self
            .relationships_from(source)?
            .into_iter()
            .find_map(|related| match related.target {
                Target::Part(name) if is_type(&related.type_uri, kind) => Some(name),
                Target::Part(_) | Target::External(_) | _ => None,
            }))
    }

    /// The relationships of `source`, passing over one whose target is no valid part name.
    fn relationships_from(&self, source: &PartName) -> Result<Vec<RelatedPart>, EditError> {
        let package = self.file.file_package();
        if !package.contains(source) {
            return Err(EditError::Part(source.clone()));
        }
        Ok(package
            .relationships_of(Some(source))
            .into_iter()
            .filter_map(Result::ok)
            .collect())
    }

    /// Remove `part` from the copy with every relationship to it, then each part it related that
    /// nothing left relates. The elements that named those relationships are the caller's to
    /// remove.
    ///
    /// # Errors
    ///
    /// [`EditError::Part`] when the copy has no such part.
    pub fn remove_part(&mut self, part: &PartName) -> Result<(), EditError> {
        if !self.file.file_package().contains(part) {
            return Err(EditError::Part(part.clone()));
        }
        self.flush()?;
        let mut doomed = vec![part.clone()];
        while let Some(next) = doomed.pop() {
            let package = self.file.file_package_mut();
            if !package.contains(&next) {
                continue;
            }
            let own = parts_of(package, Some(&next));
            package.remove_part(&next)?;
            self.touched.remove(&next.folded());
            for name in own {
                if !is_related(self.file.file_package(), &name)? {
                    doomed.push(name);
                }
            }
        }
        Ok(())
    }

    /// Store `part` now when it is a relationship part, so that what follows in the batch reads
    /// and adds to the relationships this operation left.
    ///
    /// # Errors
    ///
    /// The errors of [`flush`](Self::flush).
    pub fn settle(&mut self, part: &PartName) -> Result<(), EditError> {
        if part.extension() == "rels" {
            let document = self.tree(part)?;
            let ids: Vec<String> = take_marks(&mut document.root)
                .iter()
                .filter_map(|loc| at(&document.root, loc))
                .filter_map(relationship_id)
                .map(str::to_owned)
                .collect();
            let held: BTreeSet<String> = document
                .root
                .child_elements()
                .filter_map(relationship_id)
                .map(str::to_owned)
                .collect();
            let (_, related) = self
                .related
                .entry(part.folded())
                .or_insert_with(|| (part.clone(), BTreeSet::new()));
            related.extend(ids);
            // The package may give the `Id` of a deleted relationship to a new one.
            related.retain(|id| held.contains(id));
            self.flush()?;
        }
        Ok(())
    }

    /// The part the relationship `id` of `source` names; `None` for an id it has not, or one that
    /// names something outside the package.
    ///
    /// # Errors
    ///
    /// [`EditError::Part`] when the copy has no part `source`.
    pub fn target_of(&self, source: &PartName, id: &str) -> Result<Option<PartName>, EditError> {
        Ok(self
            .relationships_from(source)?
            .into_iter()
            .find(|related| related.id == id)
            .and_then(|related| match related.target {
                Target::Part(name) => Some(name),
                Target::External(_) | _ => None,
            }))
    }

    /// The tree of `part`, read on first use, to change; the part is stored back by
    /// [`flush`](Self::flush).
    pub fn tree(&mut self, part: &PartName) -> Result<&mut Document, EditError> {
        self.load(part)?;
        let key = part.folded();
        self.changed.insert(key.clone());
        self.touched.insert(key.clone(), part.clone());
        self.trees
            .get_mut(&key)
            .map(|(_, document)| document)
            .ok_or_else(|| EditError::Part(part.clone()))
    }

    /// The session, knowing the elements whose list of children is `broken`.
    pub fn with_broken(mut self, broken: Vec<Address>) -> Self {
        self.broken = broken;
        self
    }
}

impl Session<Docx> {
    /// The parts holding the document's stories.
    pub fn stories(&self) -> Result<Vec<PartName>, EditError> {
        stories(&self.file)
    }
}

/// Drop each declaration of `element` that the scope at `loc` under `root` already makes with the
/// same namespace.
pub fn drop_bound_declarations(root: &Element, loc: &[usize], element: &mut Element) {
    let mut scope: Vec<&NamespaceDeclaration> = root.namespace_declarations.iter().collect();
    let mut current = root;
    for index in loc {
        if let Some(Node::Element(child)) = current.children.get(*index) {
            scope.extend(child.namespace_declarations.iter());
            current = child;
        }
    }
    element.namespace_declarations.retain(|declaration| {
        scope
            .iter()
            .rev()
            .find(|bound| bound.prefix == declaration.prefix)
            .is_none_or(|bound| {
                Namespace::from_uri(&bound.uri) != Namespace::from_uri(&declaration.uri)
            })
    });
}

/// Whether the package itself or any part of it relates `part`.
fn is_related(package: &Package, part: &PartName) -> Result<bool, EditError> {
    let folded = part.folded();
    let relates = |source: Option<&PartName>| {
        parts_of(package, source)
            .iter()
            .any(|name| name.folded() == folded)
    };
    Ok(relates(None) || package.part_names()?.iter().any(|name| relates(Some(name))))
}

/// Whether the relationship type `type_uri` is `kind`, in either class's spelling.
pub fn is_type(type_uri: &str, kind: &RelationshipType) -> bool {
    type_uri == kind.transitional || type_uri == kind.strict
}

/// The parts `source` relates (`None`: the package), passing over a target that is no valid part
/// name.
fn parts_of(package: &Package, source: Option<&PartName>) -> Vec<PartName> {
    package
        .relationships_of(source)
        .into_iter()
        .filter_map(|related| match related.ok()?.target {
            Target::Part(name) => Some(name),
            Target::External(_) | _ => None,
        })
        .collect()
}

fn relationship_id(element: &Element) -> Option<&str> {
    element.attribute(&Namespace::None, "Id")
}

/// The part `source` relates with a relationship of type `kind`; `None` when it relates none.
///
/// # Errors
///
/// The errors of [`Package::related`].
pub fn related_part(
    package: &Package,
    source: &PartName,
    kind: &RelationshipType,
) -> Result<Option<PartName>, EditError> {
    Ok(package
        .related(Some(source))?
        .into_iter()
        .find_map(|related| match related.target {
            Target::Part(name) if is_type(&related.type_uri, kind) => Some(name),
            Target::Part(_) | Target::External(_) | _ => None,
        }))
}

/// The element `address` names, and its place under its part's root.
///
/// # Errors
///
/// [`EditError::NotFound`] when the part has no such element.
pub fn resolve(document: &Document, address: &Address) -> Result<Loc, EditError> {
    find(&document.root, &address.path).ok_or_else(|| EditError::NotFound(address.clone()))
}

/// The main document part and every part holding a story of it, in that order.
///
/// # Errors
///
/// The errors of [`Package::related`].
pub fn stories(docx: &Docx) -> Result<Vec<PartName>, EditError> {
    let main = docx.main_document_part().clone();
    let mut parts = vec![main.clone()];
    for related in docx.package().related(Some(&main))? {
        if let Target::Part(name) = related.target
            && STORIES.iter().any(|kind| is_type(&related.type_uri, kind))
            && !parts.contains(&name)
        {
            parts.push(name);
        }
    }
    Ok(parts)
}

/// How the editor writes a part back: compact, every declaration kept.
pub const fn write_options() -> WriteOptions {
    WriteOptions::new(Layout::Compact, false)
}
