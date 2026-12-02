//! The attributes of a layout definition's `dgm:constr` and `dgm:rule`, each read with the
//! default the schema states (ECMA-376 Part 1, Annex A.5.3 and sections 21.4.2.8 and 21.4.2.20).

#[cfg(test)]
mod tests;

use officekit_markup::UserData;
use officekit_markup::diagram::{
    BooleanConstraint, BooleanConstraintMember, ConstraintRelationship,
    ConstraintRelationshipMember, ConstraintType, ConstraintTypeMember, ConstraintWith,
    DataPointType, DataPointTypeMember, RuleWith,
};

/// A `dgm:constr` read with the defaults of `AG_ConstraintAttributes`,
/// `AG_ConstraintRefAttributes` and `CT_Constraint`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ConstraintAttributes {
    fact: f64,
    for_name: Box<str>,
    kind: Option<ConstraintTypeMember>,
    op: BooleanConstraintMember,
    point_type: DataPointTypeMember,
    ref_for: ConstraintRelationshipMember,
    ref_for_name: Box<str>,
    ref_point_type: DataPointTypeMember,
    ref_type: ConstraintTypeMember,
    relationship: ConstraintRelationshipMember,
    val: f64,
}

impl ConstraintAttributes {
    /// `fact`, the factor; `default="1"`.
    #[must_use = "this only returns the value"]
    pub const fn fact(&self) -> f64 {
        self.fact
    }

    /// `forName`, the layout node it applies to; `default=""`.
    #[must_use = "this only returns the value"]
    pub fn for_name(&self) -> &str {
        &self.for_name
    }

    /// `for`, the nodes the constraint applies to; `default="self"`.
    #[must_use = "this only returns the value"]
    pub const fn for_relationship(&self) -> ConstraintRelationshipMember {
        self.relationship
    }

    /// `type`, required by the schema: `None` when the element has none or its value is unknown.
    #[must_use = "this only returns the value"]
    pub const fn kind(&self) -> Option<ConstraintTypeMember> {
        self.kind
    }

    /// The attributes of `constraint`. A value that is no value of its type, or no `xsd:double`,
    /// reads as the attribute left out.
    #[must_use = "this only builds the value"]
    pub fn of<X>(constraint: &ConstraintWith<X>) -> Self
    where
        X: UserData,
    {
        Self {
            fact: double(constraint.fact.as_deref(), 1.0),
            for_name: text(constraint.for_name.as_deref()),
            kind: constraint_type(constraint.r#type.as_ref()),
            op: operator(constraint.op.as_ref()),
            point_type: point_type(constraint.pt_type.as_ref()),
            ref_for: relationship(constraint.ref_for.as_ref()),
            ref_for_name: text(constraint.ref_for_name.as_deref()),
            ref_point_type: point_type(constraint.ref_pt_type.as_ref()),
            ref_type: constraint_type(constraint.ref_type.as_ref())
                .unwrap_or(ConstraintTypeMember::None),
            relationship: relationship(constraint.r#for.as_ref()),
            val: double(constraint.val.as_deref(), 0.0),
        }
    }

    /// `op`, how the constraint compares; `default="none"`.
    #[must_use = "this only returns the value"]
    pub const fn op(&self) -> BooleanConstraintMember {
        self.op
    }

    /// `ptType`, the point type it applies to; `default="all"`.
    #[must_use = "this only returns the value"]
    pub const fn point_type(&self) -> DataPointTypeMember {
        self.point_type
    }

    /// `refFor`, the nodes the reference is taken from; `default="self"`.
    #[must_use = "this only returns the value"]
    pub const fn ref_for(&self) -> ConstraintRelationshipMember {
        self.ref_for
    }

    /// `refForName`, the layout node the reference is taken from; `default=""`.
    #[must_use = "this only returns the value"]
    pub fn ref_for_name(&self) -> &str {
        &self.ref_for_name
    }

    /// `refPtType`, the point type of the reference; `default="all"`.
    #[must_use = "this only returns the value"]
    pub const fn ref_point_type(&self) -> DataPointTypeMember {
        self.ref_point_type
    }

    /// `refType`, the constraint the reference reads; `default="none"`.
    #[must_use = "this only returns the value"]
    pub const fn ref_type(&self) -> ConstraintTypeMember {
        self.ref_type
    }

    /// `val`, the value; `default="0"`.
    #[must_use = "this only returns the value"]
    pub const fn val(&self) -> f64 {
        self.val
    }
}

/// A `dgm:rule` read with the defaults of `AG_ConstraintAttributes` and `CT_NumericRule`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct RuleAttributes {
    fact: f64,
    for_name: Box<str>,
    kind: Option<ConstraintTypeMember>,
    max: f64,
    point_type: DataPointTypeMember,
    relationship: ConstraintRelationshipMember,
    val: f64,
}

impl RuleAttributes {
    /// `fact`, the factor; `default="NaN"`.
    #[must_use = "this only returns the value"]
    pub const fn fact(&self) -> f64 {
        self.fact
    }

