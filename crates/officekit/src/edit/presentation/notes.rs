//! Speaker notes written: a slide's notes slide, and the notes master with its theme, added where
//! the presentation has none.

use alloc::sync::Arc;

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Attribute, Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use officekit_xml::parse::parse;
use os_shim::System;

use super::PresentationMarkdown;
use super::markdown::write_text;
use super::slides::{all, body_of_notes, child, entry, related, shape_tree};
use crate::edit::EditError;
use crate::edit::session::{Session, drop_bound_declarations};
use crate::edit::tree::{A, Loc, P, R, at_mut, declare, is_named, locations, qname, uri_of};
use crate::parts::{notes_master, notes_slide, theme};
use crate::pptx::Pptx;

/// The body placeholder of a notes slide or master, by its place on the page.
const BODY: Placeholder = Placeholder {
    content: "<a:p/>",
    kind: r#"type="body" idx="1""#,
    locks: r#"noGrp="1""#,
    name: "Notes Placeholder",
    offset: (685_800, 4_400_550),
    size: (5_486_400, 3_600_450),
};

/// The map of the theme's colors a new notes master gives.
const COLOR_MAP: &str = r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>"#;

/// The slide number placeholder, showing [`SHOWN_NUMBER`].
const NUMBER: Placeholder = Placeholder {
    content: r#"<a:p><a:fld id="{F7021451-1387-4CA6-816F-3879F97B5CBC}" type="slidenum"><a:rPr lang="en-US"/><a:t>&#8249;#&#8250;</a:t></a:fld></a:p>"#,
    kind: r#"type="sldNum" sz="quarter" idx="10""#,
    locks: r#"noGrp="1""#,
    name: "Slide Number Placeholder",
    offset: (3_884_613, 8_685_213),
    size: (2_971_800, 458_787),
};

/// The width and height of the notes page the placeholders' places are given for.
const PAGE: (i64, i64) = (6_858_000, 9_144_000);

/// What a notes master shows for the slide's number, a `#` between angle quotes.
const SHOWN_NUMBER: &str = "&#8249;#&#8250;";

/// The placeholder that shows the slide.
const SLIDE_IMAGE: Placeholder = Placeholder {
    content: "",
    kind: r#"type="sldImg""#,
    locks: r#"noGrp="1" noRot="1" noChangeAspect="1""#,
    name: "Slide Image Placeholder",
    offset: (685_800, 1_143_000),
    size: (5_486_400, 3_086_100),
};

const TREE_PROPERTIES: &str =
    r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;

/// One placeholder of a new notes slide or master.
struct Placeholder {
    /// Its paragraphs, empty for a shape that holds no text.
    content: &'static str,
    /// The attributes of its `p:ph`.
    kind: &'static str,
    /// The attributes of its `a:spLocks`.
    locks: &'static str,
    name: &'static str,
    /// Its `x` and `y` on a page of [`PAGE`].
    offset: (i64, i64),
    /// Its width and height on a page of [`PAGE`].
    size: (i64, i64),
}

impl Placeholder {
    /// The `p:sp` with the id `id`, placed for a notes page of the size `page`; with no place of
    /// its own when `page` is `None`.
    fn shape(&self, id: usize, page: Option<(i64, i64)>) -> String {
        let Self {
            content,
            kind,
            locks,
            name,
            offset,
            size,
        } = self;
        let place = page.map_or_default(|(width, height)| {
            let across = |value: i64| value * width / PAGE.0;
            let down = |value: i64| value * height / PAGE.1;
            format!(
                r#"<a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#,
                across(offset.0),
                down(offset.1),
                across(size.0),
                down(size.1),
            )
        });
        let text = if content.is_empty() {
            String::new()
        } else {
            format!("<p:txBody><a:bodyPr/><a:lstStyle/>{content}</p:txBody>")
        };
        let label = id - 1;
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name} {label}"/><p:cNvSpPr><a:spLocks {locks}/></p:cNvSpPr><p:nvPr><p:ph {kind}/></p:nvPr></p:nvSpPr><p:spPr>{place}</p:spPr>{text}</p:sp>"#
        )
    }
}

