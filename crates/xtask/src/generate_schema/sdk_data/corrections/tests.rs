use alloc::collections::BTreeMap;
use std::path::Path;

use os_shim::mock::MemorySystem;

use super::SdkData;
use crate::generate_schema::model::SchemaSet;

const NAMESPACES: &str = r#"[{"Prefix": "", "Uri": ""}]"#;

const ATTRIBUTE_ROW: &str = r#"
[[attribute]]
type = "x:CT_Inner/x:inner"
replaces = "x:val"
qname = ":val"
"#;

const CHART: &str = r#"{
  "TargetNamespace": "chart",
  "Types": [
    {"Name": "c:CT_List/c:extLst", "Children": [{"Name": "x:CT_Wrong/c:ext"}], "Particle": {"Kind": "Sequence", "Items": [{"Name": "x:CT_Wrong/c:ext", "Occurs": [{}], "InitialVersion": "Office2019"}]}},
    {"Name": "x:CT_Wrong/c:ext", "Version": "Office2019", "Children": [{"Name": "x:CT_Inner/x:inner"}]},
    {"Name": "x:CT_Inner/x:inner", "Version": "Office2019", "Attributes": [{"QName": "x:val", "Type": "BooleanValue"}]},
    {"Name": "c:CT_Other/c:ext", "Attributes": [{"QName": ":uri", "Type": "StringValue"}], "Particle": {"Kind": "Choice", "Items": [{"Name": "x:CT_Inner/x:inner", "InitialVersion": "Office2013"}, {"Kind": "Any", "Occurs": [{"Max": 1}]}]}}
  ]
}"#;

const ROW: &str = r#"
[[extension]]
list = "c:CT_List/c:extLst"
replaces = "x:CT_Wrong/c:ext"
type = "c:CT_Right/c:ext"
attributes_of = "c:CT_Other/c:ext"
children = ["x:CT_Inner/x:inner"]
"#;

const WORD_NAMESPACES: &str = r#"[
  {"Prefix": "", "Uri": ""},
  {"Prefix": "w", "Uri": "urn:w"},
  {"Prefix": "wp", "Uri": "urn:wp"},
  {"Prefix": "wps", "Uri": "urn:wps"}
]"#;

const WORD_TYPED_NAMESPACES: &str = r#"[{"Prefix": "w", "Namespace": "Office.Word"}]"#;

const WORD: &str = r#"{
  "TargetNamespace": "urn:w",
  "Types": [
    {"Name": "w:CT_Level/w:level", "Attributes": [{"QName": "w:val", "Type": "EnumValue<Office.Word.LevelValues>", "Validators": [{"Name": "RequiredValidator"}]}]},
    {"Name": "w:CT_OnOff/", "IsAbstract": true, "Attributes": [{"QName": "w:val", "Type": "OnOffValue"}]},
    {"Name": "w:CT_OnOff/w:bold", "IsDerived": true},
    {"Name": "w:CT_OnOffOnly/", "IsAbstract": true, "Attributes": [{"QName": "w:val", "Type": "EnumValue<Office.Word.OnOffOnlyValues>"}]},
    {"Name": "w:CT_OnOffOnly/w:bidi", "IsDerived": true},
    {"Name": "w:CT_Setting/w:setting", "Attributes": [{"QName": "w:name", "Type": "EnumValue<Office.Word.NameValues>", "Validators": [{"Name": "RequiredValidator"}]}]},
    {"Name": "w:CT_Size/w:size", "Attributes": [{"QName": "w:val", "Type": "Int32Value", "Validators": [{"Name": "RequiredValidator"}, {"Name": "NumberValidator", "Arguments": [{"Type": "Long", "Name": "MinInclusive", "Value": "25000"}], "IsInitialVersion": true}]}]},
    {"Name": "xsd:double/w:width", "BaseClass": "OpenXmlLeafTextElement", "IsLeafText": true, "Version": "Office2016", "Validators": [{"Name": "NumberValidator", "Type": "xsd:double", "IsInitialVersion": true}]},
    {"Name": "xsd:double/w:unchecked", "IsLeafText": true},
    {"Name": "w:CT_Sdt/w:sdt"},
    {"Name": "w:CT_XmlAttr/w:attr"},
    {"Name": "w:CT_Custom/w:custom", "Particle": {"Kind": "Sequence", "Items": [
      {"Name": "w:CT_XmlAttr/w:attr", "Occurs": [{"Max": 1}]},
      {"Kind": "Group", "Occurs": [{}], "Items": [{"Kind": "Choice", "Items": [{"Name": "w:CT_Sdt/w:sdt"}, {"Kind": "Group", "Items": [{"Kind": "Choice", "Items": [{"Name": "w:CT_Custom/w:custom"}]}]}]}]}
    ]}},
    {"Name": "w:CT_Para/w:para", "Particle": {"Kind": "Sequence", "Items": [
      {"Kind": "Group", "Occurs": [{}], "Items": [{"Kind": "Choice", "Items": [{"Name": "w:CT_Sdt/w:sdt"}, {"Kind": "Group", "Items": [{"Kind": "Choice", "Items": [{"Name": "w:CT_Custom/w:custom"}]}]}]}]}
    ]}},
    {"Name": "w:CT_OnOff/w:extra", "IsDerived": true},
    {"Name": "wps:CT_Shape/wps:shape", "Children": [{"Name": "wps:CT_Text/wps:text"}, {"Name": "w:CT_A/w:a"}], "Particle": {"Kind": "Sequence", "Items": [{"Name": "wps:CT_Text/wps:text"}, {"Name": "w:CT_A/w:a"}]}},
    {"Name": "wps:CT_Text/wps:text"},
    {"Name": "w:CT_A/w:a"},
    {"Name": "w:CT_Holder/w:holder", "Children": []},
    {"Name": "w:CT_Props/w:props", "Particle": {"Kind": "Sequence", "Items": [
      {"Name": "w:CT_PFirst/w:pfirst", "Occurs": [{"Max": 1}]},
      {"Kind": "Group", "InitialVersion": "Office2010", "Occurs": [{"Max": 1}], "Items": [{"Kind": "Sequence", "Items": [
        {"Name": "w:CT_PMiddle/w:pa", "Occurs": [{"Max": 1}]},
        {"Name": "w:CT_PMiddle/w:pb", "Occurs": [{"Max": 1}]}
      ]}]},
      {"Name": "w:CT_PLast/w:plast", "Occurs": [{"Max": 1}]}
    ]}},
    {"Name": "w:CT_Own/w:own", "Particle": {"Kind": "Sequence", "Items": [
      {"Name": "w:CT_OnOff/w:bold"},
      {"Name": "w:CT_Setting/w:setting"}
    ]}},
    {"Name": "w:CT_Nested/w:nested", "Particle": {"Kind": "Sequence", "Items": [
      {"Kind": "Group", "Items": [
        {"Kind": "Sequence", "Items": [{"Name": "w:CT_OnOff/w:bold"}]},
        {"Kind": "Sequence", "Items": [{"Name": "w:CT_Setting/w:setting"}]}
      ]}
    ]}},
    {"Name": "w:CT_First/w:first", "Particle": {"Kind": "Sequence", "Items": [{"Name": "w:CT_Setting/w:setting"}]}},
    {"Name": "w:CT_Last/w:last", "Particle": {"Kind": "Sequence", "Items": [
      {"Name": "w:CT_OnOff/w:bold"},
      {"Name": "w:CT_Setting/w:setting"}
    ]}},
    {"Name": "w:CT_Pick/w:pick", "Particle": {"Kind": "Choice", "Items": [{"Name": "w:CT_Setting/w:setting"}]}},
    {"Name": "w:CT_Settings/w:settings", "Particle": {"Kind": "Sequence", "Items": [
      {"Name": "w:CT_OnOff/w:bold", "Occurs": [{"Max": 1}]},
      {"Name": "w:CT_Setting/w:setting", "Occurs": [{"Max": 1}]}
    ]}}
  ],
  "Enums": [
    {"Type": "w:ST_Jc", "Name": "JcValues", "Facets": [{"Value": "left"}, {"Value": "start"}]},
    {"Type": "w:ST_Level", "Name": "LevelValues", "Facets": [{"Value": "left"}]},
    {"Type": "w:ST_Only", "Name": "OnOffOnlyValues", "Facets": [{"Value": "on"}, {"Value": "off"}]},
    {"Type": "w:ST_Name", "Name": "NameValues", "Facets": [{"Value": "first"}]}
  ]
}"#;

