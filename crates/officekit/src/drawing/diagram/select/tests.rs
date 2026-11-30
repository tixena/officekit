use super::{Context, Selector, Value, Variables, chosen, holds, value};
use crate::drawing::diagram::{Tree, tree};
use core::iter;
use officekit_markup::diagram::{
    AxisTypeList, AxisTypeMember, BooleanList, Connection, ConnectionList, DataModel,
    DataPointTypeMember, DiagramDirection, DiagramDirectionDefinition,
    DiagramDirectionDefinitionMember, DiagreamLayoutNodeTypeList, ForEach, FunctionArgument,
    FunctionOperator, FunctionType, FunctionValue, HierarchyBranchStyleDefinition,
    HierarchyBranchStyleDefinitionMember, If, IntegerList, MaximumChildren, ModelIdentifier,
    NumberOfNodesDefinition, OneByOneAnimationValueDefinitionMember, OrganizationChartBranchStyle,
    Point, PointType, PointTypeMember, PresentationLayoutVariables, PresentationOf, PropertySet,
    ResizeHandleMember, UnsignedIntegerList, VariableList, VariableTypeMember,
};

const DOC: usize = 0;
const NODE_A: usize = 1;
const NODE_B: usize = 2;
const NODE_C: usize = 3;
const NODE_A1: usize = 4;
const SIBLING_C: usize = 12;
const PARENT_A1: usize = 13;

fn model(index: usize) -> ModelIdentifier {
    ModelIdentifier::from((index + 1).to_string())
}

/// The data whose point at index `i` is of `kinds[i]`, and whose `parOf` connections are
/// `links`, each `(parent, child, parent transition, sibling transition)`, in `srcOrd` order.
fn data(
    kinds: &[PointTypeMember],
    links: &[(usize, usize, Option<usize>, Option<usize>)],
) -> DataModel {
    let mut data = DataModel::default();
    data.point_list.point = kinds
        .iter()
        .enumerate()
        .map(|(index, kind)| {
            let mut point = Point::default();
            point.model_id = Some(model(index));
            point.r#type = Some(PointType::Member(*kind));
            point
        })
        .collect();
    let mut list = ConnectionList::default();
    list.connection = links
        .iter()
        .enumerate()
        .map(
            |(order, (parent, child, parent_transition, sibling_transition))| {
                let mut connection = Connection::default();
                connection.model_id = Some(ModelIdentifier::from((1000 + order).to_string()));
                connection.src_id = Some(model(*parent));
                connection.dest_id = Some(model(*child));
                connection.src_ord = Some(order.to_string().into());
                connection.par_trans_id = parent_transition.map(model);
                connection.sib_trans_id = sibling_transition.map(model);
                connection
            },
        )
        .collect();
    data.connection_list = Some(Box::new(list));
    data
}

/// Three levels: the document point 0; its nodes A 1, B 2 and C 3; A's nodes A1 4 and A2 5, and
/// B's node B1 6. Each node's parent and sibling transitions: A 7 and 8, B 9 and 10, C 11 and 12,
/// A1 13 and 14, A2 15 and 16, B1 17 and 18.
fn levels() -> DataModel {
    let mut kinds = vec![PointTypeMember::Doc];
    kinds.extend([PointTypeMember::Node; 6]);
    kinds.extend(
        iter::repeat_n([PointTypeMember::ParTrans, PointTypeMember::SibTrans], 6).flatten(),
    );
    data(
        &kinds,
        &[
            (0, 1, Some(7), Some(8)),
            (0, 2, Some(9), Some(10)),
            (0, 3, Some(11), Some(12)),
            (1, 4, Some(13), Some(14)),
            (1, 5, Some(15), Some(16)),
            (2, 6, Some(17), Some(18)),
        ],
    )
}

/// The document point 0 with a node 1, an assistant 2 and a node 3, their transitions 4 to 9,
/// and a presentation point 10 that no connection joins.
fn mixed() -> DataModel {
    data(
        &[
            PointTypeMember::Doc,
            PointTypeMember::Node,
            PointTypeMember::Asst,
            PointTypeMember::Node,
            PointTypeMember::ParTrans,
            PointTypeMember::SibTrans,
            PointTypeMember::ParTrans,
            PointTypeMember::SibTrans,
            PointTypeMember::ParTrans,
            PointTypeMember::SibTrans,
            PointTypeMember::Pres,
        ],
        &[
            (0, 1, Some(4), Some(5)),
            (0, 2, Some(6), Some(7)),
            (0, 3, Some(8), Some(9)),
        ],
    )
}