/// The root `p:{local}` of a part of `class`, holding `content`.
fn sheet(local: &str, class: ConformanceClass, content: &str) -> Result<Element, EditError> {
    let [drawing, presentation, relationships] =
        [A, P, R].map(|uri| uri_of(&Namespace::from_uri(uri), class));
    let xml = format!(
        r#"<p:{local} xmlns:a="{drawing}" xmlns:r="{relationships}" xmlns:p="{presentation}">{content}</p:{local}>"#
    );
    parse(xml.as_bytes())
        .map(|document| document.root)
        .map_err(|error| EditError::Markdown(error.to_string()))
}

/// The shape tree of a new notes slide or master.
fn common_slide(page: Option<(i64, i64)>) -> String {
    let shapes: String = [SLIDE_IMAGE, BODY, NUMBER]
        .iter()
        .zip(2..)
        .map(|(placeholder, id)| placeholder.shape(id, page))
        .collect();
    format!("<p:cSld><p:spTree>{TREE_PROPERTIES}{shapes}</p:spTree></p:cSld>")
}

/// Replace the speaker notes of slide `number` with the paragraphs `text`, markdown, gives.
///
/// # Errors
///
/// [`EditError::Slide`] for a number no slide has, [`EditError::SlidePart`] for a slide that has no
/// part, and the errors of [`write_text`] and of adding the parts.
pub async fn set_notes<M, S>(
    session: &mut Session<Pptx>,
    markdown: &M,
    system: &S,
    number: u32,
    text: &str,
) -> Result<(), EditError>
where
    M: PresentationMarkdown,
    S: System + ?Sized,
{
    session.flush()?;
    let listed = all(session.file())?;
    let slide = entry(&listed, number)?.held()?;
    let existing = related(
        session.file().package(),
        slide,
        &RelationshipType::NOTES_SLIDE,
    );
    let part = match existing {
        Some(part) => part,
        None => add_notes_slide(session, slide, number)?,
    };
    let loc = notes_body(session, &part)?;
    write_text(session, markdown, system, (&part, &loc), text).await
}

/// Add the notes slide of `slide`, the slide `number`, related both ways and to the notes master.
fn add_notes_slide(
    session: &mut Session<Pptx>,
    slide: &PartName,
    number: u32,
) -> Result<PartName, EditError> {
    let main = session.file().presentation_part().clone();
    let master = match related(
        session.file().package(),
        &main,
        &RelationshipType::NOTES_MASTER,
    ) {
        Some(master) => master,
        None => add_notes_master(session, &main)?,
    };
    let class = session.class();
    let content = format!(
        "{}<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>",
        common_slide(None).replace(SHOWN_NUMBER, &number.to_string())
    );
    let (part, _) = session.add_numbered_part(
        slide,
        &notes_slide::RELATIONSHIP_TYPE,
        notes_slide::CONTENT_TYPE,
        "/ppt/notesSlides/notesSlide{}.xml",
        sheet("notes", class, &content)?,
    )?;
    let package = session.file_mut().package_mut();
    for (target, kind) in [
        (&master, RelationshipType::NOTES_MASTER),
        (slide, RelationshipType::SLIDE),
    ] {
        package.relate(Some(&part), target, kind.in_class(class))?;
    }
    Ok(part)
}

/// Add a notes master sized for the presentation's notes page, with its own copy of the
/// presentation's theme, and list it in the presentation part `main`.
fn add_notes_master(session: &mut Session<Pptx>, main: &PartName) -> Result<PartName, EditError> {
    let class = session.class();
    let page = notes_page(&session.read(main)?.root);
    let content = format!("{}{COLOR_MAP}", common_slide(Some(page)));
    let (part, id) = session.add_numbered_part(
        main,
        &notes_master::RELATIONSHIP_TYPE,
        notes_master::CONTENT_TYPE,
        "/ppt/notesMasters/notesMaster{}.xml",
        sheet("notesMaster", class, &content)?,
    )?;
    copy_theme(session, main, &part)?;
    list_notes_master(&mut session.tree(main)?.root, class, id);
    Ok(part)
}

