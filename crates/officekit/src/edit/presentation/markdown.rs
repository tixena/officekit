//! Markdown in the text of a shape: a shape's paragraphs replaced with the ones markdown gives, in
//! the shape's own formatting, and the bullets its list style gives.

use alloc::sync::Arc;
use core::array;

use officekit_markup::Read;
use officekit_markup::drawing::{TextBulletContent, TextListStyles};
use officekit_markup::presentation::{
    NotesTextStyle, SlideMasterBodyTextStyle, SlideMasterOtherTextStyle, SlideMasterTitleTextStyle,
};
use officekit_xml::element::{Attribute, Element, NamespaceDeclaration, Node};
use officekit_xml::name::{Namespace, QName};
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use os_shim::System;

use super::PresentationMarkdown;
use super::outline::inherited;
use super::slides::{child, placeholder, placeholder_type, related};
use crate::drawing::text::{StyleList, TextLevels};
use crate::edit::address::Address;
use crate::edit::session::{Session, drop_bound_declarations, resolve};
use crate::edit::tree::{
    A, P, at, at_mut, is_named, locations, mark, qname, set_attribute, uri_of,
};
use crate::edit::{EditError, standalone};
use crate::pptx::Pptx;

/// The elements that give a paragraph its bullet.
const BULLETS: [&str; 4] = ["buAutoNum", "buBlip", "buChar", "buNone"];

/// The deepest level of a paragraph, from 0.
const DEEPEST_LEVEL: usize = 8;

/// The indent of a list item where the slide master gives none.
const HANGING_INDENT: i32 = -342_900;

/// What a level's left margin adds to the one above it where the slide master gives no indent.
const LEVEL_MARGIN: i32 = 457_200;

/// The left margin of a top-level list item where the slide master gives no indent.
const TOP_MARGIN: i32 = 342_900;

/// The `marL` and `indent` of a list item at each level.
type Indents = [(i32, i32); 9];

/// Put `element` under `holder`, before the first child of `later`, `a:` elements the schema
/// orders after it.
fn insert_before(holder: &mut Element, element: Element, later: &[&str]) {
    let place = holder
        .children
        .iter()
        .position(|node| {
            matches!(node, Node::Element(found)
                if later.iter().any(|local| is_named(found, A, local)))
        })
        .unwrap_or(holder.children.len());
    holder.children.insert(place, Node::Element(element));
}

/// Put the bullet `element` in the `a:pPr` `properties`, where the schema orders it.
fn insert_bullet(properties: &mut Element, element: Element) {
    insert_before(properties, element, &["tabLst", "defRPr", "extLst"]);
}

fn is_bullet(element: &Element) -> bool {
    BULLETS.iter().any(|local| is_named(element, A, local))
}

/// The unprefixed attribute `local`.
fn plain_attribute(local: &str, value: &str) -> Attribute {
    Attribute::new(QName::unprefixed(local, ""), value.to_owned())
}

/// The first `a:` child `local` of `holder`, taken out of it.
fn take_child(holder: &mut Element, local: &str) -> Option<Element> {
    let index = holder
        .children
        .iter()
        .position(|node| matches!(node, Node::Element(found) if is_named(found, A, local)))?;
    if let Node::Element(found) = holder.children.remove(index) {
        Some(found)
    } else {
        None
    }
}

/// The roots of the parts a placeholder of the part `part`, whose root is `root`, inherits from,
/// the nearest first: a slide's layout and master, a layout's master, a notes slide's notes
/// master.
pub fn ancestors(
    package: &Package,
    part: &PartName,
    root: &Element,
) -> Result<Vec<Element>, EditError> {
    let kinds: &[RelationshipType] = match &*root.name.local {
        "sld" => &[
            RelationshipType::SLIDE_LAYOUT,
            RelationshipType::SLIDE_MASTER,
        ],
        "sldLayout" => &[RelationshipType::SLIDE_MASTER],
        "notes" => &[RelationshipType::NOTES_MASTER],
        _ => &[],
    };
    let mut found = Vec::new();
    let mut source = part.clone();
    for kind in kinds {
        let Some(name) = related(package, &source, kind) else {
            break;
        };
        found.push(package.tree_at(&name)?.root);
        source = name;
    }
    Ok(found)
}

