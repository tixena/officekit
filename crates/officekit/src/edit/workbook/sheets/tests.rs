#![cfg(feature = "transitional")]

use officekit_xml::name::OfficeVersion;
#[cfg(feature = "strict")]
use officekit_xml::packaging::package::OpenOptions;
use officekit_xml::packaging::relationship::RelationshipType;
use serde_json::{Value, json};

use crate::edit::text::child_text;
use crate::edit::tree::{attribute, locations};
use crate::edit::workbook::tests::{
    DATA, MAIN, NAMESPACES, editor, formula, has_chain, part, put, refusal, relate, root, run,
    with_chain, xml,
};
use crate::edit::workbook::{WorkbookEditor, WorkbookOperation};
use crate::edit::{Applied, EditError};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::{
    chart, connections, control_properties, drawings, extended_file_properties,
    pivot_table_cache_definition, slicer_cache, spreadsheet_comments, table_definition,
    vml_drawing, volatile_dependencies, worksheet,
};
use crate::validation::validator::Validator;
use crate::xlsx::Xlsx;

const CHART: &str = "/xl/charts/chart1.xml";
const COMMENTS: &str = "/xl/comments1.xml";
const CONNECTIONS: &str = "/xl/connections.xml";
const CONTROL: &str = "/xl/ctrlProps/ctrlProp1.xml";
const DRAWING: &str = "/xl/drawings/drawing1.xml";
const EXTRA: &str = "/xl/worksheets/sheet4.xml";
const IMAGE: &str = "/xl/media/image1.png";
const NOTES: &str = "/xl/worksheets/sheet3.xml";
const OTHER_DRAWING: &str = "/xl/drawings/drawing2.xml";
const SUMMARY: &str = "/xl/worksheets/sheet2.xml";
const TABLE: &str = "/xl/tables/table1.xml";
const VML: &str = "/xl/drawings/vmlDrawing1.vml";

const EMPTY: &str = "<sheetData/>";

/// The names of the workbook: one scoped to Summary, and one to a cell of Data.
const DEFINED: &str = r#"<definedNames><definedName name="Rate" localSheetId="1">Summary!$A$2</definedName><definedName name="Total">Data!$D$5</definedName></definedNames>"#;

/// The cells of Data, whose table is at A1:C4.
const DATA_ROWS: &str = concat!(
    r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Item</t></is></c><c r="B1" t="inlineStr"><is><t>Qty</t></is></c><c r="C1" t="inlineStr"><is><t>Total</t></is></c></row>"#,
    r#"<row r="2"><c r="C2"><v>1</v></c><c r="D2"><v>2</v></c></row></sheetData>"#,
    r#"<tableParts count="1"><tablePart r:id="rId1"/></tableParts>"#,
);

/// The cells of Summary, which name Data twice.
const SUMMARY_ROWS: &str = r#"<sheetData><row r="1"><c r="A1"><f>SUM(Data!D2:D4)</f><v>2</v></c><c r="B1"><f>Data!$C$3</f><v>0</v></c><c r="C1"><f>Rate*2</f><v>0</v></c></row></sheetData>"#;

/// `xlsx` with the part `name`, whose XML is `content`, related from `source`.
fn with_part(
    mut xlsx: Xlsx,
    (source, name): (&str, &str),
    (content_type, kind): (&str, &RelationshipType),
    content: &str,
) -> Xlsx {
    xlsx.package_mut()
        .set_part_bytes(&part(name), content_type, content.as_bytes())
        .unwrap();
    relate(&mut xlsx, source, name, kind);
    xlsx
}

/// A workbook with the sheets `sheets`, each a name, its other attributes and its content, the
/// workbook views `views`, and `rest` after the sheet list.
fn book_of(sheets: &[(&str, &str, &str)], views: &str, rest: &str) -> Xlsx {
    let mut xlsx = Xlsx::new(SpreadsheetKind::Workbook).unwrap();
    let mut listed = Vec::new();
    for (number, (name, attributes, content)) in (1_u32..).zip(sheets) {
        let sheet = format!("/xl/worksheets/sheet{number}.xml");
        put(
            &mut xlsx,
            &sheet,
            worksheet::CONTENT_TYPE,
            "worksheet",
            content,
        );
        if number > 1 {
            relate(&mut xlsx, MAIN, &sheet, &worksheet::RELATIONSHIP_TYPE);
        }
        listed.push(format!(
            r#"<sheet name="{name}" sheetId="{number}"{attributes} r:id="rId{number}"/>"#
        ));
    }
    put(
        &mut xlsx,
        MAIN,
        SpreadsheetKind::Workbook.main_content_type(),
        "workbook",
        &format!("{views}<sheets>{}</sheets>{rest}", listed.concat()),
    );
    xlsx
}

