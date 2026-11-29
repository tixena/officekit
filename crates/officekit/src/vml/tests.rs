use alloc::borrow::ToOwned as _;
use alloc::boxed::Box;

use officekit_markup::common_simple_types::BooleanValue;
use officekit_markup::vml::{
    DocumentBackground, LineStrokeSettings, MultiplePathLine, MultiplePathLineContent, Oval,
    Rectangle, SetOfFormulas, ShadowEffect, ShapeDefinition, ShapeDefinitionContent,
    ShapeElementContent, ShapeFillProperties, ShapeGroup, ShapeGroupContent, ShapePath,
    ShapeTemplate, SingleFormula,
};

use super::{
    Command, Inputs, Parameter, Stated, Step, Toggle, TypedShape, VmlOutline, filled, formulas,
    miter_limit, opacity, outline, path_steps, shapetype, stroked,
};
use crate::drawing::geometry::{OutlinePath, PathCommand, PathFill, Point};

fn truth(text: &str) -> BooleanValue {
    BooleanValue::from(text.to_owned())
}

fn fill(on: Option<&str>) -> ShapeFillProperties {
    let mut fill = ShapeFillProperties::default();
    fill.on = on.map(truth);
    fill
}

fn stroke(on: Option<&str>) -> LineStrokeSettings {
    let mut stroke = LineStrokeSettings::default();
    stroke.on = on.map(truth);
    stroke
}

/// A `v:rect` with `filled` and, for each item of `fills`, a `v:fill` with that `on`.
fn rectangle(attribute: Option<&str>, fills: &[Option<&str>]) -> Rectangle {
    let mut rectangle = Rectangle::default();
    rectangle.filled = attribute.map(truth);
    rectangle.content = fills
        .iter()
        .map(|&on| ShapeElementContent::from(fill(on)))
        .collect();
    rectangle
}

/// A `v:shape` with `stroked` and, for each item of `strokes`, a `v:stroke` with that `on`.
fn shape(attribute: Option<&str>, strokes: &[Option<&str>]) -> ShapeDefinition {
    let mut shape = ShapeDefinition::default();
    shape.stroked = attribute.map(truth);
    shape.content = strokes
        .iter()
        .map(|&on| ShapeDefinitionContent::from(stroke(on)))
        .collect();
    shape
}

#[test]
fn each_form_of_an_opacity_states_the_same_fraction() {
    for text in [".5", "0.5", "50%", "32768f"] {
        assert_eq!(opacity(Some(text)), Stated::Value(50_000), "{text}");
    }
    for text in [".8", "80%", "52429f"] {
        assert_eq!(opacity(Some(text)), Stated::Value(80_000), "{text}");
    }
    for text in ["1", "1.0", "100%", "65536f"] {
        assert_eq!(opacity(Some(text)), Stated::Value(100_000), "{text}");
    }
    for text in ["0", "0%", "0f", ".0"] {
        assert_eq!(opacity(Some(text)), Stated::Value(0), "{text}");
    }
    assert_eq!(opacity(Some(".25")), Stated::Value(25_000));
    assert_eq!(opacity(Some("12.5%")), Stated::Value(12_500));
}

#[test]
fn an_opacity_is_read_to_the_nearest_thousandth_of_a_percent() {
    assert_eq!(opacity(Some(".333335")), Stated::Value(33_334));
    assert_eq!(opacity(Some(".333334999")), Stated::Value(33_333));
    assert_eq!(opacity(Some("33.3335%")), Stated::Value(33_334));
    assert_eq!(opacity(Some("1f")), Stated::Value(2));
}

#[test]
fn an_absent_opacity_is_opaque() {
    assert_eq!(opacity(None), Stated::Value(100_000));
}

#[test]
fn an_opacity_in_no_form_or_outside_zero_to_one_is_unstated() {
    for text in [
        "", "abc", ".", "%", "f", "-.5", "+.5", "1.5", "150%", "65537f", "1.5f", "5e-1", " .5",
        "50 %", "0x10",
    ] {
        assert_eq!(opacity(Some(text)), Stated::Unstated, "{text}");
    }
}

#[test]
fn the_opacity_of_a_fill_a_stroke_a_shadow_and_a_shape() {
    let mut fill = ShapeFillProperties::default();
    fill.opacity = Some(Box::from(".5"));
    fill.opacity2 = Some(Box::from("32768f"));
    assert_eq!(opacity(fill.opacity.as_deref()), Stated::Value(50_000));
    assert_eq!(opacity(fill.opacity2.as_deref()), Stated::Value(50_000));

    let mut line = LineStrokeSettings::default();
    line.opacity = Some(Box::from("50%"));
    assert_eq!(opacity(line.opacity.as_deref()), Stated::Value(50_000));
    assert_eq!(
        opacity(LineStrokeSettings::default().opacity.as_deref()),
        Stated::Value(100_000)
    );

    let mut shadow = ShadowEffect::default();
    shadow.opacity = Some(Box::from(".5"));
    assert_eq!(opacity(shadow.opacity.as_deref()), Stated::Value(50_000));

    let mut rectangle = Rectangle::default();
    rectangle.opacity = Some(Box::from("52429f"));
    assert_eq!(opacity(rectangle.opacity.as_deref()), Stated::Value(80_000));
    let mut definition = ShapeDefinition::default();
    definition.opacity = Some(Box::from(".25"));
    assert_eq!(
        opacity(definition.opacity.as_deref()),
        Stated::Value(25_000)
    );
    assert_eq!(
        opacity(Oval::default().opacity.as_deref()),
        Stated::Value(100_000)
    );
}

#[test]
fn a_miter_limit_is_the_stated_number_in_thousandths() {
    let mut line = LineStrokeSettings::default();
    line.miterlimit = Some(Box::from("2"));
    assert_eq!(miter_limit(line.miterlimit.as_deref()), Stated::Value(2000));
    assert_eq!(miter_limit(Some("2.5")), Stated::Value(2500));
    assert_eq!(miter_limit(Some("+3")), Stated::Value(3000));
    assert_eq!(miter_limit(Some("-1")), Stated::Value(-1000));
    assert_eq!(miter_limit(Some(".0005")), Stated::Value(1));
    assert_eq!(miter_limit(Some("-.0005")), Stated::Value(-1));
    assert_eq!(miter_limit(Some("10.")), Stated::Value(10_000));
}

