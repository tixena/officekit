use super::{Kind, placeholder, stored, text, tree};
#[cfg(feature = "transitional")]
use super::{Parts, parts};
#[cfg(feature = "transitional")]
use crate::parts::{diagram_colors, diagram_data, diagram_layout_definition, diagram_style};
#[cfg(feature = "transitional")]
use officekit_markup::diagram::{ColorTransformDefinitions, LayoutDefinition, StyleDefinition};
use officekit_markup::diagram::{
    Connection, ConnectionList, ConnectionType, ConnectionTypeMember, DataModel,
    ExplicitRelationshipsToDiagramParts, ModelIdentifier, Point, PointType, PointTypeMember,
    PropertySet, TextBody,
};
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
#[cfg(feature = "transitional")]
use officekit_xml::write::WriteOptions;

const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const DGM: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
const DSP: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";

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
