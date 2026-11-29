use super::stored;
use officekit_markup::diagram::ExplicitRelationshipsToDiagramParts;
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};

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
