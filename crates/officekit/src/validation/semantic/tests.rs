use alloc::collections::BTreeSet;

use officekit_markup::common_simple_types::MeasurementInTwentiethsOfAPoint;
use officekit_markup::spreadsheet::{
    BorderId, Cell, CellFormats, CellValue, ColumnInformation, ColumnWidthFormatting, FillId,
    FontId, Format, FormulaF, FormulaType, HexUnsignedInteger, NumberFormatId, Row,
    SheetInformation, SheetProperties, SheetTabColor, StyleSheet, Table, TableColumn,
    TotalsRowFunctionTypes, WebPublishingItem, WebPublishingItems, WebSourceType, Workbook,
    Worksheet, write as spreadsheet_write,
};
use officekit_markup::wordprocessing::{
    AssociatedHTMLDivID, AssociatedOutlineLevel, BlockContent, BookmarkStart,
    CompatibilitySettings, ContentCellContent, ContentRowContent, CustomCompatibilitySetting,
    DecimalNumberValue, Document, DocumentBody, DocumentFinalSectionProperties, DocumentFootnotes,
    DocumentSettings, Footer, FootnoteContent, FootnoteReference, FourDigitHexadecimalValue,
    GridColumnDefinition, Header, HeaderOrFooterType, HeaderReference, Hyperlink, Paragraph,
    ParagraphBorderBelowIdenticalParagraphsTblWidth, ParagraphContent, ParagraphProperties,
    RadixPointForFieldCodeEvaluation, ReferencedParagraphStyle, SectionPropertiesContent,
    SuggestedFiltering, Table as WordTable, TableCell, TableCellMarginExceptions, TableRow,
    TableWidthUnits, Text, TextRun, TextRunContent, write,
};
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Document as XmlDocument, Element};
use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::package::{DECLARATION, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use officekit_xml::write::{Scope, WriteOptions};
use regex::Regex;

use super::constraint::Constraint;
use super::registry::registrations;
use crate::parts::kinds::PresentationKind;
use crate::pptx::Pptx;
use crate::validation::error::{ErrorCode, Finding, Severity, ValidationError};
use crate::validation::generated::{SCHEMA_TYPES, SEMANTIC_CONSTRAINTS, type_id};
use crate::validation::validator::Validator;

const CALCULATION_CHAIN: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.calcChain+xml";
const COMMENTS: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml";
const DRAWING: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";
const FOOTER: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml";
const GLOSSARY: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.glossary+xml";
const FOOTNOTES: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml";
const HEADER: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml";
const MAIN: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const NUMBERING: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml";
const NAMESPACES: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
     xmlns:w14=\"http://schemas.microsoft.com/office/word/2010/wordml\" \
     xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" mc:Ignorable=\"w14\"";
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const SETTINGS: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml";
const STRICT: ConformanceClass = ConformanceClass::Strict;
const STYLES: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml";
const SHARED_STRINGS: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml";
const SHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const SLIDE: &str = "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";
const SPREADSHEET: &str = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";
const SPREADSHEET_STYLES: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml";
const TABLE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";
const THREADED_COMMENTS: &str = "application/vnd.ms-excel.threadedcomments+xml";
const TRANSITIONAL: ConformanceClass = ConformanceClass::Transitional;
/// The cells and the `shapeId` attributes of two comments.
const TWO_COMMENTS: [(&str, &str); 2] = [("A1", r#"shapeId="1025""#), ("B1", r#"shapeId="1026""#)];
const VALID_CHAIN: &str = r#"<c r="C1" i="1"/>"#;
const VALID_SHEET: &str = r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1"><v>2</v></c><c r="C1"><f>B1*2</f><v>4</v></c></row><row r="2"><c r="A2" t="s"><v>1</v></c></row></sheetData>"#;
const VALID_STRINGS: &str = "<si><t>Hello</t></si><si><t>World</t></si>";
const VML_DRAWING: &str = "application/vnd.openxmlformats-officedocument.vmlDrawing";
/// The namespaces a shape and a picture in a Word document use.
const SHAPES: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\" \
     xmlns:v=\"urn:schemas-microsoft-com:vml\" \
     xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" \
     xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\"";
const TARGETS: [OfficeVersion; 6] = [
    OfficeVersion::Office2010,
    OfficeVersion::Office2013,
    OfficeVersion::Office2016,
    OfficeVersion::Office2019,
    OfficeVersion::Office2021,
    OfficeVersion::Microsoft365,
];
/// The path from a paragraph's container to the content of the text box `boxed` writes.
const TO_BOX: &str = "/w:p[1]/w:r[1]/w:drawing[1]/wp:inline[1]/a:graphic[1]/a:graphicData[1]/\
     wps:wsp[1]/wps:txbx[1]/w:txbxContent[1]";
/// The path from a paragraph's container to the content of the text box `vml_box` writes.
const TO_VML_BOX: &str = "/w:p[1]/w:r[1]/w:pict[1]/v:rect[1]/v:textbox[1]/w:txbxContent[1]";
const WORKBOOK: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";

/// One part of a package: its name, content type, the part it is related
/// from (`None`: the package), the last segment of its relationship type, and
/// its XML.
type Part<'part> = (
    &'part str,
    &'part str,
    Option<&'part str>,
    &'part str,
    String,
);

/// The path of `steps` under `/w:document[1]/w:body[1]` in the main part.
fn in_body(steps: &str) -> String {
    format!("/word/document.xml /w:document[1]/w:body[1]{steps}")
}

/// A package of `parts`, each related from its source in order.
fn package(parts: &[Part<'_>]) -> Package {
    let mut package = Package::new();
    for (name, content_type, source, relationship, xml) in parts {
        let part = PartName::new(name).unwrap();
        package
            .set_part_bytes(&part, content_type, xml.as_bytes())
            .unwrap();
        let from = source.map(|found| PartName::new(found).unwrap());
        package
            .relate(
                from.as_ref(),
                &part,
                &format!("{RELATIONSHIPS}{relationship}"),
            )
            .unwrap();
    }
    package
}

/// Each semantic error at `target`, warnings left out: its code, and its part and path.
fn semantic(package: &Package, target: OfficeVersion) -> Vec<(ErrorCode, String)> {
    Validator::new(target)
        .with_max_errors(0)
        .validate(package, false)
        .errors
        .into_iter()
        .filter(|error| error.code.severity() == Severity::Error)
        .filter(|error| {
            error.code.kind() == Finding::Semantic
                || matches!(
                    error.code,
                    ErrorCode::AttributeCannotBeOmitted
                        | ErrorCode::AttributeValueOutsideConstraint
                )
        })
        .map(|error| {
            let part = error
                .part
                .as_ref()
                .map_or_else(String::new, |name| name.as_str().to_owned());
            (error.code, format!("{part} {}", error.path_text()))
        })
        .collect()
}

/// A Word document whose body holds `body`, its main part related to each of
/// `parts`: name, content type, the last segment of the relationship type,
/// and XML.
fn word_xml(body: &str, parts: &[(&str, &str, &str, String)]) -> Package {
    let mut all: Vec<Part<'_>> = vec![(
        "/word/document.xml",
        MAIN,
        None,
        "officeDocument",
        format!("<w:document {NAMESPACES}><w:body>{body}</w:body></w:document>"),
    )];
    for (name, content_type, relationship, xml) in parts {
        all.push((
            name,
            content_type,
            Some("/word/document.xml"),
            relationship,
            xml.clone(),
        ));
    }
    package(&all)
}

/// The part text of `root`, after the declaration Office writes.
fn xml_of(root: Element) -> String {
    String::from_utf8(XmlDocument::new(DECLARATION, root).to_xml(WriteOptions::default())).unwrap()
}

/// A Word document whose main part is `document`, related to each of `parts`: name, content type,
/// the last segment of the relationship type, and XML.
fn word_document(document: &Document, parts: &[(&str, &str, &str, String)]) -> Package {
    let mut all: Vec<Part<'_>> = vec![(
        "/word/document.xml",
        MAIN,
        None,
        "officeDocument",
        xml_of(write::document(document, &mut Scope::default())),
    )];
    for (name, content_type, relationship, xml) in parts {
        all.push((
            name,
            content_type,
            Some("/word/document.xml"),
            relationship,
            xml.clone(),
        ));
    }
    package(&all)
}

/// A Word document whose body holds `blocks`, its main part related to each of `parts`.
fn word(blocks: Vec<BlockContent>, parts: &[(&str, &str, &str, String)]) -> Package {
    let mut body = DocumentBody::default();
    body.content = blocks;
    let mut document = Document::default();
    document.body = Some(Box::new(body));
    word_document(&document, parts)
}

/// A paragraph with `properties` and no content.
fn paragraph_with(properties: ParagraphProperties) -> BlockContent {
    let mut paragraph = Paragraph::default();
    paragraph.properties = Some(Box::new(properties));
    BlockContent::from(paragraph)
}

/// A paragraph holding `content`.
fn paragraph_of(content: Vec<ParagraphContent>) -> BlockContent {
    let mut paragraph = Paragraph::default();
    paragraph.content = content;
    BlockContent::from(paragraph)
}

/// A run holding `content`.
fn run_of(content: TextRunContent) -> ParagraphContent {
    let mut run = TextRun::default();
    run.content = vec![content];
    ParagraphContent::from(run)
}

/// A Word document of an empty paragraph whose settings part holds `settings`.
fn with_settings(settings: &DocumentSettings) -> Package {
    word(
        vec![BlockContent::from(Paragraph::default())],
        &[(
            "/word/settings.xml",
            SETTINGS,
            "settings",
            xml_of(write::document_settings(settings, &mut Scope::default())),
        )],
    )
}

fn number(value: &str) -> DecimalNumberValue {
    DecimalNumberValue::from(value.to_owned())
}

/// A spreadsheet whose one worksheet is `sheet`, with a styles part of one cell format, and a
/// table part of `column` when given.
fn spreadsheet(sheet: &Worksheet, column: Option<TableColumn>) -> Package {
    let mut information = SheetInformation::default();
    information.id = Some(Box::from("rId1"));
    information.name = Some(Box::from("S"));
    information.sheet_id = Some(Box::from("1"));
    let mut workbook = Workbook::default();
    workbook.sheets.sheet_information = vec![information];
    let mut format = Format::default();
    format.border_id = Some(BorderId::from("0".to_owned()));
    format.fill_id = Some(FillId::from("0".to_owned()));
    format.font_id = Some(FontId::from("0".to_owned()));
    format.num_fmt_id = Some(NumberFormatId::from("0".to_owned()));
    let mut formats = CellFormats::default();
    formats.count = Some(Box::from("1"));
    formats.format = vec![format];
    let mut styles = StyleSheet::default();
    styles.cell_formats = Some(Box::new(formats));
    let mut parts: Vec<Part<'_>> = vec![
        (
            "/xl/workbook.xml",
            WORKBOOK,
            None,
            "officeDocument",
            xml_of(spreadsheet_write::workbook(
                &workbook,
                &mut Scope::default(),
            )),
        ),
        (
            "/xl/worksheets/sheet1.xml",
            SHEET,
            Some("/xl/workbook.xml"),
            "worksheet",
            xml_of(spreadsheet_write::worksheet(sheet, &mut Scope::default())),
        ),
        (
            "/xl/styles.xml",
            SPREADSHEET_STYLES,
            Some("/xl/workbook.xml"),
            "styles",
            xml_of(spreadsheet_write::style_sheet(
                &styles,
                &mut Scope::default(),
            )),
        ),
    ];
    if let Some(table_column) = column {
        let mut table = Table::default();
        table.columns.count = Some(Box::from("1"));
        table.columns.table_column = vec![table_column];
        table.display_name = Some(Box::from("T"));
        table.id = Some(Box::from("1"));
        table.name = Some(Box::from("T"));
        table.r#ref = Some(Box::from("A1:A2"));
        parts.push((
            "/xl/tables/table1.xml",
            TABLE,
            Some("/xl/worksheets/sheet1.xml"),
            "table",
            xml_of(spreadsheet_write::table(&table, &mut Scope::default())),
        ));
    }
    package(&parts)
}