const REQUIRED_PART_ROW: &str = r#"
[[required_part]]
part = "SlidePart"
child = "SlideLayoutPart"
"#;

const SLIDE_PART: &str = r#"{
  "Base": "OpenXmlPart",
  "Name": "SlidePart",
  "Children": [{"Name": "SlideLayoutPart", "HasFixedContent": true}, {"Name": "NotesSlidePart"}, {"Name": "ThemePart", "MinOccursIsNonZero": true}]
}"#;

const STANDARD: &str = r#"<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema" xmlns="urn:w" targetNamespace="urn:w" elementFormDefault="qualified" attributeFormDefault="qualified">
  <xsd:simpleType name="ST_String"><xsd:restriction base="xsd:string"/></xsd:simpleType>
  <xsd:simpleType name="ST_Percent"><xsd:restriction base="xsd:string"><xsd:pattern value="[0-9]+%"/></xsd:restriction></xsd:simpleType>
  <xsd:simpleType name="ST_XmlName"><xsd:restriction base="xsd:NCName"><xsd:minLength value="1"/><xsd:maxLength value="255"/></xsd:restriction></xsd:simpleType>
  <xsd:group name="EG_Content"><xsd:choice><xsd:element name="para" type="CT_Para"/></xsd:choice></xsd:group>
  <xsd:complexType name="CT_Para"/>
  <xsd:complexType name="CT_Tag">
    <xsd:sequence>
      <xsd:element name="tagPr" type="CT_TagPr" minOccurs="0" maxOccurs="1"/>
      <xsd:group ref="EG_Content" minOccurs="0" maxOccurs="unbounded"/>
    </xsd:sequence>
    <xsd:attribute name="uri" type="ST_String"/>
    <xsd:attribute name="element" type="ST_String" use="required"/>
  </xsd:complexType>
  <xsd:complexType name="CT_TagPr">
    <xsd:sequence><xsd:element name="attr" type="CT_Attr" minOccurs="0" maxOccurs="unbounded"/></xsd:sequence>
  </xsd:complexType>
  <xsd:complexType name="CT_TagType"><xsd:attribute name="url" type="ST_String"/></xsd:complexType>
  <xsd:complexType name="CT_Named">
    <xsd:attribute name="text" type="ST_String"/>
    <xsd:attribute name="label" type="ST_String" use="required"/>
    <xsd:attribute name="alias" type="ST_XmlName"/>
    <xsd:attribute name="element" type="ST_XmlName" use="required"/>
  </xsd:complexType>
  <xsd:complexType name="CT_Attr"/>
  <xsd:complexType name="CT_Settings">
    <xsd:sequence>
      <xsd:element name="bold" type="CT_Attr" minOccurs="0"/>
      <xsd:element name="tagType" type="CT_TagType" minOccurs="0" maxOccurs="unbounded"/>
      <xsd:element name="flag" type="CT_Attr" minOccurs="0"/>
      <xsd:element name="extra" type="CT_Attr" minOccurs="0"/>
      <xsd:element name="setting" type="CT_Attr" minOccurs="0"/>
    </xsd:sequence>
  </xsd:complexType>
  <xsd:complexType name="CT_Nested">
    <xsd:sequence>
      <xsd:element name="bold" type="CT_Attr"/>
      <xsd:element name="flag" type="CT_Attr" minOccurs="0"/>
      <xsd:element name="setting" type="CT_Attr"/>
    </xsd:sequence>
  </xsd:complexType>
  <xsd:complexType name="CT_First">
    <xsd:sequence>
      <xsd:element name="flag" type="CT_Attr" minOccurs="0"/>
      <xsd:element name="setting" type="CT_Attr"/>
    </xsd:sequence>
  </xsd:complexType>
  <xsd:complexType name="CT_Last">
    <xsd:sequence>
      <xsd:element name="bold" type="CT_Attr"/>
      <xsd:element name="flag" type="CT_Attr" minOccurs="0"/>
      <xsd:element name="tagType" type="CT_Attr" minOccurs="0"/>
    </xsd:sequence>
  </xsd:complexType>
  <xsd:complexType name="CT_Pick">
    <xsd:sequence>
      <xsd:element name="flag" type="CT_Attr" minOccurs="0"/>
      <xsd:element name="tagType" type="CT_Attr" minOccurs="0"/>
    </xsd:sequence>
  </xsd:complexType>
</xsd:schema>"#;

const ATTRIBUTE_TYPE_ROW: &str = r#"
[[attribute_type]]
type = "w:CT_Level/w:level"
attribute = "w:val"
enumeration = "w:ST_Jc"
"#;

const ATTRIBUTE_UNION_ROW: &str = r#"
[[attribute_union]]
type = "w:CT_Size/w:size"
attribute = "w:val"
pattern_of = "w:ST_Percent"
"#;

const DECLARED_ATTRIBUTE_ROW: &str = r#"
[[declared_attribute]]
types = ["w:CT_Custom/w:custom", "w:CT_Sdt/w:sdt"]
attribute = "w:element"
as = ["w:CT_Size/w:size", "w:val"]
"#;

const LEAF_TO_VAL_ROW: &str = r#"
[[leaf_to_val]]
type = "xsd:double/w:width"
simple_type = "xsd:double"
"#;

const STRING_ROW: &str = r#"
[[attribute_type]]
type = "w:CT_Setting/w:setting"
attribute = "w:name"
string = true
"#;

const TWIN_ROW: &str = r#"
[[twin]]
roots = ["wps:CT_Shape/wps:shape"]
from = ["wps"]
prefix = "wp"
parent = "w:CT_Holder/w:holder"
"#;

/// The other name of the twin's `wp:a`, which follows `TWIN_ROW` in its row.
const ALSO_ROW: &str = r#"also = [["wps:CT_Shape/wps:shape", "wp:a", "w:a"]]
"#;

/// The standard's `wp:CT_Shape`, which declares `wp:text` and `wp:a`.
const WP_STANDARD: &str = r#"<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema" xmlns="urn:wp" targetNamespace="urn:wp" elementFormDefault="qualified">
  <xsd:complexType name="CT_Text"/>
  <xsd:complexType name="CT_Shape">
    <xsd:sequence>
      <xsd:element name="text" type="CT_Text" minOccurs="0"/>
      <xsd:element name="a" type="CT_Text"/>
    </xsd:sequence>
  </xsd:complexType>
