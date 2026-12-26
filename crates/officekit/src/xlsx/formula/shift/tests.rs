use core::iter;

use super::{
    Axis, Change, Edit, Group, Refusal, moved_text, regrouped, renamed, renamed_column, shift,
    without_column, without_table,
};
use crate::xlsx::formula::{
    Expression, ParseError, ParseErrorReason, StructuredItem, moved, parse, written,
};
use crate::xlsx::reference::{CellReference, LAST_COLUMN, LAST_ROW, cell, column_name};

const SHEETS: [&str; 2] = ["Data", "Summary"];

/// A change, the column and the formula of a shared group, and each cell's formula afterwards.
type SharedCase = (
    Change<'static>,
    u32,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// `count` lines of Data inserted before line `at`.
const fn insert(axis: Axis, at: u32, count: u32) -> Change<'static> {
    Change::new(axis, Edit::Insert { at, count }, "Data", &SHEETS)
}

/// `count` lines of Data deleted from line `at` on.
const fn delete(axis: Axis, at: u32, count: u32) -> Change<'static> {
    Change::new(axis, Edit::Delete { at, count }, "Data", &SHEETS)
}

/// Each formula of `cases` on the sheet `own` is, after `change`, the text beside it.
fn assert_shifts(own: Option<&str>, change: &Change<'_>, cases: &[(&str, &str)]) {
    for (text, expected) in cases {
        assert_eq!(
            shift(text, own, change).as_deref(),
            Ok(*expected),
            "{text} on {own:?} with {:?}",
            change.edit
        );
    }
}

/// A cell's name.
fn name(at: CellReference) -> String {
    format!("{}{}", column_name(at.column).unwrap(), at.row)
}

/// Every cell of `groups` with its own formula.
fn formulas(groups: &[Group]) -> Vec<(String, String)> {
    groups
        .iter()
        .flat_map(|group| {
            let (from, text) = &group.definition;
            iter::once(from).chain(&group.cells).map(move |at| {
                let own = moved_text(
                    text,
                    i64::from(at.column) - i64::from(from.column),
                    i64::from(at.row) - i64::from(from.row),
                );
                (name(*at), own.unwrap())
            })
        })
        .collect()
}

/// The groups of `text` shared over rows 3 to 10 of `column`, after `change`.
fn shared_rows(column: u32, text: &str, change: &Change<'_>) -> Vec<Group> {
    let cells: Vec<CellReference> = (4..=10)
        .map(|row| CellReference::new(column, row))
        .collect();
    regrouped(
        &(CellReference::new(column, 3), text.to_owned()),
        &cells,
        change,
    )
    .unwrap()
}

#[test]
fn an_inserted_row_moves_the_references_at_and_below_it() {
    let change = insert(Axis::Rows, 3, 1);
    assert_shifts(
        Some("Data"),
        &change,
        &[
            ("SUM(D2:D4)", "SUM(D2:D5)"),
            ("B2>$C$3*5", "B2>$C$4*5"),
            ("$E$1*10", "$E$1*10"),
        ],
    );
    assert_shifts(
        Some("Summary"),
        &change,
        &[
            ("SUM(Data!D2:D4)", "SUM(Data!D2:D5)"),
            ("Data!$C$3", "Data!$C$4"),
            ("SUM(D2:D4)", "SUM(D2:D4)"),
        ],
    );
    assert_shifts(None, &change, &[("Data!$D$5", "Data!$D$6"), ("D5", "D5")]);
}

