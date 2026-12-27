use core::mem::{size_of, size_of_val};

use officekit_xml::element::{Document as XmlDocument, Element, Node};
use officekit_xml::parse::parse;
use officekit_xml::write::{Layout, Scope, WriteOptions};

use crate::drawing::AnyElementContent;
use crate::office_drawing_2014_chartex::{
    self as chartex, TextContent, TextDataContent, TickMarksTypeMember,
};
use crate::office_drawing_2014_main as a16;
use crate::office_drawing_2017_model3d::{self as model3d, Model3DExtensionContent};
use crate::office_powerpoint_2010_main as p14;
use crate::office_spreadsheetml_2010_11_main::{self as x15, PivotTableData};
use crate::office_word_2010_wordml::{self as w14, OnOffMember};
use crate::wordprocessing::{
    self, Del, Document, InsertedRunContent, Paragraph, ParagraphContent, ParagraphWith,
    TableCellInsertion, TextRun, TextWith,
};
use crate::{
    Read, Unknown, UserData, chart, drawing, presentation, spreadsheet, spreadsheet_drawing,
    user_data,
};

const DECLARE_A: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"";
const DECLARE_A16: &str = "xmlns:a16=\"http://schemas.microsoft.com/office/drawing/2014/main\"";
const DECLARE_CX: &str = "xmlns:cx=\"http://schemas.microsoft.com/office/drawing/2014/chartex\"";
const DECLARE_P: &str = "xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const DECLARE_P14: &str = "xmlns:p14=\"http://schemas.microsoft.com/office/powerpoint/2010/main\"";
const DECLARE_R: &str =
    "xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";
const DECLARE_W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
const DECLARE_W14: &str = "xmlns:w14=\"http://schemas.microsoft.com/office/word/2010/wordml\"";
const DECLARE_XDR: &str =
    "xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\"";
const DECLARE_XDR14: &str =
    "xmlns:xdr14=\"http://schemas.microsoft.com/office/excel/2010/spreadsheetDrawing\"";
const DECLARE_W16DU: &str =
    "xmlns:w16du=\"http://schemas.microsoft.com/office/word/2023/wordml/word16du\"";
const DECLARE_X15: &str =
    "xmlns:x15=\"http://schemas.microsoft.com/office/spreadsheetml/2010/11/main\"";

#[derive(Clone, Debug, Default, PartialEq)]
struct Marks;

#[user_data]
impl UserData for Marks {
    type WordprocessingParagraph = Vec<(u32, f32)>;
}

fn eq<T>()
where
    T: Eq,
{
}

#[test]
fn a_node_defaults_with_nothing_naming_the_user_data_type() {
    let paragraph = Paragraph::default();
    assert_eq!(size_of_val(&paragraph.user_data), 0);
}

#[test]
fn the_plain_names_are_the_generic_types_holding_nothing() {
    let mut paragraph = Paragraph::default();
    paragraph
        .content
        .push(ParagraphContent::from(TextRun::default()));
    let copy: ParagraphWith<()> = paragraph.clone();
    assert_eq!(copy, paragraph);
    let content: wordprocessing::ParagraphContentWith<()> =
        ParagraphContent::from(TextRun::default());
    assert_eq!(content, paragraph.content[0]);
}

#[test]
fn the_plain_tree_is_eq() {
    eq::<Paragraph>();
    eq::<ParagraphContent>();
    eq::<Document>();
}

#[test]
fn the_slot_adds_nothing_to_the_size() {
    assert_eq!(size_of::<Paragraph>(), 168);
    assert_eq!(size_of::<Document>(), 48);
    assert_eq!(size_of::<TextRun>(), 88);
}

#[test]
fn a_node_holds_its_unknown_content_behind_one_pointer() {
    assert_eq!(size_of::<wordprocessing::NonComplexScriptFontSize>(), 32);
    // 224 bytes when each of its four font names was an `Option<String>`.
    assert_eq!(size_of::<wordprocessing::RunFonts>(), 224 - 4 * 8);
}