</xsd:schema>"#;

const ORDER_ROW: &str = r#"
[[any_order]]
type = "w:CT_Props/w:props"
before = ["w:CT_PFirst/w:pfirst"]
after = ["w:CT_PLast/w:plast"]
"#;

const OPTIONAL_ROW: &str = r#"
[[optional]]
type = "w:CT_Level/w:level"
attribute = "w:val"
"#;

const STANDARD_NAME_ROW: &str = r#"
[[standard_name]]
type = "w:CT_OnOff/w:bold"
name = "w:CT_Bold/w:bold"
parents = ["w:CT_Own/w:own"]
"#;

const VALUES_ROW: &str = r#"
[[enumeration_values]]
enumeration = "w:ST_Level"
add = ["start", "end"]
"#;

const BASE_ROW: &str = r#"
[[base_type]]
type = "w:CT_OnOffOnly/w:bidi"
like = "w:CT_OnOff/w:bold"
"#;

const ELEMENT_ROW: &str = r#"
[[element]]
type = "w:CT_OnOff/w:flag"
like = "w:CT_OnOff/w:bold"
parents = ["w:CT_Settings/w:settings"]
"#;

const EXISTING_ROW: &str = r#"
[[element]]
type = "w:CT_OnOff/w:extra"
parents = ["w:CT_Settings/w:settings", "w:CT_Own/w:own"]
standard = "w:CT_Settings"
"#;

/// Two types placed in `wps:CT_Text`, which the data has with no content and the standard lacks.
const LEAF_ROWS: &str = r#"
[[element]]
type = "w:CT_A/w:a"
parents = ["wps:CT_Text/wps:text"]

[[element]]
type = "w:CT_Sdt/w:sdt"
parents = ["wps:CT_Text/wps:text"]
"#;

const ALTERNATIVE_ROW: &str = r#"
[[alternative]]
type = "w:CT_OnOff/w:alt"
like = "w:CT_OnOff/w:bold"
parent = "w:CT_Settings/w:settings"
beside = "w:CT_Setting/w:setting"
"#;

/// Two types that join the choice of `w:sdt` in two parents, whose choices are nested.
const CHOICE_MEMBER_ROW: &str = r#"
[[choice_member]]
types = ["w:CT_A/w:a", "w:CT_Setting/w:setting"]
beside = "w:CT_Sdt/w:sdt"
parents = ["w:CT_Para/w:para", "w:CT_Custom/w:custom"]
"#;

const STANDARD_ROW: &str = r#"
[[from_standard]]
types = ["w:CT_Tag/w:tag", "w:CT_TagPr/w:tagPr", "w:CT_TagType/w:tagType"]
member = "w:CT_Tag/w:tag"
before = "w:CT_Sdt/w:sdt"
content_of = "w:CT_Custom/w:custom"
parents = ["w:CT_Settings/w:settings"]
"#;
fn read() -> SdkData {
    let system = MemorySystem::new()
        .with_file("/data/namespaces.json", NAMESPACES.as_bytes())
        .unwrap()
        .with_file("/data/typed/namespaces.json", b"[]")
        .unwrap()
        .with_file("/data/schemas/chart.json", CHART.as_bytes())
        .unwrap()
        .with_file("/data/parts/SlidePart.json", SLIDE_PART.as_bytes())
        .unwrap()
        .with_file("/data/schematrons.json", b"[]")
        .unwrap();
    SdkData::read(&system, Path::new("data")).unwrap()
}

fn read_word() -> SdkData {
    let system = MemorySystem::new()
        .with_file("/data/namespaces.json", WORD_NAMESPACES.as_bytes())
        .unwrap()
        .with_file(
            "/data/typed/namespaces.json",
            WORD_TYPED_NAMESPACES.as_bytes(),
        )
        .unwrap()
        .with_file("/data/schemas/word.json", WORD.as_bytes())
        .unwrap()
        .with_file("/data/parts/README.md", b"no parts")
        .unwrap()
        .with_file("/data/schematrons.json", b"[]")
        .unwrap();
    SdkData::read(&system, Path::new("data")).unwrap()
}

fn standard() -> SchemaSet {
    let system = MemorySystem::new()
        .with_file("/standard.xsd", STANDARD.as_bytes())
        .unwrap();
    SchemaSet::read(&system, &["standard.xsd"]).unwrap()
}

/// `standard` with the namespace of the twins, `urn:wp`.
fn word_standard() -> SchemaSet {
    let system = MemorySystem::new()
        .with_file("/standard.xsd", STANDARD.as_bytes())
        .unwrap()
        .with_file("/wp.xsd", WP_STANDARD.as_bytes())
        .unwrap();
    SchemaSet::read(&system, &["standard.xsd", "wp.xsd"]).unwrap()
}

#[test]
fn a_row_replaces_the_type_and_points_the_list_at_the_new_one() {
    let mut data = read();
    data.correct(ROW, &SchemaSet::default()).unwrap();

    assert!(!data.types.contains_key("x:CT_Wrong/c:ext"));
    let list = &data.types["c:CT_List/c:extLst"];
    assert_eq!(list.children, ["c:CT_Right/c:ext"]);
    let item = &list.particle.as_ref().unwrap().items[0];
    assert_eq!(item.name.as_deref(), Some("c:CT_Right/c:ext"));
    assert_eq!(item.initial_version, None);

    let right = &data.types["c:CT_Right/c:ext"];
    assert_eq!(right.attributes, data.types["c:CT_Other/c:ext"].attributes);
    assert_eq!(right.children, ["x:CT_Inner/x:inner"]);
    assert_eq!(right.version, None);
    let items = &right.particle.as_ref().unwrap().items;
    assert_eq!(items[0].name.as_deref(), Some("x:CT_Inner/x:inner"));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].initial_version, None);
}

#[test]
fn a_row_naming_a_type_the_data_lacks_stops_the_generator() {
    for (from, to) in [
        ("x:CT_Wrong/c:ext", "x:CT_Missing/c:ext"),
        ("c:CT_List/c:extLst", "c:CT_Missing/c:extLst"),
        ("c:CT_Other/c:ext", "c:CT_Missing/c:ext"),
        ("x:CT_Inner/x:inner", "x:CT_Missing/x:inner"),
    ] {
        let mut data = read();
        let error = data
            .correct(&ROW.replace(from, to), &SchemaSet::default())
            .unwrap_err();
        assert!(format!("{error:#}").contains(to), "{error:#}");
    }
}

#[test]
fn a_row_whose_list_does_not_hold_the_type_stops_the_generator() {
    let mut data = read();
    let row = ROW.replace("c:CT_List/c:extLst", "c:CT_Other/c:ext");
    let error = data.correct(&row, &SchemaSet::default()).unwrap_err();
    assert!(format!("{error:#}").contains("does not hold"), "{error:#}");
}

#[test]
fn a_row_missing_a_field_stops_the_generator() {
    let mut data = read();
    let error = data
        .correct(
            "[[extension]]\nlist = \"c:CT_List/c:extLst\"",
            &SchemaSet::default(),
        )
        .unwrap_err();
    assert!(format!("{error:#}").contains("has no"), "{error:#}");
}

