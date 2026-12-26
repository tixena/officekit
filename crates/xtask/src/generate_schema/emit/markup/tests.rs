use alloc::collections::BTreeSet;
use std::path::Path;

use os_shim::mock::MemorySystem;

use super::names::{Overrides, Titles};
use super::render::layout::{self, Expr};
use super::structs::{Attribute, Body, Catalog, Child, Node, Occurs, Target, Value};
use super::{Crate, Data, Source, assign, enums, namespaces, render};
use crate::generate_schema::model::SchemaSet;
use crate::generate_schema::sdk_data::SdkData;

const NAMESPACES: &str = r#"[
  {"Prefix": "x", "Uri": "http://schemas.openxmlformats.org/spreadsheetml/2006/main"},
  {"Prefix": "xml", "Uri": "http://www.w3.org/XML/1998/namespace"}
]"#;

/// `x:t` and `x:v` of the simple type `sml.xsd` gives them, and `x:plain` and `x:lone` of the same.
const SML: &str = r#"<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
  xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
  elementFormDefault="qualified"
  targetNamespace="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <xsd:simpleType name="ST_Xstring">
    <xsd:restriction base="xsd:string"/>
  </xsd:simpleType>
  <xsd:element name="t" type="ST_Xstring"/>
  <xsd:element name="v" type="ST_Xstring"/>
  <xsd:element name="plain" type="ST_Xstring"/>
  <xsd:element name="lone" type="ST_Xstring"/>
</xsd:schema>"#;

/// `x:t` and `x:v` derive from a base with `xml:space`, `x:plain` from a base with no attribute,
/// and `x:lone` from a base the data has no row for.
const SML_DATA: &str = r#"{"TargetNamespace": "http://schemas.openxmlformats.org/spreadsheetml/2006/main", "Types": [
  {"Name": "x:CT_Xstring/", "IsLeafText": true, "Attributes": [{"QName": "xml:space", "Type": "EnumValue<DocumentFormat.OpenXml.SpaceProcessingModeValues>"}]},
  {"Name": "x:CT_Xstring/x:t", "IsDerived": true, "IsLeafText": true},
  {"Name": "x:CT_Xstring/x:v", "IsDerived": true, "IsLeafText": true},
  {"Name": "x:CT_Plain/", "IsLeafText": true},
  {"Name": "x:CT_Plain/x:plain", "IsDerived": true, "IsLeafText": true},
  {"Name": "x:CT_Lone/x:lone", "IsDerived": true, "IsLeafText": true}
]}"#;

/// The namespaces of the twin data set: `w`, the standard's `wp`, and Word's `wps`.
const WORD_NAMESPACES: &str = r#"[
  {"Prefix": "w", "Uri": "urn:w"},
  {"Prefix": "wp", "Uri": "urn:wp"},
  {"Prefix": "wps", "Uri": "urn:wps"}
]"#;

/// The standard's `wp:shape`, with an optional, a required and a repeated child, and
/// `wp:group`, whose choice holds `wp:shape`.
const WORD_DRAWING: &str = r#"<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
  xmlns="urn:wp" targetNamespace="urn:wp" elementFormDefault="qualified">
  <xsd:complexType name="CT_Props"/>
  <xsd:complexType name="CT_Text"/>
  <xsd:complexType name="CT_Shape">
    <xsd:sequence>
      <xsd:element name="props" type="CT_Props" minOccurs="0"/>
      <xsd:element name="body" type="CT_Text"/>
      <xsd:element name="note" type="CT_Text" minOccurs="0" maxOccurs="unbounded"/>
    </xsd:sequence>
  </xsd:complexType>
  <xsd:complexType name="CT_Group">
    <xsd:choice minOccurs="0" maxOccurs="unbounded">
      <xsd:element ref="shape"/>
      <xsd:element name="props" type="CT_Props"/>
    </xsd:choice>
  </xsd:complexType>
  <xsd:element name="shape" type="CT_Shape"/>
  <xsd:element name="group" type="CT_Group"/>
</xsd:schema>"#;

/// Word's `wps:shape`, the data's only form of the standard's `wp:shape`, its note in `w`.
const WORD_DATA: &str = r#"{"TargetNamespace": "urn:wps", "Types": [
  {"Name": "wps:CT_Shape/wps:shape",
   "Children": [{"Name": "wps:CT_Props/wps:props"}, {"Name": "wps:CT_Text/wps:body"}, {"Name": "w:CT_Text/w:note"}],
   "Particle": {"Kind": "Sequence", "Items": [
     {"Name": "wps:CT_Props/wps:props", "Occurs": [{"Max": 1}]},
     {"Name": "wps:CT_Text/wps:body"},
     {"Name": "w:CT_Text/w:note", "Occurs": [{}]}
   ]}},
  {"Name": "wps:CT_Props/wps:props"},
  {"Name": "wps:CT_Text/wps:body"},
  {"Name": "w:CT_Text/w:note"},
  {"Name": "wps:CT_Holder/wps:holder"}
]}"#;

