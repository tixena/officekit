//! The field refresh: a committed batch sets `w:updateFields`, so Word offers to recalculate the
//! document's fields when it opens it.

use officekit_xml::element::{Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::relationship::RelationshipType;

use super::EditError;
use super::session::Session;
use super::tree::{W, declare, is_w, new_w, set_attribute, w_prefix};
use crate::docx::Docx;
use crate::parts::document_settings;

/// The children of `w:settings` that come after `w:updateFields` in its schema sequence.
const AFTER: [&str; 21] = [
    "hdrShapeDefaults",
    "footnotePr",
    "endnotePr",
    "compat",
    "docVars",
    "rsids",
    "mathPr",
    "attachedSchema",
    "themeFontLang",
    "clrSchemeMapping",
    "doNotIncludeSubdocsInStats",
    "doNotAutoCompressPictures",
    "forceUpgrade",
    "captions",
    "readModeInkLockDown",
    "smartTagType",
    "schemaLibrary",
    "shapeDefaults",
    "doNotEmbedSmartTags",
    "decimalSymbol",
    "listSeparator",
];

/// Set `<w:updateFields w:val="true"/>` in the settings part, made when the document has none.
/// Settings whose list of children is already broken stay as they are: the insert would change it.
pub fn refresh_fields(session: &mut Session<Docx>) -> Result<(), EditError> {
    let class = session.class();
    let part = if let Some(part) = session.related(&RelationshipType::SETTINGS)? {
        let root = session.address(&part, &[])?;
        if session.is_broken(&root) {
            return Ok(());
        }
        part
    } else {
        let mut root = new_w("w", "settings");
        declare(&mut root, "w", W, class);
        session.add_part(
            &RelationshipType::SETTINGS,
            document_settings::CONTENT_TYPE,
            "/word/settings{}.xml",
            root,
        )?
    };
    let document = session.tree(&part)?;
    let root = &mut document.root;
    let prefix = w_prefix(root);
    if let Some(Node::Element(existing)) = root
        .children
        .iter_mut()
        .find(|node| matches!(node, Node::Element(element) if is_w(element, "updateFields")))
    {
        set_attribute(existing, &prefix, W, "val", "true");
        return Ok(());
    }
    let mut update = new_w(&prefix, "updateFields");
    set_attribute(&mut update, &prefix, W, "val", "true");
    let place = root
        .children
        .iter()
        .position(|node| matches!(node, Node::Element(element) if comes_after(element)))
        .unwrap_or(root.children.len());
    root.children.insert(place, Node::Element(update));
    Ok(())
}

/// Whether `element` goes after `w:updateFields`: a later child of the sequence, or an extension
/// element of another namespace.
fn comes_after(element: &Element) -> bool {
    element.name.namespace != Namespace::from_uri(W) || AFTER.contains(&&*element.name.local)
}
