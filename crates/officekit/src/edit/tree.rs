//! The element-tree helpers the editor shares: names in the `w` namespace and its neighbours,
//! element locations as child indices, and the marks that follow an element through a batch.

use alloc::sync::Arc;

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Attribute, Element, NamespaceDeclaration, Node};
use officekit_xml::name::{Namespace, QName};

use crate::validation::error::Step;

pub const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
pub const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
pub const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
pub const P14: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
pub const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub const S: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
pub const W14: &str = "http://schemas.microsoft.com/office/word/2010/wordml";
pub const W15: &str = "http://schemas.microsoft.com/office/word/2012/wordml";
pub const XML: &str = "http://www.w3.org/XML/1998/namespace";

/// The namespace of the marks a batch puts on the elements it creates or changes; no part keeps
/// one once the batch ends.
const MARK: &str = "urn:officekit:edit";

const MARK_PREFIX: &str = "okmark";

/// A place in a tree: the index of each node among its parent's children, from the root down.
pub type Loc = Vec<usize>;

/// The attribute `local` of `element` in the namespace `uri`.
pub fn attribute<'element>(
    element: &'element Element,
    uri: &str,
    local: &str,
) -> Option<&'element str> {
    element.attribute(&Namespace::from_uri(uri), local)
}

/// The element at `loc` under `root`.
pub fn at<'root>(root: &'root Element, loc: &[usize]) -> Option<&'root Element> {
    let mut element = root;
    for index in loc {
        let Some(Node::Element(child)) = element.children.get(*index) else {
            return None;
        };
        element = child;
    }
    Some(element)
}

/// The element at `loc` under `root`, to change.
pub fn at_mut<'root>(root: &'root mut Element, loc: &[usize]) -> Option<&'root mut Element> {
    let mut element = root;
    for index in loc {
        let Some(Node::Element(child)) = element.children.get_mut(*index) else {
            return None;
        };
        element = child;
    }
    Some(element)
}

/// Whether `value` is an `ST_OnOff` that is on; an absent value is on.
pub fn is_on(value: Option<&str>) -> bool {
    !matches!(value, Some("0" | "false" | "off"))
}

/// Whether `element` is `local` in the `w` namespace.
pub fn is_w(element: &Element, local: &str) -> bool {
    is_named(element, W, local)
}

/// Whether `element` is `local` in the namespace `uri`.
pub fn is_named(element: &Element, uri: &str, local: &str) -> bool {
    &*element.name.local == local && element.name.namespace == Namespace::from_uri(uri)
}

/// Every element under `root`, `root` included, with its place, in document order.
pub fn locations(root: &Element) -> Vec<(Loc, &Element)> {
    let mut found = Vec::new();
    let mut stack: Vec<(Loc, &Element)> = vec![(Vec::new(), root)];
    while let Some((loc, element)) = stack.pop() {
        for (index, node) in element.children.iter().enumerate().rev() {
            if let Node::Element(child) = node {
                let mut inner = loc.clone();
                inner.push(index);
                stack.push((inner, child));
            }
        }
        found.push((loc, element));
    }
    found
}

/// Mark `element`, so that the batch can name it once every operation has run. The mark declares
/// its own namespace, so a part stored in the middle of a batch still parses.
pub fn mark(element: &mut Element) {
    if !is_marked(element) {
        element.attributes.push(Attribute::new(
            QName::new(
                Arc::from(MARK_PREFIX),
                Arc::from("changed"),
                Namespace::from_uri(MARK),
            ),
            String::new(),
        ));
        element
            .namespace_declarations
            .push(NamespaceDeclaration::new(
                MARK_PREFIX.to_owned(),
                MARK.to_owned(),
            ));
    }
}

/// Whether the part of `bytes` holds an element that carries the batch's mark.
pub fn holds_mark(bytes: &[u8]) -> bool {
    bytes
        .windows(MARK.len())
        .any(|window| window == MARK.as_bytes())
}

/// Whether `element` carries the batch's mark.
pub fn is_marked(element: &Element) -> bool {
    element
        .attribute(&Namespace::from_uri(MARK), "changed")
        .is_some()
}

/// Remove the batch's mark from `element` and every element under it; the places of the marked
/// ones, in document order.
pub fn take_marks(root: &mut Element) -> Vec<Loc> {
    let marked: Vec<Loc> = locations(root)
        .into_iter()
        .filter(|(_, element)| is_marked(element))
        .map(|(loc, _)| loc)
        .collect();
    for loc in &marked {
        if let Some(element) = at_mut(root, loc) {
            let namespace = Namespace::from_uri(MARK);
            element
                .attributes
                .retain(|found| found.name.namespace != namespace);
            element
                .namespace_declarations
                .retain(|declaration| declaration.uri != MARK);
        }
    }
    marked
}