/// The levels the list `local` of `holder` gives, none when it has no such child.
fn levels_of<L>(holder: &Element, uri: &str, local: &str) -> TextLevels
where
    L: Read + StyleList,
{
    child(holder, uri, local).map_or_default(|list| TextLevels::of(&L::read(list)))
}

/// The levels of the `a:lstStyle` of `shape`.
fn own_levels(shape: &Element) -> TextLevels {
    child(shape, P, "txBody")
        .map_or_default(|body| levels_of::<TextListStyles>(body, A, "lstStyle"))
}

/// The levels the master `sheet` gives a placeholder of type `kind`.
fn sheet_levels(sheet: &Element, kind: &str) -> TextLevels {
    if is_named(sheet, P, "notesMaster") {
        return levels_of::<NotesTextStyle>(sheet, P, "notesStyle");
    }
    child(sheet, P, "txStyles").map_or_default(|styles| match kind {
        "title" | "ctrTitle" => levels_of::<SlideMasterTitleTextStyle>(styles, P, "titleStyle"),
        "body" | "obj" | "subTitle" => {
            levels_of::<SlideMasterBodyTextStyle>(styles, P, "bodyStyle")
        }
        _ => levels_of::<SlideMasterOtherTextStyle>(styles, P, "otherStyle"),
    })
}

/// The list style of the placeholder `shape` of the part `root`: its own, over those of the
/// placeholders it inherits from in `inherited_from`, over its master's; `None` for a shape that is
/// no placeholder.
fn list_style(shape: &Element, root: &Element, inherited_from: &[Element]) -> Option<TextLevels> {
    let mut wanted = placeholder(shape)?;
    let kind = placeholder_type(wanted);
    let mut levels = own_levels(shape);
    for ancestor in inherited_from {
        if let Some(found) = inherited(ancestor, wanted) {
            levels = levels.over(&own_levels(found));
            wanted = placeholder(found).unwrap_or(wanted);
        }
    }
    Some(levels.over(&sheet_levels(inherited_from.last().unwrap_or(root), kind)))
}

/// The root of the slide master over the part `part`, whose root is `root`; the presentation's
/// first for a part that has none.
fn slide_master(
    pptx: &Pptx,
    part: &PartName,
    root: &Element,
) -> Result<Option<Element>, EditError> {
    let above = [
        RelationshipType::SLIDE,
        RelationshipType::SLIDE_LAYOUT,
        RelationshipType::SLIDE_MASTER,
    ];
    let kinds = match &*root.name.local {
        "sldMaster" => return Ok(Some(root.clone())),
        "notes" => &above[..],
        "sld" => &above[1..],
        "sldLayout" => &above[2..],
        _ => &[],
    };
    let package = pptx.package();
    let mut own = (!kinds.is_empty()).then(|| part.clone());
    for kind in kinds {
        own = own.and_then(|name| related(package, &name, kind));
    }
    own.or_else(|| {
        related(
            package,
            pptx.presentation_part(),
            &RelationshipType::SLIDE_MASTER,
        )
    })
    .map(|name| Ok(package.tree_at(&name)?.root))
    .transpose()
}

/// The place of a list item at each level, from the `p:bodyStyle` of the slide master `master`.
fn indents(master: Option<&Element>) -> Indents {
    let levels = master
        .and_then(|root| child(root, P, "txStyles"))
        .map_or_default(|styles| levels_of::<SlideMasterBodyTextStyle>(styles, P, "bodyStyle"));
    let mut fallback = TOP_MARGIN;
    levels.levels.map(|level| {
        let margin = fallback;
        fallback += LEVEL_MARGIN;
        level
            .indent
            .and_then(|indent| indent.0.parse().ok())
            .map_or((margin, HANGING_INDENT), |indent| {
                let given = level.mar_l.and_then(|written| written.0.parse().ok());
                (given.unwrap_or(margin), indent)
            })
    })
}

