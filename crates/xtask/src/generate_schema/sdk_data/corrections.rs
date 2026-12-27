//! The hand-maintained table of corrections to SDK 3.5.1's data, applied to
//! the types and parts read before anything is emitted.

mod requirements;
mod standard;

use alloc::collections::BTreeMap;
use core::mem;
use core::slice;

use anyhow::{Context as _, Result, bail};

use self::requirements::{Kept, require};
use self::standard::{FromStandard, declares, element_of, holds, insert_before, pattern, place};
use super::{
    DataAttribute, DataParticle, DataType, DataVersion, Facet, Occurs, SdkData, Validator,
};
use crate::generate_schema::model::SchemaSet;

#[cfg(test)]
mod tests;

/// One attribute whose value class the data gets wrong.
struct AttributeType {
    attribute: String,
    class: Class,
    type_name: String,
}

/// One attribute the data checks as a whole number and Office also writes as a text: its value
/// is either the number or a text of the pattern of `pattern_of`, a simple type of the standard.
struct AttributeUnion {
    attribute: String,
    pattern_of: String,
    type_name: String,
}

/// One attribute the standard declares on each of `types` and the data on none, with the value
/// class and the checks of the attribute `like_attribute` of `like_type`.
struct DeclaredAttribute {
    attribute: String,
    like_attribute: String,
    like_type: String,
    types: Vec<String>,
}

/// What an attribute's value is read as instead.
enum Class {
    Enumeration(String),
    String,
}

/// One type the data derives from the wrong base, given the attributes of
/// another type's base.
struct BaseType {
    like: String,
    type_name: String,
}

/// Values an enumeration of the data lacks.
struct EnumerationValues {
    add: Vec<String>,
    enumeration: String,
}

/// One attribute the data qualifies and Office writes unprefixed.
struct Attribute {
    qname: String,
    replaces: String,
    type_name: String,
}

/// One extension type the data gets wrong: the `c:ext` of an extension list.
struct Extension {
    attributes_of: String,
    children: Vec<String>,
    list: String,
    replaces: String,
    type_name: String,
}

/// One element the data leaves out of the parents the standard declares it
/// in: a new type built like `like`, or, with no `like`, a type the data has.
/// `standard` is the Transitional type whose declaration orders the parents,
/// when it is not the parents' own.
struct Element {
    like: Option<String>,
    parents: Vec<String>,
    standard: Option<String>,
    type_name: String,
}

/// Types the data has and leaves out of the choice that holds `beside` in each of `parents`.
struct ChoiceMember {
    beside: String,
    parents: Vec<String>,
    types: Vec<String>,
}

/// One element the data leaves out of a parent's content, which stands where
/// another element of the same type stands.
struct Alternative {
    beside: String,
    like: String,
    parent: String,
    type_name: String,
}

/// One type whose children the standard lets come in any order and repeat, and
/// the data orders. `after` and `before` keep their places around them.
struct AnyOrder {
    after: Vec<String>,
    before: Vec<String>,
    type_name: String,
}

/// Types the standard declares in `prefix`'s namespace and the data has only in
/// Microsoft's: each of `roots`, the types it reaches in the namespaces of
/// `from`, element for element, and `parent` holding the roots. Each row of
/// `also` names a type, a child of its twin, and the names Word writes that child with there.
struct Twin {
    also: Vec<Vec<String>>,
    from: Vec<String>,
    parent: String,
    prefix: String,
    roots: Vec<String>,
}

/// One leaf the data gives a text of `simple_type` and Office writes with that value in `val`.
struct LeafToVal {
    simple_type: String,
    type_name: String,
}

/// One attribute the data requires and the standard leaves optional.
struct Optional {
    attribute: String,
    type_name: String,
}

/// One child part a part type must relate to and the data leaves optional.
struct RequiredPart {
    child: String,
    part: String,
}

/// One type whose schema type names another element's in the data, renamed to
/// the schema type the standard gives its element, with its attributes.
struct StandardName {
    name: String,
    parents: Vec<String>,
    type_name: String,
}

/// Apply every `[[attribute]]` row of the table of corrections to `data`.
pub(super) fn apply_attributes(data: &mut SdkData, text: &str) -> Result<()> {
    let table: toml::Table = text
        .parse()
        .context("the table of corrections is not TOML")?;
    for row in attributes(&table)? {
        replace_attribute(data, &row).with_context(|| {
            format!(
                "in the correction of `{}` of `{}`",
                row.replaces, row.type_name
            )
        })?;
    }
    Ok(())
}

/// Apply every `[[leaf_to_val]]` row of the table of corrections to `data`; `simple_types` gives
/// each simple type's value class.
pub(super) fn apply_leaves(
    data: &mut SdkData,
    text: &str,
    simple_types: &BTreeMap<String, String>,
) -> Result<()> {
    let table: toml::Table = text
        .parse()
        .context("the table of corrections is not TOML")?;
    for row in leaves_to_val(&table)? {
        move_text_to_val(data, simple_types, &row)
            .with_context(|| format!("in the correction of `{}`", row.type_name))?;
    }
    Ok(())
}