/// Relate `master` to a copy of the theme `main` relates, else of its first slide master's, the
/// copy's relationships under the ids of the original's.
fn copy_theme(
    session: &mut Session<Pptx>,
    main: &PartName,
    master: &PartName,
) -> Result<(), EditError> {
    let package = session.file().package();
    let source = related(package, main, &RelationshipType::THEME).or_else(|| {
        let slides = related(package, main, &RelationshipType::SLIDE_MASTER)?;
        related(package, &slides, &RelationshipType::THEME)
    });
    let Some(original) = source else {
        return Ok(());
    };
    let relationships = package.related(Some(&original))?;
    let root = package.tree_at(&original)?.root;
    let (copy, _) = session.add_numbered_part(
        master,
        &theme::RELATIONSHIP_TYPE,
        theme::CONTENT_TYPE,
        "/ppt/theme/theme{}.xml",
        root,
    )?;
    relationships
        .iter()
        .try_for_each(|held| {
            session.file_mut().package_mut().add_relationship(
                Some(&copy),
                &held.id,
                &held.target,
                &held.type_uri,
            )
        })
        .map_err(PackageError::into)
}

/// Make the relationship `id` the one entry of the `p:notesMasterIdLst` of `presentation`, right
/// after its `p:sldMasterIdLst`.
fn list_notes_master(presentation: &mut Element, class: ConformanceClass, id: String) {
    let relationships = declare(presentation, "r", R, class);
    let prefix = Arc::clone(&presentation.name.prefix);
    let mut held = Element::new(qname(&prefix, "notesMasterId", P));
    held.attributes
        .push(Attribute::new(qname(&relationships, "id", R), id));
    let mut list = Element::new(qname(&prefix, "notesMasterIdLst", P));
    list.children.push(Node::Element(held));
    let is = |node: &Node, local: &str| matches!(node, Node::Element(found) if is_named(found, P, local));
    presentation
        .children
        .retain(|node| !is(node, "notesMasterIdLst"));
    let place = presentation
        .children
        .iter()
        .position(|node| is(node, "sldMasterIdLst"))
        .map_or(0, |index| index + 1);
    presentation.children.insert(place, Node::Element(list));
}

/// The place of the body placeholder of the notes slide `part`, added when it has none.
fn notes_body(session: &mut Session<Pptx>, part: &PartName) -> Result<Loc, EditError> {
    let class = session.class();
    let root = &session.read(part)?.root;
    if let Some(loc) = body_of_notes(root) {
        return Ok(loc);
    }
    let missing = || EditError::Part(part.clone());
    let mut loc = shape_tree(root).ok_or_else(missing)?;
    let id = locations(root)
        .iter()
        .filter(|(_, element)| is_named(element, P, "cNvPr"))
        .filter_map(|(_, element)| element.attribute(&Namespace::None, "id")?.parse().ok())
        .fold(1_usize, usize::max)
        + 1;
    let holder = sheet("notes", class, &BODY.shape(id, None))?;
    let target = &mut session.tree(part)?.root;
    let mut added = Vec::new();
    for node in holder.children {
        if let Node::Element(mut shape) = node {
            shape
                .namespace_declarations
                .clone_from(&holder.namespace_declarations);
            drop_bound_declarations(target, &loc, &mut shape);
            added.push(Node::Element(shape));
        }
    }
    let tree = at_mut(target, &loc).ok_or_else(missing)?;
    let place = tree
        .children
        .iter()
        .position(|node| matches!(node, Node::Element(found) if is_named(found, P, "extLst")))
        .unwrap_or(tree.children.len());
    tree.children.splice(place..place, added);
    loc.push(place);
    Ok(loc)
}

/// The size `p:notesSz` gives the notes page of `presentation`, [`PAGE`] when it gives none.
fn notes_page(presentation: &Element) -> (i64, i64) {
    let side = |local: &str| -> Option<i64> {
        child(presentation, P, "notesSz")?
            .attribute(&Namespace::None, local)?
            .parse()
            .ok()
    };
    side("cx").zip(side("cy")).unwrap_or(PAGE)
}