/// A worksheet whose one row, row 1, holds `cells`.
fn sheet_of_cells(cells: Vec<Cell>) -> Worksheet {
    let mut row = Row::default();
    row.cell = cells;
    row.r = Some(Box::from("1"));
    let mut sheet = Worksheet::default();
    sheet.sheet_data.row = vec![row];
    sheet
}

#[test]
fn a_value_one_attribute_must_not_take_is_outside_the_constraint() {
    let in_div = |value: &str| {
        let mut div_id = AssociatedHTMLDivID::default();
        div_id.val = Some(number(value));
        let mut properties = ParagraphProperties::default();
        properties.associated_html_div_id = Some(Box::new(div_id));
        word(vec![paragraph_with(properties)], &[])
    };
    assert_eq!(
        semantic(&in_div("0"), OfficeVersion::Microsoft365),
        [(
            ErrorCode::AttributeValueOutsideConstraint,
            in_body("/w:p[1]/w:pPr[1]/w:divId[1]")
        )]
    );
    assert_eq!(semantic(&in_div("7"), OfficeVersion::Microsoft365), []);
}

#[test]
fn a_hexadecimal_value_is_compared_by_its_number() {
    let mut filter = SuggestedFiltering::default();
    filter.val = Some(FourDigitHexadecimalValue::from("0040".to_owned()));
    let mut settings = DocumentSettings::default();
    settings.suggested_filtering = Some(Box::new(filter));
    assert_eq!(
        semantic(&with_settings(&settings), OfficeVersion::Office2016),
        [(
            ErrorCode::AttributeValueOutsideConstraint,
            "/word/settings.xml /w:settings[1]/w:stylePaneFormatFilter[1]".to_owned()
        )]
    );
}

#[test]
fn a_value_out_of_range_is_outside_the_constraint() {
    let mut level = AssociatedOutlineLevel::default();
    level.val = Some(number("10"));
    let mut properties = ParagraphProperties::default();
    properties.associated_outline_level = Some(Box::new(level));
    let mut identified = Paragraph::default();
    identified.para_id = Some(Box::from("80000001"));
    identified.text_id = Some(Box::from("7FFFFFFF"));
    let package = word(
        vec![paragraph_with(properties), BlockContent::from(identified)],
        &[],
    );
    assert_eq!(
        semantic(&package, OfficeVersion::Office2010),
        [
            (
                ErrorCode::AttributeValueOutsideConstraint,
                in_body("/w:p[1]/w:pPr[1]/w:outlineLvl[1]")
            ),
            (
                ErrorCode::AttributeValueOutsideConstraint,
                in_body("/w:p[2]")
            ),
        ]
    );
}

#[test]
fn a_value_too_long_is_outside_the_constraint() {
    let styled = |length: usize| {
        let mut style = ReferencedParagraphStyle::default();
        style.val = Some("s".repeat(length).into());
        let mut properties = ParagraphProperties::default();
        properties.referenced_paragraph_style = Some(Box::new(style));
        word(vec![paragraph_with(properties)], &[])
    };
    assert_eq!(semantic(&styled(253), OfficeVersion::Office2013), []);
    assert_eq!(
        semantic(&styled(254), OfficeVersion::Office2013),
        [(
            ErrorCode::AttributeValueOutsideConstraint,
            in_body("/w:p[1]/w:pPr[1]/w:pStyle[1]")
        )]
    );
}

#[test]
fn a_value_off_its_pattern_is_outside_the_constraint() {
    let mut symbol = RadixPointForFieldCodeEvaluation::default();
    symbol.val = Some(Box::from("ab"));
    let mut settings = DocumentSettings::default();
    settings.radix_point_for_field_code_evaluation = Some(Box::new(symbol));
    assert_eq!(
        semantic(&with_settings(&settings), OfficeVersion::Office2019),
        [(
            ErrorCode::AttributeValueOutsideConstraint,
            "/word/settings.xml /w:settings[1]/w:decimalSymbol[1]".to_owned()
        )]
    );
}

#[test]
fn a_bookmark_id_held_twice_is_reported_once_on_the_last() {
    let bookmark = |id: &str, name: &str| {
        let mut start = BookmarkStart::default();
        start.id = Some(number(id));
        start.name = Some(Box::from(name));
        paragraph_of(vec![ParagraphContent::from(start)])
    };
    let package = word(
        vec![bookmark("1", "a"), bookmark("1", "b"), bookmark("2", "c")],
        &[],
    );
    assert_eq!(
        semantic(&package, OfficeVersion::Office2013),
        [
            (
                ErrorCode::DuplicateAttributeValue,
                in_body("/w:p[2]/w:bookmarkStart[1]")
            ),
            (
                ErrorCode::RangeStartWithoutEnd,
                in_body("/w:p[1]/w:bookmarkStart[1]")
            ),
            (
                ErrorCode::RangeStartWithoutEnd,
                in_body("/w:p[2]/w:bookmarkStart[1]")
            ),
            (
                ErrorCode::RangeStartWithoutEnd,
                in_body("/w:p[3]/w:bookmarkStart[1]")
            ),
        ]
    );
}

#[test]
fn a_footnote_reference_to_a_missing_footnote_is_reported() {
    let footnote = |id: &str| {
        let mut footnote = FootnoteContent::default();
        footnote.content = vec![BlockContent::from(Paragraph::default())];
        footnote.id = Some(number(id));
        footnote
    };
    let mut footnotes = DocumentFootnotes::default();
    footnotes.footnote_content = vec![footnote("-1"), footnote("0")];
    let reference = |id: &str| {
        let mut reference = FootnoteReference::default();
        reference.id = Some(number(id));
        run_of(TextRunContent::from(reference))
    };
    let package = word(
        vec![paragraph_of(vec![reference("9"), reference("0")])],
        &[(
            "/word/footnotes.xml",
            FOOTNOTES,
            "footnotes",
            xml_of(write::document_footnotes(&footnotes, &mut Scope::default())),
        )],
    );
    assert_eq!(
        semantic(&package, OfficeVersion::Microsoft365),
        [(
            ErrorCode::ReferencedElementNotFound,
            in_body("/w:p[1]/w:r[1]/w:footnoteReference[1]")
        )]
    );
}

#[test]
fn an_id_naming_no_relationship_is_reported() {
    let mut text = Text::default();
    text.value = Box::from("x");
    let mut hyperlink = Hyperlink::default();
    hyperlink.content = vec![run_of(TextRunContent::from(text))];
    hyperlink.id = Some(Box::from("rId99"));
    let package = word(
        vec![paragraph_of(vec![ParagraphContent::from(hyperlink)])],
        &[],
    );
    assert_eq!(
        semantic(&package, OfficeVersion::Office2016),
        [(
            ErrorCode::RelationshipNotFound,
            in_body("/w:p[1]/w:hyperlink[1]")
        )]
    );
}

#[test]
fn a_relationship_whose_target_names_no_part_hides_no_other_id() {
    let body = "<w:p><w:hyperlink r:id=\"rId1\"><w:r><w:t>x</w:t></w:r></w:hyperlink></w:p>";
    let mut written = word_xml(body, &[]);
    let main = PartName::new("/word/document.xml").unwrap();
    written
        .set_part_bytes(
            &PartName::new(&main.relationships_part()).unwrap(),
            "application/vnd.openxmlformats-package.relationships+xml",
            format!(
                "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
                 <Relationship Id=\"rId1\" Type=\"{RELATIONSHIPS}hyperlink\" Target=\"https://example.org/\" TargetMode=\"External\"/>\
                 <Relationship Id=\"rId2\" Type=\"{RELATIONSHIPS}image\" Target=\"media/\"/>\
                 </Relationships>"
            )
            .as_bytes(),
        )
        .unwrap();
    let package = Package::from_bytes(written.to_bytes().unwrap()).unwrap();
    assert_eq!(semantic(&package, OfficeVersion::Microsoft365), []);
}

#[test]
fn a_header_reference_naming_a_footer_relationship_is_reported() {
    let mut footer = Footer::default();
    footer.content = vec![BlockContent::from(Paragraph::default())];
    let mut header = Header::default();
    header.content = vec![BlockContent::from(Paragraph::default())];
    let reference = |kind: &str, id: &str| {
        let mut reference = HeaderReference::default();
        reference.id = Some(Box::from(id));
        reference.r#type = Some(HeaderOrFooterType::from(kind.to_owned()));
        SectionPropertiesContent::from(reference)
    };
    let mut section = DocumentFinalSectionProperties::default();
    section.content = vec![reference("default", "rId1"), reference("first", "rId2")];
    let mut body = DocumentBody::default();
    body.document_final_section_properties = Some(Box::new(section));
    let mut document = Document::default();
    document.body = Some(Box::new(body));
    let parts = [
        (
            "/word/footer1.xml",
            FOOTER,
            "footer",
            xml_of(write::footer(&footer, &mut Scope::default())),
        ),
        (
            "/word/header1.xml",
            HEADER,
            "header",
            xml_of(write::header(&header, &mut Scope::default())),
        ),
    ];
    assert_eq!(
        semantic(&word_document(&document, &parts), OfficeVersion::Office2021),
        [(
            ErrorCode::WrongRelationshipType,
            in_body("/w:sectPr[1]/w:headerReference[1]")
        )]
    );
}

#[test]
fn a_required_attribute_left_out_cannot_be_omitted() {
    let mut bottom = ParagraphBorderBelowIdenticalParagraphsTblWidth::default();
    bottom.r#type = Some(TableWidthUnits::from("dxa".to_owned()));
    let mut margins = TableCellMarginExceptions::default();
    margins.paragraph_border_below_identical_paragraphs_tbl_width = Some(Box::new(bottom));
    let mut column = GridColumnDefinition::default();
    column.w = Some(MeasurementInTwentiethsOfAPoint::from("10".to_owned()));
    let mut cell = TableCell::default();
    cell.content = vec![BlockContent::from(Paragraph::default())];
    let mut row = TableRow::default();
    row.content = vec![ContentCellContent::from(cell)];
    let mut table = WordTable::default();
    table.content_row_content = vec![ContentRowContent::from(row)];
    table.grid.column_definition = vec![column];
    table.properties.table_cell_margin_exceptions = Some(Box::new(margins));
    assert_eq!(
        semantic(
            &word(vec![BlockContent::from(table)], &[]),
            OfficeVersion::Office2010
        ),
        [(
            ErrorCode::AttributeCannotBeOmitted,
            in_body("/w:tbl[1]/w:tblPr[1]/w:tblCellMar[1]/w:bottom[1]")
        )]
    );
}