/// Apply every row of the table of corrections but the `[[attribute]]` and `[[leaf_to_val]]` rows
/// to `data`; `standard` is the Transitional schemas the rows that build types read.
pub(super) fn apply(data: &mut SdkData, text: &str, standard: &SchemaSet) -> Result<()> {
    let table: toml::Table = text
        .parse()
        .context("the table of corrections is not TOML")?;
    for row in attribute_types(&table)? {
        retype_attribute(data, &row).with_context(|| {
            format!(
                "in the correction of `{}` of `{}`",
                row.attribute, row.type_name
            )
        })?;
    }
    for row in attribute_unions(&table)? {
        unite_attribute(data, standard, &row).with_context(|| {
            format!(
                "in the correction of `{}` of `{}`",
                row.attribute, row.type_name
            )
        })?;
    }
    for row in declared_attributes(&table)? {
        declare_attribute(data, &row)
            .with_context(|| format!("in the correction declaring `{}`", row.attribute))?;
    }
    for row in enumeration_values(&table)? {
        add_values(data, &row)
            .with_context(|| format!("in the correction of `{}`", row.enumeration))?;
    }
    for row in base_types(&table)? {
        rebase(data, &row).with_context(|| format!("in the correction of `{}`", row.type_name))?;
    }
    for row in extensions(&table)? {
        replace_extension(data, &row)
            .with_context(|| format!("in the correction of `{}`", row.replaces))?;
    }
    for row in FromStandard::rows(rows(&table, "from_standard")?)? {
        row.apply(data, standard)
            .with_context(|| format!("in the correction building `{}`", row.describe()))?;
    }
    for row in elements(&table)? {
        add_element(data, standard, &row)
            .with_context(|| format!("in the correction adding `{}`", row.type_name))?;
    }
    for row in choice_members(&table)? {
        add_choice_members(data, &row)
            .with_context(|| format!("in the correction beside `{}`", row.beside))?;
    }
    for row in alternatives(&table)? {
        add_alternative(data, &row)
            .with_context(|| format!("in the correction adding `{}`", row.type_name))?;
    }
    for row in standard_names(&table)? {
        rename_type(data, &row)
            .with_context(|| format!("in the correction of `{}`", row.type_name))?;
    }
    for row in optionals(&table)? {
        make_optional(data, &row)
            .with_context(|| format!("in the correction of `{}`", row.type_name))?;
    }
    for row in required_parts(&table)? {
        require_part(data, &row)
            .with_context(|| format!("in the correction of `{}` of `{}`", row.child, row.part))?;
    }
    for row in any_orders(&table)? {
        free_order(data, &row)
            .with_context(|| format!("in the correction of `{}`", row.type_name))?;
    }
    for row in twins(&table)? {
        add_twins(data, standard, &row)
            .with_context(|| format!("in the correction of `{}`", row.parent))?;
    }
    Ok(())
}

/// Add to `data` what the Transitional schemas `standard` require and the data does not check,
/// keeping what the table's rows keep.
pub(super) fn apply_requirements(
    data: &mut SdkData,
    text: &str,
    standard: &SchemaSet,
) -> Result<()> {
    let table: toml::Table = text
        .parse()
        .context("the table of corrections is not TOML")?;
    let kept = Kept {
        free: any_orders(&table)?
            .into_iter()
            .map(|row| row.type_name)
            .collect(),
        optional: optionals(&table)?
            .into_iter()
            .map(|row| (row.type_name, row.attribute))
            .collect(),
        undeclared: pairs(&table, "undeclared_required", "attribute")?,
        undeclared_children: pairs(&table, "undeclared_child", "element")?,
    };
    require(data, standard, &kept)
}

fn known<'data>(data: &'data SdkData, name: &str) -> Result<&'data DataType> {
    data.types
        .get(name)
        .with_context(|| format!("the data has no `{name}`"))
}

fn retype_attribute(data: &mut SdkData, row: &AttributeType) -> Result<()> {
    let type_name = match &row.class {
        Class::Enumeration(name) => {
            let (prefix, _) = name
                .split_once(':')
                .with_context(|| format!("`{name}` has no `:`"))?;
            let enumeration = data
                .enumerations
                .get(name)
                .with_context(|| format!("the data has no enumeration `{name}`"))?;
            let namespace = data
                .typed_namespaces
                .get(prefix)
                .with_context(|| format!("the data has no typed namespace `{prefix}`"))?;
            format!("EnumValue<{namespace}.{}>", enumeration.name)
        }
        Class::String => "StringValue".to_owned(),
    };
    let data_type = data
        .types
        .get_mut(&row.type_name)
        .with_context(|| format!("the data has no `{}`", row.type_name))?;
    let attribute = data_type
        .attributes
        .iter_mut()
        .find(|attribute| attribute.qname == row.attribute)
        .with_context(|| format!("the type has no attribute `{}`", row.attribute))?;
    attribute.type_name = type_name;
    Ok(())
}