/// Whether `levels` gives a bullet at each level.
fn bulleted(levels: &TextLevels) -> [bool; 9] {
    array::from_fn(|index| {
        matches!(
            levels.levels[index].text_bullet_content.as_deref(),
            Some(
                TextBulletContent::AutoNumberedBullet(_)
                    | TextBulletContent::CharacterBullet(_)
                    | TextBulletContent::PictureBullet(_)
            )
        )
    })
}

/// The level the `a:pPr` `properties` names; `None` when it names none.
fn level_of(properties: &Element) -> Option<usize> {
    let written = properties.attribute(&Namespace::None, "lvl")?;
    Some(written.parse::<usize>().ok()?.min(DEEPEST_LEVEL))
}

/// `written`, the converter's paragraphs, in the formatting of a shape: `paragraph` and `run` are
/// the properties of its first paragraph and first run, `bulleted` whether its list style gives a
/// bullet at each level, `indents` the `marL` and `indent` of each level.
fn formatted(
    written: Vec<Element>,
    paragraph: Option<&Element>,
    run: Option<&Element>,
    bulleted: [bool; 9],
    indents: Indents,
) -> Vec<Element> {
    written
        .into_iter()
        .map(|mut element| {
            let given = take_child(&mut element, "pPr");
            for node in &mut element.children {
                if let Node::Element(piece) = node
                    && (is_named(piece, A, "r") || is_named(piece, A, "br"))
                {
                    format_run(piece, run);
                }
            }
            let properties = paragraph_properties(given, paragraph, bulleted, indents);
            element.children.insert(0, Node::Element(properties));
            element
        })
        .collect()
}

/// The `a:pPr` of a paragraph the converter gave `given`: the shape's own, `paragraph`, with the
/// level, the bullet and the indent of what the paragraph is.
fn paragraph_properties(
    given: Option<Element>,
    paragraph: Option<&Element>,
    bulleted: [bool; 9],
    indents: Indents,
) -> Element {
    let item = given.as_ref().and_then(level_of);
    let level = item.unwrap_or(0);
    let inherits = bulleted[level];
    let (margin, indent) = indents[level];
    let written = given.and_then(|properties| {
        properties.children.into_iter().find_map(|node| {
            if let Node::Element(found) = node
                && is_bullet(&found)
            {
                Some(found)
            } else {
                None
            }
        })
    });
    let none = || Some(Element::new(qname("a", "buNone", A)));
    let (bullet, place) = match (item, written) {
        (None, _) => (none(), inherits.then_some((0_i32, 0_i32))),
        (Some(_), None) => (none(), Some((margin, 0_i32))),
        (Some(_), Some(found)) if inherits && is_named(&found, A, "buChar") => (None, None),
        (Some(_), found) => (found, Some((margin, indent))),
    };
    let mut properties = paragraph
        .cloned()
        .unwrap_or_else(|| Element::new(qname("a", "pPr", A)));
    properties
        .children
        .retain(|node| !matches!(node, Node::Element(found) if is_bullet(found)));
    let replaces_place = item.is_some() || place.is_some();
    properties
        .attributes
        .retain(|attribute| match &*attribute.name.local {
            "indent" | "marL" => !replaces_place,
            local => local != "lvl",
        });
    let own = [
        place.map(|(left, _)| plain_attribute("marL", &left.to_string())),
        item.map(|depth| plain_attribute("lvl", &depth.to_string())),
        place.map(|(_, first)| plain_attribute("indent", &first.to_string())),
    ];
    properties
        .attributes
        .splice(0..0, own.into_iter().flatten());
    if let Some(element) = bullet {
        insert_bullet(&mut properties, element);
    }
    properties
}

