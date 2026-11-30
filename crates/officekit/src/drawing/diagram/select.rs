//! The data points a chain of axes chooses from a point of a diagram's data, and the functions a
//! layout definition's `dgm:if` tests over them (ECMA-376 Part 1, sections 21.4.2.14, 21.4.2.15,
//! 21.4.2.21, 21.4.6, 21.4.7.6, 21.4.7.27 and 21.4.7.31 to 21.4.7.34).
//!
//! The standard gives most axes, point types and functions one sentence. A rule it leaves open is
//! marked either as what files saved by Office show, or as officekit's own where no such file
//! settles it.

#[cfg(test)]
mod tests;

use super::{Kind, Tree};
use core::cmp::Ordering;
use core::iter;
use officekit_markup::diagram::{
    AnimationLevelStringDefinition, AnimationLevelStringDefinitionMember, AxisType, AxisTypeList,
    AxisTypeMember, BooleanList, DataPointType, DataPointTypeMember, DiagramDirectionDefinition,
    DiagramDirectionDefinitionMember, DiagramDirectionWith, DiagreamLayoutNodeTypeList,
    ForEachWith, FunctionArgumentMember, FunctionOperatorMember, FunctionTypeMember,
    HierarchyBranchStyleDefinition, HierarchyBranchStyleDefinitionMember, IfWith, IntegerList,
    LevelAnimationWith, MaximumChildrenWith, NumberOfNodesDefinition, OneByOneAnimationStringWith,
    OneByOneAnimationValueDefinition, OneByOneAnimationValueDefinitionMember,
    OrganizationChartBranchStyleWith, PointWith, PreferredNumberOfChildrenWith,
    PresentationLayoutVariablesWith, PresentationOfWith, ResizeHandle, ResizeHandleMember,
    ShapeResizeStyleWith, ShowInsertNodeWith, ShowOrganizationChartUserInterfaceWith,
    UnsignedIntegerList, VariableListWith, VariableTypeMember,
};
use officekit_markup::{Spelling as _, UserData};
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::values::parse;

const START: i32 = 1;
const COUNT: u32 = 0;
const STEP: i32 = 1;
const HIDE: bool = true;

/// A chain of axes: the attributes a `dgm:forEach`, a `dgm:presOf` and a `dgm:if` share
/// (`AG_IteratorAttributes`, ECMA-376 Part 1, section 21.4.2.14), one entry of each list for each
/// link of the chain.
///
/// The builders give every list one length, that of the longest list the element states. The
/// standard does not state how a shorter list is filled; it is what files saved by Office show: a
/// shorter list repeats its last entry. A selector of no links chooses nothing.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct Selector {
    /// The axis of each link, `axis`.
    pub axes: Vec<AxisTypeMember>,
    /// The most points each link takes, `cnt`; 0 takes every one.
    pub counts: Vec<u32>,
    /// Whether each link leaves out the last sibling transition, `hideLastTrans`.
    pub hide_last_transitions: Vec<bool>,
    /// The point type each link keeps, `ptType`.
    pub point_types: Vec<DataPointTypeMember>,
    /// The place each link starts from, `st`.
    pub starts: Vec<i32>,
    /// The step each link moves by, `step`.
    pub steps: Vec<i32>,
}

impl Selector {
    /// The chain of a `dgm:forEach`. Its `ref` is not followed: the caller builds the selector of
    /// the loop `ref` names.
    ///
    /// An attribute the element leaves out is the default Annex A gives it in
    /// `AG_IteratorAttributes`: `axis` `default="none"`, `ptType` `default="all"`,
    /// `hideLastTrans` `default="true"`, `st` `default="1"`, `cnt` `default="0"` and `step`
    /// `default="1"`; section 21.4.2.14 states none. An item that is no value of its type, and a
    /// list of no items, read as that default.
    #[must_use = "this only builds the value"]
    pub fn of_for_each<X>(for_each: &ForEachWith<X>) -> Self
    where
        X: UserData,
    {
        Self::of_lists(
            for_each.axis.as_ref(),
            for_each.pt_type.as_ref(),
            for_each.st.as_ref(),
            for_each.cnt.as_ref(),
            for_each.step.as_ref(),
            for_each.hide_last_trans.as_ref(),
        )
    }

    /// The chain of a `dgm:if`, with the defaults of [`Selector::of_for_each`].
    #[must_use = "this only builds the value"]
    pub fn of_if<X>(test: &IfWith<X>) -> Self
    where
        X: UserData,
    {
        Self::of_lists(
            test.axis.as_ref(),
            test.pt_type.as_ref(),
            test.st.as_ref(),
            test.cnt.as_ref(),
            test.step.as_ref(),
            test.hide_last_trans.as_ref(),
        )
    }