/// Make the attribute a string whose one number check, which keeps reading a whole number, and a
/// check of the standard's pattern are the two members of a union.
fn unite_attribute(data: &mut SdkData, standard: &SchemaSet, row: &AttributeUnion) -> Result<()> {
    const UNION: Option<u8> = Some(0);
    let text = pattern(data, standard, &row.pattern_of)?;
    let attribute = data
        .types
        .get_mut(&row.type_name)
        .with_context(|| format!("the data has no `{}`", row.type_name))?
        .attributes
        .iter_mut()
        .find(|attribute| attribute.qname == row.attribute)
        .with_context(|| format!("the type has no attribute `{}`", row.attribute))?;
    if attribute.type_name != "Int32Value" {
        bail!(
            "the attribute is a `{}`, not an `Int32Value`",
            attribute.type_name
        );
    }
    let mut checks = attribute
        .validators
        .iter_mut()
        .filter(|validator| validator.name != "RequiredValidator");
    let (Some(number), None) = (checks.next(), checks.next()) else {
        bail!("the attribute has not exactly one check of its value");
    };
    if number.name != "NumberValidator" {
        bail!(
            "the attribute's check is a `{}`, not a `NumberValidator`",
            number.name
        );
    }
    number.type_name = Some("xsd:int".to_owned());
    number.union_id = UNION;
    attribute.validators.push(Validator {
        arguments: vec![("String".to_owned(), Some("Pattern".to_owned()), text)],
        is_initial_version: true,
        is_list: false,
        name: "StringValidator".to_owned(),
        type_name: None,
        union_id: UNION,
        version: None,
    });
    "StringValue".clone_into(&mut attribute.type_name);
    Ok(())
}

/// Give the leaf, in place of its text, a required `val` of the simple type's value class, whose
/// own check is the one the text had.
fn move_text_to_val(
    data: &mut SdkData,
    simple_types: &BTreeMap<String, String>,
    row: &LeafToVal,
) -> Result<()> {
    const VAL: &str = ":val";
    let class = simple_types
        .get(&row.simple_type)
        .with_context(|| format!("no simple type is `{}`", row.simple_type))?;
    let data_type = data
        .types
        .get_mut(&row.type_name)
        .with_context(|| format!("the data has no `{}`", row.type_name))?;
    if !data_type.is_leaf_text {
        bail!("the type holds no text");
    }
    if data_type
        .attributes
        .iter()
        .any(|attribute| attribute.qname == VAL)
    {
        bail!("the type already declares `{VAL}`");
    }
    let [check] = data_type.validators.as_slice() else {
        bail!("the type has not exactly one check of its text");
    };
    if check.name != "NumberValidator"
        || !check.arguments.is_empty()
        || check.type_name.as_ref() != Some(&row.simple_type)
    {
        bail!(
            "the check of the type's text is not a plain number check of `{}`",
            row.simple_type
        );
    }
    data_type.attributes.push(DataAttribute {
        property_name: String::new(),
        qname: VAL.to_owned(),
        type_name: class.clone(),
        validators: vec![Validator {
            arguments: Vec::new(),
            is_initial_version: false,
            is_list: false,
            name: "RequiredValidator".to_owned(),
            type_name: None,
            union_id: None,
            version: None,
        }],
        version: data_type.version,
    });
    data_type.is_leaf_text = false;
    data_type.validators.clear();
    Ok(())
}

fn declare_attribute(data: &mut SdkData, row: &DeclaredAttribute) -> Result<()> {
    let mut declared = known(data, &row.like_type)?
        .attributes
        .iter()
        .find(|attribute| attribute.qname == row.like_attribute)
        .with_context(|| {
            format!(
                "`{}` has no attribute `{}`",
                row.like_type, row.like_attribute
            )
        })?
        .clone();
    declared.property_name.clear();
    declared.qname.clone_from(&row.attribute);
    for type_name in &row.types {
        let data_type = data
            .types
            .get_mut(type_name)
            .with_context(|| format!("the data has no `{type_name}`"))?;
        if data_type
            .attributes
            .iter()
            .any(|attribute| attribute.qname == row.attribute)
        {
            bail!("`{type_name}` already declares `{}`", row.attribute);
        }
        data_type.attributes.push(declared.clone());
    }
    Ok(())
}

