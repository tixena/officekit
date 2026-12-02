//! The properties of a paragraph's text frame, `w:framePr`, with the defaults and the precedence
//! of ECMA-376 Part 1, section 17.3.1.11 applied: [`of`] and [`same_frame`].

use officekit_markup::common_simple_types::{
    HorizontalAlignmentLocationMember, VerticalAlignmentLocationMember,
};
use officekit_markup::wordprocessing::{
    HeightRuleMember, HorizontalAnchorLocationMember, TextFrameDropCapLocationMember,
    TextFrameProperties, TextWrappingAroundTextFrameTypeMember, VerticalAnchorLocationMember,
};

use super::table::{
    FloatingAlignment, FloatingAnchor, FloatingAxis, FloatingPosition, offset_of, twips_of,
};

/// What `w:hRule` says the height of a frame is (`ST_HeightRule`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum HeightRule {
    /// The frame is at least as high as its height.
    AtLeast,
    /// The contents decide the height; the stated height is ignored.
    Auto,
    /// The frame is exactly as high as its height.
    Exact,
}

/// How the text of the other paragraphs flows about a frame (`ST_Wrap`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FrameWrap {
    /// Text flows about the frame.
    Around,
    /// The consumer decides how text flows.
    Auto,
    /// Text does not flow beside the frame.
    None,
    /// Text does not flow beside the frame, and starts below it.
    NotBeside,
    /// Text flows about the frame's wrap polygon, and into its open parts.
    Through,
    /// Text flows about the frame's wrap polygon.
    Tight,
}

/// Where a drop cap sits (`ST_DropCap`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum DropCapKind {
    /// Inside the text margin.
    Drop,
    /// Outside the text margin, before the start of the text.
    Margin,
}

/// A frame that holds a drop cap: where it sits and how many lines of the paragraph it spans.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct DropCap {
    kind: DropCapKind,
    lines: u32,
}

impl DropCap {
    /// Where the drop cap sits.
    #[must_use = "this only returns the value"]
    pub const fn kind(&self) -> DropCapKind {
        self.kind
    }

    /// The lines of the following paragraph the drop cap's height is worked out from.
    #[must_use = "this only returns the value"]
    pub const fn lines(&self) -> u32 {
        self.lines
    }
}

/// A text frame as `w:framePr` states it, with the defaults of ECMA-376 Part 1, section 17.3.1.11
/// applied. Lengths are in twentieths of a point.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Frame {
    across: FloatingAxis,
    down: FloatingAxis,
    drop: Option<DropCap>,
    height: u32,
    rule: HeightRule,
    spaces: (u32, u32),
    width: Option<u32>,
    wrap: FrameWrap,
}

impl Frame {
    /// The horizontal anchor and position.
    #[must_use = "this only returns the value"]
    pub const fn across(&self) -> FloatingAxis {
        self.across
    }

    /// The vertical anchor and position.
    #[must_use = "this only returns the value"]
    pub const fn down(&self) -> FloatingAxis {
        self.down
    }

    /// The drop cap the frame holds; `None` when it holds none.
    #[must_use = "this only returns the value"]
    pub const fn drop(&self) -> Option<DropCap> {
        self.drop
    }

    /// The stated height; 0 when the rule is [`HeightRule::Auto`].
    #[must_use = "this only returns the value"]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// What the height means.
    #[must_use = "this only returns the value"]
    pub const fn rule(&self) -> HeightRule {
        self.rule
    }

    /// The least distances to the text: across (`w:hSpace`) and down (`w:vSpace`).
    #[must_use = "this only returns the value"]
    pub const fn spaces(&self) -> (u32, u32) {
        self.spaces
    }

    /// The exact width; `None` for the width of the widest line of the contents.
    #[must_use = "this only returns the value"]
    pub const fn width(&self) -> Option<u32> {
        self.width
    }

    /// How the text of other paragraphs flows about the frame.
    #[must_use = "this only returns the value"]
    pub const fn wrap(&self) -> FrameWrap {
        self.wrap
    }
}