#[test]
fn a_row_renames_the_attribute_it_names() {
    let mut data = read();
    data.correct_attributes(ATTRIBUTE_ROW).unwrap();
    assert_eq!(data.types["x:CT_Inner/x:inner"].attributes[0].qname, ":val");
}

#[test]
fn an_attribute_row_naming_what_the_data_lacks_stops_the_generator() {
    for (from, to) in [
        ("x:CT_Inner/x:inner", "x:CT_Missing/x:inner"),
        ("x:val", "x:missing"),
    ] {
        let mut data = read();
        let error = data
            .correct_attributes(&ATTRIBUTE_ROW.replace(from, to))
            .unwrap_err();
        assert!(format!("{error:#}").contains(to), "{error:#}");
    }
}

#[test]
fn the_attribute_rows_are_left_to_correct_attributes() {
    let mut data = read();
    data.correct(ATTRIBUTE_ROW, &SchemaSet::default()).unwrap();
    assert_eq!(
        data.types["x:CT_Inner/x:inner"].attributes[0].qname,
        "x:val"
    );
}

#[test]
fn no_base_type_row_takes_the_type_of_an_attribute_row_as_like() {
    let table: toml::Table = include_str!("../../../../data/sdk_corrections.toml")
        .parse()
        .unwrap();
    let changed: Vec<String> = super::attributes(&table)
        .unwrap()
        .into_iter()
        .map(|row| row.type_name)
        .collect();
    assert!(changed.contains(&"c16r3:CT_BooleanFalse/c16r3:dispNaAsBlank".to_owned()));
    for row in super::base_types(&table).unwrap() {
        assert!(
            !changed.contains(&row.like),
            "`{}` takes `{}` as like, which an attribute row changes",
            row.type_name,
            row.like
        );
    }
}

#[test]
fn a_row_gives_an_attribute_the_enumeration_it_names() {
    let mut data = read_word();
    data.correct(ATTRIBUTE_TYPE_ROW, &standard()).unwrap();
    assert_eq!(
        data.types["w:CT_Level/w:level"].attributes[0].type_name,
        "EnumValue<Office.Word.JcValues>"
    );
}

#[test]
fn a_row_gives_an_attribute_the_string_class() {
    let mut data = read_word();
    data.correct(STRING_ROW, &standard()).unwrap();
    let attribute = &data.types["w:CT_Setting/w:setting"].attributes[0];
    assert_eq!(attribute.type_name, "StringValue");
    assert_eq!(attribute.validators.len(), 1);
}

#[test]
fn an_attribute_union_row_takes_the_number_or_a_text_of_the_standard_s_pattern() {
    let mut data = read_word();
    data.correct(ATTRIBUTE_UNION_ROW, &standard()).unwrap();
    let attribute = &data.types["w:CT_Size/w:size"].attributes[0];
    assert_eq!(attribute.type_name, "StringValue");
    assert_eq!(attribute.validators.len(), 3);
    let required = &attribute.validators[0];
    let number = &attribute.validators[1];
    let text = &attribute.validators[2];
    assert_eq!(
        (required.name.as_str(), required.union_id),
        ("RequiredValidator", None)
    );
    assert_eq!(
        (number.name.as_str(), number.type_name.as_deref()),
        ("NumberValidator", Some("xsd:int"))
    );
    assert_eq!(number.arguments[0].2, "25000");
    assert_eq!(text.name, "StringValidator");
    assert_eq!(
        text.arguments,
        [(
            "String".to_owned(),
            Some("Pattern".to_owned()),
            "[0-9]+%".to_owned()
        )]
    );
    assert!(number.union_id.is_some());
    assert_eq!(number.union_id, text.union_id);
}

#[test]
fn an_attribute_union_row_that_names_what_the_data_or_the_standard_lacks_stops_the_generator() {
    for (from, to) in [
        ("w:CT_Size/w:size", "w:CT_Missing/w:size"),
        ("w:val", "w:missing"),
        ("w:ST_Percent", "w:ST_Missing"),
    ] {
        let mut data = read_word();
        let error = data
            .correct(&ATTRIBUTE_UNION_ROW.replace(from, to), &standard())
            .unwrap_err();
        assert!(format!("{error:#}").contains(to), "{error:#}");
    }
}

#[test]
fn an_attribute_union_row_with_no_number_or_no_pattern_stops_the_generator() {
    for (from, to, message) in [
        ("w:CT_Size/w:size", "w:CT_Level/w:level", "Int32Value"),
        ("w:ST_Percent", "w:ST_String", "one pattern"),
    ] {
        let mut data = read_word();
        let error = data
            .correct(&ATTRIBUTE_UNION_ROW.replace(from, to), &standard())
            .unwrap_err();
        assert!(format!("{error:#}").contains(message), "{error:#}");
    }
}

#[test]
fn a_declared_attribute_row_gives_each_type_the_attribute_with_the_class_and_checks_it_names() {
    let mut data = read_word();
    let like = data.types["w:CT_Size/w:size"].attributes[0].clone();
    data.correct(DECLARED_ATTRIBUTE_ROW, &standard()).unwrap();
    for name in ["w:CT_Custom/w:custom", "w:CT_Sdt/w:sdt"] {
        let attributes = &data.types[name].attributes;
        assert_eq!(attributes.len(), 1, "{name}");
        let attribute = &attributes[0];
        assert_eq!(attribute.qname, "w:element");
        assert_eq!(attribute.type_name, "Int32Value");
        assert_eq!(attribute.validators.len(), 2);
        assert_eq!(attribute.validators, like.validators);
    }
    assert_eq!(data.types["w:CT_Size/w:size"].attributes, [like]);
}

#[test]
fn a_declared_attribute_row_the_data_does_not_fit_stops_the_generator() {
    for (from, to, message) in [
        (
            "w:CT_Sdt/w:sdt",
            "w:CT_Missing/w:sdt",
            "the data has no `w:CT_Missing/w:sdt`",
        ),
        (
            "\"w:element\"",
            "\"w:name\"",
            "`w:CT_Setting/w:setting` already declares `w:name`",
        ),
        (
            "w:CT_Size/w:size",
            "w:CT_Missing/w:size",
            "the data has no `w:CT_Missing/w:size`",
        ),
        (
            "w:val",
            "w:missing",
            "`w:CT_Size/w:size` has no attribute `w:missing`",
        ),
        (", \"w:val\"]", "]", "not a type and an attribute"),
    ] {
        let row = DECLARED_ATTRIBUTE_ROW
            .replace("w:CT_Custom/w:custom", "w:CT_Setting/w:setting")
            .replace(from, to);
        let error = read_word().correct(&row, &standard()).unwrap_err();
        assert!(format!("{error:#}").contains(message), "{error:#}");
    }
}

#[test]
fn an_attribute_type_row_that_names_what_the_data_lacks_or_names_no_class_stops_the_generator() {
    for (from, to) in [
        ("w:CT_Level/w:level", "w:CT_Missing/w:level"),
        ("w:val", "w:missing"),
        ("w:ST_Jc", "w:ST_Missing"),
    ] {
        let mut data = read_word();
        let error = data
            .correct(&ATTRIBUTE_TYPE_ROW.replace(from, to), &standard())
            .unwrap_err();
        assert!(format!("{error:#}").contains(to), "{error:#}");
    }
    let mut data = read_word();
    let row = ATTRIBUTE_TYPE_ROW.replace("enumeration = \"w:ST_Jc\"", "");
    let error = data.correct(&row, &standard()).unwrap_err();
    assert!(format!("{error:#}").contains("exactly one"), "{error:#}");
}