fn add_values(data: &mut SdkData, row: &EnumerationValues) -> Result<()> {
    let enumeration = data
        .enumerations
        .get_mut(&row.enumeration)
        .with_context(|| format!("the data has no enumeration `{}`", row.enumeration))?;
    for value in &row.add {
        if enumeration.facets.iter().any(|facet| facet.value == *value) {
            bail!("`{}` already has the value `{value}`", row.enumeration);
        }
        enumeration.facets.push(Facet {
            value: value.clone(),
            version: None,
        });
    }
    Ok(())
}

fn rebase(data: &mut SdkData, row: &BaseType) -> Result<()> {
    let like = known(data, &row.like)?;
    let mut attributes = Vec::new();
    if like.is_derived
        && let Some((schema_type, _)) = row.like.split_once('/')
        && let Some(base) = data.types.get(&format!("{schema_type}/"))
    {
        attributes.extend(base.attributes.iter().cloned());
    }
    attributes.extend(like.attributes.iter().cloned());
    let data_type = data
        .types
        .get_mut(&row.type_name)
        .with_context(|| format!("the data has no `{}`", row.type_name))?;
    data_type.attributes = attributes;
    data_type.is_derived = false;
    Ok(())
}

fn replace_attribute(data: &mut SdkData, row: &Attribute) -> Result<()> {
    let data_type = data
        .types
        .get_mut(&row.type_name)
        .with_context(|| format!("the data has no `{}`", row.type_name))?;
    let attribute = data_type
        .attributes
        .iter_mut()
        .find(|attribute| attribute.qname == row.replaces)
        .with_context(|| format!("the type has no attribute `{}`", row.replaces))?;
    attribute.qname.clone_from(&row.qname);
    Ok(())
}

fn replace_extension(data: &mut SdkData, row: &Extension) -> Result<()> {
    let template = known(data, &row.attributes_of)?;
    let attributes = template.attributes.clone();
    let mut items = Vec::new();
    for child in &row.children {
        known(data, child)?;
        items.push(DataParticle {
            initial_version: None,
            items: Vec::new(),
            kind: None,
            name: Some(child.clone()),
            namespace: None,
            occurs: Vec::new(),
            require_filter: false,
        });
    }
    if data.types.contains_key(&row.type_name) {
        bail!("the data already has `{}`", row.type_name);
    }
    if data.types.remove(&row.replaces).is_none() {
        bail!("the data has no `{}`", row.replaces);
    }
    let list = data
        .types
        .get_mut(&row.list)
        .with_context(|| format!("the data has no `{}`", row.list))?;
    let renamed = rename(list, &row.replaces, &row.type_name);
    if !renamed {
        bail!("`{}` does not hold `{}`", row.list, row.replaces);
    }
    data.types.insert(
        row.type_name.clone(),
        DataType {
            attributes,
            children: row.children.clone(),
            is_derived: false,
            is_leaf_text: false,
            name: row.type_name.clone(),
            particle: Some(DataParticle {
                initial_version: None,
                items,
                kind: Some("Choice".to_owned()),
                name: None,
                namespace: None,
                occurs: Vec::new(),
                require_filter: false,
            }),
            validators: Vec::new(),
            version: None,
        },
    );
    Ok(())
}

fn add_element(data: &mut SdkData, standard: &SchemaSet, row: &Element) -> Result<()> {
    if let Some(like) = &row.like {
        if data.types.contains_key(&row.type_name) {
            bail!("the data already has `{}`", row.type_name);
        }
        let mut built = known(data, like)?.clone();
        built.name.clone_from(&row.type_name);
        data.types.insert(row.type_name.clone(), built);
    } else {
        known(data, &row.type_name)?;
    }
    for parent in &row.parents {
        place(
            data,
            standard,
            parent,
            row.standard.as_deref(),
            slice::from_ref(&row.type_name),
            (0, Some(1)),
        )
        .with_context(|| format!("in `{parent}`"))?;
    }
    Ok(())
}

fn add_choice_members(data: &mut SdkData, row: &ChoiceMember) -> Result<()> {
    for name in &row.types {
        known(data, name)?;
    }
    for parent in &row.parents {
        let particle = data
            .types
            .get_mut(parent)
            .and_then(|parent_type| parent_type.particle.as_mut())
            .with_context(|| format!("the data has no content model for `{parent}`"))?;
        for name in &row.types {
            if holds(particle, name) {
                bail!("`{parent}` already holds `{name}`");
            }
            if insert_before(particle, &row.beside, name) != 1 {
                bail!(
                    "`{parent}` has not exactly one choice holding `{}`",
                    row.beside
                );
            }
        }
    }
    Ok(())
}