/// The document point 0 with five nodes, 1 to 5, and no transitions.
fn five() -> DataModel {
    let mut kinds = vec![PointTypeMember::Doc];
    kinds.extend([PointTypeMember::Node; 5]);
    data(
        &kinds,
        &[
            (0, 1, None, None),
            (0, 2, None, None),
            (0, 3, None, None),
            (0, 4, None, None),
            (0, 5, None, None),
        ],
    )
}

/// A `dgm:forEach` with `attributes`, each `(name, text)` as a file spells it.
fn for_each(attributes: &[(&str, &str)]) -> ForEach {
    let mut element = ForEach::default();
    for (name, text) in attributes {
        assert!(
            ["axis", "cnt", "hideLastTrans", "ptType", "st", "step"].contains(name),
            "no attribute {name}"
        );
        let owned = (*text).to_owned();
        match *name {
            "axis" => element.axis = Some(AxisTypeList::from(owned)),
            "cnt" => element.cnt = Some(UnsignedIntegerList::from(owned)),
            "hideLastTrans" => element.hide_last_trans = Some(BooleanList::from(owned)),
            "ptType" => element.pt_type = Some(DiagreamLayoutNodeTypeList::from(owned)),
            "st" => element.st = Some(IntegerList::from(owned)),
            "step" => element.step = Some(IntegerList::from(owned)),
            _ => {}
        }
    }
    element
}

/// A `dgm:if` with `attributes`, each `(name, text)` as a file spells it.
fn test_of(attributes: &[(&str, &str)]) -> If {
    let mut element = If::default();
    for (name, text) in attributes {
        assert!(
            ["arg", "axis", "cnt", "func", "op", "ptType", "val"].contains(name),
            "no attribute {name}"
        );
        let owned = (*text).to_owned();
        match *name {
            "arg" => element.arg = Some(FunctionArgument::from(owned)),
            "axis" => element.axis = Some(AxisTypeList::from(owned)),
            "cnt" => element.cnt = Some(UnsignedIntegerList::from(owned)),
            "func" => element.func = Some(FunctionType::from(owned)),
            "op" => element.op = Some(FunctionOperator::from(owned)),
            "ptType" => element.pt_type = Some(DiagreamLayoutNodeTypeList::from(owned)),
            "val" => element.val = Some(FunctionValue::from(owned)),
            _ => {}
        }
    }
    element
}

fn select(tree: &Tree<'_>, from: usize, attributes: &[(&str, &str)]) -> Vec<usize> {
    chosen(tree, from, &Selector::of_for_each(&for_each(attributes)))
}

fn function(tree: &Tree<'_>, context: Context, attributes: &[(&str, &str)]) -> Value {
    value(tree, context, &test_of(attributes), &Variables::default())
}

#[test]
fn an_absent_attribute_is_the_schemas_default() {
    let expected = (
        vec![AxisTypeMember::None],
        vec![0_u32],
        vec![true],
        vec![DataPointTypeMember::All],
        vec![1_i32],
        vec![1_i32],
    );
    for selector in [
        Selector::of_for_each(&ForEach::default()),
        Selector::of_presentation_of(&PresentationOf::default()),
        Selector::of_if(&If::default()),
    ] {
        assert_eq!(
            (
                selector.axes,
                selector.counts,
                selector.hide_last_transitions,
                selector.point_types,
                selector.starts,
                selector.steps,
            ),
            expected
        );
    }
    let data = levels();
    let found = tree(&data);
    assert_eq!(select(&found, DOC, &[]), Vec::<usize>::new());
}