    fn of_lists(
        axis: Option<&AxisTypeList>,
        point_type: Option<&DiagreamLayoutNodeTypeList>,
        start: Option<&IntegerList>,
        count: Option<&UnsignedIntegerList>,
        step: Option<&IntegerList>,
        hide: Option<&BooleanList>,
    ) -> Self {
        let mut selector = Self {
            axes: items(
                axis.map(AsRef::as_ref),
                AxisType::value_of,
                AxisTypeMember::None,
            ),
            counts: items(count.map(AsRef::as_ref), |item| item.parse().ok(), COUNT),
            hide_last_transitions: items(hide.map(AsRef::as_ref), officekit_markup::boolean, HIDE),
            point_types: items(
                point_type.map(AsRef::as_ref),
                DataPointType::value_of,
                DataPointTypeMember::All,
            ),
            starts: items(start.map(AsRef::as_ref), |item| item.parse().ok(), START),
            steps: items(step.map(AsRef::as_ref), |item| item.parse().ok(), STEP),
        };
        let links = [
            selector.axes.len(),
            selector.counts.len(),
            selector.hide_last_transitions.len(),
            selector.point_types.len(),
            selector.starts.len(),
            selector.steps.len(),
        ]
        .into_iter()
        .max()
        .unwrap_or(1);
        fill(&mut selector.axes, links);
        fill(&mut selector.counts, links);
        fill(&mut selector.hide_last_transitions, links);
        fill(&mut selector.point_types, links);
        fill(&mut selector.starts, links);
        fill(&mut selector.steps, links);
        selector
    }

    /// The chain of a `dgm:presOf`, with the defaults of [`Selector::of_for_each`].
    #[must_use = "this only builds the value"]
    pub fn of_presentation_of<X>(presentation_of: &PresentationOfWith<X>) -> Self
    where
        X: UserData,
    {
        Self::of_lists(
            presentation_of.axis.as_ref(),
            presentation_of.pt_type.as_ref(),
            presentation_of.st.as_ref(),
            presentation_of.cnt.as_ref(),
            presentation_of.step.as_ref(),
            presentation_of.hide_last_trans.as_ref(),
        )
    }
}

/// What a function of a `dgm:if` gives, and what a variable holds (`ST_FunctionValue`, ECMA-376
/// Part 1, section 21.4.7.34).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Value {
    /// An animation by level, `ST_AnimLvlStr`: the variable `animLvl`.
    AnimationLevel(AnimationLevelStringDefinitionMember),
    /// A one-by-one animation, `ST_AnimOneStr`: the variable `animOne`.
    AnimationOne(OneByOneAnimationValueDefinitionMember),
    /// An organization chart branch's style, `ST_HierBranchStyle`: the variable `hierBranch`.
    BranchStyle(HierarchyBranchStyleDefinitionMember),
    /// A direction, `ST_Direction`: the variable `dir`.
    Direction(DiagramDirectionDefinitionMember),
    /// No value: the test names a function or a variable the schema does not list, or the
    /// variable `none`, or its current point is outside the tree. No comparison holds for it.
    Nothing,
    /// A number, `xsd:int`: what every function but `var` gives, and the variables `chMax` and
    /// `chPref`.
    Number(i64),
    /// A resize style, `ST_ResizeHandlesStr`: the variable `resizeHandles`.
    ResizeHandles(ResizeHandleMember),
    /// A truth value, `xsd:boolean`: the variables `orgChart` and `bulEnabled`.
    Truth(bool),
}

/// Where the walk of a layout definition stands when it tests a `dgm:if`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Context {
    /// The number of points the loop the walk is in chose; `None` outside a loop.
    pub count: Option<usize>,
    /// The current point, an index of the tree.
    pub point: usize,
    /// The current point's place, from 1, among the points the loop chose; `None` outside a
    /// loop.
    pub position: Option<usize>,
}

impl Context {
    /// The walk at `point`, outside a loop.
    #[must_use = "this only builds the value"]
    pub const fn at(point: usize) -> Self {
        Self {
            count: None,
            point,
            position: None,
        }
    }

    /// The walk at `point`, the `position`-th, from 1, of the `count` points a loop chose.
    #[must_use = "this only builds the value"]
    pub const fn in_loop(point: usize, position: usize, count: usize) -> Self {
        Self {
            count: Some(count),
            point,
            position: Some(position),
        }
    }
}