fn active(tab: u32) -> String {
    format!(r#"<bookViews><workbookView activeTab="{tab}"/></bookViews>"#)
}

fn with_table(xlsx: Xlsx) -> Xlsx {
    with_part(
        xlsx,
        (DATA, TABLE),
        (
            table_definition::CONTENT_TYPE,
            &table_definition::RELATIONSHIP_TYPE,
        ),
        &format!(
            r#"<table {NAMESPACES} id="1" name="Sales" displayName="Sales" ref="A1:C4"><autoFilter ref="A1:C4"/><tableColumns count="3"><tableColumn id="1" name="Item"/><tableColumn id="2" name="Qty"/><tableColumn id="3" name="Total"><calculatedColumnFormula>Data!$D$2</calculatedColumnFormula></tableColumn></tableColumns></table>"#
        ),
    )
}

/// The workbook with `summary`, `notes` and `extra` on its sheets, and `names` after them.
fn book_with(summary: &str, notes: &str, extra: &str, names: &str) -> Xlsx {
    with_table(book_of(
        &[
            ("Data", "", DATA_ROWS),
            ("Summary", "", summary),
            ("Notes", "", notes),
            ("Extra", "", extra),
        ],
        &active(1),
        names,
    ))
}

/// Data, Summary, which is active, Notes and Extra, with the names Rate and Total.
fn book() -> Xlsx {
    book_with(SUMMARY_ROWS, EMPTY, EMPTY, DEFINED)
}

/// A sheet whose cell A1 holds the formula `text`.
fn formula_sheet(text: &str) -> String {
    format!(r#"<sheetData><row r="1"><c r="A1"><f>{text}</f><v>0</v></c></row></sheetData>"#)
}

fn apply(editor: &mut WorkbookEditor, operation: &Value) -> Applied {
    let applied = run(editor, &json!([operation]), false).unwrap();
    assert_eq!(editor.findings(), []);
    applied
}

/// `xlsx`, which has no finding, after `operation`.
fn applied(xlsx: Xlsx, operation: &Value) -> WorkbookEditor {
    let mut opened = editor(xlsx);
    apply(&mut opened, operation);
    opened
}

/// The editor over `xlsx`, whatever the validator says of it.
fn as_it_is(xlsx: Xlsx) -> WorkbookEditor {
    WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false)
}

fn delete(sheet: &str) -> Value {
    json!({"op": "delete_sheet", "sheet": sheet})
}

fn rename(sheet: &str, name: &str) -> Value {
    json!({"op": "rename_sheet", "sheet": sheet, "name": name})
}

fn refused(xlsx: Xlsx, operation: &Value) -> String {
    refusal(&mut as_it_is(xlsx), operation)
}

fn copy(xlsx: &Xlsx) -> Xlsx {
    Xlsx::from_package(xlsx.package().duplicate().unwrap(), xlsx.options()).unwrap()
}

/// The values of the attribute `name` of the elements `local` of the part `of`, in order.
fn values(editor: &WorkbookEditor, of: &str, local: &str, name: &str) -> Vec<String> {
    locations(&root(editor, of))
        .into_iter()
        .filter(|(_, element)| &*element.name.local == local)
        .filter_map(|(_, element)| attribute(element, "", name).map(str::to_owned))
        .collect()
}

/// The texts of the elements `local` of the part `of`.
fn texts(editor: &WorkbookEditor, of: &str, local: &str) -> Vec<String> {
    locations(&root(editor, of))
        .into_iter()
        .filter(|(_, element)| &*element.name.local == local)
        .map(|(_, element)| child_text(element))
        .collect()
}

fn names(editor: &WorkbookEditor) -> Vec<String> {
    values(editor, MAIN, "sheet", "name")
}

/// The place the name Rate is scoped to, and the active tab.
fn places(editor: &WorkbookEditor) -> [String; 2] {
    [
        ("definedName", "localSheetId"),
        ("workbookView", "activeTab"),
    ]
    .map(|(local, name)| values(editor, MAIN, local, name).concat())
}

fn holds(editor: &WorkbookEditor, name: &str) -> bool {
    editor.xlsx().package().contains(&part(name))
}

#[test]
fn an_added_sheet_goes_after_the_one_named() {
    let mut editor = editor(book());
    let changed = apply(
        &mut editor,
        &json!({"op": "add_sheet", "name": "Sheet1", "after": "data"}),
    )
    .changed;
    assert_eq!(changed.len(), 1);
    assert_eq!(
        changed[0].to_string(),
        format!("{MAIN} /workbook[1]/sheets[1]/sheet[2]")
    );
    assert_eq!(
        names(&editor),
        ["Data", "Sheet1", "Summary", "Notes", "Extra"]
    );
    assert_eq!(
        values(&editor, MAIN, "sheet", "sheetId"),
        ["1", "5", "2", "3", "4"]
    );
    assert_eq!(places(&editor), ["2", "2"]);
    let sheet = xml(&editor, "/xl/worksheets/sheet5.xml");
    assert!(
        sheet.ends_with(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#
        ),
        "{sheet}"
    );
    assert_eq!(
        editor.xlsx().sheets().unwrap()[1].part,
        part("/xl/worksheets/sheet5.xml")
    );
}

#[test]
fn a_sheet_added_after_none_is_first() {
    for operation in [
        json!({"op": "add_sheet", "name": "Cover"}),
        json!({"op": "add_sheet", "name": "Cover", "after": null}),
    ] {
        let editor = applied(book(), &operation);
        assert_eq!(names(&editor)[0], "Cover");
        assert_eq!(places(&editor), ["2", "2"]);
    }
}

#[test]
fn a_batch_adds_a_sheet_writes_it_and_renames_another() {
    let mut editor = editor(book());
    let batch = json!([
        {"op": "add_sheet", "name": "Q1 sales", "after": "Data"},
        {"op": "set_cells", "at": "'Q1 sales'!A1", "values": [["Region", "Total"]]},
        {"op": "rename_sheet", "sheet": "Data", "name": "Sales 2026"},
    ]);
    run(&mut editor, &batch, false).unwrap();
    assert_eq!(editor.findings(), []);
    let main = xml(&editor, MAIN);
    assert!(
        main.contains(concat!(
            r#"<bookViews><workbookView activeTab="2"/></bookViews><sheets>"#,
            r#"<sheet name="Sales 2026" sheetId="1" r:id="rId1"/><sheet name="Q1 sales" sheetId="5" r:id="rId5"/>"#,
            r#"<sheet name="Summary" sheetId="2" r:id="rId2"/><sheet name="Notes" sheetId="3" r:id="rId3"/>"#,
            r#"<sheet name="Extra" sheetId="4" r:id="rId4"/></sheets>"#,
            r#"<definedNames><definedName name="Rate" localSheetId="2">Summary!$A$2</definedName>"#,
            r#"<definedName name="Total">'Sales 2026'!$D$5</definedName></definedNames>"#,
        )),
        "{main}"
    );
}

#[test]
fn a_renamed_sheet_is_renamed_in_the_names() {
    let mut editor = editor(book());
    let changed = apply(&mut editor, &rename("Summary", "Resumen")).changed;
    assert_eq!(changed.len(), 1);
    assert_eq!(
        texts(&editor, MAIN, "definedName"),
        ["Resumen!$A$2", "Data!$D$5"]
    );
    apply(&mut editor, &rename("Resumen", "RESUMEN"));
    assert_eq!(names(&editor)[1], "RESUMEN");
    assert_eq!(texts(&editor, MAIN, "definedName")[0], "RESUMEN!$A$2");
}

#[test]
fn a_new_name_is_quoted_where_it_needs_quotes() {
    for (name, written) in [
        ("Sales 2026", "'Sales 2026'"),
        ("Q1", "'Q1'"),
        ("41MM", "'41MM'"),
        ("O'Hara", "'O''Hara'"),
        ("Ventas", "Ventas"),
    ] {
        let editor = applied(book(), &rename("Data", name));
        assert_eq!(
            texts(&editor, SUMMARY, "f"),
            [
                format!("SUM({written}!D2:D4)"),
                format!("{written}!$C$3"),
                "Rate*2".to_owned()
            ]
        );
        assert_eq!(
            texts(&editor, MAIN, "definedName")[1],
            format!("{written}!$D$5")
        );
        assert_eq!(
            texts(&editor, TABLE, "calculatedColumnFormula"),
            [format!("{written}!$D$2")]
        );
        assert_eq!(values(&editor, TABLE, "table", "displayName"), ["Sales"]);
    }
}

#[test]
fn every_form_of_a_reference_takes_the_new_name() {
    for (text, written) in [
        ("SUM(Data:Notes!A1)", "SUM('Data:My sheet'!A1)"),
        ("Notes!Local+1", "'My sheet'!Local+1"),
        ("[1]Notes!A1", "[1]Notes!A1"),
        (
            "sum( notes!A1 , 2 )&amp;\"Notes!A1\"",
            "sum( 'My sheet'!A1 , 2 )&\"Notes!A1\"",
        ),
    ] {
        let xlsx = book_with(SUMMARY_ROWS, EMPTY, &formula_sheet(text), DEFINED);
        let mut opened = as_it_is(xlsx);
        run(&mut opened, &json!([rename("Notes", "My sheet")]), false).unwrap();
        assert_eq!(formula(&opened, EXTRA, "A1").as_deref(), Some(written));
    }
}

#[test]
fn a_moved_sheet_keeps_what_the_places_name() {
    let mut editor = editor(book());
    let changed = apply(&mut editor, &json!({"op": "move_sheet", "sheet": "Extra"})).changed;
    assert_eq!(
        changed[0].to_string(),
        format!("{MAIN} /workbook[1]/sheets[1]/sheet[1]")
    );
    assert_eq!(names(&editor), ["Extra", "Data", "Summary", "Notes"]);
    assert_eq!(places(&editor), ["2", "2"]);
    for (sheet, after, order, place) in [
        (
            "Summary",
            "Notes",
            ["Extra", "Data", "Notes", "Summary"],
            "3",
        ),
        (
            "Summary",
            "Summary",
            ["Extra", "Data", "Notes", "Summary"],
            "3",
        ),
        ("Extra", "Data", ["Data", "Extra", "Notes", "Summary"], "3"),
        (
            "Summary",
            "Data",
            ["Data", "Summary", "Extra", "Notes"],
            "1",
        ),
    ] {
        let operation = json!({"op": "move_sheet", "sheet": sheet, "after": after});
        apply(&mut editor, &operation);
        assert_eq!(names(&editor), order);
        assert_eq!(places(&editor), [place, place]);
    }
}

/// `xlsx`, whose sheet Notes has a note and a drawing.
fn with_note(mut xlsx: Xlsx) -> Xlsx {
    xlsx = with_part(
        xlsx,
        (NOTES, VML),
        (vml_drawing::CONTENT_TYPE, &vml_drawing::RELATIONSHIP_TYPE),
        r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><v:shape id="_x0000_s1025" type="#_x0000_t202"><x:ClientData ObjectType="Note"><x:Row>0</x:Row><x:Column>0</x:Column></x:ClientData></v:shape></xml>"##,
    );
    xlsx = with_part(
        xlsx,
        (NOTES, COMMENTS),
        (
            spreadsheet_comments::CONTENT_TYPE,
            &spreadsheet_comments::RELATIONSHIP_TYPE,
        ),
        &format!(
            r#"<comments {NAMESPACES}><authors><author>Reviewer</author></authors><commentList><comment ref="A1" authorId="0"><text><t>Check</t></text></comment></commentList></comments>"#
        ),
    );
    with_drawing(xlsx, NOTES, DRAWING, "")
}

/// `xlsx`, whose sheet `sheet` relates the drawing `drawing` that holds `anchors`.
fn with_drawing(xlsx: Xlsx, sheet: &str, drawing: &str, anchors: &str) -> Xlsx {
    with_part(
        xlsx,
        (sheet, drawing),
        (drawings::CONTENT_TYPE, &drawings::RELATIONSHIP_TYPE),
        &format!(
            r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{anchors}</xdr:wsDr>"#
        ),
    )
}

/// `xlsx`, whose drawing relates `targets` as hyperlinks.
fn with_links(mut xlsx: Xlsx, targets: &[&str]) -> Xlsx {
    let kind = RelationshipType::HYPERLINK.transitional;
    let relationships: Vec<String> = (1_u32..)
        .zip(targets)
        .map(|(id, target)| {
            format!(
                r#"<Relationship Id="rId{id}" Type="{kind}" Target="{target}" TargetMode="External"/>"#
            )
        })
        .collect();
    let content = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#,
        relationships.concat()
    );
    xlsx.package_mut()
        .set_part_bytes(
            &part(&part(DRAWING).relationships_part()),
            "application/vnd.openxmlformats-package.relationships+xml",
            content.as_bytes(),
        )
        .unwrap();
    xlsx
}

