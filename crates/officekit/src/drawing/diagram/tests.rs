use super::{
    Customized, Kind, Look, customized, look, placeholder, spread, stated, stored, text, tree,
};
#[cfg(feature = "transitional")]
use super::{Parts, parts};
use crate::drawing::color::Rgba;
use crate::drawing::scheme::{SchemeMap, ThemeColors};
use crate::drawing::shape::{Fill, Formats, fill};
#[cfg(feature = "transitional")]
use crate::parts::{diagram_colors, diagram_data, diagram_layout_definition, diagram_style};
use officekit_markup::common_simple_types::HexadecimalColorValue;
#[cfg(feature = "transitional")]
use officekit_markup::diagram::LayoutDefinition;
use officekit_markup::diagram::{
    ColorApplicationMethodType, ColorApplicationMethodTypeMember, ColorTransformDefinitions,
    Connection, ConnectionList, ConnectionType, ConnectionTypeMember, DataModel, EffectColorList,
    ExplicitRelationshipsToDiagramParts, FillColorList, HueDirection, HueDirectionMember,
    LineColorList, ModelIdentifier, Point, PointType, PointTypeMember, PropertySet,
    PropertySetCustomizedValue, PropertySetCustomizedValueMember, Scene3d, ShapeProperties,
    ShapeStyle, Sp3d, StyleDefinition, StyleLabel, StyleLabelStyleLabel, TextBody,
    TextEffectColorList, TextFillColorList, TextLineColorList, TextProperties,
};
use officekit_markup::drawing::{
    Alpha, Angle, ColorContent, ColorScheme, ColorTransformContent, EffectReference,
    FillPropertiesContent, FillReference, FontCollectionIndex, FontCollectionIndexMember,
    FontReference, FormatScheme, HueOffset, LineReference, PositiveCoordinate,
    PositiveFixedPercentage, PositivePercentageValueWithSign, RGBColorModelHexVariant, SchemeColor,
    SolidFill, StSchemeColorVal, StSchemeColorValMember, StyleMatrixColumnIndex,
};
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
#[cfg(feature = "transitional")]
use officekit_xml::write::WriteOptions;

const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const DGM: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
const DSP: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";
// Red, green and blue each have a saturation of 100% and a luminance of 50%; their hues are 0, 120
// and 240 degrees.
const RED: &str = "FF0000";
const GREEN: &str = "00FF00";
const BLUE: &str = "0000FF";

fn name(text: &str) -> PartName {
    PartName::new(text).unwrap()
}

fn set(package: &mut Package, text: &str, xml: &str) -> PartName {
    let part = name(text);
    package
        .set_part_bytes(&part, "application/xml", xml.as_bytes())
        .unwrap();
    part
}

fn relate(package: &mut Package, source: &PartName, id: &str, target: &PartName, kind: &str) {
    package
        .add_relationship(Some(source), id, &Target::Part(target.clone()), kind)
        .unwrap();
}

fn data(extension: Option<&str>) -> String {
    let list = extension.map_or_else(String::new, |id| {
        format!(
            "<dgm:extLst><a:ext uri=\"{DSP}\"><dsp:dataModelExt xmlns:dsp=\"{DSP}\" relId=\"{id}\" minVer=\"{DGM}\"/></a:ext></dgm:extLst>"
        )
    });
    format!("<dgm:dataModel xmlns:dgm=\"{DGM}\" xmlns:a=\"{A}\"><dgm:ptLst/>{list}</dgm:dataModel>")
}

fn drawing() -> String {
    format!(
        "<dsp:drawing xmlns:dsp=\"{DSP}\" xmlns:a=\"{A}\"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id=\"0\" name=\"\"/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/></dsp:spTree></dsp:drawing>"
    )
}

fn ids(data: &str) -> ExplicitRelationshipsToDiagramParts {
    let mut ids = ExplicitRelationshipsToDiagramParts::default();
    ids.dm = Some(data.into());
    ids
}

/// A package whose `holder` relates `rId2` to a data part that names `extension` and, when
/// `drawings` is not empty, relates each `(id, part)` of it by the diagram drawing type.
fn build(
    holder_name: &str,
    extension: Option<&str>,
    drawings: &[(&str, &str)],
) -> (Package, PartName) {
    let mut package = Package::new();
    let holder = set(&mut package, holder_name, "<root/>");
    let data_part = set(&mut package, "/diagrams/data1.xml", &data(extension));
    relate(
        &mut package,
        &holder,
        "rId2",
        &data_part,
        RelationshipType::DIAGRAM_DATA.transitional,
    );
    for (id, part) in drawings {
        let target = set(&mut package, part, &drawing());
        relate(
            &mut package,
            &holder,
            id,
            &target,
            RelationshipType::DIAGRAM_DRAWING.transitional,
        );
    }
    (package, holder)
}

fn found(
    package: &Package,
    holder: &PartName,
    ids: &ExplicitRelationshipsToDiagramParts,
) -> Option<String> {
    stored(package, holder, ids, OpenOptions::default())
        .unwrap()
        .map(|stored| stored.name.to_string())
}

#[test]
fn a_slide_finds_the_drawing_its_data_names() {
    let (package, slide) = build(
        "/ppt/slides/slide1.xml",
        Some("rId6"),
        &[("rId6", "/ppt/diagrams/drawing1.xml")],
    );
    assert_eq!(
        found(&package, &slide, &ids("rId2")),
        Some("/ppt/diagrams/drawing1.xml".to_owned())
    );
}

#[test]
fn a_word_document_part_finds_it_too() {
    let (package, part) = build(
        "/word/document.xml",
        Some("rId6"),
        &[("rId6", "/word/diagrams/drawing1.xml")],
    );
    assert_eq!(
        found(&package, &part, &ids("rId2")),
        Some("/word/diagrams/drawing1.xml".to_owned())
    );
}

#[test]
fn a_sheets_drawing_part_finds_it_too() {
    let (package, part) = build(
        "/xl/drawings/drawing1.xml",
        Some("rId6"),
        &[("rId6", "/xl/diagrams/drawing1.xml")],
    );
    assert_eq!(
        found(&package, &part, &ids("rId2")),
        Some("/xl/diagrams/drawing1.xml".to_owned())
    );
}