#[test]
fn an_absent_miter_limit_is_eight() {
    assert_eq!(miter_limit(None), Stated::Value(8000));
    assert_eq!(
        miter_limit(LineStrokeSettings::default().miterlimit.as_deref()),
        Stated::Value(8000)
    );
}

#[test]
fn a_miter_limit_that_is_no_decimal_is_unstated() {
    for text in ["", "abc", ".", "-", "1e3", "8pt", "--1", " 8"] {
        assert_eq!(miter_limit(Some(text)), Stated::Unstated, "{text}");
    }
}

#[test]
fn a_shape_with_no_fill_child_is_filled_as_its_attribute_states() {
    assert_eq!(filled(&rectangle(None, &[])), Toggle::Decided(true));
    assert_eq!(filled(&rectangle(Some("t"), &[])), Toggle::Decided(true));
    assert_eq!(filled(&rectangle(Some("f"), &[])), Toggle::Decided(false));
    assert_eq!(
        filled(&rectangle(Some("false"), &[])),
        Toggle::Decided(false)
    );
    assert_eq!(
        filled(&rectangle(Some("maybe"), &[])),
        Toggle::Decided(true)
    );
}

#[test]
fn a_fill_child_that_states_on_overrides_the_shape() {
    assert_eq!(
        filled(&rectangle(Some("f"), &[Some("t")])),
        Toggle::Decided(true)
    );
    assert_eq!(
        filled(&rectangle(Some("true"), &[Some("false")])),
        Toggle::Decided(false)
    );
    assert_eq!(
        filled(&rectangle(None, &[Some("f")])),
        Toggle::Decided(false)
    );
}

#[test]
fn a_fill_child_without_on_against_an_unfilled_shape_is_open() {
    assert_eq!(
        filled(&rectangle(Some("f"), &[None])),
        Toggle::Open {
            child: true,
            shape: false,
        }
    );
    assert_eq!(
        filled(&rectangle(Some("t"), &[None])),
        Toggle::Decided(true)
    );
    assert_eq!(filled(&rectangle(None, &[None])), Toggle::Decided(true));
}

#[test]
fn the_first_fill_child_is_the_one_read() {
    assert_eq!(
        filled(&rectangle(None, &[Some("f"), Some("t")])),
        Toggle::Decided(false)
    );
}

#[test]
fn a_shape_is_stroked_from_its_attribute_and_its_stroke_child() {
    assert_eq!(stroked(&shape(None, &[])), Toggle::Decided(true));
    assert_eq!(stroked(&shape(Some("f"), &[])), Toggle::Decided(false));
    assert_eq!(
        stroked(&shape(Some("true"), &[Some("false")])),
        Toggle::Decided(false)
    );
    assert_eq!(
        stroked(&shape(Some("false"), &[Some("t")])),
        Toggle::Decided(true)
    );
    assert_eq!(stroked(&shape(Some("t"), &[None])), Toggle::Decided(true));
    assert_eq!(
        stroked(&shape(Some("f"), &[None])),
        Toggle::Open {
            child: true,
            shape: false,
        }
    );
}

#[test]
fn a_stroke_child_of_a_rectangle_decides_its_stroke() {
    let mut rectangle = Rectangle::default();
    rectangle.stroked = Some(truth("t"));
    rectangle.content = vec![ShapeElementContent::from(stroke(Some("f")))];
    assert_eq!(stroked(&rectangle), Toggle::Decided(false));
    assert_eq!(filled(&rectangle), Toggle::Decided(true));
}

#[test]
fn a_polyline_a_group_and_a_background_read_their_fill_child() {
    let mut polyline = MultiplePathLine::default();
    polyline.filled = Some(truth("t"));
    polyline.content = vec![MultiplePathLineContent::from(fill(Some("f")))];
    assert_eq!(filled(&polyline), Toggle::Decided(false));

    let mut group = ShapeGroup::default();
    group.filled = Some(truth("f"));
    group.content = vec![ShapeGroupContent::from(fill(Some("t")))];
    assert_eq!(filled(&group), Toggle::Decided(true));

    let mut background = DocumentBackground::default();
    background.filled = Some(truth("f"));
    assert_eq!(filled(&background), Toggle::Decided(false));
    background.shape_fill_properties = Some(Box::new(fill(None)));
    assert_eq!(
        filled(&background),
        Toggle::Open {
            child: true,
            shape: false,
        }
    );
}

/// A `v:shapetype` with `id`, `filled`, `stroked`, and the `v:fill` and `v:stroke` children given.
fn template(
    id: &str,
    toggles: [Option<&str>; 2],
    fill: Option<ShapeFillProperties>,
    stroke: Option<LineStrokeSettings>,
) -> ShapeTemplate {
    let mut template = ShapeTemplate::default();
    template.id = Some(Box::from(id));
    template.filled = toggles[0].map(truth);
    template.stroked = toggles[1].map(truth);
    template.content = fill
        .map(ShapeElementContent::from)
        .into_iter()
        .chain(stroke.map(ShapeElementContent::from))
        .collect();
    template
}

/// A `v:shape` of `type`, with `filled`, `stroked`, and the `v:fill` and `v:stroke` children given.
fn typed(
    r#type: Option<&str>,
    toggles: [Option<&str>; 2],
    fill: Option<ShapeFillProperties>,
    stroke: Option<LineStrokeSettings>,
) -> ShapeDefinition {
    let mut shape = ShapeDefinition::default();
    shape.r#type = r#type.map(Box::from);
    shape.filled = toggles[0].map(truth);
    shape.stroked = toggles[1].map(truth);
    shape.content = fill
        .map(ShapeDefinitionContent::from)
        .into_iter()
        .chain(stroke.map(ShapeDefinitionContent::from))
        .collect();
    shape
}

#[test]
fn a_type_names_the_shapetype_with_its_id() {
    let types = [
        template("mytype", [None; 2], None, None),
        template("_x0000_t202", [Some("f"), None], None, None),
        template("_x0000_t202", [Some("t"), None], None, None),
    ];
    let shape = typed(Some("#_x0000_t202"), [None; 2], None, None);
    assert_eq!(shapetype(&shape, &types), Some(&types[1]));
    let bare = typed(Some("mytype"), [None; 2], None, None);
    assert_eq!(shapetype(&bare, &types), Some(&types[0]));
    assert_eq!(TypedShape::new(&shape, &types).shapetype(), Some(&types[1]));
    assert_eq!(TypedShape::new(&shape, &types).shape(), &shape);
}