#[test]
fn a_shorter_list_repeats_its_last_entry() {
    let selector = Selector::of_for_each(&for_each(&[
        ("axis", "ch ch"),
        ("ptType", "node"),
        ("st", "1 2"),
        ("hideLastTrans", "false"),
    ]));
    assert_eq!(selector.axes, vec![AxisTypeMember::Ch, AxisTypeMember::Ch]);
    assert_eq!(
        selector.point_types,
        vec![DataPointTypeMember::Node, DataPointTypeMember::Node]
    );
    assert_eq!(selector.starts, vec![1_i32, 2_i32]);
    assert_eq!(selector.counts, vec![0, 0]);
    assert_eq!(selector.steps, vec![1_i32, 1_i32]);
    assert_eq!(selector.hide_last_transitions, vec![false, false]);
}

#[test]
fn an_item_that_is_no_value_is_the_default() {
    let selector = Selector::of_for_each(&for_each(&[
        ("axis", "ch sideways"),
        ("st", "x"),
        ("cnt", "-1"),
    ]));
    assert_eq!(
        selector.axes,
        vec![AxisTypeMember::Ch, AxisTypeMember::None]
    );
    assert_eq!(selector.starts, vec![1_i32, 1_i32]);
    assert_eq!(selector.counts, vec![0, 0]);
}

#[test]
fn children_are_a_nodes_child_nodes_in_order() {
    let data = levels();
    let found = tree(&data);
    let children = [("axis", "ch"), ("ptType", "node")];
    assert_eq!(select(&found, DOC, &children), vec![1, 2, 3]);
    assert_eq!(select(&found, NODE_A, &children), vec![4, 5]);
    assert_eq!(select(&found, NODE_C, &children), Vec::<usize>::new());
}

#[test]
fn each_axis_lists_its_points() {
    let data = levels();
    let found = tree(&data);
    let axis = |from: usize, name: &str| {
        select(&found, from, &[("axis", name), ("hideLastTrans", "false")])
    };
    assert_eq!(axis(NODE_A, "self"), vec![1]);
    assert_eq!(axis(DOC, "ch"), vec![7, 1, 8, 9, 2, 10, 11, 3, 12]);
    assert_eq!(
        axis(DOC, "des"),
        vec![
            7, 1, 13, 4, 14, 15, 5, 16, 8, 9, 2, 17, 6, 18, 10, 11, 3, 12
        ]
    );
    assert_eq!(axis(NODE_A, "desOrSelf"), vec![1, 13, 4, 14, 15, 5, 16]);
    assert_eq!(axis(NODE_A1, "par"), vec![1]);
    assert_eq!(axis(PARENT_A1, "par"), vec![1]);
    assert_eq!(axis(NODE_A1, "ancst"), vec![0, 1]);
    assert_eq!(axis(NODE_A1, "ancstOrSelf"), vec![0, 1, 4]);
    assert_eq!(axis(NODE_B, "followSib"), vec![10, 11, 3, 12]);
    assert_eq!(axis(NODE_B, "precedSib"), vec![7, 1, 8, 9]);
    assert_eq!(
        axis(NODE_A, "follow"),
        vec![8, 9, 2, 17, 6, 18, 10, 11, 3, 12]
    );
    assert_eq!(
        axis(NODE_B, "preced"),
        vec![7, 1, 13, 4, 14, 15, 5, 16, 8, 9]
    );
    assert_eq!(axis(NODE_A1, "root"), vec![0]);
    assert_eq!(axis(NODE_A, "none"), Vec::<usize>::new());
    assert_eq!(axis(DOC, "par"), Vec::<usize>::new());
    assert_eq!(axis(DOC, "followSib"), Vec::<usize>::new());
}