#[test]
fn a_row_adds_values_to_an_enumeration() {
    let mut data = read_word();
    data.correct(VALUES_ROW, &standard()).unwrap();
    let values: Vec<&str> = data.enumerations["w:ST_Level"]
        .facets
        .iter()
        .map(|facet| facet.value.as_str())
        .collect();
    assert_eq!(values, ["left", "start", "end"]);
}

#[test]
fn an_enumeration_values_row_that_names_what_the_data_lacks_or_repeats_a_value_stops_the_generator()
{
    let mut data = read_word();
    let error = data
        .correct(
            &VALUES_ROW.replace("w:ST_Level", "w:ST_Missing"),
            &standard(),
        )
        .unwrap_err();
    assert!(format!("{error:#}").contains("w:ST_Missing"), "{error:#}");
    let repeated = data
        .correct(&VALUES_ROW.replace("\"end\"", "\"left\""), &standard())
        .unwrap_err();
    assert!(format!("{repeated:#}").contains("already"), "{repeated:#}");
}

#[test]
fn a_row_gives_a_derived_type_the_attributes_of_the_type_it_is_like() {
    let mut data = read_word();
    data.correct(BASE_ROW, &standard()).unwrap();
    let bidi = &data.types["w:CT_OnOffOnly/w:bidi"];
    assert!(!bidi.is_derived);
    assert_eq!(bidi.attributes, data.types["w:CT_OnOff/"].attributes);
}

#[test]
fn a_base_type_row_that_names_what_the_data_lacks_stops_the_generator() {
    for (from, to) in [
        ("w:CT_OnOffOnly/w:bidi", "w:CT_Missing/w:bidi"),
        ("w:CT_OnOff/w:bold", "w:CT_Missing/w:bold"),
    ] {
        let mut data = read_word();
        let error = data
            .correct(&BASE_ROW.replace(from, to), &standard())
            .unwrap_err();
        assert!(format!("{error:#}").contains(to), "{error:#}");
    }
}

#[test]
fn a_row_builds_the_types_the_standard_declares_and_places_them() {
    let mut data = read_word();
    data.correct(STANDARD_ROW, &standard()).unwrap();

    let tag = &data.types["w:CT_Tag/w:tag"];
    let qnames: Vec<&str> = tag.attributes.iter().map(|a| a.qname.as_str()).collect();
    assert_eq!(qnames, ["w:uri", "w:element"]);
    assert_eq!(tag.attributes[0].validators.len(), 0);
    assert_eq!(tag.attributes[1].validators[0].name, "RequiredValidator");
    let items = &tag.particle.as_ref().unwrap().items;
    assert_eq!(items[0].name.as_deref(), Some("w:CT_TagPr/w:tagPr"));
    assert_eq!(items[0].occurs[0].max, 1);
    let group = &items[1];
    assert_eq!(group.kind.as_deref(), Some("Group"));
    let choice = &group.items[0];
    assert_eq!(choice.items[0].name.as_deref(), Some("w:CT_Tag/w:tag"));
    assert_eq!(choice.items[1].name.as_deref(), Some("w:CT_Sdt/w:sdt"));

    let pr = &data.types["w:CT_TagPr/w:tagPr"];
    let attr = &pr.particle.as_ref().unwrap().items[0];
    assert_eq!(attr.name.as_deref(), Some("w:CT_XmlAttr/w:attr"));
    assert_eq!(attr.occurs[0].max, 0);

    assert_eq!(
        data.types["w:CT_TagType/w:tagType"].attributes[0].qname,
        "w:url"
    );

    for holder in ["w:CT_Para/w:para", "w:CT_Custom/w:custom"] {
        let particle = data.types[holder].particle.as_ref().unwrap();
        let content = particle.items.last().unwrap();
        let names: Vec<_> = content.items[0]
            .items
            .iter()
            .map(|i| i.name.as_deref())
            .collect();
        assert_eq!(
            names[..2],
            [Some("w:CT_Tag/w:tag"), Some("w:CT_Sdt/w:sdt")],
            "{holder}"
        );
    }

    let settings = &data.types["w:CT_Settings/w:settings"]
        .particle
        .as_ref()
        .unwrap()
        .items;
    let names: Vec<_> = settings
        .iter()
        .map(|i| i.name.as_deref().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "w:CT_OnOff/w:bold",
            "w:CT_TagType/w:tagType",
            "w:CT_Setting/w:setting"
        ]
    );
    assert_eq!(settings[1].occurs[0].min, 0);
    assert_eq!(settings[1].occurs[0].max, 0);
}

#[test]
fn an_element_row_adds_an_element_of_the_type_it_is_like_at_most_once() {
    let mut data = read_word();
    data.correct(ELEMENT_ROW, &standard()).unwrap();

    let flag = &data.types["w:CT_OnOff/w:flag"];
    let bold = &data.types["w:CT_OnOff/w:bold"];
    assert_eq!(flag.name, "w:CT_OnOff/w:flag");
    assert_eq!(flag.attributes, bold.attributes);
    assert_eq!(flag.is_derived, bold.is_derived);

    let settings = &data.types["w:CT_Settings/w:settings"]
        .particle
        .as_ref()
        .unwrap()
        .items;
    let names: Vec<_> = settings
        .iter()
        .map(|i| i.name.as_deref().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "w:CT_OnOff/w:bold",
            "w:CT_OnOff/w:flag",
            "w:CT_Setting/w:setting"
        ]
    );
    assert_eq!(settings[1].occurs[0].min, 0);
    assert_eq!(settings[1].occurs[0].max, 1);
}

#[test]
fn an_element_row_that_names_what_the_data_or_the_standard_lacks_stops_the_generator() {
    for (from, to) in [
        ("w:CT_OnOff/w:flag", "w:CT_OnOff/w:bold"),
        (
            "like = \"w:CT_OnOff/w:bold\"",
            "like = \"w:CT_Missing/w:bold\"",
        ),
        (
            "parents = [\"w:CT_Settings/w:settings\"]",
            "parents = [\"w:CT_Missing/w:settings\"]",
        ),
        ("w:CT_OnOff/w:flag", "w:CT_OnOff/w:other"),
        ("parents = [\"w:CT_Settings/w:settings\"]", "parents = []"),
        ("parents = [\"w:CT_Settings/w:settings\"]", ""),
        (
            "parents = [\"w:CT_Settings/w:settings\"]",
            "parents = [\"w:CT_Settings/w:settings\"]\nstandard = \"w:CT_Missing\"",
        ),
    ] {
        let mut data = read_word();
        assert!(
            data.correct(&ELEMENT_ROW.replace(from, to), &standard())
                .is_err(),
            "{to}"
        );
    }
}

fn item_names(data: &SdkData, parent: &str) -> Vec<String> {
    data.types[parent]
        .particle
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|item| item.name.clone().unwrap_or_default())
        .collect()
}

