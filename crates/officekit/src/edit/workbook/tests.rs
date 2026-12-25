#![cfg(feature = "transitional")]

mod reads;

use officekit_xml::element::Element;
use officekit_xml::name::OfficeVersion;
#[cfg(feature = "strict")]
use officekit_xml::packaging::package::OpenOptions;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use officekit_xml::parse::parse;
use officekit_xml::ready::ready_now;
use officekit_xml::values::DateTime;
use os_shim::mock::MemorySystem;
use serde_json::{Value, json};

use super::strings::{StringRun, shared_string};
use super::{CellInput, CellRange, WorkbookEditor, WorkbookOperation, cells};
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{attribute, locations};
use crate::edit::{Applied, EditError, Form, Page, Refused};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::{calculation_chain, shared_string_table, styles, table_definition, worksheet};
#[cfg(feature = "strict")]
use crate::parts::{drawings, spreadsheet_comments, vml_drawing};
use crate::validation::error::ErrorCode;
use crate::validation::validator::Validator;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::Given;
use crate::xlsx::reference::{Area, LAST_COLUMN, LAST_ROW};

/// The anchor of a shape that is no comment's and stands on no cell.
#[cfg(feature = "strict")]
pub const ABSOLUTE: &str = r#"<xdr:twoCellAnchor editAs="absolute"><xdr:from><xdr:col>5</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>6</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>7</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>9</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:sp macro=""><xdr:nvSpPr><xdr:cNvPr id="2" name="Box"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp><xdr:clientData/></xdr:twoCellAnchor>"#;
const CHAIN: &str = "/xl/calcChain.xml";
pub const DATA: &str = "/xl/worksheets/sheet1.xml";
pub const MAIN: &str = "/xl/workbook.xml";
pub const NAMESPACES: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
pub const OTHER: &str = "/xl/worksheets/sheet2.xml";
pub const STRINGS: &str = "/xl/sharedStrings.xml";
const STYLES: &str = "/xl/styles.xml";
pub const TABLE: &str = "/xl/tables/table1.xml";

/// Cell formats: 0 plain, 1 `0.00`, 2 bold, 3 italic, 4 `yyyy-mm-dd`, 5 `h:mm` in bold.
const FORMATS: &str = concat!(
    r#"<numFmts count="1"><numFmt numFmtId="164" formatCode="yyyy\-mm\-dd"/></numFmts>"#,
    r#"<fonts count="3"><font><sz val="11"/></font><font><b/><sz val="11"/></font><font><i/><sz val="11"/></font></fonts>"#,
    r#"<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>"#,
    r#"<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>"#,
    r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#,
    r#"<cellXfs count="6"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#,
    r#"<xf numFmtId="2" fontId="0" fillId="0" borderId="0" xfId="0"/>"#,
    r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0"/>"#,
    r#"<xf numFmtId="0" fontId="2" fillId="0" borderId="0" xfId="0"/>"#,
    r#"<xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0"/>"#,
    r#"<xf numFmtId="20" fontId="1" fillId="0" borderId="0" xfId="0"/></cellXfs>"#,
);

pub fn part(name: &str) -> PartName {
    PartName::new(name).unwrap()
}

pub fn put(xlsx: &mut Xlsx, name: &str, content_type: &str, root: &str, content: &str) {
    let xml = format!("<{root} {NAMESPACES}>{content}</{root}>");
    xlsx.package_mut()
        .set_part_bytes(&part(name), content_type, xml.as_bytes())
        .unwrap();
}

pub fn relate(xlsx: &mut Xlsx, source: &str, target: &str, kind: &RelationshipType) {
    xlsx.package_mut()
        .relate(Some(&part(source)), &part(target), kind.transitional)
        .unwrap();
}

/// A workbook of `kind` with the sheet `Data` holding `data`, the sheet `Other` holding `other`,
/// and `rest` after its sheet list.
pub fn workbook_of(kind: SpreadsheetKind, data: &str, other: &str, rest: &str) -> Xlsx {
    let mut xlsx = Xlsx::new(kind).unwrap();
    put(&mut xlsx, DATA, worksheet::CONTENT_TYPE, "worksheet", data);
    put(
        &mut xlsx,
        OTHER,
        worksheet::CONTENT_TYPE,
        "worksheet",
        other,
    );
    relate(&mut xlsx, MAIN, OTHER, &worksheet::RELATIONSHIP_TYPE);
    let sheets = format!(
        r#"<sheets><sheet name="Data" sheetId="1" r:id="rId1"/><sheet name="Other" sheetId="2" r:id="rId2"/></sheets>{rest}"#
    );
    put(
        &mut xlsx,
        MAIN,
        kind.main_content_type(),
        "workbook",
        &sheets,
    );
    xlsx
}

/// A Strict workbook whose sheet `Data` has a note on A1 in the form Excel 365 writes: the
/// `legacyDrawing` in a block, the box again in the comment's `commentPr`, and a hidden copy of it
/// in the sheet's drawing, which holds `drawn` after it.
#[cfg(feature = "strict")]
pub fn excel_strict(drawn: &str) -> Xlsx {
    const MC: &str = r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#;
    const XDR: &str = r#"xmlns:xdr="http://purl.oclc.org/ooxml/drawingml/spreadsheetDrawing""#;
    const S: &str = r#"xmlns="http://purl.oclc.org/ooxml/spreadsheetml/main""#;
    const FROM: &str = "<xdr:col>1</xdr:col><xdr:colOff>95250</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>12700</xdr:rowOff>";
    const TO: &str = "<xdr:col>3</xdr:col><xdr:colOff>196850</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>57150</xdr:rowOff>";
    let bytes = workbook("").to_bytes_strict().unwrap();
    let mut xlsx = Xlsx::from_bytes(bytes, OpenOptions::default()).unwrap();
    let sheet = format!(
        r#"<worksheet {S} {XDR} xmlns:r="http://purl.oclc.org/ooxml/officeDocument/relationships" xmlns:v="urn:schemas-microsoft-com:vml"><sheetData/><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><drawing r:id="rId1"/><mc:AlternateContent {MC}><mc:Choice Requires="v"><legacyDrawing r:id="rId2"/></mc:Choice></mc:AlternateContent></worksheet>"#
    );
    let drawing = format!(
        r#"<xdr:wsDr {XDR} xmlns:a="http://purl.oclc.org/ooxml/drawingml/main"><mc:AlternateContent {MC}><mc:Choice xmlns:v="urn:schemas-microsoft-com:vml" Requires="v"/><mc:Fallback><xdr:twoCellAnchor editAs="absolute"><xdr:from>{FROM}</xdr:from><xdr:to>{TO}</xdr:to><xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="1025" name="Comment 1" hidden="1"/><xdr:cNvSpPr txBox="1"/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp><xdr:clientData/></xdr:twoCellAnchor></mc:Fallback></mc:AlternateContent>{drawn}</xdr:wsDr>"#
    );
    let vml = r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout><v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/></v:shapetype><v:shape id="_x0000_s1025" type="#_x0000_t202" style="position:absolute;z-index:1;visibility:hidden" o:insetmode="auto"><x:ClientData ObjectType="Note"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>1, 10, 0, 1, 3, 20, 4, 6</x:Anchor><x:AutoFill>False</x:AutoFill><x:Row>0</x:Row><x:Column>0</x:Column></x:ClientData></v:shape></xml>"##;
    let comments = format!(
        r#"<comments {S} {XDR} {MC} mc:Ignorable="xr" xmlns:xr="http://schemas.microsoft.com/office/spreadsheetml/2014/revision"><authors><author>A. Writer</author></authors><commentList><comment ref="A1" authorId="0" shapeId="1025" xr:uid="{{7EA16684-FA6C-4133-9080-F20C37D761DF}}"><text><t>Check</t></text><mc:AlternateContent><mc:Choice xmlns:v="urn:schemas-microsoft-com:vml" Requires="v"/><mc:Fallback><commentPr defaultSize="0" autoFill="0" autoLine="0"><anchor><from>{FROM}</from><to>{TO}</to></anchor></commentPr></mc:Fallback></mc:AlternateContent></comment></commentList></comments>"#
    );
    let package = xlsx.package_mut();
    package
        .set_part_bytes(&part(DATA), worksheet::CONTENT_TYPE, sheet.as_bytes())
        .unwrap();
    for (name, content_type, kind, content) in [
        (
            "/xl/drawings/drawing1.xml",
            drawings::CONTENT_TYPE,
            &drawings::RELATIONSHIP_TYPE,
            &*drawing,
        ),
        (
            "/xl/drawings/vmlDrawing1.vml",
            vml_drawing::CONTENT_TYPE,
            &vml_drawing::RELATIONSHIP_TYPE,
            vml,
        ),
        (
            "/xl/comments1.xml",
            spreadsheet_comments::CONTENT_TYPE,
            &spreadsheet_comments::RELATIONSHIP_TYPE,
            &comments,
        ),
    ] {
        package
            .set_part_bytes(&part(name), content_type, content.as_bytes())
            .unwrap();
        package
            .relate(Some(&part(DATA)), &part(name), kind.strict)
            .unwrap();
    }
    xlsx
}