/// The twin of `wps:shape` in `wp`, whose note Word writes `w:note`.
const WORD_TWIN: &str = r#"
[[twin]]
roots = ["wps:CT_Shape/wps:shape"]
from = ["wps"]
prefix = "wp"
parent = "wps:CT_Holder/wps:holder"
also = [["wps:CT_Shape/wps:shape", "wp:note", "w:note"]]
"#;

const WORD_ENUMS: &str = r#"
[[enum]]
module = "wordprocessing_drawing"
name = "GroupContent"
source = "local choice in CT_Group"
types = ["CT_Group"]
"#;

/// `wp:ext`, whose one required child is any element, and `wp:pick`, whose one required child
/// is the empty `wp:second` or `wp:first`, whose two attributes make it larger than the inline
/// bytes.
const REQUIRED_DRAWING: &str = r#"<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
  xmlns="urn:wp" targetNamespace="urn:wp" elementFormDefault="qualified">
  <xsd:complexType name="CT_Empty"/>
  <xsd:complexType name="CT_Large">
    <xsd:attribute name="a" type="xsd:string"/>
    <xsd:attribute name="b" type="xsd:string"/>
  </xsd:complexType>
  <xsd:complexType name="CT_Extension">
    <xsd:sequence>
      <xsd:any processContents="lax"/>
    </xsd:sequence>
  </xsd:complexType>
  <xsd:complexType name="CT_Pick">
    <xsd:choice>
      <xsd:element name="second" type="CT_Empty"/>
      <xsd:element name="first" type="CT_Large"/>
    </xsd:choice>
  </xsd:complexType>
  <xsd:element name="ext" type="CT_Extension"/>
  <xsd:element name="pick" type="CT_Pick"/>
</xsd:schema>"#;

const REQUIRED_ENUMS: &str = r###"
[[enum]]
module = "wordprocessing_drawing"
name = "AnyElementContent"
source = "an xsd:any of any namespace"
wildcard = "##any"

[[enum]]
module = "wordprocessing_drawing"
name = "PickContent"
source = "local choice in CT_Pick"
types = ["CT_Pick"]
"###;

const CHARTEX_NAMESPACES: &str = r#"[
  {"Prefix": "cx", "Uri": "http://schemas.microsoft.com/office/drawing/2014/chartex",
   "Version": "Office2016"}
]"#;

/// Three choices of extension types: `cx:txData`'s, whose first branch is `cx:f` with an
/// optional `cx:v` after it; `cx:pick`'s, one element each branch; and `cx:rows`'s, whose one
/// branch repeats `cx:f`. `cx:f` derives from a base with `dir` and has an `id` of its own;
/// `cx:pick` derives from no base, though its schema type has a row with an attribute.
const CHARTEX_DATA: &str = r#"{
 "TargetNamespace": "http://schemas.microsoft.com/office/drawing/2014/chartex",
 "Types": [
  {"Name": "cx:CT_TextData/cx:txData",
   "Children": [{"Name": "cx:CT_Formula/cx:f"}, {"Name": "xsd:string/cx:v"}],
   "Particle": {"Kind": "Choice", "Items": [
     {"Kind": "Sequence", "Items": [
       {"Name": "cx:CT_Formula/cx:f"},
       {"Name": "xsd:string/cx:v", "Occurs": [{"Max": 1}]}
     ]},
     {"Name": "xsd:string/cx:v"}
   ]}},
  {"Name": "cx:CT_Pick/", "Attributes": [{"QName": ":dir", "Type": "StringValue"}]},
  {"Name": "cx:CT_Pick/cx:pick",
   "Children": [{"Name": "cx:CT_Formula/cx:f"}, {"Name": "xsd:string/cx:v"}],
   "Particle": {"Kind": "Choice", "Items": [
     {"Name": "cx:CT_Formula/cx:f"},
     {"Name": "xsd:string/cx:v"}
   ]}},
  {"Name": "cx:CT_Rows/cx:rows",
   "Children": [{"Name": "cx:CT_Formula/cx:f"}],
   "Particle": {"Kind": "Choice", "Items": [
     {"Kind": "Sequence", "Items": [{"Name": "cx:CT_Formula/cx:f", "Occurs": [{"Min": 1}]}]}
   ]}},
  {"Name": "cx:CT_Formula/", "IsLeafText": true, "Attributes": [{"QName": ":dir", "Type": "StringValue"}]},
  {"Name": "cx:CT_Formula/cx:f", "IsDerived": true, "IsLeafText": true,
   "Attributes": [{"QName": ":id", "Type": "StringValue"}]},
  {"Name": "xsd:string/cx:v", "IsDerived": true, "IsLeafText": true}
]}"#;