#[test]
fn an_inserted_column_moves_the_references_at_and_right_of_it() {
    let change = insert(Axis::Columns, 3, 1);
    assert_shifts(
        Some("Data"),
        &change,
        &[
            ("B2*C2", "B2*D2"),
            ("B2>$C$3*5", "B2>$D$3*5"),
            ("$E$1*10", "$F$1*10"),
            ("SUM($B:$C)", "SUM($B:$D)"),
            ("SUM(3:4)", "SUM(3:4)"),
        ],
    );
    assert_shifts(
        Some("Summary"),
        &change,
        &[
            ("SUM(Data!D2:D4)", "SUM(Data!E2:E4)"),
            ("Data!$C$3", "Data!$D$3"),
        ],
    );
    assert_shifts(None, &change, &[("Data!$D$5", "Data!$E$5")]);
}

#[test]
fn a_deleted_column_makes_its_references_errors() {
    let change = delete(Axis::Columns, 4, 1);
    assert_shifts(
        Some("Data"),
        &change,
        &[("$B$2", "$B$2"), ("$E$1*10", "$D$1*10")],
    );
    assert_shifts(
        Some("Summary"),
        &change,
        &[("SUM(Data!D2:D4)", "SUM(Data!#REF!)")],
    );
    assert_shifts(None, &change, &[("Data!$D$5", "Data!#REF!")]);
}

#[test]
fn rows_changed_on_another_sheet_move_what_excel_moved() {
    assert_shifts(
        Some("Summary"),
        &insert(Axis::Rows, 6, 1),
        &[
            ("ROUND(Data!B7, 2)*(2)", "ROUND(Data!B8, 2)*(2)"),
            ("Data!B1048576", "Data!#REF!"),
            (
                "SUM(Data!B6:INDEX(Data!B:B,9))",
                "SUM(Data!B7:INDEX(Data!B:B,9))",
            ),
            ("SUM(Data:'Q1'!B7)", "SUM(Data:'Q1'!B7)"),
        ],
    );
    assert_shifts(
        Some("Summary"),
        &delete(Axis::Rows, 6, 1),
        &[
            ("Data!B1048576", "Data!B1048575"),
            ("SUM(Data!B2:B1048576)", "SUM(Data!B2:B1048576)"),
            (
                "SUM(Data!B6:INDEX(Data!B:B,9))",
                "SUM(Data!#REF!:INDEX(Data!B:B,9))",
            ),
        ],
    );
}

#[test]
fn the_edges_of_the_sheet_hold() {
    assert_shifts(
        Some("Data"),
        &insert(Axis::Rows, 6, 2),
        &[
            ("SUM(A1:A1048576)", "SUM(A1:A1048576)"),
            ("SUM(C:C)", "SUM(C:C)"),
            ("SUM(1:1048576)", "SUM(1:1048576)"),
            ("SUM(B9:B1048575)", "SUM(B11:B1048576)"),
            ("SUM(5:7)", "SUM(5:9)"),
        ],
    );
    assert_shifts(
        Some("Data"),
        &delete(Axis::Rows, 6, 1),
        &[
            ("SUM(B9:B1048576)", "SUM(B8:B1048576)"),
            ("SUM(C:C)", "SUM(C:C)"),
            ("SUM(6:6)", "SUM(#REF!)"),
            ("SUM(A9:A4)", "SUM(A8:A4)"),
        ],
    );
    assert_shifts(
        Some("Data"),
        &insert(Axis::Columns, 3, 1),
        &[("XFD1", "#REF!"), ("SUM(B1:XFD1)", "SUM(B1:XFD1)")],
    );
    assert_shifts(
        Some("Data"),
        &delete(Axis::Columns, 3, 1),
        &[("XFD1", "XFC1"), ("SUM(B1:XFD1)", "SUM(B1:XFD1)")],
    );
}

