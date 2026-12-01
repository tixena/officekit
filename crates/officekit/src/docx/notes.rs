//! The footnote and the endnote properties in force for a section (ECMA-376 Part 1, sections
//! 17.11.4, 17.11.5, 17.11.11, 17.11.12 and 17.11.17 to 17.11.22).
//!
//! Each property is the section's own, else the document's, else the standard's. Nothing here
//! numbers a note: a note's number depends on the pages.

#[cfg(test)]
mod tests;

use officekit_markup::wordprocessing::{
    DocumentFinalSectionProperties, DocumentWideEndnoteProperties, DocumentWideFootnoteProperties,
    EndnotePlacement, EndnotePositioningLocationMember, FootnoteAndEndnoteNumberingRestartLocation,
    FootnoteAndEndnoteNumberingStartingValue, FootnoteEndnoteNumberingRestartLocationsMember,
    FootnotePlacement, FootnotePositioningLocationMember, NumberingFormat,
    SectionWideEndnoteProperties, SectionWideFootnoteProperties, StNumberFormatMember,
};

/// Reads the three properties footnotes and endnotes share from each of the four elements that
/// state them, the section's and the settings part's `w:footnotePr` and `w:endnotePr`. A macro
/// because the four share no trait.
macro_rules! sources {
    ($($kind:ident),+ $(,)?) => {$(
        impl<'props> From<&'props $kind> for Source<'props> {
            fn from(properties: &'props $kind) -> Self {
                Self {
                    format: properties.numbering_format.as_deref(),
                    restart: properties
                        .footnote_and_endnote_numbering_restart_location
                        .as_deref(),
                    start: properties
                        .footnote_and_endnote_numbering_starting_value
                        .as_deref(),
                }
            }
        }
    )+};
}

/// Where notes are laid out: a member of `ST_FtnPos` (section 17.18.34) or of `ST_EdnPos`
/// (section 17.18.22).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum NotePosition {
    /// `beneathText`: "immediately after the last line of text on the page on which the note
    /// reference mark appears."
    BeneathText,
    /// `docEnd`: "at the end of the current document, regardless of which section they are
    /// referenced within."
    DocumentEnd,
    /// `pageBottom`: "at the bottom margin of the page on which the note reference mark appears."
    PageBottom,
    /// `sectEnd`: "at the end of the section in which they are referenced."
    SectionEnd,
}

/// The properties of a section's footnotes or endnotes, each the section's own, else the
/// document's, else the standard's.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct NoteProperties {
    /// `w:numFmt`: the format of a note's number.
    pub format: NumberFormat,
    /// `w:pos`: where the notes are laid out.
    pub position: NotePosition,
    /// `w:numRestart`: where the numbering starts again.
    pub restart: NoteRestart,
    /// `w:numStart`: the first number.
    pub start: u32,
}

impl NoteProperties {
    /// The properties of notes numbered in `format` from `start`, laid out at `position`, their
    /// numbering started again at `restart`.
    #[must_use = "this only builds the value"]
    pub const fn new(
        format: NumberFormat,
        position: NotePosition,
        restart: NoteRestart,
        start: u32,
    ) -> Self {
        Self {
            format,
            position,
            restart,
            start,
        }
    }
}

/// Where the numbering of notes starts again: a member of `ST_RestartNumber` (section 17.18.74).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum NoteRestart {
    /// `continuous`: the numbering "shall continue from the previous section in the document."
    Continuous,
    /// `eachPage`: the numbering "shall be restarted to its starting value for each unique page in
    /// the document."
    EachPage,
    /// `eachSect`: the numbering "shall be restarted to its starting value for each unique section
    /// in the document."
    EachSection,
}

/// The format of a note's number, `w:numFmt` (sections 17.11.17 and 17.11.18), as the file states
/// it.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct NumberFormat {
    /// `w:format`, the custom format text of the `w:numFmt` that states `value`, when it has one.
    pub custom: Option<Box<str>>,
    /// Whether the file states the format: `false` for the standard's decimal.
    pub stated: bool,
    /// `w:val`.
    pub value: StNumberFormatMember,
}

impl NumberFormat {
    /// The format `value` with the custom text `custom`; `stated` says whether the file states it.
    #[must_use = "this only builds the value"]
    pub const fn new(value: StNumberFormatMember, custom: Option<Box<str>>, stated: bool) -> Self {
        Self {
            custom,
            stated,
            value,
        }
    }
}

/// The three properties footnotes and endnotes share, as one `w:footnotePr` or `w:endnotePr`
/// states them.
#[derive(Clone, Copy)]
struct Source<'props> {
    format: Option<&'props NumberingFormat>,
    restart: Option<&'props FootnoteAndEndnoteNumberingRestartLocation>,
    start: Option<&'props FootnoteAndEndnoteNumberingStartingValue>,
}

sources!(
    DocumentWideEndnoteProperties,
    DocumentWideFootnoteProperties,
    SectionWideEndnoteProperties,
    SectionWideFootnoteProperties,
);

/// The endnote properties in force for a section whose `w:sectPr` holds `section`, the settings
/// part holding `document` (sections 17.11.4 and 17.11.5).
///
/// Each is the section's when it states one, else the document's, else the standard's; a value
/// that is no member of its type is as if absent.
///
/// - `w:numFmt`: "If this element is omitted, then the numbering format shall be assume to be
///   decimal" (section 17.11.17).
/// - `w:numRestart`: "If this element is omitted, then automatic numbering shall not be restarted
///   between each page or section" (section 17.11.19).
/// - `w:numStart`: "If this element is omitted, then the starting value shall be 1" (section
///   17.11.20); a value below 0 or above `u32::MAX` is as if absent.
/// - `w:pos` is the document's alone: "If this element is present at the section level, then it
///   shall be ignored", and "If this element is omitted at the document level, then endnotes shall
///   be located at the end of the document" (section 17.11.22).
#[must_use = "this only returns the value"]
pub fn endnote_properties(
    section: Option<&SectionWideEndnoteProperties>,
    document: Option<&DocumentWideEndnoteProperties>,
) -> NoteProperties {
    let position = document
        .and_then(|found| found.endnote_placement.as_deref())
        .and_then(endnote_position)
        .unwrap_or(NotePosition::DocumentEnd);
    in_force(
        [section.map(Source::from), document.map(Source::from)],
        position,
    )
}

