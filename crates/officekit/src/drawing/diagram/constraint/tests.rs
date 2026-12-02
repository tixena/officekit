use super::{ConstraintAttributes, RuleAttributes};
use officekit_markup::diagram::{
    BooleanConstraint, BooleanConstraintMember, Constraint, ConstraintRelationship,
    ConstraintRelationshipMember, ConstraintType, ConstraintTypeMember, DataPointType,
    DataPointTypeMember, Rule,
};

fn constraint(attributes: &[(&str, &str)]) -> ConstraintAttributes {
    let mut element = Constraint::default();
    for (name, text) in attributes {
        let owned = (*text).to_owned();
        match *name {
            "fact" => element.fact = Some(owned.into()),
            "for" => element.r#for = Some(ConstraintRelationship::Spelled(owned.into())),
            "forName" => element.for_name = Some(owned.into()),
            "op" => element.op = Some(BooleanConstraint::Spelled(owned.into())),
            "ptType" => element.pt_type = Some(DataPointType::Spelled(owned.into())),
            "refFor" => element.ref_for = Some(ConstraintRelationship::Spelled(owned.into())),
            "refForName" => element.ref_for_name = Some(owned.into()),
            "refPtType" => element.ref_pt_type = Some(DataPointType::Spelled(owned.into())),
            "refType" => element.ref_type = Some(ConstraintType::Spelled(owned.into())),
            "type" => element.r#type = Some(ConstraintType::Spelled(owned.into())),
            "val" => element.val = Some(owned.into()),
            other => assert_eq!(other, "", "no such attribute"),
        }
    }
    ConstraintAttributes::of(&element)
}

fn rule(attributes: &[(&str, &str)]) -> RuleAttributes {
    let mut element = Rule::default();
    for (name, text) in attributes {
        let owned = (*text).to_owned();
        match *name {
            "fact" => element.fact = Some(owned.into()),
            "for" => element.r#for = Some(ConstraintRelationship::Spelled(owned.into())),
            "forName" => element.for_name = Some(owned.into()),
            "max" => element.max = Some(owned.into()),
            "ptType" => element.pt_type = Some(DataPointType::Spelled(owned.into())),
            "type" => element.r#type = Some(ConstraintType::Spelled(owned.into())),
            "val" => element.val = Some(owned.into()),
            other => assert_eq!(other, "", "no such attribute"),
        }
    }
    RuleAttributes::of(&element)
}

#[test]
fn a_constraint_leaving_out_every_attribute_reads_the_schemas_defaults() {
    let read = ConstraintAttributes::of(&Constraint::default());
    assert_eq!(read.kind(), None);
    assert_eq!(
        read.for_relationship(),
        ConstraintRelationshipMember::SelfValue
    );
    assert_eq!(read.for_name(), "");
    assert_eq!(read.point_type(), DataPointTypeMember::All);
    assert_eq!(read.ref_type(), ConstraintTypeMember::None);
    assert_eq!(read.ref_for(), ConstraintRelationshipMember::SelfValue);
    assert_eq!(read.ref_for_name(), "");
    assert_eq!(read.ref_point_type(), DataPointTypeMember::All);
    assert_eq!(read.op(), BooleanConstraintMember::None);
    assert!((read.val() - 0.0).abs() < f64::EPSILON);
    assert!((read.fact() - 1.0).abs() < f64::EPSILON);
}

#[test]
fn a_rule_leaving_out_every_attribute_reads_the_schemas_defaults() {
    let read = RuleAttributes::of(&Rule::default());
    assert_eq!(read.kind(), None);
    assert_eq!(
        read.for_relationship(),
        ConstraintRelationshipMember::SelfValue
    );
    assert_eq!(read.for_name(), "");
    assert_eq!(read.point_type(), DataPointTypeMember::All);
    assert!(read.val().is_nan());
    assert!(read.fact().is_nan());
    assert!(read.max().is_nan());
}

#[test]
fn every_attribute_a_constraint_states_is_read() {
    let read = constraint(&[
        ("type", "w"),
        ("for", "ch"),
        ("forName", "node"),
        ("ptType", "node"),
        ("refType", "h"),
        ("refFor", "des"),
        ("refForName", "other"),
        ("refPtType", "pres"),
        ("op", "gte"),
        ("val", "2.5"),
        ("fact", "-0.5"),
    ]);
    assert_eq!(read.kind(), Some(ConstraintTypeMember::W));
    assert_eq!(read.for_relationship(), ConstraintRelationshipMember::Ch);
    assert_eq!(read.for_name(), "node");
    assert_eq!(read.point_type(), DataPointTypeMember::Node);
    assert_eq!(read.ref_type(), ConstraintTypeMember::H);
    assert_eq!(read.ref_for(), ConstraintRelationshipMember::Des);
    assert_eq!(read.ref_for_name(), "other");
    assert_eq!(read.ref_point_type(), DataPointTypeMember::Pres);
    assert_eq!(read.op(), BooleanConstraintMember::Gte);
    assert!((read.val() - 2.5).abs() < f64::EPSILON);
    assert!((read.fact() + 0.5).abs() < f64::EPSILON);
}

#[test]
fn every_attribute_a_rule_states_is_read() {
    let read = rule(&[
        ("type", "primFontSz"),
        ("for", "des"),
        ("forName", "text"),
        ("ptType", "pres"),
        ("val", "5"),
        ("fact", "1e1"),
        ("max", "100"),
    ]);
    assert_eq!(read.kind(), Some(ConstraintTypeMember::PrimFontSz));
    assert_eq!(read.for_relationship(), ConstraintRelationshipMember::Des);
    assert_eq!(read.for_name(), "text");
    assert_eq!(read.point_type(), DataPointTypeMember::Pres);
    assert!((read.val() - 5.0).abs() < f64::EPSILON);
    assert!((read.fact() - 10.0).abs() < f64::EPSILON);
    assert!((read.max() - 100.0).abs() < f64::EPSILON);
}

#[test]
fn an_unreadable_value_reads_as_the_attribute_left_out() {
    let of_constraint = constraint(&[
        ("type", "nonsense"),
        ("for", "up"),
        ("ptType", "x"),
        ("refType", "nonsense"),
        ("refFor", "up"),
        ("refPtType", "x"),
        ("op", "neq"),
        ("val", "ten"),
        ("fact", "inf"),
    ]);
    assert_eq!(
        of_constraint,
        ConstraintAttributes::of(&Constraint::default())
    );
    let of_rule = rule(&[
        ("type", "nonsense"),
        ("val", "1,5"),
        ("fact", "Infinity"),
        ("max", ""),
    ]);
    assert_eq!(of_rule.kind(), None);
    assert!(of_rule.val().is_nan() && of_rule.fact().is_nan() && of_rule.max().is_nan());
}

#[test]
fn the_three_xsd_double_specials_are_read() {
    let infinite = constraint(&[("val", "INF"), ("fact", "-INF")]);
    assert_eq!(infinite.val(), f64::INFINITY);
    assert_eq!(infinite.fact(), f64::NEG_INFINITY);
    assert!(constraint(&[("val", "NaN")]).val().is_nan());
    let of_rule = rule(&[("val", "INF"), ("fact", "-INF"), ("max", "NaN")]);
    assert_eq!(of_rule.val(), f64::INFINITY);
    assert_eq!(of_rule.fact(), f64::NEG_INFINITY);
    assert!(of_rule.max().is_nan());
}