const CHARTEX_ENUMS: &str = r#"
[[enum]]
module = "office_drawing_2014_chartex"
name = "TextDataContent"
source = "choice in CT_TextData"
types = ["CT_Pick", "CT_TextData"]
"#;

/// The namespaces of the renamed types: the standard's `w` and Microsoft's `w14`.
const RENAMED_NAMESPACES: &str = r#"[
  {"Prefix": "w", "Uri": "urn:w"},
  {"Prefix": "w14", "Uri": "http://schemas.microsoft.com/office/word/2010/wordml",
   "Version": "Office2010"}
]"#;

/// `w:first` and `w:second`: each holds a `w:del` of a type of its own, and a `w:note` and a
/// `w:mark` of one type. `w:first` holds a `w:part` too.
const RENAMED: &str = r#"<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
  xmlns="urn:w" targetNamespace="urn:w" elementFormDefault="qualified">
  <xsd:complexType name="CT_A">
    <xsd:sequence>
      <xsd:element name="before" type="CT_Leaf"/>
      <xsd:element name="after" type="CT_Leaf"/>
    </xsd:sequence>
  </xsd:complexType>
  <xsd:complexType name="CT_Leaf"/>
  <xsd:complexType name="CT_Other"/>
  <xsd:complexType name="CT_Rel"/>
  <xsd:complexType name="CT_Shared"/>
  <xsd:complexType name="CT_First">
    <xsd:sequence>
      <xsd:element name="del" type="CT_A"/>
      <xsd:element name="note" type="CT_Shared"/>
      <xsd:element name="mark" type="CT_Shared"/>
      <xsd:element name="part" type="CT_Rel"/>
    </xsd:sequence>
  </xsd:complexType>
  <xsd:complexType name="CT_Second">
    <xsd:sequence>
      <xsd:element name="del" type="CT_Other"/>
      <xsd:element name="note" type="CT_Shared"/>
      <xsd:element name="mark" type="CT_Shared"/>
    </xsd:sequence>
  </xsd:complexType>
  <xsd:element name="first" type="CT_First"/>
  <xsd:element name="second" type="CT_Second"/>
</xsd:schema>"#;

/// The data types the `w:del` of `w:first` `CT_B`, and gives `w:note` and `w:mark` a type under
/// each parent: only one of `w:note`'s has an attribute, and `w:mark`'s share one of two and one
/// child of two. The type of `w:part` is Microsoft's own.
const RENAMED_DATA: &str = r#"{"TargetNamespace": "urn:w", "Types": [
  {"Name": "w:CT_First/w:first",
   "Children": [{"Name": "w:CT_B/w:del"}, {"Name": "w:CT_NoteOne/w:note"}, {"Name": "w:CT_MarkOne/w:mark"},
     {"Name": "w14:CT_Part/w:part"}]},
  {"Name": "w:CT_Second/w:second",
   "Children": [{"Name": "w:CT_Other/w:del"}, {"Name": "w:CT_NoteTwo/w:note"}, {"Name": "w:CT_MarkTwo/w:mark"}]},
  {"Name": "w:CT_B/w:del",
   "Attributes": [{"QName": "w14:utc", "Type": "StringValue"}, {"QName": ":plain", "Type": "StringValue"}],
   "Particle": {"Kind": "Sequence", "Items": [
     {"Name": "w:CT_Leaf/w:before"},
     {"Name": "w14:CT_One/w14:one", "Occurs": [{"Max": 1}]},
     {"Name": "w14:CT_Two/w14:two"},
     {"Name": "w:CT_Leaf/w:after"}]}},
  {"Name": "w:CT_Other/w:del"},
  {"Name": "w:CT_NoteOne/w:note", "Attributes": [{"QName": "w14:utc", "Type": "StringValue"}]},
  {"Name": "w:CT_NoteTwo/w:note"},
  {"Name": "w:CT_MarkOne/w:mark",
   "Attributes": [{"QName": "w14:own", "Type": "StringValue"}, {"QName": "w14:utc", "Type": "StringValue"}],
   "Particle": {"Kind": "Sequence", "Items": [{"Name": "w14:CT_One/w14:one"}, {"Name": "w14:CT_Two/w14:two"}]}},
  {"Name": "w:CT_MarkTwo/w:mark",
   "Attributes": [{"QName": "w14:utc", "Type": "StringValue"}],
   "Particle": {"Kind": "Sequence", "Items": [{"Name": "w14:CT_Two/w14:two", "Occurs": [{"Max": 1}]}]}},
  {"Name": "w14:CT_One/w14:one"},
  {"Name": "w14:CT_Part/w:part",
   "Attributes": [{"QName": "w14:utc", "Type": "StringValue"}, {"QName": ":mode", "Type": "StringValue"}]},
  {"Name": "w14:CT_Two/w14:two"}
]}"#;

