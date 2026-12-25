//! The hidden copy of a note's box, which Excel needs in a Strict workbook to show the note: a
//! shape in the sheet's drawing, in the fallback of an `mc:AlternateContent`.

use alloc::collections::BTreeSet;
use core::iter;
use std::time::SystemTime;

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;

use super::vml::{self, BLOCK, Placed};
use super::{ends_of, parsed};
use crate::edit::EditError;
use crate::edit::session::{Session, drop_bound_declarations};
use crate::edit::tree::{A, Loc, MC, at_mut, is_named, locations, mark};
use crate::edit::workbook::lines::drawn::{XDR, is_copy_block, named_part};
use crate::edit::workbook::reference::Sheet;
use crate::parts::drawings;
use crate::xlsx::Xlsx;
use crate::xlsx::value::escape;

/// The English Metric Units a column and a row count for in the place and the size of a shape.
const CELL: [u64; 2] = [609_600, 184_150];

/// What a shape holds between its place and its text: its outline, its fill, its line and its
/// shadow.
const LOOK: &str = concat!(
    r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill>"#,
    r#"<a:srgbClr val="FFFFE1" mc:Ignorable="a14" "#,
    r#"xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" "#,
    r#"a14:legacySpreadsheetColorIndex="80"/></a:solidFill>"#,
    r#"<a:ln w="9525"><a:solidFill><a:srgbClr val="510000"/></a:solidFill>"#,
    r#"<a:miter lim="800%"/><a:headEnd/><a:tailEnd/></a:ln><a:effectLst/><a:extLst>"#,
    r#"<a:ext uri="{AF507438-7753-43E0-B8FC-AC1667EBCBE1}"><a14:hiddenEffects "#,
    r#"xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><a:effectLst>"#,
    r#"<a:outerShdw dist="35921" dir="2700000" algn="ctr" rotWithShape="0">"#,
    r#"<a:srgbClr val="510000"/></a:outerShdw></a:effectLst></a14:hiddenEffects></a:ext>"#,
    r#"<a:ext uri="{53640926-AAD7-44D8-BBD7-CCE9431645EC}"><a14:shadowObscured "#,
    r#"xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" val="1"/></a:ext>"#,
    "</a:extLst>",
);

/// Add the hidden copy of the box `placed` to the drawing of `sheet`, made when the sheet names
/// none, in place of one the box already has. `shown` is a note's author and text; a thread's note
/// has none. A box whose shape has no number gets no copy, which nothing could tie to it.
pub fn add(
    session: &mut Session<Xlsx>,
    now: SystemTime,
    sheet: &Sheet,
    placed: Placed,
    shown: Option<(&str, &str)>,
) -> Result<(), EditError> {
    if placed.number == 0 {
        return Ok(());
    }
    let purpose = format!("box {} of {}", placed.number, sheet.name);
    let id = session.new_guid(now, &purpose)?;
    let part = match named_part(session, &sheet.part, "drawing")? {
        Some((_, part)) => part,
        None => new_drawing(session, sheet)?,
    };
    let lines: Vec<String> = shown.map_or_else(Vec::new, |(author, text)| {
        iter::once(format!("{author}:"))
            .chain(text.split('\n').map(str::to_owned))
            .collect()
    });
    let class = session.class();
    let mut block = parsed(&block_of(placed, &id, lines.len()), &part, class)?;
    let texts: Vec<Loc> = locations(&block)
        .into_iter()
        .filter(|(_, held)| is_named(held, A, "t"))
        .map(|(loc, _)| loc)
        .collect();
    for (loc, line) in texts.iter().zip(&lines) {
        if let Some(written) = at_mut(&mut block, loc) {
            written.children = vec![Node::Text(escape(line).into_owned())];
        }
    }
    mark(&mut block);
    let root = &mut session.tree(&part)?.root;
    let own = BTreeSet::from([placed.number]);
    root.children.retain(|node| !is_copy_block(node, &own));
    drop_bound_declarations(root, &[], &mut block);
    root.children.push(Node::Element(block));
    Ok(())
}

