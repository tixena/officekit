//! The JSON form of the element tree: each element an object of its name, the namespace
//! declarations it makes, its attributes and its children, in their order.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;

use officekit_xml::element::{Attribute, Document, Element, NamespaceDeclaration, Node};
use officekit_xml::name::{Namespace, QName};
use serde_json::{Map, Value};

use super::EditError;
use super::tree::XML;

/// Prefix to URI, as the declarations in scope bind them; the empty prefix is the default
/// namespace.
pub type Scope = BTreeMap<String, String>;

/// `element` and everything under it as JSON.
///
/// The top object declares, besides the declarations `element` makes, every prefix used under it
/// that `scope`, the declarations of its ancestors, binds; so the payload stands alone.
///
/// ```rust
/// use officekit::edit::json::{element_from_json, element_to_json};
/// use officekit_xml::parse::parse;
///
/// # fn main() -> Result<(), Box<dyn core::error::Error>> {
/// let part = parse(br#"<w:p xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:r><w:t>Hi</w:t></w:r></w:p>"#)?;
/// let json = element_to_json(&part.root, &Default::default());
/// assert_eq!(json["children"][0]["children"][0]["children"][0], "Hi");
/// assert_eq!(element_from_json(&json, &Default::default())?, part.root);
/// # Ok(())
/// # }
/// ```
#[must_use = "this only returns the value"]
pub fn element_to_json(element: &Element, scope: &Scope) -> Value {
    let mut used = BTreeSet::new();
    used_prefixes(element, &mut used);
    let mut namespaces = own_declarations(element);
    let mut inner = Scope::new();
    declared_below(element, &mut inner);
    for prefix in &used {
        if prefix == "xml" || namespaces.contains_key(prefix) || inner.contains_key(prefix) {
            continue;
        }
        if let Some(uri) = scope.get(prefix) {
            namespaces.insert(prefix.clone(), Value::String(uri.clone()));
        }
    }
    element_object(element, namespaces)
}

/// The declarations made below `element`, which a prefix used there may rely on.
fn declared_below(element: &Element, found: &mut Scope) {
    for child in element.child_elements() {
        for declaration in &child.namespace_declarations {
            found.insert(declaration.prefix.clone(), declaration.uri.clone());
        }
        declared_below(child, found);
    }
}

/// The object of one element and its subtree, with `namespaces` as its declarations; each
/// element under it keeps the declarations the tree gives it.
fn element_object(element: &Element, namespaces: Map<String, Value>) -> Value {
    let mut object = Map::new();
    object.insert("name".to_owned(), Value::String(written(&element.name)));
    if !namespaces.is_empty() {
        object.insert("namespaces".to_owned(), Value::Object(namespaces));
    }
    if !element.attributes.is_empty() {
        let attributes: Map<String, Value> = element
            .attributes
            .iter()
            .map(|attribute| {
                (
                    written(&attribute.name),
                    Value::String(attribute.value.clone()),
                )
            })
            .collect();
        object.insert("attributes".to_owned(), Value::Object(attributes));
    }
    if !element.children.is_empty() {
        let children = element.children.iter().map(node_value).collect();
        object.insert("children".to_owned(), Value::Array(children));
    }
    Value::Object(object)
}

/// The declarations `element` makes, as a `namespaces` object.
fn own_declarations(element: &Element) -> Map<String, Value> {
    element
        .namespace_declarations
        .iter()
        .map(|declaration| {
            (
                declaration.prefix.clone(),
                Value::String(declaration.uri.clone()),
            )
        })
        .collect()
}

/// A whole part: its declaration, the nodes before and after the root, and the root.
#[must_use = "this only returns the value"]
pub fn document_to_json(document: &Document) -> Value {
    let mut object = Map::new();
    if let Some(declaration) = &document.declaration {
        object.insert("declaration".to_owned(), Value::String(declaration.clone()));
    }
    object.insert(
        "prolog".to_owned(),
        Value::Array(document.prolog.iter().map(node_value).collect()),
    );
    object.insert(
        "root".to_owned(),
        element_object(&document.root, own_declarations(&document.root)),
    );
    object.insert(
        "epilog".to_owned(),
        Value::Array(document.epilog.iter().map(node_value).collect()),
    );
    Value::Object(object)
}