/// The catalog of the three choices of `CHARTEX_DATA`, and its rendered chartex module.
fn chartex_catalog() -> (Catalog, String) {
    let system = MemorySystem::new()
        .with_file("/data/namespaces.json", CHARTEX_NAMESPACES.as_bytes())
        .unwrap()
        .with_file("/data/typed/namespaces.json", b"[]")
        .unwrap()
        .with_file("/data/parts/none.json", br#"{"Name": "None"}"#)
        .unwrap()
        .with_file("/data/schematrons.json", b"[]")
        .unwrap()
        .with_file("/data/schemas/chartex.json", CHARTEX_DATA.as_bytes())
        .unwrap();
    let sdk = SdkData::read(&system, Path::new("data")).unwrap();
    let transitional = SchemaSet::default();
    let strict = SchemaSet::default();
    let rows = namespaces::rows(&sdk, &transitional, &strict, &SchemaSet::default()).unwrap();
    let mut catalog = Catalog::build(
        &Data::new(&sdk, &transitional),
        &strict,
        &rows,
        &Titles::read("", ""),
        &Overrides::parse("").unwrap(),
        &enums::rows(CHARTEX_ENUMS).unwrap(),
    )
    .unwrap();
    catalog.crates = assign(&render::references(&catalog).unwrap());
    let files = render::files(&MemorySystem::new(), "", &catalog).unwrap();
    let text = files
        .into_iter()
        .find(|(path, _)| path.ends_with("office_drawing_2014_chartex.rs"))
        .map(|(_, text)| text)
        .unwrap();
    (catalog, text)
}

fn sml_catalog() -> Catalog {
    let system = MemorySystem::new()
        .with_file("/data/namespaces.json", NAMESPACES.as_bytes())
        .unwrap()
        .with_file("/data/typed/namespaces.json", b"[]")
        .unwrap()
        .with_file("/data/parts/none.json", br#"{"Name": "None"}"#)
        .unwrap()
        .with_file("/data/schematrons.json", b"[]")
        .unwrap()
        .with_file("/data/schemas/sml.json", SML_DATA.as_bytes())
        .unwrap()
        .with_file("/xsd/sml.xsd", SML.as_bytes())
        .unwrap();
    let sdk = SdkData::read(&system, Path::new("data")).unwrap();
    let transitional = SchemaSet::read(&system, &["/xsd/sml.xsd"]).unwrap();
    let strict = SchemaSet::default();
    let rows = namespaces::rows(&sdk, &transitional, &strict, &SchemaSet::default()).unwrap();
    Catalog::build(
        &Data::new(&sdk, &transitional),
        &strict,
        &rows,
        &Titles::read("", ""),
        &Overrides::parse("").unwrap(),
        &[],
    )
    .unwrap()
}

/// The typed tree of the twin data set, built as `emit` builds it: from the data as read, with
/// the names of the corrected data's twins.
fn word_catalog() -> Catalog {
    let system = MemorySystem::new()
        .with_file("/data/namespaces.json", WORD_NAMESPACES.as_bytes())
        .unwrap()
        .with_file("/data/typed/namespaces.json", b"[]")
        .unwrap()
        .with_file("/data/parts/none.json", br#"{"Name": "None"}"#)
        .unwrap()
        .with_file("/data/schematrons.json", b"[]")
        .unwrap()
        .with_file("/data/schemas/wps.json", WORD_DATA.as_bytes())
        .unwrap()
        .with_file(
            "/xsd/dml-wordprocessingDrawing.xsd",
            WORD_DRAWING.as_bytes(),
        )
        .unwrap();
    let sdk = SdkData::read(&system, Path::new("data")).unwrap();
    let transitional = SchemaSet::read(&system, &["/xsd/dml-wordprocessingDrawing.xsd"]).unwrap();
    let mut corrected = sdk.clone();
    corrected.correct(WORD_TWIN, &transitional).unwrap();
    let strict = SchemaSet::default();
    let rows = namespaces::rows(&sdk, &transitional, &strict, &SchemaSet::default()).unwrap();
    let mut data = Data::new(&sdk, &transitional);
    data.aliases = &corrected.aliases;
    let mut catalog = Catalog::build(
        &data,
        &strict,
        &rows,
        &Titles::read("", ""),
        &Overrides::parse("").unwrap(),
        &enums::rows(WORD_ENUMS).unwrap(),
    )
    .unwrap();
    catalog.crates = assign(&render::references(&catalog).unwrap());
    catalog
}

/// The rendered `wordprocessing_drawing` module of the set whose required positions are a
/// wildcard and a choice.
fn required_module() -> String {
    let system = MemorySystem::new()
        .with_file("/data/namespaces.json", WORD_NAMESPACES.as_bytes())
        .unwrap()
        .with_file("/data/typed/namespaces.json", b"[]")
        .unwrap()
        .with_file("/data/parts/none.json", br#"{"Name": "None"}"#)
        .unwrap()
        .with_file("/data/schematrons.json", b"[]")
        .unwrap()
        .with_file(
            "/data/schemas/wp.json",
            br#"{"TargetNamespace": "urn:wp", "Types": []}"#,
        )
        .unwrap()
        .with_file(
            "/xsd/dml-wordprocessingDrawing.xsd",
            REQUIRED_DRAWING.as_bytes(),
        )
        .unwrap();
    let sdk = SdkData::read(&system, Path::new("data")).unwrap();
    let transitional = SchemaSet::read(&system, &["/xsd/dml-wordprocessingDrawing.xsd"]).unwrap();
    let strict = SchemaSet::default();
    let rows = namespaces::rows(&sdk, &transitional, &strict, &SchemaSet::default()).unwrap();
    let mut catalog = Catalog::build(
        &Data::new(&sdk, &transitional),
        &strict,
        &rows,
        &Titles::read("", ""),
        &Overrides::parse("").unwrap(),
        &enums::rows(REQUIRED_ENUMS).unwrap(),
    )
    .unwrap();
    catalog.crates = assign(&render::references(&catalog).unwrap());
    let files = render::files(&MemorySystem::new(), "", &catalog).unwrap();
    files
        .into_iter()
        .find(|(path, _)| path.ends_with("wordprocessing_drawing.rs"))
        .map(|(_, text)| text)
        .unwrap()
}

/// The typed tree of the types the data names otherwise than the standard.
fn renamed_catalog() -> Catalog {
    let system = MemorySystem::new()
        .with_file("/data/namespaces.json", RENAMED_NAMESPACES.as_bytes())
        .unwrap()
        .with_file("/data/typed/namespaces.json", b"[]")
        .unwrap()
        .with_file("/data/parts/none.json", br#"{"Name": "None"}"#)
        .unwrap()
        .with_file("/data/schematrons.json", b"[]")
        .unwrap()
        .with_file("/data/schemas/w.json", RENAMED_DATA.as_bytes())
        .unwrap()
        .with_file("/xsd/wml.xsd", RENAMED.as_bytes())
        .unwrap();
    let sdk = SdkData::read(&system, Path::new("data")).unwrap();
    let transitional = SchemaSet::read(&system, &["/xsd/wml.xsd"]).unwrap();
    let strict = SchemaSet::default();
    let rows = namespaces::rows(&sdk, &transitional, &strict, &SchemaSet::default()).unwrap();
    Catalog::build(
        &Data::new(&sdk, &transitional),
        &strict,
        &rows,
        &Titles::read("", ""),
        &Overrides::parse("").unwrap(),
        &[],
    )
    .unwrap()
}

/// The struct of the tag `wp:local`.
fn word_node<'catalog>(catalog: &'catalog Catalog, local: &str) -> &'catalog Node {
    catalog
        .nodes
        .iter()
        .find(|node| node.key.tag.local == local)
        .unwrap()
}

/// The children of a struct that holds children.
fn children_of(node: &Node) -> Option<&[Child]> {
    let Body::Children(children) = &node.body else {
        return None;
    };
    Some(children)
}

/// The struct of a type and a tag of the renamed types.
fn renamed_node<'catalog>(
    catalog: &'catalog Catalog,
    schema_type: &str,
    tag: &str,
) -> &'catalog Node {
    catalog
        .nodes
        .iter()
        .find(|node| {
            node.key.tag.local == tag
                && matches!(&node.key.source, Source::Xsd(type_ref)
                    if type_ref.name().is_some_and(|name| name.local == schema_type))
        })
        .unwrap()
}

fn renamed_attributes<'catalog>(
    catalog: &'catalog Catalog,
    schema_type: &str,
    tag: &str,
) -> Vec<&'catalog str> {
    renamed_node(catalog, schema_type, tag)
        .attributes
        .iter()
        .map(|attribute| attribute.local.as_str())
        .collect()
}