#[test]
fn a_value_the_other_attribute_does_not_allow_conflicts_with_it() {
    let mut setting = CustomCompatibilitySetting::default();
    setting.name = Some(Box::from("compatibilityMode"));
    setting.uri = Some(Box::from("http://schemas.microsoft.com/office/word"));
    setting.val = Some(Box::from("13"));
    let mut compatibility = CompatibilitySettings::default();
    compatibility.custom_compatibility_setting = vec![setting];
    let mut settings = DocumentSettings::default();
    settings.compatibility_settings = Some(Box::new(compatibility));
    assert_eq!(
        semantic(&with_settings(&settings), OfficeVersion::Office2013),
        [(
            ErrorCode::AttributeValueConflictsWithAnother,
            "/word/settings.xml /w:settings[1]/w:compat[1]/w:compatSetting[1]".to_owned()
        )]
    );
}

#[test]
fn two_mutually_exclusive_attributes_are_reported() {
    let mut color = SheetTabColor::default();
    color.rgb = Some(HexUnsignedInteger::from("FF0000FF".to_owned()));
    color.theme = Some(Box::from("1"));
    let mut properties = SheetProperties::default();
    properties.sheet_tab_color = Some(Box::new(color));
    let mut sheet = Worksheet::default();
    sheet.sheet_properties = Some(Box::new(properties));
    assert_eq!(
        semantic(&spreadsheet(&sheet, None), OfficeVersion::Microsoft365),
        [(
            ErrorCode::MutuallyExclusiveAttributes,
            "/xl/worksheets/sheet1.xml /x:worksheet[1]/x:sheetPr[1]/x:tabColor[1]".to_owned()
        )]
    );
}

#[test]
fn a_minimum_above_its_maximum_exceeds_it() {
    let mut column = ColumnWidthFormatting::default();
    column.max = Some(Box::from("2"));
    column.min = Some(Box::from("5"));
    column.width = Some(Box::from("9"));
    let mut columns = ColumnInformation::default();
    columns.column_width_formatting = vec![column];
    let mut sheet = Worksheet::default();
    sheet.column_information = vec![columns];
    assert_eq!(
        semantic(&spreadsheet(&sheet, None), OfficeVersion::Office2016),
        [(
            ErrorCode::AttributeValueExceedsAnother,
            "/xl/worksheets/sheet1.xml /x:worksheet[1]/x:cols[1]/x:col[1]".to_owned()
        )]
    );
}

#[test]
fn a_shared_formula_requires_its_index() {
    let mut formula = FormulaF::default();
    formula.r#ref = Some(Box::from("B1:B2"));
    formula.t = Some(FormulaType::from("shared".to_owned()));
    formula.value = Box::from("A1");
    let mut cell = Cell::default();
    cell.formula_f = Some(Box::new(formula));
    cell.r = Some(Box::from("B1"));
    assert_eq!(
        semantic(
            &spreadsheet(&sheet_of_cells(vec![cell]), None),
            OfficeVersion::Office2019
        ),
        [(
            ErrorCode::AttributeRequiredForValue,
            "/xl/worksheets/sheet1.xml /x:worksheet[1]/x:sheetData[1]/x:row[1]/x:c[1]/x:f[1]"
                .to_owned()
        )]
    );
}

#[test]
fn a_source_range_must_be_absent_unless_the_source_is_a_range() {
    let mut item = WebPublishingItem::default();
    item.destination_file = Some(Box::from("f.htm"));
    item.div_id = Some(Box::from("d"));
    item.id = Some(Box::from("1"));
    item.source_ref = Some(Box::from("A1"));
    item.source_type = Some(WebSourceType::from("sheet".to_owned()));
    let mut items = WebPublishingItems::default();
    items.count = Some(Box::from("1"));
    items.web_publishing_item = vec![item];
    let mut sheet = Worksheet::default();
    sheet.web_publishing_items = Some(Box::new(items));
    assert_eq!(
        semantic(&spreadsheet(&sheet, None), OfficeVersion::Office2021),
        [(
            ErrorCode::AttributeMustBeAbsentUnlessValue,
            "/xl/worksheets/sheet1.xml /x:worksheet[1]/x:webPublishItems[1]/x:webPublishItem[1]"
                .to_owned()
        )]
    );
}

#[test]
fn a_totals_label_must_be_absent_for_a_custom_function() {
    let mut column = TableColumn::default();
    column.id = Some(Box::from("1"));
    column.name = Some(Box::from("C"));
    column.totals_row_function = Some(TotalsRowFunctionTypes::from("custom".to_owned()));
    column.totals_row_label = Some(Box::from("x"));
    assert_eq!(
        semantic(
            &spreadsheet(&Worksheet::default(), Some(column)),
            OfficeVersion::Office2010
        ),
        [(
            ErrorCode::AttributeMustBeAbsentForValue,
            "/xl/tables/table1.xml /x:table[1]/x:tableColumns[1]/x:tableColumn[1]".to_owned()
        )]
    );
}

#[test]
fn a_style_index_past_the_cell_formats_is_reported() {
    let styled = |reference: &str, style: &str| {
        let mut value = CellValue::default();
        value.value = Box::from("1");
        let mut cell = Cell::default();
        cell.r = Some(Box::from(reference));
        cell.s = Some(Box::from(style));
        cell.value = Some(Box::new(value));
        cell
    };
    let sheet = sheet_of_cells(vec![styled("A1", "5"), styled("B1", "0")]);
    assert_eq!(
        semantic(&spreadsheet(&sheet, None), OfficeVersion::Microsoft365),
        [(
            ErrorCode::IndexedElementNotFound,
            "/xl/worksheets/sheet1.xml /x:worksheet[1]/x:sheetData[1]/x:row[1]/x:c[1]".to_owned()
        )]
    );
}

#[test]
fn the_table_holds_every_registration_sorted_by_type() {
    assert_eq!(SEMANTIC_CONSTRAINTS.len(), 1021);
    let types: BTreeSet<u16> = SEMANTIC_CONSTRAINTS.iter().map(|row| row.type_id).collect();
    assert_eq!(types.len(), 478);
    assert!(
        SEMANTIC_CONSTRAINTS
            .windows(2)
            .all(|pair| matches!(pair, [left, right] if left.type_id <= right.type_id))
    );
    for row in SEMANTIC_CONSTRAINTS {
        assert!(SCHEMA_TYPES.get(usize::from(row.type_id)).is_some());
        if let Constraint::ValuePattern {
            attribute: _attribute,
            pattern,
        } = row.constraint
        {
            assert!(Regex::new(pattern).is_ok(), "{pattern}");
        }
    }
    let bookmark = type_id("w:CT_Bookmark/w:bookmarkStart").unwrap();
    assert_eq!(registrations(bookmark).len(), 2);
}

/// The styles part of a Word document: a paragraph style `Normal`, a character style `Strong`,
/// and `more`.
fn styles(more: &str) -> (&'static str, &'static str, &'static str, String) {
    (
        "/word/styles.xml",
        STYLES,
        "styles",
        format!(
            "<w:styles {NAMESPACES}><w:style w:type=\"paragraph\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>\
             <w:style w:type=\"character\" w:styleId=\"Strong\"><w:name w:val=\"Strong\"/></w:style>{more}</w:styles>"
        ),
    )
}

/// Each finding's code and place, with whether it is a warning.
fn findings(package: &Package) -> Vec<(ErrorCode, bool, String)> {
    Validator::new(OfficeVersion::Microsoft365)
        .with_max_errors(0)
        .validate(package, false)
        .errors
        .into_iter()
        .filter(|error| error.code.kind() == Finding::Semantic)
        .map(|error| {
            let part = error
                .part
                .as_ref()
                .map_or_else(String::new, |name| name.as_str().to_owned());
            (
                error.code,
                error.code.severity() == Severity::Warning,
                format!("{part} {}", error.path_text()),
            )
        })
        .collect()
}

#[test]
fn a_list_number_naming_no_list_is_an_error_and_0_names_none() {
    let numbering = format!(
        "<w:numbering {NAMESPACES}><w:abstractNum w:abstractNumId=\"0\"><w:lvl w:ilvl=\"0\"/></w:abstractNum>\
         <w:num w:numId=\"1\"><w:abstractNumId w:val=\"9\"/></w:num>\
         <w:num w:numId=\"2\"><w:abstractNumId w:val=\"0\"/></w:num></w:numbering>"
    );
    let list = |id: &str| {
        format!("<w:p><w:pPr><w:numPr><w:numId w:val=\"{id}\"/></w:numPr></w:pPr></w:p>")
    };
    let package = word_xml(
        &format!("{}{}{}", list("7"), list("0"), list("2")),
        &[("/word/numbering.xml", NUMBERING, "numbering", numbering)],
    );
    assert_eq!(
        findings(&package),
        [
            (
                ErrorCode::ReferencedElementNotFound,
                false,
                in_body("/w:p[1]/w:pPr[1]/w:numPr[1]/w:numId[1]")
            ),
            (
                ErrorCode::ReferencedElementNotFound,
                false,
                "/word/numbering.xml /w:numbering[1]/w:num[1]/w:abstractNumId[1]".to_owned()
            ),
        ]
    );
}

#[test]
fn a_missing_style_and_a_style_of_another_type_are_warnings() {
    let package = word_xml(
        "<w:p><w:pPr><w:pStyle w:val=\"Missing\"/></w:pPr></w:p>\
         <w:p><w:pPr><w:pStyle w:val=\"Strong\"/></w:pPr><w:r><w:rPr><w:rStyle w:val=\"Strong\"/></w:rPr></w:r></w:p>\
         <w:p><w:pPr><w:pStyle w:val=\"Normal\"/></w:pPr></w:p>",
        &[styles(
            "<w:style w:type=\"paragraph\" w:styleId=\"Quote\"><w:name w:val=\"Quote\"/><w:basedOn w:val=\"Gone\"/></w:style>",
        )],
    );
    let found = findings(&package);
    assert_eq!(
        found,
        [
            (
                ErrorCode::ReferencedStyleNotFound,
                true,
                in_body("/w:p[1]/w:pPr[1]/w:pStyle[1]")
            ),
            (
                ErrorCode::ReferencedStyleWrongType,
                true,
                in_body("/w:p[2]/w:pPr[1]/w:pStyle[1]")
            ),
            (
                ErrorCode::ReferencedStyleNotFound,
                true,
                "/word/styles.xml /w:styles[1]/w:style[3]/w:basedOn[1]".to_owned()
            ),
        ]
    );
    let validation = Validator::new(OfficeVersion::Microsoft365).validate(&package, false);
    let strict = Validator::new(OfficeVersion::Microsoft365).validate(&package, true);
    assert!(
        validation
            .errors
            .iter()
            .filter(|error| error.code.severity() == Severity::Error)
            .all(|error| error.code.kind() != Finding::Semantic)
    );
    assert!(!strict.passed);
}