#[test]
fn a_type_that_names_no_shapetype_resolves_to_none() {
    let types = [template("_x0000_t75", [None; 2], None, None)];
    for named in [
        Some("#_x0000_t202"),
        Some("#"),
        Some(""),
        Some("##_x0000_t75"),
        None,
    ] {
        let shape = typed(named, [None; 2], None, None);
        assert_eq!(shapetype(&shape, &types), None, "{named:?}");
    }
    assert_eq!(
        shapetype(&typed(Some("#_x0000_t75"), [None; 2], None, None), &[]),
        None
    );
}

#[test]
fn a_shape_with_no_attribute_and_no_child_takes_the_shapetypes() {
    let types = [
        template("off", [Some("f"), Some("false")], None, None),
        template(
            "children",
            [None; 2],
            Some(fill(Some("f"))),
            Some(stroke(Some("f"))),
        ),
        template("open", [Some("f"); 2], Some(fill(None)), Some(stroke(None))),
    ];
    let off = typed(Some("#off"), [None; 2], None, None);
    assert_eq!(
        filled(&TypedShape::new(&off, &types)),
        Toggle::Decided(false)
    );
    assert_eq!(
        stroked(&TypedShape::new(&off, &types)),
        Toggle::Decided(false)
    );

    let children = typed(Some("#children"), [None; 2], None, None);
    assert_eq!(
        filled(&TypedShape::new(&children, &types)),
        Toggle::Decided(false)
    );
    assert_eq!(
        stroked(&TypedShape::new(&children, &types)),
        Toggle::Decided(false)
    );

    let open = typed(Some("#open"), [None; 2], None, None);
    let unstated_on = Toggle::Open {
        child: true,
        shape: false,
    };
    assert_eq!(filled(&TypedShape::new(&open, &types)), unstated_on);
    assert_eq!(stroked(&TypedShape::new(&open, &types)), unstated_on);
}

#[test]
fn the_shapes_own_attribute_or_child_wins_where_stated() {
    let types = [
        template("off", [Some("f"); 2], None, None),
        template(
            "children",
            [None; 2],
            Some(fill(Some("f"))),
            Some(stroke(Some("f"))),
        ),
    ];
    let attribute = typed(Some("#off"), [Some("t"); 2], None, None);
    assert_eq!(
        filled(&TypedShape::new(&attribute, &types)),
        Toggle::Decided(true)
    );
    assert_eq!(
        stroked(&TypedShape::new(&attribute, &types)),
        Toggle::Decided(true)
    );

    let child = typed(
        Some("#children"),
        [None; 2],
        Some(fill(Some("t"))),
        Some(stroke(Some("true"))),
    );
    assert_eq!(
        filled(&TypedShape::new(&child, &types)),
        Toggle::Decided(true)
    );
    assert_eq!(
        stroked(&TypedShape::new(&child, &types)),
        Toggle::Decided(true)
    );

    let own_on_against_attribute = typed(
        Some("#off"),
        [None; 2],
        Some(fill(Some("t"))),
        Some(stroke(Some("t"))),
    );
    assert_eq!(
        filled(&TypedShape::new(&own_on_against_attribute, &types)),
        Toggle::Decided(true)
    );
    assert_eq!(
        stroked(&TypedShape::new(&own_on_against_attribute, &types)),
        Toggle::Decided(true)
    );
}

#[test]
fn each_property_not_stated_on_the_shape_comes_from_the_shapetype() {
    let types = [template(
        "children",
        [Some("t"); 2],
        Some(fill(Some("f"))),
        Some(stroke(Some("f"))),
    )];
    let child_without_on = typed(
        Some("#children"),
        [None; 2],
        Some(fill(None)),
        Some(stroke(None)),
    );
    assert_eq!(
        filled(&TypedShape::new(&child_without_on, &types)),
        Toggle::Decided(false)
    );
    assert_eq!(
        stroked(&TypedShape::new(&child_without_on, &types)),
        Toggle::Decided(false)
    );

    let attribute_only = typed(Some("#children"), [Some("t"); 2], None, None);
    assert_eq!(
        filled(&TypedShape::new(&attribute_only, &types)),
        Toggle::Decided(false)
    );

    let no_value = typed(
        Some("#children"),
        [Some("maybe"); 2],
        Some(fill(Some("maybe"))),
        None,
    );
    assert_eq!(
        filled(&TypedShape::new(&no_value, &types)),
        Toggle::Decided(false)
    );
}

#[test]
fn a_fill_and_stroke_attribute_comes_from_the_shapetypes_child_where_the_shape_states_none() {
    let mut type_fill = fill(None);
    type_fill.opacity = Some(Box::from(".5"));
    let mut type_stroke = stroke(None);
    type_stroke.opacity = Some(Box::from("25%"));
    type_stroke.miterlimit = Some(Box::from("2"));
    let types = [template("t", [None; 2], Some(type_fill), Some(type_stroke))];

    let bare = typed(Some("#t"), [None; 2], None, None);
    let bare_typed = TypedShape::new(&bare, &types);
    assert_eq!(
        opacity(bare_typed.fill_attribute(|fill| fill.opacity.as_deref())),
        Stated::Value(50_000)
    );
    assert_eq!(
        opacity(bare_typed.stroke_attribute(|stroke| stroke.opacity.as_deref())),
        Stated::Value(25_000)
    );
    assert_eq!(
        miter_limit(bare_typed.stroke_attribute(|stroke| stroke.miterlimit.as_deref())),
        Stated::Value(2000)
    );

    let silent = typed(Some("#t"), [None; 2], Some(fill(None)), Some(stroke(None)));
    let silent_typed = TypedShape::new(&silent, &types);
    assert_eq!(
        opacity(silent_typed.fill_attribute(|fill| fill.opacity.as_deref())),
        Stated::Value(50_000)
    );
    assert_eq!(
        miter_limit(silent_typed.stroke_attribute(|stroke| stroke.miterlimit.as_deref())),
        Stated::Value(2000)
    );

    let mut own_fill = fill(None);
    own_fill.opacity = Some(Box::from("80%"));
    let mut own_stroke = stroke(None);
    own_stroke.miterlimit = Some(Box::from("3"));
    let stated = typed(Some("#t"), [None; 2], Some(own_fill), Some(own_stroke));
    let stated_typed = TypedShape::new(&stated, &types);
    assert_eq!(
        opacity(stated_typed.fill_attribute(|fill| fill.opacity.as_deref())),
        Stated::Value(80_000)
    );
    assert_eq!(
        opacity(stated_typed.stroke_attribute(|stroke| stroke.opacity.as_deref())),
        Stated::Value(25_000)
    );
    assert_eq!(
        miter_limit(stated_typed.stroke_attribute(|stroke| stroke.miterlimit.as_deref())),
        Stated::Value(3000)
    );
}

