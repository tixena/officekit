//! The text direction of a section, a paragraph and a table cell.
//!
//! `w:textDirection` (ECMA-376 Part 1, sections 17.6.20, 17.3.1.41 and 17.4.72) is read as the six
//! values of `ST_TextDirection` (section 17.18.93).
//!
//! A Transitional file may write six more names; Part 4, section 14.11.7 says each is
//! "semantically equivalent" to one of the six: `lrTb` to `tb`, `tbRl` to `rl`, `btLr` to `lr`,
//! `lrTbV` to `tbV`, `tbRlV` to `rlV` and `tbLrV` to `lrV`.

#[cfg(test)]
mod tests;

use officekit_markup::wordprocessing::{
    DocumentFinalSectionProperties, ParagraphProperties, ParagraphPropertiesPPrGeneral,
    ParagraphTextFlowDirection, StTextDirectionMember, TableCellProperties,
};

/// The direction text flows in a section, a paragraph or a table cell.
///
/// Section 17.18.93: "This simple type specifies the direction of the text flow for the parent
/// object." An absent, unknown or unreadable value is [`Self::Tb`], the direction of ordinary
/// horizontal text.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum TextDirection {
    /// `lr` (Lines Flow From Left to Right): "text in the parent object shall be oriented
    /// vertically, flowing from left to right horizontally on the page. This means that vertical
    /// lines are filled before the text expands horizontally."
    Lr,
    /// `lrV` (Lines Flow From Left to Right Rotated): as `lr`. "This flow is also rotated
    /// clockwise such that text which is not in an East Asian script is rotated 90 degrees when
    /// displayed on a page."
    LrV,
    /// `rl` (Lines Flow From Right to Left): "text in the parent object shall be oriented
    /// vertically, flowing from right to left horizontally on the page, as if the text were
    /// rotated 90 degrees. This means that vertical lines are filled before the text expands
    /// horizontally."
    Rl,
    /// `rlV` (Lines Flow From Right to Left Rotated): "text in the parent object shall be
    /// oriented vertically, flowing from right to left horizontally on the page. This means that
    /// vertical lines are filled before the text expands horizontally. This flow is also rotated
    /// such that text which is not in an East Asian script is rotated 90 degrees clockwise when
    /// displayed on a page."
    RlV,
    /// `tb` (Lines Flow From Top to Bottom): "text in the parent object shall be oriented
    /// horizontally, flowing from top to bottom vertically on the page. The text direction can
    /// be set to right-to-left using the bidi element (section 17.3.1.6) within individual
    /// paragraphs. This means that horizontal lines are filled before the text expands
    /// vertically." The default.
    #[default]
    Tb,
    /// `tbV` (Lines Flow From Top to Bottom Rotated): as `tb`. "This flow is also rotated such
    /// that any characters from an East Asian script shall be rotated 270 degrees clockwise when
    /// displayed on a page."
    TbV,
}

/// The side the lines of a [`TextDirection`] follow from, one after the other.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum LinesFollow {
    /// Vertical lines, flowing "from left to right horizontally on the page".
    FromLeft,
    /// Vertical lines, flowing "from right to left horizontally on the page".
    FromRight,
    /// Horizontal lines, flowing "from top to bottom vertically on the page".
    FromTop,
}

/// The characters a [`TextDirection`] rotates, and by how much.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Rotated {
    /// Characters from an East Asian script, rotated 270 degrees clockwise (`tbV`).
    EastAsian,
    /// Characters not from an East Asian script, rotated 90 degrees clockwise (`lrV` and `rlV`).
    NotEastAsian,
}

impl Rotated {
    /// The clockwise rotation of those characters, in degrees.
    #[must_use = "this only returns the value"]
    pub const fn degrees(self) -> u16 {
        match self {
            Self::EastAsian => 270,
            Self::NotEastAsian => 90,
        }
    }
}

impl TextDirection {
    /// Whether the lines run down the page, so that "vertical lines are filled before the text
    /// expands horizontally"; false for "horizontal lines are filled before the text expands
    /// vertically".
    #[must_use = "this only returns the value"]
    pub const fn lines_are_vertical(self) -> bool {
        matches!(self, Self::Lr | Self::LrV | Self::Rl | Self::RlV)
    }

    /// The side the next line follows from.
    #[must_use = "this only returns the value"]
    pub const fn lines_follow(self) -> LinesFollow {
        match self {
            Self::Lr | Self::LrV => LinesFollow::FromLeft,
            Self::Rl | Self::RlV => LinesFollow::FromRight,
            Self::Tb | Self::TbV => LinesFollow::FromTop,
        }
    }

    /// The direction a `w:textDirection` states; [`Self::Tb`] for none, or for a `w:val` that is
    /// absent or no value.
    #[must_use = "this only returns the value"]
    pub fn of(element: Option<&ParagraphTextFlowDirection>) -> Self {
        element
            .and_then(|stated| stated.val.as_ref())
            .and_then(|val| val.value().ok())
            .map_or(Self::Tb, Self::of_member)
    }

    /// The direction of a table cell.
    #[must_use = "this only returns the value"]
    pub fn of_cell(properties: &TableCellProperties) -> Self {
        Self::of(properties.paragraph_text_flow_direction.as_deref())
    }

    /// The direction a member of `ST_TextDirection` states, a Transitional name as the value it
    /// is equivalent to.
    #[must_use = "this only returns the value"]
    pub const fn of_member(member: StTextDirectionMember) -> Self {
        match member {
            StTextDirectionMember::BtLr | StTextDirectionMember::Lr => Self::Lr,
            StTextDirectionMember::TbLrV | StTextDirectionMember::LrV => Self::LrV,
            StTextDirectionMember::TbRl | StTextDirectionMember::Rl => Self::Rl,
            StTextDirectionMember::TbRlV | StTextDirectionMember::RlV => Self::RlV,
            StTextDirectionMember::LrTbV | StTextDirectionMember::TbV => Self::TbV,
            StTextDirectionMember::LrTb | StTextDirectionMember::Tb | _ => Self::Tb,
        }
    }

    /// The direction of a paragraph.
    #[must_use = "this only returns the value"]
    pub fn of_paragraph(properties: &ParagraphProperties) -> Self {
        Self::of(properties.paragraph_text_flow_direction.as_deref())
    }

    /// The direction of a section.
    #[must_use = "this only returns the value"]
    pub fn of_section(properties: &DocumentFinalSectionProperties) -> Self {
        Self::of(properties.paragraph_text_flow_direction.as_deref())
    }

    /// The direction of a paragraph, from the paragraph properties a style holds.
    #[must_use = "this only returns the value"]
    pub fn of_style_paragraph(properties: &ParagraphPropertiesPPrGeneral) -> Self {
        Self::of(properties.paragraph_text_flow_direction.as_deref())
    }

    /// The characters this direction rotates; `None` when it rotates none. `rl` says only that
    /// the text is "as if the text were rotated 90 degrees", with no script named, so it is
    /// `None`.
    #[must_use = "this only returns the value"]
    pub const fn rotated(self) -> Option<Rotated> {
        match self {
            Self::LrV | Self::RlV => Some(Rotated::NotEastAsian),
            Self::TbV => Some(Rotated::EastAsian),
            Self::Lr | Self::Rl | Self::Tb => None,
        }
    }
}
