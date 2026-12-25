//! The rules of a sheet moved, as the editor writes them.

use officekit_xml::name::OfficeVersion;
use serde_json::{Value, json};

use crate::edit::text::child_text;
use crate::edit::tree::{attribute, locations};
use crate::edit::workbook::WorkbookEditor;
use crate::edit::workbook::lines::tests::{changed, data_of, refused, values, with_part};
use crate::edit::workbook::tests::{
    DATA, MAIN, NAMESPACES, OTHER, part, put, relate, root, run, workbook_of, xml,
};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::{pivot_table, pivot_table_cache_definition, styles, worksheet};
use crate::validation::validator::Validator;
use crate::xlsx::Xlsx;

const CACHE: &str = "/xl/pivotCache/pivotCacheDefinition1.xml";
const EXTENSION: &str = r#"<extLst><ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:conditionalFormattings>"#;
const EXTENSION_END: &str = "</x14:conditionalFormattings></ext></extLst>";
const PIVOT: &str = "/xl/pivotTables/pivotTable1.xml";
const STYLES: &str = "/xl/styles.xml";
const XM: &str = r#"xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main""#;

/// `xlsx` with the differential formats `formats`.
fn with_formats(mut xlsx: Xlsx, count: usize, formats: &str) -> Xlsx {
    let content = format!(
        concat!(
            r#"<fonts count="1"><font><sz val="11"/></font></fonts>"#,
            r#"<fills count="1"><fill><patternFill patternType="none"/></fill></fills>"#,
            r#"<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>"#,
            r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#,
            r#"<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>"#,
            r#"<dxfs count="{}">{}</dxfs>"#,
        ),
        count, formats
    );
    let kind = styles::CONTENT_TYPE;
    put(&mut xlsx, STYLES, kind, "styleSheet", &content);
    relate(&mut xlsx, MAIN, STYLES, &styles::RELATIONSHIP_TYPE);
    xlsx
}

fn rule(priority: u32, format: u32, formula: &str) -> String {
    format!(
        r#"<cfRule type="expression" dxfId="{format}" priority="{priority}"><formula>{formula}</formula></cfRule>"#
    )
}