/// A shape anchored at a point, with `attributes`.
fn shape(attributes: &str) -> String {
    format!(
        r#"<xdr:absoluteAnchor><xdr:pos x="0" y="0"/><xdr:ext cx="9" cy="9"/><xdr:sp macro=""{attributes}><xdr:nvSpPr><xdr:cNvPr id="2" name="Box"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp><xdr:clientData/></xdr:absoluteAnchor>"#
    )
}

#[test]
fn a_deleted_sheet_takes_its_parts() {
    let notes = r#"<sheetData/><drawing r:id="rId3"/><legacyDrawing r:id="rId1"/>"#;
    let xlsx = with_note(with_chain(
        book_with(SUMMARY_ROWS, notes, EMPTY, DEFINED),
        "A1",
    ));
    let mut opened = as_it_is(xlsx);
    assert!(has_chain(&opened));
    let changed = run(&mut opened, &json!([delete("Notes")]), false)
        .unwrap()
        .changed;
    assert_eq!(changed, []);
    assert_eq!(names(&opened), ["Data", "Summary", "Extra"]);
    for gone in [NOTES, COMMENTS, VML, DRAWING] {
        assert!(!holds(&opened, gone), "{gone}");
    }
    let related = opened
        .xlsx()
        .package()
        .related_by_type(Some(&part(MAIN)), &worksheet::RELATIONSHIP_TYPE)
        .unwrap();
    assert_eq!(related.len(), 3);
    assert_eq!(places(&opened), ["1", "1"]);
    assert!(!has_chain(&opened));
}