/// The tag of each child of the struct of a type and a tag of the renamed types, and how often
/// it occurs.
fn renamed_children<'catalog>(
    catalog: &'catalog Catalog,
    schema_type: &str,
    tag: &str,
) -> Vec<(&'catalog str, Occurs)> {
    children_of(renamed_node(catalog, schema_type, tag))
        .unwrap()
        .iter()
        .filter_map(|child| match child.target {
            Target::Node(found) => {
                Some((catalog.nodes[found].key.tag.local.as_str(), child.occurs))
            }
            Target::Enum(_) => None,
        })
        .collect()
}

fn text_node_attributes(catalog: &Catalog, tag: &str) -> Vec<Attribute> {
    let node = catalog
        .nodes
        .iter()
        .find(|node| node.key.tag.local == tag)
        .unwrap();
    assert!(matches!(node.body, Body::Text(_)));
    node.attributes.clone()
}

fn call(name: &str, arguments: &[&str]) -> Expr {
    Expr::call(
        name,
        arguments.iter().map(|text| Expr::atom(text)).collect(),
    )
}

#[test]
fn a_statement_that_fits_stays_on_one_line() {
    let mut out = String::new();
    layout::statement(
        "    let mut writer = ",
        &call(
            "crate::Writer::new",
            &["scope", "&super::P_SHAPE", "&node.unknown"],
        ),
        &mut out,
    );
    assert_eq!(
        out,
        "    let mut writer = crate::Writer::new(scope, &super::P_SHAPE, &node.unknown);\n"
    );
}