fn add_alternative(data: &mut SdkData, row: &Alternative) -> Result<()> {
    if data.types.contains_key(&row.type_name) {
        bail!("the data already has `{}`", row.type_name);
    }
    let mut built = known(data, &row.like)?.clone();
    built.name.clone_from(&row.type_name);
    let parent = data
        .types
        .get_mut(&row.parent)
        .with_context(|| format!("the data has no `{}`", row.parent))?;
    let placed = parent
        .particle
        .as_mut()
        .is_some_and(|particle| make_choice(particle, &row.beside, &row.type_name));
    if !placed {
        bail!("`{}` does not hold `{}`", row.parent, row.beside);
    }
    parent.children.push(row.type_name.clone());
    data.types.insert(row.type_name.clone(), built);
    Ok(())
}

fn add_twins(data: &mut SdkData, standard: &SchemaSet, row: &Twin) -> Result<()> {
    let twin_name = |name: &str| -> String {
        let Some((schema_type, element)) = name.split_once('/') else {
            return name.to_owned();
        };
        let swap = |qualified: &str| match qualified.split_once(':') {
            Some((prefix, local)) if row.from.iter().any(|from| from == prefix) => {
                format!("{}:{local}", row.prefix)
            }
            Some(_) | None => qualified.to_owned(),
        };
        format!("{}/{}", swap(schema_type), swap(element))
    };
    let mut queue: Vec<String> = row.roots.clone();
    let mut seen = Vec::new();
    while let Some(name) = queue.pop() {
        if seen.contains(&name) {
            continue;
        }
        let renamed = twin_name(&name);
        let mut twin = known(data, &name)?.clone();
        let names = data.aliases.entry(renamed.clone()).or_default();
        add_name(&mut names.element, element_of(&name));
        for child in &twin.children {
            let child_twin = twin_name(child);
            if child_twin != *child {
                queue.push(child.clone());
                let under = names
                    .children
                    .entry(element_of(&child_twin).to_owned())
                    .or_default();
                add_name(under, element_of(child));
            }
        }
        twin.name.clone_from(&renamed);
        twin.children = twin.children.iter().map(|child| twin_name(child)).collect();
        if let Some(particle) = &mut twin.particle {
            rename_items(particle, &twin_name);
        }
        seen.push(name);
        data.types.entry(renamed).or_insert(twin);
    }
    for names in &row.also {
        add_also(data, standard, &seen, &twin_name, names)?;
    }
    let parent = data
        .types
        .get_mut(&row.parent)
        .with_context(|| format!("the data has no `{}`", row.parent))?;
    for root in &row.roots {
        parent.children.push(twin_name(root));
    }
    Ok(())
}

/// Record a row of a twin's `also`: under the twin of `type`, a type the row twinned, its child
/// `child`, which the standard declares there, is also written as each of `names`, the elements
/// of children the twin has.
fn add_also(
    data: &mut SdkData,
    standard: &SchemaSet,
    twinned: &[String],
    twin_name: &impl Fn(&str) -> String,
    row: &[String],
) -> Result<()> {
    let [type_name, child, names @ ..] = row else {
        bail!("an item of `also` names fewer than a type, a child and a name");
    };
    if !twinned.contains(type_name) {
        bail!("the row twins no `{type_name}`");
    }
    let twin = twin_name(type_name);
    let schema_type = twin
        .split_once('/')
        .map_or(twin.as_str(), |(schema_type, _)| schema_type);
    if !declares(data, standard, schema_type, child)? {
        bail!("the standard declares no `{child}` in `{schema_type}`");
    }
    let held = &known(data, &twin)?.children;
    for name in names {
        if !held.iter().any(|found| element_of(found) == name) {
            bail!("`{twin}` has no child `{name}`");
        }
    }
    let under = data
        .aliases
        .entry(twin)
        .or_default()
        .children
        .entry(child.clone())
        .or_default();
    for name in names {
        add_name(under, name);
    }
    Ok(())
}

/// `name` at the end of `names`, unless it is there.
fn add_name(names: &mut Vec<String>, name: &str) {
    if !names.iter().any(|found| found == name) {
        names.push(name.to_owned());
    }
}

fn rename_items(particle: &mut DataParticle, twin_name: &impl Fn(&str) -> String) {
    if let Some(name) = &particle.name {
        particle.name = Some(twin_name(name));
    }
    for item in &mut particle.items {
        rename_items(item, twin_name);
    }
}

