//! Legacy comments: the `p:cm` of a slide's comments part, by the authors of
//! `/ppt/commentAuthors.xml`, who number their own comments.

use std::time::SystemTime;

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;

use super::{
    Authors, Found, NewComment, SlideAnchor, SlideComment, append, author_name, commented, element,
    initials, list_root, plain,
};
use crate::edit::EditError;
use crate::edit::presentation::SlideCommentKind;
use crate::edit::presentation::slides::{child, related};
use crate::edit::session::Session;
use crate::edit::stamp::instant;
use crate::edit::text::child_text;
use crate::edit::tree::{P, at_mut, declare, is_named, mark, set_attribute};
use crate::parts::{comment_authors, presentation_comments};
use crate::pptx::Pptx;

/// What the name of a legacy comment starts with.
const NAME: &str = "legacy";

/// Add `comment` at `point` of the slide part `slide`.
pub fn add(
    session: &mut Session<Pptx>,
    now: SystemTime,
    slide: &PartName,
    comment: &NewComment<'_>,
    (x, y): (i64, i64),
) -> Result<(), EditError> {
    let class = session.class();
    let existing = related(
        session.file().package(),
        slide,
        &presentation_comments::RELATIONSHIP_TYPE,
    );
    let part = match existing {
        Some(part) => part,
        None => {
            session
                .add_numbered_part(
                    slide,
                    &presentation_comments::RELATIONSHIP_TYPE,
                    presentation_comments::CONTENT_TYPE,
                    "/ppt/comments/comment{}.xml",
                    list_root(("p", P, "cmLst"), class),
                )?
                .0
        }
    };
    let (author, index) = next_index(session, comment.author)?;
    let point = element(
        ("p", P, "pos"),
        &[("x", &x.to_string()), ("y", &y.to_string())],
        Vec::new(),
    );
    let mut text = element(("p", P, "text"), &[], Vec::new());
    text.children.push(Node::Text(comment.text.to_owned()));
    let mut written = element(
        ("p", P, "cm"),
        &[
            ("authorId", &author.to_string()),
            ("dt", &instant(now)),
            ("idx", &index.to_string()),
        ],
        vec![point, text],
    );
    declare(&mut written, "p", P, class);
    mark(&mut written);
    append(session, &part, &[], written)
}

/// The authors of the legacy comments of `pptx`.
pub fn authors(pptx: &Pptx) -> Result<Authors, EditError> {
    super::authors(pptx, &comment_authors::RELATIONSHIP_TYPE, (P, "cmAuthor"))
}

/// The comment that is the author's `key.1`th, `key.0` being the author's id.
pub fn find(session: &mut Session<Pptx>, key: (u32, u32)) -> Result<Option<Found>, EditError> {
    for (slide, part) in commented(session.file(), &presentation_comments::RELATIONSHIP_TYPE)? {
        let place = session.read(&part)?.root.children.iter().position(|node| {
            matches!(node, Node::Element(held)
                if is_named(held, P, "cm")
                    && number(held, "authorId").zip(number(held, "idx")) == Some(key))
        });
        if let Some(index) = place {
            return Ok(Some(Found {
                is_reply: false,
                kind: SlideCommentKind::Legacy,
                loc: vec![index],
                part,
                slide,
            }));
        }
    }
    Ok(None)
}

/// The legacy comments of the slide `number`, whose part is `slide`.
pub fn list(
    pptx: &Pptx,
    slide: &PartName,
    number: u32,
    known: &Authors,
) -> Result<Vec<SlideComment>, EditError> {
    let package = pptx.package();
    let Some(part) = related(package, slide, &presentation_comments::RELATIONSHIP_TYPE) else {
        return Ok(Vec::new());
    };
    Ok(package
        .tree_at(&part)?
        .root
        .child_elements()
        .filter(|held| is_named(held, P, "cm"))
        .map(|held| {
            let author = plain(held, "authorId").unwrap_or_default();
            let index = plain(held, "idx").unwrap_or_default();
            let coordinate = |local: &str| {
                child(held, P, "pos")
                    .and_then(|point| plain(point, local)?.parse().ok())
                    .unwrap_or_default()
            };
            SlideComment {
                anchor: SlideAnchor::Point(coordinate("x"), coordinate("y")),
                author: author_name(known, Some(author)),
                date: plain(held, "dt").map(str::to_owned),
                id: format!("{NAME}:{author}:{index}"),
                kind: SlideCommentKind::Legacy,
                replies: Vec::new(),
                resolved: false,
                slide: number,
                text: child(held, P, "text").map_or_default(child_text),
            }
        })
        .collect())
}

/// The id of the author named `name`, given an entry when none has it, and the index of their next
/// comment, which becomes their `lastIdx`.
fn next_index(session: &mut Session<Pptx>, name: &str) -> Result<(u32, u32), EditError> {
    let class = session.class();
    let main = session.file().presentation_part().clone();
    let existing = related(
        session.file().package(),
        &main,
        &comment_authors::RELATIONSHIP_TYPE,
    );
    let part = match existing {
        Some(part) => part,
        None => session.add_part(
            &comment_authors::RELATIONSHIP_TYPE,
            comment_authors::CONTENT_TYPE,
            "/ppt/commentAuthors{}.xml",
            list_root(("p", P, "cmAuthorLst"), class),
        )?,
    };
    let held = session
        .read(&part)?
        .root
        .children
        .iter()
        .enumerate()
        .find_map(|(place, node)| {
            if let Node::Element(author) = node
                && is_named(author, P, "cmAuthor")
                && plain(author, "name") == Some(name)
            {
                let last = number(author, "lastIdx").unwrap_or_default();
                Some((place, number(author, "id")?, last))
            } else {
                None
            }
        });
    let Some((place, id, last)) = held else {
        let root = &session.read(&part)?.root;
        let [id, color] = ["id", "clrIdx"].map(|local| {
            root.child_elements()
                .filter(|author| is_named(author, P, "cmAuthor"))
                .filter_map(|author| number(author, local))
                .max()
                .map_or(0, |highest| highest.saturating_add(1))
        });
        let mut author = element(
            ("p", P, "cmAuthor"),
            &[
                ("id", &id.to_string()),
                ("name", name),
                ("initials", &initials(name)),
                ("lastIdx", "1"),
                ("clrIdx", &color.to_string()),
            ],
            Vec::new(),
        );
        declare(&mut author, "p", P, class);
        append(session, &part, &[], author)?;
        return Ok((id, 1));
    };
    let index = last.saturating_add(1);
    if let Some(author) = at_mut(&mut session.tree(&part)?.root, &[place]) {
        set_attribute(author, "", "", "lastIdx", &index.to_string());
    }
    Ok((id, index))
}

/// The whole number the attribute `local` of `held` gives.
fn number(held: &Element, local: &str) -> Option<u32> {
    plain(held, local)?.parse().ok()
}

/// The author's id and the index `name` gives, for a name in the form `legacy:0:3`.
pub fn parse_name(name: &str) -> Option<(u32, u32)> {
    let (author, index) = name
        .strip_prefix(NAME)?
        .strip_prefix(':')?
        .split_once(':')?;
    author.parse().ok().zip(index.parse().ok())
}