/// The block of the copy of `placed`, `id` its shape's creation id, with `lines` paragraphs whose
/// texts are empty.
fn block_of(placed: Placed, id: &str, lines: usize) -> String {
    let Placed { anchor, number } = placed;
    let [from, to] = ends_of(anchor);
    let [left, top, right, bottom] = [(0, 0), (2, 1), (4, 0), (6, 1)].map(|(at, axis)| {
        u64::from(anchor[at]) * CELL[axis] + u64::from(anchor[at + 1]) * u64::from(super::PIXEL)
    });
    let (width, height) = (right.saturating_sub(left), bottom.saturating_sub(top));
    [
        &format!(r#"<mc:AlternateContent xmlns:mc="{MC}" xmlns:xdr="{XDR}" xmlns:a="{A}">"#),
        &format!(
            r#"<mc:Choice xmlns:v="{}" Requires="v"/><mc:Fallback>"#,
            vml::V
        ),
        r#"<xdr:twoCellAnchor editAs="absolute">"#,
        &format!("<xdr:from>{from}</xdr:from><xdr:to>{to}</xdr:to>"),
        r#"<xdr:sp macro="" textlink=""><xdr:nvSpPr>"#,
        &format!(
            r#"<xdr:cNvPr id="{number}" name="Comment {}" hidden="1">"#,
            number % BLOCK
        ),
        r#"<a:extLst><a:ext uri="{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}"><a16:creationId "#,
        r#"xmlns:a16="http://schemas.microsoft.com/office/drawing/2014/main" "#,
        &format!(r#"id="{id}"/></a:ext></a:extLst></xdr:cNvPr>"#),
        r#"<xdr:cNvSpPr txBox="1"><a:spLocks noChangeArrowheads="1"/></xdr:cNvSpPr>"#,
        r#"</xdr:nvSpPr><xdr:spPr bwMode="auto">"#,
        &format!(r#"<a:xfrm><a:off x="{left}" y="{top}"/>"#),
        &format!(r#"<a:ext cx="{width}" cy="{height}"/></a:xfrm>"#),
        LOOK,
        "</xdr:spPr>",
        &body_of(lines),
        "</xdr:sp><xdr:clientData/></xdr:twoCellAnchor></mc:Fallback></mc:AlternateContent>",
    ]
    .concat()
}

/// The `xdr:txBody` of `lines` paragraphs, the first in bold; nothing for none.
fn body_of(lines: usize) -> String {
    if lines == 0 {
        return String::new();
    }
    let properties = |local: &str, bold: u8| {
        [
            &format!(r#"<a:{local} lang="en-US" sz="900" b="{bold}" i="0" u="none" "#),
            r#"strike="noStrike" baseline="0%"><a:solidFill><a:srgbClr val="000000"/>"#,
            r#"</a:solidFill><a:latin typeface="Tahoma"/><a:ea typeface="Tahoma"/>"#,
            &format!(r#"<a:cs typeface="Tahoma"/></a:{local}>"#),
        ]
        .concat()
    };
    let paragraph = |bold: u8, end: &str| {
        [
            r#"<a:p><a:pPr algn="l" rtl="0"><a:defRPr sz="1000"/></a:pPr><a:r>"#,
            &properties("rPr", bold),
            "<a:t/></a:r>",
            end,
            "</a:p>",
        ]
        .concat()
    };
    [
        r#"<xdr:txBody><a:bodyPr vertOverflow="clip" wrap="square" lIns="36576" tIns="27432" "#,
        r#"rIns="0" bIns="0" anchor="t" upright="1"/><a:lstStyle/>"#,
        &paragraph(1, &properties("endParaRPr", 0)),
        &paragraph(0, "").repeat(lines - 1),
        "</xdr:txBody>",
    ]
    .concat()
}

/// A drawing with nothing in it, which the `drawing` of `sheet` names.
fn new_drawing(session: &mut Session<Xlsx>, sheet: &Sheet) -> Result<PartName, EditError> {
    let class = session.class();
    let frame = format!(r#"<xdr:wsDr xmlns:xdr="{XDR}" xmlns:a="{A}"/>"#);
    let root: Element = parsed(&frame, &sheet.part, class)?;
    let (part, id) = session.add_numbered_part(
        &sheet.part,
        &drawings::RELATIONSHIP_TYPE,
        drawings::CONTENT_TYPE,
        "/xl/drawings/drawing{}.xml",
        root,
    )?;
    vml::name_drawing(&mut session.tree(&sheet.part)?.root, "drawing", &id, class);
    Ok(part)
}