/// The variables a layout definition's function `var` reads, each at the value in force.
///
/// They are the elements of section 21.4.6 of ECMA-376 Part 1 and of `ST_VariableType`, section
/// 21.4.7.64. The default is each element's schema default.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Variables {
    /// `animLvl`, the animation by level; `default="none"`.
    pub animation_level: AnimationLevelStringDefinitionMember,
    /// `animOne`, the one-by-one animation; `default="one"`.
    pub animation_one: OneByOneAnimationValueDefinitionMember,
    /// `bulEnabled`, the element `dgm:bulletEnabled`: whether the user interface to insert a node
    /// is on; `default="false"`.
    pub bullet_enabled: bool,
    /// `dir`, the diagram's direction; `default="norm"`.
    pub direction: DiagramDirectionDefinitionMember,
    /// `hierBranch`, the style of an organization chart's branch; `default="std"`.
    pub hierarchy_branch: HierarchyBranchStyleDefinitionMember,
    /// `chMax`, the most children, -1 for any number; `default="-1"`.
    pub maximum_children: i64,
    /// `orgChart`, whether the organization chart's user interface shows; `default="false"`.
    pub organization_chart: bool,
    /// `chPref`, the number of children preferred, -1 for any number; `default="-1"`.
    pub preferred_children: i64,
    /// `resizeHandles`, the resize style; `default="rel"`.
    pub resize_handles: ResizeHandleMember,
}

impl Default for Variables {
    fn default() -> Self {
        Self {
            animation_level: AnimationLevelStringDefinitionMember::None,
            animation_one: OneByOneAnimationValueDefinitionMember::One,
            bullet_enabled: false,
            direction: DiagramDirectionDefinitionMember::Norm,
            hierarchy_branch: HierarchyBranchStyleDefinitionMember::Std,
            maximum_children: -1,
            organization_chart: false,
            preferred_children: -1,
            resize_handles: ResizeHandleMember::Rel,
        }
    }
}

impl Variables {
    /// The value of the variable `variable`; [`Value::Nothing`] for `none`.
    #[must_use = "this only returns the value"]
    pub const fn named(&self, variable: VariableTypeMember) -> Value {
        match variable {
            VariableTypeMember::AnimLvl => Value::AnimationLevel(self.animation_level),
            VariableTypeMember::AnimOne => Value::AnimationOne(self.animation_one),
            VariableTypeMember::BulEnabled => Value::Truth(self.bullet_enabled),
            VariableTypeMember::ChMax => Value::Number(self.maximum_children),
            VariableTypeMember::ChPref => Value::Number(self.preferred_children),
            VariableTypeMember::Dir => Value::Direction(self.direction),
            VariableTypeMember::HierBranch => Value::BranchStyle(self.hierarchy_branch),
            VariableTypeMember::OrgChart => Value::Truth(self.organization_chart),
            VariableTypeMember::ResizeHandles => Value::ResizeHandles(self.resize_handles),
            VariableTypeMember::None | _ => Value::Nothing,
        }
    }

    /// The variables in force: each the schema's default, replaced where the layout node's
    /// `dgm:varLst` states it, replaced in turn where the `dgm:presLayoutVars` of `point`'s
    /// property set states it.
    ///
    /// The standard does not state this order; it is what files saved by Office show, with
    /// `point` the presentation point Office made for the layout node being walked or, when it
    /// has none, for its nearest ancestor. An element with no `val` states its schema default; a
    /// `val` that is no value of its type states nothing.
    #[must_use = "this only builds the value"]
    pub fn of<X>(node_vars: Option<&VariableListWith<X>>, point: Option<&PointWith<X>>) -> Self
    where
        X: UserData,
    {
        let mut variables = Self::default();
        if let Some(list) = node_vars {
            variables.overlay(&Stated::of_list(list));
        }
        if let Some(own) = point
            .and_then(|stated| stated.property_set.as_deref())
            .and_then(|set| set.presentation_layout_variables.as_deref())
        {
            variables.overlay(&Stated::of_point(own));
        }
        variables
    }