fn format_of(range: &str, rules: &str) -> String {
    format!(r#"<conditionalFormatting sqref="{range}">{rules}</conditionalFormatting>"#)
}

fn validation(range: &str, formula: &str) -> String {
    format!(
        r#"<dataValidation type="custom" sqref="{range}"><formula1>{formula}</formula1></dataValidation>"#
    )
}

/// `Data` with the format `format` and the validation `check`, both over `range`.
fn both(range: &str, format: &str, check: &str) -> Xlsx {
    let content = format!(
        r#"<sheetData/>{}<dataValidations count="1">{}</dataValidations>"#,
        format_of(range, &rule(1, 0, format)),
        validation(range, check)
    );
    with_formats(data_of(&content), 1, "<dxf><font><b/></font></dxf>")
}

/// The texts of the elements `local` of the part `of`, in order.
fn texts(editor: &WorkbookEditor, of: &str, local: &str) -> Vec<String> {
    locations(&root(editor, of))
        .into_iter()
        .filter(|(_, element)| &*element.name.local == local)
        .map(|(_, element)| child_text(element))
        .collect()
}

fn assert_rules(editor: &WorkbookEditor, ranges: &[&str], formats: &[&str], checks: &[&str]) {
    assert_eq!(
        values(editor, DATA, "conditionalFormatting", "sqref"),
        ranges
    );
    assert_eq!(values(editor, DATA, "dataValidation", "sqref"), ranges);
    assert_eq!(texts(editor, DATA, "formula"), formats);
    assert_eq!(texts(editor, DATA, "formula1"), checks);
    let count = checks.len().to_string();
    assert_eq!(values(editor, DATA, "dataValidations", "count"), [count]);
}

#[test]
fn a_cut_rule_is_split_as_excel_splits_it() {
    let of = || both("B2:B10", "B1&gt;40", "B1&gt;=0");
    let inserted = changed(of(), "insert_rows", &json!(6_i32), 1);
    let rules = concat!(
        r#"<conditionalFormatting sqref="B2:B6 B8:B11"><cfRule type="expression" dxfId="0" priority="1"><formula>B1&gt;40</formula></cfRule></conditionalFormatting>"#,
        r#"<conditionalFormatting sqref="B7"><cfRule type="expression" dxfId="1" priority="2"><formula>B5&gt;40</formula></cfRule></conditionalFormatting>"#,
        r#"<dataValidations count="2"><dataValidation type="custom" sqref="B2:B6 B8:B11"><formula1>B1&gt;=0</formula1></dataValidation>"#,
        r#"<dataValidation type="custom" sqref="B7"><formula1>B5&gt;=0</formula1></dataValidation></dataValidations>"#,
    );
    let sheet = xml(&inserted, DATA);
    assert!(sheet.contains(rules), "{sheet}");
    let formats =
        r#"<dxfs count="2"><dxf><font><b/></font></dxf><dxf><font><b/></font></dxf></dxfs>"#;
    assert!(xml(&inserted, STYLES).contains(formats));

    let deleted = changed(of(), "delete_rows", &json!(6_i32), 1);
    assert_rules(
        &deleted,
        &["B2:B5 B7:B9", "B6"],
        &["B1>40", "#REF!>40"],
        &["B1>=0", "#REF!>=0"],
    );
}

#[test]
fn a_rule_that_moves_alike_stays_one() {
    let of = || both("B2:B4", "B2&gt;$C$3*5", "$E$1*10");
    for (op, line, range, format, check) in [
        ("insert_rows", json!(3_i32), "B2:B5", "B2>$C$4*5", "$E$1*10"),
        (
            "insert_columns",
            json!("C"),
            "B2:C4",
            "B2>$D$3*5",
            "$F$1*10",
        ),
        (
            "delete_columns",
            json!("D"),
            "B2:B4",
            "B2>$C$3*5",
            "$D$1*10",
        ),
        ("insert_rows", json!(5_i32), "B2:B5", "B2>$C$3*5", "$E$1*10"),
    ] {
        let editor = changed(of(), op, &line, 1);
        assert_rules(&editor, &[range], &[format], &[check]);
        assert_eq!(values(&editor, STYLES, "dxfs", "count"), ["1"]);
    }
}

#[test]
fn a_copy_takes_the_priority_after_its_original() {
    let content = format!(
        "<sheetData/>{}{}{}",
        format_of("D2:D9", &rule(3, 0, "$A$1")),
        format_of("B2:B10", &rule(1, 0, "B1")),
        format_of("C2:C9", &rule(2, 0, "$A$1")),
    );
    let xlsx = with_formats(data_of(&content), 1, "<dxf/>");
    let editor = changed(xlsx, "insert_rows", &json!(6_i32), 1);
    assert_eq!(
        values(&editor, DATA, "cfRule", "priority"),
        ["4", "1", "2", "3"]
    );
    assert_eq!(
        values(&editor, DATA, "cfRule", "dxfId"),
        ["0", "0", "1", "0"]
    );
}

#[test]
fn priorities_stay_when_no_rule_is_copied() {
    let content = format!(
        "<sheetData/>{}",
        format_of("B2:B4", &[rule(7, 0, "$A$1"), rule(3, 0, "B2")].concat())
    );
    let xlsx = with_formats(data_of(&content), 1, "<dxf/>");
    let editor = changed(xlsx, "insert_rows", &json!(3_i32), 1);
    assert_eq!(values(&editor, DATA, "cfRule", "priority"), ["7", "3"]);
}

#[test]
fn an_element_of_two_rules_is_copied_whole() {
    let blanks = r#"<cfRule type="duplicateValues" dxfId="1" priority="2"/>"#;
    let content = format!(
        "<sheetData/>{}",
        format_of("B2:B10", &format!("{}{blanks}", rule(1, 0, "B1")))
    );
    let formats = "<dxf><font><b/></font></dxf><dxf><font><i/></font></dxf>";
    let xlsx = with_formats(data_of(&content), 2, formats);
    let editor = changed(xlsx, "insert_rows", &json!(6_i32), 1);
    assert_eq!(
        values(&editor, DATA, "cfRule", "type"),
        [
            "expression",
            "duplicateValues",
            "expression",
            "duplicateValues"
        ]
    );
    assert_eq!(
        values(&editor, DATA, "cfRule", "dxfId"),
        ["0", "1", "2", "3"]
    );
    assert_eq!(
        values(&editor, DATA, "cfRule", "priority"),
        ["1", "3", "2", "4"]
    );
    let copied = format!(r#"<dxfs count="4">{formats}{formats}</dxfs>"#);
    assert!(xml(&editor, STYLES).contains(&copied));
}

/// `Data` with a data bar tied to a rule of the extension list, `priority` that rule's own.
fn tied(priority: &str) -> Xlsx {
    let id = "{DA7ABA51-AAAA-BBBB-0001-000000000001}";
    let bar = format!(
        concat!(
            r#"<cfRule type="dataBar" priority="1"><dataBar><cfvo type="min"/><cfvo type="formula" val="B1"/><color rgb="FF638EC6"/></dataBar>"#,
            r#"<extLst><ext uri="{{B025F937-C7B1-47D3-B67F-A62EFF666E3E}}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:id>{0}</x14:id></ext></extLst></cfRule>"#,
        ),
        id
    );
    let partner = format!(
        concat!(
            r#"<x14:conditionalFormatting {0}><x14:cfRule type="dataBar" {1} id="{2}"><x14:dataBar minLength="0" maxLength="100">"#,
            r#"<x14:cfvo type="autoMin"/><x14:cfvo type="formula"><xm:f>B1</xm:f></x14:cfvo></x14:dataBar></x14:cfRule><xm:sqref>B2:B10</xm:sqref></x14:conditionalFormatting>"#,
        ),
        XM, priority, id
    );
    data_of(&format!(
        "<sheetData/>{}{EXTENSION}{partner}{EXTENSION_END}",
        format_of("B2:B10", &bar)
    ))
}

#[test]
fn a_tied_pair_is_copied_with_one_new_id() {
    let editor = changed(tied(""), "insert_rows", &json!(6_i32), 1);
    let ranges = ["B2:B6 B8:B11", "B7"];
    assert_eq!(
        values(&editor, DATA, "conditionalFormatting", "sqref"),
        ranges
    );
    assert_eq!(texts(&editor, DATA, "sqref"), ranges);
    assert_eq!(texts(&editor, DATA, "f"), ["B1", "B5"]);
    assert_eq!(values(&editor, DATA, "cfvo", "val"), ["B1", "B5"]);
    let ids = texts(&editor, DATA, "id");
    assert_eq!(values(&editor, DATA, "cfRule", "id"), ids);
    assert_eq!(ids[0], "{DA7ABA51-AAAA-BBBB-0001-000000000001}");
    assert_eq!(ids.len(), 2);
    assert!(ids[1] != ids[0] && ids[1].len() == ids[0].len(), "{ids:?}");
    assert_eq!(values(&editor, DATA, "cfRule", "priority"), ["1", "2"]);
}

#[test]
fn a_tied_pair_of_one_priority_keeps_one() {
    let editor = changed(tied(r#"priority="1""#), "insert_rows", &json!(6_i32), 1);
    assert_eq!(
        values(&editor, DATA, "cfRule", "priority"),
        ["1", "2", "1", "2"]
    );
}

#[test]
fn a_rule_of_the_extension_list_moves_with_what_it_reads() {
    let of = |text: &str| {
        let other = format!(
            concat!(
                r#"<sheetData/><extLst><ext uri="{{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main">"#,
                r#"<x14:dataValidations count="1" {}><x14:dataValidation type="list" allowBlank="1"><x14:formula1><xm:f>{}</xm:f></x14:formula1><xm:sqref>B2:B10</xm:sqref></x14:dataValidation></x14:dataValidations></ext></extLst>"#,
            ),
            XM, text
        );
        workbook_of(SpreadsheetKind::Workbook, "<sheetData/>", &other, "")
    };
    let whole = changed(of("Data!$A$2:$A$9"), "insert_rows", &json!(6_i32), 1);
    assert_eq!(texts(&whole, OTHER, "f"), ["Data!$A$2:$A$10"]);
    assert_eq!(texts(&whole, OTHER, "sqref"), ["B2:B10"]);

    let cut = changed(of("Data!A1"), "insert_rows", &json!(6_i32), 1);
    assert_eq!(texts(&cut, OTHER, "f"), ["Data!A1", "Data!A7"]);
    assert_eq!(texts(&cut, OTHER, "sqref"), ["B2:B6", "B7:B10"]);
    assert_eq!(values(&cut, OTHER, "dataValidations", "count"), ["2"]);
}

#[test]
fn a_rule_of_another_sheet_that_reads_no_moved_cell_stays() {
    let other = format!(
        "<sheetData/>{}",
        format_of("B2:B10", &rule(5, 0, "B9+Data!B1"))
    );
    let of = || {
        with_formats(
            workbook_of(SpreadsheetKind::Workbook, "<sheetData/>", &other, ""),
            1,
            "<dxf/>",
        )
    };
    let kept = changed(of(), "insert_rows", &json!(10_i32), 1);
    assert!(xml(&kept, OTHER).contains(&other));
    let cut = changed(of(), "insert_rows", &json!(6_i32), 1);
    assert_eq!(texts(&cut, OTHER, "formula"), ["B9+Data!B1", "B14+Data!B7"]);
    assert_eq!(values(&cut, OTHER, "cfRule", "priority"), ["1", "2"]);
}

#[test]
fn a_rule_whose_every_cell_is_deleted_goes() {
    let checks = || {
        data_of(&format!(
            r#"<sheetData/><dataValidations count="2">{}{}</dataValidations>"#,
            validation("B6", "B1"),
            validation("B8", "$A$1")
        ))
    };
    let left = changed(checks(), "delete_rows", &json!(6_i32), 1);
    assert_eq!(values(&left, DATA, "dataValidation", "sqref"), ["B7"]);
    assert_eq!(values(&left, DATA, "dataValidations", "count"), ["1"]);
    let none = changed(checks(), "delete_rows", &json!(6_i32), 3);
    assert!(!xml(&none, DATA).contains("dataValidation"));

    let pair = changed(tied(""), "delete_rows", &json!(2_i32), 9);
    let sheet = xml(&pair, DATA);
    assert!(
        !sheet.contains("conditionalFormatting") && !sheet.contains("extLst"),
        "{sheet}"
    );
}

#[test]
fn a_copy_of_a_validation_has_no_uid() {
    let id = "{00000000-0002-0000-0000-000000000000}";
    let check = validation("B2:B10", "B1").replacen(
        "<dataValidation ",
        &format!(r#"<dataValidation xr:uid="{id}" "#),
        1,
    );
    let sheet = format!(
        r#"<worksheet {NAMESPACES} xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="xr" xmlns:xr="http://schemas.microsoft.com/office/spreadsheetml/2014/revision"><sheetData/><dataValidations count="1">{check}</dataValidations></worksheet>"#
    );
    let mut xlsx = data_of("");
    xlsx.package_mut()
        .set_part_bytes(&part(DATA), worksheet::CONTENT_TYPE, sheet.as_bytes())
        .unwrap();
    let editor = changed(xlsx, "insert_rows", &json!(6_i32), 1);
    assert_eq!(values(&editor, DATA, "dataValidation", "sqref").len(), 2);
    assert_eq!(xml(&editor, DATA).matches("uid=").count(), 1);
}

#[test]
fn whole_columns_keep_the_form_they_are_written_in() {
    for range in ["B:B", "B1:B1048576"] {
        let editor = changed(
            both(range, "$A$1", "$A$1"),
            "insert_columns",
            &json!("A"),
            1,
        );
        let moved = range.replace('B', "C");
        assert_rules(&editor, &[&moved], &["$B$1"], &["$B$1"]);
    }
}

#[test]
fn a_rule_that_cannot_be_moved_is_refused() {
    let row: Value = json!(6_i32);
    let unread = "holds a formula that cannot be read";
    let own = refused(both("B2:B4 D1", "B9=", "1"), "insert_rows", &row, 1);
    assert!(own.starts_with(&format!("Data!B2:B4 D1 {unread}")), "{own}");

    let of = |range: &str, text: &str| {
        let other = format!(
            r#"<sheetData/><dataValidations count="1">{}</dataValidations>"#,
            validation(range, text)
        );
        workbook_of(SpreadsheetKind::Workbook, "<sheetData/>", &other, "")
    };
    let elsewhere = refused(of("C3", "B9="), "insert_rows", &row, 1);
    assert!(
        elsewhere.starts_with(&format!("Other!C3 {unread}")),
        "{elsewhere}"
    );
    assert_eq!(
        refused(of("C3", "SUM(Data:Other!B9)"), "insert_rows", &row, 1),
        "Other!C3 holds `Data:Other!B9`, which spans the changed sheet and others"
    );
}

#[test]
fn a_differential_format_the_workbook_has_not_is_not_copied() {
    let content = format!(
        "<sheetData/>{}",
        format_of(
            "B2:B10",
            r#"<cfRule type="expression" priority="1"><formula>B1</formula></cfRule>"#
        )
    );
    let editor = changed(data_of(&content), "insert_rows", &json!(6_i32), 1);
    assert_eq!(values(&editor, DATA, "cfRule", "priority"), ["1", "2"]);
    assert_eq!(attribute(&root(&editor, DATA), "", "dxfId"), None);
}

/// `Data` with three rules: one of priority 1 over `D2:D9` that reads the row above, and one of
/// priority 2 in each list over `A1:B2`, where the pivot table stands whose formats name the
/// priority `named`.
fn with_pivot_formats(named: u32) -> Xlsx {
    let extension = format!(
        r#"<x14:conditionalFormatting {XM}><x14:cfRule type="expression" priority="2" id="{{DA7ABA51-AAAA-BBBB-0001-000000000002}}"><xm:f>$A$1</xm:f></x14:cfRule><xm:sqref>A1:B2</xm:sqref></x14:conditionalFormatting>"#
    );
    let content = format!(
        "<sheetData/>{}{}{EXTENSION}{extension}{EXTENSION_END}",
        format_of("D2:D9", &rule(1, 0, "D1&gt;$B$4")),
        format_of("A1:B2", &rule(2, 0, "$A$1")),
    );
    let areas = r#"<pivotAreas count="1"><pivotArea type="all"/></pivotAreas>"#;
    let pivot = format!(
        concat!(
            r#"<pivotTableDefinition {0} name="P" cacheId="1" dataCaption="V"><location ref="A1:B2" firstHeaderRow="1" firstDataRow="1" firstDataCol="1"/>"#,
            r#"<conditionalFormats count="1"><conditionalFormat priority="{1}">{2}</conditionalFormat></conditionalFormats>"#,
            r#"<extLst><ext uri="{{962EF5D1-5CA2-4c93-8EF4-DBF5C05439D2}}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:pivotTableDefinition><x14:conditionalFormats count="1">"#,
            r#"<x14:conditionalFormat priority="{1}" id="{{DA7ABA51-AAAA-BBBB-0001-000000000002}}"/></x14:conditionalFormats></x14:pivotTableDefinition></ext></extLst></pivotTableDefinition>"#,
        ),
        NAMESPACES, named, areas
    );
    let rest = r#"<pivotCaches><pivotCache cacheId="1" r:id="rId4"/></pivotCaches>"#;
    let book = workbook_of(SpreadsheetKind::Workbook, &content, "<sheetData/>", rest);
    let kind = &pivot_table_cache_definition::RELATIONSHIP_TYPE;
    let cached = with_part(
        with_formats(book, 1, "<dxf/>"),
        (MAIN, CACHE),
        (pivot_table_cache_definition::CONTENT_TYPE, kind),
        &format!(
            r#"<pivotCacheDefinition {NAMESPACES}><cacheSource type="worksheet"><worksheetSource ref="A1:B3" sheet="Other"/></cacheSource><cacheFields count="0"/></pivotCacheDefinition>"#
        ),
    );
    let mut xlsx = with_part(
        cached,
        (DATA, PIVOT),
        (pivot_table::CONTENT_TYPE, &pivot_table::RELATIONSHIP_TYPE),
        &pivot,
    );
    relate(&mut xlsx, PIVOT, CACHE, kind);
    xlsx
}

#[test]
fn the_formats_of_a_pivot_table_name_the_rules_they_named() {
    let editor = changed(with_pivot_formats(2), "insert_rows", &json!(4_i32), 1);
    assert_eq!(
        values(&editor, DATA, "conditionalFormatting", "sqref"),
        ["D2:D4 D6:D10", "D5", "A1:B2"]
    );
    assert_eq!(
        values(&editor, DATA, "cfRule", "priority"),
        ["1", "2", "3", "4"]
    );
    assert_eq!(
        values(&editor, PIVOT, "conditionalFormat", "priority"),
        ["3", "4"]
    );
}

#[test]
fn a_pivot_table_whose_formats_keep_their_numbers_is_not_written() {
    for (named, line) in [(2, 20_i32), (1, 4_i32), (9, 4_i32)] {
        let before = with_pivot_formats(named);
        let bytes = before.package().part_bytes(&part(PIVOT)).unwrap();
        let mut opened =
            WorkbookEditor::open(before, Validator::new(OfficeVersion::Microsoft365), false);
        let batch = json!([{"op": "insert_rows", "sheet": "Data", "before": line, "count": 1_i32}]);
        let applied = run(&mut opened, &batch, false).unwrap();
        assert_eq!(xml(&opened, PIVOT).as_bytes(), bytes, "{named}");
        assert!(applied.changed.iter().all(|at| at.part.as_str() != PIVOT));
    }
}