#[test]
fn the_extension_picks_among_several_drawings() {
    let (package, slide) = build(
        "/ppt/slides/slide1.xml",
        Some("rId8"),
        &[
            ("rId6", "/ppt/diagrams/drawing1.xml"),
            ("rId8", "/ppt/diagrams/drawing2.xml"),
        ],
    );
    assert_eq!(
        found(&package, &slide, &ids("rId2")),
        Some("/ppt/diagrams/drawing2.xml".to_owned())
    );
}

#[test]
fn a_diagram_with_no_stored_drawing_gives_none() {
    let (package, slide) = build("/ppt/slides/slide1.xml", None, &[]);
    assert_eq!(found(&package, &slide, &ids("rId2")), None);
}

#[test]
fn without_the_extension_the_one_drawing_of_the_holder_is_it() {
    let (package, slide) = build(
        "/ppt/slides/slide1.xml",
        None,
        &[("rId6", "/ppt/diagrams/drawing1.xml")],
    );
    assert_eq!(
        found(&package, &slide, &ids("rId2")),
        Some("/ppt/diagrams/drawing1.xml".to_owned())
    );
}

#[test]
fn without_the_extension_two_drawings_give_none() {
    let (package, slide) = build(
        "/ppt/slides/slide1.xml",
        None,
        &[
            ("rId6", "/ppt/diagrams/drawing1.xml"),
            ("rId7", "/ppt/diagrams/drawing2.xml"),
        ],
    );
    assert_eq!(found(&package, &slide, &ids("rId2")), None);
}

#[test]
fn an_id_that_names_no_relationship_gives_none() {
    let (package, slide) = build(
        "/ppt/slides/slide1.xml",
        Some("rId9"),
        &[("rId6", "/ppt/diagrams/drawing1.xml")],
    );
    assert_eq!(found(&package, &slide, &ids("rId2")), None);
}

#[test]
fn a_missing_data_relationship_or_part_gives_none() {
    let (package, slide) = build(
        "/ppt/slides/slide1.xml",
        Some("rId6"),
        &[("rId6", "/ppt/diagrams/drawing1.xml")],
    );
    assert_eq!(
        found(
            &package,
            &slide,
            &ExplicitRelationshipsToDiagramParts::default()
        ),
        None
    );
    assert_eq!(found(&package, &slide, &ids("rId77")), None);
    let mut missing = Package::new();
    let holder = set(&mut missing, "/ppt/slides/slide1.xml", "<root/>");
    missing
        .add_relationship(
            Some(&holder),
            "rId2",
            &Target::Part(name("/diagrams/gone.xml")),
            RelationshipType::DIAGRAM_DATA.transitional,
        )
        .unwrap();
    assert_eq!(found(&missing, &holder, &ids("rId2")), None);
}

#[test]
fn a_missing_drawing_part_gives_none() {
    let (mut package, slide) = build(
        "/ppt/slides/slide1.xml",
        Some("rId6"),
        &[("rId6", "/ppt/diagrams/drawing1.xml")],
    );
    package
        .remove_part(&name("/ppt/diagrams/drawing1.xml"))
        .unwrap();
    assert_eq!(found(&package, &slide, &ids("rId2")), None);
}

#[test]
fn an_unreadable_drawing_part_is_an_error() {
    let (mut package, slide) = build(
        "/ppt/slides/slide1.xml",
        Some("rId6"),
        &[("rId6", "/ppt/diagrams/drawing1.xml")],
    );
    set(&mut package, "/ppt/diagrams/drawing1.xml", "<dsp:drawing");
    stored(&package, &slide, &ids("rId2"), OpenOptions::default()).unwrap_err();
}

fn model(id: i64) -> ModelIdentifier {
    ModelIdentifier::from(id.to_string())
}

fn point(id: i64, kind: PointTypeMember) -> Point {
    let mut point = Point::default();
    point.model_id = Some(model(id));
    point.r#type = Some(PointType::Member(kind));
    point
}

fn connection(id: i64, parent: i64, child: i64, order: u32) -> Connection {
    let mut connection = Connection::default();
    connection.model_id = Some(model(id));
    connection.src_id = Some(model(parent));
    connection.dest_id = Some(model(child));
    connection.src_ord = Some(order.to_string().into());
    connection.dest_ord = Some("0".into());
    connection
}

fn data_of(points: Vec<Point>, connections: Vec<Connection>) -> DataModel {
    let mut data = DataModel::default();
    data.point_list.point = points;
    let mut list = ConnectionList::default();
    list.connection = connections;
    data.connection_list = Some(Box::new(list));
    data
}

#[cfg(feature = "transitional")]
fn all_ids() -> ExplicitRelationshipsToDiagramParts {
    let mut ids = ExplicitRelationshipsToDiagramParts::default();
    ids.cs = Some("rId5".into());
    ids.dm = Some("rId2".into());
    ids.lo = Some("rId3".into());
    ids.qs = Some("rId4".into());
    ids
}

#[cfg(feature = "transitional")]
fn with_four_parts(with_colors: bool) -> (Package, PartName) {
    let mut package = Package::new();
    let holder = set(&mut package, "/ppt/slides/slide1.xml", "<root/>");
    let options = WriteOptions::default;
    let data_name = name("/ppt/diagrams/data1.xml");
    diagram_data::store_transitional(&mut package, &data_name, &DataModel::default(), options())
        .unwrap();
    relate(
        &mut package,
        &holder,
        "rId2",
        &data_name,
        RelationshipType::DIAGRAM_DATA.transitional,
    );
    let layout_name = name("/ppt/diagrams/layout1.xml");
    diagram_layout_definition::store_transitional(
        &mut package,
        &layout_name,
        &LayoutDefinition::default(),
        options(),
    )
    .unwrap();
    relate(
        &mut package,
        &holder,
        "rId3",
        &layout_name,
        RelationshipType::DIAGRAM_LAYOUT.transitional,
    );
    let style_name = name("/ppt/diagrams/quickStyle1.xml");
    diagram_style::store_transitional(
        &mut package,
        &style_name,
        &StyleDefinition::default(),
        options(),
    )
    .unwrap();
    relate(
        &mut package,
        &holder,
        "rId4",
        &style_name,
        RelationshipType::DIAGRAM_QUICK_STYLE.transitional,
    );
    if with_colors {
        let colors_name = name("/ppt/diagrams/colors1.xml");
        diagram_colors::store_transitional(
            &mut package,
            &colors_name,
            &ColorTransformDefinitions::default(),
            options(),
        )
        .unwrap();
        relate(
            &mut package,
            &holder,
            "rId5",
            &colors_name,
            RelationshipType::DIAGRAM_COLORS.transitional,
        );
    }
    (package, holder)
}