#[test]
fn a_style_without_a_type_is_a_paragraph_style_and_next_counts_only_on_one() {
    let package = word_xml(
        "<w:p><w:pPr><w:pStyle w:val=\"Untyped\"/></w:pPr></w:p>",
        &[styles(
            "<w:style w:styleId=\"Untyped\"><w:name w:val=\"Untyped\"/></w:style>\
             <w:style w:type=\"table\" w:styleId=\"Grid\"><w:name w:val=\"Grid\"/><w:next w:val=\"Grid\"/></w:style>\
             <w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/><w:next w:val=\"Strong\"/></w:style>",
        )],
    );
    assert_eq!(
        findings(&package),
        [(
            ErrorCode::ReferencedStyleWrongType,
            true,
            "/word/styles.xml /w:styles[1]/w:style[5]/w:next[1]".to_owned()
        )]
    );
}

#[test]
fn a_glossary_style_is_found_in_the_glossary_s_own_styles() {
    let paragraph =
        |style: &str| format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr></w:p>");
    let glossary = format!(
        "<w:glossaryDocument {NAMESPACES}><w:docParts><w:docPart><w:docPartPr><w:name w:val=\"part\"/></w:docPartPr>\
         <w:docPartBody>{}</w:docPartBody></w:docPart></w:docParts></w:glossaryDocument>",
        paragraph("Entry")
    );
    let glossary_styles = format!(
        "<w:styles {NAMESPACES}><w:style w:type=\"paragraph\" w:styleId=\"Entry\"><w:name w:val=\"Entry\"/></w:style></w:styles>"
    );
    let (styles_name, styles_type, _, styles_xml) = styles("");
    let package = package(&[
        (
            "/word/document.xml",
            MAIN,
            None,
            "officeDocument",
            format!(
                "<w:document {NAMESPACES}><w:body>{}</w:body></w:document>",
                paragraph("Entry")
            ),
        ),
        (
            styles_name,
            styles_type,
            Some("/word/document.xml"),
            "styles",
            styles_xml,
        ),
        (
            "/word/glossary/document.xml",
            GLOSSARY,
            Some("/word/document.xml"),
            "glossaryDocument",
            glossary,
        ),
        (
            "/word/glossary/styles.xml",
            STYLES,
            Some("/word/glossary/document.xml"),
            "styles",
            glossary_styles,
        ),
    ]);
    assert_eq!(
        findings(&package),
        [(
            ErrorCode::ReferencedStyleNotFound,
            true,
            in_body("/w:p[1]/w:pPr[1]/w:pStyle[1]")
        )]
    );
}

#[test]
fn a_range_start_and_end_pair_in_document_order() {
    let package = word_xml(
        "<w:p><w:bookmarkStart w:id=\"1\" w:name=\"a\"/><w:bookmarkEnd w:id=\"1\"/>\
         <w:bookmarkEnd w:id=\"2\"/><w:bookmarkStart w:id=\"2\" w:name=\"b\"/>\
         <w:permStart w:id=\"5\"/><w:permEnd w:id=\"5\"/><w:permEnd w:id=\"6\"/></w:p>",
        &[],
    );
    assert_eq!(
        findings(&package),
        [
            (
                ErrorCode::RangeEndWithoutStart,
                false,
                in_body("/w:p[1]/w:bookmarkEnd[2]")
            ),
            (
                ErrorCode::RangeEndWithoutStart,
                false,
                in_body("/w:p[1]/w:permEnd[2]")
            ),
            (
                ErrorCode::RangeStartWithoutEnd,
                false,
                in_body("/w:p[1]/w:bookmarkStart[2]")
            ),
        ]
    );
}

#[test]
fn a_move_needs_its_counterpart_and_moves_of_one_direction_do_not_overlap() {
    let start = |kind: &str, id: &str, name: &str| {
        format!("<w:{kind}RangeStart w:id=\"{id}\" w:author=\"A\" w:name=\"{name}\"/>")
    };
    let end = |kind: &str, id: &str| format!("<w:{kind}RangeEnd w:id=\"{id}\"/>");
    let package = word_xml(
        &format!(
            "<w:p>{}{}{}{}{}{}{}{}</w:p>",
            start("moveFrom", "1", "kept"),
            end("moveFrom", "1"),
            start("moveTo", "2", "kept"),
            end("moveTo", "2"),
            start("moveFrom", "3", "lost"),
            start("moveFrom", "4", "lost"),
            end("moveFrom", "3"),
            end("moveFrom", "4"),
        ),
        &[],
    );
    assert_eq!(
        findings(&package),
        [
            (
                ErrorCode::RangesOverlap,
                false,
                in_body("/w:p[1]/w:moveFromRangeStart[3]")
            ),
            (
                ErrorCode::CounterpartNotFound,
                false,
                in_body("/w:p[1]/w:moveFromRangeStart[2]")
            ),
            (
                ErrorCode::CounterpartNotFound,
                false,
                in_body("/w:p[1]/w:moveFromRangeStart[3]")
            ),
        ]
    );
}

#[test]
fn a_custom_xml_range_encloses_custom_xml_and_a_moved_one_lies_in_a_move() {
    let package = word_xml(
        "<w:customXmlInsRangeStart w:id=\"1\" w:author=\"A\"/><w:p/><w:customXmlInsRangeEnd w:id=\"1\"/>\
         <w:customXmlDelRangeStart w:id=\"2\" w:author=\"A\"/><w:customXml w:element=\"x\"><w:p/></w:customXml><w:customXmlDelRangeEnd w:id=\"2\"/>\
         <w:customXmlMoveFromRangeStart w:id=\"3\" w:author=\"A\"/><w:customXml w:element=\"y\"><w:p/></w:customXml><w:customXmlMoveFromRangeEnd w:id=\"3\"/>",
        &[],
    );
    assert_eq!(
        findings(&package),
        [
            (
                ErrorCode::RangeWithoutMarkup,
                false,
                in_body("/w:customXmlInsRangeStart[1]")
            ),
            (
                ErrorCode::RangeOutsideMove,
                false,
                in_body("/w:customXmlMoveFromRangeStart[1]")
            ),
        ]
    );
}

/// A workbook of `sheets`, each the content of its worksheet, named `Sheet1`, `Sheet2` and so on
/// with the `sheetId` of its place, then `names` after the sheet list, with a shared string table
/// of `strings` and a calculation chain of `chain` when given.
fn workbook(sheets: &[&str], names: &str, strings: Option<&str>, chain: Option<&str>) -> Package {
    let main = "/xl/workbook.xml";
    let paths: Vec<String> = (1..=sheets.len())
        .map(|place| format!("/xl/worksheets/sheet{place}.xml"))
        .collect();
    let list = (1..=sheets.len())
        .map(|place| {
            format!("<sheet name=\"Sheet{place}\" sheetId=\"{place}\" r:id=\"rId{place}\"/>")
        })
        .collect::<Vec<_>>()
        .concat();
    let mut parts: Vec<Part<'_>> = vec![(
        main,
        WORKBOOK,
        None,
        "officeDocument",
        format!("<workbook {SPREADSHEET}><sheets>{list}</sheets>{names}</workbook>"),
    )];
    for (path, content) in paths.iter().zip(sheets) {
        parts.push((
            path,
            SHEET,
            Some(main),
            "worksheet",
            format!("<worksheet {SPREADSHEET}>{content}</worksheet>"),
        ));
    }
    if let Some(items) = strings {
        parts.push((
            "/xl/sharedStrings.xml",
            SHARED_STRINGS,
            Some(main),
            "sharedStrings",
            format!("<sst {SPREADSHEET}>{items}</sst>"),
        ));
    }
    if let Some(entries) = chain {
        parts.push((
            "/xl/calcChain.xml",
            CALCULATION_CHAIN,
            Some(main),
            "calcChain",
            format!("<calcChain {SPREADSHEET}>{entries}</calcChain>"),
        ));
    }
    package(&parts)
}

/// A workbook of the one sheet `content`, with no shared string table and no calculation chain.
fn one_sheet(content: &str) -> Package {
    workbook(&[content], "", None, None)
}

/// A workbook of one sheet whose rows are `rows`.
fn rows(rows: &str) -> Package {
    one_sheet(&format!("<sheetData>{rows}</sheetData>"))
}

/// Every finding of every pass at `target`, as `officekit validate` prints it.
fn lines_at(package: &Package, target: OfficeVersion) -> Vec<String> {
    Validator::new(target)
        .with_max_errors(0)
        .validate(package, false)
        .errors
        .iter()
        .map(ValidationError::line)
        .collect()
}

fn lines(package: &Package) -> Vec<String> {
    lines_at(package, OfficeVersion::Microsoft365)
}

#[test]
fn a_valid_workbook_has_no_finding() {
    let valid = workbook(&[VALID_SHEET], "", Some(VALID_STRINGS), Some(VALID_CHAIN));
    assert_eq!(lines(&valid), [""; 0]);
}

#[test]
fn a_shared_string_index_past_the_table_is_reported() {
    let sheet = VALID_SHEET.replace(
        r#"<c r="A1" t="s"><v>0</v></c>"#,
        r#"<c r="A1" t="s"><v>99</v></c>"#,
    );
    assert_eq!(
        lines(&workbook(
            &[&sheet],
            "",
            Some(VALID_STRINGS),
            Some(VALID_CHAIN)
        )),
        [
            "/xl/worksheets/sheet1.xml /worksheet[1]/sheetData[1]/row[1]/c[1]: semantic IndexedElementNotFound: v refers to x:si number 99 of the part /xl/sharedStrings.xml, which does not exist"
        ]
    );
}