/// Move every element of the type's content model into one choice that repeats.
fn free_order(data: &mut SdkData, row: &AnyOrder) -> Result<()> {
    let data_type = data
        .types
        .get_mut(&row.type_name)
        .with_context(|| format!("the data has no `{}`", row.type_name))?;
    let particle = data_type
        .particle
        .as_ref()
        .with_context(|| format!("`{}` has no content model", row.type_name))?;
    let mut leaves = Vec::new();
    collect_leaves(particle, None, &mut leaves);
    let named = |names: &[String]| -> Result<Vec<DataParticle>> {
        names
            .iter()
            .map(|name| {
                leaves
                    .iter()
                    .find(|leaf| leaf.name.as_deref() == Some(name.as_str()))
                    .cloned()
                    .with_context(|| format!("the type does not hold `{name}`"))
            })
            .collect()
    };
    let mut items = named(&row.before)?;
    let after = named(&row.after)?;
    let free: Vec<DataParticle> = leaves
        .iter()
        .filter(|leaf| {
            let name = leaf.name.as_deref().unwrap_or_default();
            !row.before.iter().chain(&row.after).any(|kept| kept == name)
        })
        .cloned()
        .map(|mut leaf| {
            leaf.occurs.clear();
            leaf
        })
        .collect();
    items.push(DataParticle {
        initial_version: None,
        items: free,
        kind: Some("Choice".to_owned()),
        name: None,
        namespace: None,
        occurs: vec![Occurs {
            include_version: false,
            max: 0,
            min: 0,
            version: None,
        }],
        require_filter: false,
    });
    items.extend(after);
    data_type.particle = Some(DataParticle {
        initial_version: None,
        items,
        kind: Some("Sequence".to_owned()),
        name: None,
        namespace: None,
        occurs: Vec::new(),
        require_filter: false,
    });
    Ok(())
}

/// The element items under `particle`, each with the first version its groups name.
fn collect_leaves(
    particle: &DataParticle,
    inherited: Option<DataVersion>,
    leaves: &mut Vec<DataParticle>,
) {
    let version = particle.initial_version.or(inherited);
    if particle.name.is_some() {
        let mut leaf = particle.clone();
        leaf.initial_version = version;
        leaves.push(leaf);
    }
    for item in &particle.items {
        collect_leaves(item, version, leaves);
    }
}

fn make_optional(data: &mut SdkData, row: &Optional) -> Result<()> {
    let attribute = data
        .types
        .get_mut(&row.type_name)
        .with_context(|| format!("the data has no `{}`", row.type_name))?
        .attributes
        .iter_mut()
        .find(|attribute| attribute.qname == row.attribute)
        .with_context(|| format!("the type has no attribute `{}`", row.attribute))?;
    let before = attribute.validators.len();
    attribute
        .validators
        .retain(|validator| validator.name != "RequiredValidator");
    if attribute.validators.len() == before {
        bail!("`{}` is not required", row.attribute);
    }
    Ok(())
}

fn require_part(data: &mut SdkData, row: &RequiredPart) -> Result<()> {
    let child = data
        .parts
        .iter_mut()
        .find(|part| part.name == row.part)
        .with_context(|| format!("the data has no part `{}`", row.part))?
        .children
        .iter_mut()
        .find(|child| child.name == row.child)
        .with_context(|| format!("the part has no child `{}`", row.child))?;
    if child.required {
        bail!("`{}` is already required", row.child);
    }
    child.required = true;
    Ok(())
}

fn rename_type(data: &mut SdkData, row: &StandardName) -> Result<()> {
    if data.types.contains_key(&row.name) {
        bail!("the data already has `{}`", row.name);
    }
    let mut moved = data
        .types
        .remove(&row.type_name)
        .with_context(|| format!("the data has no `{}`", row.type_name))?;
    if moved.is_derived
        && let Some((schema_type, _)) = row.type_name.split_once('/')
    {
        let base = known(data, &format!("{schema_type}/"))?.attributes.clone();
        moved.attributes.splice(0..0, base);
        moved.is_derived = false;
    }
    moved.name.clone_from(&row.name);
    for parent in &row.parents {
        let parent_type = data
            .types
            .get_mut(parent)
            .with_context(|| format!("the data has no `{parent}`"))?;
        if !rename(parent_type, &row.type_name, &row.name) {
            bail!("`{parent}` does not hold `{}`", row.type_name);
        }
    }
    data.types.insert(row.name.clone(), moved);
    Ok(())
}

/// Replace the first element item named `beside` with a choice of it and
/// `alternative`, the choice taking the item's occurrences.
fn make_choice(particle: &mut DataParticle, beside: &str, alternative: &str) -> bool {
    let Some(position) = particle
        .items
        .iter()
        .position(|item| item.name.as_deref() == Some(beside))
    else {
        return particle
            .items
            .iter_mut()
            .any(|item| make_choice(item, beside, alternative));
    };
    let item = &mut particle.items[position];
    let mut first = item.clone();
    first.occurs.clear();
    let second = DataParticle {
        initial_version: item.initial_version,
        items: Vec::new(),
        kind: None,
        name: Some(alternative.to_owned()),
        namespace: None,
        occurs: Vec::new(),
        require_filter: false,
    };
    *item = DataParticle {
        initial_version: None,
        items: vec![first, second],
        kind: Some("Choice".to_owned()),
        name: None,
        namespace: None,
        occurs: mem::take(&mut item.occurs),
        require_filter: false,
    };
    true
}