#[test]
fn a_shape_with_no_type_or_an_undefined_one_reads_as_it_does_alone() {
    let mut type_fill = fill(Some("f"));
    type_fill.opacity = Some(Box::from(".5"));
    let mut type_stroke = stroke(Some("f"));
    type_stroke.miterlimit = Some(Box::from("2"));
    let types = [template(
        "_x0000_t75",
        [Some("f"); 2],
        Some(type_fill),
        Some(type_stroke),
    )];
    let ons = [None, Some("t"), Some("f"), Some("maybe")];
    for named in [None, Some("#_x0000_t202"), Some("#_x0000_t1")] {
        for attribute in ons {
            for child in [None, Some(None), Some(Some("t")), Some(Some("f"))] {
                let shape = typed(named, [attribute; 2], child.map(fill), child.map(stroke));
                let alone = TypedShape::new(&shape, &types);
                assert_eq!(alone.shapetype(), None);
                assert_eq!(
                    filled(&alone),
                    filled(&shape),
                    "{named:?} {attribute:?} {child:?}"
                );
                assert_eq!(
                    stroked(&alone),
                    stroked(&shape),
                    "{named:?} {attribute:?} {child:?}"
                );
                assert_eq!(
                    opacity(alone.fill_attribute(|fill| fill.opacity.as_deref())),
                    Stated::Value(100_000)
                );
                assert_eq!(
                    miter_limit(alone.stroke_attribute(|stroke| stroke.miterlimit.as_deref())),
                    Stated::Value(8000)
                );
            }
        }
    }
}

/// The point at `x` and `y`.
const fn at(x: i64, y: i64) -> Point {
    Point { x, y }
}

/// A `v:formulas` with a `v:f` of each of `equations`.
fn formula_list(equations: &[&str]) -> SetOfFormulas {
    let mut list = SetOfFormulas::default();
    list.single_formula = equations
        .iter()
        .map(|&equation| {
            let mut formula = SingleFormula::default();
            formula.eqn = Some(Box::from(equation));
            formula
        })
        .collect();
    list
}

/// A `v:path` with `v` and `textboxrect`.
fn path_element(v: Option<&str>, textboxrect: Option<&str>) -> ShapePath {
    let mut path = ShapePath::default();
    path.v = v.map(Box::from);
    path.textboxrect = textboxrect.map(Box::from);
    path
}

/// A `v:shape` of `path`, `coordsize` and `adj`, with the formulas `equations` when there are any.
fn drawn_shape(
    path: Option<&str>,
    coordsize: Option<&str>,
    adj: Option<&str>,
    equations: &[&str],
) -> ShapeDefinition {
    let mut shape = ShapeDefinition::default();
    shape.path = path.map(Box::from);
    shape.coordsize = coordsize.map(Box::from);
    shape.adj = adj.map(Box::from);
    if !equations.is_empty() {
        shape
            .content
            .push(ShapeDefinitionContent::from(formula_list(equations)));
    }
    shape
}

/// The outline of `shape` with no shapetype.
fn alone(shape: &ShapeDefinition) -> Option<VmlOutline> {
    outline(&TypedShape::new(shape, &[]))
}

/// The outline of a shape of `path` alone, in a coordinate space of 21600 by 21600.
fn of_path(path: &str) -> Option<VmlOutline> {
    alone(&drawn_shape(Some(path), Some("21600,21600"), None, &[]))
}

/// The commands of the first path of a shape of `path` alone.
fn commands_of(path: &str) -> Vec<PathCommand> {
    of_path(path).unwrap().paths.remove(0).commands
}

/// A path of `commands`, filled and stroked.
const fn plain(commands: Vec<PathCommand>) -> OutlinePath {
    OutlinePath {
        commands,
        fill: PathFill::Norm,
        stroke: true,
    }
}

/// The controls and the end of a cubic curve; `None` for any other command.
const fn cubic(command: PathCommand) -> Option<[Point; 3]> {
    match command {
        PathCommand::CubicTo {
            control_1,
            control_2,
            end,
        } => Some([control_1, control_2, end]),
        PathCommand::QuadTo {
            control: _control,
            end: _end,
        } => None,
        PathCommand::Close | PathCommand::LineTo(_) | PathCommand::MoveTo(_) => None,
    }
}

/// Whether the middle of the cubic curve from `start` is within one unit of the circle of
/// `centre` and `radius`: eight times the middle is P0 + 3 P1 + 3 P2 + P3.
fn middle_on_circle(start: Point, curve: [Point; 3], centre: Point, radius: i64) -> bool {
    let [control_1, control_2, end] = curve;
    let across = start.x + 3 * control_1.x + 3 * control_2.x + end.x - 8 * centre.x;
    let down = start.y + 3 * control_1.y + 3 * control_2.y + end.y - 8 * centre.y;
    let distance = across * across + down * down;
    (8 * (radius - 1)).pow(2) <= distance && distance <= (8 * (radius + 1)).pow(2)
}

/// The inputs of a shape of 21600 by 21600 with no adjust value.
const fn plain_inputs() -> Inputs<'static> {
    Inputs {
        adjust: [0; 8],
        filled: true,
        limo: None,
        origin: at(0, 0),
        size: at(21_600, 21_600),
        stroked: true,
    }
}

#[test]
fn the_sample_works_out_its_formulas_and_its_omitted_parameters() {
    let shape = drawn_shape(
        Some("m@0,l@1,,21600,21600,,21600xe"),
        Some("21600,21600"),
        Some("5400"),
        &["val #0", "sum 21600 0 @0"],
    );
    let found = alone(&shape).unwrap();
    let first = 5400;
    let second = 21_600 - first;
    assert_eq!(found.size, at(21_600, 21_600));
    assert_eq!(found.origin, at(0, 0));
    assert_eq!(
        found.paths,
        [plain(vec![
            PathCommand::MoveTo(at(first, 0)),
            PathCommand::LineTo(at(second, 0)),
            PathCommand::LineTo(at(21_600, 21_600)),
            PathCommand::LineTo(at(0, 21_600)),
            PathCommand::Close,
        ])]
    );
    assert_eq!(found.text_rectangles, [[0, 0, 21_600, 21_600]]);
}

