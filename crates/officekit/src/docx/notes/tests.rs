use officekit_markup::common_simple_types::OnOffValue;
use officekit_markup::wordprocessing::{
    DecimalNumberValue, DocumentFinalSectionProperties, DocumentWideEndnoteProperties,
    DocumentWideFootnoteProperties, EndnotePlacement, EndnotePositioningLocation,
    EndnotePositioningLocationMember, FootnoteAndEndnoteNumberingRestartLocation,
    FootnoteAndEndnoteNumberingStartingValue, FootnoteEndnoteNumberingRestartLocations,
    FootnoteEndnoteNumberingRestartLocationsMember, FootnotePlacement, FootnotePositioningLocation,
    FootnotePositioningLocationMember, NumberingFormat, SectionWideEndnoteProperties,
    SectionWideFootnoteProperties, StNumberFormat, StNumberFormatMember,
    SuppressEndnotesInDocument,
};

use super::{
    NotePosition, NoteProperties, NoteRestart, NumberFormat, endnote_properties,
    endnotes_suppressed, footnote_properties,
};

/// A `w:numFmt` of `value`.
fn format(value: StNumberFormat) -> NumberingFormat {
    let mut element = NumberingFormat::default();
    element.val = Some(value);
    element
}

/// A `w:numFmt` of the member `value`.
fn format_member(value: StNumberFormatMember) -> NumberingFormat {
    format(StNumberFormat::from(value))
}

/// A `w:pos` of the settings part's or a section's `w:endnotePr`.
fn endnote_position(value: EndnotePositioningLocation) -> EndnotePlacement {
    let mut element = EndnotePlacement::default();
    element.val = Some(value);
    element
}

/// A `w:pos` of the settings part's or a section's `w:footnotePr`.
fn footnote_position(value: FootnotePositioningLocation) -> FootnotePlacement {
    let mut element = FootnotePlacement::default();
    element.val = Some(value);
    element
}

/// A `w:numRestart` of `value`.
fn restart(
    value: FootnoteEndnoteNumberingRestartLocations,
) -> FootnoteAndEndnoteNumberingRestartLocation {
    let mut element = FootnoteAndEndnoteNumberingRestartLocation::default();
    element.val = Some(value);
    element
}

/// A `w:numRestart` of the member `value`.
fn restart_member(
    value: FootnoteEndnoteNumberingRestartLocationsMember,
) -> FootnoteAndEndnoteNumberingRestartLocation {
    restart(FootnoteEndnoteNumberingRestartLocations::from(value))
}

/// A `w:numStart` whose `w:val` is the decimal number `text`.
fn start(text: &str) -> FootnoteAndEndnoteNumberingStartingValue {
    let mut element = FootnoteAndEndnoteNumberingStartingValue::default();
    element.val = Some(DecimalNumberValue::from(text.to_owned()));
    element
}

/// The format `value` as a file states it, with no custom text.
const fn stated(value: StNumberFormatMember) -> NumberFormat {
    NumberFormat::new(value, None, true)
}

/// The standard's format: decimal, stated by no file.
const fn unstated() -> NumberFormat {
    NumberFormat::new(StNumberFormatMember::Decimal, None, false)
}

/// The settings part's `w:footnotePr` stating all four properties.
fn footnotes_of_the_document() -> DocumentWideFootnoteProperties {
    let mut document = DocumentWideFootnoteProperties::default();
    document.numbering_format = Some(Box::new(format_member(StNumberFormatMember::UpperLetter)));
    document.footnote_placement = Some(Box::new(footnote_position(
        FootnotePositioningLocation::from(FootnotePositioningLocationMember::BeneathText),
    )));
    document.footnote_and_endnote_numbering_restart_location = Some(Box::new(restart_member(
        FootnoteEndnoteNumberingRestartLocationsMember::EachPage,
    )));
    document.footnote_and_endnote_numbering_starting_value = Some(Box::new(start("4")));
    document
}

/// The settings part's `w:endnotePr` stating all four properties.
fn endnotes_of_the_document() -> DocumentWideEndnoteProperties {
    let mut document = DocumentWideEndnoteProperties::default();
    document.numbering_format = Some(Box::new(format_member(StNumberFormatMember::LowerRoman)));
    document.endnote_placement = Some(Box::new(endnote_position(
        EndnotePositioningLocation::from(EndnotePositioningLocationMember::SectEnd),
    )));
    document.footnote_and_endnote_numbering_restart_location = Some(Box::new(restart_member(
        FootnoteEndnoteNumberingRestartLocationsMember::EachSect,
    )));
    document.footnote_and_endnote_numbering_starting_value = Some(Box::new(start("2")));
    document
}