#[test]
fn a_nested_call_overflows_as_rustfmt_writes_it() {
    let member = Expr::call(
        "PropertySetCustomizedValueMember::PercentageValueWithSign",
        vec![Expr::atom("value")],
    );
    let mut out = String::new();
    layout::line(
        "            return ",
        &Expr::call("Ok", vec![member]),
        ";",
        &mut out,
    );
    assert_eq!(
        out,
        "            return Ok(PropertySetCustomizedValueMember::PercentageValueWithSign(\n                \
         value,\n            ));\n"
    );
}

#[test]
fn a_long_method_call_keeps_its_one_argument_on_the_line() {
    let arm = layout::arm(
        12,
        &Expr::atom("7"),
        &call(
            "field.child",
            &["&mut node.c_nv_grp_sp_pr_non_visual_group_drawing_shape_props"],
        ),
        true,
    );
    assert_eq!(
        arm,
        "            7 => field.child(&mut node.c_nv_grp_sp_pr_non_visual_group_drawing_shape_props),\n"
    );
}

#[test]
fn a_lone_long_array_item_moves_to_the_next_line() {
    let mut out = String::new();
    layout::statement(
        "static DEPTH_PERCENT_WITH_SYMBOL_PATTERNS: &[&str] = ",
        &Expr::Slice(vec![Expr::atom(
            "\"0*(([2-9][0-9])|([1-9][0-9][0-9])|(1[0-9][0-9][0-9])|2000)%\"",
        )]),
        &mut out,
    );
    assert_eq!(
        out,
        "static DEPTH_PERCENT_WITH_SYMBOL_PATTERNS: &[&str] =\n    \
         &[\"0*(([2-9][0-9])|([1-9][0-9][0-9])|(1[0-9][0-9][0-9])|2000)%\"];\n"
    );
}

#[test]
fn literals_read_as_clippy_asks() {
    assert_eq!(layout::integer(0xFFFF_FFFF), "0xFFFF_FFFF");
    assert_eq!(layout::integer(-0x8000_0000), "-0x8000_0000");
    assert_eq!(layout::integer(0x7FFF), "0x7FFF");
    assert_eq!(layout::integer(27_273_042), "27_273_042");
    assert_eq!(layout::integer(1000), "1000");
    assert_eq!(layout::real(1000.0), "1000.0_f64");
    assert_eq!(layout::real(250_000.5), "250_000.5_f64");
    assert_eq!(layout::real(-0.5), "-0.5_f64");
}

#[test]
fn doc_words_that_read_as_code_get_backticks() {
    assert_eq!(
        layout::doc(0, "The HLinks of CT_VectorVariant and w:pPr stay words."),
        "/// The `HLinks` of `CT_VectorVariant` and `w:pPr` stay words.\n"
    );
}

#[test]
fn square_brackets_in_doc_words_are_escaped_so_they_do_not_read_as_links() {
    assert_eq!(
        layout::doc(0, "Blank [False] State"),
        "/// Blank \\[False\\] State\n"
    );
}

#[test]
fn a_long_condition_puts_its_brace_on_a_line_of_its_own() {
    let pattern = Expr::pattern(
        "super::document_properties_custom::CustomFilePropertyContent::BinaryStorage",
        "arm",
    );
    assert_eq!(
        layout::if_let(4, &pattern, "*item"),
        "    if let super::document_properties_custom::CustomFilePropertyContent::BinaryStorage(arm) = *item\n    {\n"
    );
}

#[test]
fn a_method_call_as_a_nested_calls_lone_argument_takes_rustfmts_comma() {
    let mut out = String::new();
    layout::line(
        "        return ",
        &Expr::call(
            "Some",
            vec![Expr::call(
                "super::Model3DExtensionContent::ArcSegment",
                vec![Expr::call("arm.transform", vec![Expr::atom("ctx")])],
            )],
        ),
        ";",
        &mut out,
    );
    assert_eq!(
        out,
        "        return Some(super::Model3DExtensionContent::ArcSegment(\n            arm.transform(ctx),\n        ));\n"
    );
}