#[test]
fn a_shape_takes_the_path_the_formulas_and_the_coordsize_of_its_shapetype() {
    let mut template = ShapeTemplate::default();
    template.id = Some(Box::from("arrow"));
    template.coordsize = Some(Box::from("21600,21600"));
    template.adj = Some(Box::from("5400"));
    template.path = Some(Box::from("m@0,l@1,,21600,21600,,21600xe"));
    template.content = vec![ShapeElementContent::from(formula_list(&[
        "val #0",
        "sum 21600 0 @0",
    ]))];
    let types = [template];

    let mut own = ShapeDefinition::default();
    own.r#type = Some(Box::from("#arrow"));
    own.adj = Some(Box::from("7000"));
    let found = outline(&TypedShape::new(&own, &types)).unwrap();
    let first = 7000;
    assert_eq!(found.size, at(21_600, 21_600));
    assert_eq!(
        found.paths,
        [plain(vec![
            PathCommand::MoveTo(at(first, 0)),
            PathCommand::LineTo(at(21_600 - first, 0)),
            PathCommand::LineTo(at(21_600, 21_600)),
            PathCommand::LineTo(at(0, 21_600)),
            PathCommand::Close,
        ])]
    );

    let mut bare = ShapeDefinition::default();
    bare.r#type = Some(Box::from("#arrow"));
    let from_template = outline(&TypedShape::new(&bare, &types)).unwrap();
    assert_eq!(
        from_template.paths[0].commands[1],
        PathCommand::LineTo(at(21_600 - 5400, 0))
    );
}

#[test]
fn each_adjust_value_is_the_shapes_else_the_shapetypes_else_zero() {
    let mut template = ShapeTemplate::default();
    template.id = Some(Box::from("t"));
    template.adj = Some(Box::from("5400,100"));
    template.path = Some(Box::from("m#0,#1l#2,0e"));
    let types = [template];
    let mut own = ShapeDefinition::default();
    own.r#type = Some(Box::from("#t"));
    own.adj = Some(Box::from(" , 200"));
    let found = outline(&TypedShape::new(&own, &types)).unwrap();
    assert_eq!(
        found.paths[0].commands,
        [
            PathCommand::MoveTo(at(5400, 200)),
            PathCommand::LineTo(at(0, 0))
        ]
    );

    own.adj = Some(Box::from("1.5"));
    assert_eq!(outline(&TypedShape::new(&own, &types)), None);
}

#[test]
fn the_path_is_the_shapes_path_element_then_its_attribute_then_the_shapetypes_the_same_way() {
    let mut template = ShapeTemplate::default();
    template.id = Some(Box::from("t"));
    let mut own = ShapeDefinition::default();
    own.r#type = Some(Box::from("#t"));
    let first_move = |shape: &ShapeDefinition, templates: &[ShapeTemplate]| {
        outline(&TypedShape::new(shape, templates)).unwrap().paths[0].commands[0]
    };

    template.content = vec![ShapeElementContent::from(path_element(Some("m4,4e"), None))];
    assert_eq!(
        first_move(&own, &[template.clone()]),
        PathCommand::MoveTo(at(4, 4))
    );

    template.path = Some(Box::from("m3,3e"));
    let types = [template];
    assert_eq!(first_move(&own, &types), PathCommand::MoveTo(at(4, 4)));

    own.path = Some(Box::from("m1,1e"));
    assert_eq!(first_move(&own, &types), PathCommand::MoveTo(at(1, 1)));

    own.content = vec![ShapeDefinitionContent::from(path_element(
        Some("m2,2e"),
        None,
    ))];
    assert_eq!(first_move(&own, &types), PathCommand::MoveTo(at(2, 2)));
}

#[test]
fn a_path_element_without_v_leaves_the_path_attribute_of_its_own_element() {
    let mut own = drawn_shape(Some("m1,1e"), None, None, &[]);
    own.content = vec![ShapeDefinitionContent::from(path_element(None, None))];
    assert_eq!(
        alone(&own).unwrap().paths[0].commands[0],
        PathCommand::MoveTo(at(1, 1))
    );
}

#[test]
fn a_picture_shapetype_works_out_its_line_width_from_whether_the_line_is_drawn() {
    let mut template = ShapeTemplate::default();
    template.id = Some(Box::from("_x0000_t75"));
    template.coordsize = Some(Box::from("21600,21600"));
    template.path = Some(Box::from("m@4@5l@4@11@9@11@9@5xe"));
    template.filled = Some(truth("f"));
    template.stroked = Some(truth("f"));
    template.content = vec![
        ShapeElementContent::from(stroke(None)),
        ShapeElementContent::from(formula_list(&[
            "if lineDrawn pixelLineWidth 0",
            "sum @0 1 0",
            "sum 0 0 @1",
            "prod @2 1 2",
            "prod @3 21600 pixelWidth",
            "prod @3 21600 pixelHeight",
            "sum @0 0 1",
            "prod @6 1 2",
            "prod @7 21600 pixelWidth",
            "sum @8 21600 0",
            "prod @7 21600 pixelHeight",
            "sum @10 21600 0",
        ])),
        ShapeElementContent::from(path_element(None, None)),
    ];
    let types = [template];
    let mut own = ShapeDefinition::default();
    own.r#type = Some(Box::from("#_x0000_t75"));

    let rectangle_of = |drawn: i64| {
        let third = (-(drawn + 1) + 1).div_euclid(2);
        let seventh = (drawn - 1 + 1).div_euclid(2);
        let (low, high) = (third, seventh + 21_600);
        plain(vec![
            PathCommand::MoveTo(at(low, low)),
            PathCommand::LineTo(at(low, high)),
            PathCommand::LineTo(at(high, high)),
            PathCommand::LineTo(at(high, low)),
            PathCommand::Close,
        ])
    };

    own.stroked = Some(truth("t"));
    assert_eq!(
        outline(&TypedShape::new(&own, &types)).unwrap().paths,
        [rectangle_of(1)]
    );

    own.stroked = Some(truth("f"));
    own.content = vec![ShapeDefinitionContent::from(stroke(Some("f")))];
    assert_eq!(
        outline(&TypedShape::new(&own, &types)).unwrap().paths,
        [rectangle_of(0)]
    );
}

