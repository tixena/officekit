//! A picture put on a slide: its image part, through the converter, and the `p:pic` that shows it.

use officekit_xml::element::Element;
use officekit_xml::name::Namespace;
use os_shim::System;

use super::PresentationMarkdown;
use super::slides::{add_shape, all, child, entry, next_shape_id};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::tree::{P, R, at_mut, mark, uri_of};
use crate::pptx::Pptx;

/// The slide size of a presentation that gives none, a new presentation's.
const DEFAULT_SLIDE: (i64, i64) = (12_192_000, 6_858_000);

/// The English Metric Units of a pixel at 96 dots an inch.
const EMU_PER_PIXEL: i64 = 9_525;

const SVG: &str = "http://schemas.microsoft.com/office/drawing/2016/SVG/main";

/// The `uri` of the `a:ext` that names a picture's SVG.
const SVG_EXTENSION: &str = "{96DAC541-7B7A-43D3-8B79-37D633B846F1}";

/// Where a picture goes and how large it is, in English Metric Units; what is `None` follows from
/// the picture and the slide.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// The `x` and `y` of the top left corner.
    pub at: Option<(i64, i64)>,
    /// The width and height.
    pub size: Option<(i64, i64)>,
}

/// Put the picture `source` names on slide `number`, over its other shapes: at its size in pixels,
/// scaled down to fit the slide, and centred, unless `frame` says otherwise.
///
/// # Errors
///
/// [`EditError::Batch`] for a size not above 0, [`EditError::Slide`] for a number no slide has,
/// [`EditError::SlidePart`] for a slide that has no part, and the errors of the converter.
pub async fn add_picture<M, S>(
    session: &mut Session<Pptx>,
    markdown: &M,
    system: &S,
    number: u32,
    source: &str,
    frame: Frame,
) -> Result<(), EditError>
where
    M: PresentationMarkdown,
    S: System + ?Sized,
{
    if let Some((width, height)) = frame.size
        && (width <= 0 || height <= 0)
    {
        return Err(EditError::Batch(format!(
            "the size of a picture is above 0, not {width} by {height}"
        )));
    }
    session.flush()?;
    let listed = all(session.file())?;
    let part = entry(&listed, number)?.held()?;
    let added = markdown
        .picture(system, session.file_mut(), part, source)
        .await?;
    let main = session.file().presentation_part().clone();
    let slide = slide_size(&session.read(&main)?.root);
    let (cx, cy) = frame
        .size
        .unwrap_or_else(|| default_size(added.width, added.height, slide));
    let (x, y) = frame.at.unwrap_or(((slide.0 - cx) / 2, (slide.1 - cy) / 2));
    let id = next_shape_id(&session.read(part)?.root);
    let label = id - 1;
    let relationship = &added.relationship;
    let extension = added.svg.map_or_default(|svg| {
        let relationships = uri_of(&Namespace::from_uri(R), session.class());
        format!(
            r#"<a:extLst><a:ext uri="{SVG_EXTENSION}"><asvg:svgBlip xmlns:asvg="{SVG}" xmlns:r="{relationships}" r:embed="{svg}"/></a:ext></a:extLst>"#
        )
    });
    let loc = add_shape(
        session,
        part,
        &format!(
            r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="Picture {label}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{relationship}">{extension}</a:blip><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#
        ),
    )?;
    if let Some(picture) = at_mut(&mut session.tree(part)?.root, &loc) {
        mark(picture);
    }
    Ok(())
}

/// The size of a picture of `width` by `height` pixels on a slide of `slide`, both in English
/// Metric Units: its own, scaled down to fit the slide with its proportion kept.
fn default_size(width: u32, height: u32, slide: (i64, i64)) -> (i64, i64) {
    let (across, down) = (i64::from(width), i64::from(height));
    let (cx, cy) = (across * EMU_PER_PIXEL, down * EMU_PER_PIXEL);
    if cx <= slide.0 && cy <= slide.1 {
        (cx, cy)
    } else if across * slide.1 >= down * slide.0 {
        (slide.0, (down * slide.0 / across).max(1))
    } else {
        ((across * slide.1 / down).max(1), slide.1)
    }
}

/// The size `p:sldSz` gives the slides of `presentation`, [`DEFAULT_SLIDE`] when it gives none.
fn slide_size(presentation: &Element) -> (i64, i64) {
    let side = |local: &str| {
        child(presentation, P, "sldSz")?
            .attribute(&Namespace::None, local)?
            .parse::<i32>()
            .ok()
            .filter(|length| *length > 0_i32)
            .map(i64::from)
    };
    side("cx").zip(side("cy")).unwrap_or(DEFAULT_SLIDE)
}