fn choice_members(table: &toml::Table) -> Result<Vec<ChoiceMember>> {
    rows(table, "choice_member")?
        .into_iter()
        .map(|row| {
            Ok(ChoiceMember {
                beside: text_field(row, "beside")?,
                parents: texts(row, "parents")?,
                types: texts(row, "types")?,
            })
        })
        .collect()
}

fn alternatives(table: &toml::Table) -> Result<Vec<Alternative>> {
    rows(table, "alternative")?
        .into_iter()
        .map(|row| {
            Ok(Alternative {
                beside: text_field(row, "beside")?,
                like: text_field(row, "like")?,
                parent: text_field(row, "parent")?,
                type_name: text_field(row, "type")?,
            })
        })
        .collect()
}

fn any_orders(table: &toml::Table) -> Result<Vec<AnyOrder>> {
    rows(table, "any_order")?
        .into_iter()
        .map(|row| {
            Ok(AnyOrder {
                after: optional_texts(row, "after")?,
                before: optional_texts(row, "before")?,
                type_name: text_field(row, "type")?,
            })
        })
        .collect()
}

fn optional_texts(row: &toml::Table, name: &str) -> Result<Vec<String>> {
    if row.contains_key(name) {
        texts(row, name)
    } else {
        Ok(Vec::new())
    }
}

fn twins(table: &toml::Table) -> Result<Vec<Twin>> {
    rows(table, "twin")?
        .into_iter()
        .map(|row| {
            let also = match row.get("also") {
                None => Vec::new(),
                Some(value) => value
                    .as_array()
                    .context("`also` of a `twin` row is not a list")?
                    .iter()
                    .map(|item| {
                        let names: Vec<String> = item
                            .as_array()
                            .context("an item of `also` is not a list")?
                            .iter()
                            .map(|name| {
                                name.as_str()
                                    .map(str::to_owned)
                                    .context("a name of `also` is not text")
                            })
                            .collect::<Result<_>>()?;
                        if names.len() < 3 {
                            bail!("an item of `also` names fewer than a type, a child and a name");
                        }
                        Ok(names)
                    })
                    .collect::<Result<_>>()?,
            };
            Ok(Twin {
                also,
                from: texts(row, "from")?,
                parent: text_field(row, "parent")?,
                prefix: text_field(row, "prefix")?,
                roots: texts(row, "roots")?,
            })
        })
        .collect()
}

fn leaves_to_val(table: &toml::Table) -> Result<Vec<LeafToVal>> {
    rows(table, "leaf_to_val")?
        .into_iter()
        .map(|row| {
            Ok(LeafToVal {
                simple_type: text_field(row, "simple_type")?,
                type_name: text_field(row, "type")?,
            })
        })
        .collect()
}

fn optionals(table: &toml::Table) -> Result<Vec<Optional>> {
    rows(table, "optional")?
        .into_iter()
        .map(|row| {
            Ok(Optional {
                attribute: text_field(row, "attribute")?,
                type_name: text_field(row, "type")?,
            })
        })
        .collect()
}

/// The part and the child of each `[[required_part]]` row.
fn required_parts(table: &toml::Table) -> Result<Vec<RequiredPart>> {
    rows(table, "required_part")?
        .into_iter()
        .map(|row| {
            Ok(RequiredPart {
                child: text_field(row, "child")?,
                part: text_field(row, "part")?,
            })
        })
        .collect()
}

/// The `type` and the field `second` of each row of the kind `name`.
fn pairs(table: &toml::Table, name: &str, second: &str) -> Result<Vec<(String, String)>> {
    rows(table, name)?
        .into_iter()
        .map(|row| Ok((text_field(row, "type")?, text_field(row, second)?)))
        .collect()
}

fn standard_names(table: &toml::Table) -> Result<Vec<StandardName>> {
    rows(table, "standard_name")?
        .into_iter()
        .map(|row| {
            Ok(StandardName {
                name: text_field(row, "name")?,
                parents: texts(row, "parents")?,
                type_name: text_field(row, "type")?,
            })
        })
        .collect()
}

fn elements(table: &toml::Table) -> Result<Vec<Element>> {
    rows(table, "element")?
        .into_iter()
        .map(|row| {
            let parents = texts(row, "parents")?;
            if parents.is_empty() {
                bail!("an `element` row has no parents");
            }
            Ok(Element {
                like: optional_text_field(row, "like")?,
                parents,
                standard: optional_text_field(row, "standard")?,
                type_name: text_field(row, "type")?,
            })
        })
        .collect()
}

fn attribute_types(table: &toml::Table) -> Result<Vec<AttributeType>> {
    rows(table, "attribute_type")?
        .into_iter()
        .map(|row| {
            let class = match (row.get("enumeration"), row.get("string")) {
                (Some(_), None) => Class::Enumeration(text_field(row, "enumeration")?),
                (None, Some(toml::Value::Boolean(true))) => Class::String,
                _ => bail!("an `attribute_type` row has not exactly one of `enumeration` and `string = true`"),
            };
            Ok(AttributeType {
                attribute: text_field(row, "attribute")?,
                class,
                type_name: text_field(row, "type")?,
            })
        })
        .collect()
}