/// Whether the document whose first section's `w:sectPr` is `first` shows no endnote.
///
/// Section 17.11.16: "This element specifies that all endnotes in this document shall not be
/// displayed or printed. If this element is placed on any section break other than the first
/// section break in the document, it shall be ignored. If this element is omitted, endnotes shall
/// not be suppressed in the current document." A `w:noEndnote` of a later section is not read:
/// the caller passes the first section break's properties, in document order.
#[must_use = "this only returns the value"]
pub fn endnotes_suppressed(first: Option<&DocumentFinalSectionProperties>) -> bool {
    first
        .and_then(|section| section.suppress_endnotes_in_document.as_deref())
        .is_some_and(|flag| {
            flag.val
                .as_ref()
                .is_none_or(|text| text.value().unwrap_or(true))
        })
}

/// The place a document's endnote `w:pos` states; `None` for a value that is no member.
fn endnote_position(placement: &EndnotePlacement) -> Option<NotePosition> {
    match placement.val.as_ref()?.value().ok()? {
        EndnotePositioningLocationMember::DocEnd => Some(NotePosition::DocumentEnd),
        EndnotePositioningLocationMember::SectEnd => Some(NotePosition::SectionEnd),
        _ => None,
    }
}

/// The footnote properties in force for a section whose `w:sectPr` holds `section`, the settings
/// part holding `document` (sections 17.11.11 and 17.11.12).
///
/// Each is the section's when it states one, else the document's, else the standard's; a value
/// that is no member of its type is as if absent.
///
/// - `w:numFmt`: "If this element is omitted, then the numbering format shall be assume to be
///   decimal" (section 17.11.18).
/// - `w:numRestart`: "If this element is omitted, then automatic numbering shall not be restarted
///   between each page or section" (section 17.11.19).
/// - `w:numStart`: "If this element is omitted, then the starting value shall be 1" (section
///   17.11.20); a value below 0 or above `u32::MAX` is as if absent.
/// - `w:pos` is the document's alone: "If this element is present at the section level, then it
///   shall be ignored", and "If this element is omitted at the document level, then footnotes shall
///   be located at the bottom of the current page" (section 17.11.21).
#[must_use = "this only returns the value"]
pub fn footnote_properties(
    section: Option<&SectionWideFootnoteProperties>,
    document: Option<&DocumentWideFootnoteProperties>,
) -> NoteProperties {
    let position = document
        .and_then(|found| found.footnote_placement.as_deref())
        .and_then(footnote_position)
        .unwrap_or(NotePosition::PageBottom);
    in_force(
        [section.map(Source::from), document.map(Source::from)],
        position,
    )
}

/// The place a document's footnote `w:pos` states; `None` for a value that is no member.
fn footnote_position(placement: &FootnotePlacement) -> Option<NotePosition> {
    match placement.val.as_ref()?.value().ok()? {
        FootnotePositioningLocationMember::BeneathText => Some(NotePosition::BeneathText),
        FootnotePositioningLocationMember::DocEnd => Some(NotePosition::DocumentEnd),
        FootnotePositioningLocationMember::PageBottom => Some(NotePosition::PageBottom),
        FootnotePositioningLocationMember::SectEnd => Some(NotePosition::SectionEnd),
        _ => None,
    }
}

/// The properties at `position` of which each is the first of `sources` to state it, else the
/// standard's.
fn in_force(sources: [Option<Source<'_>>; 2], position: NotePosition) -> NoteProperties {
    let mut stated = sources.iter().flatten();
    NoteProperties::new(
        stated
            .clone()
            .find_map(|source| number_format(source.format?))
            .unwrap_or_else(|| NumberFormat::new(StNumberFormatMember::Decimal, None, false)),
        position,
        stated
            .clone()
            .find_map(|source| restart(source.restart?))
            .unwrap_or(NoteRestart::Continuous),
        stated.find_map(|source| start(source.start?)).unwrap_or(1),
    )
}

/// The format a `w:numFmt` states, with its custom text; `None` when its `w:val` is no member.
fn number_format(format: &NumberingFormat) -> Option<NumberFormat> {
    let value = format.val.as_ref()?.value().ok()?;
    Some(NumberFormat::new(value, format.format.clone(), true))
}

/// The restart a `w:numRestart` states; `None` for a value that is no member.
fn restart(location: &FootnoteAndEndnoteNumberingRestartLocation) -> Option<NoteRestart> {
    match location.val.as_ref()?.value().ok()? {
        FootnoteEndnoteNumberingRestartLocationsMember::Continuous => Some(NoteRestart::Continuous),
        FootnoteEndnoteNumberingRestartLocationsMember::EachPage => Some(NoteRestart::EachPage),
        FootnoteEndnoteNumberingRestartLocationsMember::EachSect => Some(NoteRestart::EachSection),
        _ => None,
    }
}

/// The first number a `w:numStart` states; `None` for a value that is no `u32`.
fn start(value: &FootnoteAndEndnoteNumberingStartingValue) -> Option<u32> {
    u32::try_from(value.val.as_ref()?.value().ok()?).ok()
}