#[test]
fn an_absent_coordsize_is_1000_by_1000_and_an_absent_coordorigin_0_0() {
    let shape = drawn_shape(Some("m0,0e"), None, None, &[]);
    let found = alone(&shape).unwrap();
    assert_eq!(found.size, at(1000, 1000));
    assert_eq!(found.origin, at(0, 0));
    assert_eq!(found.text_rectangles, [[0, 0, 1000, 1000]]);

    let mut placed = drawn_shape(Some("m0,0e"), Some("200 100"), None, &[]);
    placed.coordorigin = Some(Box::from("-100,-50"));
    let moved = alone(&placed).unwrap();
    assert_eq!(moved.size, at(200, 100));
    assert_eq!(moved.origin, at(-100, -50));
    assert_eq!(moved.text_rectangles, [[-100, -50, -100 + 200, -50 + 100]]);

    for coordsize in ["21600", "21600,21600,1", "@0,1", "21600pt,1"] {
        let unread = drawn_shape(Some("m0,0e"), Some(coordsize), None, &[]);
        assert_eq!(alone(&unread), None, "{coordsize}");
    }
}

#[test]
fn relative_commands_move_from_the_current_point() {
    assert_eq!(
        commands_of("m10,10r5,0,0,5xe"),
        [
            PathCommand::MoveTo(at(10, 10)),
            PathCommand::LineTo(at(10 + 5, 10)),
            PathCommand::LineTo(at(10 + 5, 10 + 5)),
            PathCommand::Close,
        ]
    );
    assert_eq!(
        commands_of("t5,5,5,5 l 0,0"),
        [
            PathCommand::MoveTo(at(5, 5)),
            PathCommand::MoveTo(at(5 + 5, 5 + 5)),
            PathCommand::LineTo(at(0, 0)),
        ]
    );
    assert_eq!(
        commands_of("m10,10c20,10,30,20,30,30v0,10,10,10,10,0e"),
        [
            PathCommand::MoveTo(at(10, 10)),
            PathCommand::CubicTo {
                control_1: at(20, 10),
                control_2: at(30, 20),
                end: at(30, 30),
            },
            PathCommand::CubicTo {
                control_1: at(30, 30 + 10),
                control_2: at(30 + 10, 30 + 10),
                end: at(30 + 10, 30),
            },
        ]
    );
}

#[test]
fn no_fill_and_no_stroke_mark_their_own_set_of_sub_paths() {
    let found = of_path("m,l10,nfe m,l,10nse").unwrap();
    assert_eq!(
        found.paths,
        [
            OutlinePath {
                commands: vec![
                    PathCommand::MoveTo(at(0, 0)),
                    PathCommand::LineTo(at(10, 0))
                ],
                fill: PathFill::None,
                stroke: true,
            },
            OutlinePath {
                commands: vec![
                    PathCommand::MoveTo(at(0, 0)),
                    PathCommand::LineTo(at(0, 10))
                ],
                fill: PathFill::Norm,
                stroke: false,
            },
        ]
    );
}

#[test]
fn each_operation_is_worked_out_with_its_rounding() {
    let degree: i64 = 1 << 16;
    let cases = [
        ("val 7", 7),
        ("sum 0 0 7", -7),
        // 7 * 1 / 2 is 3.5, a half up.
        ("prod 7 1 2", 4),
        ("prod @1 1 2", -3),
        // 4 / 3 is 1.33 and 5 / 3 is 1.67: to the nearest.
        ("prod 4 1 3", 1),
        ("product 5 1 3", 2),
        // 3.5 and -3.5, toward zero.
        ("mid 7 0", 3),
        ("mid @1 0", -3),
        ("abs @1", 7),
        ("min 3 @1", -7),
        ("max 3 @1", 3),
        ("if @1 1 2", 2),
        ("if 7 1 2", 1),
        // The square root of 9 + 16 + 144 is 13; of 2, 1.41.
        ("mod 3 4 12", 13),
        ("mod 1 1 0", 1),
        ("atan2 0 1", 90 * degree),
        ("atan2 @1 0", 180 * degree),
        // atan(1 / 2) is 26.565051 degrees, 1740967.19 fd.
        ("atan2 2 1", 1_740_967),
        ("sin 100 5898240", 100),
        // 10000 sin 45 degrees is 7071.07.
        ("sin 10000 2949120", 7071),
        ("sumangle 0 0 45", -45 * degree),
        ("sin 10000 @20", -7072),
        ("cos 100 11796480", -100),
        // 10000 cos 30 degrees is 8660.25.
        ("cos 10000 1966080", 8660),
        // 1000 * 3 / 5 and 1000 * 4 / 5; 1000 / the square root of 2 is 707.11.
        ("cosatan2 1000 3 4", 600),
        ("sinatan2 1000 3 4", 800),
        ("cosatan2 1000 1 1", 707),
        ("sqrt 16", 4),
        ("sqrt 17", 4),
        ("sumangle 5898240 90 45", 5_898_240 + (90 - 45) * degree),
        // 100 times the square root of 1 - 9 / 25 is 80; of 1 - 1 / 9, 94.28.
        ("ellipse 3 5 100", 80),
        ("ellipse 1 3 100", 94),
        // 1000 tan 30 degrees is 577.35.
        ("tan 1000 1966080", 577),
        ("sumangle 0 0 30", -30 * degree),
        ("tan 1000 @33", -578),
    ];
    let equations = cases.map(|(equation, _)| equation);
    let values = formulas(&equations, &plain_inputs()).unwrap();
    for ((equation, expected), found) in cases.iter().zip(values) {
        assert_eq!(found, *expected, "{equation}");
    }
}