fn attribute_unions(table: &toml::Table) -> Result<Vec<AttributeUnion>> {
    rows(table, "attribute_union")?
        .into_iter()
        .map(|row| {
            Ok(AttributeUnion {
                attribute: text_field(row, "attribute")?,
                pattern_of: text_field(row, "pattern_of")?,
                type_name: text_field(row, "type")?,
            })
        })
        .collect()
}

fn declared_attributes(table: &toml::Table) -> Result<Vec<DeclaredAttribute>> {
    rows(table, "declared_attribute")?
        .into_iter()
        .map(|row| {
            let Ok([like_type, like_attribute]) = <[String; 2]>::try_from(texts(row, "as")?) else {
                bail!("`as` of a `declared_attribute` row is not a type and an attribute");
            };
            Ok(DeclaredAttribute {
                attribute: text_field(row, "attribute")?,
                like_attribute,
                like_type,
                types: texts(row, "types")?,
            })
        })
        .collect()
}

fn base_types(table: &toml::Table) -> Result<Vec<BaseType>> {
    rows(table, "base_type")?
        .into_iter()
        .map(|row| {
            Ok(BaseType {
                like: text_field(row, "like")?,
                type_name: text_field(row, "type")?,
            })
        })
        .collect()
}

fn enumeration_values(table: &toml::Table) -> Result<Vec<EnumerationValues>> {
    rows(table, "enumeration_values")?
        .into_iter()
        .map(|row| {
            Ok(EnumerationValues {
                add: texts(row, "add")?,
                enumeration: text_field(row, "enumeration")?,
            })
        })
        .collect()
}

fn texts(row: &toml::Table, name: &str) -> Result<Vec<String>> {
    row.get(name)
        .and_then(toml::Value::as_array)
        .with_context(|| format!("a row has no list `{name}`"))?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .with_context(|| format!("an item of `{name}` is not text"))
        })
        .collect()
}

fn attributes(table: &toml::Table) -> Result<Vec<Attribute>> {
    rows(table, "attribute")?
        .into_iter()
        .map(|row| {
            Ok(Attribute {
                qname: text_field(row, "qname")?,
                replaces: text_field(row, "replaces")?,
                type_name: text_field(row, "type")?,
            })
        })
        .collect()
}

fn rows<'table>(table: &'table toml::Table, name: &str) -> Result<Vec<&'table toml::Table>> {
    let Some(rows) = table.get(name) else {
        return Ok(Vec::new());
    };
    rows.as_array()
        .with_context(|| format!("`{name}` is not an array of tables"))?
        .iter()
        .map(|row| {
            row.as_table()
                .with_context(|| format!("a `{name}` row is not a table"))
        })
        .collect()
}

fn text_field(row: &toml::Table, name: &str) -> Result<String> {
    row.get(name)
        .and_then(toml::Value::as_str)
        .map(str::to_owned)
        .with_context(|| format!("a row has no text `{name}`"))
}

fn optional_text_field(row: &toml::Table, name: &str) -> Result<Option<String>> {
    row.get(name)
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .with_context(|| format!("`{name}` of a row is not text"))
        })
        .transpose()
}

fn extensions(table: &toml::Table) -> Result<Vec<Extension>> {
    rows(table, "extension")?
        .into_iter()
        .map(|row| {
            let children = row
                .get("children")
                .and_then(toml::Value::as_array)
                .context("an `extension` row has no list `children`")?
                .iter()
                .map(|child| {
                    child
                        .as_str()
                        .map(str::to_owned)
                        .context("a child of an `extension` row is not text")
                })
                .collect::<Result<_>>()?;
            Ok(Extension {
                attributes_of: text_field(row, "attributes_of")?,
                children,
                list: text_field(row, "list")?,
                replaces: text_field(row, "replaces")?,
                type_name: text_field(row, "type")?,
            })
        })
        .collect()
}

/// Point the list's child and particle item named `from` at `to`, for every
/// version; `false` when the list holds no `from`.
fn rename(list: &mut DataType, from: &str, to: &str) -> bool {
    fn particle_items(particle: &mut DataParticle, from: &str, to: &str) -> bool {
        let mut found = particle.name.as_deref() == Some(from);
        if found {
            particle.name = Some(to.to_owned());
            particle.initial_version = None;
        }
        for item in &mut particle.items {
            found |= particle_items(item, from, to);
        }
        found
    }
    let mut found = false;
    for child in &mut list.children {
        if child == from {
            to.clone_into(child);
            found = true;
        }
    }
    if let Some(particle) = &mut list.particle {
        found |= particle_items(particle, from, to);
    }
    found
}