#[test]
fn every_content_enum_of_wordprocessing_takes_at_most_24_bytes() {
    use crate::wordprocessing::{
        BlockContent, CellMarkupContent, CheckboxFormFieldPropertiesContent,
        ComplexFieldCharacterContent, ConflictChangeContent, ContentBlockContent,
        ContentCellContent, ContentRowContent, DrawingObjectContent, EmbeddedObjectContent,
        FormFieldPropertiesContent, FramesetDefinitionContent,
        GlossaryDocumentEntryPropertiesContent, InsertedMathControlCharacterContent,
        PhoneticGuideContent, PictureNumberingSymbolDefinitionContent, RangeMarkupContent,
        RunPropertiesContent, SectionPropertiesContent, StructuredDocumentTagPropertiesContent,
        TableRowPropertiesContent, TextRunContent, TrackedRunContent, VmlElementContent,
        VmlOfficeDrawingElementContent,
    };
    let sizes = [
        size_of::<BlockContent>(),
        size_of::<CellMarkupContent>(),
        size_of::<CheckboxFormFieldPropertiesContent>(),
        size_of::<ComplexFieldCharacterContent>(),
        size_of::<ConflictChangeContent>(),
        size_of::<ContentBlockContent>(),
        size_of::<ContentCellContent>(),
        size_of::<ContentRowContent>(),
        size_of::<DrawingObjectContent>(),
        size_of::<EmbeddedObjectContent>(),
        size_of::<FormFieldPropertiesContent>(),
        size_of::<FramesetDefinitionContent>(),
        size_of::<GlossaryDocumentEntryPropertiesContent>(),
        size_of::<InsertedMathControlCharacterContent>(),
        size_of::<ParagraphContent>(),
        size_of::<PhoneticGuideContent>(),
        size_of::<PictureNumberingSymbolDefinitionContent>(),
        size_of::<RangeMarkupContent>(),
        size_of::<RunPropertiesContent>(),
        size_of::<SectionPropertiesContent>(),
        size_of::<StructuredDocumentTagPropertiesContent>(),
        size_of::<TableRowPropertiesContent>(),
        size_of::<TextRunContent>(),
        size_of::<TrackedRunContent>(),
        size_of::<VmlElementContent>(),
        size_of::<VmlOfficeDrawingElementContent>(),
    ];
    assert!(sizes.iter().all(|size| *size <= 24), "{sizes:?}");
    assert!(size_of::<RunPropertiesContent>() <= 24);
}

#[test]
fn user_data_fills_the_named_kind_and_leaves_the_others_empty() {
    let mut paragraph = ParagraphWith::<Marks>::default();
    paragraph.user_data.push((2, 72.5));
    assert_eq!(paragraph.clone(), paragraph);
    assert!(format!("{paragraph:?}").contains("72.5"));
    let text: TextWith<Marks> = TextWith::default();
    assert_eq!(size_of_val(&text.user_data), 0);
}

/// The elements under `element`, at any depth, by qualified name.
fn element_names(element: &Element) -> Vec<String> {
    element
        .child_elements()
        .flat_map(|child| {
            let mut names = vec![format!("{}:{}", child.name.prefix, child.name.local)];
            names.extend(element_names(child));
            names
        })
        .collect()
}

#[test]
fn a_required_wildcard_position_defaults_to_no_element() {
    let nothing = || Node::Text(String::new());
    assert_eq!(
        AnyElementContent::default(),
        AnyElementContent::Other(Box::new(nothing()))
    );
    assert_eq!(
        *chart::Extension::default().content,
        AnyElementContent::Other(Box::new(nothing()))
    );
    assert_eq!(
        *spreadsheet::Extension::default().content,
        AnyElementContent::Other(Box::new(nothing()))
    );
    assert_eq!(
        *model3d::Ext::default().content,
        Model3DExtensionContent::Other(Box::new(nothing()))
    );
}

