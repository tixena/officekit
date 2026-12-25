//! Modern comments: the `p188:cm` of a slide's comments part, which the slide names in an
//! extension, by the authors of `/ppt/authors.xml`, with their replies and their resolved state.

use std::time::SystemTime;

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Attribute, Document, Element, Node};
use officekit_xml::packaging::package::{DECLARATION, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::Target;

use super::{
    Authors, Found, NewComment, SlideAnchor, SlideComment, append, author_name, commented, element,
    initials, list_root, plain,
};
use crate::edit::EditError;
use crate::edit::address::Address;
use crate::edit::presentation::SlideCommentKind;
use crate::edit::presentation::slides::{
    COMMENTS_EXTENSION, Listed, child, drop_comments_extension, related,
};
use crate::edit::session::{
    Session, drop_bound_declarations, is_type, resolve as locate, write_options,
};
use crate::edit::stamp::instant;
use crate::edit::text::{TextMarkup, paragraph_text, paragraphs};
use crate::edit::tree::{
    A, P, R, at, at_mut, attribute, declare, is_named, locations, mark, path_of, qname,
    set_attribute,
};
use crate::parts::{power_point_authors, power_point_comment};
use crate::pptx::Pptx;

const A16: &str = "http://schemas.microsoft.com/office/drawing/2014/main";
const AC: &str = "http://schemas.microsoft.com/office/drawing/2013/main/command";

/// The `uri` of the `p:ext` that holds a slide's `p14:creationId`.
const CREATION_EXTENSION: &str = "{BB962C8B-B14F-4D97-AF65-F5344CB8AC3E}";

/// Each kind of shape and the element of a comment's anchor that names one.
const MARKS: [(&str, &str); 5] = [
    ("cxnSp", "cxnSpMk"),
    ("graphicFrame", "graphicFrameMk"),
    ("grpSp", "grpSpMk"),
    ("pic", "picMk"),
    ("sp", "spMk"),
];

/// The creation id of a shape that has none.
const NO_CREATION: &str = "{00000000-0000-0000-0000-000000000000}";

/// The `providerId` of an author who is not signed in.
const NO_PROVIDER: &str = "None";

const P14: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
const P188: &str = "http://schemas.microsoft.com/office/powerpoint/2018/8/main";
const PC: &str = "http://schemas.microsoft.com/office/powerpoint/2013/main/command";

/// The `status` of a resolved comment.
const RESOLVED: &str = "resolved";

/// Add `comment` to `slide`, whose part is `source`, on `shape` when one is given.
pub fn add(
    session: &mut Session<Pptx>,
    now: SystemTime,
    (slide, source): (&Listed, &PartName),
    comment: &NewComment<'_>,
    shape: Option<&Address>,
) -> Result<(), EditError> {
    let anchor = anchor(session, (slide, source), shape)?;
    let part = part(session, slide)?;
    let author = author(session, now, comment.author)?;
    let purpose = format!("{source}\n{}\n{}", comment.author, comment.text);
    let id = session.new_guid(now, &purpose)?;
    let mut written = element(
        ("p188", P188, "cm"),
        &[
            ("id", &id),
            ("authorId", &author),
            ("created", &instant(now)),
        ],
        vec![anchor, text_body(comment.text)],
    );
    bind(&mut written, session.class());
    mark(&mut written);
    append(session, &part, &[], written)
}

/// The anchor of a comment on `slide`, whose part is `source`: a `pc:sldMkLst`, or an
/// `ac:deMkLst` that ends with the mark of `shape`.
fn anchor(
    session: &mut Session<Pptx>,
    (slide, source): (&Listed, &PartName),
    shape: Option<&Address>,
) -> Result<Element, EditError> {
    let class = session.class();
    let (id, creation) = slide_ids(session, slide)?;
    let marks = vec![
        element(("pc", PC, "docMk"), &[], Vec::new()),
        element(
            ("pc", PC, "sldMk"),
            &[("cId", &creation.to_string()), ("sldId", &id.to_string())],
            Vec::new(),
        ),
    ];
    let Some(address) = shape else {
        let mut list = element(("pc", PC, "sldMkLst"), &[], marks);
        declare(&mut list, "pc", PC, class);
        return Ok(list);
    };
    let mut list = element(("ac", AC, "deMkLst"), &[], marks);
    declare(&mut list, "ac", AC, class);
    declare(&mut list, "pc", PC, class);
    list.children
        .push(Node::Element(shape_mark(session, slide, source, address)?));
    Ok(list)
}

/// The id of the author named `name` who is not signed in, given an entry when none has it.
fn author(session: &mut Session<Pptx>, now: SystemTime, name: &str) -> Result<String, EditError> {
    let class = session.class();
    let main = session.file().presentation_part().clone();
    let existing = related(
        session.file().package(),
        &main,
        &power_point_authors::RELATIONSHIP_TYPE,
    );
    let list = match existing {
        Some(list) => list,
        None => session.add_part(
            &power_point_authors::RELATIONSHIP_TYPE,
            power_point_authors::CONTENT_TYPE,
            "/ppt/authors{}.xml",
            list_root(("p188", P188, "authorLst"), class),
        )?,
    };
    let known = session
        .read(&list)?
        .root
        .child_elements()
        .filter(|held| is_named(held, P188, "author"))
        .filter(|held| {
            plain(held, "name") == Some(name) && plain(held, "providerId") == Some(NO_PROVIDER)
        })
        .find_map(|held| plain(held, "id"))
        .map(str::to_owned);
    if let Some(id) = known {
        return Ok(id);
    }
    let id = session.new_guid(now, name)?;
    let mut written = element(
        ("p188", P188, "author"),
        &[
            ("id", &id),
            ("name", name),
            ("initials", &initials(name)),
            ("userId", name),
            ("providerId", NO_PROVIDER),
        ],
        Vec::new(),
    );
    declare(&mut written, "p188", P188, class);
    append(session, &list, &[], written)?;
    Ok(id)
}

/// The authors of the modern comments of `pptx`.
pub fn authors(pptx: &Pptx) -> Result<Authors, EditError> {
    super::authors(
        pptx,
        &power_point_authors::RELATIONSHIP_TYPE,
        (P188, "author"),
    )
}

/// Declare on `written` the namespaces a comment and its text use.
fn bind(written: &mut Element, class: ConformanceClass) {
    declare(written, "p188", P188, class);
    declare(written, "a", A, class);
}

/// The comment or reply whose GUID is `id`, whatever its case.
pub fn find(session: &mut Session<Pptx>, id: &str) -> Result<Option<Found>, EditError> {
    for (slide, part) in commented(session.file(), &power_point_comment::RELATIONSHIP_TYPE)? {
        let place = locations(&session.read(&part)?.root)
            .into_iter()
            .filter(|(_, held)| plain(held, "id").is_some_and(|own| own.eq_ignore_ascii_case(id)))
            .find_map(|(loc, held)| {
                let is_reply = is_named(held, P188, "reply");
                (is_reply || is_named(held, P188, "cm")).then_some((loc, is_reply))
            });
        if let Some((loc, is_reply)) = place {
            return Ok(Some(Found {
                is_reply,
                kind: SlideCommentKind::Modern,
                loc,
                part,
                slide,
            }));
        }
    }
    Ok(None)
}

/// The modern comments of the slide `number`, whose part is `slide`.
pub fn list(
    pptx: &Pptx,
    slide: &PartName,
    number: u32,
    known: &Authors,
) -> Result<Vec<SlideComment>, EditError> {
    let package = pptx.package();
    let Some(part) = related(package, slide, &power_point_comment::RELATIONSHIP_TYPE) else {
        return Ok(Vec::new());
    };
    let shapes = package.tree_at(slide)?.root;
    let class = pptx.conformance_class();
    Ok(package
        .tree_at(&part)?
        .root
        .child_elements()
        .filter(|held| is_named(held, P188, "cm"))
        .map(|held| {
            let anchor = marked_shape(&shapes, held).map_or(SlideAnchor::Slide, |loc| {
                SlideAnchor::Shape(Address::new(slide.clone(), path_of(&shapes, &loc, class)))
            });
            listed(held, number, &anchor, known)
        })
        .collect())
}

/// The entry of the comment or reply `held`.
fn listed(held: &Element, slide: u32, anchor: &SlideAnchor, known: &Authors) -> SlideComment {
    let text: Vec<String> = child(held, P188, "txBody").map_or_default(|body| {
        paragraphs(TextMarkup::Drawing, body)
            .iter()
            .map(|loc| paragraph_text(TextMarkup::Drawing, body, loc).text)
            .collect()
    });
    SlideComment {
        anchor: anchor.clone(),
        author: author_name(known, plain(held, "authorId")),
        date: plain(held, "created").map(str::to_owned),
        id: plain(held, "id").unwrap_or_default().to_owned(),
        kind: SlideCommentKind::Modern,
        replies: child(held, P188, "replyLst")
            .into_iter()
            .flat_map(Element::child_elements)
            .filter(|reply| is_named(reply, P188, "reply"))
            .map(|reply| listed(reply, slide, anchor, known))
            .collect(),
        resolved: plain(held, "status") == Some(RESOLVED),
        slide,
        text: text.join("\n"),
    }
}

/// The place under the slide `root` of the shape the anchor of `comment` names: the innermost, for
/// an anchor on text or on a table's cells.
fn marked_shape(root: &Element, comment: &Element) -> Option<Vec<usize>> {
    let (kind, id) = comment
        .child_elements()
        .filter(|list| is_named(list, AC, &list.name.local))
        .flat_map(Element::child_elements)
        .filter_map(|held| {
            let (kind, _) = MARKS.iter().find(|(_, mark)| is_named(held, AC, mark))?;
            Some((*kind, plain(held, "id")?))
        })
        .last()?;
    locations(root)
        .into_iter()
        .find(|(_, shape)| {
            is_named(shape, P, kind)
                && properties(shape).and_then(|held| plain(held, "id")) == Some(id)
        })
        .map(|(loc, _)| loc)
}

/// The slide's modern comments part, made with its relationship when the slide has none, and named
/// in the slide's `p188:commentRel`.
fn part(session: &mut Session<Pptx>, slide: &Listed) -> Result<PartName, EditError> {
    let source = slide.held()?;
    if let Some((relationship, part)) = related_comments(session.file().package(), source) {
        refer(session, source, relationship)?;
        return Ok(part);
    }
    let class = session.class();
    let (id, creation) = slide_ids(session, slide)?;
    let stem = format!("/ppt/comments/modernComment_{id:X}_{creation:X}");
    let own = PartName::new(&format!("{stem}.xml"))?;
    let root = list_root(("p188", P188, "cmLst"), class);
    let bytes = Document::new(DECLARATION, root).to_xml(write_options());
    let package = session.file_mut().package_mut();
    let part = if package.contains(&own) {
        package.free_part_name(&format!("{stem}{{}}.xml"))?
    } else {
        own
    };
    package.set_part_bytes(&part, power_point_comment::CONTENT_TYPE, &bytes)?;
    let relationship = package.relate(
        Some(source),
        &part,
        power_point_comment::RELATIONSHIP_TYPE.in_class(class),
    )?;
    refer(session, source, relationship)?;
    Ok(part)
}

/// The `p:cNvPr` of `shape`.
fn properties(shape: &Element) -> Option<&Element> {
    shape
        .child_elements()
        .find_map(|held| child(held, P, "cNvPr"))
}

/// Name `relationship` in the one `p188:commentRel` of the slide part `slide`, under the
/// `p:extLst` that ends the slide.
fn refer(
    session: &mut Session<Pptx>,
    slide: &PartName,
    relationship: String,
) -> Result<(), EditError> {
    let is_named_already = locations(&session.read(slide)?.root)
        .iter()
        .any(|(_, held)| {
            is_named(held, P188, "commentRel")
                && attribute(held, R, "id") == Some(relationship.as_str())
        });
    if is_named_already {
        return Ok(());
    }
    let class = session.class();
    let root = &mut session.tree(slide)?.root;
    drop_comments_extension(root);
    let relationships = declare(root, "r", R, class);
    let prefix = root.name.prefix.to_string();
    let mut named = element(("p188", P188, "commentRel"), &[], Vec::new());
    declare(&mut named, "p188", P188, class);
    named
        .attributes
        .push(Attribute::new(qname(&relationships, "id", R), relationship));
    let extension = element(
        (&prefix, P, "ext"),
        &[("uri", COMMENTS_EXTENSION)],
        vec![named],
    );
    let held = root.children.iter_mut().find_map(|node| {
        if let Node::Element(list) = node
            && is_named(list, P, "extLst")
        {
            Some(list)
        } else {
            None
        }
    });
    if let Some(list) = held {
        list.children.push(Node::Element(extension));
    } else {
        let list = element((&prefix, P, "extLst"), &[], vec![extension]);
        root.children.push(Node::Element(list));
    }
    Ok(())
}

/// The modern comments part the slide part `slide` relates, with the relationship's id.
fn related_comments(package: &Package, slide: &PartName) -> Option<(String, PartName)> {
    package
        .relationships_of(Some(slide))
        .into_iter()
        .flatten()
        .filter(|held| is_type(&held.type_uri, &power_point_comment::RELATIONSHIP_TYPE))
        .find_map(|held| match held.target {
            Target::Part(name) if package.contains(&name) => Some((held.id, name)),
            Target::Part(_) | Target::External(_) | _ => None,
        })
}

/// Answer the comment `found`, called `name`, with `text` by `writer`.
pub fn reply(
    session: &mut Session<Pptx>,
    now: SystemTime,
    found: &Found,
    (name, writer, text): (&str, &str, &str),
) -> Result<(), EditError> {
    let class = session.class();
    let author = author(session, now, writer)?;
    let id = session.new_guid(now, &format!("{name}\n{writer}\n{text}"))?;
    let mut written = element(
        ("p188", P188, "reply"),
        &[
            ("id", &id),
            ("authorId", &author),
            ("created", &instant(now)),
        ],
        vec![text_body(text)],
    );
    bind(&mut written, class);
    mark(&mut written);
    let mut list = element(("p188", P188, "replyLst"), &[], Vec::new());
    declare(&mut list, "p188", P188, class);
    let root = &mut session.tree(&found.part)?.root;
    drop_bound_declarations(root, &found.loc, &mut list);
    let comment = at_mut(root, &found.loc).ok_or_else(|| EditError::Part(found.part.clone()))?;
    let place = |wanted: &[&str]| {
        comment.children.iter().position(|node| {
            matches!(node, Node::Element(held)
                if wanted.iter().any(|local| is_named(held, P188, local)))
        })
    };
    let index = if let Some(index) = place(&["replyLst"]) {
        index
    } else {
        let index = place(&["txBody", "extLst"]).unwrap_or(comment.children.len());
        comment.children.insert(index, Node::Element(list));
        index
    };
    append(
        session,
        &found.part,
        &[&*found.loc, &[index]].concat(),
        written,
    )
}

/// Mark the comment `found` resolved, or open again.
pub fn resolve(
    session: &mut Session<Pptx>,
    found: &Found,
    resolved: bool,
) -> Result<(), EditError> {
    let comment = at_mut(&mut session.tree(&found.part)?.root, &found.loc)
        .ok_or_else(|| EditError::Part(found.part.clone()))?;
    if resolved {
        set_attribute(comment, "", "", "status", RESOLVED);
        set_attribute(comment, "", "", "complete", "100000");
    } else {
        comment
            .attributes
            .retain(|held| !matches!(&*held.name.local, "status" | "complete"));
    }
    mark(comment);
    Ok(())
}

/// The mark that names the shape at `address`, which is on `slide`, whose part is `source`.
fn shape_mark(
    session: &mut Session<Pptx>,
    slide: &Listed,
    source: &PartName,
    address: &Address,
) -> Result<Element, EditError> {
    let refused = || EditError::Batch(format!("{address} is no shape of slide {}", slide.number));
    if address.part.folded() != source.folded() {
        return Err(refused());
    }
    let document = session.read(source)?;
    let loc = locate(document, address)?;
    let shape = at(&document.root, &loc).ok_or_else(refused)?;
    let (_, mark) = MARKS
        .iter()
        .find(|(kind, _)| is_named(shape, P, kind))
        .ok_or_else(refused)?;
    let held = properties(shape).ok_or_else(refused)?;
    let id = plain(held, "id").ok_or_else(refused)?;
    let creation = locations(held)
        .into_iter()
        .filter(|(_, inner)| is_named(inner, A16, "creationId"))
        .find_map(|(_, inner)| plain(inner, "id"))
        .unwrap_or(NO_CREATION);
    Ok(element(
        ("ac", AC, mark),
        &[("id", id), ("creationId", creation)],
        Vec::new(),
    ))
}

/// The id of `slide` in `p:sldIdLst`, and its `p14:creationId`, 0 when it has none.
fn slide_ids(session: &mut Session<Pptx>, slide: &Listed) -> Result<(u32, u32), EditError> {
    let main = session.file().presentation_part().clone();
    let id = child(&session.read(&main)?.root, P, "sldIdLst")
        .into_iter()
        .flat_map(Element::child_elements)
        .filter(|held| is_named(held, P, "sldId"))
        .zip(1_u32..)
        .find(|(_, number)| *number == slide.number)
        .and_then(|(held, _)| plain(held, "id")?.parse().ok())
        .unwrap_or_default();
    let root = &session.read(slide.held()?)?.root;
    let creation = child(root, P, "cSld")
        .and_then(|held| child(held, P, "extLst"))
        .into_iter()
        .flat_map(Element::child_elements)
        .filter(|held| {
            plain(held, "uri").is_some_and(|uri| uri.eq_ignore_ascii_case(CREATION_EXTENSION))
        })
        .find_map(|held| plain(child(held, P14, "creationId")?, "val")?.parse().ok())
        .unwrap_or_default();
    Ok((id, creation))
}

/// A `p188:txBody` of `text`, a paragraph per line.
fn text_body(text: &str) -> Element {
    let mut children = vec![
        element(("a", A, "bodyPr"), &[], Vec::new()),
        element(("a", A, "lstStyle"), &[], Vec::new()),
    ];
    children.extend(text.replace('\r', "").split('\n').map(|line| {
        let mut runs = Vec::new();
        if !line.is_empty() {
            let mut content = element(("a", A, "t"), &[], Vec::new());
            content.children.push(Node::Text(line.to_owned()));
            let format = element(("a", A, "rPr"), &[("lang", "en-US")], Vec::new());
            runs.push(element(("a", A, "r"), &[], vec![format, content]));
        }
        element(("a", A, "p"), &[], runs)
    }));
    element(("p188", P188, "txBody"), &[], children)
}