#[test]
fn lines_and_places_follow_the_edit() {
    let inserted = insert(Axis::Rows, 6, 2);
    assert_eq!(inserted.lines(6, 6), Some((8, 8)));
    assert_eq!(inserted.lines(2, LAST_ROW), Some((2, LAST_ROW)));
    assert_eq!(inserted.lines(LAST_ROW, LAST_ROW), None);
    let deleted = delete(Axis::Rows, 6, 3);
    assert_eq!(deleted.lines(6, 8), None);
    assert_eq!(deleted.lines(7, 10), Some((6, 7)));
    assert_eq!(deleted.lines(2, 7), Some((2, 5)));
    assert_eq!(deleted.lines(1, LAST_ROW), Some((1, LAST_ROW)));
    assert_eq!(
        delete(Axis::Columns, 1, u32::MAX).lines(2, LAST_COLUMN),
        None
    );
    assert_eq!(
        inserted.place(CellReference::new(3, 6)),
        Some(CellReference::new(3, 8))
    );
    assert_eq!(deleted.place(CellReference::new(3, 7)), None);
    assert_eq!(
        insert(Axis::Columns, 3, 1).place(CellReference::new(3, 6)),
        Some(CellReference::new(4, 6))
    );
    assert_eq!(
        insert(Axis::Columns, 3, 1).place(CellReference::new(LAST_COLUMN, 6)),
        None
    );
}

#[test]
fn a_chain_of_ranges_moves_as_one_area() {
    let on = Some("Summary");
    assert_shifts(
        on,
        &insert(Axis::Rows, 2, 1),
        &[
            ("SUM(Data!A1:B2:C5)", "SUM(Data!A1:B3:C6)"),
            ("SUM(Data!A:A:B5)", "SUM(Data!A:A:B6)"),
            ("SUM(Data!A1:C2:B1048576)", "SUM(Data!A1:C2:B1048576)"),
        ],
    );
    assert_shifts(
        on,
        &delete(Axis::Rows, 6, 1),
        &[
            ("SUM(Data!A1:B6:C9)", "SUM(Data!A1:B1:C8)"),
            ("SUM(Data!#REF!:B9)", "SUM(Data!#REF!:B8)"),
            ("SUM(Data!A1 : Data!B9)", "SUM(Data!A1 : Data!B8)"),
        ],
    );
    let chain = "SUM(Data!A2:B3:C4)";
    assert_shifts(
        on,
        &delete(Axis::Rows, 2, 3),
        &[
            (chain, "SUM(Data!#REF!:#REF!)"),
            (
                "SUM(Data!A2:B3 : C4:Data!D3)",
                "SUM(Data!#REF! : #REF!:Data!#REF!)",
            ),
            ("SUM(Data!A2:B3)", "SUM(Data!#REF!)"),
        ],
    );
    assert_shifts(
        on,
        &delete(Axis::Rows, 4, 6),
        &[(chain, "SUM(Data!A2:B3:C3)")],
    );
}

#[test]
fn an_end_beside_a_function_moves_alone() {
    assert_shifts(
        Some("Data"),
        &delete(Axis::Rows, 1, 1),
        &[
            ("SUM(A1:INDEX(A:A,5))", "SUM(#REF!:INDEX(A:A,5))"),
            ("SUM(INDEX(A:A,5):A1)", "SUM(INDEX(A:A,5):#REF!)"),
            ("SUM(INDEX(A:A,5):A9)", "SUM(INDEX(A:A,5):A8)"),
        ],
    );
}

#[test]
fn every_byte_outside_a_moved_reference_is_kept() {
    let change = insert(Axis::Rows, 9, 1);
    let kept = [
        "(B1*C1)*(2)",
        "A1*1.50",
        "ROUND(A1, 2)",
        "SUM(A1,\nA2)",
        "=a1 + $b$2",
        "#REF!+Data!#REF!",
    ];
    for text in kept {
        assert_eq!(
            shift(text, Some("Data"), &change).as_deref(),
            Ok(text),
            "{text}"
        );
    }
    assert_shifts(
        Some("Data"),
        &change,
        &[
            ("SUM(A1,\n\tA9)", "SUM(A1,\n\tA10)"),
            ("= $a$9 * 1.50", "= $a$10 * 1.50"),
        ],
    );
}

