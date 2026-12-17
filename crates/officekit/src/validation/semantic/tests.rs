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
use officekit_xml::element::{Document as XmlDocument, Element};
use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::package::{DECLARATION, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::write::{Scope, WriteOptions};
use regex::Regex;

use super::constraint::Constraint;
use super::registry::registrations;
use crate::validation::error::{ErrorCode, Finding, Severity};
use crate::validation::generated::{SCHEMA_TYPES, SEMANTIC_CONSTRAINTS, type_id};
use crate::validation::validator::Validator;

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
const STYLES: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml";
const SHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const SPREADSHEET_STYLES: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml";
const TABLE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";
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
    assert_eq!(SEMANTIC_CONSTRAINTS.len(), 1018);
    let types: BTreeSet<u16> = SEMANTIC_CONSTRAINTS.iter().map(|row| row.type_id).collect();
    assert_eq!(types.len(), 476);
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