/// The id, the name and the paragraphs of each hidden copy of a box the drawing of a sheet holds,
/// `None` for one with no text body. The copies are those of the comments, in order, each with the
/// ends of its comment's anchor.
#[cfg(feature = "strict")]
pub fn copies(editor: &WorkbookEditor) -> Vec<(String, String, Option<Vec<String>>)> {
    fn under<'tree>(held: &'tree Element, local: &str) -> Vec<&'tree Element> {
        locations(held)
            .into_iter()
            .map(|(_, element)| element)
            .filter(|element| &*element.name.local == local)
            .collect()
    }
    let texts = |held: &Element, local: &str| -> Vec<String> {
        under(held, local).into_iter().map(child_text).collect()
    };
    let ends = |held: &Element| ["col", "colOff", "row", "rowOff"].map(|local| texts(held, local));
    let drawing = root(editor, "/xl/drawings/drawing1.xml");
    let comments = root(editor, "/xl/comments1.xml");
    let mut found = Vec::new();
    let mut held = Vec::new();
    for block in under(&drawing, "Fallback") {
        let named = under(block, "cNvPr")[0];
        let [id, name] =
            ["id", "name"].map(|local| attribute(named, "", local).unwrap().to_owned());
        held.push((id.clone(), ends(block)));
        let lines = (!under(block, "txBody").is_empty()).then(|| texts(block, "t"));
        found.push((id, name, lines));
    }
    let boxes: Vec<_> = under(&comments, "comment")
        .into_iter()
        .map(|comment| {
            let shape = attribute(comment, "", "shapeId").unwrap().to_owned();
            (shape, ends(comment))
        })
        .collect();
    assert_eq!(held, boxes);
    found
}

/// A workbook whose sheet `Data` has the rows `rows`.
pub fn workbook(rows: &str) -> Xlsx {
    let data = format!("<sheetData>{rows}</sheetData>");
    workbook_of(SpreadsheetKind::Workbook, &data, "<sheetData/>", "")
}

pub fn with_chain(mut xlsx: Xlsx, cell: &str) -> Xlsx {
    let content = format!(r#"<c r="{cell}" i="1"/>"#);
    let kind = calculation_chain::CONTENT_TYPE;
    put(&mut xlsx, CHAIN, kind, "calcChain", &content);
    relate(
        &mut xlsx,
        MAIN,
        CHAIN,
        &calculation_chain::RELATIONSHIP_TYPE,
    );
    xlsx
}

pub fn with_strings(mut xlsx: Xlsx, attributes: &str, items: &str) -> Xlsx {
    let xml = format!("<sst {NAMESPACES} {attributes}>{items}</sst>");
    xlsx.package_mut()
        .set_part_bytes(
            &part(STRINGS),
            shared_string_table::CONTENT_TYPE,
            xml.as_bytes(),
        )
        .unwrap();
    relate(
        &mut xlsx,
        MAIN,
        STRINGS,
        &shared_string_table::RELATIONSHIP_TYPE,
    );
    xlsx
}

fn with_styles(mut xlsx: Xlsx) -> Xlsx {
    put(
        &mut xlsx,
        STYLES,
        styles::CONTENT_TYPE,
        "styleSheet",
        FORMATS,
    );
    relate(&mut xlsx, MAIN, STYLES, &styles::RELATIONSHIP_TYPE);
    xlsx
}

/// `xlsx` with the cell formats of [`FORMATS`] and the two `added` after them, numbered from 6.
fn with_formats(xlsx: Xlsx, added: &str) -> Xlsx {
    let mut styled = with_styles(xlsx);
    let content = FORMATS
        .replace(r#"<cellXfs count="6">"#, r#"<cellXfs count="8">"#)
        .replace("</cellXfs>", &format!("{added}</cellXfs>"));
    put(
        &mut styled,
        STYLES,
        styles::CONTENT_TYPE,
        "styleSheet",
        &content,
    );
    styled
}

/// A workbook whose sheet `Data` holds the table `Sales` over `A1:C3`, with the columns `Item`,
/// `Total` and `Qty`, and whose sheet `Other` and defined name `Sum` name its column `Total`.
pub fn sales() -> Xlsx {
    let data = concat!(
        r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c></row>"#,
        r#"<row r="2"><c r="B2"><v>4</v></c><c r="C2"><f>Sales[[#This Row],[Total]]*2</f><v>8</v></c></row>"#,
        r#"<row r="3"><c r="B3"><v>5</v></c></row></sheetData>"#,
        r#"<tableParts count="1"><tablePart r:id="rId1"/></tableParts>"#,
    );
    let other =
        r#"<sheetData><row r="1"><c r="A1"><f>SUM(Sales[Total])</f><v>9</v></c></row></sheetData>"#;
    let names =
        r#"<definedNames><definedName name="Sum">SUM(Sales[Total])</definedName></definedNames>"#;
    let mut xlsx = with_strings(
        workbook_of(SpreadsheetKind::Workbook, data, other, names),
        r#"count="3" uniqueCount="3""#,
        "<si><t>Item</t></si><si><t>Total</t></si><si><t>Qty</t></si>",
    );
    let table = format!(
        r#"<table {NAMESPACES} id="1" name="Sales" displayName="Sales" ref="A1:C3"><autoFilter ref="A1:C3"/><tableColumns count="3"><tableColumn id="1" name="Item"/><tableColumn id="2" name="Total"/><tableColumn id="3" name="Qty"><calculatedColumnFormula>Sales[[#This Row],[Total]]*2</calculatedColumnFormula></tableColumn></tableColumns></table>"#
    );
    xlsx.package_mut()
        .set_part_bytes(
            &part(TABLE),
            table_definition::CONTENT_TYPE,
            table.as_bytes(),
        )
        .unwrap();
    relate(&mut xlsx, DATA, TABLE, &table_definition::RELATIONSHIP_TYPE);
    xlsx
}

/// The editor over `xlsx`, which has no finding.
pub fn editor(xlsx: Xlsx) -> WorkbookEditor {
    let opened = WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false);
    assert_eq!(opened.findings(), []);
    opened
}

/// The editor over `xlsx`, whose findings have the codes `expected`.
#[cfg(feature = "strict")]
pub fn editor_with_findings(xlsx: Xlsx, expected: &[ErrorCode]) -> WorkbookEditor {
    let opened = WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false);
    assert_eq!(codes(&opened), expected);
    opened
}