#[test]
fn only_references_to_the_changed_sheet_move() {
    let change = insert(Axis::Rows, 1, 1);
    assert_shifts(None, &change, &[("!A5", "!A5"), ("!$A$5", "!$A$5")]);
    assert_shifts(
        Some("Data"),
        &change,
        &[
            ("OFFSET(A5,1,0)", "OFFSET(A6,1,0)"),
            ("INDIRECT(\"Data!A1\")&A1", "INDIRECT(\"Data!A1\")&A2"),
            ("Data!Total", "Data!Total"),
            ("SUM(Sales[Amount])", "SUM(Sales[Amount])"),
            ("[1]Data!A1", "[1]Data!A1"),
            ("'[1]Data'!A1", "'[1]Data'!A1"),
            ("Summary!A1+'data'!A1", "Summary!A1+'data'!A2"),
        ],
    );
}

#[test]
fn print_titles_move() {
    assert_shifts(
        None,
        &insert(Axis::Rows, 2, 1),
        &[("Data!$A:$A,Data!$1:$2", "Data!$A:$A,Data!$1:$3")],
    );
    assert_shifts(
        None,
        &insert(Axis::Columns, 1, 1),
        &[("Data!$A:$A,Data!$1:$2", "Data!$B:$B,Data!$1:$2")],
    );
}

#[test]
fn a_range_over_the_changed_sheet_and_others_is_refused() {
    let sheets = ["Sheet1", "Sheet2", "Sheet3", "My sheet", "Last"];
    let on = |sheet: &'static str, text: &str| {
        let change = Change::new(Axis::Rows, Edit::Insert { at: 1, count: 1 }, sheet, &sheets);
        shift(text, Some("Last"), &change)
    };
    let refused = |text: &str| Err(Refusal::SeveralSheets(text.to_owned()));
    for sheet in ["Sheet1", "Sheet2", "Sheet3"] {
        assert_eq!(
            on(sheet, "SUM(Sheet1:Sheet3!A1)"),
            refused("Sheet1:Sheet3!A1")
        );
    }
    assert_eq!(
        on("Sheet2", "SUM('Sheet1:My sheet'!A1:B2 )"),
        refused("'Sheet1:My sheet'!A1:B2")
    );
    let kept = "SUM(Sheet1:Sheet3!A1)";
    assert_eq!(on("Last", kept).as_deref(), Ok(kept));
    assert_eq!(
        on("Sheet2", "SUM(Sheet2:Sheet2!A1)").as_deref(),
        Ok("SUM(Sheet2:Sheet2!A2)")
    );
}

#[test]
fn a_formula_that_does_not_read_is_refused() {
    let change = insert(Axis::Rows, 1, 1);
    let error = ParseError::new(6, ParseErrorReason::UnexpectedCharacter);
    assert_eq!(
        shift("SUM(A1#)", Some("Data"), &change),
        Err(Refusal::Unread(error))
    );
    let definition = (CellReference::new(1, 1), "SUM(A1#)".to_owned());
    assert_eq!(
        regrouped(&definition, &[], &change),
        Err(Refusal::Unread(error))
    );
    assert_eq!(renamed("SUM(A1#)", "Data", "New"), Err(error));
    assert_eq!(moved_text("SUM(A1#)", 1, 1), Err(error));

    let unclosed = "SUM(Sales[Total]";
    let reason = ParseErrorReason::UnclosedParenthesis;
    assert_eq!(
        renamed_column(unclosed, "Sales", false, "Total", "Net").map_err(|found| found.reason),
        Err(reason)
    );
    assert_eq!(
        without_column(unclosed, "Sales", false, "Total").map_err(|found| found.reason),
        Err(reason)
    );
    assert_eq!(
        without_table(unclosed, "Sales", false).map_err(|found| found.reason),
        Err(reason)
    );
}