/// The element a JSON object gives, its prefixes resolved through its own `namespaces` and
/// `scope`.
///
/// # Errors
///
/// [`EditError::Json`] for a value that is not an element object, or that uses a prefix no
/// `namespaces` object in scope declares.
pub fn element_from_json(value: &Value, scope: &Scope) -> Result<Element, EditError> {
    let object = value
        .as_object()
        .ok_or_else(|| EditError::Json(format!("an element is an object: {value}")))?;
    let mut inner = scope.clone();
    let mut declarations = Vec::new();
    if let Some(written) = object.get("namespaces") {
        let namespaces = written
            .as_object()
            .ok_or_else(|| EditError::Json(format!("namespaces is an object: {written}")))?;
        for (prefix, written_uri) in namespaces {
            let uri = written_uri.as_str().ok_or_else(|| {
                EditError::Json(format!("a namespace URI is a string: {written_uri}"))
            })?;
            inner.insert(prefix.clone(), uri.to_owned());
            declarations.push(NamespaceDeclaration::new(prefix.clone(), uri.to_owned()));
        }
    }
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| EditError::Json(format!("an element needs a name: {value}")))?;
    let mut element = Element::new(resolve(name, &inner, true)?);
    element.namespace_declarations = declarations;
    if let Some(written) = object.get("attributes") {
        let attributes = written
            .as_object()
            .ok_or_else(|| EditError::Json(format!("attributes is an object: {written}")))?;
        for (attribute, written_value) in attributes {
            let text = written_value.as_str().ok_or_else(|| {
                EditError::Json(format!(
                    "the attribute {attribute} is a string: {written_value}"
                ))
            })?;
            element.attributes.push(Attribute::new(
                resolve(attribute, &inner, false)?,
                text.to_owned(),
            ));
        }
    }
    if let Some(written) = object.get("children") {
        let children = written
            .as_array()
            .ok_or_else(|| EditError::Json(format!("children is an array: {written}")))?;
        for child in children {
            element.children.push(node_from_json(child, &inner)?);
        }
    }
    Ok(element)
}

/// A whole part from the JSON [`document_to_json`] writes.
///
/// # Errors
///
/// [`EditError::Json`] for a value of another shape, and the errors of [`element_from_json`].
pub fn document_from_json(value: &Value) -> Result<Document, EditError> {
    let root = value
        .get("root")
        .ok_or_else(|| EditError::Json("a part needs a root".to_owned()))?;
    let nodes = |key: &str| -> Result<Vec<Node>, EditError> {
        value
            .get(key)
            .and_then(Value::as_array)
            .map_or_else(Vec::new, Clone::clone)
            .iter()
            .map(|node| node_from_json(node, &Scope::new()))
            .collect()
    };
    let mut document = Document::new("", element_from_json(root, &Scope::new())?);
    document.declaration = value
        .get("declaration")
        .and_then(Value::as_str)
        .map(str::to_owned);
    document.prolog = nodes("prolog")?;
    document.epilog = nodes("epilog")?;
    Ok(document)
}

fn node_from_json(value: &Value, scope: &Scope) -> Result<Node, EditError> {
    if let Some(text) = value.as_str() {
        return Ok(Node::Text(text.to_owned()));
    }
    let text_of = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    if let Some(comment) = text_of("comment") {
        return Ok(Node::Comment(comment));
    }
    if let Some(cdata) = text_of("cdata") {
        return Ok(Node::CData(cdata));
    }
    if let Some(instruction) = value.get("processing_instruction") {
        let part = |key: &str| {
            instruction
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        return Ok(Node::ProcessingInstruction {
            content: part("content"),
            target: part("target"),
        });
    }
    element_from_json(value, scope).map(Node::Element)
}

fn node_value(node: &Node) -> Value {
    match node {
        Node::CData(text) => single("cdata", Value::String(text.clone())),
        Node::Comment(text) => single("comment", Value::String(text.clone())),
        Node::Element(element) => element_object(element, own_declarations(element)),
        Node::ProcessingInstruction { content, target } => {
            let mut instruction = Map::new();
            instruction.insert("target".to_owned(), Value::String(target.clone()));
            instruction.insert("content".to_owned(), Value::String(content.clone()));
            single("processing_instruction", Value::Object(instruction))
        }
        Node::Text(text) => Value::String(text.clone()),
        _ => Value::Null,
    }
}

/// The name `written` in a payload, its prefix resolved in `scope`; an element without a prefix
/// takes the default namespace, an attribute without one none.
fn resolve(written: &str, scope: &Scope, element: bool) -> Result<QName, EditError> {
    let (prefix, local) = written.split_once(':').unwrap_or(("", written));
    let namespace = if prefix == "xml" {
        Namespace::from_uri(XML)
    } else if prefix.is_empty() && !element {
        Namespace::None
    } else {
        match scope.get(prefix) {
            Some(uri) => Namespace::from_uri(uri),
            None if prefix.is_empty() => Namespace::None,
            None => return Err(EditError::UndeclaredPrefix(prefix.to_owned())),
        }
    };
    Ok(QName::new(Arc::from(prefix), Arc::from(local), namespace))
}

fn single(key: &str, value: Value) -> Value {
    let mut object = Map::new();
    object.insert(key.to_owned(), value);
    Value::Object(object)
}

/// The prefixes the names of `element` and its subtree use.
fn used_prefixes(element: &Element, used: &mut BTreeSet<String>) {
    if !element.name.prefix.is_empty() {
        used.insert(element.name.prefix.to_string());
    } else if element.name.namespace != Namespace::None {
        used.insert(String::new());
    } else {
        // An element in no namespace needs no declaration.
    }
    for attribute in &element.attributes {
        if !attribute.name.prefix.is_empty() {
            used.insert(attribute.name.prefix.to_string());
        }
    }
    for child in element.child_elements() {
        used_prefixes(child, used);
    }
}

fn written(name: &QName) -> String {
    if name.prefix.is_empty() {
        name.local.to_string()
    } else {
        format!("{}:{}", name.prefix, name.local)
    }
}
