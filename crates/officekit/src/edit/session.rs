//! One batch's work on a copy of the document: the parts it reads as element trees, the parts
//! it changes, and the parts a Word document's stories live in.

use alloc::collections::{BTreeMap, BTreeSet};

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Document, Element, NamespaceDeclaration, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use officekit_xml::write::{Layout, WriteOptions};

use super::EditError;
use super::address::Address;
use super::tree::{Loc, find, path_of, take_marks};
use crate::docx::Docx;

/// The relationship types of the parts that hold a Word document's text besides its main part.
const STORIES: [RelationshipType; 5] = [
    RelationshipType::HEADER,
    RelationshipType::FOOTER,
    RelationshipType::FOOTNOTES,
    RelationshipType::ENDNOTES,
    RelationshipType::COMMENTS,
];

/// A copy of the document with the element trees of the parts read so far.
#[derive(Debug)]
pub struct Session {
    changed: BTreeSet<String>,
    docx: Docx,
    touched: BTreeMap<String, PartName>,
    trees: BTreeMap<String, (PartName, Document)>,
}

impl Session {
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
        let main = self.docx.main_document_part().clone();
        let class = self.class();
        let document = Document::new(
            r#"xml version="1.0" encoding="UTF-8" standalone="yes""#,
            root,
        );
        let bytes = document.to_xml(write_options());
        let plain = PartName::new(&template.replace("{}", ""))?;
        let package = self.docx.package_mut();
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

    /// The addresses of every element the batch marked, its marks removed.
    ///
    /// # Errors
    ///
    /// [`EditError::Package`] when a part stored mid-batch cannot be read again.
    pub fn changed_addresses(&mut self) -> Result<Vec<Address>, EditError> {
        let parts: Vec<PartName> = self.touched.values().cloned().collect();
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
        Ok(found)
    }

    /// The class the copy is written in.
    pub const fn class(&self) -> ConformanceClass {
        self.docx.conformance_class()
    }

    /// The copy, its changed trees not yet stored.
    pub const fn docx(&self) -> &Docx {
        &self.docx
    }

    /// The copy, to change directly; call [`flush`](Self::flush) first, so that no tree read
    /// before goes stale.
    pub const fn docx_mut(&mut self) -> &mut Docx {
        &mut self.docx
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
                .docx
                .package()
                .content_type(part)
                .unwrap_or("application/xml")
                .to_owned();
            self.docx
                .package_mut()
                .store_tree(part, &content_type, document, write_options())?;
        }
        self.trees.clear();
        self.changed.clear();
        Ok(())
    }

    /// The copy, every changed tree stored.
    pub fn into_docx(mut self) -> Result<Docx, EditError> {
        self.flush()?;
        Ok(self.docx)
    }

    fn load(&mut self, part: &PartName) -> Result<(), EditError> {
        let key = part.folded();
        if !self.trees.contains_key(&key) {
            let document = self.docx.package().tree_at(part)?;
            self.trees.insert(key, (part.clone(), document));
        }
        Ok(())
    }

    /// A session over `docx`.
    pub const fn new(docx: Docx) -> Self {
        Self {
            changed: BTreeSet::new(),
            docx,
            touched: BTreeMap::new(),
            trees: BTreeMap::new(),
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
        related_part(self.docx.package(), self.docx.main_document_part(), kind)
    }

    /// The parts holding the document's stories.
    pub fn stories(&self) -> Result<Vec<PartName>, EditError> {
        stories(&self.docx)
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

/// Whether the relationship type `type_uri` is `kind`, in either class's spelling.
pub fn is_type(type_uri: &str, kind: &RelationshipType) -> bool {
    type_uri == kind.transitional || type_uri == kind.strict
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