#[test]
fn an_extension_written_from_its_default_holds_no_element() {
    let written = [
        chart::write::extension(&chart::Extension::default(), &mut Scope::default()),
        drawing::write::extension(&drawing::Extension::default(), &mut Scope::default()),
        spreadsheet::write::extension(&spreadsheet::Extension::default(), &mut Scope::default()),
        model3d::write::ext(&model3d::Ext::default(), &mut Scope::default()),
    ];
    for element in written {
        assert_eq!(element_names(&element), Vec::<String>::new(), "{element:?}");
    }
}

#[test]
fn a_required_choice_position_defaults_to_its_first_alternative() {
    assert!(matches!(
        *chart::CategoryAxisDataCat::default().content,
        chart::AxisDataSourceContent::MultiLevelStringReference(_)
    ));
}

/// `root` as the compact XML of a part with no declaration.
fn to_xml(root: Element) -> String {
    let mut document = XmlDocument::new("", root);
    document.declaration = None;
    document.prolog.clear();
    String::from_utf8(document.to_xml(WriteOptions::new(Layout::Compact, false))).unwrap()
}

/// The node `xml` holds, once `write` has given `xml` back from it.
fn read_and_write_back<T>(xml: &str, write: fn(&T, &mut Scope) -> Element) -> T
where
    T: Read,
{
    let node = T::read(&parse(xml.as_bytes()).unwrap().root);
    assert_eq!(to_xml(write(&node, &mut Scope::default())), xml);
    node
}

fn has_no_unknown_attribute(unknown: Option<&Unknown>) -> bool {
    unknown.is_none_or(|held| held.attributes.is_empty())
}

fn has_no_unknown_child(unknown: Option<&Unknown>) -> bool {
    unknown.is_none_or(|held| held.children.is_empty())
}

/// A `cx:tx` whose `cx:txData` holds `inner`, its namespace declared on the `cx:tx`.
fn text_xml(inner: &str) -> String {
    format!("<cx:tx {DECLARE_CX}><cx:txData>{inner}</cx:txData></cx:tx>")
}

fn read_text(xml: &str) -> chartex::Tx {
    chartex::Tx::read(&parse(xml.as_bytes()).unwrap().root)
}

/// A `cx:txData` that holds `items` and nothing unknown.
fn text_data(items: Vec<TextDataContent>) -> TextContent {
    TextContent::from(chartex::TxData {
        content: items,
        ..chartex::TxData::default()
    })
}

fn formula(value: &str) -> TextDataContent {
    TextDataContent::from(chartex::F {
        value: value.into(),
        ..chartex::F::default()
    })
}

fn cached(value: &str) -> TextDataContent {
    TextDataContent::from(chartex::V {
        value: value.into(),
        ..chartex::V::default()
    })
}

#[test]
fn a_text_data_reads_its_formula_and_the_cached_text_after_it_and_writes_them_back() {
    let xml = text_xml("<cx:f>Sheet1!$B$1</cx:f><cx:v>Sales</cx:v>");
    let text = read_text(&xml);
    assert_eq!(
        *text.content,
        text_data(vec![formula("Sheet1!$B$1"), cached("Sales")])
    );
    assert_eq!(
        to_xml(chartex::write::tx(&text, &mut Scope::default())),
        xml
    );
}

#[test]
fn a_text_data_of_a_lone_cached_text_reads_it_as_its_one_item_and_writes_it_back() {
    let xml = text_xml("<cx:v>Sales</cx:v>");
    let text = read_text(&xml);
    assert_eq!(*text.content, text_data(vec![cached("Sales")]));
    assert_eq!(
        to_xml(chartex::write::tx(&text, &mut Scope::default())),
        xml
    );
}