#[cfg(feature = "transitional")]
fn four(package: &Package, holder: &PartName) -> Parts {
    parts(package, holder, &all_ids(), OpenOptions::default()).unwrap()
}

#[cfg(feature = "transitional")]
#[test]
fn the_four_parts_load_each_with_its_name() {
    let (package, slide) = with_four_parts(true);
    let found = four(&package, &slide);
    assert!(found.colors.is_some());
    assert!(found.data.is_some());
    assert!(found.layout.is_some());
    assert!(found.style.is_some());
    assert_eq!(found.colors_name, Some(name("/ppt/diagrams/colors1.xml")));
    assert_eq!(found.data_name, Some(name("/ppt/diagrams/data1.xml")));
    assert_eq!(found.layout_name, Some(name("/ppt/diagrams/layout1.xml")));
    assert_eq!(
        found.style_name,
        Some(name("/ppt/diagrams/quickStyle1.xml"))
    );
}

#[cfg(feature = "transitional")]
#[test]
fn a_missing_colours_relationship_leaves_only_colours_none() {
    let (package, slide) = with_four_parts(false);
    let found = four(&package, &slide);
    assert!(found.colors.is_none());
    assert_eq!(found.colors_name, None);
    assert!(found.data.is_some());
    assert!(found.layout.is_some());
    assert!(found.style.is_some());
}

#[cfg(feature = "transitional")]
#[test]
fn an_id_that_names_nothing_or_no_id_leaves_the_part_none() {
    let (package, slide) = with_four_parts(true);
    let mut ids = all_ids();
    ids.lo = Some("rId99".into());
    ids.qs = None;
    let found = parts(&package, &slide, &ids, OpenOptions::default()).unwrap();
    assert!(found.layout.is_none());
    assert!(found.style.is_none());
    assert!(found.data.is_some());
    assert!(found.colors.is_some());
}

#[cfg(feature = "transitional")]
#[test]
fn a_part_that_cannot_be_read_is_an_error() {
    let (mut package, slide) = with_four_parts(true);
    set(&mut package, "/ppt/diagrams/layout1.xml", "<dgm:layoutDef");
    parts(&package, &slide, &all_ids(), OpenOptions::default()).unwrap_err();
}

#[test]
fn three_nodes_are_the_roots_children_in_order() {
    let data = data_of(
        vec![
            point(1, PointTypeMember::Doc),
            point(2, PointTypeMember::Node),
            point(3, PointTypeMember::Node),
            point(4, PointTypeMember::Node),
        ],
        vec![
            connection(10, 1, 4, 2),
            connection(11, 1, 2, 0),
            connection(12, 1, 3, 1),
        ],
    );
    let found = tree(&data);
    assert_eq!(found.root, Some(0));
    assert_eq!(found.nodes[0].children, vec![1, 2, 3]);
    assert_eq!(found.nodes[3].parent, Some(0));
    assert_eq!(found.skipped, 0);
}

#[test]
fn the_same_order_keeps_the_files_order() {
    let data = data_of(
        vec![
            point(1, PointTypeMember::Doc),
            point(2, PointTypeMember::Node),
            point(3, PointTypeMember::Node),
        ],
        vec![connection(10, 1, 3, 0), connection(11, 1, 2, 0)],
    );
    assert_eq!(tree(&data).nodes[0].children, vec![2, 1]);
}

#[test]
fn two_levels_put_grandchildren_under_their_parents() {
    let data = data_of(
        vec![
            point(1, PointTypeMember::Doc),
            point(2, PointTypeMember::Node),
            point(3, PointTypeMember::Node),
            point(4, PointTypeMember::Node),
            point(5, PointTypeMember::Node),
        ],
        vec![
            connection(10, 1, 2, 0),
            connection(11, 2, 3, 0),
            connection(12, 2, 4, 1),
            connection(13, 1, 5, 1),
        ],
    );
    let found = tree(&data);
    assert_eq!(found.nodes[0].children, vec![1, 4]);
    assert_eq!(found.nodes[1].children, vec![2, 3]);
    assert_eq!(found.nodes[2].parent, Some(1));
    assert_eq!(found.nodes[4].parent, Some(0));
    assert_eq!(found.nodes[4].children, Vec::<usize>::new());
}

#[test]
fn a_child_has_its_two_transitions() {
    let mut link = connection(10, 1, 2, 0);
    link.par_trans_id = Some(model(3));
    link.sib_trans_id = Some(model(4));
    let data = data_of(
        vec![
            point(1, PointTypeMember::Doc),
            point(2, PointTypeMember::Node),
            point(3, PointTypeMember::ParTrans),
            point(4, PointTypeMember::SibTrans),
        ],
        vec![link],
    );
    let found = tree(&data);
    assert_eq!(found.nodes[1].parent_transition, Some(2));
    assert_eq!(found.nodes[1].sibling_transition, Some(3));
    assert_eq!(found.nodes[2].kind, Kind::ParTrans);
    assert_eq!(found.nodes[3].kind, Kind::SibTrans);
    assert_eq!(found.nodes[0].parent_transition, None);
}

#[test]
fn presentation_points_are_nodes_and_their_connections_make_no_edge() {
    let mut presentation_of = connection(10, 2, 3, 0);
    presentation_of.r#type = Some(ConnectionType::Member(ConnectionTypeMember::PresOf));
    let mut presentation_parent = connection(11, 3, 4, 0);
    presentation_parent.r#type = Some(ConnectionType::Member(ConnectionTypeMember::PresParOf));
    let mut unknown = connection(12, 1, 4, 0);
    unknown.r#type = Some(ConnectionType::Member(
        ConnectionTypeMember::UnknownRelationship,
    ));
    let data = data_of(
        vec![
            point(1, PointTypeMember::Doc),
            point(2, PointTypeMember::Node),
            point(3, PointTypeMember::Pres),
            point(4, PointTypeMember::Pres),
        ],
        vec![
            connection(9, 1, 2, 0),
            presentation_of,
            presentation_parent,
            unknown,
        ],
    );
    let found = tree(&data);
    assert_eq!(found.nodes[2].kind, Kind::Pres);
    assert_eq!(found.nodes[3].kind, Kind::Pres);
    assert_eq!(found.nodes[0].children, vec![1]);
    assert_eq!(found.nodes[2].parent, None);
    assert_eq!(found.nodes[3].parent, None);
    assert_eq!(found.skipped, 0);
}