#[test]
fn a_simple_typed_element_takes_the_attributes_of_its_base_in_the_data() {
    let catalog = sml_catalog();
    let xml = catalog
        .prefixes
        .iter()
        .position(|prefix| prefix == "xml")
        .map(|index| u8::try_from(index).unwrap());
    for tag in ["t", "v"] {
        assert_eq!(
            text_node_attributes(&catalog, tag),
            [Attribute {
                field: "space".to_owned(),
                local: "space".to_owned(),
                namespace: xml,
                value: Value::Text,
            }]
        );
    }
}

#[test]
fn a_simple_typed_element_with_no_such_base_in_the_data_takes_no_attribute() {
    let catalog = sml_catalog();
    assert_eq!(text_node_attributes(&catalog, "plain"), []);
    assert_eq!(text_node_attributes(&catalog, "lone"), []);
}

#[test]
fn a_derived_type_of_the_data_takes_the_attributes_of_its_base_before_its_own() {
    let (catalog, _) = chartex_catalog();
    let names = |local: &str| -> Vec<&str> {
        word_node(&catalog, local)
            .attributes
            .iter()
            .map(|attribute| attribute.local.as_str())
            .collect()
    };
    assert_eq!(names("f"), ["dir", "id"]);
    assert_eq!(names("pick"), [] as [&str; 0]);
}

#[test]
fn a_type_the_data_names_otherwise_takes_the_attributes_of_the_datas_type_under_its_parent() {
    let catalog = renamed_catalog();
    assert_eq!(renamed_attributes(&catalog, "CT_A", "del"), ["utc"]);
    assert_eq!(
        renamed_attributes(&catalog, "CT_Other", "del"),
        [] as [&str; 0]
    );
}

#[test]
fn a_type_whose_parents_disagree_takes_only_the_attributes_they_all_give() {
    let catalog = renamed_catalog();
    assert_eq!(
        renamed_attributes(&catalog, "CT_Shared", "note"),
        [] as [&str; 0]
    );
    assert_eq!(renamed_attributes(&catalog, "CT_Shared", "mark"), ["utc"]);
}

#[test]
fn a_type_the_data_names_otherwise_takes_the_children_the_datas_type_places_in_their_order() {
    let catalog = renamed_catalog();
    assert_eq!(
        renamed_children(&catalog, "CT_A", "del"),
        [
            ("before", Occurs::Required),
            ("one", Occurs::Optional),
            ("two", Occurs::Required),
            ("after", Occurs::Required),
        ]
    );
    assert_eq!(renamed_children(&catalog, "CT_Other", "del"), []);
}

#[test]
fn a_type_whose_parents_disagree_takes_only_the_children_they_all_place() {
    let catalog = renamed_catalog();
    assert_eq!(
        renamed_children(&catalog, "CT_Shared", "mark"),
        [("two", Occurs::Optional)]
    );
    assert_eq!(renamed_children(&catalog, "CT_Shared", "note"), []);
}

#[test]
fn an_unqualified_attribute_comes_only_from_a_data_type_of_an_extension_namespace() {
    let catalog = renamed_catalog();
    assert_eq!(
        renamed_attributes(&catalog, "CT_Rel", "part"),
        ["utc", "mode"]
    );
    assert_eq!(renamed_attributes(&catalog, "CT_A", "del"), ["utc"]);
}

#[test]
fn a_twin_struct_takes_its_own_other_names_and_each_child_those_under_it() {
    let catalog = word_catalog();
    let id = |prefix: &str| {
        catalog
            .prefixes
            .iter()
            .position(|found| found == prefix)
            .map(|index| u8::try_from(index).unwrap())
    };
    let shape = word_node(&catalog, "shape");
    assert_eq!(shape.also, [(id("wps"), "shape".to_owned())]);
    let children = children_of(shape).unwrap();
    let also: Vec<_> = children
        .iter()
        .map(|child| (child.field.as_str(), child.also.clone()))
        .collect();
    assert_eq!(
        also,
        [
            ("props", vec![(id("wps"), "props".to_owned())]),
            ("body", vec![(id("wps"), "body".to_owned())]),
            ("note", vec![(id("w"), "note".to_owned())]),
        ]
    );
    let group = word_node(&catalog, "group");
    assert_eq!(group.also, []);
    let group_children = children_of(group).unwrap();
    assert_eq!(group_children.len(), 1);
    assert!(matches!(group_children[0].target, Target::Enum(_)));
    assert_eq!(group_children[0].also, []);
}