#[test]
fn an_element_row_with_no_like_places_the_type_the_data_has_in_each_parent_by_the_standards_order()
{
    let mut data = read_word();
    data.correct(EXISTING_ROW, &standard()).unwrap();

    for parent in ["w:CT_Settings/w:settings", "w:CT_Own/w:own"] {
        assert_eq!(
            item_names(&data, parent),
            [
                "w:CT_OnOff/w:bold",
                "w:CT_OnOff/w:extra",
                "w:CT_Setting/w:setting"
            ],
            "{parent}"
        );
    }
    let extra = &data.types["w:CT_Own/w:own"]
        .particle
        .as_ref()
        .unwrap()
        .items[1];
    assert_eq!(extra.occurs[0].min, 0);
    assert_eq!(extra.occurs[0].max, 1);
}

fn placed_in(parent: &str) -> SdkData {
    let row = ELEMENT_ROW.replace(
        "parents = [\"w:CT_Settings/w:settings\"]",
        &format!("parents = [\"{parent}\"]"),
    );
    let mut data = read_word();
    data.correct(&row, &standard()).unwrap();
    data
}

#[test]
fn an_element_row_puts_the_item_between_neighbours_nested_in_groups_inside_the_deepest_particle() {
    let data = placed_in("w:CT_Nested/w:nested");

    let root = data.types["w:CT_Nested/w:nested"]
        .particle
        .as_ref()
        .unwrap();
    assert_eq!(root.items.len(), 1);
    let group = &root.items[0];
    let names: Vec<_> = group
        .items
        .iter()
        .map(|item| item.name.as_deref())
        .collect();
    assert_eq!(names, [None, Some("w:CT_OnOff/w:flag"), None]);
}

#[test]
fn an_element_row_with_only_a_following_neighbour_goes_before_it() {
    let data = placed_in("w:CT_First/w:first");

    assert_eq!(
        item_names(&data, "w:CT_First/w:first"),
        ["w:CT_OnOff/w:flag", "w:CT_Setting/w:setting"]
    );
}

#[test]
fn an_element_row_with_only_a_preceding_neighbour_goes_after_it() {
    let data = placed_in("w:CT_Last/w:last");

    assert_eq!(
        item_names(&data, "w:CT_Last/w:last"),
        [
            "w:CT_OnOff/w:bold",
            "w:CT_OnOff/w:flag",
            "w:CT_Setting/w:setting"
        ]
    );
}

#[test]
fn an_element_row_with_no_neighbour_ends_a_sequence_and_makes_a_sequence_of_a_choice() {
    let picked = placed_in("w:CT_Pick/w:pick");

    let root = picked.types["w:CT_Pick/w:pick"].particle.as_ref().unwrap();
    assert_eq!(root.kind.as_deref(), Some("Sequence"));
    assert_eq!(root.items[0].kind.as_deref(), Some("Choice"));
    assert_eq!(root.items[1].name.as_deref(), Some("w:CT_OnOff/w:flag"));
    assert_eq!(root.items.len(), 2);

    let row = ELEMENT_ROW.replace(
        "parents = [\"w:CT_Settings/w:settings\"]",
        "parents = [\"w:CT_Own/w:own\"]\nstandard = \"w:CT_Pick\"",
    );
    let mut data = read_word();
    data.correct(&row, &standard()).unwrap();
    assert_eq!(
        item_names(&data, "w:CT_Own/w:own"),
        [
            "w:CT_OnOff/w:bold",
            "w:CT_Setting/w:setting",
            "w:CT_OnOff/w:flag"
        ]
    );
}

#[test]
fn element_rows_make_a_leaf_the_standard_lacks_hold_one_of_their_types() {
    let mut data = read_word();
    data.correct(LEAF_ROWS, &standard()).unwrap();

    let parent = "wps:CT_Text/wps:text";
    assert_eq!(item_names(&data, parent), ["w:CT_A/w:a", "w:CT_Sdt/w:sdt"]);
    let choice = data.types[parent].particle.as_ref().unwrap();
    assert_eq!(choice.kind.as_deref(), Some("Choice"));
    assert_eq!((choice.occurs[0].min, choice.occurs[0].max), (0, 1));
    assert!(choice.items.iter().all(|item| item.occurs.is_empty()));
}

#[test]
fn an_element_row_whose_parent_the_standard_lacks_stops_the_generator_unless_it_adds_to_a_choice() {
    for (from, to) in [
        ("w:CT_Sdt/w:sdt", "w:CT_A/w:a"),
        ("wps:CT_Text/wps:text", "wps:CT_Shape/wps:shape"),
        ("wps:CT_Text/wps:text", "wps:CT_Absent/wps:absent"),
    ] {
        let mut data = read_word();
        assert!(
            data.correct(&LEAF_ROWS.replace(from, to), &standard())
                .is_err(),
            "{to}"
        );
    }
}

#[test]
fn an_element_row_with_no_like_that_names_what_the_data_lacks_or_a_parent_holds_stops_the_generator()
 {
    for (from, to) in [
        ("w:CT_OnOff/w:extra", "w:CT_OnOff/w:absent"),
        ("w:CT_OnOff/w:extra", "w:CT_OnOff/w:bold"),
        (
            "parents = [\"w:CT_Settings/w:settings\", \"w:CT_Own/w:own\"]",
            "parents = []",
        ),
        (
            "parents = [\"w:CT_Settings/w:settings\", \"w:CT_Own/w:own\"]",
            "",
        ),
    ] {
        let mut data = read_word();
        assert!(
            data.correct(&EXISTING_ROW.replace(from, to), &standard())
                .is_err(),
            "{to}"
        );
    }
}

#[test]
fn a_choice_member_row_puts_its_types_in_the_choice_that_holds_the_one_beside() {
    let mut data = read_word();
    data.correct(CHOICE_MEMBER_ROW, &standard()).unwrap();

    for parent in ["w:CT_Para/w:para", "w:CT_Custom/w:custom"] {
        let content = data.types[parent].particle.as_ref().unwrap();
        let choice = &content.items.last().unwrap().items[0];
        assert_eq!(choice.kind.as_deref(), Some("Choice"));
        let names: Vec<_> = choice
            .items
            .iter()
            .map(|item| item.name.as_deref())
            .collect();
        assert_eq!(
            names,
            [
                Some("w:CT_A/w:a"),
                Some("w:CT_Setting/w:setting"),
                Some("w:CT_Sdt/w:sdt"),
                None
            ],
            "{parent}"
        );
        assert!(choice.items[..2].iter().all(|item| item.occurs.is_empty()));
    }
}

#[test]
fn a_choice_member_row_the_data_does_not_fit_stops_the_generator() {
    for (from, to, message) in [
        ("w:CT_A/w:a", "w:CT_A/w:absent", "the data has no `"),
        ("w:CT_A/w:a", "w:CT_Custom/w:custom", "already holds"),
        ("w:CT_Sdt/w:sdt", "w:CT_Level/w:level", "not exactly one"),
        (
            "w:CT_Para/w:para",
            "w:CT_Absent/w:absent",
            "no content model",
        ),
        ("w:CT_Para/w:para", "w:CT_Level/w:level", "no content model"),
    ] {
        let mut data = read_word();
        let error = data
            .correct(&CHOICE_MEMBER_ROW.replace(from, to), &standard())
            .unwrap_err();
        assert!(format!("{error:#}").contains(message), "{error:#}");
    }
}