#[test]
fn a_point_and_a_connection_without_a_type_are_a_node_and_a_parent_of() {
    let mut bare = Point::default();
    bare.model_id = Some(model(2));
    let data = data_of(
        vec![point(1, PointTypeMember::Doc), bare],
        vec![connection(10, 1, 2, 0)],
    );
    let found = tree(&data);
    assert_eq!(found.nodes[1].kind, Kind::Node);
    assert_eq!(found.nodes[0].children, vec![1]);
}

#[test]
fn a_connection_to_no_point_is_skipped_and_counted() {
    let mut no_source = connection(11, 1, 2, 0);
    no_source.src_id = None;
    let data = data_of(
        vec![
            point(1, PointTypeMember::Doc),
            point(2, PointTypeMember::Node),
        ],
        vec![
            connection(10, 1, 77, 0),
            connection(12, 88, 2, 0),
            no_source,
            connection(13, 1, 2, 0),
        ],
    );
    let found = tree(&data);
    assert_eq!(found.skipped, 3);
    assert_eq!(found.nodes[0].children, vec![1]);
}

#[test]
fn a_second_parent_is_skipped_and_the_first_is_kept() {
    let data = data_of(
        vec![
            point(1, PointTypeMember::Doc),
            point(2, PointTypeMember::Node),
            point(3, PointTypeMember::Node),
        ],
        vec![
            connection(10, 1, 2, 0),
            connection(11, 1, 3, 1),
            connection(12, 3, 2, 0),
        ],
    );
    let found = tree(&data);
    assert_eq!(found.skipped, 1);
    assert_eq!(found.nodes[1].parent, Some(0));
    assert_eq!(found.nodes[2].children, Vec::<usize>::new());
}

#[test]
fn a_cycle_is_cut_where_the_walk_meets_the_root_again() {
    let data = data_of(
        vec![
            point(1, PointTypeMember::Doc),
            point(2, PointTypeMember::Node),
            point(3, PointTypeMember::Node),
        ],
        vec![
            connection(10, 1, 2, 0),
            connection(11, 2, 3, 0),
            connection(12, 3, 1, 0),
        ],
    );
    let found = tree(&data);
    assert_eq!(found.skipped, 1);
    assert_eq!(found.nodes[0].parent, None);
    assert_eq!(found.nodes[0].children, vec![1]);
    assert_eq!(found.nodes[1].children, vec![2]);
    assert_eq!(found.nodes[2].children, Vec::<usize>::new());
}

#[test]
fn a_cycle_with_no_document_point_is_cut_at_its_first_point() {
    let data = data_of(
        vec![
            point(1, PointTypeMember::Node),
            point(2, PointTypeMember::Node),
        ],
        vec![connection(10, 1, 2, 0), connection(11, 2, 1, 0)],
    );
    let found = tree(&data);
    assert_eq!(found.skipped, 1);
    assert_eq!(found.nodes[0].parent, None);
    assert_eq!(found.nodes[1].parent, Some(0));
    assert_eq!(found.nodes[0].children, vec![1]);
    assert_eq!(found.nodes[1].children, Vec::<usize>::new());
}

#[test]
fn a_three_point_cycle_with_no_document_point_is_cut_at_its_first_point() {
    let data = data_of(
        vec![
            point(1, PointTypeMember::Node),
            point(2, PointTypeMember::Node),
            point(3, PointTypeMember::Node),
        ],
        vec![
            connection(10, 1, 2, 0),
            connection(11, 2, 3, 0),
            connection(12, 3, 1, 0),
        ],
    );
    let found = tree(&data);
    assert_eq!(found.skipped, 1);
    assert_eq!(found.nodes[0].parent, None);
    assert_eq!(found.nodes[0].children, vec![1]);
    assert_eq!(found.nodes[1].children, vec![2]);
    assert_eq!(found.nodes[2].children, Vec::<usize>::new());
}

#[test]
fn a_cycle_the_document_point_does_not_reach_is_cut() {
    let data = data_of(
        vec![
            point(1, PointTypeMember::Doc),
            point(2, PointTypeMember::Node),
            point(3, PointTypeMember::Node),
            point(4, PointTypeMember::Node),
        ],
        vec![
            connection(10, 1, 2, 0),
            connection(11, 3, 4, 0),
            connection(12, 4, 3, 0),
        ],
    );
    let found = tree(&data);
    assert_eq!(found.skipped, 1);
    assert_eq!(found.nodes[0].children, vec![1]);
    assert_eq!(found.nodes[1].parent, Some(0));
    assert_eq!(found.nodes[2].parent, None);
    assert_eq!(found.nodes[2].children, vec![3]);
    assert_eq!(found.nodes[3].children, Vec::<usize>::new());
}

#[test]
fn a_subtree_the_document_point_does_not_reach_keeps_every_connection() {
    let data = data_of(
        vec![
            point(1, PointTypeMember::Doc),
            point(2, PointTypeMember::Node),
            point(3, PointTypeMember::Node),
        ],
        vec![connection(10, 2, 3, 0)],
    );
    let found = tree(&data);
    assert_eq!(found.skipped, 0);
    assert_eq!(found.nodes[1].children, vec![2]);
    assert_eq!(found.nodes[2].parent, Some(1));
}

#[test]
fn a_point_hanging_from_a_cycle_keeps_its_connection() {
    let data = data_of(
        vec![
            point(1, PointTypeMember::Node),
            point(2, PointTypeMember::Node),
            point(3, PointTypeMember::Node),
        ],
        vec![
            connection(10, 2, 3, 0),
            connection(11, 1, 2, 0),
            connection(12, 2, 1, 0),
        ],
    );
    let found = tree(&data);
    assert_eq!(found.skipped, 1);
    assert_eq!(found.nodes[0].parent, None);
    assert_eq!(found.nodes[1].children, vec![2]);
    assert_eq!(found.nodes[2].parent, Some(1));
}