#[test]
fn the_module_reads_each_position_and_arm_under_its_other_names() {
    let catalog = word_catalog();
    let files = render::files(&MemorySystem::new(), "", &catalog).unwrap();
    let (_, text) = files
        .iter()
        .find(|(path, _)| path.ends_with("wordprocessing_drawing.rs"))
        .unwrap();
    for expected in [
        "const NS_W: Option<NamespaceId> = Some(0);",
        "const NS_WPS: Option<NamespaceId> = Some(2);",
        "Slot::single_also((NS_WP, \"props\"), &[(NS_WPS, \"props\")])",
        "Slot::required_also((NS_WP, \"body\"), &[(NS_WPS, \"body\")])",
        "Slot::list_also((NS_WP, \"note\"), &[(NS_W, \"note\")])",
        "Some((NS_WP | NS_WPS, \"shape\")) =>",
        "Some((NS_WP | NS_WPS, \"props\")) =>",
    ] {
        assert!(text.contains(expected), "{expected} is not in\n{text}");
    }
    let tags = text
        .split("pub static GROUP_CONTENT_TAGS")
        .nth(1)
        .and_then(|rest| rest.split("};").next())
        .unwrap();
    assert!(tags.contains("(NS_WP, \"shape\"),"), "{tags}");
    assert!(tags.contains("(NS_WPS, \"shape\"),"), "{tags}");
    assert!(tags.contains("(NS_WPS, \"props\"),"), "{tags}");
}

#[test]
fn the_cycle_is_core_what_it_reaches_base_and_every_other_module_ext() {
    // 1, 2 and 3 name each other in a cycle; 0 names the cycle, the cycle
    // names 4, which names 5; 6 and 7 name each other, a smaller cycle; 8
    // names nothing and nothing names it.
    let references: Vec<BTreeSet<usize>> =
        [&[1][..], &[2], &[3, 4], &[1], &[5], &[], &[7], &[6], &[]]
            .into_iter()
            .map(|named| named.iter().copied().collect())
            .collect();
    assert_eq!(
        assign(&references),
        [
            Crate::Ext,
            Crate::Core,
            Crate::Core,
            Crate::Core,
            Crate::Base,
            Crate::Base,
            Crate::Ext,
            Crate::Ext,
            Crate::Ext,
        ]
    );
}

#[test]
fn a_required_wildcard_defaults_to_an_empty_other_and_a_required_choice_to_its_first_arm() {
    let text = required_module();
    for expected in [
        "impl<X: UserData> Default for AnyElementContentWith<X> {\n    fn default() -> Self {\n        \
         Self::Other(Box::new(Node::Text(String::new())))\n    }\n}\n",
        "impl<X: UserData> Default for PickContentWith<X> {\n    fn default() -> Self {\n        \
         Self::First(Box::default())\n    }\n}\n",
    ] {
        assert!(text.contains(expected), "{expected} is not in\n{text}");
    }
}

#[test]
fn a_choice_of_the_data_that_holds_more_than_one_element_is_a_list_of_its_items() {
    let (catalog, text) = chartex_catalog();
    let positions = |local: &str| -> Vec<(Occurs, bool)> {
        children_of(word_node(&catalog, local))
            .unwrap()
            .iter()
            .map(|child| (child.occurs, matches!(child.target, Target::Enum(_))))
            .collect()
    };
    assert_eq!(positions("txData"), [(Occurs::List, true)]);
    assert_eq!(positions("pick"), [(Occurs::Required, true)]);
    assert_eq!(positions("rows"), [(Occurs::List, false)]);
    for expected in [
        "slots: &[officekit_markup_base::Slot::items(&TEXT_DATA_CONTENT_TAGS)],",
        "    pub content: Vec<TextDataContentWith<X>>,\n",
        "slots: &[officekit_markup_base::Slot::required_choice(\n        &TEXT_DATA_CONTENT_TAGS,",
        "slots: &[officekit_markup_base::Slot::list((NS_CX, \"f\"))],",
    ] {
        assert!(text.contains(expected), "{expected} is not in\n{text}");
    }
}

#[test]
fn an_arm_larger_than_the_inline_bytes_is_boxed_built_from_its_struct_and_bounded() {
    let text = required_module();
    for expected in [
        "    First(Box<FirstWith<X>>),\n",
        "    Second(SecondWith<X>),\n",
        "    Other(Box<Node>),\n",
        "impl<X: UserData> From<FirstWith<X>> for PickContentWith<X> {\n    \
         fn from(arm: FirstWith<X>) -> Self {\n        \
         Self::First(Box::new(arm))\n    }\n}\n",
        "const _: () = assert!(\n    size_of::<PickContent>() <= 24,\n    \
         \"an arm the generator holds in place takes more than 16 bytes\",\n);\n",
    ] {
        assert!(text.contains(expected), "{expected} is not in\n{text}");
    }
}
