#![cfg(feature = "transitional")]

use serde_json::json;

use crate::edit::workbook::WorkbookEditor;
use crate::edit::workbook::lines::tests::{change, changed, data_of, values};
use crate::edit::workbook::tests::DATA;

fn breaks(editor: &WorkbookEditor, list: &str) -> (Vec<String>, [Vec<String>; 2]) {
    (
        values(editor, DATA, "brk", "id"),
        ["count", "manualBreakCount"].map(|name| values(editor, DATA, list, name)),
    )
}

fn counts(count: &str, manual: &str) -> [Vec<String>; 2] {
    [vec![count.to_owned()], vec![manual.to_owned()]]
}

#[test]
fn a_break_moves_with_its_row() {
    let content = r#"<sheetData/><rowBreaks count="1" manualBreakCount="1"><brk id="5" max="16383" man="1"/></rowBreaks>"#;
    let mut editor = changed(data_of(content), "insert_rows", &json!(3_i32), 1);
    assert_eq!(
        breaks(&editor, "rowBreaks"),
        (vec!["6".to_owned()], counts("1", "1"))
    );
    change(&mut editor, "delete_rows", &json!(6_i32), 1);
    assert_eq!(
        breaks(&editor, "rowBreaks"),
        (vec!["5".to_owned()], counts("1", "1"))
    );
    assert_eq!(values(&editor, DATA, "brk", "max"), ["16383"]);
    let gone = changed(data_of(content), "delete_rows", &json!(1_i32), 5);
    assert_eq!(breaks(&gone, "rowBreaks"), (Vec::new(), counts("0", "0")));
    let across = changed(data_of(content), "insert_columns", &json!("A"), 1);
    assert_eq!(breaks(&across, "rowBreaks").0, ["5"]);
}

#[test]
fn two_breaks_left_on_one_line_become_the_manual_one() {
    let content = r#"<sheetData/><colBreaks count="3" manualBreakCount="2"><brk id="2" max="9"/><brk id="3" max="8" man="1"/><brk id="7" man="1"/></colBreaks>"#;
    let editor = changed(data_of(content), "delete_columns", &json!("C"), 1);
    assert_eq!(
        breaks(&editor, "colBreaks"),
        (vec!["2".to_owned(), "6".to_owned()], counts("2", "2"))
    );
    assert_eq!(values(&editor, DATA, "brk", "max"), ["8"]);
}