#[test]
fn an_alternative_row_puts_the_type_in_a_choice_with_the_item_it_stands_beside() {
    let mut data = read_word();
    data.correct(ALTERNATIVE_ROW, &standard()).unwrap();

    let alt = &data.types["w:CT_OnOff/w:alt"];
    assert_eq!(alt.name, "w:CT_OnOff/w:alt");
    assert_eq!(alt.attributes, data.types["w:CT_OnOff/w:bold"].attributes);

    let settings = &data.types["w:CT_Settings/w:settings"];
    assert_eq!(settings.children.last().unwrap(), "w:CT_OnOff/w:alt");
    let items = &settings.particle.as_ref().unwrap().items;
    assert_eq!(items[0].name.as_deref(), Some("w:CT_OnOff/w:bold"));
    let choice = &items[1];
    assert_eq!(choice.kind.as_deref(), Some("Choice"));
    assert_eq!(choice.occurs[0].max, 1);
    let names: Vec<_> = choice
        .items
        .iter()
        .map(|i| i.name.as_deref().unwrap())
        .collect();
    assert_eq!(names, ["w:CT_Setting/w:setting", "w:CT_OnOff/w:alt"]);
    assert!(choice.items.iter().all(|item| item.occurs.is_empty()));
}

#[test]
fn an_alternative_row_that_names_what_the_data_lacks_stops_the_generator() {
    for (from, to) in [
        ("w:CT_OnOff/w:alt", "w:CT_OnOff/w:bold"),
        (
            "like = \"w:CT_OnOff/w:bold\"",
            "like = \"w:CT_Missing/w:bold\"",
        ),
        (
            "parent = \"w:CT_Settings/w:settings\"",
            "parent = \"w:CT_Missing/w:settings\"",
        ),
        (
            "beside = \"w:CT_Setting/w:setting\"",
            "beside = \"w:CT_Missing/w:setting\"",
        ),
    ] {
        let mut data = read_word();
        assert!(
            data.correct(&ALTERNATIVE_ROW.replace(from, to), &standard())
                .is_err(),
            "{to}"
        );
    }
}

#[test]
fn an_xml_name_of_a_type_built_from_the_standard_is_checked_as_one_and_a_string_is_not() {
    let mut data = read_word();
    let row = STANDARD_ROW.replace(
        "\"w:CT_TagType/w:tagType\"",
        "\"w:CT_TagType/w:tagType\", \"w:CT_Named/w:named\"",
    );
    data.correct(&row, &standard()).unwrap();

    let attributes = &data.types["w:CT_Named/w:named"].attributes;
    let checks: Vec<(&str, Vec<&str>)> = attributes
        .iter()
        .map(|attribute| {
            let names = attribute.validators.iter().map(|v| v.name.as_str());
            (attribute.qname.as_str(), names.collect())
        })
        .collect();
    assert_eq!(
        checks,
        [
            ("w:text", vec![]),
            ("w:label", vec!["RequiredValidator"]),
            ("w:alias", vec!["StringValidator"]),
            ("w:element", vec!["RequiredValidator", "StringValidator"]),
        ]
    );
    let name_check = &attributes[2].validators[0];
    assert_eq!(attributes[3].validators[1], *name_check);
    assert!(name_check.is_initial_version);
    let arguments: Vec<_> = name_check
        .arguments
        .iter()
        .map(|(kind, name, value)| (kind.as_str(), name.as_deref(), value.as_str()))
        .collect();
    assert_eq!(
        arguments,
        [
            ("Boolean", Some("IsToken"), "True"),
            ("Boolean", Some("IsNcName"), "True"),
            ("Long", Some("MaxLength"), "255"),
        ]
    );
}

#[test]
fn a_from_standard_row_that_names_what_the_data_or_the_standard_lacks_stops_the_generator() {
    for (from, to) in [
        (
            "before = \"w:CT_Sdt/w:sdt\"",
            "before = \"w:CT_Missing/w:sdt\"",
        ),
        (
            "content_of = \"w:CT_Custom/w:custom\"",
            "content_of = \"w:CT_Missing/w:custom\"",
        ),
        (
            "parents = [\"w:CT_Settings/w:settings\"]",
            "parents = [\"w:CT_Missing/w:settings\"]",
        ),
        (
            "member = \"w:CT_Tag/w:tag\"",
            "member = \"w:CT_Other/w:other\"",
        ),
        ("\"w:CT_TagType/w:tagType\"", "\"w:CT_Absent/w:absent\""),
    ] {
        let mut data = read_word();
        assert!(
            data.correct(&STANDARD_ROW.replace(from, to), &standard())
                .is_err(),
            "{to}"
        );
    }
}

#[test]
fn a_standard_name_row_renames_a_type_with_its_base_s_attributes() {
    let mut data = read_word();
    data.correct(STANDARD_NAME_ROW, &standard()).unwrap();
    assert!(!data.types.contains_key("w:CT_OnOff/w:bold"));
    let renamed = &data.types["w:CT_Bold/w:bold"];
    assert_eq!(renamed.name, "w:CT_Bold/w:bold");
    assert!(!renamed.is_derived);
    assert_eq!(renamed.attributes[0].qname, "w:val");
    let parent = data.types["w:CT_Own/w:own"].particle.as_ref().unwrap();
    assert_eq!(parent.items[0].name.as_deref(), Some("w:CT_Bold/w:bold"));
}

#[test]
fn a_standard_name_row_that_names_what_the_data_lacks_stops_the_generator() {
    for (from, to) in [
        ("w:CT_OnOff/w:bold", "w:CT_Missing/w:bold"),
        ("w:CT_Own/w:own", "w:CT_Missing/w:own"),
    ] {
        let mut data = read_word();
        let error = data
            .correct(&STANDARD_NAME_ROW.replace(from, to), &standard())
            .unwrap_err();
        assert!(format!("{error:#}").contains(to), "{error:#}");
    }
}

#[test]
fn an_optional_row_takes_away_only_the_required_check() {
    let mut data = read_word();
    data.correct(OPTIONAL_ROW, &standard()).unwrap();
    assert_eq!(
        data.types["w:CT_Level/w:level"].attributes[0]
            .validators
            .len(),
        0
    );
    let mut twice = read_word();
    twice.correct(OPTIONAL_ROW, &standard()).unwrap();
    assert!(twice.correct(OPTIONAL_ROW, &standard()).is_err());
}

#[test]
fn an_any_order_row_makes_one_repeating_choice_between_what_keeps_its_place() {
    let mut data = read_word();
    data.correct(ORDER_ROW, &standard()).unwrap();
    let model = data.types["w:CT_Props/w:props"].particle.clone().unwrap();
    assert_eq!(model.items.len(), 3);
    assert_eq!(model.items[0].name.as_deref(), Some("w:CT_PFirst/w:pfirst"));
    assert_eq!(model.items[1].kind.as_deref(), Some("Choice"));
    assert_eq!(model.items[1].occurs[0].max, 0);
    assert_eq!(model.items[1].items.len(), 2);
    assert_eq!(
        model.items[1].items[0].initial_version,
        Some(super::DataVersion::Office2010)
    );
    assert_eq!(model.items[2].name.as_deref(), Some("w:CT_PLast/w:plast"));
}

#[test]
fn an_any_order_row_that_names_what_the_data_lacks_stops_the_generator() {
    for (from, to) in [
        ("w:CT_Props/w:props", "w:CT_Missing/w:props"),
        ("w:CT_PLast/w:plast", "w:CT_Missing/w:plast"),
    ] {
        let mut data = read_word();
        let error = data
            .correct(&ORDER_ROW.replace(from, to), &standard())
            .unwrap_err();
        assert!(format!("{error:#}").contains(to), "{error:#}");
    }
}