#[test]
fn a_renamed_sheet_is_renamed_in_every_prefix() {
    let cases = [
        ("SUM(Data!D2:D4)", "SUM('Sales 2026'!D2:D4)"),
        ("Data!$C$3", "'Sales 2026'!$C$3"),
        ("Data!$D$5", "'Sales 2026'!$D$5"),
        (
            "'data'!A1 + Data!Total",
            "'Sales 2026'!A1 + 'Sales 2026'!Total",
        ),
        ("Data!#REF!", "'Sales 2026'!#REF!"),
        (
            "[1]Data!A1&\"Data!A1\"&Summary!A1&A1&!A1",
            "[1]Data!A1&\"Data!A1\"&Summary!A1&A1&!A1",
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(
            renamed(text, "Data", "Sales 2026").as_deref(),
            Ok(expected),
            "{text}"
        );
    }
    assert_eq!(
        renamed("SUM(Sheet1:Sheet3!A1)", "Sheet3", "My sheet").as_deref(),
        Ok("SUM('Sheet1:My sheet'!A1)")
    );
    assert_eq!(
        renamed("SUM('Sheet1:My sheet'!A1)", "My sheet", "End").as_deref(),
        Ok("SUM(Sheet1:End!A1)")
    );
}

#[test]
fn a_new_sheet_name_is_quoted_where_it_would_not_read_as_a_name() {
    for (new, expected) in [
        ("New", "New!A1"),
        ("Q1", "'Q1'!A1"),
        ("41MM", "'41MM'!A1"),
        ("R1C1", "'R1C1'!A1"),
        ("rc", "'rc'!A1"),
        ("TRUE", "'TRUE'!A1"),
        ("O'Hara", "'O''Hara'!A1"),
        ("A\u{f1}o", "A\u{f1}o!A1"),
        ("a.b", "'a.b'!A1"),
    ] {
        let text = renamed("Data!A1", "Data", new).unwrap();
        assert_eq!(text, expected);
        assert_eq!(renamed(&text, new, "Data").as_deref(), Ok("Data!A1"));
    }
}

#[test]
fn a_moved_text_reads_as_the_moved_tree() {
    for text in [
        "(B2*C$2)*(2)",
        "ROUND($A2, 2)&\"A1\"",
        "SUM(Data!B2:C4,\n\tA:B, 2:$3)",
        "b2+XFD1+A1",
        "Sales[Total]*1.50",
    ] {
        for (columns, rows) in [(0, 0), (1, 3), (-1, -1), (0, 0x000F_FFFF)] {
            let tree = moved(&parse(text).unwrap(), columns, rows);
            let found = moved_text(text, columns, rows).unwrap();
            assert_eq!(
                written(&parse(&found).unwrap()),
                written(&tree),
                "{text} by {columns} and {rows}"
            );
        }
    }
    assert_eq!(
        moved_text("(B1*C1)*(2) + ROUND(A$1, 1.50)", 1, 2).as_deref(),
        Ok("(C3*D3)*(2) + ROUND(B$1, 1.50)")
    );
}

#[test]
fn a_shared_formula_is_grouped_again() {
    let groups = shared_rows(3, "B2*2", &insert(Axis::Rows, 6, 1));
    let found: Vec<(u32, &str, usize)> = groups
        .iter()
        .map(|group| {
            (
                group.definition.0.row,
                group.definition.1.as_str(),
                group.cells.len(),
            )
        })
        .collect();
    assert_eq!(found, [(3, "B2*2", 6), (7, "B5*2", 0)]);
    let sums = shared_rows(4, "SUM(B1:B3)", &insert(Axis::Rows, 6, 1));
    let pair = sums
        .iter()
        .find(|group| group.definition.0 == CellReference::new(4, 7))
        .unwrap();
    assert_eq!(pair.definition.1, "SUM(B4:B7)");
    assert_eq!(pair.cells, [CellReference::new(4, 8)]);
}

#[test]
fn a_lower_case_definition_groups_with_its_cells() {
    let groups = shared_rows(3, "b2*2", &insert(Axis::Rows, 20, 1));
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].definition.1, "b2*2");
    assert_eq!(groups[0].cells.len(), 7);
}