fn operations_of(batch: &Value) -> Vec<WorkbookOperation> {
    WorkbookOperation::batch_from_json(batch).unwrap()
}

pub fn run(
    editor: &mut WorkbookEditor,
    batch: &Value,
    dry_run: bool,
) -> Result<Applied, Box<Refused>> {
    let operations = operations_of(batch);
    ready_now(editor.apply(&MemorySystem::new(), &operations, dry_run))
}

/// `values` written from `at`; the addresses changed.
fn set(editor: &mut WorkbookEditor, at: &str, values: &Value) -> Vec<String> {
    run(
        editor,
        &json!([{"op": "set_cells", "at": at, "values": values}]),
        false,
    )
    .unwrap()
    .changed
    .iter()
    .map(ToString::to_string)
    .collect()
}

/// Why `operation` is refused, the workbook left as it was.
pub fn refusal(editor: &mut WorkbookEditor, operation: &Value) -> String {
    let before = editor.xlsx().package().to_bytes().unwrap();
    let refused = run(editor, &json!([operation]), false).unwrap_err();
    assert!(editor.xlsx().package().to_bytes().unwrap() == before);
    let (index, error) = refused.operation.unwrap();
    assert_eq!(index, 0);
    error.to_string()
}

pub fn xml(editor: &WorkbookEditor, name: &str) -> String {
    String::from_utf8(editor.xlsx().package().part_bytes(&part(name)).unwrap()).unwrap()
}

pub fn root(editor: &WorkbookEditor, name: &str) -> Element {
    parse(xml(editor, name).as_bytes()).unwrap().root
}

/// The text of the first element under `element` called `local`.
fn text_in(element: &Element, local: &str) -> Option<String> {
    locations(element)
        .into_iter()
        .find(|(_, found)| &*found.name.local == local)
        .map(|(_, found)| child_text(found))
}

/// What the cell `reference` of the part `name` holds: its `t`, `s`, `f` and `v`.
pub fn held(editor: &WorkbookEditor, name: &str, reference: &str) -> [Option<String>; 4] {
    let sheet = root(editor, name);
    let (_, _, cell) = cells::cells(&sheet)
        .find(|(_, _, cell)| attribute(cell, "", "r") == Some(reference))
        .unwrap();
    let own = |local: &str| attribute(cell, "", local).map(str::to_owned);
    [own("t"), own("s"), text_in(cell, "f"), text_in(cell, "v")]
}

pub fn formula(editor: &WorkbookEditor, name: &str, reference: &str) -> Option<String> {
    let [_, _, text, _] = held(editor, name, reference);
    text
}

fn style(editor: &WorkbookEditor, reference: &str) -> Option<String> {
    let [_, index, _, _] = held(editor, DATA, reference);
    index
}

pub fn value(editor: &WorkbookEditor, reference: &str) -> Option<String> {
    let [_, _, _, stored] = held(editor, DATA, reference);
    stored
}

/// The attribute `attribute_name` of the cell format the cell `reference` names.
fn format_of(editor: &WorkbookEditor, reference: &str, attribute_name: &str) -> String {
    let index: usize = style(editor, reference).unwrap().parse().unwrap();
    let sheet = root(editor, STYLES);
    let entry = super::sheet_children(&sheet, "cellXfs").nth(index).unwrap();
    attribute(entry, "", attribute_name).unwrap().to_owned()
}

