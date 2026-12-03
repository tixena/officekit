//! The numbers of a text box story: the `id` of `wp:txbx` and the `id` and `seq` of
//! `wp:linkedTxbx` (ECMA-376 Part 1, sections 20.4.2.34 and 20.4.2.37).
//!
//! The standard types each as `xsd:unsignedShort`; the generated tree holds them as text.

#[cfg(test)]
mod tests;

use officekit_markup::UserData;
use officekit_markup::wordprocessing_drawing::{
    TextualContentsOfShapeLinkedTxbxWith, TextualContentsOfShapeTxbxWith,
};

fn unsigned_short(text: Option<&str>) -> Option<u16> {
    text?.trim().parse().ok()
}

/// The identity of the story a `wp:txbx` begins; `None` when absent or not an `unsignedShort`.
#[must_use = "the number is the only result"]
pub fn story_id<X>(text_box: &TextualContentsOfShapeTxbxWith<X>) -> Option<u16>
where
    X: UserData,
{
    unsigned_short(text_box.id.as_deref())
}

/// The story a `wp:linkedTxbx` continues; `None` when absent or not an `unsignedShort`.
#[must_use = "the number is the only result"]
pub fn linked_id<X>(linked: &TextualContentsOfShapeLinkedTxbxWith<X>) -> Option<u16>
where
    X: UserData,
{
    unsigned_short(linked.id.as_deref())
}

/// The position of a `wp:linkedTxbx`'s shape in its story; `None` when absent or not an
/// `unsignedShort`.
#[must_use = "the number is the only result"]
pub fn linked_seq<X>(linked: &TextualContentsOfShapeLinkedTxbxWith<X>) -> Option<u16>
where
    X: UserData,
{
    unsigned_short(linked.seq.as_deref())
}