    /// `forName`, the layout node it applies to; `default=""`.
    #[must_use = "this only returns the value"]
    pub fn for_name(&self) -> &str {
        &self.for_name
    }

    /// `for`, the nodes the rule applies to; `default="self"`.
    #[must_use = "this only returns the value"]
    pub const fn for_relationship(&self) -> ConstraintRelationshipMember {
        self.relationship
    }

    /// `type`, required by the schema: `None` when the element has none or its value is unknown.
    #[must_use = "this only returns the value"]
    pub const fn kind(&self) -> Option<ConstraintTypeMember> {
        self.kind
    }

    /// `max`, the largest value; `default="NaN"`.
    #[must_use = "this only returns the value"]
    pub const fn max(&self) -> f64 {
        self.max
    }

    /// The attributes of `rule`. A value that is no value of its type, or no `xsd:double`, reads
    /// as the attribute left out.
    #[must_use = "this only builds the value"]
    pub fn of<X>(rule: &RuleWith<X>) -> Self
    where
        X: UserData,
    {
        Self {
            fact: double(rule.fact.as_deref(), f64::NAN),
            for_name: text(rule.for_name.as_deref()),
            kind: constraint_type(rule.r#type.as_ref()),
            max: double(rule.max.as_deref(), f64::NAN),
            point_type: point_type(rule.pt_type.as_ref()),
            relationship: relationship(rule.r#for.as_ref()),
            val: double(rule.val.as_deref(), f64::NAN),
        }
    }

    /// `ptType`, the point type it applies to; `default="all"`.
    #[must_use = "this only returns the value"]
    pub const fn point_type(&self) -> DataPointTypeMember {
        self.point_type
    }

    /// `val`, the value; `default="NaN"`.
    #[must_use = "this only returns the value"]
    pub const fn val(&self) -> f64 {
        self.val
    }
}

fn text(stated: Option<&str>) -> Box<str> {
    stated.unwrap_or_default().into()
}

fn constraint_type(stated: Option<&ConstraintType>) -> Option<ConstraintTypeMember> {
    stated?.value().ok()
}

fn operator(stated: Option<&BooleanConstraint>) -> BooleanConstraintMember {
    stated
        .and_then(|member| member.value().ok())
        .unwrap_or(BooleanConstraintMember::None)
}

fn point_type(stated: Option<&DataPointType>) -> DataPointTypeMember {
    stated
        .and_then(|member| member.value().ok())
        .unwrap_or(DataPointTypeMember::All)
}

fn relationship(stated: Option<&ConstraintRelationship>) -> ConstraintRelationshipMember {
    stated
        .and_then(|member| member.value().ok())
        .unwrap_or(ConstraintRelationshipMember::SelfValue)
}

/// The `xsd:double` `stated` spells, `absent` when it spells none. Only `INF`, `-INF` and `NaN`
/// spell a non-finite number; a longer number that overflows is infinite.
fn double(stated: Option<&str>, absent: f64) -> f64 {
    let Some(spelled) = stated else {
        return absent;
    };
    let text = spelled.trim_matches(|each| matches!(each, ' ' | '\t' | '\n' | '\r'));
    match text {
        "INF" => f64::INFINITY,
        "-INF" => f64::NEG_INFINITY,
        "NaN" => f64::NAN,
        _ if text
            .chars()
            .any(|each| each.is_ascii_alphabetic() && !matches!(each, 'e' | 'E')) =>
        {
            absent
        }
        _ => text.parse().unwrap_or(absent),
    }
}