#[test]
fn each_cell_of_a_shared_formula_holds_what_excel_saved() {
    let cases: [SharedCase; 6] = [
        (
            insert(Axis::Rows, 6, 1),
            3,
            "B2*2",
            &[
                ("C3", "B2*2"),
                ("C4", "B3*2"),
                ("C5", "B4*2"),
                ("C7", "B5*2"),
                ("C8", "B7*2"),
                ("C9", "B8*2"),
                ("C10", "B9*2"),
                ("C11", "B10*2"),
            ],
        ),
        (
            insert(Axis::Rows, 6, 1),
            4,
            "SUM(B1:B3)",
            &[
                ("D3", "SUM(B1:B3)"),
                ("D4", "SUM(B2:B4)"),
                ("D5", "SUM(B3:B5)"),
                ("D7", "SUM(B4:B7)"),
                ("D8", "SUM(B5:B8)"),
                ("D9", "SUM(B7:B9)"),
                ("D10", "SUM(B8:B10)"),
                ("D11", "SUM(B9:B11)"),
            ],
        ),
        (
            insert(Axis::Rows, 6, 1),
            5,
            "E2+B3",
            &[
                ("E3", "E2+B3"),
                ("E4", "E3+B4"),
                ("E5", "E4+B5"),
                ("E7", "E5+B7"),
                ("E8", "E7+B8"),
                ("E9", "E8+B9"),
                ("E10", "E9+B10"),
                ("E11", "E10+B11"),
            ],
        ),
        (
            delete(Axis::Rows, 6, 1),
            3,
            "B2*2",
            &[
                ("C3", "B2*2"),
                ("C4", "B3*2"),
                ("C5", "B4*2"),
                ("C6", "#REF!*2"),
                ("C7", "B6*2"),
                ("C8", "B7*2"),
                ("C9", "B8*2"),
            ],
        ),
        (
            delete(Axis::Rows, 6, 1),
            4,
            "SUM(B1:B3)",
            &[
                ("D3", "SUM(B1:B3)"),
                ("D4", "SUM(B2:B4)"),
                ("D5", "SUM(B3:B5)"),
                ("D6", "SUM(B5:B6)"),
                ("D7", "SUM(B6:B7)"),
                ("D8", "SUM(B6:B8)"),
                ("D9", "SUM(B7:B9)"),
            ],
        ),
        (
            delete(Axis::Rows, 6, 1),
            5,
            "E2+B3",
            &[
                ("E3", "E2+B3"),
                ("E4", "E3+B4"),
                ("E5", "E4+B5"),
                ("E6", "#REF!+B6"),
                ("E7", "E6+B7"),
                ("E8", "E7+B8"),
                ("E9", "E8+B9"),
            ],
        ),
    ];
    for (change, column, text, expected) in cases {
        let mut found = formulas(&shared_rows(column, text, &change));
        found.sort_by_key(|(at, _formula)| cell(at).map(|place| place.row));
        let held: Vec<(&str, &str)> = found
            .iter()
            .map(|(at, formula)| (at.as_str(), formula.as_str()))
            .collect();
        assert_eq!(held, expected, "{text} with {:?}", change.edit);
    }
}