/// Give `piece`, an `a:r` or `a:br` of the converter, the properties `run`, with the bold, the
/// italic and the link the converter gave it.
fn format_run(piece: &mut Element, run: Option<&Element>) {
    let given = take_child(piece, "rPr");
    if given.is_none() && run.is_none() {
        return;
    }
    let mut properties = run
        .cloned()
        .unwrap_or_else(|| Element::new(qname("a", "rPr", A)));
    take_child(&mut properties, "hlinkClick");
    if let Some(mut own) = given {
        for local in ["b", "i"] {
            if let Some(value) = own.attribute(&Namespace::None, local) {
                set_attribute(&mut properties, "", "", local, value);
            }
        }
        if let Some(link) = take_child(&mut own, "hlinkClick") {
            insert_before(&mut properties, link, &["hlinkMouseOver", "rtl", "extLst"]);
        }
    }
    piece.children.insert(0, Node::Element(properties));
}

/// Replace the paragraphs of the `p:sp` `shape` names with the ones `text`, markdown, gives.
///
/// # Errors
///
/// [`EditError::NotFound`] for an address nothing has, [`EditError::NotAContainer`] for an element
/// that is no `p:sp`, and the errors of [`write_text`].
pub async fn set_text<M, S>(
    session: &mut Session<Pptx>,
    markdown: &M,
    system: &S,
    shape: &Address,
    text: &str,
) -> Result<(), EditError>
where
    M: PresentationMarkdown,
    S: System + ?Sized,
{
    let document = session.read(&shape.part)?;
    let loc = resolve(document, shape)?;
    if !at(&document.root, &loc).is_some_and(|found| is_named(found, P, "sp")) {
        return Err(EditError::NotAContainer(shape.clone()));
    }
    write_text(session, markdown, system, (&shape.part, &loc), text).await
}

/// Replace the paragraphs of the `p:sp` at `loc` of `part` with the ones `text`, markdown, gives,
/// in the formatting of its first paragraph and first run; one empty paragraph for empty markdown.
///
/// # Errors
///
/// The errors of the converter, and of reading the parts the shape inherits from.
pub async fn write_text<M, S>(
    session: &mut Session<Pptx>,
    markdown: &M,
    system: &S,
    (part, loc): (&PartName, &[usize]),
    text: &str,
) -> Result<(), EditError>
where
    M: PresentationMarkdown,
    S: System + ?Sized,
{
    session.flush()?;
    let written = markdown
        .write(system, session.file_mut(), part, text)
        .await?;
    let pptx = session.file();
    let root = pptx.package().tree_at(part)?.root;
    let above = ancestors(pptx.package(), part, &root)?;
    let master = slide_master(pptx, part, &root)?;
    let paragraphs = at(&root, loc).map_or_default(|shape| {
        let levels = list_style(shape, &root, &above).unwrap_or_default();
        let (paragraph, run) = first_properties(&root, loc);
        formatted(
            written,
            paragraph.as_ref(),
            run.as_ref(),
            bulleted(&levels),
            indents(master.as_ref()),
        )
    });
    replace_paragraphs(session, part, loc, paragraphs)
}

/// The `a:pPr` of the first paragraph and the `a:rPr` of the first run of the shape at `loc` under
/// `root`, each declaring the namespaces its new place may not.
fn first_properties(root: &Element, loc: &[usize]) -> (Option<Element>, Option<Element>) {
    let Some(shape) = at(root, loc) else {
        return (None, None);
    };
    let first = |holder: &str, local: &str| {
        let (place, found) = locations(shape)
            .into_iter()
            .find(|(_, element)| is_named(element, A, holder))?;
        let index = found
            .children
            .iter()
            .position(|node| matches!(node, Node::Element(inner) if is_named(inner, A, local)))?;
        let whole = [loc, &place, &[index]].concat();
        let mut copy = standalone(root, &whole, at(root, &whole)?);
        drop_bound_declarations(root, loc, &mut copy);
        Some(copy)
    };
    (first("p", "pPr"), first("r", "rPr"))
}