#[test]
fn a_part_another_sheet_relates_stays() {
    let drawn = r#"<sheetData/><drawing r:id="rId1"/>"#;
    let mut xlsx = book_with(SUMMARY_ROWS, drawn, drawn, DEFINED);
    xlsx = with_drawing(xlsx, NOTES, DRAWING, "");
    xlsx = with_drawing(xlsx, EXTRA, OTHER_DRAWING, "");
    xlsx.package_mut()
        .set_part_bytes(&part(IMAGE), "image/png", b"\x89PNG\r\n\x1a\n")
        .unwrap();
    for drawing in [DRAWING, OTHER_DRAWING] {
        relate(&mut xlsx, drawing, IMAGE, &RelationshipType::IMAGE);
    }
    let mut opened = as_it_is(xlsx);
    run(&mut opened, &json!([delete("Notes")]), false).unwrap();
    assert!(!holds(&opened, DRAWING));
    assert!(holds(&opened, IMAGE));
    run(&mut opened, &json!([delete("Extra")]), false).unwrap();
    assert!(!holds(&opened, IMAGE));
}

#[test]
fn a_sheet_named_elsewhere_is_not_deleted() {
    let reason = "the sheet `Data` or a table of it is named elsewhere";
    let cell =
        |number: u32| format!("{SUMMARY} /worksheet[1]/sheetData[1]/row[1]/c[{number}]/f[1]");
    assert_eq!(
        refusal(&mut editor(book()), &delete("Data")),
        format!(
            "{reason}: {MAIN} /workbook[1]/definedNames[1]/definedName[2], {}, {}",
            cell(1),
            cell(2)
        )
    );
}

#[test]
fn a_table_read_by_its_name_keeps_its_sheet() {
    for (text, is_reading) in [
        ("SUM(Sales[Total])", true),
        ("ROWS(sales)", true),
        ("-SUM(1,{1,2},(Sales[Qty]))%", true),
        ("SUM(Other[Total])", false),
        ("LEN(\"Sales\")", false),
    ] {
        let mut opened = as_it_is(book_with(&formula_sheet(text), EMPTY, EMPTY, ""));
        if is_reading {
            assert_eq!(
                refusal(&mut opened, &delete("Data")),
                format!(
                    "the sheet `Data` or a table of it is named elsewhere: {SUMMARY} \
                     /worksheet[1]/sheetData[1]/row[1]/c[1]/f[1]"
                )
            );
        } else {
            run(&mut opened, &json!([delete("Data")]), false).unwrap();
            assert!(!holds(&opened, TABLE));
        }
    }
}