#[test]
fn nothing_stated_gives_the_standards_values() {
    assert_eq!(
        footnote_properties(None, None),
        NoteProperties::new(
            unstated(),
            NotePosition::PageBottom,
            NoteRestart::Continuous,
            1
        )
    );
    assert_eq!(
        endnote_properties(None, None),
        NoteProperties::new(
            unstated(),
            NotePosition::DocumentEnd,
            NoteRestart::Continuous,
            1
        )
    );
    assert_eq!(
        footnote_properties(
            Some(&SectionWideFootnoteProperties::default()),
            Some(&DocumentWideFootnoteProperties::default())
        ),
        footnote_properties(None, None)
    );
    assert_eq!(
        endnote_properties(
            Some(&SectionWideEndnoteProperties::default()),
            Some(&DocumentWideEndnoteProperties::default())
        ),
        endnote_properties(None, None)
    );
}

#[test]
fn the_document_alone_gives_all_four() {
    let footnotes = footnotes_of_the_document();
    assert_eq!(
        footnote_properties(None, Some(&footnotes)),
        NoteProperties::new(
            stated(StNumberFormatMember::UpperLetter),
            NotePosition::BeneathText,
            NoteRestart::EachPage,
            4
        )
    );
    let endnotes = endnotes_of_the_document();
    assert_eq!(
        endnote_properties(None, Some(&endnotes)),
        NoteProperties::new(
            stated(StNumberFormatMember::LowerRoman),
            NotePosition::SectionEnd,
            NoteRestart::EachSection,
            2
        )
    );
}

#[test]
fn each_property_comes_from_its_own_source() {
    let mut document = DocumentWideFootnoteProperties::default();
    document.numbering_format = Some(Box::new(format_member(StNumberFormatMember::LowerRoman)));
    document.footnote_and_endnote_numbering_starting_value = Some(Box::new(start("3")));
    let mut section = SectionWideFootnoteProperties::default();
    section.footnote_and_endnote_numbering_restart_location = Some(Box::new(restart_member(
        FootnoteEndnoteNumberingRestartLocationsMember::EachPage,
    )));
    let found = footnote_properties(Some(&section), Some(&document));
    assert_eq!(found.restart, NoteRestart::EachPage);
    assert_eq!(found.start, 3);
    assert_eq!(found.position, NotePosition::PageBottom);
    assert_eq!(found.format, stated(StNumberFormatMember::LowerRoman));
}

#[test]
fn the_sections_value_overrides_the_documents() {
    let mut footnotes = SectionWideFootnoteProperties::default();
    footnotes.numbering_format = Some(Box::new(format_member(StNumberFormatMember::Chicago)));
    footnotes.footnote_and_endnote_numbering_restart_location = Some(Box::new(restart_member(
        FootnoteEndnoteNumberingRestartLocationsMember::Continuous,
    )));
    footnotes.footnote_and_endnote_numbering_starting_value = Some(Box::new(start("7")));
    assert_eq!(
        footnote_properties(Some(&footnotes), Some(&footnotes_of_the_document())),
        NoteProperties::new(
            stated(StNumberFormatMember::Chicago),
            NotePosition::BeneathText,
            NoteRestart::Continuous,
            7
        )
    );
    let mut endnotes = SectionWideEndnoteProperties::default();
    endnotes.numbering_format = Some(Box::new(format_member(StNumberFormatMember::Decimal)));
    endnotes.footnote_and_endnote_numbering_restart_location = Some(Box::new(restart_member(
        FootnoteEndnoteNumberingRestartLocationsMember::EachPage,
    )));
    endnotes.footnote_and_endnote_numbering_starting_value = Some(Box::new(start("0")));
    assert_eq!(
        endnote_properties(Some(&endnotes), Some(&endnotes_of_the_document())),
        NoteProperties::new(
            stated(StNumberFormatMember::Decimal),
            NotePosition::SectionEnd,
            NoteRestart::EachPage,
            0
        )
    );
}

#[test]
fn an_empty_section_element_gives_the_documents_values() {
    let footnotes = footnotes_of_the_document();
    assert_eq!(
        footnote_properties(
            Some(&SectionWideFootnoteProperties::default()),
            Some(&footnotes)
        ),
        footnote_properties(None, Some(&footnotes))
    );
    let endnotes = endnotes_of_the_document();
    assert_eq!(
        endnote_properties(
            Some(&SectionWideEndnoteProperties::default()),
            Some(&endnotes)
        ),
        endnote_properties(None, Some(&endnotes))
    );
}

#[test]
fn a_sections_endnote_position_is_ignored() {
    let mut section = SectionWideEndnoteProperties::default();
    section.endnote_placement = Some(Box::new(endnote_position(
        EndnotePositioningLocation::from(EndnotePositioningLocationMember::SectEnd),
    )));
    assert_eq!(
        endnote_properties(Some(&section), None).position,
        NotePosition::DocumentEnd
    );
    section.endnote_placement = Some(Box::new(endnote_position(
        EndnotePositioningLocation::from(EndnotePositioningLocationMember::DocEnd),
    )));
    assert_eq!(
        endnote_properties(Some(&section), Some(&endnotes_of_the_document())).position,
        NotePosition::SectionEnd
    );
}