fn asks_to_calculate(editor: &WorkbookEditor) -> bool {
    xml(editor, MAIN).contains(r#"fullCalcOnLoad="1""#)
}

pub fn has_chain(editor: &WorkbookEditor) -> bool {
    let package = editor.xlsx().package();
    let kept = package.contains(&part(CHAIN));
    let kind = &calculation_chain::RELATIONSHIP_TYPE;
    let related = package.related_by_type(Some(&part(MAIN)), kind).unwrap();
    assert_eq!(related.is_empty(), !kept);
    assert_eq!(
        package
            .content_type_overrides()
            .iter()
            .any(|(name, _)| name.as_str() == CHAIN),
        kept
    );
    kept
}

fn codes(editor: &WorkbookEditor) -> Vec<ErrorCode> {
    editor.findings().iter().map(|found| found.code).collect()
}

#[test]
fn a_reference_names_a_sheet_and_cells() {
    let read = |text: &str| CellRange::parse(text).map(|range| (range.sheet, range.area));
    for (text, sheet, area) in [
        ("Data!C5", "Data", Area::new(3, 5, 3, 5)),
        ("Data!A1:D20", "Data", Area::new(1, 1, 4, 20)),
        ("'Q1 sales'!B2", "Q1 sales", Area::new(2, 2, 2, 2)),
        ("'O''Hara'!A1", "O'Hara", Area::new(1, 1, 1, 1)),
        ("'a!b'!$A$1", "a!b", Area::new(1, 1, 1, 1)),
        ("Data!", "Data", Area::new(1, 1, LAST_COLUMN, LAST_ROW)),
    ] {
        assert_eq!(read(text).unwrap(), (sheet.to_owned(), area), "{text}");
    }
    for text in [
        "A1",
        "!A1",
        "''!A1",
        "Data!A0",
        "Data!x",
        "'O'Hara'!A1",
        "'Data!A1",
    ] {
        assert!(
            matches!(read(text), Err(EditError::CellReference(found)) if found == text),
            "{text}"
        );
    }
}

#[test]
fn each_value_is_written_as_its_type() {
    let rows = r#"<row r="1"><c r="F1" s="1" cm="1" vm="1"><f>1+1</f><v>2</v></c></row>"#;
    let mut editor = WorkbookEditor::open(
        with_styles(workbook(rows)),
        Validator::new(OfficeVersion::Microsoft365),
        false,
    );
    let values =
        json!([["Net 30", 3.5_f64, true, {"date": "2026-12-17"}, {"formula": "=B1*2"}, null]]);
    let changed = set(&mut editor, "data!A1", &values);
    let expected: Vec<String> = (1_u32..=6)
        .map(|index| format!("{DATA} /worksheet[1]/sheetData[1]/row[1]/c[{index}]"))
        .collect();
    assert_eq!(changed, expected);
    assert_eq!(
        held(&editor, DATA, "A1"),
        [Some("s".to_owned()), None, None, Some("0".to_owned())]
    );
    assert_eq!(
        held(&editor, DATA, "B1"),
        [None, None, None, Some("3.5".to_owned())]
    );
    assert_eq!(
        held(&editor, DATA, "C1"),
        [Some("b".to_owned()), None, None, Some("1".to_owned())]
    );
    assert_eq!(value(&editor, "D1"), Some("46373".to_owned()));
    assert_eq!(format_of(&editor, "D1", "numFmtId"), "14");
    assert_eq!(formula(&editor, DATA, "E1"), Some("B1*2".to_owned()));
    assert_eq!(value(&editor, "E1"), Some("7".to_owned()));
    assert_eq!(
        held(&editor, DATA, "F1"),
        [None, Some("1".to_owned()), None, None]
    );
    let sheet = xml(&editor, DATA);
    assert!(!sheet.contains("cm=") && !sheet.contains("okmark"));
    assert!(xml(&editor, STRINGS).contains(r#"count="1" uniqueCount="1"><si><t>Net 30</t></si>"#));
    assert_eq!(editor.findings(), []);
}

#[test]
fn a_changed_value_recalculates_and_keeps_the_calculation_chain() {
    let rows = r#"<row r="1"><c r="B1"><v>2</v></c><c r="C1"><f>B1*2</f><v>4</v></c></row>"#;
    let mut editor = editor(with_chain(workbook(rows), "C1"));
    let changed = set(&mut editor, "Data!B1", &json!([[5_i32]]));
    assert_eq!(
        changed,
        [format!("{DATA} /worksheet[1]/sheetData[1]/row[1]/c[1]")]
    );
    assert_eq!(value(&editor, "C1"), Some("10".to_owned()));
    assert!(has_chain(&editor));
    assert!(!asks_to_calculate(&editor));
}

#[test]
fn a_function_the_engine_does_not_know_is_left_to_the_application() {
    let rows = r#"<row r="1"><c r="C1"><f>1+1</f><v>2</v></c></row>"#;
    let mut editor = editor(with_chain(workbook(rows), "C1"));
    let text = "_xlfn.XLOOKUP(1,A:A,B:B)";
    set(&mut editor, "Data!D1", &json!([[{"formula": text}]]));
    assert_eq!(formula(&editor, DATA, "D1"), Some(text.to_owned()));
    assert!(asks_to_calculate(&editor));
    assert!(!has_chain(&editor));
}

#[test]
fn a_formula_of_the_moment_needs_a_given_one() {
    let values = json!([[{"formula": "TODAY()"}]]);
    let mut without = editor(workbook(""));
    set(&mut without, "Data!A1", &values);
    assert!(asks_to_calculate(&without));
    let mut with = editor(workbook("")).with_given(Given::new().with_now(46_373.0));
    set(&mut with, "Data!A1", &values);
    assert_eq!(value(&with, "A1"), Some("46373".to_owned()));
    assert!(!asks_to_calculate(&with));
}

#[test]
fn a_missing_row_and_a_missing_cell_are_put_in_order() {
    let rows = concat!(
        r#"<row r="5" spans="1:3"><c r="A5"><v>1</v></c><c r="D5"><v>4</v></c></row>"#,
        r#"<row r="9" spans="1:3"/>"#,
    );
    let data = format!(r#"<dimension ref="A5:D9"/><sheetData>{rows}</sheetData>"#);
    let mut editor = editor(workbook_of(
        SpreadsheetKind::Workbook,
        &data,
        "<sheetData/>",
        "",
    ));
    let batch = json!([
        {"op": "set_cells", "at": "Data!C7", "values": [[7_i32]]},
        {"op": "set_cells", "at": "Data!B5", "values": [[2_i32]]},
        {"op": "set_cells", "at": "Data!F9", "values": [[9_i32]]},
        {"op": "set_cells", "at": "Data!B12", "values": [[12_i32]]},
    ]);
    run(&mut editor, &batch, false).unwrap();
    let expected = concat!(
        r#"<dimension ref="A5:F12"/><sheetData>"#,
        r#"<row r="5" spans="1:3"><c r="A5"><v>1</v></c><c r="B5"><v>2</v></c><c r="D5"><v>4</v></c></row>"#,
        r#"<row r="7"><c r="C7"><v>7</v></c></row>"#,
        r#"<row r="9"><c r="F9"><v>9</v></c></row>"#,
        r#"<row r="12"><c r="B12"><v>12</v></c></row></sheetData>"#,
    );
    assert!(
        xml(&editor, DATA).contains(expected),
        "{}",
        xml(&editor, DATA)
    );
}

#[test]
fn rows_and_cells_with_no_reference_count_on_from_the_one_before() {
    let rows = r#"<row><c><v>1</v></c><c><v>2</v></c></row><row r="4"><c r="B4"/><c><v>3</v></c></row><row><c><v>5</v></c></row>"#;
    let mut editor = editor(workbook(rows));
    let batch = json!([
        {"op": "set_cells", "at": "Data!B1", "values": [[20_i32]]},
        {"op": "set_cells", "at": "Data!C4", "values": [[30_i32]]},
        {"op": "set_cells", "at": "Data!A2", "values": [[40_i32]]},
    ]);
    run(&mut editor, &batch, false).unwrap();
    let expected = concat!(
        r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>20</v></c></row><row r="2"><c r="A2"><v>40</v></c></row>"#,
        r#"<row r="4"><c r="B4"/><c r="C4"><v>30</v></c></row><row r="5"><c r="A5"><v>5</v></c></row>"#,
    );
    assert!(
        xml(&editor, DATA).contains(expected),
        "{}",
        xml(&editor, DATA)
    );
}

#[test]
fn an_overwritten_shared_definition_goes_to_the_next_cell_of_its_group() {
    let rows = concat!(
        r#"<row r="3"><c r="L3" t="str"><f t="shared" ref="L3:L66" si="0">+E3&amp;F3&amp;N3</f><v></v></c></row>"#,
        r#"<row r="4"><c r="E4" t="str"><v>e</v></c><c r="L4" t="str"><f t="shared" si="0"/><v></v></c></row>"#,
        r#"<row r="66"><c r="E66" t="str"><v>z</v></c><c r="L66" t="str"><f t="shared" si="0"/><v></v></c></row>"#,
    );
    let mut first = editor(workbook(rows));
    set(&mut first, "Data!L3", &json!([[1_i32]]));
    let sheet = xml(&first, DATA);
    assert!(
        sheet.contains(r#"<f t="shared" ref="L4:L66" si="0">+E4&amp;F4&amp;N4</f>"#),
        "{sheet}"
    );
    assert_eq!(value(&first, "L4"), Some("e".to_owned()));
    assert_eq!(value(&first, "L66"), Some("z".to_owned()));

    let mut both = editor(workbook(rows));
    set(&mut both, "Data!L3", &json!([[1_i32], [2_i32]]));
    let left = xml(&both, DATA);
    assert!(
        left.contains(r#"<f t="shared" ref="L66" si="0">+E66&amp;F66&amp;N66</f>"#),
        "{left}"
    );

    let mut member = editor(workbook(rows));
    set(&mut member, "Data!L4", &json!([[1_i32]]));
    assert_eq!(formula(&member, DATA, "L3"), Some("+E3&F3&N3".to_owned()));
    assert_eq!(formula(&member, DATA, "L4"), None);
    assert_eq!(value(&member, "L66"), Some("z".to_owned()));
}

#[test]
fn text_reuses_an_equal_entry_and_the_counts_stay_true() {
    let phonetic = "<si><t>World</t><phoneticPr fontId=\"0\"/></si>";
    let mut editor = editor(with_strings(
        with_styles(workbook(r#"<row r="1"><c r="A1" t="s"><v>0</v></c></row>"#)),
        r#"count="1" uniqueCount="2""#,
        &format!("<si><t>Hello</t></si>{phonetic}"),
    ));
    set(&mut editor, "Data!B1", &json!([["Hello", "Hello"]]));
    assert!(xml(&editor, STRINGS).contains(r#"count="3" uniqueCount="2""#));
    let clear = json!([{"op": "clear_cells", "range": "Data!B1"}]);
    run(&mut editor, &clear, false).unwrap();
    assert!(xml(&editor, STRINGS).contains(r#"count="2" uniqueCount="2""#));
    set(
        &mut editor,
        "Data!A1",
        &json!([["World", " a\u{1}_x0041_"]]),
    );
    let table = xml(&editor, STRINGS);
    assert!(table.contains(r#"count="3" uniqueCount="4""#), "{table}");
    assert!(
        table.contains(r#"<si><t>World</t></si><si><t xml:space="preserve"> a_x0001__x005F_x0041_</t></si></sst>"#),
        "{table}"
    );
}

#[test]
fn a_string_is_never_read_as_a_formula_or_a_date() {
    let mut editor = editor(workbook(""));
    set(
        &mut editor,
        "Data!A1",
        &json!([["=SUM(A1:A3)", "2026-12-17"]]),
    );
    assert_eq!(
        held(&editor, DATA, "A1"),
        [Some("s".to_owned()), None, None, Some("0".to_owned())]
    );
    assert_eq!(
        held(&editor, DATA, "B1"),
        [Some("s".to_owned()), None, None, Some("1".to_owned())]
    );
    assert!(
        xml(&editor, STRINGS).contains("<si><t>=SUM(A1:A3)</t></si><si><t>2026-12-17</t></si>")
    );
}

#[test]
fn a_table_header_renames_its_column_in_every_formula() {
    let mut editor = editor(sales());
    let changed = set(&mut editor, "Data!B1", &json!([["Amount"]]));
    assert_eq!(changed.len(), 1);
    let table = xml(&editor, TABLE);
    assert!(
        table.contains(r#"<tableColumn id="2" name="Amount"/>"#),
        "{table}"
    );
    assert!(table.contains("Sales[[#This Row],[Amount]]*2"), "{table}");
    assert_eq!(
        formula(&editor, OTHER, "A1"),
        Some("SUM(Sales[Amount])".to_owned())
    );
    assert_eq!(
        formula(&editor, DATA, "C2"),
        Some("Sales[[#This Row],[Amount]]*2".to_owned())
    );
    assert!(xml(&editor, MAIN).contains("SUM(Sales[Amount])</definedName>"));
    assert_eq!(value(&editor, "C2"), Some("8".to_owned()));
    assert_eq!(editor.findings(), []);
}

#[test]
fn a_table_header_takes_another_text_only() {
    let mut editor = editor(sales());
    for (operation, reason) in [
        (
            json!({"op": "set_cells", "at": "Data!B1", "values": [["qty"]]}),
            "which has another column `qty`",
        ),
        (
            json!({"op": "set_cells", "at": "Data!B1", "values": [[5_i32]]}),
            "which takes text only",
        ),
        (
            json!({"op": "set_cells", "at": "Data!B1", "values": [[{"formula": "A2"}]]}),
            "which takes text only",
        ),
        (
            json!({"op": "set_cells", "at": "Data!B1", "values": [[null]]}),
            "which takes text only",
        ),
        (
            json!({"op": "set_cells", "at": "Data!B1", "values": [[" "]]}),
            "which takes a text that is not empty",
        ),
        (
            json!({"op": "clear_cells", "range": "Data!B1:B3"}),
            "which takes text only",
        ),
    ] {
        assert_eq!(
            refusal(&mut editor, &operation),
            format!("Data!B1 is a header of the table `Sales`, {reason}")
        );
    }
}

#[test]
fn a_part_of_a_merged_or_an_array_range_is_refused() {
    let data = concat!(
        r#"<sheetData><row r="1"><c r="B1"><f t="array" ref="B1:B3">{1;2;3}</f><v>1</v></c><c r="D1"><f t="dataTable" ref="D1:D2" dt2D="0" dtr="0" r1="A1"/><v>1</v></c><c r="F1"><v>1</v></c><c r="G1"/></row>"#,
        r#"<row r="2"><c r="B2"><v>2</v></c><c r="D2"><v>1</v></c></row><row r="3"><c r="B3"><v>3</v></c></row></sheetData>"#,
        r#"<mergeCells count="1"><mergeCell ref="F1:G2"/></mergeCells>"#,
    );
    let build = || {
        editor(workbook_of(
            SpreadsheetKind::Workbook,
            data,
            "<sheetData/>",
            "",
        ))
    };
    let mut editor = build();
    let merged = "Data!F1:G2 is a merged range, and only its first cell takes a value";
    let array = "Data!B1:B3 is the range of an array formula, which changes only as a whole";
    let table = "Data!D1:D2 is the range of a data table, which changes only as a whole";
    let write = |at: &str| json!({"op": "set_cells", "at": at, "values": [[1_i32]]});
    let clear = |range: &str| json!({"op": "clear_cells", "range": range});
    for (operation, reason) in [
        (write("Data!G1"), merged),
        (write("Data!B2"), array),
        (clear("Data!B2"), array),
        (write("Data!D1"), table),
        (clear("Data!D2"), table),
        (
            json!({"op": "set_cells", "at": "Data!B1", "values": [[1_i32], [], [3_i32]]}),
            array,
        ),
    ] {
        assert_eq!(refusal(&mut editor, &operation), reason);
    }
    let batch = json!([
        clear("Data!G1"),
        clear("Data!B1:B3"),
        clear("Data!D:D"),
        write("Data!F1"),
        {"op": "set_cells", "at": "Data!F1", "values": [[2_i32, null]]},
    ]);
    run(&mut editor, &batch, false).unwrap();
    assert!(!xml(&editor, DATA).contains("<f"));
    assert_eq!(value(&editor, "B2"), None);

    let mut whole = build();
    set(&mut whole, "Data!B1", &json!([[7_i32], [8_i32], [9_i32]]));
    assert_eq!(formula(&whole, DATA, "B1"), None);
    assert_eq!(value(&whole, "B3"), Some("9".to_owned()));
}

#[test]
fn an_unknown_sheet_is_refused_with_the_sheets_names() {
    let mut editor = editor(workbook(""));
    let batch = json!([
        {"op": "clear_cells", "range": "Data!A1"},
        {"op": "clear_cells", "range": "Nope!A1"},
    ]);
    let refused = run(&mut editor, &batch, false).unwrap_err();
    let (index, error) = refused.operation.unwrap();
    assert_eq!(index, 1);
    assert!(
        matches!(&error, EditError::NoSheet { name, sheets } if name == "Nope" && sheets == &["Data", "Other"])
    );
    assert_eq!(
        error.to_string(),
        "no worksheet is called `Nope`; the workbook has Data, Other"
    );
    assert!(matches!(
        WorkbookOperation::from_json(&json!({"op": "clear_cells", "range": "Data!A0"})),
        Err(EditError::CellReference(_))
    ));
}

#[test]
fn values_past_the_edge_and_from_several_cells_are_refused() {
    let mut editor = editor(workbook(""));
    for (at, values) in [
        ("Data!XFD1", json!([[1_i32, 2_i32]])),
        ("Data!A1048576", json!([[1_i32], [null]])),
    ] {
        let reason = refusal(
            &mut editor,
            &json!({"op": "set_cells", "at": at, "values": values}),
        );
        assert!(reason.starts_with(at), "{reason}");
    }
    assert_eq!(
        refusal(
            &mut editor,
            &json!({"op": "set_cells", "at": "Data!A1:B2", "values": [[1_i32]]})
        ),
        "Data!A1:B2 is not one cell"
    );
}

#[test]
fn a_formula_an_element_operation_deletes_leaves_no_calculation_chain() {
    let rows = r#"<row r="1"><c r="B1"><v>2</v></c><c r="C1"><f>B1*2</f><v>4</v></c></row>"#;
    let mut editor = editor(with_chain(workbook(rows), "C1"));
    let target = format!("{DATA} /worksheet[1]/sheetData[1]/row[1]/c[2]");
    run(
        &mut editor,
        &json!([{"op": "delete", "target": target}]),
        false,
    )
    .unwrap();
    assert!(!has_chain(&editor));
}

#[test]
fn a_macro_enabled_workbook_keeps_its_kind_and_its_macros() {
    let kind = SpreadsheetKind::MacroEnabledWorkbook;
    let macros = part("/xl/vbaProject.bin");
    let mut xlsx = workbook_of(kind, "<sheetData/>", "<sheetData/>", "");
    xlsx.package_mut()
        .set_part_bytes(
            &macros,
            "application/vnd.ms-office.vbaProject",
            &[0, 1, 255],
        )
        .unwrap();
    xlsx.package_mut()
        .relate(
            Some(&part(MAIN)),
            &macros,
            "http://schemas.microsoft.com/office/2006/relationships/vbaProject",
        )
        .unwrap();
    let mut editor = editor(xlsx);
    set(&mut editor, "Data!A1", &json!([[1_i32]]));
    let result = editor.into_xlsx();
    assert_eq!(result.kind(), kind);
    assert_eq!(result.package().part_bytes(&macros).unwrap(), [0, 1, 255]);
}

#[test]
fn a_workbook_that_does_not_validate_is_edited_and_keeps_its_finding() {
    let xlsx = workbook_of(
        SpreadsheetKind::Workbook,
        "<sheetData/>",
        r#"<sheetData><row r="2"/><row r="1"/></sheetData>"#,
        "",
    );
    let mut editor = WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false);
    assert_eq!(codes(&editor), [ErrorCode::RowOutOfOrder]);
    set(&mut editor, "Data!A1", &json!([[1_i32]]));
    assert_eq!(codes(&editor), [ErrorCode::RowOutOfOrder]);
}

#[test]
fn a_date_takes_a_date_format_unless_the_cell_shows_dates() {
    let date = json!({"date": "2026-12-17"});
    let time = json!({"date": "2026-12-17T10:30:00"});
    let mut new = editor(Xlsx::new(SpreadsheetKind::Workbook).unwrap());
    set(&mut new, "Sheet1!A1", &json!([[date, time, date]]));
    assert_eq!(value(&new, "A1"), Some("46373".to_owned()));
    assert_eq!(value(&new, "B1"), Some("46373.4375".to_owned()));
    assert_eq!(format_of(&new, "A1", "numFmtId"), "14");
    assert_eq!(format_of(&new, "B1", "numFmtId"), "22");
    assert_eq!(style(&new, "A1"), style(&new, "C1"));
    assert!(xml(&new, STYLES).contains(r#"<cellXfs count="3">"#));
    assert_eq!(new.findings(), []);

    let rows = r#"<row r="1"><c r="A1" s="4"/><c r="B1" s="5"/></row>"#;
    let mut styled = editor(with_styles(workbook(rows)));
    set(&mut styled, "Data!A1", &json!([[time, date]]));
    assert_eq!(style(&styled, "A1"), Some("4".to_owned()));
    assert_eq!(style(&styled, "B1"), Some("6".to_owned()));
    assert_eq!(format_of(&styled, "B1", "numFmtId"), "14");
    assert_eq!(format_of(&styled, "B1", "applyNumberFormat"), "1");
    assert_eq!(format_of(&styled, "B1", "fontId"), "1");
}

#[test]
fn a_text_with_a_line_break_wraps_its_cell() {
    let mut editor = editor(Xlsx::new(SpreadsheetKind::Workbook).unwrap());
    set(&mut editor, "Sheet1!A1", &json!([["Net\ntotal", "Plain"]]));
    let sheet = xml(&editor, DATA);
    assert!(
        sheet.contains(r#"<c r="A1" s="1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c>"#),
        "{sheet}"
    );
    let formats = xml(&editor, STYLES);
    let expected = concat!(
        r#"<cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#,
        r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1">"#,
        r#"<alignment wrapText="1"/></xf></cellXfs>"#,
    );
    assert!(formats.contains(expected), "{formats}");
    assert_eq!(editor.findings(), []);

    let range = CellRange::parse("Sheet1!A1").unwrap();
    let read = |form: Form| {
        let found = editor.read(&range, form, Page::new(0, 9)).unwrap();
        found.page.to_json()
    };
    assert_eq!(read(Form::Json)[0][0]["value"], "Net\ntotal");
    let shown = read(Form::Markdown);
    assert!(shown.as_str().unwrap().contains("Net<br>total"), "{shown}");
}

#[test]
fn a_text_with_no_line_break_changes_no_format() {
    let mut new = editor(workbook(""));
    set(&mut new, "Data!A1", &json!([["Plain"]]));
    assert_eq!(style(&new, "A1"), None);
    assert!(!new.xlsx().package().contains(&part(STYLES)));

    let rows = r#"<row r="1"><c r="A1" s="2"/></row>"#;
    let mut styled = editor(with_styles(workbook(rows)));
    let before = xml(&styled, STYLES);
    set(&mut styled, "Data!A1", &json!([["Plain"]]));
    assert_eq!(style(&styled, "A1"), Some("2".to_owned()));
    assert_eq!(xml(&styled, STYLES), before);
}

#[test]
fn a_cell_that_wraps_keeps_its_format() {
    let rows = r#"<row r="1"><c r="A1" s="6"/><c r="B1" s="7"/></row>"#;
    let mut editor = editor(with_formats(
        workbook(rows),
        concat!(
            r#"<xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0"><alignment wrapText="1"/></xf>"#,
            r#"<xf numFmtId="0" fontId="2" fillId="0" borderId="0" xfId="0"><alignment wrapText="true"/></xf>"#,
        ),
    ));
    let before = xml(&editor, STYLES);
    set(&mut editor, "Data!A1", &json!([["a\nb", "c\nd"]]));
    assert_eq!(style(&editor, "A1"), Some("6".to_owned()));
    assert_eq!(style(&editor, "B1"), Some("7".to_owned()));
    assert_eq!(xml(&editor, STYLES), before);
}

#[test]
fn cells_of_one_format_share_the_wrapped_one_which_keeps_the_rest() {
    let rows = r#"<row r="1"><c r="A1" s="6"/><c r="B1" s="6"/><c r="C1" s="7"/></row>"#;
    let mut editor = editor(with_formats(
        workbook(rows),
        concat!(
            r#"<xf numFmtId="2" fontId="1" fillId="0" borderId="0" xfId="0"><alignment horizontal="center"/><protection locked="0"/></xf>"#,
            r#"<xf numFmtId="2" fontId="1" fillId="0" borderId="0" xfId="0"><protection locked="0"/></xf>"#,
        ),
    ));
    set(&mut editor, "Data!A1", &json!([["a\nb", "c\nd"]]));
    assert!(xml(&editor, STYLES).contains(r#"<cellXfs count="9">"#));
    set(&mut editor, "Data!C1", &json!([["e\nf"]]));
    let indexes = ["A1", "B1", "C1"].map(|reference| style(&editor, reference).unwrap());
    assert_eq!(indexes, ["8", "8", "9"]);
    let formats = xml(&editor, STYLES);
    assert!(formats.contains(r#"<cellXfs count="10">"#), "{formats}");
    let expected = concat!(
        r#"<xf numFmtId="2" fontId="1" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment horizontal="center" wrapText="1"/><protection locked="0"/></xf>"#,
        r#"<xf numFmtId="2" fontId="1" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment wrapText="1"/><protection locked="0"/></xf></cellXfs>"#,
    );
    assert!(formats.contains(expected), "{formats}");
    assert_eq!(editor.findings(), []);
}

#[test]
fn a_new_cell_wraps_in_the_format_of_its_row_or_its_column() {
    let data = r#"<cols><col min="2" max="2" width="9" style="3"/></cols><sheetData><row r="1" s="2" customFormat="1"/></sheetData>"#;
    let mut editor = editor(with_styles(workbook_of(
        SpreadsheetKind::Workbook,
        data,
        "<sheetData/>",
        "",
    )));
    set(&mut editor, "Data!B1", &json!([["a\nb"], ["c\nd"]]));
    for (reference, font) in [("B1", "1"), ("B2", "2")] {
        assert_eq!(format_of(&editor, reference, "fontId"), font);
        assert_eq!(format_of(&editor, reference, "applyAlignment"), "1");
    }
}

#[test]
fn a_table_header_with_a_line_break_wraps_and_renames_its_column() {
    let mut editor = editor(sales());
    set(&mut editor, "Data!B1", &json!([["Net\ntotal"]]));
    assert_eq!(format_of(&editor, "B1", "applyAlignment"), "1");
    let table = root(&editor, TABLE);
    let names: Vec<&str> = super::sheet_children(&table, "tableColumns")
        .filter_map(|column| attribute(column, "", "name"))
        .collect();
    assert_eq!(names, ["Item", "Net_x000a_total", "Qty"]);
    assert_eq!(editor.findings(), []);
}

#[test]
fn a_date_counts_in_the_workbooks_date_system() {
    let mut xlsx = workbook("");
    let main = String::from_utf8(xlsx.package().part_bytes(&part(MAIN)).unwrap()).unwrap();
    let dated = main.replace("<sheets>", r#"<workbookPr date1904="1"/><sheets>"#);
    xlsx.package_mut()
        .set_part_bytes(
            &part(MAIN),
            SpreadsheetKind::Workbook.main_content_type(),
            dated.as_bytes(),
        )
        .unwrap();
    let mut editor = editor(xlsx);
    set(&mut editor, "Data!A1", &json!([[{"date": "1904-01-02"}]]));
    assert_eq!(value(&editor, "A1"), Some("1".to_owned()));
    assert!(
        refusal(
            &mut self::editor(workbook("")),
            &json!({"op": "set_cells", "at": "Data!A1", "values": [[{"date": "1899-12-31"}]]})
        )
        .starts_with("Data!A1 cannot hold 1899-12-31")
    );
}

#[test]
fn a_new_cell_takes_the_format_of_its_row_or_its_column() {
    let data = r#"<cols><col min="2" max="3" width="9" style="3"/></cols><sheetData><row r="1" s="2" customFormat="1"/><row r="2" s="2"/></sheetData>"#;
    let mut editor = editor(with_styles(workbook_of(
        SpreadsheetKind::Workbook,
        data,
        "<sheetData/>",
        "",
    )));
    set(&mut editor, "Data!B1", &json!([[1_i32], [1_i32], [1_i32]]));
    set(&mut editor, "Data!D2", &json!([[1_i32]]));
    assert_eq!(style(&editor, "B1"), Some("2".to_owned()));
    assert_eq!(style(&editor, "B2"), Some("3".to_owned()));
    assert_eq!(style(&editor, "B3"), Some("3".to_owned()));
    assert_eq!(style(&editor, "D2"), None);
}

#[test]
fn clearing_creates_no_cell() {
    let rows = r#"<row r="1"><c r="A1" s="0"><v>1</v></c></row>"#;
    let mut editor = editor(with_styles(workbook(rows)));
    let batch = json!([
        {"op": "clear_cells", "range": "Data!"},
        {"op": "set_cells", "at": "Data!B1", "values": [[null], [null]]},
    ]);
    let applied = run(&mut editor, &batch, false).unwrap();
    assert_eq!(applied.changed.len(), 1);
    assert!(
        xml(&editor, DATA).contains(r#"<sheetData><row r="1"><c r="A1" s="0"/></row></sheetData>"#)
    );
}

#[test]
fn what_no_cell_holds_is_refused() {
    let mut editor = editor(workbook(""));
    assert_eq!(
        refusal(
            &mut editor,
            &json!({"op": "set_cells", "at": "Data!A1", "values": [[{"formula": "SUM(A1"}]]})
        ),
        "Data!A1 cannot hold `SUM(A1`: the formula cannot be read at byte 6: an unclosed parenthesis"
    );
    let operation = WorkbookOperation::SetCells {
        at: CellRange::parse("Data!A1").unwrap(),
        values: vec![vec![CellInput::Number(f64::NAN)]],
    };
    let refused = ready_now(editor.apply(&MemorySystem::new(), &[operation], false)).unwrap_err();
    let (_, error) = refused.operation.unwrap();
    assert_eq!(
        error.to_string(),
        "Data!A1 cannot hold NaN, which is no number"
    );
}

#[test]
fn a_batch_of_another_shape_is_refused() {
    let input = |value: Value| CellInput::from_json(&value);
    let noon = DateTime::new((2026_i32, 12, 17), (12, 0, 0, 0), None);
    assert_eq!(
        input(json!({"date": "2026-12-17T12:00"})).unwrap(),
        CellInput::Date(noon)
    );
    for value in [
        json!({"date": "10:30:00"}),
        json!({"date": "2026-02-30"}),
        json!({"formula": 1_i32}),
        json!({"formula": "A1", "date": "2026-12-17"}),
        json!({}),
        json!([1_i32]),
    ] {
        assert!(matches!(input(value), Err(EditError::Batch(_))));
    }
    for operation in [
        json!({"op": "set_cells", "at": "Data!A1", "values": [1_i32]}),
        json!({"op": "set_cells", "at": "Data!A1"}),
        json!({"op": "clear_cells"}),
        json!({"op": "replace_text"}),
        json!({}),
    ] {
        assert!(matches!(
            WorkbookOperation::from_json(&operation),
            Err(EditError::Batch(_))
        ));
    }
    assert!(matches!(
        WorkbookOperation::batch_from_json(&json!({})),
        Err(EditError::Batch(_))
    ));
}

#[test]
fn runs_share_an_entry_only_with_equal_runs() {
    let run = |text: &str, bold: bool| StringRun {
        bold,
        text: text.to_owned(),
        ..StringRun::default()
    };
    let xlsx = with_strings(
        workbook(""),
        r#"count="0" uniqueCount="2""#,
        r#"<si><t>Net 30</t></si><si><r><rPr><b/><sz val="9"/></rPr><t>Net </t></r><r><t>30</t></r></si>"#,
    );
    let mut session = Session::new(xlsx);
    let runs = [run("Net ", true), run("30", false)];
    assert_eq!(shared_string(&mut session, &runs).unwrap(), 2);
    assert_eq!(shared_string(&mut session, &runs).unwrap(), 2);
    let plain = [run("Net ", false), run("30", false)];
    assert_eq!(shared_string(&mut session, &plain).unwrap(), 0);
    let file = session.into_file().unwrap();
    let table = String::from_utf8(file.package().part_bytes(&part(STRINGS)).unwrap()).unwrap();
    assert!(table.contains(r#"uniqueCount="3""#), "{table}");
    assert!(
        table.ends_with(r#"<si><r><rPr><b/></rPr><t xml:space="preserve">Net </t></r><r><t>30</t></r></si></sst>"#),
        "{table}"
    );
}

#[test]
fn a_dry_run_changes_nothing() {
    let mut editor = editor(workbook(""));
    let before = editor.xlsx().package().to_bytes().unwrap();
    let batch = json!([{"op": "set_cells", "at": "Data!A1", "values": [["a", 1_i32]]}]);
    let applied = run(&mut editor, &batch, true).unwrap();
    assert_eq!(applied.changed.len(), 2);
    assert!(editor.xlsx().package().to_bytes().unwrap() == before);
}

#[test]
fn a_formula_that_may_name_a_renamed_column_and_cannot_be_read_refuses_the_rename() {
    let mut xlsx = sales();
    let other =
        r#"<sheetData><row r="1"><c r="A1"><f>SUM(Sales[Total]</f><v>9</v></c></row></sheetData>"#;
    put(
        &mut xlsx,
        OTHER,
        worksheet::CONTENT_TYPE,
        "worksheet",
        other,
    );
    let mut editor = editor(xlsx);
    let operation = json!({"op": "set_cells", "at": "Data!B1", "values": [["Amount"]]});
    let reason = refusal(&mut editor, &operation);
    assert!(
        reason.starts_with("Other!A1 holds a formula that cannot be read"),
        "{reason}"
    );
}

#[cfg(feature = "strict")]
#[test]
fn a_strict_workbook_is_edited_in_its_class() {
    let rows = r#"<row r="1"><c r="B1"><v>2</v></c><c r="C1"><f>B1*2</f><v>4</v></c></row>"#;
    let bytes = workbook(rows).to_bytes_strict().unwrap();
    let mut editor = editor(Xlsx::from_bytes(bytes, OpenOptions::default()).unwrap());
    let changed = set(
        &mut editor,
        "Data!A1",
        &json!([["a", 5_i32, {"formula": "B1*3"}, {"date": "2026-12-17"}]]),
    );
    assert_eq!(changed.len(), 4);
    assert_eq!(value(&editor, "C1"), Some("15".to_owned()));
    assert_eq!(value(&editor, "D1"), Some("46373".to_owned()));
    for name in [STRINGS, STYLES, DATA] {
        let content = xml(&editor, name);
        assert!(
            content.contains("http://purl.oclc.org/ooxml/spreadsheetml/main")
                && !content.contains("okmark"),
            "{content}"
        );
    }
    assert_eq!(editor.findings(), []);
}

#[cfg(feature = "strict")]
#[test]
fn a_text_with_a_line_break_wraps_its_cell_in_a_strict_workbook() {
    let bytes = workbook("").to_bytes_strict().unwrap();
    let mut editor = editor(Xlsx::from_bytes(bytes, OpenOptions::default()).unwrap());
    set(&mut editor, "Data!A1", &json!([["Net\ntotal"]]));
    assert_eq!(style(&editor, "A1"), Some("1".to_owned()));
    let formats = xml(&editor, STYLES);
    assert!(
        formats.contains("http://purl.oclc.org/ooxml/spreadsheetml/main")
            && formats.contains(r#" applyAlignment="1"><alignment wrapText="1"/></xf></cellXfs>"#),
        "{formats}"
    );
    assert_eq!(editor.findings(), []);
}

/// The editor over a workbook whose `workbook` element holds an element the schema does not have.
fn broken_editor() -> WorkbookEditor {
    let xlsx = workbook_of(
        SpreadsheetKind::Workbook,
        "<sheetData/>",
        "<sheetData/>",
        "<bogus/>",
    );
    let opened = WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false);
    assert_eq!(codes(&opened), [ErrorCode::InvalidChild]);
    opened
}

#[test]
fn a_workbook_part_with_a_broken_list_is_not_asked_to_calculate() {
    let mut editor = broken_editor();
    let text = "_xlfn.XLOOKUP(1,A:A,B:B)";
    set(&mut editor, "Data!D1", &json!([[{"formula": text}]]));
    assert_eq!(formula(&editor, DATA, "D1"), Some(text.to_owned()));
    let main = xml(&editor, MAIN);
    assert!(
        main.contains("<bogus/>") && !main.contains("calcPr"),
        "{main}"
    );
    assert_eq!(codes(&editor), [ErrorCode::InvalidChild]);
}

#[test]
fn a_workbook_part_with_a_broken_list_is_recalculated() {
    let mut editor = broken_editor();
    set(
        &mut editor,
        "Data!A1",
        &json!([[5_i32, {"formula": "A1*2"}]]),
    );
    assert_eq!(value(&editor, "A1"), Some("5".to_owned()));
    assert_eq!(value(&editor, "B1"), Some("10".to_owned()));
    assert_eq!(codes(&editor), [ErrorCode::InvalidChild]);
}

#[test]
fn a_sheet_with_overlapping_merged_ranges_is_edited_outside_them() {
    let data = concat!(
        r#"<sheetData><row r="1"><c r="F1"><f>E1*2</f><v>0</v></c></row></sheetData>"#,
        r#"<mergeCells count="2"><mergeCell ref="A1:B2"/><mergeCell ref="B2:C3"/></mergeCells>"#,
    );
    let xlsx = workbook_of(SpreadsheetKind::Workbook, data, "<sheetData/>", "");
    let mut editor = WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false);
    assert_eq!(codes(&editor), [ErrorCode::OverlappingMergedRanges]);
    set(&mut editor, "Data!E1", &json!([[4_i32]]));
    assert_eq!(value(&editor, "F1"), Some("8".to_owned()));
    assert_eq!(codes(&editor), [ErrorCode::OverlappingMergedRanges]);
}