#[test]
fn a_point_joined_to_itself_is_skipped() {
    let data = data_of(
        vec![point(1, PointTypeMember::Doc)],
        vec![connection(10, 1, 1, 0)],
    );
    let found = tree(&data);
    assert_eq!(found.skipped, 1);
    assert_eq!(found.nodes[0].parent, None);
}

#[test]
fn data_with_no_document_point_has_no_root() {
    let data = data_of(
        vec![
            point(1, PointTypeMember::Node),
            point(2, PointTypeMember::Node),
        ],
        vec![connection(10, 1, 2, 0)],
    );
    let found = tree(&data);
    assert_eq!(found.root, None);
    assert_eq!(found.nodes[0].children, vec![1]);
}

#[test]
fn data_with_no_points_and_no_connections_is_an_empty_tree() {
    let data = DataModel::default();
    let found = tree(&data);
    assert_eq!(found.nodes.len(), 0);
    assert_eq!(found.root, None);
    assert_eq!(found.skipped, 0);
}

#[test]
fn a_nodes_text_is_its_text_body() {
    let mut with_text = point(2, PointTypeMember::Node);
    with_text.text_body = Some(Box::new(TextBody::default()));
    let data = data_of(vec![point(1, PointTypeMember::Doc), with_text], vec![]);
    let found = tree(&data);
    assert!(text(&found.nodes[0]).is_none());
    assert_eq!(text(&found.nodes[1]), Some(&TextBody::default()));
}

#[test]
fn a_placeholder_gives_its_text() {
    let mut marked = point(2, PointTypeMember::Node);
    let mut properties = PropertySet::default();
    properties.phldr = Some("true".into());
    properties.phldr_t = Some("[Text]".into());
    marked.property_set = Some(Box::new(properties));
    let mut bare = point(3, PointTypeMember::Node);
    let mut flagged = PropertySet::default();
    flagged.phldr = Some("1".into());
    bare.property_set = Some(Box::new(flagged));
    let mut off = point(4, PointTypeMember::Node);
    let mut unflagged = PropertySet::default();
    unflagged.phldr = Some("false".into());
    unflagged.phldr_t = Some("[Text]".into());
    off.property_set = Some(Box::new(unflagged));
    let data = data_of(
        vec![point(1, PointTypeMember::Doc), marked, bare, off],
        vec![],
    );
    let found = tree(&data);
    assert_eq!(placeholder(&found.nodes[0]), None);
    assert_eq!(placeholder(&found.nodes[1]), Some("[Text]"));
    assert_eq!(placeholder(&found.nodes[2]), Some(""));
    assert_eq!(placeholder(&found.nodes[3]), None);
}

/// The opaque colour of six hexadecimal digits.
fn rgba(digits: &str) -> Rgba {
    let byte = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).unwrap();
    Rgba::new(byte(0), byte(2), byte(4), 100_000)
}

/// An `a:srgbClr` of `digits` with `changes`.
fn hex(digits: &str, changes: Vec<ColorTransformContent>) -> ColorContent {
    let mut color = RGBColorModelHexVariant::default();
    color.val = Some(HexadecimalColorValue::from(digits.to_owned()));
    color.content = changes;
    ColorContent::from(color)
}

/// An `a:schemeClr` of `name`.
fn scheme_color(name: StSchemeColorValMember) -> ColorContent {
    let mut color = SchemeColor::default();
    color.val = Some(StSchemeColorVal::from(name));
    ColorContent::from(color)
}

/// An `a:alpha` of `thousandths` of a percent.
fn alpha(thousandths: &str) -> ColorTransformContent {
    let mut alpha = Alpha::default();
    alpha.val = Some(PositiveFixedPercentage::from(thousandths.to_owned()));
    ColorTransformContent::from(alpha)
}

/// An `a:hueOff` of `degrees`.
fn hue_offset(degrees: i64) -> ColorTransformContent {
    let mut offset = HueOffset::default();
    offset.val = Some(Angle::from((degrees * 60_000).to_string()));
    ColorTransformContent::from(offset)
}

fn method(member: Option<ColorApplicationMethodTypeMember>) -> Option<ColorApplicationMethodType> {
    member.map(ColorApplicationMethodType::from)
}

/// A `dgm:fillClrLst` of `colors` whose `meth` is `member`, absent for `None`.
fn fill_list(
    member: Option<ColorApplicationMethodTypeMember>,
    colors: Vec<ColorContent>,
) -> FillColorList {
    let mut list = FillColorList::default();
    list.meth = method(member);
    list.content = colors;
    list
}

/// The colours a theme with no colours gives each of `count` shapes from `list`.
fn spread_over(list: &FillColorList, count: usize) -> Vec<Option<Rgba>> {
    let colors = ThemeColors::default();
    (0..count)
        .map(|index| spread(list, index, count, Formats::new(&colors, None)))
        .collect()
}

/// Each of `digits` as an opaque colour.
fn opaque(digits: &[&str]) -> Vec<Option<Rgba>> {
    digits.iter().map(|text| Some(rgba(text))).collect()
}

#[test]
fn a_list_of_one_colour_gives_it_for_every_shape() {
    let methods = [
        None,
        Some(ColorApplicationMethodTypeMember::Cycle),
        Some(ColorApplicationMethodTypeMember::Repeat),
        Some(ColorApplicationMethodTypeMember::Span),
    ];
    for member in methods {
        let list = fill_list(member, vec![hex(RED, vec![])]);
        assert_eq!(spread_over(&list, 4), opaque(&[RED, RED, RED, RED]));
    }
}

#[test]
fn repeat_gives_the_lists_colours_in_turn() {
    let list = fill_list(
        Some(ColorApplicationMethodTypeMember::Repeat),
        vec![hex(RED, vec![]), hex(BLUE, vec![])],
    );
    assert_eq!(spread_over(&list, 5), opaque(&[RED, BLUE, RED, BLUE, RED]));
    let three = fill_list(
        Some(ColorApplicationMethodTypeMember::Repeat),
        vec![hex(RED, vec![]), hex(GREEN, vec![]), hex(BLUE, vec![])],
    );
    assert_eq!(
        spread_over(&three, 7),
        opaque(&[RED, GREEN, BLUE, RED, GREEN, BLUE, RED])
    );
}