#[test]
fn a_sections_footnote_position_is_ignored() {
    let mut section = SectionWideFootnoteProperties::default();
    section.footnote_placement = Some(Box::new(footnote_position(
        FootnotePositioningLocation::from(FootnotePositioningLocationMember::BeneathText),
    )));
    assert_eq!(
        footnote_properties(Some(&section), None).position,
        NotePosition::PageBottom
    );
    let mut document = DocumentWideFootnoteProperties::default();
    document.footnote_placement = Some(Box::new(footnote_position(
        FootnotePositioningLocation::from(FootnotePositioningLocationMember::DocEnd),
    )));
    assert_eq!(
        footnote_properties(Some(&section), Some(&document)).position,
        NotePosition::DocumentEnd
    );
}

#[test]
fn a_value_that_is_no_member_reads_the_next_source() {
    let mut section = SectionWideFootnoteProperties::default();
    section.footnote_and_endnote_numbering_restart_location = Some(Box::new(restart(
        FootnoteEndnoteNumberingRestartLocations::from("sometimes".to_owned()),
    )));
    section.numbering_format = Some(Box::new(format(StNumberFormat::from(
        "sometimes".to_owned(),
    ))));
    section.footnote_and_endnote_numbering_starting_value = Some(Box::new(start("first")));
    let mut document = DocumentWideFootnoteProperties::default();
    document.footnote_and_endnote_numbering_restart_location = Some(Box::new(restart_member(
        FootnoteEndnoteNumberingRestartLocationsMember::EachSect,
    )));
    document.numbering_format = Some(Box::new(format_member(StNumberFormatMember::UpperRoman)));
    document.footnote_and_endnote_numbering_starting_value = Some(Box::new(start("5")));
    document.footnote_placement = Some(Box::new(footnote_position(
        FootnotePositioningLocation::from("nowhere".to_owned()),
    )));
    assert_eq!(
        footnote_properties(Some(&section), Some(&document)),
        NoteProperties::new(
            stated(StNumberFormatMember::UpperRoman),
            NotePosition::PageBottom,
            NoteRestart::EachSection,
            5
        )
    );
}

#[test]
fn a_start_that_is_no_u32_reads_the_next_source() {
    let mut section = SectionWideEndnoteProperties::default();
    section.footnote_and_endnote_numbering_starting_value = Some(Box::new(start("-1")));
    let mut document = DocumentWideEndnoteProperties::default();
    document.footnote_and_endnote_numbering_starting_value = Some(Box::new(start("4294967296")));
    document.endnote_placement = Some(Box::new(endnote_position(
        EndnotePositioningLocation::from("nowhere".to_owned()),
    )));
    assert_eq!(
        endnote_properties(Some(&section), Some(&document)),
        endnote_properties(None, None)
    );
}

#[test]
fn a_custom_format_keeps_its_text() {
    let mut section = SectionWideFootnoteProperties::default();
    section.numbering_format = Some(Box::new(format_member(StNumberFormatMember::Custom)));
    if let Some(element) = section.numbering_format.as_deref_mut() {
        element.format = Some(Box::from("001, 002"));
    }
    assert_eq!(
        footnote_properties(Some(&section), None).format,
        NumberFormat::new(
            StNumberFormatMember::Custom,
            Some(Box::from("001, 002")),
            true
        )
    );
}

/// A `w:sectPr` holding a `w:noEndnote` whose `w:val` is `value`.
fn section_suppressing(value: Option<&str>) -> DocumentFinalSectionProperties {
    let mut flag = SuppressEndnotesInDocument::default();
    flag.val = value.map(|text| OnOffValue::from(text.to_owned()));
    let mut section = DocumentFinalSectionProperties::default();
    section.suppress_endnotes_in_document = Some(Box::new(flag));
    section
}

#[test]
fn no_section_suppresses_no_endnote() {
    assert!(!endnotes_suppressed(None));
    assert!(!endnotes_suppressed(Some(
        &DocumentFinalSectionProperties::default()
    )));
}

#[test]
fn a_no_endnote_without_a_value_is_on() {
    assert!(endnotes_suppressed(Some(&section_suppressing(None))));
}

#[test]
fn a_no_endnote_reads_its_value_as_an_on_off() {
    assert!(!endnotes_suppressed(Some(&section_suppressing(Some("0")))));
    assert!(endnotes_suppressed(Some(&section_suppressing(Some("1")))));
    assert!(endnotes_suppressed(Some(&section_suppressing(Some(
        "true"
    )))));
}