/// A `w` element with no attributes or children, prefixed as `prefix` says.
pub fn new_w(prefix: &str, local: &str) -> Element {
    Element::new(QName::new(
        Arc::from(prefix),
        Arc::from(local),
        Namespace::from_uri(W),
    ))
}

/// A qualified name in `uri` with `prefix`.
pub fn qname(prefix: &str, local: &str, uri: &str) -> QName {
    QName::new(
        Arc::from(prefix),
        Arc::from(local),
        Namespace::from_uri(uri),
    )
}

/// Set the attribute `local` of the namespace `uri` written with `prefix`, adding it when absent.
pub fn set_attribute(element: &mut Element, prefix: &str, uri: &str, local: &str, value: &str) {
    let namespace = Namespace::from_uri(uri);
    if let Some(found) = element
        .attributes
        .iter_mut()
        .find(|found| &*found.name.local == local && found.name.namespace == namespace)
    {
        value.clone_into(&mut found.value);
    } else {
        element
            .attributes
            .push(Attribute::new(qname(prefix, local, uri), value.to_owned()));
    }
}

/// The prefix the scope at `loc` binds to `uri`: the nearest declaration of the element or its
/// ancestors.
pub fn prefix_of(root: &Element, loc: &[usize], uri: &str) -> Option<String> {
    let namespace = Namespace::from_uri(uri);
    let mut scopes = vec![root];
    let mut element = root;
    for index in loc {
        if let Some(Node::Element(child)) = element.children.get(*index) {
            scopes.push(child);
            element = child;
        }
    }
    scopes.iter().rev().find_map(|scoped| {
        scoped
            .namespace_declarations
            .iter()
            .find(|declaration| Namespace::from_uri(&declaration.uri) == namespace)
            .map(|declaration| declaration.prefix.clone())
    })
}

/// The `w` prefix of a part whose root is `root`.
pub fn w_prefix(root: &Element) -> String {
    if root.name.namespace == Namespace::from_uri(W) {
        root.name.prefix.to_string()
    } else {
        prefix_of(root, &[], W).unwrap_or_else(|| "w".to_owned())
    }
}

/// Declare `uri` under `prefix` on `root` when nothing there binds it; the prefix it is bound to.
pub fn declare(root: &mut Element, prefix: &str, uri: &str, class: ConformanceClass) -> String {
    if let Some(bound) = prefix_of(root, &[], uri) {
        return bound;
    }
    let written = Namespace::from_uri(uri);
    root.namespace_declarations.push(NamespaceDeclaration::new(
        prefix.to_owned(),
        written.uri(class).to_owned(),
    ));
    prefix.to_owned()
}

/// The URI of `namespace` as `class` writes it.
pub fn uri_of(namespace: &Namespace, class: ConformanceClass) -> String {
    namespace.uri(class).to_owned()
}

/// The path of the element at `loc` under `root`, in the form the validator prints.
pub fn path_of(root: &Element, loc: &[usize], class: ConformanceClass) -> Vec<Step> {
    let mut steps = vec![Step::new(
        &root.name.prefix,
        &uri_of(&root.name.namespace, class),
        &root.name.local,
        1,
    )];
    let mut element = root;
    for index in loc {
        let Some(Node::Element(child)) = element.children.get(*index) else {
            break;
        };
        let same = element.children[..*index]
            .iter()
            .filter(|node| {
                matches!(node, Node::Element(sibling)
                    if sibling.name.local == child.name.local
                        && sibling.name.namespace == child.name.namespace)
            })
            .count();
        steps.push(Step::new(
            &child.name.prefix,
            &uri_of(&child.name.namespace, class),
            &child.name.local,
            u32::try_from(same + 1).unwrap_or(u32::MAX),
        ));
        element = child;
    }
    steps
}

/// Whether `element` is the element `step` names, apart from its place.
fn names(element: &Element, step: &Step) -> bool {
    if *element.name.local != *step.local {
        return false;
    }
    if step.namespace.is_empty() {
        *element.name.prefix == *step.prefix
    } else {
        element.name.namespace == Namespace::from_uri(&step.namespace)
    }
}

/// The place under `root` of the element `path` names; `None` when the tree has none.
pub fn find(root: &Element, path: &[Step]) -> Option<Loc> {
    let (first, rest) = path.split_first()?;
    if !names(root, first) || first.index != 1 {
        return None;
    }
    let mut loc = Vec::new();
    let mut element = root;
    for step in rest {
        let mut seen = 0_u32;
        let mut found = None;
        for (index, node) in element.children.iter().enumerate() {
            if let Node::Element(child) = node
                && names(child, step)
            {
                seen += 1;
                if seen == step.index {
                    found = Some((index, child));
                    break;
                }
            }
        }
        let (index, child) = found?;
        loc.push(index);
        element = child;
    }
    Some(loc)
}