#[test]
fn a_shared_string_cell_of_a_workbook_with_no_table_is_reported() {
    assert_eq!(
        lines(&rows(r#"<row r="1"><c r="A1" t="s"><v>0</v></c></row>"#)),
        [
            "/xl/worksheets/sheet1.xml /worksheet[1]/sheetData[1]/row[1]/c[1]: semantic IndexedElementNotFound: v refers to x:si number 0 of the part /WorkbookPart/SharedStringTablePart, which does not exist"
        ]
    );
}

#[test]
fn a_row_not_above_the_one_before_it_is_reported() {
    for (first, second) in [(3_u32, 2_u32), (2, 2)] {
        assert_eq!(
            lines(&rows(&format!(
                r#"<row r="{first}"><c r="A{first}"><v>1</v></c></row><row r="{second}"><c r="A{second}"><v>1</v></c></row>"#
            ))),
            [format!(
                "/xl/worksheets/sheet1.xml /worksheet[1]/sheetData[1]/row[2]: semantic RowOutOfOrder: the row {second} follows the row {first}"
            )]
        );
    }
}

#[test]
fn a_cell_outside_its_row_is_reported_by_that_rule_alone() {
    assert_eq!(
        lines(&rows(r#"<row r="2"><c r="A3"><v>1</v></c></row>"#)),
        [
            "/xl/worksheets/sheet1.xml /worksheet[1]/sheetData[1]/row[1]/c[1]: semantic CellOutsideRow: the cell A3 is in the row 2"
        ]
    );
    assert_eq!(
        lines(&rows(
            r#"<row r="2"><c r="C2"><v>1</v></c><c r="C3"><v>1</v></c><c r="D2"><v>1</v></c></row>"#
        )),
        [
            "/xl/worksheets/sheet1.xml /worksheet[1]/sheetData[1]/row[1]/c[2]: semantic CellOutsideRow: the cell C3 is in the row 2"
        ]
    );
}

#[test]
fn a_reference_two_cells_of_a_row_share_is_reported_on_the_later_cell_once() {
    assert_eq!(
        lines(&rows(
            r#"<row r="1"><c r="A1"><v>1</v></c><c r="A1"><v>2</v></c></row>"#
        )),
        [
            "/xl/worksheets/sheet1.xml /worksheet[1]/sheetData[1]/row[1]/c[2]: semantic DuplicateAttributeValue: the attribute r has the value \"A1\", which another element already has"
        ]
    );
    assert_eq!(
        lines(&rows(
            r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c><c r="A1"><v>3</v></c></row>"#
        )),
        [
            "/xl/worksheets/sheet1.xml /worksheet[1]/sheetData[1]/row[1]/c[3]: semantic DuplicateAttributeValue: the attribute r has the value \"A1\", which another element already has"
        ]
    );
}

#[test]
fn a_cell_left_of_the_one_before_it_is_reported_at_every_target() {
    let package = rows(r#"<row r="1"><c r="C1"><v>1</v></c><c r="A1"><v>2</v></c></row>"#);
    for target in [
        OfficeVersion::Office2010,
        OfficeVersion::Office2013,
        OfficeVersion::Office2016,
        OfficeVersion::Office2019,
        OfficeVersion::Office2021,
        OfficeVersion::Microsoft365,
    ] {
        assert_eq!(
            lines_at(&package, target),
            [
                "/xl/worksheets/sheet1.xml /worksheet[1]/sheetData[1]/row[1]/c[2]: semantic CellOutOfOrder: the cell A1 follows a cell of the column C"
            ]
        );
    }
}

#[test]
fn a_sparse_sheet_and_rows_and_cells_with_no_reference_are_in_order() {
    assert_eq!(
        lines(&rows(
            r#"<row r="1"><c r="A1"/><c r="C1"/><c r="XFD1"/></row><row r="5"><c r="A5"/><c r="C5"/><c r="XFD5"/></row><row r="9"><c r="A9"/><c r="C9"/><c r="XFD9"/></row>"#
        )),
        [""; 0]
    );
    assert_eq!(
        lines(&rows(
            r#"<row r="1"><c r="A1"><v>1</v></c></row><row><c><v>1</v></c><c><v>2</v></c></row><row r="2"><c r="A2"><v>1</v></c></row>"#
        )),
        [""; 0]
    );
}

/// A sheet with no cell and the merged ranges `ranges`.
fn merges(ranges: &[&str]) -> Package {
    let cells = ranges
        .iter()
        .map(|range| format!("<mergeCell ref=\"{range}\"/>"))
        .collect::<Vec<_>>()
        .concat();
    one_sheet(&format!(
        "<sheetData/><mergeCells count=\"{}\">{cells}</mergeCells>",
        ranges.len()
    ))
}

#[test]
fn a_merged_range_over_an_earlier_one_is_reported_once_on_the_later() {
    for (ranges, place, message) in [
        (
            ["A1:B2", "B2:C3"].as_slice(),
            2_u32,
            "the merged range B2:C3 overlaps the merged range A1:B2",
        ),
        (
            ["B2:C3", "A1:B2"].as_slice(),
            2,
            "the merged range A1:B2 overlaps the merged range B2:C3",
        ),
        (
            ["A1:B2", "D1:E2", "B2:D2"].as_slice(),
            3,
            "the merged range B2:D2 overlaps the merged range A1:B2",
        ),
    ] {
        assert_eq!(
            lines(&merges(ranges)),
            [format!(
                "/xl/worksheets/sheet1.xml /worksheet[1]/mergeCells[1]/mergeCell[{place}]: semantic OverlappingMergedRanges: {message}"
            )]
        );
    }
}

#[test]
fn merged_ranges_that_touch_do_not_overlap() {
    assert_eq!(lines(&merges(&["A1:B2", "C1:D2", "A3:D3"])), [""; 0]);
}

#[test]
fn a_number_cell_that_holds_no_number_is_reported() {
    for cell_type in ["", " t=\"n\""] {
        assert_eq!(
            lines(&rows(&format!(
                r#"<row r="1"><c r="A1"{cell_type}><v>abc</v></c></row>"#
            ))),
            [
                "/xl/worksheets/sheet1.xml /worksheet[1]/sheetData[1]/row[1]/c[1]: semantic NumberCellNotNumber: the cell A1 holds \"abc\", which is no number"
            ]
        );
    }
}

#[test]
fn a_number_in_every_form_is_a_number() {
    assert_eq!(
        lines(&rows(
            r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>-3.5</v></c><c r="C1"><v>1E3</v></c><c r="D1"><v>1.0E-7</v></c></row>"#
        )),
        [""; 0]
    );
}

#[test]
fn a_missing_an_empty_and_an_unread_value_have_no_finding() {
    assert_eq!(
        lines(&rows(
            r#"<row r="1"><c r="A1" t="s"/><c r="B1" t="s"><v>x</v></c><c r="C1"><v></v></c></row>"#
        )),
        [""; 0]
    );
}

/// `VALID_SHEET`'s workbook with the calculation chain `chain`.
fn chained(chain: &str) -> Package {
    workbook(&[VALID_SHEET], "", Some(VALID_STRINGS), Some(chain))
}

#[test]
fn a_calculation_chain_entry_on_a_cell_with_no_formula_is_reported() {
    assert_eq!(
        lines(&chained(r#"<c r="C1" i="1"/><c r="A2" i="1"/>"#)),
        [
            "/xl/calcChain.xml /calcChain[1]/c[2]: semantic CalculationChainCellWithoutFormula: the calculation chain names the cell A2 of the sheet Sheet1, which holds no formula"
        ]
    );
}

#[test]
fn a_calculation_chain_entry_on_no_sheet_is_reported_once_as_a_missing_sheet() {
    assert_eq!(
        lines(&chained(r#"<c r="C1" i="7"/>"#)),
        [
            "/xl/calcChain.xml /calcChain[1]/c[1]: semantic ReferencedElementNotFound: i refers to the x:sheet \"7\" in the part /xl/workbook.xml, which does not exist"
        ]
    );
}

#[test]
fn a_calculation_chain_entry_with_no_sheet_id_has_the_one_before_it() {
    let two = r#"<sheetData><row r="1"><c r="C1"><f>1+1</f><v>2</v></c></row><row r="2"><c r="C2"><f>1+2</f><v>3</v></c></row></sheetData>"#;
    let chain = r#"<c r="C1" i="1"/><c r="C2"/>"#;
    assert_eq!(lines(&workbook(&[two], "", None, Some(chain))), [""; 0]);
    assert_eq!(
        lines(&chained(r#"<c r="C1" i="1"/><c r="A2"/>"#)),
        [
            "/xl/calcChain.xml /calcChain[1]/c[2]: semantic CalculationChainCellWithoutFormula: the calculation chain names the cell A2 of the sheet Sheet1, which holds no formula"
        ]
    );
    assert_eq!(lines(&chained(r#"<c r="A2"/>"#)), [""; 0]);
}

#[test]
fn one_cell_of_two_sheets_may_be_in_the_calculation_chain() {
    let sheet = r#"<sheetData><row r="1"><c r="C1"><f>1+1</f><v>2</v></c></row></sheetData>"#;
    let chain = r#"<c r="C1" i="1"/><c r="C1" i="2"/>"#;
    assert_eq!(
        lines(&workbook(&[sheet, sheet], "", None, Some(chain))),
        [""; 0]
    );
}

#[test]
fn a_shared_an_array_and_a_data_table_formula_reach_their_other_cells() {
    let sheet = r#"<sheetData><row r="1"><c r="C1"><f t="shared" ref="C1:C2" si="0">B1*2</f><v>0</v></c><c r="E1"><f t="array" ref="E1:E3">B1:B3*2</f><v>0</v></c><c r="G1"><f t="dataTable" ref="G1:G3" r1="A1"/><v>0</v></c></row><row r="2"><c r="C2"><f t="shared" si="0"/><v>0</v></c><c r="E2"><v>0</v></c></row><row r="3"><c r="G3"><v>0</v></c></row></sheetData>"#;
    let chain = r#"<c r="C2" i="1"/><c r="E2"/><c r="G3"/>"#;
    assert_eq!(lines(&workbook(&[sheet], "", None, Some(chain))), [""; 0]);
}

#[test]
fn a_formula_and_a_defined_name_on_a_missing_sheet_have_no_finding() {
    let formula = VALID_SHEET.replace("B1*2", "Nope!A1");
    assert_eq!(
        lines(&workbook(
            &[&formula],
            "",
            Some(VALID_STRINGS),
            Some(VALID_CHAIN)
        )),
        [""; 0]
    );
    let names = r#"<definedNames><definedName name="Total">Nope!$A$1</definedName></definedNames>"#;
    assert_eq!(
        lines(&workbook(
            &[VALID_SHEET],
            names,
            Some(VALID_STRINGS),
            Some(VALID_CHAIN)
        )),
        [""; 0]
    );
}

/// The anchor `kind` around the hidden shape `id`.
fn anchored(kind: &str, id: u32) -> String {
    let end = if kind == "oneCellAnchor" {
        r#"<xdr:ext cx="1314450" cy="784225"/>"#
    } else {
        "<xdr:to><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>"
    };
    format!(
        r#"<xdr:{kind}><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>{end}<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="{id}" name="Comment" hidden="1"/><xdr:cNvSpPr txBox="1"/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp><xdr:clientData/></xdr:{kind}>"#
    )
}

/// The shape `id` as Excel writes a comment's in a Strict workbook: in the fallback of a block.
fn fallback(id: u32) -> String {
    format!(
        r#"<mc:AlternateContent><mc:Choice xmlns:v="urn:schemas-microsoft-com:vml" Requires="v"/><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>"#,
        anchored("twoCellAnchor", id)
    )
}

/// A workbook of `class` in the form Excel gives a Strict one with comments: one sheet with a
/// comment for each of `comments`, its cell and its `shapeId` attribute, and a drawing part for
/// each of `drawings`, the content of its root.
fn commented(class: ConformanceClass, comments: &[(&str, &str)], drawings: &[&str]) -> Package {
    let strict = class == ConformanceClass::Strict;
    let [main, relationships, drawing, art] = if strict {
        [
            "http://purl.oclc.org/ooxml/spreadsheetml/main",
            "http://purl.oclc.org/ooxml/officeDocument/relationships",
            "http://purl.oclc.org/ooxml/drawingml/spreadsheetDrawing",
            "http://purl.oclc.org/ooxml/drawingml/main",
        ]
    } else {
        [
            "http://schemas.openxmlformats.org/spreadsheetml/2006/main",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
            "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing",
            "http://schemas.openxmlformats.org/drawingml/2006/main",
        ]
    };
    let names = format!(
        r#"xmlns="{main}" xmlns:r="{relationships}" xmlns:xdr="{drawing}" xmlns:a="{art}" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#
    );
    let book = PartName::new("/xl/workbook.xml").unwrap();
    let sheet = PartName::new("/xl/worksheets/sheet1.xml").unwrap();
    let mut package = Package::new();
    let mut add = |source: Option<&PartName>,
                   part: &PartName,
                   content_type: &str,
                   kind: RelationshipType,
                   xml: &str| {
        package
            .set_part_bytes(part, content_type, xml.as_bytes())
            .unwrap();
        package.relate(source, part, kind.in_class(class)).unwrap()
    };
    let conformance = if strict {
        r#" conformance="strict""#
    } else {
        ""
    };
    add(
        None,
        &book,
        WORKBOOK,
        RelationshipType::OFFICE_DOCUMENT,
        &format!(
            r#"<workbook {names}{conformance}><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#
        ),
    );
    let vml = add(
        Some(&sheet),
        &PartName::new("/xl/drawings/vmlDrawing1.vml").unwrap(),
        VML_DRAWING,
        RelationshipType::VML_DRAWING,
        r#"<xml xmlns:v="urn:schemas-microsoft-com:vml"/>"#,
    );
    let mut first = String::new();
    for (place, content) in (1_u32..).zip(drawings) {
        let id = add(
            Some(&sheet),
            &PartName::new(&format!("/xl/drawings/drawing{place}.xml")).unwrap(),
            DRAWING,
            RelationshipType::DRAWING,
            &format!("<xdr:wsDr {names}>{content}</xdr:wsDr>"),
        );
        if first.is_empty() {
            first = format!(r#"<drawing r:id="{id}"/>"#);
        }
    }
    add(
        Some(&book),
        &sheet,
        SHEET,
        RelationshipType::WORKSHEET,
        &format!(
            r#"<worksheet {names} xmlns:v="urn:schemas-microsoft-com:vml"><sheetData/>{first}<mc:AlternateContent><mc:Choice Requires="v"><legacyDrawing r:id="{vml}"/></mc:Choice></mc:AlternateContent></worksheet>"#
        ),
    );
    let entries = comments
        .iter()
        .map(|(cell, shape)| {
            format!(
                r#"<comment ref="{cell}" authorId="0" {shape}><text><t>Check</t></text></comment>"#
            )
        })
        .collect::<Vec<_>>()
        .concat();
    add(
        Some(&sheet),
        &PartName::new("/xl/comments1.xml").unwrap(),
        COMMENTS,
        RelationshipType::COMMENTS,
        &format!(
            "<comments {names}><authors><author>A. Writer</author></authors><commentList>{entries}</commentList></comments>"
        ),
    );
    package
}

#[test]
fn a_strict_workbooks_comments_with_their_shapes_have_no_finding() {
    let drawing = [fallback(1025), fallback(1026)].concat();
    assert_eq!(
        lines(&commented(STRICT, &TWO_COMMENTS, &[&drawing])),
        [""; 0]
    );
}

#[test]
fn a_strict_workbooks_comment_whose_shape_no_drawing_holds_is_reported_once() {
    let drawing = [fallback(1025), fallback(1026)].concat();
    let [note, thread] = TWO_COMMENTS;
    let comments = [note, thread, ("A3", r#"shapeId="1027""#)];
    assert_eq!(
        lines(&commented(STRICT, &comments, &[&drawing])),
        [
            "/xl/comments1.xml /comments[1]/commentList[1]/comment[3]: semantic CommentWithoutShape: the comment on A3 names the shape 1027, which no drawing of its sheet holds"
        ]
    );
}

#[test]
fn a_strict_workbooks_comments_beside_no_drawing_are_each_reported() {
    assert_eq!(
        lines(&commented(STRICT, &TWO_COMMENTS, &[])),
        [
            "/xl/comments1.xml /comments[1]/commentList[1]/comment[1]: semantic CommentWithoutShape: the comment on A1 names the shape 1025, which no drawing of its sheet holds",
            "/xl/comments1.xml /comments[1]/commentList[1]/comment[2]: semantic CommentWithoutShape: the comment on B1 names the shape 1026, which no drawing of its sheet holds"
        ]
    );
}

#[test]
fn a_strict_workbooks_comment_that_names_no_shape_is_reported() {
    for shape in [r#"shapeId="0""#, ""] {
        for drawings in [&[][..], &[&*fallback(1025)]] {
            assert_eq!(
                lines(&commented(STRICT, &[("A1", shape)], drawings)),
                [
                    "/xl/comments1.xml /comments[1]/commentList[1]/comment[1]: semantic CommentWithoutShape: the comment on A1 names no shape"
                ],
                "{shape} {drawings:?}"
            );
        }
    }
}

#[test]
fn a_comments_shape_is_found_wherever_a_drawing_of_its_sheet_holds_it() {
    let two = anchored("twoCellAnchor", 1025);
    let one = anchored("oneCellAnchor", 1025);
    let choice = format!(
        r#"<mc:AlternateContent xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><mc:Choice Requires="a14">{two}</mc:Choice><mc:Fallback/></mc:AlternateContent>"#
    );
    let fallen = fallback(1025);
    for drawings in [
        &[&*two][..],
        &[&*one],
        &[&*choice],
        &[&*fallen],
        &["", &*two],
    ] {
        let found = Validator::new(OfficeVersion::Microsoft365)
            .validate(&commented(STRICT, &TWO_COMMENTS[..1], drawings), false)
            .errors;
        assert!(
            found
                .iter()
                .all(|error| error.code != ErrorCode::CommentWithoutShape),
            "{drawings:?}: {found:?}"
        );
    }
}

#[test]
fn a_transitional_workbooks_comments_need_no_shape() {
    let comments = [
        ("A1", r#"shapeId="1027""#),
        ("A2", r#"shapeId="0""#),
        ("A3", ""),
    ];
    for drawings in [&[][..], &[&*fallback(1025)]] {
        assert_eq!(
            lines(&commented(TRANSITIONAL, &comments, drawings)),
            [""; 0],
            "{drawings:?}"
        );
    }
}

#[test]
fn a_comments_part_of_no_sheet_or_beside_an_unread_drawing_has_no_missing_shape() {
    let comments = PartName::new("/xl/comments1.xml").unwrap();
    let sheet = PartName::new("/xl/worksheets/sheet1.xml").unwrap();
    let kind = RelationshipType::COMMENTS.strict;

    let mut unrelated = commented(STRICT, &TWO_COMMENTS, &[]);
    let id = unrelated
        .related(Some(&sheet))
        .unwrap()
        .into_iter()
        .find(|related| related.type_uri == kind)
        .unwrap()
        .id;
    let book = PartName::new("/xl/workbook.xml").unwrap();
    unrelated.relate(Some(&book), &comments, kind).unwrap();
    unrelated.remove_relationship(Some(&sheet), &id).unwrap();

    let mut unread = commented(STRICT, &TWO_COMMENTS, &[""]);
    let drawing = PartName::new("/xl/drawings/drawing1.xml").unwrap();
    unread.set_part_bytes(&drawing, DRAWING, b"<xdr").unwrap();

    for package in [unrelated, unread] {
        let found = lines(&package);
        assert!(
            found
                .iter()
                .all(|line| !line.contains("CommentWithoutShape")),
            "{found:?}"
        );
    }
}

/// The finding on the comment at `place` whose `ref`, `cell`, an earlier comment names.
fn second_comment(place: usize, cell: &str) -> String {
    format!(
        "/xl/comments1.xml /comments[1]/commentList[1]/comment[{place}]: semantic TwoCommentsOnOneCell: the cell {cell} has a comment before this one"
    )
}

#[test]
fn each_comment_after_the_first_on_a_cell_is_reported() {
    for (cells, expected) in [
        (&["A1", "A1", "B1"][..], vec![second_comment(2, "A1")]),
        (
            &["B1", "B1", "B1"],
            vec![second_comment(2, "B1"), second_comment(3, "B1")],
        ),
        (&["A1", "B1", "A1"], vec![second_comment(3, "A1")]),
        (&["A1", "a1"], vec![second_comment(2, "a1")]),
        (&["A1", "B1"], vec![]),
    ] {
        let comments: Vec<(&str, &str)> = cells.iter().map(|cell| (*cell, "")).collect();
        assert_eq!(
            lines(&commented(TRANSITIONAL, &comments, &[])),
            expected,
            "{cells:?}"
        );
    }
}

#[test]
fn a_strict_workbooks_second_comment_on_a_cell_is_reported() {
    let drawing = [fallback(1025), fallback(1026)].concat();
    let comments = [("A1", r#"shapeId="1025""#), ("A1", r#"shapeId="1026""#)];
    assert_eq!(
        lines(&commented(STRICT, &comments, &[&drawing])),
        [second_comment(2, "A1")]
    );
}

#[test]
fn comments_that_name_no_single_cell_are_not_on_one_cell() {
    for reference in ["A1:B2", "A0", ""] {
        let found = lines(&commented(
            TRANSITIONAL,
            &[(reference, ""), (reference, "")],
            &[],
        ));
        assert!(
            found
                .iter()
                .all(|line| !line.contains("TwoCommentsOnOneCell")),
            "{reference}: {found:?}"
        );
    }
}

#[test]
fn comments_on_the_same_cell_of_two_sheets_have_no_finding() {
    let mut package = workbook(&["<sheetData/>", "<sheetData/>"], "", None, None);
    for place in 1_u32..=2 {
        let sheet = PartName::new(&format!("/xl/worksheets/sheet{place}.xml")).unwrap();
        let comments = PartName::new(&format!("/xl/comments{place}.xml")).unwrap();
        let xml = format!(
            r#"<comments {SPREADSHEET}><authors><author>A. Writer</author></authors><commentList><comment ref="A1" authorId="0"><text><t>Check</t></text></comment></commentList></comments>"#
        );
        package
            .set_part_bytes(&comments, COMMENTS, xml.as_bytes())
            .unwrap();
        package
            .relate(
                Some(&sheet),
                &comments,
                RelationshipType::COMMENTS.transitional,
            )
            .unwrap();
    }
    assert_eq!(lines(&package), [""; 0]);
}

#[test]
fn two_threads_on_a_cell_with_one_comment_have_no_finding() {
    let mut package = commented(TRANSITIONAL, &[("A1", "")], &[]);
    let sheet = PartName::new("/xl/worksheets/sheet1.xml").unwrap();
    let threads = PartName::new("/xl/threadedComments/threadedComment1.xml").unwrap();
    let entries = ["2", "3"]
        .map(|digit| {
            format!(
                r#"<threadedComment ref="A1" dT="2026-12-22T10:00:00.00" personId="{{11111111-1111-4111-8111-111111111111}}" id="{{{digit}2222222-2222-4222-8222-222222222222}}"><text>Why?</text></threadedComment>"#
            )
        })
        .concat();
    let xml = format!(
        r#"<ThreadedComments xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments">{entries}</ThreadedComments>"#
    );
    package
        .set_part_bytes(&threads, THREADED_COMMENTS, xml.as_bytes())
        .unwrap();
    package
        .relate(
            Some(&sheet),
            &threads,
            RelationshipType::THREADED_COMMENT.transitional,
        )
        .unwrap();
    assert_eq!(lines(&package), [""; 0]);
}

/// A new presentation with two slides, each with the shapes `Title`, whose id is 2, and `Body`,
/// whose id is `body`, and each related to the blank layout; its slide list has an entry for each
/// of `listed`, the place of a slide.
fn presentation(body: u32, listed: &[usize]) -> Package {
    let shape = |id: u32, name: &str| {
        format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>{name}</a:t></a:r></a:p></p:txBody></p:sp>"
        )
    };
    let slide = format!(
        "<p:sld xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}{}</p:spTree></p:cSld></p:sld>",
        shape(2, "Title"),
        shape(body, "Body"),
    );
    let pptx = Pptx::new(PresentationKind::Presentation).unwrap();
    let mut package = pptx.package().duplicate().unwrap();
    let main = pptx.presentation_part();
    let layout = PartName::new("/ppt/slideLayouts/slideLayout1.xml").unwrap();
    let ids: Vec<String> = (1_u32..=2)
        .map(|place| {
            let part = PartName::new(&format!("/ppt/slides/slide{place}.xml")).unwrap();
            package
                .set_part_bytes(&part, SLIDE, slide.as_bytes())
                .unwrap();
            package
                .relate(Some(&part), &layout, &format!("{RELATIONSHIPS}slideLayout"))
                .unwrap();
            package
                .relate(Some(main), &part, &format!("{RELATIONSHIPS}slide"))
                .unwrap()
        })
        .collect();
    let entries = listed
        .iter()
        .zip(256_u32..)
        .map(|(place, id)| format!("<p:sldId id=\"{id}\" r:id=\"{}\"/>", ids[*place]))
        .collect::<Vec<_>>()
        .concat();
    let xml = String::from_utf8(package.part_bytes(main).unwrap()).unwrap();
    let with_list = xml.replacen(
        "<p:sldSz",
        &format!("<p:sldIdLst>{entries}</p:sldIdLst><p:sldSz"),
        1,
    );
    package
        .set_part_bytes(
            main,
            PresentationKind::Presentation.main_content_type(),
            with_list.as_bytes(),
        )
        .unwrap();
    package
}

#[test]
fn a_slide_listed_twice_is_reported_on_the_second_entry() {
    let found = lines(&presentation(3, &[0, 0]));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with(
            "/ppt/presentation.xml /p:presentation[1]/p:sldIdLst[1]/p:sldId[2]: semantic DuplicateAttributeValue: the attribute r:id has the value "
        ),
        "{found:?}"
    );
}

#[test]
fn a_presentation_that_lists_each_slide_once_has_no_finding() {
    assert_eq!(lines(&presentation(3, &[0, 1])), [""; 0]);
}

#[test]
fn an_unlisted_slide_and_a_shape_id_two_shapes_share_have_no_finding() {
    assert_eq!(lines(&presentation(3, &[0])), [""; 0]);
    assert_eq!(lines(&presentation(2, &[0, 1])), [""; 0]);
}

/// The code and the key of the one finding of `package`.
fn only_key(package: &Package) -> (ErrorCode, String) {
    let errors = Validator::new(OfficeVersion::Microsoft365)
        .validate(package, false)
        .errors;
    assert_eq!(errors.len(), 1, "{errors:?}");
    (errors[0].code, errors[0].key.clone())
}

#[test]
fn a_row_inserted_above_a_workbooks_defect_keeps_its_key() {
    let shifted_sheet = r#"<sheetData><row r="1"/><row r="2"><c r="A2" t="s"><v>0</v></c><c r="B2"><v>2</v></c><c r="C2"><f>B2*2</f><v>4</v></c></row><row r="3"><c r="A3" t="s"><v>1</v></c></row></sheetData>"#;
    for (code, before, after) in [
        (
            ErrorCode::RowOutOfOrder,
            rows(r#"<row r="3"/><row r="2"/>"#),
            rows(r#"<row r="1"/><row r="4"/><row r="3"/>"#),
        ),
        (
            ErrorCode::CellOutsideRow,
            rows(r#"<row r="2"><c r="A3"/></row>"#),
            rows(r#"<row r="1"/><row r="3"><c r="A4"/></row>"#),
        ),
        (
            ErrorCode::CellOutOfOrder,
            rows(r#"<row r="1"><c r="C1"/><c r="A1"/></row>"#),
            rows(r#"<row r="1"/><row r="2"><c r="C2"/><c r="A2"/></row>"#),
        ),
        (
            ErrorCode::DuplicateAttributeValue,
            rows(r#"<row r="1"><c r="A1"/><c r="A1"/></row>"#),
            rows(r#"<row r="1"/><row r="2"><c r="A2"/><c r="A2"/></row>"#),
        ),
        (
            ErrorCode::OverlappingMergedRanges,
            merges(&["A1:B2", "B2:C3"]),
            merges(&["A2:B3", "B3:C4"]),
        ),
        (
            ErrorCode::NumberCellNotNumber,
            rows(r#"<row r="1"><c r="A1"><v>abc</v></c></row>"#),
            rows(r#"<row r="1"/><row r="2"><c r="A2"><v>abc</v></c></row>"#),
        ),
        (
            ErrorCode::CommentWithoutShape,
            commented(STRICT, &[("A3", r#"shapeId="1027""#)], &[""]),
            commented(STRICT, &[("A4", r#"shapeId="1027""#)], &[""]),
        ),
        (
            ErrorCode::TwoCommentsOnOneCell,
            commented(TRANSITIONAL, &[("A1", ""), ("A1", "")], &[]),
            commented(TRANSITIONAL, &[("A3", ""), ("A3", "")], &[]),
        ),
        (
            ErrorCode::CalculationChainCellWithoutFormula,
            chained(r#"<c r="C1" i="1"/><c r="A2" i="1"/>"#),
            workbook(
                &[shifted_sheet],
                "",
                Some(VALID_STRINGS),
                Some(r#"<c r="C2" i="1"/><c r="A3" i="1"/>"#),
            ),
        ),
    ] {
        let held = only_key(&before);
        assert_eq!(held.0, code);
        assert_eq!(only_key(&after), held);
    }
}

#[test]
fn two_values_that_are_no_number_have_two_keys() {
    assert_ne!(
        only_key(&rows(r#"<row r="1"><c r="A1"><v>abc</v></c></row>"#)),
        only_key(&rows(r#"<row r="1"><c r="A1"><v>abd</v></c></row>"#))
    );
}

/// A `w:p` whose one run holds `content`, with the namespaces of `SHAPES`.
fn paragraph_xml(content: &str) -> String {
    format!("<w:p {SHAPES}><w:r>{content}</w:r></w:p>")
}

/// A `w:drawing` with the id `id` of the graphic data `data`, of the namespace `uri`.
fn drawing(id: u32, uri: &str, data: &str) -> String {
    format!(
        "<w:drawing><wp:inline><wp:extent cx=\"914400\" cy=\"914400\"/><wp:docPr id=\"{id}\" name=\"Shape\"/>\
         <a:graphic><a:graphicData uri=\"{uri}\">{data}</a:graphicData></a:graphic></wp:inline></w:drawing>"
    )
}

/// A `w:drawing` with the id `id` of a shape that holds `text`, its `wps:txbx` or nothing.
fn shape(id: u32, text: &str) -> String {
    drawing(
        id,
        "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
        &format!(
            "<wps:wsp><wps:cNvSpPr/><wps:spPr><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></wps:spPr>{text}<wps:bodyPr/></wps:wsp>"
        ),
    )
}

/// A `w:drawing` with the id `id` of a text box that holds `blocks`.
fn boxed(id: u32, blocks: &str) -> String {
    shape(
        id,
        &format!("<wps:txbx><w:txbxContent>{blocks}</w:txbxContent></wps:txbx>"),
    )
}

/// A `w:pict` of a text box that holds `blocks`.
fn vml_box(blocks: &str) -> String {
    format!(
        "<w:pict><v:rect><v:textbox><w:txbxContent>{blocks}</w:txbxContent></v:textbox></v:rect></w:pict>"
    )
}

/// A Word document whose `kind` part, `footnotes`, `endnotes` or `comments`, has the root
/// `w:{kind}` with one child that holds `blocks`.
fn noted(kind: &str, blocks: &str) -> Package {
    let element = kind.trim_end_matches('s');
    word_xml(
        "<w:p/>",
        &[(
            &format!("/word/{kind}.xml"),
            &format!("application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml"),
            kind,
            format!(
                "<w:{kind} {NAMESPACES}><w:{element} w:id=\"2\">{blocks}</w:{element}></w:{kind}>"
            ),
        )],
    )
}

/// The finding of a text box where Word allows none, at `path`.
fn refused_box(path: String) -> (ErrorCode, String) {
    (ErrorCode::ElementNotAllowedWithin, path)
}

/// That the text box `content` writes in a run, at `to_box` in its container, is the one finding
/// in a footnote, an endnote, a comment and a text box, at every target.
fn refused_in_each_place(content: &str, to_box: &str) {
    let inside = paragraph_xml(content);
    for target in TARGETS {
        for kind in ["footnotes", "endnotes", "comments"] {
            let element = kind.trim_end_matches('s');
            assert_eq!(
                semantic(&noted(kind, &inside), target),
                [refused_box(format!(
                    "/word/{kind}.xml /w:{kind}[1]/w:{element}[1]{to_box}"
                ))],
                "{target:?}"
            );
        }
        assert_eq!(
            semantic(&word_xml(&paragraph_xml(&boxed(2, &inside)), &[]), target),
            [refused_box(in_body(&format!("{TO_BOX}{to_box}")))],
            "{target:?}"
        );
    }
}

#[test]
fn a_text_box_in_a_note_a_comment_or_a_text_box_is_reported() {
    refused_in_each_place(&boxed(1, "<w:p/>"), TO_BOX);
}

#[test]
fn a_vml_text_box_in_a_note_a_comment_or_a_text_box_is_reported() {
    refused_in_each_place(&vml_box("<w:p/>"), TO_VML_BOX);
}

#[test]
fn the_message_of_a_text_box_in_a_footnote_names_both_elements() {
    let package = noted("footnotes", &paragraph_xml(&boxed(1, "<w:p/>")));
    let messages: Vec<String> = Validator::new(OfficeVersion::Microsoft365)
        .validate(&package, false)
        .errors
        .into_iter()
        .map(|error| error.message)
        .collect();
    assert_eq!(messages, ["Word allows no w:txbxContent inside w:footnote"]);
}

#[test]
fn a_text_box_in_the_body_a_cell_a_header_and_a_footer_has_no_finding() {
    let boxes = |id: u32| {
        format!(
            "{}{}",
            paragraph_xml(&boxed(id, "<w:p/>")),
            paragraph_xml(&vml_box("<w:p/>"))
        )
    };
    let (blocks, in_cell) = (boxes(1), boxes(2));
    let package = word_xml(
        &format!(
            "{blocks}<w:tbl><w:tblPr/><w:tblGrid/><w:tr><w:tc>{in_cell}</w:tc></w:tr></w:tbl>"
        ),
        &[
            (
                "/word/header1.xml",
                HEADER,
                "header",
                format!("<w:hdr {NAMESPACES}>{blocks}</w:hdr>"),
            ),
            (
                "/word/footer1.xml",
                FOOTER,
                "footer",
                format!("<w:ftr {NAMESPACES}>{blocks}</w:ftr>"),
            ),
        ],
    );
    for target in TARGETS {
        assert_eq!(semantic(&package, target), [], "{target:?}");
    }
}

#[test]
fn a_picture_and_a_shape_with_no_text_in_a_footnote_have_no_finding() {
    for content in [picture(), shape(1, "")] {
        let package = noted("footnotes", &paragraph_xml(&content));
        for target in TARGETS {
            assert_eq!(semantic(&package, target), [], "{target:?} {content}");
        }
    }
}

#[test]
fn a_text_box_in_a_text_box_in_a_footnote_gives_a_finding_for_each() {
    let inner = paragraph_xml(&boxed(1, "<w:p/>"));
    let package = noted("footnotes", &paragraph_xml(&boxed(2, &inner)));
    let mut found: Vec<(String, String)> = Validator::new(OfficeVersion::Microsoft365)
        .validate(&package, false)
        .errors
        .into_iter()
        .map(|error| (error.path_text(), error.message))
        .collect();
    found.sort();
    let outer = format!("/w:footnotes[1]/w:footnote[1]{TO_BOX}");
    assert_eq!(
        found,
        [
            (
                outer.clone(),
                "Word allows no w:txbxContent inside w:footnote".to_owned()
            ),
            (
                format!("{outer}{TO_BOX}"),
                "Word allows no w:txbxContent inside w:txbxContent".to_owned()
            ),
        ]
    );
}

#[test]
fn a_text_box_written_in_both_branches_of_an_alternate_content_is_reported_once() {
    let package = noted(
        "footnotes",
        &paragraph_xml(&format!(
            "<mc:AlternateContent><mc:Choice Requires=\"wps\">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
            boxed(1, "<w:p/>"),
            vml_box("<w:p/>")
        )),
    );
    for target in TARGETS {
        let found = semantic(&package, target);
        assert_eq!(found.len(), 1, "{target:?} {found:?}");
        assert_eq!(found[0].0, ErrorCode::ElementNotAllowedWithin);
    }
}

/// An `mc:AlternateContent` whose `mc:Choice` requires the prefix `requires` and holds `choice`,
/// followed by `rest`.
fn alternate(requires: &str, choice: &str, rest: &str) -> String {
    format!(
        "<mc:AlternateContent><mc:Choice Requires=\"{requires}\">{choice}</mc:Choice>{rest}</mc:AlternateContent>"
    )
}

/// `path`, from a run to an element in it, through the first `mc:{branch}` of an
/// `mc:AlternateContent` in the run.
fn in_branch(path: &str, branch: &str) -> String {
    path.replacen(
        "/w:r[1]",
        &format!("/w:r[1]/mc:AlternateContent[1]/mc:{branch}[1]"),
        1,
    )
}

/// A `w:drawing` of a picture.
fn picture() -> String {
    drawing(
        1,
        "http://schemas.openxmlformats.org/drawingml/2006/picture",
        "<pic:pic><pic:nvPicPr><pic:cNvPr id=\"1\" name=\"Picture\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill/><pic:spPr/></pic:pic>",
    )
}

#[test]
fn a_text_box_only_in_a_choice_the_target_understands_is_reported() {
    for rest in ["", "<mc:Fallback><w:t>text</w:t></mc:Fallback>"] {
        refused_in_each_place(
            &alternate("wps", &boxed(1, "<w:p/>"), rest),
            &in_branch(TO_BOX, "Choice"),
        );
    }
}

#[test]
fn a_text_box_only_in_the_fallback_is_reported_where_no_choice_is_taken() {
    let fallback = format!("<mc:Fallback>{}</mc:Fallback>", vml_box("<w:p/>"));
    let package = noted(
        "footnotes",
        &paragraph_xml(&alternate("wps", &picture(), &fallback)),
    );
    for target in TARGETS {
        let expected = if target == OfficeVersion::Office2010 {
            Vec::new()
        } else {
            vec![refused_box(format!(
                "/word/footnotes.xml /w:footnotes[1]/w:footnote[1]{}",
                in_branch(TO_VML_BOX, "Fallback")
            ))]
        };
        assert_eq!(semantic(&package, target), expected, "{target:?}");
    }
}

#[test]
fn a_text_box_in_a_choice_of_an_unknown_namespace_has_no_finding() {
    let content = alternate(
        "x",
        &boxed(1, "<w:p/>"),
        "<mc:Fallback><w:t>text</w:t></mc:Fallback>",
    )
    .replace("<mc:Choice", "<mc:Choice xmlns:x=\"urn:example\"");
    for choice in [content.clone(), content.replace("\"x\"", "\"wps x\"")] {
        let package = noted("footnotes", &paragraph_xml(&choice));
        for target in TARGETS {
            assert_eq!(semantic(&package, target), [], "{target:?}");
        }
    }
}

#[test]
fn a_text_box_in_a_choice_is_reported_from_the_release_of_its_namespace_on() {
    let content = alternate("w16se", &boxed(1, "<w:p/>"), "").replace(
        "<mc:Choice",
        "<mc:Choice xmlns:w16se=\"http://schemas.microsoft.com/office/word/2015/wordml/symex\"",
    );
    let package = noted("footnotes", &paragraph_xml(&content));
    for target in TARGETS {
        let expected = usize::from(target.rank() >= OfficeVersion::Office2016.rank());
        assert_eq!(semantic(&package, target).len(), expected, "{target:?}");
    }
}

#[test]
fn a_text_box_in_a_text_box_only_in_a_choice_gives_a_finding_for_each() {
    let inner = paragraph_xml(&boxed(1, "<w:p/>"));
    let content = alternate("wps", &boxed(2, &inner), "");
    let note = noted("footnotes", &paragraph_xml(&content));
    let body = word_xml(&paragraph_xml(&content), &[]);
    let outer = in_branch(TO_BOX, "Choice");
    let in_note = "/word/footnotes.xml /w:footnotes[1]/w:footnote[1]";
    for target in TARGETS {
        let mut found = semantic(&note, target);
        found.sort();
        assert_eq!(
            found,
            [
                refused_box(format!("{in_note}{outer}")),
                refused_box(format!("{in_note}{outer}{TO_BOX}")),
            ],
            "{target:?}"
        );
        assert_eq!(
            semantic(&body, target),
            [refused_box(in_body(&format!("{outer}{TO_BOX}")))],
            "{target:?}"
        );
    }
}

#[test]
fn a_text_box_in_both_branches_of_a_block_in_a_choice_is_reported_once() {
    let fallback = format!("<mc:Fallback>{}</mc:Fallback>", vml_box("<w:p/>"));
    let inner = alternate("wps", &boxed(1, "<w:p/>"), &fallback);
    let package = noted("footnotes", &paragraph_xml(&alternate("wps", &inner, "")));
    for target in TARGETS {
        let found = semantic(&package, target);
        assert_eq!(found.len(), 1, "{target:?} {found:?}");
    }
}

#[test]
fn a_text_box_only_in_a_choice_in_the_body_has_no_finding() {
    let package = word_xml(
        &paragraph_xml(&alternate("wps", &boxed(1, "<w:p/>"), "")),
        &[],
    );
    for target in TARGETS {
        assert_eq!(semantic(&package, target), [], "{target:?}");
    }
}

/// A Strict document with a footnote that holds a paragraph whose one run holds `content`.
fn strict_footnote(content: &str) -> Package {
    let names = "xmlns:w=\"http://purl.oclc.org/ooxml/wordprocessingml/main\" \
         xmlns:a=\"http://purl.oclc.org/ooxml/drawingml/main\" \
         xmlns:v=\"urn:schemas-microsoft-com:vml\" \
         xmlns:wne=\"http://schemas.microsoft.com/office/word/2006/wordml\" \
         xmlns:wp=\"http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing\" \
         xmlns:wps=\"http://schemas.microsoft.com/office/word/2010/wordprocessingShape\"";
    let main = PartName::new("/word/document.xml").unwrap();
    let notes = PartName::new("/word/footnotes.xml").unwrap();
    let mut package = Package::new();
    for (source, part, content_type, kind, xml) in [
        (
            None,
            &main,
            MAIN,
            RelationshipType::OFFICE_DOCUMENT,
            format!(
                "<w:document {names} w:conformance=\"strict\"><w:body><w:p/></w:body></w:document>"
            ),
        ),
        (
            Some(&main),
            &notes,
            FOOTNOTES,
            RelationshipType::FOOTNOTES,
            format!(
                "<w:footnotes {names}><w:footnote w:id=\"2\"><w:p><w:r>{content}</w:r></w:p></w:footnote></w:footnotes>"
            ),
        ),
    ] {
        package
            .set_part_bytes(part, content_type, xml.as_bytes())
            .unwrap();
        package.relate(source, part, kind.in_class(STRICT)).unwrap();
    }
    package
}

#[test]
fn a_text_box_in_a_strict_documents_footnote_is_reported_in_each_form() {
    let note = "/word/footnotes.xml /w:footnotes[1]/w:footnote[1]";
    let strict_box = boxed(1, "<w:p/>").replace("w:txbxContent", "wne:txbxContent");
    let strict_path = TO_BOX.replace("w:txbxContent", "wne:txbxContent");
    for (content, path) in [
        (strict_box, strict_path.as_str()),
        (boxed(1, "<w:p/>"), TO_BOX),
        (vml_box("<w:p/>"), TO_VML_BOX),
    ] {
        let package = strict_footnote(&content);
        for target in TARGETS {
            assert_eq!(
                semantic(&package, target),
                [refused_box(format!("{note}{path}"))],
                "{target:?}"
            );
        }
    }
}

#[test]
fn a_text_box_only_in_a_choice_in_a_strict_documents_footnote_is_reported() {
    let content = alternate("wps", &boxed(1, "<w:p/>"), "").replace(
        "<mc:AlternateContent",
        "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"",
    );
    for (local, written) in [
        ("w:txbxContent", content.clone()),
        (
            "wne:txbxContent",
            content.replace("w:txbxContent", "wne:txbxContent"),
        ),
    ] {
        let path = in_branch(TO_BOX, "Choice").replace("w:txbxContent", local);
        let package = strict_footnote(&written);
        for target in TARGETS {
            assert_eq!(
                semantic(&package, target),
                [refused_box(format!(
                    "/word/footnotes.xml /w:footnotes[1]/w:footnote[1]{path}"
                ))],
                "{target:?}"
            );
        }
    }
}
