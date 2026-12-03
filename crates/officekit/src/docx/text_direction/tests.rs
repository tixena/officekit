use officekit_markup::wordprocessing::{
    DocumentFinalSectionProperties, ParagraphProperties, ParagraphPropertiesPPrGeneral,
    ParagraphTextFlowDirection, StTextDirection, TableCellProperties,
};

use super::{LinesFollow, Rotated, TextDirection};

fn stated(text: &str) -> ParagraphTextFlowDirection {
    let mut element = ParagraphTextFlowDirection::default();
    element.val = Some(StTextDirection::Spelled(text.into()));
    element
}

fn read(text: &str) -> TextDirection {
    TextDirection::of(Some(&stated(text)))
}

#[test]
fn the_six_values() {
    assert_eq!(read("lr"), TextDirection::Lr);
    assert_eq!(read("lrV"), TextDirection::LrV);
    assert_eq!(read("rl"), TextDirection::Rl);
    assert_eq!(read("rlV"), TextDirection::RlV);
    assert_eq!(read("tb"), TextDirection::Tb);
    assert_eq!(read("tbV"), TextDirection::TbV);
}

#[test]
fn each_transitional_name_is_its_equivalent() {
    for (name, value) in [
        ("lrTb", "tb"),
        ("tbRl", "rl"),
        ("btLr", "lr"),
        ("lrTbV", "tbV"),
        ("tbRlV", "rlV"),
        ("tbLrV", "lrV"),
    ] {
        assert_eq!(read(name), read(value), "{name} is {value}");
    }
    assert_eq!(read("tbRl"), TextDirection::Rl);
    assert_eq!(read("tbLrV"), TextDirection::LrV);
}

#[test]
fn absent_or_unknown_is_top_to_bottom() {
    assert_eq!(TextDirection::of(None), TextDirection::Tb);
    assert_eq!(
        TextDirection::of(Some(&ParagraphTextFlowDirection::default())),
        TextDirection::Tb
    );
    assert_eq!(read("sideways"), TextDirection::Tb);
    assert_eq!(TextDirection::default(), TextDirection::Tb);
}

#[test]
fn a_section_a_paragraph_and_a_cell_hold_it() {
    let mut section = DocumentFinalSectionProperties::default();
    assert_eq!(TextDirection::of_section(&section), TextDirection::Tb);
    section.paragraph_text_flow_direction = Some(Box::new(stated("btLr")));
    assert_eq!(TextDirection::of_section(&section), TextDirection::Lr);

    let mut paragraph = ParagraphProperties::default();
    assert_eq!(TextDirection::of_paragraph(&paragraph), TextDirection::Tb);
    paragraph.paragraph_text_flow_direction = Some(Box::new(stated("rlV")));
    assert_eq!(TextDirection::of_paragraph(&paragraph), TextDirection::RlV);

    let mut style = ParagraphPropertiesPPrGeneral::default();
    assert_eq!(TextDirection::of_style_paragraph(&style), TextDirection::Tb);
    style.paragraph_text_flow_direction = Some(Box::new(stated("tbV")));
    assert_eq!(
        TextDirection::of_style_paragraph(&style),
        TextDirection::TbV
    );

    let mut cell = TableCellProperties::default();
    assert_eq!(TextDirection::of_cell(&cell), TextDirection::Tb);
    cell.paragraph_text_flow_direction = Some(Box::new(stated("tbRl")));
    assert_eq!(TextDirection::of_cell(&cell), TextDirection::Rl);
}

#[test]
fn what_each_value_states() {
    let table = [
        (TextDirection::Lr, true, LinesFollow::FromLeft, None),
        (
            TextDirection::LrV,
            true,
            LinesFollow::FromLeft,
            Some(Rotated::NotEastAsian),
        ),
        (TextDirection::Rl, true, LinesFollow::FromRight, None),
        (
            TextDirection::RlV,
            true,
            LinesFollow::FromRight,
            Some(Rotated::NotEastAsian),
        ),
        (TextDirection::Tb, false, LinesFollow::FromTop, None),
        (
            TextDirection::TbV,
            false,
            LinesFollow::FromTop,
            Some(Rotated::EastAsian),
        ),
    ];
    for (direction, vertical, follow, rotated) in table {
        assert_eq!(direction.lines_are_vertical(), vertical, "{direction:?}");
        assert_eq!(direction.lines_follow(), follow, "{direction:?}");
        assert_eq!(direction.rotated(), rotated, "{direction:?}");
    }
    assert_eq!(Rotated::NotEastAsian.degrees(), 90);
    assert_eq!(Rotated::EastAsian.degrees(), 270);
}
