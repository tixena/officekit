use officekit_markup::wordprocessing_drawing::{
    TextualContentsOfShapeLinkedTxbx, TextualContentsOfShapeTxbx,
};

use super::{linked_id, linked_seq, story_id};

fn txbx(id: Option<&str>) -> TextualContentsOfShapeTxbx {
    let mut text_box = TextualContentsOfShapeTxbx::default();
    text_box.id = id.map(Into::into);
    text_box
}

fn linked(id: Option<&str>, seq: Option<&str>) -> TextualContentsOfShapeLinkedTxbx {
    let mut text_box = TextualContentsOfShapeLinkedTxbx::default();
    text_box.id = id.map(Into::into);
    text_box.seq = seq.map(Into::into);
    text_box
}

#[test]
fn a_number_is_read() {
    assert_eq!(story_id(&txbx(Some("7"))), Some(7));
    assert_eq!(story_id(&txbx(Some("65535"))), Some(0xFFFF));
    assert_eq!(linked_id(&linked(Some("7"), Some("0"))), Some(7));
    assert_eq!(linked_seq(&linked(Some("7"), Some("3"))), Some(3));
}

#[test]
fn an_absent_attribute_is_none() {
    assert_eq!(story_id(&txbx(None)), None);
    assert_eq!(linked_id(&linked(None, Some("1"))), None);
    assert_eq!(linked_seq(&linked(Some("1"), None)), None);
}

#[test]
fn a_value_past_65535_is_none() {
    assert_eq!(story_id(&txbx(Some("65536"))), None);
    assert_eq!(linked_id(&linked(Some("65536"), None)), None);
    assert_eq!(linked_seq(&linked(None, Some("70000"))), None);
}

#[test]
fn a_value_that_is_not_a_number_is_none() {
    assert_eq!(story_id(&txbx(Some("abc"))), None);
    assert_eq!(story_id(&txbx(Some("-1"))), None);
    assert_eq!(story_id(&txbx(Some("1.5"))), None);
    assert_eq!(linked_seq(&linked(None, Some(""))), None);
}