    fn overlay<X>(&mut self, stated: &Stated<'_, X>)
    where
        X: UserData,
    {
        put(
            &mut self.animation_level,
            stated.animation_level.and_then(|element| {
                read(
                    element.val.as_ref(),
                    AnimationLevelStringDefinition::value,
                    AnimationLevelStringDefinitionMember::None,
                )
            }),
        );
        put(
            &mut self.animation_one,
            stated.animation_one.and_then(|element| {
                read(
                    element.val.as_ref(),
                    OneByOneAnimationValueDefinition::value,
                    OneByOneAnimationValueDefinitionMember::One,
                )
            }),
        );
        put(
            &mut self.bullet_enabled,
            stated.bullet_enabled.and_then(|element| {
                element
                    .val
                    .as_deref()
                    .map_or(Some(false), officekit_markup::boolean)
            }),
        );
        put(
            &mut self.direction,
            stated.direction.and_then(|element| {
                read(
                    element.val.as_ref(),
                    DiagramDirectionDefinition::value,
                    DiagramDirectionDefinitionMember::Norm,
                )
            }),
        );
        put(
            &mut self.hierarchy_branch,
            stated.hierarchy_branch.and_then(|element| {
                read(
                    element.val.as_ref(),
                    HierarchyBranchStyleDefinition::value,
                    HierarchyBranchStyleDefinitionMember::Std,
                )
            }),
        );
        put(
            &mut self.maximum_children,
            stated
                .maximum_children
                .and_then(|element| read(element.val.as_ref(), NumberOfNodesDefinition::value, -1)),
        );
        put(
            &mut self.organization_chart,
            stated.organization_chart.and_then(|element| {
                element
                    .val
                    .as_deref()
                    .map_or(Some(false), officekit_markup::boolean)
            }),
        );
        put(
            &mut self.preferred_children,
            stated
                .preferred_children
                .and_then(|element| read(element.val.as_ref(), NumberOfNodesDefinition::value, -1)),
        );
        put(
            &mut self.resize_handles,
            stated.resize_handles.and_then(|element| {
                read(
                    element.val.as_ref(),
                    ResizeHandle::value,
                    ResizeHandleMember::Rel,
                )
            }),
        );
    }
}

/// The variable elements of a `dgm:varLst` or a `dgm:presLayoutVars`, each when present.
struct Stated<'list, X>
where
    X: UserData,
{
    animation_level: Option<&'list LevelAnimationWith<X>>,
    animation_one: Option<&'list OneByOneAnimationStringWith<X>>,
    bullet_enabled: Option<&'list ShowInsertNodeWith<X>>,
    direction: Option<&'list DiagramDirectionWith<X>>,
    hierarchy_branch: Option<&'list OrganizationChartBranchStyleWith<X>>,
    maximum_children: Option<&'list MaximumChildrenWith<X>>,
    organization_chart: Option<&'list ShowOrganizationChartUserInterfaceWith<X>>,
    preferred_children: Option<&'list PreferredNumberOfChildrenWith<X>>,
    resize_handles: Option<&'list ShapeResizeStyleWith<X>>,
}

impl<'list, X> Stated<'list, X>
where
    X: UserData,
{
    fn of_list(list: &'list VariableListWith<X>) -> Self {
        Self {
            animation_level: list.level_animation.as_deref(),
            animation_one: list.one_by_one_animation_string.as_deref(),
            bullet_enabled: list.show_insert_node.as_deref(),
            direction: list.diagram_direction.as_deref(),
            hierarchy_branch: list.organization_chart_branch_style.as_deref(),
            maximum_children: list.maximum_children.as_deref(),
            organization_chart: list.show_organization_chart_user_interface.as_deref(),
            preferred_children: list.preferred_number_of_children.as_deref(),
            resize_handles: list.shape_resize_style.as_deref(),
        }
    }

    fn of_point(list: &'list PresentationLayoutVariablesWith<X>) -> Self {
        Self {
            animation_level: list.level_animation.as_deref(),
            animation_one: list.one_by_one_animation_string.as_deref(),
            bullet_enabled: list.show_insert_node.as_deref(),
            direction: list.diagram_direction.as_deref(),
            hierarchy_branch: list.organization_chart_branch_style.as_deref(),
            maximum_children: list.maximum_children.as_deref(),
            organization_chart: list.show_organization_chart_user_interface.as_deref(),
            preferred_children: list.preferred_number_of_children.as_deref(),
            resize_handles: list.shape_resize_style.as_deref(),
        }
    }
}

/// The items of the list `text`, each read by `read` or else `absent`; `[absent]` for no items.
fn items<T, F>(text: Option<&str>, read: F, absent: T) -> Vec<T>
where
    T: Copy,
    F: Fn(&str) -> Option<T>,
{
    let found: Vec<T> = text.map_or_else(Vec::new, |stated| {
        parse::list(stated)
            .map(|item| read(item).unwrap_or(absent))
            .collect()
    });
    if found.is_empty() {
        vec![absent]
    } else {
        found
    }
}

fn fill<T>(list: &mut Vec<T>, links: usize)
where
    T: Copy,
{
    if let Some(&last) = list.last() {
        list.resize(links, last);
    }
}

/// The entry of `list` for the link `link`: its own, else the list's last, else `absent`.
fn entry<T>(list: &[T], link: usize, absent: T) -> T
where
    T: Copy,
{
    list.get(link)
        .or_else(|| list.last())
        .copied()
        .unwrap_or(absent)
}

/// The points `selector` chooses from the point `from` of `tree`, in order (ECMA-376 Part 1,
/// sections 21.4.2.14, 21.4.7.6 and 21.4.7.27).
///
/// Each link, in turn, starts from each point the link before chose, the first link from `from`.
/// From each start it takes the points its axis names, leaves out the last sibling transition
/// when its `hideLastTrans` is on, keeps the points of its point type, and of those takes the one
/// at its start, then every step-th, at most its count, a count of 0 taking every one. A chain of
/// no links, and a `from` outside the tree, choose nothing.
///
/// The standard does not state these; they are what files saved by Office show:
///
/// - The list of axis `ch` of a point is, for each of its children in `srcOrd` order, the child's
///   parent transition, the child, then the child's sibling transition. Every axis is built on
///   that list: the parent of a transition is the point in whose list it stands.
/// - `followSib` gives the points after the current one in its parent's list, and `precedSib`
///   the points before it, both in the list's order, so `st="-1" cnt="1"` picks the nearest.
/// - `hideLastTrans` leaves out the sibling transition of the last child of a parent, never the
///   point the link starts from, which `self`, `ancstOrSelf` and `desOrSelf` name.
/// - `st` counts from 1, and a negative start from the end: -1 is the last point. A negative
///   `step` walks backward.
/// - `node` keeps nodes and assistants; `nonAsst` keeps nodes only, and no transition.
///
/// The standard does not state these, and no file saved by Office that was compared settles them;
/// they are officekit's own rules:
///
/// - `des` lists the points in document order: each point of the list of `ch`, then the points
///   beneath it. `follow` and `preced` list each peer, then the points beneath it, in the
///   order of `followSib` and `precedSib`. `ancst` lists from the root down.
/// - `norm` keeps nodes, and `nonNorm` assistants, as `nonAsst` keeps nodes only.
/// - The start, the step and the count apply to the points of one start, not to those of all.
/// - A start of 0, a start past either end, and a step of 0 take nothing.
/// - A point that two starts choose is kept once, where it first comes.
#[must_use = "this only returns the value"]
pub fn chosen(tree: &Tree<'_>, from: usize, selector: &Selector) -> Vec<usize> {
    if selector.axes.is_empty() || tree.nodes.get(from).is_none() {
        return Vec::new();
    }
    let owners = owners(tree);
    let mut current = vec![from];
    for (link, &axis) in selector.axes.iter().enumerate() {
        let point_type = entry(&selector.point_types, link, DataPointTypeMember::All);
        let start = entry(&selector.starts, link, START);
        let count = entry(&selector.counts, link, COUNT);
        let step = entry(&selector.steps, link, STEP);
        let hide = entry(&selector.hide_last_transitions, link, HIDE);
        let mut seen = vec![false; tree.nodes.len()];
        let mut next = Vec::new();
        for &point in &current {
            let candidates: Vec<usize> = named(tree, &owners, axis, point)
                .into_iter()
                .filter(|&candidate| {
                    !hide || candidate == point || !closes(tree, &owners, candidate)
                })
                .filter(|&candidate| {
                    tree.nodes
                        .get(candidate)
                        .is_some_and(|node| keeps(point_type, node.kind))
                })
                .collect();
            for found in taken(&candidates, start, count, step) {
                if let Some(flag) = seen.get_mut(found)
                    && !*flag
                {
                    *flag = true;
                    next.push(found);
                }
            }
        }
        current = next;
    }
    current
}

/// The points `axis` names from `point`, in order.
fn named(
    tree: &Tree<'_>,
    owners: &[Option<usize>],
    axis: AxisTypeMember,
    point: usize,
) -> Vec<usize> {
    match axis {
        // "Specifies the calling context node."
        AxisTypeMember::SelfValue => vec![point],
        // "Specifies a set of children of the current context node."
        AxisTypeMember::Ch => children(tree, point),
        // "Specifies a set of all nodes beneath the current context node."
        AxisTypeMember::Des => beneath(tree, point),
        // "Specifies a set of all nodes beneath the current context node, including the context
        // node."
        AxisTypeMember::DesOrSelf => iter::once(point).chain(beneath(tree, point)).collect(),
        // "Specifies the parent node."
        AxisTypeMember::Par => owners.get(point).copied().flatten().into_iter().collect(),
        // "Specifies a set of nodes between the current context node and the root node, including
        // the root node."
        AxisTypeMember::Ancst => ancestors(owners, point),
        // "Specifies a set of nodes between the current context node and the root node, including
        // the root node and the context node."
        AxisTypeMember::AncstOrSelf => ancestors(owners, point)
            .into_iter()
            .chain(iter::once(point))
            .collect(),
        // "Specifies the set of nodes which are peers after the context node."
        AxisTypeMember::FollowSib => peers(tree, owners, point).1,
        // "Specifies the set of nodes which are peers before the context node."
        AxisTypeMember::PrecedSib => peers(tree, owners, point).0,
        // "Specifies the set of nodes which are peers after the context node and all descendants
        // of the peers."
        AxisTypeMember::Follow => with_beneath(tree, peers(tree, owners, point).1),
        // "Specifies the set of nodes which are peers before the context node and all the
        // descendants of the peers."
        AxisTypeMember::Preced => with_beneath(tree, peers(tree, owners, point).0),
        // "Specifies the top-most node of the diagram."
        AxisTypeMember::Root => tree.root.into_iter().collect(),
        // "Specifies no node."
        AxisTypeMember::None | _ => Vec::new(),
    }
}

/// Whether a point of `kind` is of `point_type`.
fn keeps(point_type: DataPointTypeMember, kind: Kind) -> bool {
    match point_type {
        // "Defined as utilizing all of the nodes."
        DataPointTypeMember::All => true,
        // "Specifies the a node on the document level."
        DataPointTypeMember::Doc => kind == Kind::Doc,
        // "Data nodes that are children of other data nodes."
        DataPointTypeMember::Node => matches!(kind, Kind::Asst | Kind::Node),
        // norm: "Selects a normal elements."
        // nonAsst: "Selects all of the non-assistant nodes."
        DataPointTypeMember::NonAsst | DataPointTypeMember::Norm => kind == Kind::Node,
        // asst: "The assistant nodes."
        // nonNorm: "Selects the non-normal elements."
        DataPointTypeMember::Asst | DataPointTypeMember::NonNorm => kind == Kind::Asst,
        // "The transition associated with the parent node."
        DataPointTypeMember::ParTrans => kind == Kind::ParTrans,
        // "This refers to a presentation node."
        DataPointTypeMember::Pres => kind == Kind::Pres,
        // "Use only sibling transitions between data nodes."
        DataPointTypeMember::SibTrans => kind == Kind::SibTrans,
        _ => false,
    }
}

/// Of `points`, the one at `start`, then every `step`-th, at most `count`, 0 taking every one.
fn taken(points: &[usize], start: i32, count: u32, step: i32) -> Vec<usize> {
    let length = i64::try_from(points.len()).unwrap_or(i64::MAX);
    let first = match start.cmp(&0_i32) {
        Ordering::Greater => i64::from(start) - 1,
        Ordering::Less => length + i64::from(start),
        Ordering::Equal => return Vec::new(),
    };
    if step == 0_i32 {
        return Vec::new();
    }
    let limit = usize::try_from(count).unwrap_or(usize::MAX);
    let mut found = Vec::new();
    let mut index = first;
    while let Some(&point) = usize::try_from(index)
        .ok()
        .and_then(|place| points.get(place))
    {
        found.push(point);
        if limit != 0 && found.len() >= limit {
            break;
        }
        index += i64::from(step);
    }
    found
}

/// For each point, the point whose list of axis `ch` holds it: a node's parent, and for a
/// transition the parent of the connection that names it.
fn owners(tree: &Tree<'_>) -> Vec<Option<usize>> {
    let mut owners: Vec<Option<usize>> = tree.nodes.iter().map(|node| node.parent).collect();
    for node in &tree.nodes {
        let Some(parent) = node.parent else {
            continue;
        };
        for transition in [node.parent_transition, node.sibling_transition]
            .into_iter()
            .flatten()
        {
            if let Some(slot) = owners.get_mut(transition)
                && slot.is_none()
            {
                *slot = Some(parent);
            }
        }
    }
    owners
}

/// The list of axis `ch` of `point`.
fn children(tree: &Tree<'_>, point: usize) -> Vec<usize> {
    let Some(node) = tree.nodes.get(point) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for &child in &node.children {
        let Some(entry) = tree.nodes.get(child) else {
            continue;
        };
        found.extend(entry.parent_transition);
        found.push(child);
        found.extend(entry.sibling_transition);
    }
    found.retain(|&index| index < tree.nodes.len());
    found
}

/// The points beneath `point`, each followed by the points beneath it; a point met twice is
/// listed once.
fn beneath(tree: &Tree<'_>, point: usize) -> Vec<usize> {
    let mut seen = vec![false; tree.nodes.len()];
    if let Some(flag) = seen.get_mut(point) {
        *flag = true;
    }
    let mut found = Vec::new();
    let mut stack: Vec<usize> = children(tree, point).into_iter().rev().collect();
    while let Some(next) = stack.pop() {
        let Some(flag) = seen.get_mut(next) else {
            continue;
        };
        if *flag {
            continue;
        }
        *flag = true;
        found.push(next);
        stack.extend(children(tree, next).into_iter().rev());
    }
    found
}

/// Each of `peers`, followed by the points beneath it.
fn with_beneath(tree: &Tree<'_>, peers: Vec<usize>) -> Vec<usize> {
    peers
        .into_iter()
        .flat_map(|peer| iter::once(peer).chain(beneath(tree, peer)))
        .collect()
}

/// The points before and after `point` in its parent's list of axis `ch`.
fn peers(tree: &Tree<'_>, owners: &[Option<usize>], point: usize) -> (Vec<usize>, Vec<usize>) {
    let Some(owner) = owners.get(point).copied().flatten() else {
        return (Vec::new(), Vec::new());
    };
    let mut before = children(tree, owner);
    let Some(place) = before.iter().position(|&peer| peer == point) else {
        return (Vec::new(), Vec::new());
    };
    let after = before.split_off(place + 1);
    before.truncate(place);
    (before, after)
}

/// The points from the root down to the parent of `point`.
fn ancestors(owners: &[Option<usize>], point: usize) -> Vec<usize> {
    let mut found = Vec::new();
    let mut current = point;
    while let Some(owner) = owners.get(current).copied().flatten() {
        if owner == point || found.contains(&owner) {
            break;
        }
        found.push(owner);
        current = owner;
    }
    found.reverse();
    found
}

/// Whether `point` is the sibling transition of the last child of its parent.
fn closes(tree: &Tree<'_>, owners: &[Option<usize>], point: usize) -> bool {
    owners
        .get(point)
        .copied()
        .flatten()
        .and_then(|owner| tree.nodes.get(owner)?.children.last().copied())
        .and_then(|last| tree.nodes.get(last)?.sibling_transition)
        == Some(point)
}

/// What the function of `test` gives at `context` (`ST_FunctionType`, ECMA-376 Part 1, section
/// 21.4.7.33).
///
/// - `cnt`, "Specifies a count.": the number of points the test's own chain chooses from the
///   current point. The standard does not state this; it is what files saved by Office show.
/// - `pos`, "Retrieves the position of the node in the specified set of nodes.", and `revPos`,
///   "Reverse position function.": the place, from 1, of the current point among its parent's
///   children of its kind, from the start and from the end, in the data's order and not in the
///   loop's. Nodes and assistants are one kind; each type of transition is its own. The
///   standard does not state this; it is what files saved by Office show. For a point with no
///   parent, such as the document point, officekit's own rule takes its place in the loop, else
///   1 of 1.
/// - `posEven`, "Returns 1 if the specified node is at an even numbered position in the data
///   model.", and `posOdd`, "Returns 1 if the specified node is in an odd position in the data
///   model.": 1 when the place `pos` gives is even, or odd, else 0. No file saved by Office that
///   was compared settles them; this is officekit's own rule.
/// - `depth`, "Specifies the depth.": the number of parents above the current point, the
///   document point at 0, a transition at the depth of the child whose connection names it. No
///   file saved by Office that was compared settles it; this is officekit's own rule.
/// - `maxDepth`, "Defines the maximum depth.": the deepest level of nodes under the points the
///   test's own chain chooses, a chosen point at level 1; 0 when it chooses none. The standard
///   does not state this; it is what files saved by Office show, though they bound it only from
///   below.
/// - `var`, "Used to reference a variable.": the variable `arg` names (`ST_FunctionArgument`,
///   section 21.4.7.31) as `variables` holds it; [`Value::Nothing`] for `none`, the default of
///   `arg`.
#[must_use = "this only returns the value"]
pub fn value<X>(tree: &Tree<'_>, context: Context, test: &IfWith<X>, variables: &Variables) -> Value
where
    X: UserData,
{
    let Some(function) = test.func.as_ref().and_then(|stated| stated.value().ok()) else {
        return Value::Nothing;
    };
    if function == FunctionTypeMember::Var {
        return variables.named(argument(test));
    }
    if tree.nodes.get(context.point).is_none() {
        return Value::Nothing;
    }
    let owners = owners(tree);
    match function {
        FunctionTypeMember::Cnt => {
            number(chosen(tree, context.point, &Selector::of_if(test)).len())
        }
        FunctionTypeMember::Depth => number(ancestors(&owners, context.point).len()),
        FunctionTypeMember::MaxDepth => number(
            chosen(tree, context.point, &Selector::of_if(test))
                .into_iter()
                .map(|point| levels(tree, point))
                .max()
                .unwrap_or(0),
        ),
        FunctionTypeMember::Pos => number(place(tree, &owners, context).0),
        FunctionTypeMember::PosEven => {
            Value::Number(i64::from(place(tree, &owners, context).0.is_multiple_of(2)))
        }
        FunctionTypeMember::PosOdd => Value::Number(i64::from(
            !place(tree, &owners, context).0.is_multiple_of(2),
        )),
        FunctionTypeMember::RevPos => {
            let (position, count) = place(tree, &owners, context);
            number(count.saturating_add(1).saturating_sub(position))
        }
        FunctionTypeMember::Var | _ => Value::Nothing,
    }
}

/// The variable `arg` names, `none` when `arg` is absent or names none.
fn argument<X>(test: &IfWith<X>) -> VariableTypeMember
where
    X: UserData,
{
    test.arg
        .as_ref()
        .and_then(|stated| stated.value().ok())
        .map_or(VariableTypeMember::None, |member| match member {
            FunctionArgumentMember::VariableType(variable) => variable,
            _ => VariableTypeMember::None,
        })
}

fn number(count: usize) -> Value {
    Value::Number(i64::try_from(count).unwrap_or(i64::MAX))
}

/// The place, from 1, of the context's point among its parent's children of its kind, and their
/// number; for a point with no parent, its place in the loop, else 1 of 1.
fn place(tree: &Tree<'_>, owners: &[Option<usize>], context: Context) -> (usize, usize) {
    let alone = (context.position.unwrap_or(1), context.count.unwrap_or(1));
    let Some(owner) = owners.get(context.point).copied().flatten() else {
        return alone;
    };
    let kind = family(tree, context.point);
    let same: Vec<usize> = children(tree, owner)
        .into_iter()
        .filter(|&peer| family(tree, peer) == kind)
        .collect();
    same.iter()
        .position(|&peer| peer == context.point)
        .map_or(alone, |index| (index + 1, same.len()))
}

/// The kind a position counts among: an assistant counts among nodes.
fn family(tree: &Tree<'_>, point: usize) -> Option<Kind> {
    tree.nodes.get(point).map(|node| {
        if node.kind == Kind::Asst {
            Kind::Node
        } else {
            node.kind
        }
    })
}

/// The number of levels of nodes from `point` down, `point` the first.
fn levels(tree: &Tree<'_>, point: usize) -> usize {
    let mut seen = vec![false; tree.nodes.len()];
    if let Some(flag) = seen.get_mut(point) {
        *flag = true;
    }
    let mut layer = vec![point];
    let mut count = 0_usize;
    while !layer.is_empty() {
        count += 1;
        let mut below = Vec::new();
        for current in layer {
            let Some(node) = tree.nodes.get(current) else {
                continue;
            };
            for &child in &node.children {
                if let Some(flag) = seen.get_mut(child)
                    && !*flag
                {
                    *flag = true;
                    below.push(child);
                }
            }
        }
        layer = below;
    }
    count
}

/// Whether `value` compares with the `val` of `test` by its `op` (`ST_FunctionOperator`,
/// ECMA-376 Part 1, section 21.4.7.32).
///
/// `val` is read in the type of `value`: as an `xsd:int` for a number, as an `xsd:boolean` for a
/// truth value, so that `1` is true, and as a member of its enumeration for a named value, so
/// that `none` compares with `animOne` and with `animLvl` alike. `equ`, "Equal function
/// operator.", and `neq`, "Specifies the not equal to function operator.", compare any value;
/// `gt`, `gte`, `lt` and `lte`, greater than, greater than or equal to, less than, and less than
/// or equal to, have meaning only for numbers and are false for any other value. An absent or
/// unknown `op`, a `val` the type of `value` cannot read, and [`Value::Nothing`] make every
/// operator false.
#[must_use = "this only returns the value"]
pub fn holds<X>(value: &Value, test: &IfWith<X>) -> bool
where
    X: UserData,
{
    let Some(operator) = test.op.as_ref().and_then(|stated| stated.value().ok()) else {
        return false;
    };
    let Some(stated) = test.val.as_ref() else {
        return false;
    };
    let Some((equal, order)) = compared(*value, &stated.spelling(ConformanceClass::Transitional))
    else {
        return false;
    };
    match operator {
        FunctionOperatorMember::Equ => equal,
        FunctionOperatorMember::Gt => order == Some(Ordering::Greater),
        FunctionOperatorMember::Gte => order.is_some_and(Ordering::is_ge),
        FunctionOperatorMember::Lt => order == Some(Ordering::Less),
        FunctionOperatorMember::Lte => order.is_some_and(Ordering::is_le),
        FunctionOperatorMember::Neq => !equal,
        _ => false,
    }
}

/// Whether `value` equals what `text` spells in its type, and for a number their order; `None`
/// when the type cannot read `text`.
fn compared(value: Value, text: &str) -> Option<(bool, Option<Ordering>)> {
    match value {
        Value::AnimationLevel(member) => {
            AnimationLevelStringDefinition::value_of(text).map(|other| (member == other, None))
        }
        Value::AnimationOne(member) => {
            OneByOneAnimationValueDefinition::value_of(text).map(|other| (member == other, None))
        }
        Value::BranchStyle(member) => {
            HierarchyBranchStyleDefinition::value_of(text).map(|other| (member == other, None))
        }
        Value::Direction(member) => {
            DiagramDirectionDefinition::value_of(text).map(|other| (member == other, None))
        }
        Value::Nothing => None,
        Value::Number(number) => {
            officekit_markup::integer(text, i64::from(i32::MIN), i64::from(i32::MAX))
                .map(|other| (number == other, Some(number.cmp(&other))))
        }
        Value::ResizeHandles(member) => {
            ResizeHandle::value_of(text).map(|other| (member == other, None))
        }
        Value::Truth(truth) => officekit_markup::boolean(text).map(|other| (truth == other, None)),
    }
}

/// The value a `val` states: `absent` when there is none, `None` when it is no value.
fn read<V, T, E, F>(val: Option<&V>, value: F, absent: T) -> Option<T>
where
    F: Fn(&V) -> Result<T, E>,
{
    val.map_or(Some(absent), |stated| value(stated).ok())
}

fn put<T>(slot: &mut T, found: Option<T>) {
    if let Some(value) = found {
        *slot = value;
    }
}