#[test]
fn a_formula_names_width_height_and_the_other_names_in_any_case() {
    let inputs = Inputs {
        adjust: [0; 8],
        filled: false,
        limo: Some("30,40"),
        origin: at(-100, -50),
        size: at(201, 100),
        stroked: true,
    };
    let cases = [
        ("val width", 201),
        ("val height", 100),
        // -100 + 201 / 2 and -50 + 100 / 2, a half down.
        ("val xcenter", 0),
        ("val ycenter", 0),
        ("val hasfill", 0),
        ("val hasstroke", 1),
        ("val lineDrawn", 1),
        ("val LINEDRAWN", 1),
        ("val pixelWidth", 201),
        ("val PIXELHEIGHT", 100),
        ("val pixelLineWidth", 1),
        ("val emuwidth", 201),
        ("val emuheight", 100),
        ("val emuwidth2", 100),
        ("val emuheight2", 50),
        ("val xlimo", 30),
        ("val ylimo", 40),
    ];
    let equations = cases.map(|(equation, _)| equation);
    let values = formulas(&equations, &inputs).unwrap();
    for ((equation, expected), found) in cases.iter().zip(values) {
        assert_eq!(found, *expected, "{equation}");
    }
    for unread in ["val #8", "sum 1 2 3 4", "sum 1,2", "", "add 1 2"] {
        assert_eq!(formulas(&[unread], &inputs), None, "{unread}");
    }
    let unread_limo = Inputs {
        limo: Some("60pt,20pt"),
        ..inputs
    };
    assert_eq!(formulas(&["val xlimo"], &unread_limo), None);
    assert_eq!(formulas(&["val xlimo"], &plain_inputs()), Some(vec![0]));
}

#[test]
fn a_formula_that_names_itself_or_one_after_it_gives_no_outline() {
    assert_eq!(formulas(&["sum @0 1 0"], &plain_inputs()), None);
    assert_eq!(formulas(&["val @1", "val 1"], &plain_inputs()), None);
    assert_eq!(formulas(&["prod 1 1 0"], &plain_inputs()), None);
    assert_eq!(formulas(&["tan 1 5898240"], &plain_inputs()), None);
    assert_eq!(formulas(&["prod 65535 65535 1"], &plain_inputs()), None);
    let named_itself = drawn_shape(Some("m@0,0e"), None, None, &["sum @0 1 0"]);
    assert_eq!(alone(&named_itself), None);
    let past_the_list = drawn_shape(Some("m@2,0e"), None, None, &["val 1", "val 2"]);
    assert_eq!(alone(&past_the_list), None);
    let past_the_adjust_values = drawn_shape(Some("m#8,0e"), None, None, &[]);
    assert_eq!(alone(&past_the_adjust_values), None);
}

#[test]
fn a_path_that_cannot_be_read_gives_no_outline() {
    for path in [
        "m10",
        "z",
        "m0,0,0",
        "l1,2,3",
        "m1.5,2",
        "m1-2",
        "c1,2,3,4,5",
        "qb1,2",
        "qb1,2,3",
        "x,",
        "5 m0,0",
        "m@,0",
        "m0,0 \u{e9}",
    ] {
        assert_eq!(of_path(path), None, "{path}");
    }
}

#[test]
fn a_shape_with_no_path_has_no_outline() {
    assert_eq!(alone(&ShapeDefinition::default()), None);
    let mut template = ShapeTemplate::default();
    template.id = Some(Box::from("t"));
    let mut typed_shape = ShapeDefinition::default();
    typed_shape.r#type = Some(Box::from("#t"));
    assert_eq!(outline(&TypedShape::new(&typed_shape, &[template])), None);
}

#[test]
fn a_path_reads_commas_spaces_at_signs_and_omitted_parameters() {
    assert_eq!(
        path_steps("c 10,10,,,25,13"),
        path_steps("c 10,10,0,0,25,13")
    );
    assert_eq!(
        path_steps("m @1@4 l#0 -5"),
        Some(vec![
            Step {
                command: Command::MoveTo,
                parameters: vec![Parameter::Formula(1), Parameter::Formula(4)],
            },
            Step {
                command: Command::LineTo,
                parameters: vec![Parameter::Adjust(0), Parameter::Number(-5)],
            },
        ])
    );
    assert_eq!(
        path_steps("m 1,1 l 1,200, 200,200, 200,1 x e"),
        path_steps("m1,1l1,200,200,200,200,1xe")
    );
    assert_eq!(
        path_steps("nfnsxe"),
        Some(
            [
                Command::NoFill,
                Command::NoStroke,
                Command::Close,
                Command::End
            ]
            .map(|command| Step {
                command,
                parameters: Vec::new(),
            })
            .to_vec()
        )
    );
    assert_eq!(
        commands_of("m0,0hhl10,10Hie"),
        [
            PathCommand::MoveTo(at(0, 0)),
            PathCommand::LineTo(at(10, 10))
        ]
    );
}

#[test]
fn an_arc_is_cubic_curves_from_its_start_to_its_end_on_the_ellipse() {
    let radius = 10_800;
    let centre = at(radius, radius);
    let right = at(2 * radius, radius);
    let top = at(radius, 0);
    let left = at(0, radius);
    let bottom = at(radius, 2 * radius);

    let counterclockwise = commands_of("ar0,0,21600,21600,21600,10800,10800,0e");
    assert_eq!(counterclockwise.len(), 2);
    assert_eq!(counterclockwise[0], PathCommand::MoveTo(right));
    let [control_1, control_2, end] = cubic(counterclockwise[1]).unwrap();
    assert_eq!(end, top);
    assert_eq!(control_1.x, right.x);
    assert!(control_1.y < right.y);
    assert_eq!(control_2.y, top.y);
    assert!(control_2.x > top.x);
    assert!(middle_on_circle(
        right,
        [control_1, control_2, end],
        centre,
        radius
    ));

    let clockwise = commands_of("wr0,0,21600,21600,21600,10800,10800,0e");
    assert_eq!(clockwise[0], PathCommand::MoveTo(right));
    let curves: Vec<[Point; 3]> = clockwise[1..]
        .iter()
        .map(|&command| cubic(command).unwrap())
        .collect();
    assert_eq!(
        curves.iter().map(|&[_, _, last]| last).collect::<Vec<_>>(),
        [bottom, left, top]
    );
    let mut from = right;
    for curve in curves {
        assert!(middle_on_circle(from, curve, centre, radius));
        from = curve[2];
    }

    let from_the_pen = commands_of("m0,0at0,0,21600,21600,21600,10800,10800,0e");
    assert_eq!(from_the_pen[0], PathCommand::MoveTo(at(0, 0)));
    assert_eq!(from_the_pen[1], PathCommand::LineTo(right));
    assert_eq!(cubic(from_the_pen[2]).unwrap()[2], top);

    let towards_the_top = commands_of("m0,0wa0,0,21600,21600,21600,10800,10800,0e");
    assert_eq!(towards_the_top[1], PathCommand::LineTo(right));
    assert_eq!(towards_the_top.len(), 2 + 3);

    let whole = commands_of("ar0,0,21600,21600,21600,10800,21600,10800e");
    assert_eq!(
        whole[1..]
            .iter()
            .map(|&command| cubic(command).unwrap()[2])
            .collect::<Vec<_>>(),
        [top, left, bottom, right]
    );
}