#[test]
fn cycle_goes_from_the_first_colour_to_the_last_and_back() {
    // Five shapes lie 0, 1/4, 1/2, 3/4 and 1 of the way along red, blue, red. A quarter is halfway
    // from red at 0 degrees to blue at 240: 120 degrees, green; three quarters is halfway from
    // blue back to red: 120 degrees too.
    let list = fill_list(
        Some(ColorApplicationMethodTypeMember::Cycle),
        vec![hex(RED, vec![]), hex(BLUE, vec![])],
    );
    assert_eq!(
        spread_over(&list, 5),
        opaque(&[RED, GREEN, BLUE, GREEN, RED])
    );
    let three = fill_list(
        Some(ColorApplicationMethodTypeMember::Cycle),
        vec![hex(RED, vec![]), hex(GREEN, vec![]), hex(BLUE, vec![])],
    );
    assert_eq!(
        spread_over(&three, 5),
        opaque(&[RED, GREEN, BLUE, GREEN, RED])
    );
}

#[test]
fn span_goes_from_the_first_colour_to_the_last() {
    // The middle of three shapes is halfway from red at 0 degrees to blue at 240: 120 degrees,
    // green.
    let list = fill_list(
        Some(ColorApplicationMethodTypeMember::Span),
        vec![hex(RED, vec![]), hex(BLUE, vec![])],
    );
    assert_eq!(spread_over(&list, 3), opaque(&[RED, GREEN, BLUE]));
    // Of five, the second is a quarter of the way, 60 degrees, yellow; the fourth three quarters,
    // 180 degrees, cyan.
    assert_eq!(
        spread_over(&list, 5),
        opaque(&[RED, "FFFF00", GREEN, "00FFFF", BLUE])
    );
    // Along three colours, the second of five is halfway from red to green, 60 degrees.
    let three = fill_list(
        Some(ColorApplicationMethodTypeMember::Span),
        vec![hex(RED, vec![]), hex(GREEN, vec![]), hex(BLUE, vec![])],
    );
    assert_eq!(
        spread_over(&three, 5),
        opaque(&[RED, "FFFF00", GREEN, "00FFFF", BLUE])
    );
}

#[test]
fn a_list_with_no_method_spans() {
    let list = fill_list(None, vec![hex(RED, vec![]), hex(BLUE, vec![])]);
    assert_eq!(spread_over(&list, 3), opaque(&[RED, GREEN, BLUE]));
}

#[test]
fn the_hue_direction_changes_nothing() {
    // From blue at 240 degrees to red at 0 the hue goes down to 120, green, not up through 300,
    // magenta, whichever way the list states.
    for direction in [
        None,
        Some(HueDirectionMember::Cw),
        Some(HueDirectionMember::Ccw),
    ] {
        let mut list = fill_list(
            Some(ColorApplicationMethodTypeMember::Span),
            vec![hex(BLUE, vec![]), hex(RED, vec![])],
        );
        list.hue_dir = direction.map(HueDirection::from);
        assert_eq!(spread_over(&list, 3), opaque(&[BLUE, GREEN, RED]));
    }
}

#[test]
fn one_shape_takes_the_first_colour() {
    for member in [
        ColorApplicationMethodTypeMember::Cycle,
        ColorApplicationMethodTypeMember::Repeat,
        ColorApplicationMethodTypeMember::Span,
    ] {
        let list = fill_list(Some(member), vec![hex(RED, vec![]), hex(BLUE, vec![])]);
        assert_eq!(spread_over(&list, 1), opaque(&[RED]));
    }
}

#[test]
fn a_colours_changes_apply_before_the_step_between() {
    // Red turned 60 degrees is yellow, at 60 degrees; halfway to blue at 240 is 150 degrees:
    // green, and blue at half of 255, 127.5, rounded up.
    let list = fill_list(
        None,
        vec![hex(RED, vec![hue_offset(60)]), hex(BLUE, vec![])],
    );
    assert_eq!(spread_over(&list, 3), opaque(&["FFFF00", "00FF80", BLUE]));
    // An opacity of 20% and one of 60%: halfway is 40%.
    let faded = fill_list(
        None,
        vec![
            hex(RED, vec![alpha("20000")]),
            hex(BLUE, vec![alpha("60000")]),
        ],
    );
    assert_eq!(
        spread_over(&faded, 3),
        vec![
            Some(Rgba::new(255, 0, 0, 20_000)),
            Some(Rgba::new(0, 255, 0, 40_000)),
            Some(Rgba::new(0, 0, 255, 60_000)),
        ]
    );
}

#[test]
fn no_colour_for_an_empty_list_or_a_place_past_the_count() {
    let colors = ThemeColors::default();
    let formats = Formats::new(&colors, None);
    let empty = fill_list(None, Vec::new());
    assert_eq!(spread(&empty, 0, 1, formats), None);
    let list = fill_list(None, vec![hex(RED, vec![])]);
    assert_eq!(spread(&list, 3, 3, formats), None);
    assert_eq!(spread(&list, 0, 0, formats), None);
}

/// The colours of a theme whose `accent2` is ED7D31, `accent3` A5A5A5, `lt1` FFFFFF and `dk1`
/// 000000.
fn theme_colors() -> ThemeColors {
    let mut scheme = ColorScheme::default();
    *scheme.accent_2.content = hex("ED7D31", vec![]);
    *scheme.accent_3.content = hex("A5A5A5", vec![]);
    *scheme.light_1.content = hex("FFFFFF", vec![]);
    *scheme.dark_1.content = hex("000000", vec![]);
    ThemeColors::new(Some(&scheme), SchemeMap::default())
}

/// A shape style whose references name the line style 2, the fill style 1, the effect style 3
/// and the minor font, each with the colour 123456.
fn label_style() -> ShapeStyle {
    let own = || Some(Box::new(hex("123456", vec![])));
    let mut line = LineReference::default();
    line.idx = Some(StyleMatrixColumnIndex::from("2".to_owned()));
    line.content = own();
    let mut fill_reference = FillReference::default();
    fill_reference.idx = Some(StyleMatrixColumnIndex::from("1".to_owned()));
    fill_reference.content = own();
    let mut effect = EffectReference::default();
    effect.idx = Some(StyleMatrixColumnIndex::from("3".to_owned()));
    effect.content = own();
    let mut font = FontReference::default();
    font.idx = Some(FontCollectionIndex::from(FontCollectionIndexMember::Minor));
    font.content = own();
    let mut style = ShapeStyle::default();
    *style.line_reference = line;
    *style.fill_reference = fill_reference;
    *style.effect_reference = effect;
    *style.font_reference = font;
    style
}