/// The frame `properties` state, after section 17.3.1.11. A value outside its type's list reads as
/// an omitted one.
///
/// "If this attribute is omitted, then its value shall be assumed to be page" for `w:hAnchor` and
/// `w:vAnchor`; `w:x` and `w:y` omitted are 0. `w:xAlign` "supersede[s] any value which is
/// specified in the x attribute"; `w:yAlign` likewise over `w:y`, except that with
/// `w:vAnchor="text"` it is ignored and `w:y` is the position.
///
/// `w:h` omitted is 0 and `w:hRule` omitted is auto; under auto the height "is ignored", so the
/// frame gives 0. `w:w` omitted is "automatically determined by the maximum line width of the
/// content", so the frame gives `None`.
///
/// `w:hSpace` and `w:vSpace` omitted are 0. "If the wrap value is not set to around, this value
/// shall be ignored": the frame gives 0 across for any other wrap, and `w:vSpace` as stated.
/// `w:wrap` omitted is around.
///
/// `w:dropCap` of none or omitted is no drop cap; `w:lines` omitted is 1, and one that is no
/// number above 0 reads as omitted. Of a drop cap the standard says "any other vertical
/// positioning information shall be ignored"; the frame still gives it, and the caller ignores it.
#[must_use = "this only returns the value"]
pub fn of(properties: &TextFrameProperties) -> Frame {
    let across = across_of(properties);
    let down = down_of(properties);
    let rule = match properties
        .h_rule
        .as_ref()
        .and_then(|rule| rule.value().ok())
    {
        Some(HeightRuleMember::AtLeast) => HeightRule::AtLeast,
        Some(HeightRuleMember::Exact) => HeightRule::Exact,
        Some(HeightRuleMember::Auto | _) | None => HeightRule::Auto,
    };
    let height = match rule {
        HeightRule::Auto => 0,
        HeightRule::AtLeast | HeightRule::Exact => twips_of(properties.h.as_ref()).unwrap_or(0),
    };
    let wrap = match properties.wrap.as_ref().and_then(|wrap| wrap.value().ok()) {
        Some(TextWrappingAroundTextFrameTypeMember::Auto) => FrameWrap::Auto,
        Some(TextWrappingAroundTextFrameTypeMember::None) => FrameWrap::None,
        Some(TextWrappingAroundTextFrameTypeMember::NotBeside) => FrameWrap::NotBeside,
        Some(TextWrappingAroundTextFrameTypeMember::Through) => FrameWrap::Through,
        Some(TextWrappingAroundTextFrameTypeMember::Tight) => FrameWrap::Tight,
        Some(TextWrappingAroundTextFrameTypeMember::Around | _) | None => FrameWrap::Around,
    };
    let across_space = match wrap {
        FrameWrap::Around => twips_of(properties.h_space.as_ref()).unwrap_or(0),
        FrameWrap::Auto
        | FrameWrap::None
        | FrameWrap::NotBeside
        | FrameWrap::Through
        | FrameWrap::Tight => 0,
    };
    let kind = match properties
        .drop_cap
        .as_ref()
        .and_then(|cap| cap.value().ok())
    {
        Some(TextFrameDropCapLocationMember::Drop) => Some(DropCapKind::Drop),
        Some(TextFrameDropCapLocationMember::Margin) => Some(DropCapKind::Margin),
        Some(TextFrameDropCapLocationMember::None | _) | None => None,
    };
    let lines = properties
        .lines
        .as_ref()
        .and_then(|stated| stated.value().ok())
        .and_then(|number| u32::try_from(number).ok())
        .filter(|number| *number > 0)
        .unwrap_or(1);
    Frame {
        across,
        down,
        drop: kind.map(|placement| DropCap {
            kind: placement,
            lines,
        }),
        height,
        rule,
        spaces: (
            across_space,
            twips_of(properties.v_space.as_ref()).unwrap_or(0),
        ),
        width: twips_of(properties.w.as_ref()),
        wrap,
    }
}

fn across_of(properties: &TextFrameProperties) -> FloatingAxis {
    let across_anchor = match properties
        .h_anchor
        .as_ref()
        .and_then(|anchor| anchor.value().ok())
    {
        Some(HorizontalAnchorLocationMember::Margin) => FloatingAnchor::Margin,
        Some(HorizontalAnchorLocationMember::Text) => FloatingAnchor::Text,
        Some(HorizontalAnchorLocationMember::Page | _) | None => FloatingAnchor::Page,
    };
    let across_alignment = properties
        .x_align
        .as_ref()
        .and_then(|align| align.value().ok())
        .map(|align| match align {
            HorizontalAlignmentLocationMember::Inside => FloatingAlignment::Inside,
            HorizontalAlignmentLocationMember::Left => FloatingAlignment::Start,
            HorizontalAlignmentLocationMember::Outside => FloatingAlignment::Outside,
            HorizontalAlignmentLocationMember::Right => FloatingAlignment::End,
            HorizontalAlignmentLocationMember::Center | _ => FloatingAlignment::Center,
        });
    FloatingAxis::new(
        across_anchor,
        across_alignment.map_or_else(
            || FloatingPosition::Offset(offset_of(properties.x.as_ref())),
            FloatingPosition::Alignment,
        ),
    )
}

fn down_of(properties: &TextFrameProperties) -> FloatingAxis {
    let down_anchor = match properties
        .v_anchor
        .as_ref()
        .and_then(|anchor| anchor.value().ok())
    {
        Some(VerticalAnchorLocationMember::Margin) => FloatingAnchor::Margin,
        Some(VerticalAnchorLocationMember::Text) => FloatingAnchor::Text,
        Some(VerticalAnchorLocationMember::Page | _) | None => FloatingAnchor::Page,
    };
    let down_alignment = match down_anchor {
        FloatingAnchor::Text => None,
        FloatingAnchor::Margin | FloatingAnchor::Page => properties
            .y_align
            .as_ref()
            .and_then(|align| align.value().ok())
            .map(|align| match align {
                VerticalAlignmentLocationMember::Bottom => FloatingAlignment::End,
                VerticalAlignmentLocationMember::Inline => FloatingAlignment::Inline,
                VerticalAlignmentLocationMember::Inside => FloatingAlignment::Inside,
                VerticalAlignmentLocationMember::Outside => FloatingAlignment::Outside,
                VerticalAlignmentLocationMember::Top => FloatingAlignment::Start,
                VerticalAlignmentLocationMember::Center | _ => FloatingAlignment::Center,
            }),
    };
    FloatingAxis::new(
        down_anchor,
        down_alignment.map_or_else(
            || FloatingPosition::Offset(offset_of(properties.y.as_ref())),
            FloatingPosition::Alignment,
        ),
    )
}

/// Whether two adjacent paragraphs are in one frame.
///
/// Section 17.3.1.11: "If the set of attribute values specified on two adjacent paragraphs is
/// identical, then those two paragraphs shall be considered to be part of the same text frame":
/// the frames [`of`] gives are equal and so is `w:anchorLock`, which an omitted attribute and one
/// that is no value state as off.
#[must_use = "this only returns the value"]
pub fn same_frame(first: &TextFrameProperties, second: &TextFrameProperties) -> bool {
    of(first) == of(second) && locked(first) == locked(second)
}

fn locked(properties: &TextFrameProperties) -> bool {
    properties
        .anchor_lock
        .as_ref()
        .and_then(|lock| lock.value().ok())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests;
