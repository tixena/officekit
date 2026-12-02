//! The automatic hyphenation a document asks for and the paragraphs that are exempt from it
//! (ECMA-376 Part 1, sections 17.15.1.10, 17.15.1.22, 17.15.1.37, 17.15.1.53 and 17.3.1.34).
//!
//! Nothing here divides a word: the caller does, with these settings.

#[cfg(test)]
mod tests;

use officekit_markup::common_simple_types::OnOffValue;
use officekit_markup::wordprocessing::{DocumentSettings, ParagraphPropertiesPPrGeneral};

use super::section::twentieths;

/// `w:hyphenationZone` when absent, in twentieths of a point (section 17.15.1.53).
const DEFAULT_ZONE: u32 = 360;

/// The settings of a document that is hyphenated automatically.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Hyphenation {
    /// Whether words in all capital letters are divided.
    pub capitals: bool,
    /// The most consecutive lines that may end with a hyphen; `None` for no limit.
    pub limit: Option<u32>,
    /// The hyphenation zone, in twentieths of a point as the file writes it.
    pub zone: u32,
}

/// The hyphenation in force for the document whose settings part holds `settings`; `None` unless
/// the document is hyphenated automatically.
///
/// - `w:autoHyphenation`: "If this element is omitted, then hyphenation shall not automatically
///   be performed by application displaying this document" (section 17.15.1.10).
/// - `w:hyphenationZone`: "If this element is omitted, then a default hyphenation zone of 360
///   twentieths of a point (0.25") shall be applied" (section 17.15.1.53); a value that is no
///   measure is as if absent.
/// - `w:consecutiveHyphenLimit`: "If this element is omitted or has its val attribute equal to 0,
///   the given `WordprocessingML` document shall have no limit" (section 17.15.1.22); a value that
///   is negative or no number is as if absent.
/// - `w:doNotHyphenateCaps`: "If this element is omitted, then words in ALL CAPITAL LETTERS shall
///   be hyphenated when the document is hyphenated" (section 17.15.1.37).
#[must_use = "this only returns the value"]
pub fn of(settings: Option<&DocumentSettings>) -> Option<Hyphenation> {
    let found = settings?;
    let automatic = found
        .automatically_hyphenate_document_contents_when_displayed
        .as_deref()?;
    if !on(automatic.val.as_ref()) {
        return None;
    }
    let zone = found
        .hyphenation_zone
        .as_deref()
        .and_then(|stated| stated.val.as_ref())
        .and_then(twentieths)
        .and_then(|measure| u32::try_from(measure).ok())
        .unwrap_or(DEFAULT_ZONE);
    let limit = found
        .maximum_number_of_consecutively_hyphenated_lines
        .as_deref()
        .and_then(|stated| stated.val.as_ref())
        .and_then(|number| number.value().ok())
        .and_then(|count| u32::try_from(count).ok())
        .filter(|count| *count > 0);
    let capitals = !found
        .do_not_hyphenate_capital_letters
        .as_deref()
        .is_some_and(|stated| on(stated.val.as_ref()));
    Some(Hyphenation {
        capitals,
        limit,
        zone,
    })
}

/// Whether the paragraph whose properties are `properties` is exempt from automatic hyphenation.
///
/// Section 17.3.1.34: `w:suppressAutoHyphens` "specifies whether the current paragraph should be
/// exempted from any hyphenation which is applied by the consumer on this document." Only the
/// paragraph's own properties are read: the caller resolves the style hierarchy.
#[must_use = "this only returns the value"]
pub fn suppressed(properties: &ParagraphPropertiesPPrGeneral) -> bool {
    properties
        .suppress_hyphenation_for_paragraph
        .as_deref()
        .is_some_and(|flag| on(flag.val.as_ref()))
}

/// An `ST_OnOff` read as the document reads every one: an absent value, and a text that is no
/// value, is on.
fn on(value: Option<&OnOffValue>) -> bool {
    value.is_none_or(|text| text.value().unwrap_or(true))
}