/// A style part with the label `name` of [`label_style`], and with `scene`, `body` and `text`.
fn style_part(
    name: &str,
    scene: Option<Scene3d>,
    body: Option<Sp3d>,
    text: Option<TextProperties>,
) -> StyleDefinition {
    let mut label = StyleLabelStyleLabel::default();
    label.name = Some(name.into());
    label.shape_style = Some(Box::new(label_style()));
    label.scene3d = scene.map(Box::new);
    label.sp3d = body.map(Box::new);
    label.text_properties = text.map(Box::new);
    let mut style = StyleDefinition::default();
    style.style_label_style_label = vec![label];
    style
}

/// A colours part whose label `name` repeats `accent2` and `accent3` as fills, has the line
/// `lt1`, an empty effect list, the text fill `dk1`, the text line FF0000 and no text effect.
fn colors_part(name: &str) -> ColorTransformDefinitions {
    let mut label = StyleLabel::default();
    label.name = Some(name.into());
    label.fill_color_list = Some(Box::new(fill_list(
        Some(ColorApplicationMethodTypeMember::Repeat),
        vec![
            scheme_color(StSchemeColorValMember::Accent2),
            scheme_color(StSchemeColorValMember::Accent3),
        ],
    )));
    let mut line = LineColorList::default();
    line.content = vec![scheme_color(StSchemeColorValMember::Lt1)];
    label.line_color_list = Some(Box::new(line));
    label.effect_color_list = Some(Box::new(EffectColorList::default()));
    let mut text_fill = TextFillColorList::default();
    text_fill.content = vec![scheme_color(StSchemeColorValMember::Dk1)];
    label.text_fill_color_list = Some(Box::new(text_fill));
    let mut text_line = TextLineColorList::default();
    text_line.content = vec![hex(RED, vec![])];
    label.text_line_color_list = Some(Box::new(text_line));
    label.text_effect_color_list = Some(Box::new(TextEffectColorList::default()));
    let mut colors = ColorTransformDefinitions::default();
    colors.style_label = vec![label];
    colors
}

#[test]
fn a_labels_references_carry_the_colours_of_its_shape() {
    let colors = theme_colors();
    let formats = Formats::new(&colors, None);
    let found = look(
        &style_part("node1", None, None, None),
        &colors_part("node1"),
        "node1",
        1,
        3,
        formats,
    )
    .unwrap();
    let mut expected = label_style();
    expected.fill_reference.content = Some(Box::new(hex("A5A5A5", vec![])));
    expected.line_reference.content = Some(Box::new(hex("FFFFFF", vec![])));
    expected.font_reference.content = Some(Box::new(hex("000000", vec![])));
    assert_eq!(found.style, expected);
    assert_eq!(found.text_line, Some(rgba(RED)));
    assert_eq!(found.text_effect, None);
}

#[test]
fn a_caller_resolves_the_look_as_any_shapes_style() {
    let mut placeholder = SchemeColor::default();
    placeholder.val = Some(StSchemeColorVal::from(StSchemeColorValMember::PhClr));
    let mut solid = SolidFill::default();
    solid.content = Some(Box::new(ColorContent::from(placeholder)));
    let mut scheme = FormatScheme::default();
    scheme.fill_style_list.content = vec![FillPropertiesContent::from(solid)];
    let colors = theme_colors();
    let formats = Formats::new(&colors, Some(&scheme));
    let style = style_part("node1", None, None, None);
    let lists = colors_part("node1");
    let second = look(&style, &lists, "node1", 1, 3, formats).unwrap();
    let third = look(&style, &lists, "node1", 2, 3, formats).unwrap();
    let properties = ShapeProperties::default();
    assert_eq!(
        fill(&properties, Some(&second.style), formats),
        Fill::Solid(Some(rgba("A5A5A5")))
    );
    assert_eq!(
        fill(&properties, Some(&third.style), formats),
        Fill::Solid(Some(rgba("ED7D31")))
    );
}

#[test]
fn a_colour_with_an_opacity_is_written_with_it() {
    let mut label = StyleLabel::default();
    label.name = Some("node1".into());
    label.fill_color_list = Some(Box::new(fill_list(
        None,
        vec![hex(RED, vec![alpha("50000")])],
    )));
    let mut definitions = ColorTransformDefinitions::default();
    definitions.style_label = vec![label];
    let colors = ThemeColors::default();
    let found = look(
        &style_part("node1", None, None, None),
        &definitions,
        "node1",
        0,
        1,
        Formats::new(&colors, None),
    )
    .unwrap();
    assert_eq!(
        found.style.fill_reference.content,
        Some(Box::new(hex(RED, vec![alpha("50000")])))
    );
}

#[test]
fn a_3d_label_gives_its_scene_body_and_text() {
    let mut scene = Scene3d::default();
    scene.camera.zoom = Some(PositivePercentageValueWithSign::from("50000".to_owned()));
    let mut body = Sp3d::default();
    body.extrusion_h = Some(PositiveCoordinate::from("12700".to_owned()));
    let text = TextProperties::default();
    let colors = ThemeColors::default();
    let found = look(
        &style_part(
            "node0",
            Some(scene.clone()),
            Some(body.clone()),
            Some(text.clone()),
        ),
        &ColorTransformDefinitions::default(),
        "node0",
        0,
        1,
        Formats::new(&colors, None),
    )
    .unwrap();
    assert_eq!(found.scene, Some(scene));
    assert_eq!(found.body, Some(body));
    assert_eq!(found.text, Some(text));
}

#[test]
fn a_label_the_style_part_lacks_gives_none() {
    let colors = theme_colors();
    let formats = Formats::new(&colors, None);
    let style = style_part("node1", None, None, None);
    assert_eq!(
        look(&style, &colors_part("node2"), "node2", 0, 1, formats),
        None
    );
}

#[test]
fn a_label_the_colours_part_lacks_keeps_the_style_parts_colours() {
    let colors = theme_colors();
    let found = look(
        &style_part("node1", None, None, None),
        &colors_part("node2"),
        "node1",
        0,
        1,
        Formats::new(&colors, None),
    );
    let expected = Look {
        body: None,
        scene: None,
        style: label_style(),
        text: None,
        text_effect: None,
        text_line: None,
    };
    assert_eq!(found, Some(expected));
}