#[test]
fn an_axis_tick_marks_read_their_type_and_write_it_back() {
    for (attribute, expected) in [
        (" type=\"in\"", Some(TickMarksTypeMember::In)),
        (" type=\"out\"", Some(TickMarksTypeMember::Out)),
        (" type=\"cross\"", Some(TickMarksTypeMember::Cross)),
        (" type=\"none\"", Some(TickMarksTypeMember::None)),
        ("", None),
    ] {
        let major_xml = format!("<cx:majorTickMarks {DECLARE_CX}{attribute}/>");
        let major = chartex::MajorTickMarks::read(&parse(major_xml.as_bytes()).unwrap().root);
        assert_eq!(major.r#type, expected.map(Into::into), "{major_xml}");
        assert_eq!(
            to_xml(chartex::write::major_tick_marks(
                &major,
                &mut Scope::default()
            )),
            major_xml
        );

        let minor_xml = format!("<cx:minorTickMarks {DECLARE_CX}{attribute}/>");
        let minor = chartex::MinorTickMarks::read(&parse(minor_xml.as_bytes()).unwrap().root);
        assert_eq!(minor.r#type, expected.map(Into::into), "{minor_xml}");
        assert_eq!(
            to_xml(chartex::write::minor_tick_marks(
                &minor,
                &mut Scope::default()
            )),
            minor_xml
        );
    }
}

#[test]
fn a_binning_reads_the_number_of_its_bins_from_val_and_writes_it_back() {
    let size_xml = format!(
        "<cx:binning {DECLARE_CX} intervalClosed=\"r\"><cx:binSize val=\"2\"/></cx:binning>"
    );
    let sized: chartex::Binning = read_and_write_back(&size_xml, chartex::write::binning);
    let size = chartex::BinSize {
        val: Some("2".into()),
        ..chartex::BinSize::default()
    };
    assert_eq!(
        sized.content.as_deref(),
        Some(&chartex::BinningContent::from(size))
    );

    let count_xml = format!(
        "<cx:binning {DECLARE_CX} intervalClosed=\"r\"><cx:binCount val=\"5\"/></cx:binning>"
    );
    let counted: chartex::Binning = read_and_write_back(&count_xml, chartex::write::binning);
    let count = chartex::BinCount {
        val: Some("5".into()),
        ..chartex::BinCount::default()
    };
    assert_eq!(
        counted.content.as_deref(),
        Some(&chartex::BinningContent::from(count))
    );
}

#[test]
fn an_axis_id_of_a_series_reads_its_number_from_val_and_writes_it_back() {
    let xml = format!("<cx:axisId {DECLARE_CX} val=\"2\"/>");
    let axis: chartex::AxisId = read_and_write_back(&xml, chartex::write::axis_id);
    assert_eq!(axis.val.as_deref(), Some("2"));
    assert!(has_no_unknown_attribute(axis.unknown.as_deref()));
}

#[test]
fn an_extension_element_reads_the_attributes_of_its_types_base() {
    for (attribute, expected) in [(" w14:val=\"1\"", Some(OnOffMember::Value1)), ("", None)] {
        let xml = format!("<w14:checked {DECLARE_W14}{attribute}/>");
        let checked: w14::Checked = read_and_write_back(&xml, w14::write::checked);
        assert_eq!(checked.val, expected.map(Into::into), "{xml}");
        assert!(
            has_no_unknown_attribute(checked.unknown.as_deref()),
            "{xml}"
        );
    }
    for (attribute, expected) in [(" val=\"123\"", Some("123")), ("", None)] {
        let row_xml = format!("<a16:rowId {DECLARE_A16}{attribute}/>");
        let row_id: a16::RowId = read_and_write_back(&row_xml, a16::write::row_id);
        assert_eq!(row_id.val.as_deref(), expected, "{row_xml}");
        assert!(
            has_no_unknown_attribute(row_id.unknown.as_deref()),
            "{row_xml}"
        );

        let creation_xml = format!("<p14:creationId {DECLARE_P14}{attribute}/>");
        let creation_id: p14::CreationId =
            read_and_write_back(&creation_xml, p14::write::creation_id);
        assert_eq!(creation_id.val.as_deref(), expected, "{creation_xml}");
        assert!(
            has_no_unknown_attribute(creation_id.unknown.as_deref()),
            "{creation_xml}"
        );
    }
}

#[test]
fn a_tracked_change_reads_the_extension_attribute_of_its_types_base() {
    for (attribute, expected) in [
        (
            " w16du:dateUtc=\"2026-12-25T14:00:00Z\"",
            Some("2026-12-25T14:00:00Z"),
        ),
        ("", None),
    ] {
        let attributes = format!(
            "{DECLARE_W} {DECLARE_W16DU} w:id=\"1\" w:author=\"x\" \
             w:date=\"2026-12-25T10:00:00Z\"{attribute}"
        );
        let run_xml = format!("<w:ins {attributes}/>");
        let run: InsertedRunContent =
            read_and_write_back(&run_xml, wordprocessing::write::inserted_run_content);
        assert_eq!(run.date_utc.as_deref(), expected, "{run_xml}");
        assert!(
            has_no_unknown_attribute(run.unknown.as_deref()),
            "{run_xml}"
        );

        let cell_xml = format!("<w:cellIns {attributes}/>");
        let cell: TableCellInsertion =
            read_and_write_back(&cell_xml, wordprocessing::write::table_cell_insertion);
        assert_eq!(cell.date_utc.as_deref(), expected, "{cell_xml}");
        assert!(
            has_no_unknown_attribute(cell.unknown.as_deref()),
            "{cell_xml}"
        );
    }
}

#[test]
fn a_math_controls_deletion_reads_the_extension_attribute_the_data_gives_it() {
    for (attribute, expected) in [
        (
            " w16du:dateUtc=\"2026-12-25T14:00:00Z\"",
            Some("2026-12-25T14:00:00Z"),
        ),
        ("", None),
    ] {
        let xml = format!(
            "<w:del {DECLARE_W} {DECLARE_W16DU} w:id=\"1\" w:author=\"x\" \
             w:date=\"2026-12-25T10:00:00Z\"{attribute}><w:rPr/></w:del>"
        );
        let del: Del = read_and_write_back(&xml, wordprocessing::write::del);
        assert_eq!(del.date_utc.as_deref(), expected, "{xml}");
        assert!(has_no_unknown_attribute(del.unknown.as_deref()), "{xml}");
    }
}

#[test]
fn a_slides_content_part_reads_the_extension_attribute_the_data_gives_it() {
    for (attribute, present) in [(" p14:bwMode=\"auto\"", true), ("", false)] {
        let xml = format!(
            "<p:contentPart {DECLARE_P} {DECLARE_P14} {DECLARE_R} r:id=\"rId1\"{attribute}/>"
        );
        let part: presentation::ContentPart =
            read_and_write_back(&xml, presentation::write::content_part);
        assert_eq!(part.bw_mode.is_some(), present, "{xml}");
        assert!(has_no_unknown_attribute(part.unknown.as_deref()), "{xml}");
    }
}

#[test]
fn a_slides_content_part_reads_the_children_the_data_gives_it() {
    let xml = format!(
        "<p:contentPart {DECLARE_P} {DECLARE_A} {DECLARE_P14} {DECLARE_R} r:id=\"rId2\" \
         p14:bwMode=\"auto\"><p14:nvContentPartPr><p14:cNvPr id=\"4\" name=\"Ink 3\"/>\
         <p14:cNvContentPartPr/><p14:nvPr/></p14:nvContentPartPr>\
         <p14:xfrm><a:off x=\"1\" y=\"2\"/><a:ext cx=\"3\" cy=\"4\"/></p14:xfrm><p14:extLst/>\
         </p:contentPart>"
    );
    let part: presentation::ContentPart =
        read_and_write_back(&xml, presentation::write::content_part);
    let names = part.nv_content_part_pr.as_deref().unwrap();
    assert!(names.c.is_some());
    assert!(has_no_unknown_child(names.unknown.as_deref()));
    assert!(part.xfrm.is_some());
    assert!(part.ext_lst_extension_list_modify.is_some());
    assert!(has_no_unknown_child(part.unknown.as_deref()));
}

#[test]
fn a_sheet_drawings_content_part_reads_the_children_and_the_mode_the_data_gives_it() {
    let xml = format!(
        "<xdr:contentPart {DECLARE_XDR} {DECLARE_A} {DECLARE_XDR14} {DECLARE_R} r:id=\"rId2\" \
         bwMode=\"auto\"><xdr14:nvContentPartPr><xdr14:cNvPr id=\"4\" name=\"Ink 3\"/>\
         <xdr14:cNvContentPartPr/></xdr14:nvContentPartPr><xdr14:nvPr macro=\"\"/>\
         <xdr14:xfrm><a:off x=\"1\" y=\"2\"/><a:ext cx=\"3\" cy=\"4\"/></xdr14:xfrm><xdr14:extLst/>\
         </xdr:contentPart>"
    );
    let part: spreadsheet_drawing::ContentPart =
        read_and_write_back(&xml, spreadsheet_drawing::write::content_part);
    assert!(part.bw_mode.is_some());
    assert!(part.nv_content_part_pr.is_some());
    assert!(part.nv_pr.is_some());
    assert!(part.xfrm.is_some());
    assert!(part.ext_lst.is_some());
    assert!(has_no_unknown_attribute(part.unknown.as_deref()));
    assert!(has_no_unknown_child(part.unknown.as_deref()));
}

#[test]
fn a_content_part_with_its_relationship_alone_has_no_other_field() {
    let slide: presentation::ContentPart = read_and_write_back(
        &format!("<p:contentPart {DECLARE_P} {DECLARE_R} r:id=\"rId1\"/>"),
        presentation::write::content_part,
    );
    assert_eq!(slide.id.as_deref(), Some("rId1"));
    assert!(slide.bw_mode.is_none());
    assert!(slide.nv_content_part_pr.is_none());
    assert!(slide.xfrm.is_none());
    assert!(slide.ext_lst_extension_list_modify.is_none());

    let sheet: spreadsheet_drawing::ContentPart = read_and_write_back(
        &format!("<xdr:contentPart {DECLARE_XDR} {DECLARE_R} r:id=\"rId1\"/>"),
        spreadsheet_drawing::write::content_part,
    );
    assert_eq!(sheet.id.as_deref(), Some("rId1"));
    assert!(sheet.bw_mode.is_none());
    assert!(sheet.nv_content_part_pr.is_none());
    assert!(sheet.nv_pr.is_none());
    assert!(sheet.xfrm.is_none());
    assert!(sheet.ext_lst.is_none());
}

#[test]
fn a_pivot_tables_data_reads_every_row_and_writes_them_back() {
    let xml = format!(
        "<x15:pivotTableData {DECLARE_X15} rowCount=\"2\" columnCount=\"1\" cacheId=\"3\">\
         <x15:pivotRow r=\"0\" count=\"1\"/><x15:pivotRow r=\"1\" count=\"1\"/>\
         </x15:pivotTableData>"
    );
    let data = PivotTableData::read(&parse(xml.as_bytes()).unwrap().root);
    let rows: Vec<Option<&str>> = data.pivot_row.iter().map(|row| row.r.as_deref()).collect();
    assert_eq!(rows, [Some("0"), Some("1")]);
    assert!(
        data.unknown
            .as_ref()
            .is_none_or(|unknown| unknown.children.is_empty()),
        "{:?}",
        data.unknown
    );
    assert_eq!(
        to_xml(x15::write::pivot_table_data(&data, &mut Scope::default())),
        xml
    );
}