/// Make `paragraphs` the paragraphs of the `p:sp` at `loc` of `part`, and mark it.
fn replace_paragraphs(
    session: &mut Session<Pptx>,
    part: &PartName,
    loc: &[usize],
    paragraphs: Vec<Element>,
) -> Result<(), EditError> {
    let class = session.class();
    let root = &mut session.tree(part)?.root;
    let named = |local: &str| {
        let mut element = Element::new(qname("a", local, A));
        element
            .namespace_declarations
            .push(NamespaceDeclaration::new(
                "a".to_owned(),
                uri_of(&Namespace::from_uri(A), class),
            ));
        drop_bound_declarations(root, loc, &mut element);
        element
    };
    let mut content = if paragraphs.is_empty() {
        vec![named("p")]
    } else {
        paragraphs
    };
    let empty = [named("bodyPr"), named("lstStyle")];
    for paragraph in &mut content {
        drop_bound_declarations(root, loc, paragraph);
    }
    let Some(shape) = at_mut(root, loc) else {
        return Err(EditError::Part(part.clone()));
    };
    let is_body =
        |node: &Node| matches!(node, Node::Element(found) if is_named(found, P, "txBody"));
    if !shape.children.iter().any(is_body) {
        let mut body = Element::new(qname(&shape.name.prefix, "txBody", P));
        body.children.extend(empty.map(Node::Element));
        let place = shape
            .children
            .iter()
            .position(|node| matches!(node, Node::Element(found) if is_named(found, P, "extLst")))
            .unwrap_or(shape.children.len());
        shape.children.insert(place, Node::Element(body));
    }
    if let Some(Node::Element(body)) = shape.children.iter_mut().find(|node| is_body(node)) {
        body.children
            .retain(|held| !matches!(held, Node::Element(found) if is_named(found, A, "p")));
        body.children.extend(content.into_iter().map(Node::Element));
    }
    mark(shape);
    Ok(())
}

/// A copy of the shape at `loc` under `root` that stands on its own: it declares its namespaces,
/// and each paragraph that takes a bullet from its placeholder's list style holds it.
pub fn shown(root: &Element, loc: &[usize], above: &[Element]) -> Option<Element> {
    let shape = at(root, loc)?;
    let mut copy = standalone(root, loc, shape);
    let Some(style) = list_style(shape, root, above) else {
        return Some(copy);
    };
    for node in &mut copy.children {
        if let Node::Element(body) = node
            && is_named(body, P, "txBody")
        {
            for held in &mut body.children {
                if let Node::Element(paragraph) = held
                    && is_named(paragraph, A, "p")
                {
                    show_bullet(paragraph, &style);
                }
            }
        }
    }
    Some(copy)
}

/// Write into the `a:p` `paragraph` the bullet `style` gives its level, unless it says its own.
fn show_bullet(paragraph: &mut Element, style: &TextLevels) {
    let prefix = Arc::clone(&paragraph.name.prefix);
    let mut properties =
        take_child(paragraph, "pPr").unwrap_or_else(|| Element::new(qname(&prefix, "pPr", A)));
    if !properties.child_elements().any(is_bullet) {
        let level = level_of(&properties).unwrap_or(0);
        let bullet = match style.levels[level].text_bullet_content.as_deref() {
            Some(TextBulletContent::AutoNumberedBullet(numbered)) => {
                let mut element = Element::new(qname(&prefix, "buAutoNum", A));
                element
                    .attributes
                    .push(plain_attribute("type", "arabicPeriod"));
                if let Some(start) = &numbered.start_at {
                    element
                        .attributes
                        .push(plain_attribute("startAt", &start.0));
                }
                Some(element)
            }
            Some(TextBulletContent::CharacterBullet(_) | TextBulletContent::PictureBullet(_)) => {
                let mut element = Element::new(qname(&prefix, "buChar", A));
                element.attributes.push(plain_attribute("char", "\u{2022}"));
                Some(element)
            }
            _ => None,
        };
        if let Some(element) = bullet {
            insert_bullet(&mut properties, element);
        }
    }
    paragraph.children.insert(0, Node::Element(properties));
}