#[test]
fn a_renamed_column_is_renamed_in_every_reference_to_its_table() {
    for (text, own, expected) in [
        ("SUM(Sales[Total])*2", false, "SUM(Sales[Net total])*2"),
        (
            "Sales[[#This Row],[Total]]*2",
            false,
            "Sales[[#This Row],[Net total]]*2",
        ),
        (
            "SUM(sales[[Qty]:[total]])",
            false,
            "SUM(sales[[Qty]:[Net total]])",
        ),
        (
            "SUM(Sales[[ Total ]:[Qty]]) ",
            false,
            "SUM(Sales[[ Net total ]:[Qty]]) ",
        ),
        ("[Total]", true, "[Net total]"),
        ("[@Total]*2", true, "[@[Net total]]*2"),
        ("Sales[@Total]", false, "Sales[@[Net total]]"),
        ("Sales[@[Total]]", false, "Sales[@[Net total]]"),
        (
            "[Total]+[@Qty]+[@]+Sales[#Data]",
            true,
            "[Net total]+[@Qty]+[@]+Sales[#Data]",
        ),
    ] {
        assert_eq!(
            renamed_column(text, "Sales", own, "Total", "Net total").as_deref(),
            Ok(expected),
            "{text}"
        );
    }
}

#[test]
fn a_new_column_name_is_escaped_and_reads_back() {
    let text = renamed_column("Sales[Total]", "Sales", false, "Total", "Cost [#]").unwrap();
    assert_eq!(text, "Sales[Cost '['#']]");
    assert_eq!(
        parse(&text),
        Ok(Expression::StructuredReference {
            items: vec![StructuredItem::Column("Cost [#]".to_owned())],
            table: Some("Sales".to_owned()),
        })
    );
    assert_eq!(
        renamed_column(&text, "Sales", false, "cost [#]", "a'@b").as_deref(),
        Ok("Sales[a'''@b]")
    );
}

#[test]
fn a_deleted_column_makes_the_references_that_name_it_errors() {
    for (text, own, expected) in [
        ("SUM(Sales[Rate])+1", false, "SUM(#REF!)+1"),
        ("Sales[[Qty]:[Rate]]", false, "#REF!"),
        ("Sales[[Item]:[Total]]", false, "Sales[[Item]:[Total]]"),
        ("[@Rate] * [Qty]", true, "#REF! * [Qty]"),
    ] {
        assert_eq!(
            without_column(text, "Sales", own, "Rate").as_deref(),
            Ok(expected),
            "{text}"
        );
    }
}

#[test]
fn a_deleted_table_makes_every_reference_to_it_an_error() {
    for (text, own, expected) in [
        ("ROWS(Sales)", false, "ROWS(#REF!)"),
        ("SUM(sales[Rate])+1", false, "SUM(#REF!)+1"),
        ("ROWS( Sales[#All] )", false, "ROWS( #REF! )"),
        ("Sales[[#Headers],[Rate]]", false, "#REF!"),
        ("SUM(Sales[[Item]:[Total]])", false, "SUM(#REF!)"),
        ("Sales[[#This Row],[Rate]]*2", false, "#REF!*2"),
        ("[@Rate]*[Qty]", true, "#REF!*#REF!"),
        ("Sales[Rate]:Sales[Total]", false, "#REF!:#REF!"),
    ] {
        assert_eq!(
            without_table(text, "Sales", own).as_deref(),
            Ok(expected),
            "{text}"
        );
    }
}

#[test]
fn a_reference_to_another_table_is_kept() {
    for text in [
        "SUM(Costs[Rate])",
        "ROWS(Sales_2)",
        "[1]!Sales[Total]",
        "[1]!Sales",
        "\"Sales\"",
        "Sales(1)",
        "Sales!A1",
        "[Total]",
    ] {
        assert_eq!(without_table(text, "Sales", false).as_deref(), Ok(text));
    }
}

#[test]
fn a_column_of_another_table_is_kept() {
    for text in [
        "Costs[Total]",
        "[1]!Sales[Total]",
        "ROWS(Sales)",
        "\"Sales[Total]\"",
        "[Total]",
    ] {
        assert_eq!(
            renamed_column(text, "Sales", false, "Total", "Net").as_deref(),
            Ok(text)
        );
        assert_eq!(
            without_column(text, "Sales", false, "Total").as_deref(),
            Ok(text)
        );
    }
}