/// The value classes of the simple types the `[[leaf_to_val]]` tests name.
fn value_classes() -> BTreeMap<String, String> {
    [("xsd:double", "DoubleValue"), ("xsd:int", "Int32Value")]
        .into_iter()
        .map(|(simple_type, class)| (simple_type.to_owned(), class.to_owned()))
        .collect()
}

#[test]
fn a_leaf_to_val_row_moves_the_number_of_a_text_to_a_required_val() {
    let mut data = read_word();
    data.correct_leaves(LEAF_TO_VAL_ROW, &value_classes())
        .unwrap();
    let width = &data.types["xsd:double/w:width"];
    assert!(!width.is_leaf_text);
    assert_eq!(width.validators, []);
    assert_eq!(width.attributes.len(), 1);
    let val = &width.attributes[0];
    assert_eq!(val.qname, ":val");
    assert_eq!(val.type_name, "DoubleValue");
    assert_eq!(val.version, width.version);
    let names: Vec<&str> = val
        .validators
        .iter()
        .map(|validator| validator.name.as_str())
        .collect();
    assert_eq!(names, ["RequiredValidator"]);
}

#[test]
fn a_leaf_to_val_row_the_data_does_not_fit_stops_the_generator() {
    for (from, to, reason) in [
        ("xsd:double/w:width", "xsd:double/w:none", "the data has no"),
        ("xsd:double/w:width", "w:CT_Level/w:level", "holds no text"),
        (
            "xsd:double/w:width",
            "xsd:double/w:unchecked",
            "exactly one check",
        ),
        ("\"xsd:double\"", "\"xsd:none\"", "no simple type is"),
        ("\"xsd:double\"", "\"xsd:int\"", "not a plain number check"),
        ("simple_type =", "other =", "has no text `simple_type`"),
    ] {
        let mut data = read_word();
        let error = data
            .correct_leaves(&LEAF_TO_VAL_ROW.replace(from, to), &value_classes())
            .unwrap_err();
        assert!(format!("{error:#}").contains(reason), "{error:#}");
    }
}

#[test]
fn a_leaf_to_val_row_applied_twice_stops_the_generator() {
    let mut data = read_word();
    data.correct_leaves(LEAF_TO_VAL_ROW, &value_classes())
        .unwrap();
    let error = data
        .correct_leaves(LEAF_TO_VAL_ROW, &value_classes())
        .unwrap_err();
    assert!(format!("{error:#}").contains("holds no text"), "{error:#}");
}

#[test]
fn a_twin_row_builds_the_types_in_the_other_namespace_and_places_the_root() {
    let mut data = read_word();
    data.correct(TWIN_ROW, &standard()).unwrap();
    let twin = &data.types["wp:CT_Shape/wp:shape"];
    assert_eq!(twin.children, ["wp:CT_Text/wp:text", "w:CT_A/w:a"]);
    assert_eq!(
        twin.particle.as_ref().unwrap().items[0].name.as_deref(),
        Some("wp:CT_Text/wp:text")
    );
    assert!(data.types.contains_key("wp:CT_Text/wp:text"));
    assert!(data.types.contains_key("wps:CT_Shape/wps:shape"));
    assert!(
        data.types["w:CT_Holder/w:holder"]
            .children
            .contains(&"wp:CT_Shape/wp:shape".to_owned())
    );
}

#[test]
fn a_twin_row_keeps_the_names_the_data_gives_each_twin_and_its_children() {
    let mut data = read_word();
    data.correct(TWIN_ROW, &standard()).unwrap();
    assert_eq!(data.aliases.len(), 2);
    let shape = &data.aliases["wp:CT_Shape/wp:shape"];
    assert_eq!(shape.element, ["wps:shape"]);
    assert_eq!(shape.children.len(), 1);
    assert_eq!(shape.children["wp:text"], ["wps:text"]);
    let text = &data.aliases["wp:CT_Text/wp:text"];
    assert_eq!(text.element, ["wps:text"]);
    assert_eq!(text.children, BTreeMap::new());
}

#[test]
fn an_also_row_gives_a_child_the_standard_declares_the_names_of_children_the_twin_has() {
    let mut data = read_word();
    data.correct(&format!("{TWIN_ROW}{ALSO_ROW}"), &word_standard())
        .unwrap();
    let shape = &data.aliases["wp:CT_Shape/wp:shape"];
    assert_eq!(shape.children["wp:a"], ["w:a"]);
    assert_eq!(shape.children["wp:text"], ["wps:text"]);
}

#[test]
fn an_also_row_naming_what_the_twin_or_the_standard_lacks_stops_the_generator() {
    for (from, to, said) in [
        (
            "\"wps:CT_Shape/wps:shape\"",
            "\"w:CT_A/w:a\"",
            "the row twins no `w:CT_A/w:a`",
        ),
        (
            "\"wp:a\"",
            "\"wp:b\"",
            "the standard declares no `wp:b` in `wp:CT_Shape`",
        ),
        (
            "\"w:a\"]",
            "\"w:b\"]",
            "`wp:CT_Shape/wp:shape` has no child `w:b`",
        ),
        (
            ", \"w:a\"]",
            "]",
            "names fewer than a type, a child and a name",
        ),
    ] {
        let mut data = read_word();
        let rows = format!("{TWIN_ROW}{}", ALSO_ROW.replace(from, to));
        let error = data.correct(&rows, &word_standard()).unwrap_err();
        assert!(format!("{error:#}").contains(said), "{error:#}");
    }
}

#[test]
fn a_twin_row_that_names_what_the_data_lacks_stops_the_generator() {
    for (from, to) in [
        ("wps:CT_Shape/wps:shape", "wps:CT_Missing/wps:shape"),
        ("w:CT_Holder/w:holder", "w:CT_Missing/w:holder"),
    ] {
        let mut data = read_word();
        let error = data
            .correct(&TWIN_ROW.replace(from, to), &standard())
            .unwrap_err();
        assert!(format!("{error:#}").contains(to), "{error:#}");
    }
}

#[test]
fn a_required_part_row_makes_the_child_required() {
    let mut data = read();
    data.correct(REQUIRED_PART_ROW, &SchemaSet::default())
        .unwrap();
    let required: Vec<bool> = data.parts[0]
        .children
        .iter()
        .map(|child| child.required)
        .collect();
    assert_eq!(required, [true, false, true]);
}

#[test]
fn a_required_part_row_that_names_nothing_to_change_stops_the_generator() {
    for (from, to, said) in [
        (
            "\"SlidePart\"",
            "\"NoSuchPart\"",
            "the data has no part `NoSuchPart`",
        ),
        (
            "\"SlideLayoutPart\"",
            "\"NoSuchPart\"",
            "the part has no child `NoSuchPart`",
        ),
        (
            "\"SlideLayoutPart\"",
            "\"ThemePart\"",
            "`ThemePart` is already required",
        ),
    ] {
        let mut data = read();
        let error = data
            .correct(&REQUIRED_PART_ROW.replace(from, to), &SchemaSet::default())
            .unwrap_err();
        assert!(format!("{error:#}").contains(said), "{error:#}");
    }
}