#[test]
fn each_point_type_keeps_its_points() {
    let data = mixed();
    let found = tree(&data);
    let kept = |point_type: &str| {
        (0..found.nodes.len())
            .filter(|&point| {
                !select(&found, point, &[("axis", "self"), ("ptType", point_type)]).is_empty()
            })
            .collect::<Vec<usize>>()
    };
    assert_eq!(kept("all"), vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    assert_eq!(kept("doc"), vec![0]);
    assert_eq!(kept("node"), vec![1, 2, 3]);
    assert_eq!(kept("norm"), vec![1, 3]);
    assert_eq!(kept("nonNorm"), vec![2]);
    assert_eq!(kept("asst"), vec![2]);
    assert_eq!(kept("nonAsst"), vec![1, 3]);
    assert_eq!(kept("parTrans"), vec![4, 6, 8]);
    assert_eq!(kept("pres"), vec![10]);
    assert_eq!(kept("sibTrans"), vec![5, 7, 9]);
    assert_eq!(
        select(&found, DOC, &[("axis", "ch"), ("ptType", "nonAsst")]),
        vec![1, 3]
    );
}

#[test]
fn transitions_stand_around_their_node() {
    let data = levels();
    let found = tree(&data);
    assert_eq!(
        select(&found, DOC, &[("axis", "ch"), ("ptType", "sibTrans")]),
        vec![8, 10]
    );
    assert_eq!(
        select(&found, DOC, &[("axis", "ch"), ("ptType", "parTrans")]),
        vec![7, 9, 11]
    );
    let next = [("axis", "followSib"), ("ptType", "sibTrans"), ("cnt", "1")];
    assert_eq!(select(&found, NODE_A, &next), vec![8]);
    assert_eq!(select(&found, NODE_B, &next), vec![10]);
    assert_eq!(select(&found, NODE_C, &next), Vec::<usize>::new());
    assert_eq!(
        select(
            &found,
            NODE_C,
            &[
                ("axis", "precedSib"),
                ("ptType", "parTrans"),
                ("st", "-1"),
                ("cnt", "1")
            ]
        ),
        vec![11]
    );
}

#[test]
fn the_last_transition_is_left_out_unless_the_flag_is_off() {
    let data = levels();
    let found = tree(&data);
    let siblings = |hide: &str| {
        select(
            &found,
            DOC,
            &[
                ("axis", "ch"),
                ("ptType", "sibTrans"),
                ("hideLastTrans", hide),
            ],
        )
    };
    assert_eq!(siblings("true"), vec![8, 10]);
    assert_eq!(siblings("false"), vec![8, 10, 12]);
    let next = |hide: &str| {
        select(
            &found,
            NODE_C,
            &[
                ("axis", "followSib"),
                ("ptType", "sibTrans"),
                ("hideLastTrans", hide),
            ],
        )
    };
    assert_eq!(next("1"), Vec::<usize>::new());
    assert_eq!(next("0"), vec![12]);
    assert_eq!(select(&found, SIBLING_C, &[("axis", "self")]), vec![12]);
    assert_eq!(
        select(&found, SIBLING_C, &[("axis", "desOrSelf")]),
        vec![12]
    );
    assert_eq!(
        select(&found, SIBLING_C, &[("axis", "ancstOrSelf")]),
        vec![0, 12]
    );
}

#[test]
fn start_count_and_step_take_the_second_and_the_fourth() {
    let data = five();
    let found = tree(&data);
    let take = |extra: &[(&str, &str)]| {
        let mut attributes = vec![("axis", "ch"), ("ptType", "node")];
        attributes.extend_from_slice(extra);
        select(&found, DOC, &attributes)
    };
    assert_eq!(
        take(&[("st", "2"), ("cnt", "2"), ("step", "2")]),
        vec![2, 4]
    );
    assert_eq!(take(&[("step", "2")]), vec![1, 3, 5]);
    assert_eq!(take(&[("cnt", "0")]), vec![1, 2, 3, 4, 5]);
    assert_eq!(take(&[("cnt", "3")]), vec![1, 2, 3]);
    assert_eq!(take(&[("st", "-1"), ("step", "-1")]), vec![5, 4, 3, 2, 1]);
    assert_eq!(take(&[("st", "-2"), ("cnt", "1")]), vec![4]);
    assert_eq!(take(&[("st", "0")]), Vec::<usize>::new());
    assert_eq!(take(&[("st", "6")]), Vec::<usize>::new());
    assert_eq!(take(&[("st", "-6")]), Vec::<usize>::new());
    assert_eq!(take(&[("step", "0")]), Vec::<usize>::new());
    assert_eq!(
        select(
            &found,
            4,
            &[("axis", "precedSib"), ("st", "-1"), ("cnt", "1")]
        ),
        vec![3]
    );
}

#[test]
fn a_chain_chooses_the_grandchildren_of_the_kinds_named() {
    let data = levels();
    let found = tree(&data);
    assert_eq!(
        select(&found, DOC, &[("axis", "ch ch"), ("ptType", "node node")]),
        vec![4, 5, 6]
    );
    assert_eq!(
        select(
            &found,
            DOC,
            &[("axis", "ch ch"), ("ptType", "node parTrans")]
        ),
        vec![13, 15, 17]
    );
    assert_eq!(
        select(
            &found,
            DOC,
            &[("axis", "ch ch"), ("ptType", "node sibTrans")]
        ),
        vec![14]
    );
    assert_eq!(
        select(
            &found,
            DOC,
            &[
                ("axis", "ch ch"),
                ("ptType", "node sibTrans"),
                ("hideLastTrans", "true false")
            ]
        ),
        vec![14, 16, 18]
    );
    assert_eq!(
        select(&found, DOC, &[("axis", "ch ch"), ("ptType", "node")]),
        vec![4, 5, 6]
    );
    assert_eq!(
        select(
            &found,
            DOC,
            &[("axis", "ch ch"), ("ptType", "node"), ("cnt", "0 1")]
        ),
        vec![4, 6]
    );
    assert_eq!(
        select(
            &found,
            NODE_A1,
            &[("axis", "followSib par"), ("ptType", "node all")]
        ),
        vec![1]
    );
}

#[test]
fn a_presentation_of_and_a_test_choose_by_the_same_attributes() {
    let data = levels();
    let found = tree(&data);
    let mut presentation_of = PresentationOf::default();
    presentation_of.axis = Some(AxisTypeList::from("desOrSelf".to_owned()));
    presentation_of.pt_type = Some(DiagreamLayoutNodeTypeList::from("node".to_owned()));
    assert_eq!(
        chosen(
            &found,
            NODE_A,
            &Selector::of_presentation_of(&presentation_of)
        ),
        vec![1, 4, 5]
    );
    let test = test_of(&[("axis", "des"), ("ptType", "node")]);
    assert_eq!(
        chosen(&found, DOC, &Selector::of_if(&test)),
        vec![1, 4, 5, 2, 6, 3]
    );
}

#[test]
fn a_count_is_the_number_the_tests_chain_chooses() {
    let data = levels();
    let found = tree(&data);
    let count = test_of(&[
        ("func", "cnt"),
        ("axis", "ch"),
        ("ptType", "node"),
        ("op", "gte"),
        ("val", "3"),
    ]);
    let at_root = value(&found, Context::at(DOC), &count, &Variables::default());
    assert_eq!(at_root, Value::Number(3));
    assert!(holds(&at_root, &count));
    let at_a = value(&found, Context::at(NODE_A), &count, &Variables::default());
    assert_eq!(at_a, Value::Number(2));
    assert!(!holds(&at_a, &count));
}

#[test]
fn positions_count_among_the_parents_children_of_the_kind() {
    let data = levels();
    let found = tree(&data);
    let positions = |context: Context| {
        ["pos", "revPos", "posEven", "posOdd"]
            .map(|name| function(&found, context, &[("func", name)]))
    };
    let numbers = |values: [i64; 4]| values.map(Value::Number);
    assert_eq!(positions(Context::at(NODE_B)), numbers([2, 2, 1, 0]));
    assert_eq!(
        positions(Context::in_loop(NODE_B, 3, 3)),
        numbers([2, 2, 1, 0])
    );
    assert_eq!(positions(Context::at(NODE_C)), numbers([3, 1, 0, 1]));
    assert_eq!(positions(Context::at(10)), numbers([2, 2, 1, 0]));
    assert_eq!(positions(Context::at(11)), numbers([3, 1, 0, 1]));
    assert_eq!(positions(Context::at(DOC)), numbers([1, 1, 0, 1]));
    assert_eq!(
        positions(Context::in_loop(DOC, 2, 4)),
        numbers([2, 3, 1, 0])
    );
    let with_assistant_data = mixed();
    let with_assistant = tree(&with_assistant_data);
    assert_eq!(
        function(&with_assistant, Context::at(2), &[("func", "pos")]),
        Value::Number(2)
    );
}

#[test]
fn depths_count_from_the_document_point() {
    let data = levels();
    let found = tree(&data);
    let depth = |point: usize| function(&found, Context::at(point), &[("func", "depth")]);
    assert_eq!(depth(DOC), Value::Number(0));
    assert_eq!(depth(NODE_A), Value::Number(1));
    assert_eq!(depth(NODE_A1), Value::Number(2));
    assert_eq!(depth(PARENT_A1), Value::Number(2));
    let deepest = |point: usize, attributes: &[(&str, &str)]| {
        let mut all = vec![("func", "maxDepth")];
        all.extend_from_slice(attributes);
        function(&found, Context::at(point), &all)
    };
    assert_eq!(deepest(DOC, &[("axis", "self")]), Value::Number(3));
    assert_eq!(deepest(NODE_A, &[("axis", "self")]), Value::Number(2));
    assert_eq!(deepest(NODE_C, &[("axis", "self")]), Value::Number(1));
    assert_eq!(
        deepest(DOC, &[("axis", "ch"), ("ptType", "node")]),
        Value::Number(2)
    );
    assert_eq!(deepest(DOC, &[]), Value::Number(0));
}

fn direction(text: &str) -> DiagramDirection {
    let mut element = DiagramDirection::default();
    element.val = Some(DiagramDirectionDefinition::from(text.to_owned()));
    element
}

#[test]
fn a_points_variable_is_in_force_over_the_layout_nodes() {
    let defaults = Variables::default();
    assert_eq!(
        defaults.named(VariableTypeMember::Dir),
        Value::Direction(DiagramDirectionDefinitionMember::Norm)
    );
    assert_eq!(defaults.named(VariableTypeMember::ChMax), Value::Number(-1));
    assert_eq!(
        defaults.named(VariableTypeMember::ChPref),
        Value::Number(-1)
    );
    assert_eq!(
        defaults.named(VariableTypeMember::OrgChart),
        Value::Truth(false)
    );
    assert_eq!(
        defaults.named(VariableTypeMember::BulEnabled),
        Value::Truth(false)
    );
    assert_eq!(
        defaults.named(VariableTypeMember::HierBranch),
        Value::BranchStyle(HierarchyBranchStyleDefinitionMember::Std)
    );
    assert_eq!(
        defaults.named(VariableTypeMember::AnimOne),
        Value::AnimationOne(OneByOneAnimationValueDefinitionMember::One)
    );
    assert_eq!(
        defaults.named(VariableTypeMember::ResizeHandles),
        Value::ResizeHandles(ResizeHandleMember::Rel)
    );
    assert_eq!(defaults.named(VariableTypeMember::None), Value::Nothing);

    let mut node_vars = VariableList::default();
    node_vars.diagram_direction = Some(Box::new(direction("rev")));
    let mut maximum = MaximumChildren::default();
    maximum.val = Some(NumberOfNodesDefinition::from("3".to_owned()));
    node_vars.maximum_children = Some(Box::new(maximum));
    let data = levels();
    let found = tree(&data);
    let test = test_of(&[
        ("func", "var"),
        ("arg", "dir"),
        ("op", "equ"),
        ("val", "rev"),
    ]);
    let of_node = Variables::of(Some(&node_vars), None);
    let in_force = value(&found, Context::at(NODE_A), &test, &of_node);
    assert_eq!(
        in_force,
        Value::Direction(DiagramDirectionDefinitionMember::Rev)
    );
    assert!(holds(&in_force, &test));

    let mut own = PresentationLayoutVariables::default();
    own.diagram_direction = Some(Box::new(DiagramDirection::default()));
    let mut branch = OrganizationChartBranchStyle::default();
    branch.val = Some(HierarchyBranchStyleDefinition::from("init".to_owned()));
    own.organization_chart_branch_style = Some(Box::new(branch));
    let mut set = PropertySet::default();
    set.presentation_layout_variables = Some(Box::new(own));
    let mut point = Point::default();
    point.property_set = Some(Box::new(set));
    let over = Variables::of(Some(&node_vars), Some(&point));
    let overridden = value(&found, Context::at(NODE_A), &test, &over);
    assert_eq!(
        overridden,
        Value::Direction(DiagramDirectionDefinitionMember::Norm)
    );
    assert!(!holds(&overridden, &test));
    assert_eq!(over.named(VariableTypeMember::ChMax), Value::Number(3));
    assert_eq!(
        over.named(VariableTypeMember::HierBranch),
        Value::BranchStyle(HierarchyBranchStyleDefinitionMember::Init)
    );

    let mut unreadable = PresentationLayoutVariables::default();
    unreadable.diagram_direction = Some(Box::new(direction("sideways")));
    let mut unreadable_set = PropertySet::default();
    unreadable_set.presentation_layout_variables = Some(Box::new(unreadable));
    let mut unreadable_point = Point::default();
    unreadable_point.property_set = Some(Box::new(unreadable_set));
    assert_eq!(
        Variables::of(Some(&node_vars), Some(&unreadable_point)).direction,
        DiagramDirectionDefinitionMember::Rev
    );
    assert_eq!(
        value(
            &found,
            Context::at(NODE_A),
            &test_of(&[("func", "var")]),
            &over
        ),
        Value::Nothing
    );
}

#[test]
fn each_operator_compares_as_written() {
    let compare =
        |value: Value, op: &str, val: &str| holds(&value, &test_of(&[("op", op), ("val", val)]));
    let operators = ["equ", "neq", "gt", "gte", "lt", "lte"];
    let two = |val: &str| operators.map(|op| compare(Value::Number(2), op, val));
    assert_eq!(two("2"), [true, false, false, true, false, true]);
    assert_eq!(two("3"), [false, true, false, false, true, true]);
    assert_eq!(two("1"), [false, true, true, true, false, false]);
    assert_eq!(two("-1"), [false, true, true, true, false, false]);
    let norm = Value::Direction(DiagramDirectionDefinitionMember::Norm);
    assert_eq!(
        operators.map(|op| compare(norm, op, "norm")),
        [true, false, false, false, false, false]
    );
    assert_eq!(
        operators.map(|op| compare(norm, op, "rev")),
        [false, true, false, false, false, false]
    );
    assert!(compare(Value::Truth(true), "equ", "true"));
    assert!(compare(Value::Truth(true), "equ", "1"));
    assert!(!compare(Value::Truth(true), "equ", "false"));
    assert!(!compare(Value::Truth(true), "gte", "true"));
    assert!(compare(
        Value::AnimationOne(OneByOneAnimationValueDefinitionMember::None),
        "equ",
        "none"
    ));
    assert_eq!(
        operators.map(|op| compare(Value::Nothing, op, "0")),
        [false; 6]
    );
    assert_eq!(
        operators.map(|op| compare(Value::Number(2), op, "norm")),
        [false; 6]
    );
    assert!(!compare(Value::Number(2), "sideways", "2"));
    assert!(!holds(&Value::Number(2), &test_of(&[("op", "equ")])));
}

#[test]
fn nothing_is_chosen_from_outside_the_tree_or_by_no_links() {
    let data = levels();
    let found = tree(&data);
    assert_eq!(
        chosen(&found, DOC, &Selector::default()),
        Vec::<usize>::new()
    );
    assert_eq!(select(&found, 99, &[("axis", "self")]), Vec::<usize>::new());
    assert_eq!(
        function(&found, Context::at(99), &[("func", "cnt")]),
        Value::Nothing
    );
    assert_eq!(
        function(&found, Context::at(DOC), &[("func", "sideways")]),
        Value::Nothing
    );
    let empty = DataModel::default();
    assert_eq!(
        select(&tree(&empty), 0, &[("axis", "self")]),
        Vec::<usize>::new()
    );
}

#[test]
fn a_cycle_outside_the_root_is_walked_once() {
    let cyclic = data(
        &[PointTypeMember::Node, PointTypeMember::Node],
        &[(0, 1, None, None), (1, 0, None, None)],
    );
    let found = tree(&cyclic);
    assert_eq!(found.root, None);
    assert_eq!(select(&found, 0, &[("axis", "des")]), vec![1]);
    assert_eq!(select(&found, 0, &[("axis", "ancst")]), Vec::<usize>::new());
    assert_eq!(
        function(
            &found,
            Context::at(0),
            &[("func", "maxDepth"), ("axis", "self")]
        ),
        Value::Number(2)
    );
}