#[test]
fn a_presentation_point_states_its_place_and_count() {
    let mut stating = point(5, PointTypeMember::Pres);
    let mut set = PropertySet::default();
    set.pres_style_lbl = Some("node1".into());
    set.pres_style_idx = Some("2".into());
    set.pres_style_cnt = Some("5".into());
    stating.property_set = Some(Box::new(set));
    assert_eq!(stated(&stating), Some((2, 5)));
    let mut counted_only = point(6, PointTypeMember::Pres);
    let mut partial = PropertySet::default();
    partial.pres_style_cnt = Some("0".into());
    counted_only.property_set = Some(Box::new(partial));
    assert_eq!(stated(&counted_only), None);
    let mut negative = point(7, PointTypeMember::Pres);
    let mut minus = PropertySet::default();
    minus.pres_style_idx = Some("-1".into());
    minus.pres_style_cnt = Some("-1".into());
    negative.property_set = Some(Box::new(minus));
    assert_eq!(stated(&negative), None);
    assert_eq!(stated(&point(8, PointTypeMember::Pres)), None);
}

fn spelled(text: &str) -> PropertySetCustomizedValue {
    PropertySetCustomizedValue::Spelled(text.into())
}

#[test]
fn a_transitional_percentage_is_its_thousandths_over_one_hundred_thousand() {
    let mut set = PropertySet::default();
    set.cust_lin_fact_x = Some(spelled("150000"));
    set.cust_lin_fact_y = Some(PropertySetCustomizedValue::Member(
        PropertySetCustomizedValueMember::Int(-25000),
    ));
    set.cust_lin_fact_neighbor_x = Some(spelled("50000"));
    set.cust_lin_fact_neighbor_y = Some(spelled("0"));
    set.cust_scale_x = Some(spelled("80000"));
    set.cust_scale_y = Some(spelled("120000"));
    set.cust_rad_scale_rad = Some(spelled("100000"));
    set.cust_rad_scale_inc = Some(spelled("-50000"));
    let found = customized(&set);
    assert_eq!(found.linear_factor_x(), Some(1.5_f64));
    assert_eq!(found.linear_factor_y(), Some(-0.25_f64));
    assert_eq!(found.linear_factor_neighbor_x(), Some(0.5_f64));
    assert_eq!(found.linear_factor_neighbor_y(), Some(0.0_f64));
    assert_eq!(found.scale_x(), Some(0.8_f64));
    assert_eq!(found.scale_y(), Some(1.2_f64));
    assert_eq!(found.radial_scale_radius(), Some(1.0_f64));
    assert_eq!(found.radial_scale_increment(), Some(-0.5_f64));
}

#[test]
fn a_strict_percentage_is_its_number_over_one_hundred() {
    let mut set = PropertySet::default();
    set.cust_lin_fact_x = Some(spelled("150%"));
    set.cust_lin_fact_y = Some(PropertySetCustomizedValue::Member(
        PropertySetCustomizedValueMember::PercentageValueWithSign(-25.0_f64),
    ));
    set.cust_lin_fact_neighbor_x = Some(spelled("50%"));
    set.cust_lin_fact_neighbor_y = Some(spelled("0%"));
    set.cust_scale_x = Some(spelled("80%"));
    set.cust_scale_y = Some(spelled("120%"));
    set.cust_rad_scale_rad = Some(spelled("100%"));
    set.cust_rad_scale_inc = Some(spelled("-50%"));
    let found = customized(&set);
    assert_eq!(found.linear_factor_x(), Some(1.5_f64));
    assert_eq!(found.linear_factor_y(), Some(-0.25_f64));
    assert_eq!(found.linear_factor_neighbor_x(), Some(0.5_f64));
    assert_eq!(found.linear_factor_neighbor_y(), Some(0.0_f64));
    assert_eq!(found.scale_x(), Some(0.8_f64));
    assert_eq!(found.scale_y(), Some(1.2_f64));
    assert_eq!(found.radial_scale_radius(), Some(1.0_f64));
    assert_eq!(found.radial_scale_increment(), Some(-0.5_f64));
}

#[test]
fn a_size_is_emu_over_twelve_thousand_seven_hundred_and_an_angle_is_sixty_thousandths() {
    let mut set = PropertySet::default();
    set.cust_sz_x = Some("254000".into());
    set.cust_sz_y = Some("-127000".into());
    set.cust_ang = Some("5400000".into());
    let found = customized(&set);
    assert_eq!(found.width(), Some(20.0_f64));
    assert_eq!(found.height(), Some(-10.0_f64));
    assert_eq!(found.angle(), Some(90.0_f64));
}

#[test]
fn the_flags_read_a_boolean_and_are_false_when_absent_or_unreadable() {
    let mut set = PropertySet::default();
    set.cust_flip_hor = Some("true".into());
    set.cust_flip_vert = Some("1".into());
    set.cust_t = Some("false".into());
    let found = customized(&set);
    assert!(found.flip_horizontal());
    assert!(found.flip_vertical());
    assert!(!found.text_changed());
    let mut other = PropertySet::default();
    other.cust_flip_hor = Some("yes".into());
    other.cust_t = Some("0".into());
    let other_found = customized(&other);
    assert!(!other_found.flip_horizontal());
    assert!(!other_found.flip_vertical());
    assert!(!other_found.text_changed());
}

#[test]
fn an_absent_or_unreadable_custom_value_is_none() {
    let none = customized(&PropertySet::default());
    assert_eq!(none, Customized::default());
    assert_eq!(none.scale_x(), None);
    assert_eq!(none.width(), None);
    assert_eq!(none.angle(), None);
    let mut set = PropertySet::default();
    set.cust_scale_x = Some(spelled("wide"));
    set.cust_scale_y = Some(spelled("9999999999999"));
    set.cust_sz_x = Some("1.5".into());
    set.cust_sz_y = Some("".into());
    set.cust_ang = Some("turn".into());
    let found = customized(&set);
    assert_eq!(found.scale_x(), None);
    assert_eq!(found.scale_y(), None);
    assert_eq!(found.width(), None);
    assert_eq!(found.height(), None);
    assert_eq!(found.angle(), None);
}