#[test]
fn an_angle_ellipse_runs_counterclockwise_from_its_start_angle_to_its_end_angle() {
    let radius = 10_800;
    let degree: i64 = 1 << 16;
    let quarter = commands_of(&format!("m0,0ae10800,10800,10800,10800,0,{}e", 90 * degree));
    assert_eq!(quarter[1], PathCommand::LineTo(at(2 * radius, radius)));
    let curve = cubic(quarter[2]).unwrap();
    assert_eq!(quarter.len(), 3);
    assert_eq!(curve[2], at(radius, 0));
    assert!(middle_on_circle(
        at(2 * radius, radius),
        curve,
        at(radius, radius),
        radius
    ));

    let whole = commands_of(&format!("al10800,10800,10800,5400,0,{}e", 360 * degree));
    assert_eq!(whole[0], PathCommand::MoveTo(at(2 * radius, radius)));
    assert_eq!(
        whole[1..]
            .iter()
            .map(|&command| cubic(command).unwrap()[2])
            .collect::<Vec<_>>(),
        [
            at(radius, radius - 5400),
            at(0, radius),
            at(radius, radius + 5400),
            at(2 * radius, radius)
        ]
    );
}

#[test]
fn quadrants_turn_between_the_axes() {
    let radius = 10_800;
    let found = commands_of("m10800,0qx21600,10800,10800,21600,0,10800,10800,0xe");
    assert_eq!(found[0], PathCommand::MoveTo(at(radius, 0)));
    assert_eq!(found[5], PathCommand::Close);
    let curves: Vec<[Point; 3]> = found[1..5]
        .iter()
        .map(|&command| cubic(command).unwrap())
        .collect();
    let [first, second, third, fourth] = [curves[0], curves[1], curves[2], curves[3]];
    assert_eq!(first[2], at(2 * radius, radius));
    assert_eq!(first[0].y, 0);
    assert_eq!(first[1].x, 2 * radius);
    assert_eq!(second[2], at(radius, 2 * radius));
    assert_eq!(second[0].x, 2 * radius);
    assert_eq!(second[1].y, 2 * radius);
    assert_eq!(third[2], at(0, radius));
    assert_eq!(third[0].y, 2 * radius);
    assert_eq!(fourth[2], at(radius, 0));
    assert_eq!(fourth[0].x, 0);
    let mut from = at(radius, 0);
    for curve in curves {
        assert!(middle_on_circle(from, curve, at(radius, radius), radius));
        from = curve[2];
    }

    let vertical = commands_of("m0,10800qy10800,0e");
    let [control_1, control_2, end] = cubic(vertical[1]).unwrap();
    assert_eq!(end, at(radius, 0));
    assert_eq!(control_1.x, 0);
    assert_eq!(control_2.y, 0);
}

#[test]
fn quadratic_curves_end_halfway_between_their_control_points() {
    assert_eq!(
        commands_of("m0,0qb10,0,10,10,0,10e"),
        [
            PathCommand::MoveTo(at(0, 0)),
            PathCommand::QuadTo {
                control: at(10, 0),
                end: at(10, 10 / 2),
            },
            PathCommand::QuadTo {
                control: at(10, 10),
                end: at(0, 10),
            },
        ]
    );
    assert_eq!(
        commands_of("qb0,10,10,10,10,0x"),
        [
            PathCommand::MoveTo(at(10, 0)),
            PathCommand::QuadTo {
                control: at(0, 10),
                end: at(10 / 2, 10),
            },
            PathCommand::QuadTo {
                control: at(10, 10),
                end: at(10, 0),
            },
            PathCommand::Close,
        ]
    );
    assert_eq!(
        commands_of("qb0,10,10,0l20,20e"),
        [
            PathCommand::MoveTo(at(20, 20)),
            PathCommand::QuadTo {
                control: at(0, 10),
                end: at(10, 0),
            },
            PathCommand::LineTo(at(20, 20)),
            PathCommand::Close,
        ]
    );
}

#[test]
fn the_text_rectangles_are_the_path_elements_textboxrect_with_its_formulas() {
    let mut template = ShapeTemplate::default();
    template.id = Some(Box::from("t"));
    template.coordsize = Some(Box::from("21600,21600"));
    template.path = Some(Box::from("m@0,l@1,,21600,21600,,21600xe"));
    template.content = vec![
        ShapeElementContent::from(formula_list(&["val #0", "sum 21600 0 @0"])),
        ShapeElementContent::from(path_element(None, Some("@0,0,@1,21600"))),
    ];
    let types = [template];
    let mut own = ShapeDefinition::default();
    own.r#type = Some(Box::from("#t"));
    own.adj = Some(Box::from("5400"));
    let found = outline(&TypedShape::new(&own, &types)).unwrap();
    assert_eq!(found.text_rectangles, [[5400, 0, 21_600 - 5400, 21_600]]);

    own.content = vec![ShapeDefinitionContent::from(path_element(
        None,
        Some("0,0,10,10;@0 5 @1 ,"),
    ))];
    let several = outline(&TypedShape::new(&own, &types)).unwrap();
    assert_eq!(
        several.text_rectangles,
        [[0, 0, 10, 10], [5400, 5, 21_600 - 5400, 0]]
    );

    for unread in ["0,0,10", "0,0,10,10;", "@2,0,0,0", "a,b,c,d"] {
        own.content = vec![ShapeDefinitionContent::from(path_element(
            None,
            Some(unread),
        ))];
        let without = outline(&TypedShape::new(&own, &types)).unwrap();
        assert!(without.text_rectangles.is_empty(), "{unread}");
    }
}

#[test]
fn hasfill_and_hasstroke_follow_the_shapes_fill_and_stroke() {
    let mut shape = drawn_shape(
        Some("m@0,@1e"),
        None,
        None,
        &["val hasfill", "val hasstroke"],
    );
    shape.filled = Some(truth("f"));
    shape
        .content
        .push(ShapeDefinitionContent::from(stroke(None)));
    let found = alone(&shape).unwrap();
    assert_eq!(found.paths[0].commands, [PathCommand::MoveTo(at(0, 1))]);
}