#[test]
fn the_last_visible_sheet_is_not_deleted() {
    let hidden = r#" state="hidden""#;
    let xlsx = book_of(
        &[
            ("Data", hidden, EMPTY),
            ("Notes", "", EMPTY),
            ("Extra", r#" state="veryHidden""#, EMPTY),
        ],
        &active(1),
        "",
    );
    assert_eq!(
        refused(copy(&xlsx), &delete("Notes")),
        "Notes is the last visible sheet, and a workbook shows one"
    );
    assert_eq!(names(&applied(xlsx, &delete("Data"))), ["Notes", "Extra"]);
}

#[test]
fn a_name_no_sheet_can_take_is_refused() {
    let long = "x".repeat(32);
    let length = "a sheet's name has 1 to 31 characters";
    let characters = r"a sheet's name holds none of \ / ? * [ ] :";
    let quotes = "a sheet's name does not start or end with '";
    for (name, rule) in [
        (long.as_str(), length),
        ("", length),
        ("a/b", characters),
        (r"a\b", characters),
        ("a:b", characters),
        ("'a", quotes),
        ("a'", quotes),
        ("SUMMARY", "another sheet has this name"),
    ] {
        let expected = format!("not an operation: `{name}`: {rule}");
        let add = json!({"op": "add_sheet", "name": name});
        assert_eq!(refused(book(), &add), expected);
        assert_eq!(refused(book(), &rename("Data", name)), expected);
    }
    let longest = "x".repeat(31);
    assert_eq!(
        names(&applied(book(), &rename("Data", &longest)))[0],
        longest
    );
}

#[test]
fn a_sheet_the_workbook_does_not_have_is_refused() {
    let expected = "no worksheet is called `Nope`; the workbook has Data, Summary, Notes, Extra";
    for operation in [
        delete("Nope"),
        rename("Nope", "New"),
        json!({"op": "move_sheet", "sheet": "Nope"}),
        json!({"op": "move_sheet", "sheet": "Data", "after": "Nope"}),
        json!({"op": "add_sheet", "name": "New", "after": "Nope"}),
    ] {
        assert_eq!(refused(book(), &operation), expected);
    }
}

#[test]
fn a_sheet_changed_and_then_deleted_leaves_no_address() {
    let mut editor = editor(book());
    let batch = json!([
        {"op": "set_cells", "at": "Notes!A1", "values": [[1_i32]]},
        delete("Notes"),
    ]);
    assert_eq!(run(&mut editor, &batch, false).unwrap().changed, []);
    assert!(!holds(&editor, NOTES));
}

/// The workbook with a chart on Notes that reads `text`.
fn with_chart(text: &str) -> Xlsx {
    let notes = r#"<sheetData/><drawing r:id="rId1"/>"#;
    let xlsx = with_drawing(book_with(EMPTY, notes, EMPTY, ""), NOTES, DRAWING, "");
    with_part(
        xlsx,
        (DRAWING, CHART),
        (chart::CONTENT_TYPE, &chart::RELATIONSHIP_TYPE),
        &format!(
            r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:f>{text}</c:f></c:numRef></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:barChart></c:plotArea></c:chart></c:chartSpace>"#
        ),
    )
}

#[test]
fn a_sheet_a_chart_reads_is_refused() {
    let of_data = with_chart("Data!$A$1:$A$3");
    let renamed = refused(copy(&of_data), &rename("Data", "New"));
    let start = format!("a chart or a pivot cache reads the sheet `Data`: {CHART} /c:chartSpace");
    assert!(renamed.starts_with(&start), "{renamed}");
    assert!(refused(copy(&of_data), &delete("Data")).contains(CHART));

    let mut opened = as_it_is(of_data);
    run(&mut opened, &json!([rename("Notes", "New")]), false).unwrap();
    // A chart goes with its own sheet, whatever it reads.
    let mut own = as_it_is(with_chart("Notes!$A$1:$A$3"));
    run(&mut own, &json!([delete("Notes")]), false).unwrap();
    assert!(!holds(&own, CHART));
}

#[test]
fn the_source_of_a_pivot_cache_is_refused() {
    let cache = "/xl/pivotCache/pivotCacheDefinition1.xml";
    let with_source = |source: &str| {
        with_part(
            book_with(EMPTY, EMPTY, EMPTY, ""),
            (MAIN, cache),
            (
                pivot_table_cache_definition::CONTENT_TYPE,
                &pivot_table_cache_definition::RELATIONSHIP_TYPE,
            ),
            &format!(
                r#"<pivotCacheDefinition {NAMESPACES}><cacheSource type="worksheet"><worksheetSource {source}/></cacheSource><cacheFields count="0"/></pivotCacheDefinition>"#
            ),
        )
    };
    let place = format!(": {cache} /pivotCacheDefinition[1]/cacheSource[1]/worksheetSource[1]");
    let by_sheet = || with_source(r#"ref="A1:C4" sheet="Data""#);
    assert_eq!(
        refused(by_sheet(), &rename("Data", "New")),
        format!("a chart or a pivot cache reads the sheet `Data`{place}")
    );
    let deleted = format!("the sheet `Data` or a table of it is named elsewhere{place}");
    assert_eq!(refused(by_sheet(), &delete("Data")), deleted);
    let by_table = || with_source(r#"name="Sales""#);
    assert_eq!(refused(by_table(), &delete("Data")), deleted);
    let mut opened = as_it_is(by_table());
    run(&mut opened, &json!([rename("Data", "New")]), false).unwrap();
}

#[test]
fn a_part_that_lists_the_sheet_by_its_id_keeps_it() {
    let volatile = "/xl/volatileDependencies.xml";
    let slicers = "/xl/slicerCaches/slicerCache1.xml";
    let empty = || book_with(EMPTY, EMPTY, EMPTY, "");
    let listing = with_part(
        empty(),
        (MAIN, volatile),
        (
            volatile_dependencies::CONTENT_TYPE,
            &volatile_dependencies::RELATIONSHIP_TYPE,
        ),
        &format!(
            r#"<volTypes {NAMESPACES}><volType type="realTimeData"><main first="feed"><tp><v>0</v><stp/><tr r="A1" s="1"/></tp></main></volType></volTypes>"#
        ),
    );
    let sliced = |content: &str| {
        with_part(
            empty(),
            (MAIN, slicers),
            (slicer_cache::CONTENT_TYPE, &slicer_cache::RELATIONSHIP_TYPE),
            &format!(
                r#"<slicerCacheDefinition xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main" name="Slicer" sourceName="Item">{content}</slicerCacheDefinition>"#
            ),
        )
    };
    let of_table = sliced(
        r#"<extLst><x:ext uri="{2F2917AC-EB37-4324-AD4E-5DD8C200BD13}"><x15:tableSlicerCache xmlns:x15="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main" tableId="1" column="1"/></x:ext></extLst>"#,
    );
    let of_pivot = sliced(r#"<pivotTables><pivotTable tabId="1" name="Pivot"/></pivotTables>"#);
    for (xlsx, name) in [
        (listing, volatile),
        (of_table, slicers),
        (of_pivot, slicers),
    ] {
        let refused_with = refused(copy(&xlsx), &delete("Data"));
        assert!(refused_with.contains(name), "{refused_with}");
        let mut opened = as_it_is(xlsx);
        run(&mut opened, &json!([delete("Notes")]), false).unwrap();
        run(&mut opened, &json!([rename("Data", "New")]), false).unwrap();
    }
}

#[test]
fn every_other_place_takes_the_new_name() {
    let extra = concat!(
        r#"<sheetData/><dataConsolidate><dataRefs count="1"><dataRef ref="A1:B2" sheet="Data"/></dataRefs></dataConsolidate>"#,
        r#"<conditionalFormatting sqref="A1"><cfRule type="expression" priority="1"><formula>Data!$A$1&gt;1</formula></cfRule>"#,
        r#"<cfRule type="iconSet" priority="2"><iconSet><cfvo type="percent" val="0"/><cfvo type="formula" val="Data!$A$1"/><cfvo type="percent" val="67"/></iconSet></cfRule></conditionalFormatting>"#,
        r#"<dataValidations count="1"><dataValidation type="list" sqref="B1"><formula1>Data!$A$1:$A$3</formula1><formula2>Data!$B$1</formula2></dataValidation></dataValidations>"#,
        r#"<hyperlinks><hyperlink ref="A1" location="Data!A1"/><hyperlink ref="A2" location="see: here"/><hyperlink ref="A3" r:id="rId9" location="Data!A1"/></hyperlinks>"#,
        r#"<drawing r:id="rId1"/>"#,
        r#"<extLst><ext uri="{05C60535-1F16-4fd2-B633-F4F36F0B64E0}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:sparklineGroups xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:sparklineGroup><x14:sparklines><x14:sparkline><xm:f>Data!A1:A3</xm:f><xm:sqref>C1</xm:sqref></x14:sparkline></x14:sparklines></x14:sparklineGroup></x14:sparklineGroups></ext></extLst>"#,
    );
    let mut xlsx = with_drawing(
        book_with(EMPTY, EMPTY, extra, ""),
        EXTRA,
        DRAWING,
        &shape(r#" textlink="Data!$A$1""#),
    );
    let links = part(DRAWING).relationships_part();
    xlsx = with_links(
        xlsx,
        &["#Data!A1", "#Other!A1", "https://example.com/#Data!A1"],
    );
    xlsx = with_part(
        xlsx,
        (EXTRA, CONTROL),
        (
            control_properties::CONTENT_TYPE,
            &control_properties::RELATIONSHIP_TYPE,
        ),
        r#"<formControlPr xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" objectType="Drop" fmlaLink="Data!$A$1" fmlaRange="$B$1:$B$3"/>"#,
    );
    xlsx = with_part(
        xlsx,
        (EXTRA, VML),
        (vml_drawing::CONTENT_TYPE, &vml_drawing::RELATIONSHIP_TYPE),
        r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:x="urn:schemas-microsoft-com:office:excel"><v:shape id="a"><x:ClientData ObjectType="Drop"><x:FmlaLink>Data!$A$1</x:FmlaLink></x:ClientData></v:shape></xml>"#,
    );
    xlsx = with_part(
        xlsx,
        (MAIN, CONNECTIONS),
        (connections::CONTENT_TYPE, &connections::RELATIONSHIP_TYPE),
        &format!(
            r#"<connections {NAMESPACES}><connection id="1" name="Query" type="1" refreshedVersion="6"><dbPr connection="DSN=Sales" command="SELECT 1"/><parameters count="1"><parameter name="Region" parameterType="cell" cell="Data!$A$1"/></parameters></connection></connections>"#
        ),
    );
    let refused_with = refused(copy(&xlsx), &delete("Data"));
    for name in [EXTRA, DRAWING, links.as_str(), CONTROL, VML, CONNECTIONS] {
        assert!(refused_with.contains(&format!("{name} /")), "{name}");
    }

    let mut opened = as_it_is(xlsx);
    run(&mut opened, &json!([rename("Data", "My data")]), false).unwrap();
    let new = "'My data'!$A$1";
    assert_eq!(values(&opened, EXTRA, "dataRef", "sheet"), ["My data"]);
    assert_eq!(texts(&opened, EXTRA, "formula"), [format!("{new}>1")]);
    assert_eq!(values(&opened, EXTRA, "cfvo", "val"), ["0", new, "67"]);
    assert_eq!(texts(&opened, EXTRA, "formula1"), [format!("{new}:$A$3")]);
    assert_eq!(texts(&opened, EXTRA, "formula2"), ["'My data'!$B$1"]);
    assert_eq!(
        values(&opened, EXTRA, "hyperlink", "location"),
        ["'My data'!A1", "see: here", "Data!A1"]
    );
    assert_eq!(texts(&opened, EXTRA, "f"), ["'My data'!A1:A3"]);
    assert_eq!(values(&opened, DRAWING, "sp", "textlink"), [new]);
    assert_eq!(
        values(&opened, &links, "Relationship", "Target"),
        ["#'My data'!A1", "#Other!A1", "https://example.com/#Data!A1"]
    );
    assert_eq!(values(&opened, CONTROL, "formControlPr", "fmlaLink"), [new]);
    assert_eq!(texts(&opened, VML, "FmlaLink"), [new]);
    assert_eq!(values(&opened, CONNECTIONS, "parameter", "cell"), [new]);
}

#[test]
fn the_link_of_a_shape_keeps_how_its_spaces_are_written() {
    for (target, written) in [
        ("#'My%20notes'!A1", "#'All%20of%20it'!A1"),
        ("#'My notes'!A1", "#'All of it'!A1"),
        ("#'My%20data'!A1", "#'My%20data'!A1"),
    ] {
        let drawn = r#"<sheetData/><drawing r:id="rId1"/>"#;
        let sheets = [("My notes", "", EMPTY), ("Extra", "", drawn)];
        let xlsx = with_drawing(book_of(&sheets, "", ""), SUMMARY, DRAWING, &shape(""));
        let mut opened = as_it_is(with_links(xlsx, &[target]));
        let batch = json!([rename("My notes", "All of it")]);
        run(&mut opened, &batch, false).unwrap();
        let links = part(DRAWING).relationships_part();
        assert_eq!(values(&opened, &links, "Relationship", "Target"), [written]);
    }
}

#[test]
fn a_formula_that_cannot_be_read_refuses() {
    let place = format!("{EXTRA} /worksheet[1]/sheetData[1]/row[1]/c[1]/f[1]");
    for (sheet, operation) in [("Data", rename("Data", "New")), ("Notes", delete("Notes"))] {
        let xlsx = book_with(SUMMARY_ROWS, EMPTY, &formula_sheet("SUM(A1#)"), DEFINED);
        assert_eq!(
            refused(xlsx, &operation),
            format!("a formula that cannot be read may name the sheet `{sheet}`: {place}")
        );
    }
    // The formula goes with its own sheet.
    let xlsx = book_with(SUMMARY_ROWS, EMPTY, &formula_sheet("SUM(A1#)"), DEFINED);
    let mut opened = as_it_is(xlsx);
    run(&mut opened, &json!([delete("Extra")]), false).unwrap();
}

#[test]
fn a_link_that_cannot_be_read_refuses_when_it_holds_the_name() {
    for name in ["My notes", "Item #1"] {
        let extra = format!(
            r#"<sheetData/><hyperlinks><hyperlink ref="A1" location="{name}!A1"/></hyperlinks>"#
        );
        let xlsx = book_of(&[(name, "", EMPTY), ("Extra", "", &extra)], &active(1), "");
        let expected = format!(
            "a formula that cannot be read may name the sheet `{name}`: {SUMMARY} \
             /worksheet[1]/hyperlinks[1]/hyperlink[1]"
        );
        assert_eq!(refused(copy(&xlsx), &rename(name, "New")), expected);
        assert_eq!(refused(xlsx, &delete(name)), expected);
    }
}

#[test]
fn the_deleted_active_sheet_gives_way_to_the_next_visible_one() {
    let notes =
        r#"<sheetPr/><dimension ref="A1"/><sheetFormatPr defaultRowHeight="15"/><sheetData/>"#;
    let editor = applied(book_with(EMPTY, notes, EMPTY, DEFINED), &delete("Summary"));
    assert_eq!(values(&editor, MAIN, "definedName", "name"), ["Total"]);
    assert_eq!(values(&editor, MAIN, "workbookView", "activeTab"), ["1"]);
    assert_eq!(names(&editor), ["Data", "Notes", "Extra"]);
    let sheet = xml(&editor, NOTES);
    assert!(
        sheet.contains(
            r#"<dimension ref="A1"/><sheetViews><sheetView tabSelected="1" workbookViewId="0"/></sheetViews><sheetFormatPr"#
        ),
        "{sheet}"
    );
}

#[test]
fn the_deleted_last_sheet_gives_way_to_the_visible_one_before() {
    let shown = r#"<sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetData/>"#;
    let xlsx = book_of(
        &[
            ("Data", "", EMPTY),
            ("Summary", "", EMPTY),
            ("Notes", "", shown),
            ("Extra", "", EMPTY),
        ],
        r#"<bookViews><workbookView firstSheet="3" activeTab="3"/><workbookView activeTab="3"/><workbookView/></bookViews>"#,
        r#"<definedNames><definedName name="Own" localSheetId="3">1</definedName></definedNames>"#,
    );
    let editor = applied(xlsx, &delete("Extra"));
    assert_eq!(
        values(&editor, MAIN, "workbookView", "activeTab"),
        ["2", "2"]
    );
    assert_eq!(values(&editor, MAIN, "workbookView", "firstSheet"), ["2"]);
    assert!(!xml(&editor, MAIN).contains("definedNames"));
    let sheet = xml(&editor, NOTES);
    assert!(
        sheet.contains(
            r#"<sheetView workbookViewId="0" tabSelected="1"/><sheetView tabSelected="1" workbookViewId="1"/></sheetViews>"#
        ),
        "{sheet}"
    );
}

#[test]
fn a_custom_view_of_the_deleted_sheet_takes_the_one_shown_in_its_place() {
    let view = |digit: u32, sheet: u32| {
        format!(
            r#"<customWorkbookView name="View {digit}" guid="{{{digit}1111111-1111-4111-8111-111111111111}}" windowWidth="100" windowHeight="100" activeSheetId="{sheet}"/>"#
        )
    };
    let rest = format!(
        "<customWorkbookViews>{}{}</customWorkbookViews>",
        view(1, 2),
        view(2, 1)
    );
    let mut opened = editor(book_of(
        &[
            ("Data", "", EMPTY),
            ("Summary", "", EMPTY),
            ("Notes", r#" state="hidden""#, EMPTY),
            ("Extra", "", EMPTY),
        ],
        &active(0),
        &rest,
    ));
    let sheets = |held: &WorkbookEditor| values(held, MAIN, "customWorkbookView", "activeSheetId");
    apply(&mut opened, &delete("Summary"));
    assert_eq!(sheets(&opened), ["4", "1"]);
    apply(&mut opened, &delete("Extra"));
    assert_eq!(sheets(&opened), ["1", "1"]);
}

#[test]
fn a_hidden_sheet_is_not_shown_in_place_of_the_deleted_one() {
    let xlsx = book_of(
        &[
            ("Data", "", EMPTY),
            ("Summary", "", EMPTY),
            ("Notes", r#" state="hidden""#, EMPTY),
            ("Extra", "", EMPTY),
        ],
        &active(1),
        "",
    );
    let editor = applied(xlsx, &delete("Summary"));
    assert_eq!(values(&editor, MAIN, "workbookView", "activeTab"), ["2"]);
    assert!(!xml(&editor, NOTES).contains("tabSelected"));
    assert!(xml(&editor, EXTRA).contains("tabSelected"));
}

#[test]
fn the_file_properties_stay() {
    let properties = "/docProps/app.xml";
    let content = r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><TitlesOfParts><vt:vector size="1" baseType="lpstr"><vt:lpstr>Data</vt:lpstr></vt:vector></TitlesOfParts></Properties>"#;
    let mut xlsx = book();
    let package = xlsx.package_mut();
    package
        .set_part_bytes(
            &part(properties),
            extended_file_properties::CONTENT_TYPE,
            content.as_bytes(),
        )
        .unwrap();
    package
        .relate(
            None,
            &part(properties),
            extended_file_properties::RELATIONSHIP_TYPE.transitional,
        )
        .unwrap();
    let editor = applied(xlsx, &rename("Data", "New"));
    assert_eq!(xml(&editor, properties), content);
}

#[test]
fn the_operations_are_read() {
    let read = |value: &Value| WorkbookOperation::from_json(value);
    assert_eq!(
        read(&json!({"op": "add_sheet", "name": "New", "after": "Data"})).unwrap(),
        WorkbookOperation::AddSheet {
            after: Some("Data".to_owned()),
            name: "New".to_owned(),
        }
    );
    assert_eq!(
        read(&json!({"op": "move_sheet", "sheet": "Data"})).unwrap(),
        WorkbookOperation::MoveSheet {
            after: None,
            sheet: "Data".to_owned(),
        }
    );
    for wrong in [
        json!({"op": "add_sheet"}),
        json!({"op": "add_sheet", "name": "New", "after": 1_i32}),
        json!({"op": "delete_sheet"}),
        json!({"op": "move_sheet", "after": "Data"}),
        json!({"op": "rename_sheet", "sheet": "Data"}),
    ] {
        assert!(matches!(read(&wrong), Err(EditError::Batch(_))), "{wrong}");
    }
}

#[cfg(feature = "strict")]
#[test]
fn a_strict_workbook_gets_a_strict_sheet() {
    let bytes = book().to_bytes_strict().unwrap();
    let strict = Xlsx::from_bytes(bytes, OpenOptions::default()).unwrap();
    let mut editor = editor(strict);
    let batch = json!([
        {"op": "add_sheet", "name": "New", "after": "Extra"},
        rename("Data", "Sales 2026"),
        delete("Notes"),
    ]);
    run(&mut editor, &batch, false).unwrap();
    assert_eq!(editor.findings(), []);
    let added = xml(&editor, "/xl/worksheets/sheet5.xml");
    assert!(added.contains("http://purl.oclc.org/ooxml/spreadsheetml/main"));
    let related = editor
        .xlsx()
        .package()
        .related_by_type(Some(&part(MAIN)), &worksheet::RELATIONSHIP_TYPE)
        .unwrap();
    assert!(
        related
            .iter()
            .all(|sheet| sheet.type_uri == worksheet::RELATIONSHIP_TYPE.strict)
    );
    assert_eq!(
        formula(&editor, SUMMARY, "B1").as_deref(),
        Some("'Sales 2026'!$C$3")
    );
}
