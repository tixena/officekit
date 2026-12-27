use alloc::borrow::{Cow, ToOwned as _};
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;

use officekit_markup::Spelling;
use officekit_markup::common_simple_types::BooleanValue;
use officekit_markup::drawing::{
    CompoundLineTypeMember, LineEndLength, LineEndLengthMember, LineEndType, LineEndTypeMember,
    LineEndWidth, LineEndWidthMember,
};
use officekit_markup::vml::read::shape_definition;
use officekit_markup::vml::{
    ArcSegment, BezierCurve, DocumentBackground, ImageData, ImageFile, ImageScalingBehavior,
    ImageScalingBehaviorMember, Line, LineStrokeSettings, MultiplePathLine,
    MultiplePathLineContent, Oval, Rectangle, RoundedRectangle, SetOfFormulas, ShadowEffect,
    ShadowType, ShapeDefinition, ShapeDefinitionContent, ShapeElementContent, ShapeFillProperties,
    ShapeFillType, ShapeFillTypeMember, ShapeGroup, ShapeGroupContent, ShapePath, ShapeTemplate,
    SingleFormula, StrokeArrowheadLength, StrokeArrowheadLengthMember, StrokeArrowheadType,
    StrokeArrowheadTypeMember, StrokeArrowheadWidth, StrokeArrowheadWidthMember, TextBox,
    TextLayoutPath,
};
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::parse::parse;

use super::{
    ClientAnchor, Command, ControlAlignment, ControlColor, ControlParagraph, ControlRun,
    ControlState, ControlText, Inputs, LegacyShape, LineEnd, Parameter, ShadowSource, Stated, Step,
    StrokeSource, Toggle, TypedShape, Visibility, VmlCoordinate, VmlFillKind, VmlFillLength,
    VmlFillPlacement, VmlFillSize, VmlFocusRectangle, VmlGradient, VmlImageAspect, VmlImageFill,
    VmlOutline, VmlPoint, VmlPoints, VmlShadow, VmlShadowDistance, VmlShadowKind, VmlShadowOffset,
    VmlSharePair, VmlStep, VmlUnit, arc, arc_of, arrow, client_anchor, color, control_state,
    control_text, curve, dash_stops, fill_image, fill_placement, filled, focus_rectangle, formulas,
    gradient, image_level, legacy_shape, legacy_shape_of, legacy_shapes_of, line, line_style,
    matches, miter_limit, opacity, outline, oval, path_steps, polyline, prints, round_rectangle,
    shadow, shapetype, stroke_fill, stroked, visibility, without_conditional_markers,
};
use crate::drawing::color::Rgba;
use crate::drawing::geometry::{OutlinePath, PathCommand, PathFill, Point};
use crate::drawing::shape::{DashStop, GradientStop};
use crate::parts::vml_drawing::RELATIONSHIP_TYPE;
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::Target;

const SHEET_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const VML_TYPE: &str = "application/vnd.openxmlformats-officedocument.vmlDrawing";
const RELATIONSHIP_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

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
fn an_angle_ellipse_runs_counterclockwise_from_its_start_angle_through_its_turn() {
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
fn an_angle_ellipse_turns_by_its_second_angle_from_its_first() {
    let degree: i64 = 1 << 16;
    let half = commands_of(&format!("al10800,10800,10800,10800,{0},{0}e", 180 * degree));
    assert_eq!(half[0], PathCommand::MoveTo(at(0, 10_800)));
    assert_eq!(
        half[1..]
            .iter()
            .map(|&command| cubic(command).unwrap()[2])
            .collect::<Vec<_>>(),
        [at(10_800, 21_600), at(21_600, 10_800)]
    );

    let quarter = commands_of(&format!(
        "m0,0ae10800,10800,10800,10800,{0},{0}e",
        90 * degree
    ));
    assert_eq!(quarter.len(), 3);
    assert_eq!(quarter[1], PathCommand::LineTo(at(10_800, 0)));
    assert_eq!(cubic(quarter[2]).unwrap()[2], at(0, 10_800));

    let still = commands_of(&format!("al10800,10800,10800,10800,{},0e", 90 * degree));
    assert_eq!(still, [PathCommand::MoveTo(at(10_800, 0))]);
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

/// The text of a value of the typed tree, as a Transitional file spells it.
fn spelled<T>(value: &T) -> Cow<'_, str>
where
    T: Spelling,
{
    value.spelling(ConformanceClass::Transitional)
}

/// The stops of `(dash, gap)` pairs.
fn dashes(pairs: &[(u32, u32)]) -> Vec<DashStop> {
    pairs
        .iter()
        .map(|&(dash, gap)| DashStop::new(dash, gap))
        .collect()
}

#[test]
fn a_series_gives_one_stop_for_each_pair_of_line_widths() {
    let mut line = LineStrokeSettings::default();
    line.dashstyle = Some(Box::from("0 2"));
    assert_eq!(
        dash_stops(line.dashstyle.as_deref()),
        dashes(&[(0, 200_000)])
    );
    line.dashstyle = Some(Box::from("4 2 1 2"));
    assert_eq!(
        dash_stops(line.dashstyle.as_deref()),
        dashes(&[(400_000, 200_000), (100_000, 200_000)])
    );
    assert_eq!(dash_stops(Some("1.5 .5")), dashes(&[(150_000, 50_000)]));
    assert_eq!(dash_stops(Some(" 3  1 ")), dashes(&[(300_000, 100_000)]));
}

#[test]
fn each_named_dash_style_gives_the_runs_of_its_msolinedashing_pattern() {
    let named: [(&str, &[(u32, u32)]); 11] = [
        ("solid", &[]),
        ("shortdash", &[(300_000, 100_000)]),
        ("shortdot", &[(100_000, 100_000)]),
        ("shortdashdot", &[(300_000, 100_000), (100_000, 100_000)]),
        (
            "shortdashdotdot",
            &[(300_000, 100_000), (100_000, 100_000), (100_000, 100_000)],
        ),
        ("dot", &[(100_000, 300_000)]),
        ("dash", &[(400_000, 300_000)]),
        ("longdash", &[(800_000, 300_000)]),
        ("dashdot", &[(400_000, 300_000), (100_000, 300_000)]),
        ("longdashdot", &[(800_000, 300_000), (100_000, 300_000)]),
        (
            "longdashdotdot",
            &[(800_000, 300_000), (100_000, 300_000), (100_000, 300_000)],
        ),
    ];
    for (name, expected) in named {
        let capital = format!("{}{}", name[..1].to_ascii_uppercase(), &name[1..]);
        for written in [name.to_owned(), name.to_ascii_uppercase(), capital] {
            let mut line = LineStrokeSettings::default();
            line.dashstyle = Some(Box::from(written.as_str()));
            assert_eq!(
                dash_stops(line.dashstyle.as_deref()),
                dashes(expected),
                "{written}"
            );
        }
    }
}

#[test]
fn an_odd_series_disregards_its_last_number() {
    assert_eq!(dash_stops(Some("1 2 3")), dashes(&[(100_000, 200_000)]));
    assert_eq!(dash_stops(Some("5")), []);
}

#[test]
fn no_style_an_unlisted_name_or_a_number_that_cannot_be_read_gives_no_dash() {
    assert_eq!(
        dash_stops(LineStrokeSettings::default().dashstyle.as_deref()),
        []
    );
    for text in ["wavy", "1 x", "1 2 x", "-1 2", "1,2", ""] {
        assert_eq!(dash_stops(Some(text)), [], "{text}");
    }
}

#[test]
fn a_colour_is_a_name_six_or_three_hexadecimal_digits_and_an_ignored_index() {
    let red = Some(Rgba::new(0xFF, 0, 0, 100_000));
    for text in [
        "red", "Red", "RED", "#ff0000", "#FF0000", "#f00", "red [10]",
    ] {
        assert_eq!(color(text), red, "{text}");
    }
    assert_eq!(
        color("#4f81bd [3204]"),
        Some(Rgba::new(0x4F, 0x81, 0xBD, 100_000))
    );
    for text in [
        "buttonFace [67]",
        "#ff00",
        "#ff00000",
        "#gg0000",
        "#+f+f+f",
        "ff0000",
        "fill darken(118)",
        "",
        "orange",
    ] {
        assert_eq!(color(text), None, "{text}");
    }
}

#[test]
fn each_of_the_sixteen_named_colours_has_the_value_part_4_gives_it() {
    let named = [
        ("black", [0x00, 0x00, 0x00]),
        ("silver", [0xC0, 0xC0, 0xC0]),
        ("gray", [0x80, 0x80, 0x80]),
        ("white", [0xFF, 0xFF, 0xFF]),
        ("maroon", [0x80, 0x00, 0x00]),
        ("red", [0xFF, 0x00, 0x00]),
        ("purple", [0x80, 0x00, 0x80]),
        ("fuchsia", [0xFF, 0x00, 0xFF]),
        ("green", [0x00, 0x80, 0x00]),
        ("lime", [0x00, 0xFF, 0x00]),
        ("olive", [0x80, 0x80, 0x00]),
        ("yellow", [0xFF, 0xFF, 0x00]),
        ("navy", [0x00, 0x00, 0x80]),
        ("blue", [0x00, 0x00, 0xFF]),
        ("teal", [0x00, 0x80, 0x80]),
        ("aqua", [0x00, 0xFF, 0xFF]),
    ];
    for (name, [red, green, blue]) in named {
        assert_eq!(
            color(name),
            Some(Rgba::new(red, green, blue, 100_000)),
            "{name}"
        );
    }
}

/// A `v:stroke` with the `endarrow`, `endarrowwidth` and `endarrowlength` given.
fn end_arrow(
    kind: Option<StrokeArrowheadType>,
    width: Option<StrokeArrowheadWidth>,
    length: Option<StrokeArrowheadLength>,
) -> LineStrokeSettings {
    let mut line = LineStrokeSettings::default();
    line.endarrow = kind;
    line.endarrowwidth = width;
    line.endarrowlength = length;
    line
}

/// What `arrow` gives for the end arrow of `line`.
fn end_of(line: &LineStrokeSettings) -> Option<LineEnd> {
    arrow(
        line.endarrow.as_ref().map(spelled).as_deref(),
        line.endarrowwidth.as_ref().map(spelled).as_deref(),
        line.endarrowlength.as_ref().map(spelled).as_deref(),
    )
}

/// The line end of `kind`, `width` and `length`.
fn line_end(
    kind: LineEndTypeMember,
    width: LineEndWidthMember,
    length: LineEndLengthMember,
) -> LineEnd {
    LineEnd {
        kind: LineEndType::from(kind),
        length: LineEndLength::from(length),
        width: LineEndWidth::from(width),
    }
}

#[test]
fn each_arrow_is_the_drawingml_end_of_its_name_with_each_width_and_length() {
    let kinds = [
        (
            StrokeArrowheadTypeMember::Block,
            LineEndTypeMember::Triangle,
        ),
        (
            StrokeArrowheadTypeMember::Classic,
            LineEndTypeMember::Stealth,
        ),
        (
            StrokeArrowheadTypeMember::Diamond,
            LineEndTypeMember::Diamond,
        ),
        (StrokeArrowheadTypeMember::Oval, LineEndTypeMember::Oval),
        (StrokeArrowheadTypeMember::Open, LineEndTypeMember::Arrow),
    ];
    let widths = [
        (StrokeArrowheadWidthMember::Narrow, LineEndWidthMember::Sm),
        (StrokeArrowheadWidthMember::Medium, LineEndWidthMember::Med),
        (StrokeArrowheadWidthMember::Wide, LineEndWidthMember::Lg),
    ];
    let lengths = [
        (StrokeArrowheadLengthMember::Short, LineEndLengthMember::Sm),
        (
            StrokeArrowheadLengthMember::Medium,
            LineEndLengthMember::Med,
        ),
        (StrokeArrowheadLengthMember::Long, LineEndLengthMember::Lg),
    ];
    for (vml_kind, kind) in kinds {
        for (vml_width, width) in widths {
            for (vml_length, length) in lengths {
                let line = end_arrow(
                    Some(StrokeArrowheadType::from(vml_kind)),
                    Some(StrokeArrowheadWidth::from(vml_width)),
                    Some(StrokeArrowheadLength::from(vml_length)),
                );
                assert_eq!(
                    end_of(&line),
                    Some(line_end(kind, width, length)),
                    "{vml_kind} {vml_width} {vml_length}"
                );
            }
        }
        let bare = end_arrow(Some(StrokeArrowheadType::from(vml_kind)), None, None);
        assert_eq!(
            end_of(&bare),
            Some(line_end(
                kind,
                LineEndWidthMember::Med,
                LineEndLengthMember::Med
            )),
            "{vml_kind}"
        );
    }
}

#[test]
fn an_arrow_reads_its_names_in_any_case_and_a_size_that_is_no_value_as_medium() {
    let line = end_arrow(
        Some(StrokeArrowheadType::from(String::from("Block"))),
        Some(StrokeArrowheadWidth::from(String::from("WIDE"))),
        Some(StrokeArrowheadLength::from(String::from("huge"))),
    );
    assert_eq!(
        end_of(&line),
        Some(line_end(
            LineEndTypeMember::Triangle,
            LineEndWidthMember::Lg,
            LineEndLengthMember::Med
        ))
    );
    let mut start = LineStrokeSettings::default();
    start.startarrow = Some(StrokeArrowheadType::from(
        StrokeArrowheadTypeMember::Classic,
    ));
    start.startarrowlength = Some(StrokeArrowheadLength::from(
        StrokeArrowheadLengthMember::Short,
    ));
    assert_eq!(
        arrow(
            start.startarrow.as_ref().map(spelled).as_deref(),
            start.startarrowwidth.as_ref().map(spelled).as_deref(),
            start.startarrowlength.as_ref().map(spelled).as_deref(),
        ),
        Some(line_end(
            LineEndTypeMember::Stealth,
            LineEndWidthMember::Med,
            LineEndLengthMember::Sm
        ))
    );
}

#[test]
fn none_no_type_and_a_type_that_is_no_value_give_no_arrow() {
    let none = end_arrow(
        Some(StrokeArrowheadType::from(StrokeArrowheadTypeMember::None)),
        Some(StrokeArrowheadWidth::from(StrokeArrowheadWidthMember::Wide)),
        None,
    );
    assert_eq!(end_of(&none), None);
    let absent = end_arrow(
        None,
        Some(StrokeArrowheadWidth::from(StrokeArrowheadWidthMember::Wide)),
        Some(StrokeArrowheadLength::from(
            StrokeArrowheadLengthMember::Long,
        )),
    );
    assert_eq!(end_of(&absent), None);
    let unknown = end_arrow(
        Some(StrokeArrowheadType::from(String::from("wavy"))),
        None,
        None,
    );
    assert_eq!(end_of(&unknown), None);
}

/// A `v:fill` of the `type` given.
fn gradient_fill(kind: Option<ShapeFillType>) -> ShapeFillProperties {
    let mut fill = ShapeFillProperties::default();
    fill.r#type = kind;
    fill
}

/// The gradient of a `v:shape` with `fill` and no shapetype.
fn gradient_of(fill: Option<ShapeFillProperties>) -> Option<VmlGradient> {
    let shape = typed(None, [None; 2], fill, None);
    gradient(&TypedShape::new(&shape, &[]))
}

/// The stop of `red`, `green`, `blue` and `opacity` at `position`.
const fn stop([red, green, blue]: [u8; 3], opacity_value: u32, position: u32) -> GradientStop {
    GradientStop::new(
        Some(Rgba::new(red, green, blue, opacity_value)),
        Some(position),
    )
}

#[test]
fn a_gradient_gives_its_two_colours_its_angle_and_its_focus() {
    let mut fill = gradient_fill(Some(ShapeFillType::from(ShapeFillTypeMember::Gradient)));
    fill.color = Some(Box::from("red"));
    fill.color2 = Some(Box::from("blue"));
    fill.angle = Some(Box::from("45"));
    fill.focus = Some(Box::from("50%"));
    let found = gradient_of(Some(fill)).unwrap();
    assert_eq!(
        found.stops,
        [
            stop([0xFF, 0, 0], 100_000, 0),
            stop([0, 0, 0xFF], 100_000, 100_000)
        ]
    );
    assert_eq!(found.angle, 45 * 60_000);
    assert_eq!(found.focus, 50_i32);
    assert!(!found.radial);
}

#[test]
fn a_gradient_places_its_list_of_colours_between_its_two_colours() {
    let mut fill = gradient_fill(Some(ShapeFillType::from(ShapeFillTypeMember::Gradient)));
    fill.color = Some(Box::from("red"));
    fill.color2 = Some(Box::from("blue"));
    fill.colors = Some(Box::from("30% yellow,32768f green"));
    fill.opacity = Some(Box::from("50%"));
    let found = gradient_of(Some(fill.clone())).unwrap();
    assert_eq!(
        found.stops,
        [
            stop([0xFF, 0, 0], 50_000, 0),
            stop([0xFF, 0xFF, 0], 100_000, 30_000),
            stop([0, 0x80, 0], 100_000, 50_000),
            stop([0, 0, 0xFF], 100_000, 100_000),
        ]
    );

    fill.colors = Some(Box::from(
        "70% green, 20% #ffff00 [5],150% lime,x aqua,40%,.5 buttonFace",
    ));
    fill.opacity2 = Some(Box::from(".25"));
    let unordered = gradient_of(Some(fill)).unwrap();
    assert_eq!(
        unordered.stops,
        [
            stop([0xFF, 0, 0], 50_000, 0),
            stop([0xFF, 0xFF, 0], 100_000, 20_000),
            GradientStop::new(None, Some(40_000)),
            GradientStop::new(None, Some(50_000)),
            stop([0, 0x80, 0], 100_000, 70_000),
            stop([0, 0, 0xFF], 25_000, 100_000),
        ]
    );
}

#[test]
fn a_gradient_is_white_where_it_states_no_colour_and_colourless_where_one_cannot_be_read() {
    let white = [0xFF; 3];
    let bare = gradient_of(Some(gradient_fill(Some(ShapeFillType::from(
        ShapeFillTypeMember::GradientRadial,
    )))))
    .unwrap();
    assert_eq!(
        bare.stops,
        [stop(white, 100_000, 0), stop(white, 100_000, 100_000)]
    );
    assert_eq!((bare.angle, bare.focus), (0_i64, 0_i32));
    assert!(bare.radial);

    let mut fill = gradient_fill(Some(ShapeFillType::from(String::from("gradientradial"))));
    fill.color = Some(Box::from("buttonFace [67]"));
    fill.opacity = Some(Box::from("150%"));
    fill.angle = Some(Box::from("-22.5"));
    fill.focus = Some(Box::from("-100%"));
    let found = gradient_of(Some(fill.clone())).unwrap();
    assert!(found.radial);
    assert_eq!(
        found.stops,
        [
            GradientStop::new(None, Some(0)),
            stop(white, 100_000, 100_000)
        ]
    );
    assert_eq!((found.angle, found.focus), (-1_350_000_i64, -100_i32));

    for (angle, focus) in [("x", "150%"), ("1e3", "50 %"), ("", "abc")] {
        fill.angle = Some(Box::from(angle));
        fill.focus = Some(Box::from(focus));
        let unread = gradient_of(Some(fill.clone())).unwrap();
        assert_eq!(
            (unread.angle, unread.focus),
            (0_i64, 0_i32),
            "{angle} {focus}"
        );
    }
    fill.focus = Some(Box::from("33.5"));
    assert_eq!(gradient_of(Some(fill)).unwrap().focus, 34_i32);
}

#[test]
fn a_fill_of_another_type_or_no_fill_is_no_gradient() {
    for kind in [
        ShapeFillTypeMember::Solid,
        ShapeFillTypeMember::Tile,
        ShapeFillTypeMember::Pattern,
        ShapeFillTypeMember::Frame,
    ] {
        let mut fill = gradient_fill(Some(ShapeFillType::from(kind)));
        fill.color2 = Some(Box::from("blue"));
        assert_eq!(gradient_of(Some(fill)), None, "{kind}");
    }
    assert_eq!(gradient_of(Some(gradient_fill(None))), None);
    assert_eq!(
        gradient_of(Some(gradient_fill(Some(ShapeFillType::from(
            String::from("radial")
        ))))),
        None
    );
    assert_eq!(gradient_of(None), None);
}

#[test]
fn a_gradient_takes_each_attribute_the_shape_does_not_state_from_its_shapetype() {
    let mut type_fill = gradient_fill(Some(ShapeFillType::from(ShapeFillTypeMember::Gradient)));
    type_fill.color = Some(Box::from("red"));
    type_fill.color2 = Some(Box::from("blue"));
    type_fill.angle = Some(Box::from("90"));
    let types = [template("t", [None; 2], Some(type_fill), None)];

    let bare = typed(Some("#t"), [None; 2], None, None);
    let found = gradient(&TypedShape::new(&bare, &types)).unwrap();
    assert_eq!(
        found.stops,
        [
            stop([0xFF, 0, 0], 100_000, 0),
            stop([0, 0, 0xFF], 100_000, 100_000)
        ]
    );
    assert_eq!(found.angle, 90 * 60_000);
    assert!(!found.radial);

    let mut own_fill = ShapeFillProperties::default();
    own_fill.color2 = Some(Box::from("lime"));
    let own = typed(Some("#t"), [None; 2], Some(own_fill), None);
    let mixed = gradient(&TypedShape::new(&own, &types)).unwrap();
    assert_eq!(
        mixed.stops,
        [
            stop([0xFF, 0, 0], 100_000, 0),
            stop([0, 0xFF, 0], 100_000, 100_000)
        ]
    );
    assert_eq!(mixed.angle, 90 * 60_000);

    let mut solid = ShapeFillProperties::default();
    solid.r#type = Some(ShapeFillType::from(ShapeFillTypeMember::Solid));
    let overridden = typed(Some("#t"), [None; 2], Some(solid), None);
    assert_eq!(gradient(&TypedShape::new(&overridden, &types)), None);
}

#[test]
fn a_dash_style_and_an_arrow_come_from_the_shapetypes_stroke_where_the_shape_states_none() {
    let mut type_stroke = stroke(None);
    type_stroke.dashstyle = Some(Box::from("dash"));
    type_stroke.endarrow = Some(StrokeArrowheadType::from(StrokeArrowheadTypeMember::Oval));
    type_stroke.endarrowwidth = Some(StrokeArrowheadWidth::from(
        StrokeArrowheadWidthMember::Narrow,
    ));
    let types = [template("t", [None; 2], None, Some(type_stroke))];

    let mut own_stroke = stroke(None);
    own_stroke.endarrowwidth = Some(StrokeArrowheadWidth::from(StrokeArrowheadWidthMember::Wide));
    let own = typed(Some("#t"), [None; 2], None, Some(own_stroke));
    let shape = TypedShape::new(&own, &types);
    assert_eq!(
        dash_stops(shape.stroke_attribute(|line| line.dashstyle.as_deref())),
        dashes(&[(400_000, 300_000)])
    );
    assert_eq!(
        arrow(
            shape
                .stroke_attribute(|line| line.endarrow.as_ref())
                .map(spelled)
                .as_deref(),
            shape
                .stroke_attribute(|line| line.endarrowwidth.as_ref())
                .map(spelled)
                .as_deref(),
            shape
                .stroke_attribute(|line| line.endarrowlength.as_ref())
                .map(spelled)
                .as_deref(),
        ),
        Some(line_end(
            LineEndTypeMember::Oval,
            LineEndWidthMember::Lg,
            LineEndLengthMember::Med
        ))
    );
}

#[test]
fn a_gradient_with_no_color_starts_at_the_shapes_fillcolor() {
    let mut fill = gradient_fill(Some(ShapeFillType::from(ShapeFillTypeMember::Gradient)));
    fill.color2 = Some(Box::from("blue"));
    fill.opacity = Some(Box::from("50%"));
    let mut own = typed(None, [None; 2], Some(fill.clone()), None);
    own.fillcolor = Some(Box::from("red"));
    let found = gradient(&TypedShape::new(&own, &[])).unwrap();
    assert_eq!(
        found.stops,
        [
            stop([0xFF, 0, 0], 50_000, 0),
            stop([0, 0, 0xFF], 100_000, 100_000)
        ]
    );

    fill.color = Some(Box::from("lime"));
    own.content = vec![ShapeDefinitionContent::from(fill)];
    let overridden = gradient(&TypedShape::new(&own, &[])).unwrap();
    assert_eq!(overridden.stops[0], stop([0, 0xFF, 0], 50_000, 0));
}

#[test]
fn a_gradient_with_no_color_takes_the_shapetypes_fillcolor_where_the_shape_states_none() {
    let mut type_fill = gradient_fill(Some(ShapeFillType::from(ShapeFillTypeMember::Gradient)));
    type_fill.color2 = Some(Box::from("blue"));
    let mut template_type = template("t", [None; 2], Some(type_fill), None);
    template_type.fillcolor = Some(Box::from("#008080"));
    let types = [template_type];

    let bare = typed(Some("#t"), [None; 2], None, None);
    let found = gradient(&TypedShape::new(&bare, &types)).unwrap();
    assert_eq!(
        found.stops,
        [
            stop([0, 0x80, 0x80], 100_000, 0),
            stop([0, 0, 0xFF], 100_000, 100_000)
        ]
    );

    let mut own = typed(Some("#t"), [None; 2], None, None);
    own.fillcolor = Some(Box::from("maroon"));
    let stated = gradient(&TypedShape::new(&own, &types)).unwrap();
    assert_eq!(stated.stops[0], stop([0x80, 0, 0], 100_000, 0));
}

/// Whether the middle of the cubic curve from `start` lies between the ellipses of `centre` one
/// unit inside and one unit outside `radii`: eight times the middle is P0 + 3 P1 + 3 P2 + P3.
fn middle_on_ellipse(start: Point, curve: [Point; 3], centre: Point, radii: (i64, i64)) -> bool {
    let [control_1, control_2, end] = curve;
    let across = start.x + 3 * control_1.x + 3 * control_2.x + end.x - 8 * centre.x;
    let down = start.y + 3 * control_1.y + 3 * control_2.y + end.y - 8 * centre.y;
    let (wide, high) = radii;
    let within = |offset: i64| {
        let (a, b) = (wide + offset, high + offset);
        (across * b).pow(2) + (down * a).pow(2) - (8 * a * b).pow(2)
    };
    within(-1) >= 0 && within(1) <= 0
}

/// The curves of `commands`, each from where the one before it ends, the first from `start`, with
/// where each starts.
fn curves_from(start: Point, commands: &[PathCommand]) -> Vec<(Point, [Point; 3])> {
    let mut from = start;
    commands
        .iter()
        .map(|&command| {
            let curve = cubic(command).unwrap();
            let started = from;
            from = curve[2];
            (started, curve)
        })
        .collect()
}

/// The ends of the curves of `commands`.
fn ends(commands: &[PathCommand]) -> Vec<Point> {
    commands
        .iter()
        .map(|&command| cubic(command).unwrap()[2])
        .collect()
}

/// Checks that `commands` are a rounded rectangle of `width` by `height` whose corners have
/// `radius`: from the end of the top left corner, an edge then a corner, clockwise, closed.
fn assert_rounded(found: &[PathCommand], width: i64, height: i64, radius: i64) {
    let commands = <&[PathCommand; 1 + 4 * 2 + 1]>::try_from(found).unwrap();
    assert_eq!(commands[0], PathCommand::MoveTo(at(radius, 0)));
    assert_eq!(
        [commands[1], commands[3], commands[5], commands[7]],
        [
            PathCommand::LineTo(at(width - radius, 0)),
            PathCommand::LineTo(at(width, height - radius)),
            PathCommand::LineTo(at(radius, height)),
            PathCommand::LineTo(at(0, radius)),
        ]
    );
    let corners = [
        (
            at(width - radius, 0),
            at(width, radius),
            at(width - radius, radius),
        ),
        (
            at(width, height - radius),
            at(width - radius, height),
            at(width - radius, height - radius),
        ),
        (
            at(radius, height),
            at(0, height - radius),
            at(radius, height - radius),
        ),
        (at(0, radius), at(radius, 0), at(radius, radius)),
    ];
    for ((from, end, centre), corner) in corners.into_iter().zip([2, 4, 6, 8]) {
        let curve = cubic(commands[corner]).unwrap();
        assert_eq!(curve[2], end);
        assert!(middle_on_circle(from, curve, centre, radius));
    }
    assert_eq!(commands[9], PathCommand::Close);
}

/// Where `command` moves the pen to; `None` for any other command.
const fn moved_to(command: PathCommand) -> Option<Point> {
    if let PathCommand::MoveTo(to) = command {
        Some(to)
    } else {
        None
    }
}

/// A coordinate of `thousandths` of `unit`.
const fn length(thousandths: i64, unit: VmlUnit) -> VmlCoordinate {
    VmlCoordinate { thousandths, unit }
}

/// A point of the numbers `x` and `y` with no unit.
const fn bare(x: i64, y: i64) -> VmlPoint {
    VmlPoint {
        x: length(x * 1000, VmlUnit::None),
        y: length(y * 1000, VmlUnit::None),
    }
}

/// Points of `steps`.
const fn points(steps: Vec<VmlStep>) -> VmlPoints {
    VmlPoints { steps }
}

#[test]
fn an_oval_is_four_cubic_curves_round_its_box_closed() {
    let (width, height) = (200, 100);
    let centre = at(width / 2, height / 2);
    let found = oval(width, height);
    assert_eq!(found.fill, PathFill::Norm);
    assert!(found.stroke);
    assert_eq!(found.commands.len(), 1 + 4 + 1);
    let start = at(width, height / 2);
    assert_eq!(found.commands[0], PathCommand::MoveTo(start));
    assert_eq!(
        ends(&found.commands[1..5]),
        [
            at(width / 2, height),
            at(0, height / 2),
            at(width / 2, 0),
            at(width, height / 2)
        ]
    );
    assert_eq!(found.commands[5], PathCommand::Close);
    let curves = curves_from(start, &found.commands[1..5]);
    let [control_1, control_2, _] = curves[0].1;
    assert_eq!(control_1.x, width);
    assert_eq!(control_2.y, height);
    for (from, curve) in curves {
        assert!(middle_on_ellipse(
            from,
            curve,
            centre,
            (width / 2, height / 2)
        ));
    }
}

#[test]
fn a_rounded_rectangle_takes_twenty_percent_of_half_its_smaller_side_by_default() {
    let (width, height) = (200, 100);
    let radius = 20 * (height / 2) / 100;
    let found = round_rectangle(None, width, height);
    assert_eq!(found.fill, PathFill::Norm);
    assert!(found.stroke);
    assert_rounded(&found.commands, width, height, radius);

    let sample = round_rectangle(Some("0.5"), 20_000, 10_000);
    let half_radius = 10_000 / 2 / 2;
    assert_eq!(sample.commands[0], PathCommand::MoveTo(at(half_radius, 0)));
    assert_eq!(
        sample.commands[1],
        PathCommand::LineTo(at(20_000 - half_radius, 0))
    );
    assert_rounded(&sample.commands, 20_000, 10_000, half_radius);
    for written in [".5", "50%", "32768f"] {
        assert_eq!(
            round_rectangle(Some(written), 20_000, 10_000),
            sample,
            "{written}"
        );
    }
}

#[test]
fn an_arc_size_in_65536ths_is_its_share_of_half_the_smaller_side() {
    let (width, height) = (200, 100);
    let found = round_rectangle(Some("52429f"), width, height);
    let radius = moved_to(found.commands[0]).unwrap().x;
    assert!((radius - 52_429 * (height / 2) / (1 << 16)).abs() <= 1);
    assert_rounded(&found.commands, width, height, radius);
}

#[test]
fn no_arc_size_gives_square_corners_and_a_whole_one_a_circle_in_a_square() {
    let (width, height) = (200, 100);
    assert_eq!(
        round_rectangle(Some("0"), width, height).commands,
        [
            PathCommand::MoveTo(at(0, 0)),
            PathCommand::LineTo(at(width, 0)),
            PathCommand::LineTo(at(width, height)),
            PathCommand::LineTo(at(0, height)),
            PathCommand::LineTo(at(0, 0)),
            PathCommand::Close,
        ]
    );

    let side = 100;
    let radius = side / 2;
    let circle = round_rectangle(Some("1"), side, side);
    assert_eq!(circle.commands.len(), 1 + 4 + 1);
    let start = at(radius, 0);
    assert_eq!(circle.commands[0], PathCommand::MoveTo(start));
    assert_eq!(
        ends(&circle.commands[1..5]),
        [
            at(side, radius),
            at(radius, side),
            at(0, radius),
            at(radius, 0)
        ]
    );
    for (from, curve) in curves_from(start, &circle.commands[1..5]) {
        assert!(middle_on_circle(from, curve, at(radius, radius), radius));
    }
    assert_eq!(circle.commands[5], PathCommand::Close);
}

#[test]
fn an_arc_size_past_a_whole_is_a_whole_and_one_in_no_form_is_the_default() {
    let circle = round_rectangle(Some("100%"), 100, 100);
    for past in ["150%", "2", "65537f"] {
        assert_eq!(round_rectangle(Some(past), 100, 100), circle, "{past}");
    }
    let default = round_rectangle(None, 200, 100);
    for unread in ["", "abc", "-10%", "20 %", "1e-1", "0.2pt"] {
        assert_eq!(round_rectangle(Some(unread), 200, 100), default, "{unread}");
    }
}

#[test]
fn the_standards_half_circle_runs_clockwise_from_the_right_through_the_bottom_to_the_left() {
    let side = 200;
    let radius = side / 2;
    let found = arc(Some("90"), Some("270"), side, side);
    assert_eq!(found.fill, PathFill::None);
    assert!(found.stroke);
    assert_eq!(found.commands.len(), 1 + 2);
    let start = at(side, radius);
    assert_eq!(found.commands[0], PathCommand::MoveTo(start));
    assert_eq!(
        ends(&found.commands[1..]),
        [at(radius, side), at(0, radius)]
    );
    for (from, curve) in curves_from(start, &found.commands[1..]) {
        assert!(middle_on_circle(from, curve, at(radius, radius), radius));
    }
}

#[test]
fn an_arc_with_no_angles_runs_from_the_top_to_the_right() {
    let side = 200;
    let radius = side / 2;
    let found = arc(None, None, side, side);
    let start = at(radius, 0);
    assert_eq!(found.commands.len(), 2);
    assert_eq!(found.commands[0], PathCommand::MoveTo(start));
    let curve = cubic(found.commands[1]).unwrap();
    assert_eq!(curve[2], at(side, radius));
    assert!(middle_on_circle(start, curve, at(radius, radius), radius));
    assert_eq!(arc(Some("abc"), Some("90deg"), side, side), found);
    assert_eq!(arc(Some("0.0"), Some("+90"), side, side), found);
}

#[test]
fn an_arcs_angles_are_a_circles_scaled_to_its_box() {
    let (width, height) = (200, 100);
    let half = arc(Some("0"), Some("180"), width, height);
    assert_eq!(half.commands[0], PathCommand::MoveTo(at(width / 2, 0)));
    assert_eq!(
        ends(&half.commands[1..]),
        [at(width, height / 2), at(width / 2, height)]
    );
    // The sine of 36.870 degrees is 3/5 and its cosine 4/5, each to within a millionth.
    let found = arc(Some("36.870"), Some("90"), width, height);
    assert_eq!(
        found.commands[0],
        PathCommand::MoveTo(at(
            width / 2 + (width / 2) * 3 / 5,
            height / 2 - (height / 2) * 4 / 5
        ))
    );
    assert_eq!(ends(&found.commands[1..]), [at(width, height / 2)]);
}

#[test]
fn an_arc_runs_clockwise_past_the_top_and_round_the_whole_oval_when_its_angles_meet() {
    let side = 200;
    let radius = side / 2;
    let over_the_top = arc(Some("270"), Some("90"), side, side);
    assert_eq!(over_the_top.commands[0], PathCommand::MoveTo(at(0, radius)));
    assert_eq!(
        ends(&over_the_top.commands[1..]),
        [at(radius, 0), at(side, radius)]
    );
    assert_eq!(arc(Some("-90"), Some("90"), side, side), over_the_top);

    let whole = arc(Some("0"), Some("0"), side, side);
    assert_eq!(whole.commands[0], PathCommand::MoveTo(at(radius, 0)));
    assert_eq!(
        ends(&whole.commands[1..]),
        [
            at(side, radius),
            at(radius, side),
            at(0, radius),
            at(radius, 0)
        ]
    );
    assert_eq!(arc(Some("0"), Some("360"), side, side), whole);
}

/// The `v:arc` that `attributes` states, read as a part is.
fn arc_node(attributes: &str) -> ArcSegment {
    let xml = format!(
        "<v:arc xmlns:v=\"urn:schemas-microsoft-com:vml\" \
         style=\"width:100pt;height:100pt\" {attributes}/>"
    );
    officekit_markup::read(&parse(xml.as_bytes()).unwrap().root)
}

#[test]
fn an_arcs_angles_are_read_in_the_schemas_case_and_in_lower_case() {
    let side = 200;
    let lower = arc_node("startangle=\"90\" endangle=\"270\"");
    assert_eq!(lower.start_angle, None);
    assert_eq!(
        arc_of(&lower, side, side),
        arc(Some("90"), Some("270"), side, side)
    );
    let schema = arc_node("startAngle=\"45\"");
    assert_eq!(
        arc_of(&schema, side, side),
        arc(Some("45"), None, side, side)
    );
    let only_start = arc_node("startangle=\"45\"");
    assert_eq!(arc_of(&only_start, side, side), arc_of(&schema, side, side));
    let both = arc_node("startAngle=\"10\" startangle=\"80\" endangle=\"270\"");
    assert_eq!(
        arc_of(&both, side, side),
        arc(Some("10"), Some("270"), side, side)
    );
    assert_eq!(
        arc_of(&arc_node(""), side, side),
        arc(None, None, side, side)
    );
}

#[test]
fn a_line_keeps_the_unit_of_each_coordinate() {
    assert_eq!(
        line(Some("10,10"), Some("1in,20pt")),
        Some(points(vec![
            VmlStep::Move(bare(10, 10)),
            VmlStep::Line(VmlPoint {
                x: length(1000, VmlUnit::In),
                y: length(20 * 1000, VmlUnit::Pt),
            }),
        ]))
    );
    assert_eq!(
        line(None, None),
        Some(points(vec![
            VmlStep::Move(bare(0, 0)),
            VmlStep::Line(bare(10, 10))
        ]))
    );
    assert_eq!(
        line(Some("-1.5cm 2.25mm"), Some("3pc,.5px")),
        Some(points(vec![
            VmlStep::Move(VmlPoint {
                x: length(-1500, VmlUnit::Cm),
                y: length(2250, VmlUnit::Mm),
            }),
            VmlStep::Line(VmlPoint {
                x: length(3000, VmlUnit::Pc),
                y: length(500, VmlUnit::Px),
            }),
        ]))
    );
    for unread in [
        "10em,10", "10%,10", "10 pt,0", "10", "1,2,3", "", ",1,2", "1,2,", "1e3,0", "10PT,0",
    ] {
        assert_eq!(line(Some(unread), None), None, "{unread}");
        assert_eq!(line(None, Some(unread)), None, "{unread}");
    }
}

#[test]
fn a_polyline_reads_pairs_with_or_without_commas() {
    assert_eq!(
        polyline(Some("0,0 10,10 20 0")),
        Some(points(vec![
            VmlStep::Move(bare(0, 0)),
            VmlStep::Line(bare(10, 10)),
            VmlStep::Line(bare(20, 0)),
        ]))
    );
    assert_eq!(polyline(Some("0,0 10")), None);
    assert_eq!(
        polyline(None),
        Some(points(vec![
            VmlStep::Move(bare(0, 0)),
            VmlStep::Line(bare(10, 10))
        ]))
    );
    assert_eq!(
        polyline(Some("50pt,0pt,120pt,50pt")),
        Some(points(vec![
            VmlStep::Move(VmlPoint {
                x: length(50 * 1000, VmlUnit::Pt),
                y: length(0, VmlUnit::Pt),
            }),
            VmlStep::Line(VmlPoint {
                x: length(120 * 1000, VmlUnit::Pt),
                y: length(50 * 1000, VmlUnit::Pt),
            }),
        ]))
    );
    for unread in ["", " ", "0,,0 1,1", "0,0 1,1,", "0,0 1,1 2,x"] {
        assert_eq!(polyline(Some(unread)), None, "{unread}");
    }
}

#[test]
fn a_curve_with_no_points_takes_each_default() {
    assert_eq!(
        curve(None, None, None, None),
        Some(points(vec![
            VmlStep::Move(bare(0, 0)),
            VmlStep::Cubic {
                control_1: bare(10, 10),
                control_2: bare(20, 0),
                end: bare(30, 20),
            },
        ]))
    );
    let pt = |x: i64, y: i64| VmlPoint {
        x: length(x * 1000, VmlUnit::Pt),
        y: length(y * 1000, VmlUnit::Pt),
    };
    assert_eq!(
        curve(
            Some("10pt,10pt"),
            Some("40pt,30pt"),
            Some("85pt,30pt"),
            Some("100pt,10pt")
        ),
        Some(points(vec![
            VmlStep::Move(pt(10, 10)),
            VmlStep::Cubic {
                control_1: pt(40, 30),
                control_2: pt(85, 30),
                end: pt(100, 10),
            },
        ]))
    );
    assert_eq!(curve(None, Some("10"), None, None), None);
    assert_eq!(curve(None, None, Some("1,2 3,4"), None), None);
    assert_eq!(curve(None, None, None, Some("1em,2")), None);
}

#[test]
fn a_box_too_large_to_work_out_gives_no_commands() {
    assert_eq!(oval(i64::MAX, i64::MIN).commands, Vec::new());
    assert_eq!(arc(None, None, i64::MAX, i64::MAX).commands, Vec::new());
    assert_eq!(
        round_rectangle(Some("1"), i64::MAX, i64::MAX).commands,
        Vec::new()
    );
    assert_eq!(
        round_rectangle(Some("0"), i64::MAX, 0).commands,
        [
            PathCommand::MoveTo(at(0, 0)),
            PathCommand::LineTo(at(i64::MAX, 0)),
            PathCommand::LineTo(at(0, 0)),
            PathCommand::Close,
        ]
    );
    let far = arc(
        Some("9223372036854775.807"),
        Some("-9223372036854775.808"),
        200,
        200,
    );
    assert_ne!(far.commands, Vec::new());
    assert_eq!(
        line(Some("9223372036854775.808,0"), None),
        None,
        "past an i64 of thousandths"
    );
}

fn part(path: &str) -> PartName {
    PartName::new(path).unwrap()
}

fn drawing_type() -> &'static str {
    RELATIONSHIP_TYPE.transitional
}

fn drawing(shapes: &str) -> Vec<u8> {
    format!(
        "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\">\
         <o:shapelayout v:ext=\"edit\"><o:idmap v:ext=\"edit\" data=\"1\"/></o:shapelayout>{shapes}</xml>"
    )
    .into_bytes()
}

fn slide_with(drawings: &[(&str, &[u8])]) -> (Package, PartName) {
    let mut package = Package::new();
    let slide = part("/ppt/slides/slide1.xml");
    package
        .set_part_bytes(&slide, "application/xml", b"<p:sld xmlns:p=\"urn:p\"/>")
        .unwrap();
    for &(id, bytes) in drawings {
        let target = part(&format!("/ppt/drawings/vmlDrawing{id}.vml"));
        package.set_part_bytes(&target, VML_TYPE, bytes).unwrap();
        package
            .add_relationship(Some(&slide), id, &Target::Part(target), drawing_type())
            .unwrap();
    }
    (package, slide)
}

fn sheet_with(drawing_bytes: &[u8], header_bytes: Option<&[u8]>) -> (Package, PartName) {
    let mut package = Package::new();
    let sheet = part("/xl/worksheets/sheet1.xml");
    let header = header_bytes.map_or(String::new(), |_| {
        "<legacyDrawingHF r:id=\"rId2\"/>".to_owned()
    });
    let xml = format!(
        "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
         xmlns:r=\"{RELATIONSHIP_NAMESPACE}\"><legacyDrawing r:id=\"rId1\"/>{header}</worksheet>"
    );
    package
        .set_part_bytes(&sheet, SHEET_TYPE, xml.as_bytes())
        .unwrap();
    let main = part("/xl/drawings/vmlDrawing1.vml");
    package
        .set_part_bytes(&main, VML_TYPE, drawing_bytes)
        .unwrap();
    package
        .add_relationship(Some(&sheet), "rId1", &Target::Part(main), drawing_type())
        .unwrap();
    if let Some(bytes) = header_bytes {
        let footer = part("/xl/drawings/vmlDrawing2.vml");
        package.set_part_bytes(&footer, VML_TYPE, bytes).unwrap();
        package
            .add_relationship(Some(&sheet), "rId2", &Target::Part(footer), drawing_type())
            .unwrap();
    }
    (package, sheet)
}

fn id_of(found: &LegacyShape) -> Option<&str> {
    found.shape.id.as_deref()
}

#[test]
fn a_slides_object_finds_its_shape_in_the_legacy_drawing() {
    let bytes = drawing(
        "<![if gte vml 1]><v:shape id=\"_x0000_s1025\" type=\"#_x0000_t75\"/>\
         <v:shape id=\"_x0000_s1026\" type=\"#_x0000_t75\"><v:imagedata o:relid=\"rId1\"/></v:shape><![endif]>",
    );
    let (package, slide) = slide_with(&[("rId2", &bytes)]);
    let found = legacy_shape(&package, &slide, "_x0000_s1026", OpenOptions::default())
        .unwrap()
        .unwrap();
    assert_eq!(id_of(&found), Some("_x0000_s1026"));
    assert_eq!(found.name, part("/ppt/drawings/vmlDrawingrId2.vml"));
}

#[test]
fn a_sheets_object_finds_its_shape_through_the_relationship_id() {
    let bytes = drawing("<v:shape id=\"_x0000_s1025\"/><v:shape id=\"_x0000_s1026\"/>");
    let (package, sheet) = sheet_with(&bytes, None);
    let found = legacy_shape_of(&package, &sheet, "rId1", "1026", OpenOptions::default())
        .unwrap()
        .unwrap();
    assert_eq!(id_of(&found), Some("_x0000_s1026"));
    assert_eq!(found.name, part("/xl/drawings/vmlDrawing1.vml"));
    let through_holder = legacy_shape(&package, &sheet, "1026", OpenOptions::default())
        .unwrap()
        .unwrap();
    assert_eq!(id_of(&through_holder), Some("_x0000_s1026"));
}

#[test]
fn every_shape_of_a_sheets_legacy_drawing_is_listed_in_order() {
    let bytes = drawing(
        "<v:shapetype id=\"_x0000_t201\"/><v:shape id=\"_x0000_s1025\"/>\
         <v:group><v:shape id=\"Control 1\" o:spid=\"_x0000_s1026\"/></v:group>\
         <v:shape id=\"_x0000_s1027\"/>",
    );
    let (package, sheet) = sheet_with(&bytes, None);
    let shapes = legacy_shapes_of(&package, &sheet, "rId1", OpenOptions::default()).unwrap();
    let ids: Vec<Option<&str>> = shapes.iter().map(id_of).collect();
    assert_eq!(
        ids,
        [
            Some("_x0000_s1025"),
            Some("Control 1"),
            Some("_x0000_s1027")
        ]
    );
    for shape in &shapes {
        assert_eq!(shape.name, part("/xl/drawings/vmlDrawing1.vml"));
        assert_eq!(shape.shapetypes.len(), 1);
    }
}

#[test]
fn a_legacy_shape_is_named_by_its_id_or_its_spid() {
    let bytes =
        drawing("<v:shape id=\"_x0000_s1025\"/><v:shape id=\"Control 1\" o:spid=\"1026\"/>");
    let (package, sheet) = sheet_with(&bytes, None);
    let shapes = legacy_shapes_of(&package, &sheet, "rId1", OpenOptions::default()).unwrap();
    assert!(shapes[0].is_named("1025"));
    assert!(shapes[0].is_named("_x0000_s1025"));
    assert!(!shapes[0].is_named("1026"));
    assert!(shapes[1].is_named("1026"));
    assert!(!shapes[1].is_named("Control 2"));
}

#[test]
fn a_holder_with_no_such_relationship_lists_no_shapes() {
    let (package, slide) = slide_with(&[]);
    assert_eq!(
        legacy_shapes_of(&package, &slide, "rId9", OpenOptions::default()).unwrap(),
        Vec::new()
    );
}

#[test]
fn a_missing_legacy_drawing_part_lists_no_shapes() {
    let bytes = drawing("<v:shape id=\"_x0000_s1025\"/>");
    let (mut package, slide) = slide_with(&[("rId1", &bytes)]);
    package
        .add_relationship(
            Some(&slide),
            "rId7",
            &Target::Part(part("/ppt/drawings/absent.vml")),
            drawing_type(),
        )
        .unwrap();
    assert_eq!(
        legacy_shapes_of(&package, &slide, "rId7", OpenOptions::default()).unwrap(),
        Vec::new()
    );
}

#[test]
fn a_legacy_drawing_to_list_that_is_not_xml_is_an_error() {
    let (package, slide) = slide_with(&[("rId1", b"<xml><v:shape")]);
    legacy_shapes_of(&package, &slide, "rId1", OpenOptions::default()).unwrap_err();
}

#[test]
fn a_shape_names_the_shapetype_of_its_part() {
    let bytes = drawing(
        "<v:shapetype id=\"_x0000_t201\"/><v:shapetype id=\"_x0000_t75\" filled=\"f\"/>\
         <v:shape id=\"_x0000_s1025\" type=\"#_x0000_t75\"/>",
    );
    let (package, slide) = slide_with(&[("rId1", &bytes)]);
    let found = legacy_shape(&package, &slide, "_x0000_s1025", OpenOptions::default())
        .unwrap()
        .unwrap();
    assert_eq!(found.shapetypes.len(), 2);
    let typed = TypedShape::new(&found.shape, &found.shapetypes);
    assert_eq!(
        typed
            .shapetype()
            .and_then(|template| template.id.as_deref()),
        Some("_x0000_t75")
    );
}

#[test]
fn a_shape_inside_a_group_is_found() {
    let bytes = drawing("<v:group><v:shape id=\"_x0000_s2049\"/></v:group>");
    let (package, slide) = slide_with(&[("rId1", &bytes)]);
    let found = legacy_shape(&package, &slide, "_x0000_s2049", OpenOptions::default()).unwrap();
    assert_eq!(found.as_ref().and_then(id_of), Some("_x0000_s2049"));
}

#[test]
fn a_holder_with_no_legacy_drawing_gives_none() {
    let (package, slide) = slide_with(&[]);
    assert_eq!(
        legacy_shape(&package, &slide, "_x0000_s1025", OpenOptions::default()).unwrap(),
        None
    );
    assert_eq!(
        legacy_shape_of(&package, &slide, "rId9", "1025", OpenOptions::default()).unwrap(),
        None
    );
}

#[test]
fn an_id_no_shape_has_gives_none() {
    let bytes = drawing("<v:shape id=\"_x0000_s1025\"/>");
    let (package, slide) = slide_with(&[("rId1", &bytes)]);
    assert_eq!(
        legacy_shape(&package, &slide, "_x0000_s1099", OpenOptions::default()).unwrap(),
        None
    );
    assert_eq!(
        legacy_shape(&package, &slide, "99", OpenOptions::default()).unwrap(),
        None
    );
}

#[test]
fn a_missing_legacy_drawing_part_gives_none() {
    let bytes = drawing("<v:shape id=\"_x0000_s1025\"/>");
    let (mut package, slide) = slide_with(&[("rId1", &bytes)]);
    package
        .add_relationship(
            Some(&slide),
            "rId7",
            &Target::Part(part("/ppt/drawings/absent.vml")),
            drawing_type(),
        )
        .unwrap();
    assert_eq!(
        legacy_shape_of(&package, &slide, "rId7", "1025", OpenOptions::default()).unwrap(),
        None
    );
}

#[test]
fn a_legacy_drawing_that_is_not_xml_is_an_error() {
    let (package, slide) = slide_with(&[("rId1", b"<xml><v:shape")]);
    legacy_shape(&package, &slide, "_x0000_s1025", OpenOptions::default()).unwrap_err();
}

#[test]
fn the_header_and_footer_part_is_not_searched() {
    let main = drawing("<v:shape id=\"_x0000_s1026\"/>");
    let header = drawing("<v:shape id=\"_x0000_s1025\"/>");
    let (package, sheet) = sheet_with(&main, Some(&header));
    assert_eq!(
        legacy_shape_of(&package, &sheet, "rId1", "1025", OpenOptions::default()).unwrap(),
        None
    );
    assert_eq!(
        legacy_shape(&package, &sheet, "1025", OpenOptions::default()).unwrap(),
        None
    );
    assert!(
        legacy_shape(&package, &sheet, "1026", OpenOptions::default())
            .unwrap()
            .is_some()
    );
}

#[test]
fn a_legacy_shape_id_matches_a_shape_id_or_its_number() {
    assert!(matches("_x0000_s1026", "_x0000_s1026"));
    assert!(matches("1026", "1026"));
    assert!(matches("_x0000_s1026", "1026"));
    assert!(!matches("_x0000_s1026", "26"));
    assert!(!matches("_x0000_s1026", "_x0000_s1027"));
    assert!(!matches("Control 1", "1026"));
}

#[test]
fn a_control_is_found_by_the_spid_of_its_shape() {
    let bytes = drawing(
        "<v:shape id=\"Control 1\" o:spid=\"1026\"/><v:shape id=\"Control 2\" o:spid=\"_x0000_s1027\"/>",
    );
    let (package, slide) = slide_with(&[("rId1", &bytes)]);
    let control = legacy_shape(&package, &slide, "1026", OpenOptions::default())
        .unwrap()
        .unwrap();
    assert_eq!(id_of(&control), Some("Control 1"));
    let object = legacy_shape(&package, &slide, "_x0000_s1027", OpenOptions::default())
        .unwrap()
        .unwrap();
    assert_eq!(id_of(&object), Some("Control 2"));
}

#[test]
fn the_conditional_comment_markers_go_and_a_cdata_section_stays() {
    assert_eq!(
        without_conditional_markers(b"a<![if gte vml 1]>b<![endif]>c<![CDATA[<![if x]>]]>d"),
        b"abc<![CDATA[<![if x]>]]>d"
    );
    assert_eq!(without_conditional_markers(b"a<![if"), b"a");
    assert_eq!(without_conditional_markers(b"plain"), b"plain");
}

/// The `v:shape` that holds `inner`, read as a legacy drawing's shape is.
fn shape_holding(inner: &str) -> ShapeDefinition {
    let xml = format!(
        "<v:shape xmlns:v=\"urn:schemas-microsoft-com:vml\" \
         xmlns:o=\"urn:schemas-microsoft-com:office:office\" \
         xmlns:x=\"urn:schemas-microsoft-com:office:excel\" \
         xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
         id=\"_x0000_s1025\" type=\"#_x0000_t201\">{inner}</v:shape>"
    );
    shape_definition(&parse(xml.as_bytes()).unwrap().root)
}

fn client_data(inner: &str) -> ShapeDefinition {
    shape_holding(&format!(
        "<x:ClientData ObjectType=\"Button\">{inner}</x:ClientData>"
    ))
}

fn anchor_of(text: &str) -> Option<ClientAnchor> {
    client_anchor(&client_data(&format!("<x:Anchor>{text}</x:Anchor>")))
}

fn text_box(html: &str) -> Option<ControlText> {
    control_text(&shape_holding(&format!(
        "<v:textbox style='mso-direction-alt:auto' o:singleclick=\"f\">{html}</v:textbox>"
    )))
}

fn tahoma(text: &str) -> ControlRun {
    ControlRun {
        color: Some(ControlColor::Auto),
        face: Some("Tahoma".to_owned()),
        size: Some(160),
        text: text.to_owned(),
    }
}

fn paragraph(alignment: Option<ControlAlignment>, runs: Vec<ControlRun>) -> ControlParagraph {
    ControlParagraph { alignment, runs }
}

fn runs_of(html: &str) -> Vec<ControlRun> {
    let text = text_box(html).unwrap();
    let [only] = <[ControlParagraph; 1]>::try_from(text.paragraphs).unwrap();
    only.runs
}

#[test]
fn an_anchor_of_eight_numbers_places_each_corner() {
    assert_eq!(
        anchor_of("1, 15, 0, 2, 3, 15, 3, 16"),
        Some(ClientAnchor {
            from_column: 1,
            from_column_offset: 15,
            from_row: 0,
            from_row_offset: 2,
            to_column: 3,
            to_column_offset: 15,
            to_row: 3,
            to_row_offset: 16,
        })
    );
}

#[test]
fn an_anchor_with_spaces_and_line_breaks_around_its_numbers_is_read() {
    let tight = anchor_of("2,0,1,0,4,8,3,4294967295");
    assert_eq!(tight.map(|anchor| anchor.to_row_offset), Some(u32::MAX));
    for text in [
        "\n    2, 0, 1, 0, 4, 8, 3, 4294967295",
        "  2 ,0,\t1, 0 ,4,8 , 3,4294967295  ",
    ] {
        assert_eq!(anchor_of(text), tight, "{text:?}");
    }
}

#[test]
fn an_anchor_of_other_than_eight_whole_numbers_is_none() {
    for text in [
        "1, 15, 0, 2, 3, 15, 3",
        "1, 15, 0, 2, 3, 15, 3, 16, 0",
        "1, 15, 0, 2, 3, 15, 3,",
        "1, 15, 0, 2, 3, 15, 3, x",
        "1, 15, 0, 2, 3, 15, 3, -1",
        "1, 15, 0, 2, 3, 15, 3, +1",
        "1, 15, 0, 2, 3, 15, 3, 1.5",
        "1, 15, 0, 2, 3, 15, 3, 1 6",
        "1, 15, 0, 2, 3, 15, 3, 4294967296",
        "",
    ] {
        assert_eq!(anchor_of(text), None, "{text:?}");
    }
}

#[test]
fn a_shape_with_no_client_data_or_no_anchor_has_no_anchor() {
    assert_eq!(client_anchor(&shape_holding("")), None);
    assert_eq!(
        client_anchor(&client_data("<x:PrintObject>False</x:PrintObject>")),
        None
    );
}

fn state_of(text: &str) -> Option<ControlState> {
    control_state(&checkbox(&format!("<x:Checked>{text}</x:Checked>")))
}

fn checkbox(inner: &str) -> ShapeDefinition {
    shape_holding(&format!(
        "<x:ClientData ObjectType=\"Checkbox\">{inner}</x:ClientData>"
    ))
}

#[test]
fn each_permitted_checked_value_gives_its_state() {
    assert_eq!(state_of("0"), Some(ControlState::Unchecked));
    assert_eq!(state_of("1"), Some(ControlState::Checked));
    assert_eq!(state_of("2"), Some(ControlState::Mixed));
}

#[test]
fn a_checked_value_is_read_as_an_xsd_integer() {
    for (text, state) in [
        ("+1", ControlState::Checked),
        ("01", ControlState::Checked),
        ("-0", ControlState::Unchecked),
        ("+000", ControlState::Unchecked),
        (" 2\n", ControlState::Mixed),
    ] {
        assert_eq!(state_of(text), Some(state), "{text:?}");
    }
}

#[test]
fn a_checked_value_that_is_not_permitted_is_none() {
    for text in [
        "3",
        "-1",
        "one",
        "",
        "1.0",
        "1 2",
        "+-1",
        "99999999999999999999999999",
        "-99999999999999999999999999",
        "\u{a0}1",
    ] {
        assert_eq!(state_of(text), None, "{text:?}");
    }
}

#[test]
fn a_shape_with_no_checked_has_no_state() {
    assert_eq!(control_state(&shape_holding("")), None);
    assert_eq!(control_state(&checkbox("")), None);
    assert_eq!(
        control_state(&client_data("<x:PrintObject>False</x:PrintObject>")),
        None
    );
}

#[test]
fn the_first_checked_is_read_whatever_the_object_type() {
    let two = checkbox("<x:Checked>1</x:Checked><x:Checked>2</x:Checked>");
    assert_eq!(control_state(&two), Some(ControlState::Checked));
    let button = client_data("<x:Checked>2</x:Checked>");
    assert_eq!(control_state(&button), Some(ControlState::Mixed));
}

#[test]
fn an_object_prints_unless_its_print_object_states_false() {
    assert!(prints(&shape_holding("")), "no client data");
    assert!(
        prints(&client_data("<x:Anchor>1, 0, 1, 0, 3, 0, 4, 0</x:Anchor>")),
        "absent"
    );
    for (text, printed) in [
        ("", true),
        ("True", true),
        ("true", true),
        ("t", true),
        ("False", false),
        ("false", false),
        ("f", false),
        ("yes", true),
        (" f", true),
    ] {
        let shape = client_data(&format!("<x:PrintObject>{text}</x:PrintObject>"));
        assert_eq!(prints(&shape), printed, "{text:?}");
    }
    assert!(prints(&client_data("<x:PrintObject/>")), "blank");
    let twice = client_data("<x:PrintObject>False</x:PrintObject><x:PrintObject/>");
    assert!(!prints(&twice), "the first is read");
}

#[test]
fn a_buttons_div_gives_one_run() {
    let text = text_box(
        "<div style='text-align:center'><font face=\"Tahoma\" size=\"160\" color=\"auto\">\
         Form button1</font></div>",
    );
    assert_eq!(
        text.map(|read| read.paragraphs),
        Some(vec![paragraph(
            Some(ControlAlignment::Center),
            vec![tahoma("Form button1")]
        )])
    );
}

#[test]
fn a_labels_two_fonts_give_two_runs() {
    let runs = runs_of(
        "<div style='text-align:left'><font face=\"Tahoma\" size=\"160\" color=\"auto\">Total \
         </font><font face=\"Calibri\" size=\"220\" color=\"#FF0000\">due</font></div>",
    );
    let due = ControlRun {
        color: Some(ControlColor::Rgb(Rgba::new(255, 0, 0, 100_000))),
        face: Some("Calibri".to_owned()),
        size: Some(220),
        text: "due".to_owned(),
    };
    assert_eq!(runs, vec![tahoma("Total "), due]);
}

#[test]
fn neighbouring_text_of_one_font_is_one_run() {
    let runs = runs_of(
        "<div><font face=\"Tahoma\" size=\"160\" color=\"auto\">Form</font>\
         <font face=\"Tahoma\" size=\"160\" color=\"auto\"> button<b>1</b></font></div>",
    );
    assert_eq!(runs, vec![tahoma("Form button1")]);
}

#[test]
fn a_font_colour_is_auto_a_colour_or_none() {
    for (written, read) in [
        ("auto", Some(ControlColor::Auto)),
        ("Auto", Some(ControlColor::Auto)),
        (
            "#0000FF",
            Some(ControlColor::Rgb(Rgba::new(0, 0, 255, 100_000))),
        ),
        (
            "navy",
            Some(ControlColor::Rgb(Rgba::new(0, 0, 128, 100_000))),
        ),
        ("buttonText [81]", None),
        ("", None),
    ] {
        let runs = runs_of(&format!("<div><font color=\"{written}\">x</font></div>"));
        assert_eq!(runs.first().and_then(|run| run.color), read, "{written:?}");
    }
}

#[test]
fn a_divs_text_align_is_its_alignment() {
    for (style, alignment) in [
        ("text-align:left", Some(ControlAlignment::Left)),
        ("text-align:center", Some(ControlAlignment::Center)),
        ("text-align:right", Some(ControlAlignment::Right)),
        ("text-align:justify", Some(ControlAlignment::Justify)),
        (
            "color:red; TEXT-ALIGN : Right ",
            Some(ControlAlignment::Right),
        ),
        (
            "text-align:right;text-align:left",
            Some(ControlAlignment::Left),
        ),
        (
            "text-align:left;text-align:middle",
            Some(ControlAlignment::Left),
        ),
        ("text-align:middle", None),
        ("color:red", None),
    ] {
        let text = text_box(&format!("<div style='{style}'><font>x</font></div>")).unwrap();
        assert_eq!(
            text.paragraphs.first().and_then(|read| read.alignment),
            alignment,
            "{style:?}"
        );
    }
    let bare = text_box("<div><font>x</font></div>").unwrap();
    assert_eq!(
        bare.paragraphs.first().and_then(|read| read.alignment),
        None
    );
}

#[test]
fn a_font_inside_another_states_its_own_over_the_outer_ones() {
    let runs = runs_of(
        "<div><font face=\"Tahoma\" size=\"160\" color=\"auto\">Total <font size=\"200\" \
         color=\"#0000FF\">due</font> now<font size=\"big\" face=\"Arial\">!</font></font></div>",
    );
    let due = ControlRun {
        color: Some(ControlColor::Rgb(Rgba::new(0, 0, 255, 100_000))),
        face: Some("Tahoma".to_owned()),
        size: Some(200),
        text: "due".to_owned(),
    };
    let arial = ControlRun {
        color: Some(ControlColor::Auto),
        face: Some("Arial".to_owned()),
        size: Some(160),
        text: "!".to_owned(),
    };
    assert_eq!(runs, vec![tahoma("Total "), due, tahoma(" now"), arial]);
}

#[test]
fn text_outside_every_font_has_no_font() {
    let runs = runs_of("<div>plain</div>");
    let plain = ControlRun {
        color: None,
        face: None,
        size: None,
        text: "plain".to_owned(),
    };
    assert_eq!(runs, vec![plain]);
}

#[test]
fn whitespace_is_read_as_html_lays_it_out() {
    let wrapped = runs_of(
        "\n   <div style='text-align:center'><font face=\"Tahoma\" size=\"160\" color=\"auto\">  \
         Form\n   button1 \t</font> </div>\n  ",
    );
    assert_eq!(wrapped, vec![tahoma("Form button1")]);
    let across = runs_of(
        "<div><font face=\"Tahoma\" size=\"160\" color=\"auto\">Total </font>\n  \
         <font face=\"Tahoma\" size=\"160\" color=\"auto\"> due</font></div>",
    );
    assert_eq!(across, vec![tahoma("Total due")]);
}

#[test]
fn a_br_ends_a_line_with_a_line_feed() {
    let runs = runs_of(
        "<div><font face=\"Tahoma\" size=\"160\" color=\"auto\">Total <br/> due<br></br></font>\
         </div>",
    );
    assert_eq!(runs, vec![tahoma("Total\ndue\n")]);
}

#[test]
fn each_div_is_a_paragraph() {
    let text = text_box(
        "\n <div style='text-align:left'><font face=\"Tahoma\" size=\"160\" color=\"auto\">one\
         </font></div>\n <div style='text-align:right'></div>\n <div><font face=\"Tahoma\" \
         size=\"160\" color=\"auto\">three</font></div>\n",
    );
    assert_eq!(
        text.map(|read| read.paragraphs),
        Some(vec![
            paragraph(Some(ControlAlignment::Left), vec![tahoma("one")]),
            paragraph(Some(ControlAlignment::Right), Vec::new()),
            paragraph(None, vec![tahoma("three")]),
        ])
    );
}

#[test]
fn a_text_box_with_rich_text_or_no_div_has_no_control_text() {
    assert_eq!(
        text_box("<w:txbxContent><w:p><w:r><w:t>Comment</w:t></w:r></w:p></w:txbxContent>"),
        None
    );
    assert_eq!(text_box(""), None);
    assert_eq!(text_box("\n  "), None);
    assert_eq!(text_box("<p>loose</p>"), None);
    assert_eq!(control_text(&shape_holding("")), None);
}

/// A `v:fill` that states `id`.
fn named_fill(id: &str) -> ShapeFillProperties {
    let mut fill = ShapeFillProperties::default();
    fill.id = Some(Box::from(id));
    fill
}

/// A `v:shapetype` `id` with the attributes and the `v:fill` of the section's example.
fn example_type(id: &str) -> ShapeTemplate {
    let mut template = ShapeTemplate::default();
    template.id = Some(Box::from(id));
    template.fillcolor = Some(Box::from("silver"));
    template.strokecolor = Some(Box::from("blue"));
    template.strokeweight = Some(Box::from("2pt"));
    template.content = vec![ShapeElementContent::from(named_fill("typefill"))];
    template
}

#[test]
fn a_shape_takes_its_shapetypes_colours_weight_and_fill_unless_it_states_its_own() {
    let types = [example_type("mytype")];
    let first_shape = typed(Some("mytype"), [None; 2], None, None);
    let first = TypedShape::new(&first_shape, &types);
    assert_eq!(first.fill_color(), Some("silver"));
    assert_eq!(first.stroke_color(), Some("blue"));
    assert_eq!(first.stroke_weight(), Some("2pt"));
    assert_eq!(
        first.fill().and_then(|fill| fill.id.as_deref()),
        Some("typefill")
    );

    let mut second_shape = typed(Some("mytype"), [None; 2], None, None);
    second_shape.fillcolor = Some(Box::from("teal"));
    let second = TypedShape::new(&second_shape, &types);
    assert_eq!(second.fill_color(), Some("teal"));
    assert_eq!(second.stroke_color(), Some("blue"));

    let mut third_shape = typed(Some("mytype"), [None; 2], Some(named_fill("own")), None);
    third_shape.strokeweight = Some(Box::from("5pt"));
    third_shape.strokecolor = Some(Box::from("red"));
    let third = TypedShape::new(&third_shape, &types);
    assert_eq!(
        third.fill().and_then(|fill| fill.id.as_deref()),
        Some("own")
    );
    assert_eq!(third.stroke_weight(), Some("5pt"));
    assert_eq!(third.stroke_color(), Some("red"));
}

/// An element of each of the six kinds, each stating `id`.
fn six_children(id: &str) -> [ShapeElementContent; 6] {
    let mut image = ImageData::default();
    image.id = Some(Box::from(id));
    let mut shadow = ShadowEffect::default();
    shadow.id = Some(Box::from(id));
    let mut stroke = LineStrokeSettings::default();
    stroke.id = Some(Box::from(id));
    let mut text_box = TextBox::default();
    text_box.id = Some(Box::from(id));
    let mut text_path = TextLayoutPath::default();
    text_path.id = Some(Box::from(id));
    [
        ShapeElementContent::from(named_fill(id)),
        ShapeElementContent::from(image),
        ShapeElementContent::from(shadow),
        ShapeElementContent::from(stroke),
        ShapeElementContent::from(text_box),
        ShapeElementContent::from(text_path),
    ]
}

#[test]
fn each_child_of_a_shape_is_its_own_else_the_shapetypes_first() {
    let mut template = ShapeTemplate::default();
    template.id = Some(Box::from("kind"));
    template.content = six_children("type-first")
        .into_iter()
        .chain(six_children("type-second"))
        .collect();
    let types = [template];

    let bare_shape = typed(Some("kind"), [None; 2], None, None);
    let bare = TypedShape::new(&bare_shape, &types);
    assert_eq!(
        bare.fill().and_then(|child| child.id.as_deref()),
        Some("type-first")
    );
    assert_eq!(
        bare.image_data().and_then(|child| child.id.as_deref()),
        Some("type-first")
    );
    assert_eq!(
        bare.shadow().and_then(|child| child.id.as_deref()),
        Some("type-first")
    );
    assert_eq!(
        bare.stroke().and_then(|child| child.id.as_deref()),
        Some("type-first")
    );
    assert_eq!(
        bare.text_box().and_then(|child| child.id.as_deref()),
        Some("type-first")
    );
    assert_eq!(
        bare.text_path().and_then(|child| child.id.as_deref()),
        Some("type-first")
    );

    let mut own_shape = typed(Some("kind"), [None; 2], None, None);
    own_shape.content = six_children("own-first")
        .into_iter()
        .chain(six_children("own-second"))
        .map(ShapeDefinitionContent::from)
        .collect();
    let own = TypedShape::new(&own_shape, &types);
    assert_eq!(
        own.fill().and_then(|child| child.id.as_deref()),
        Some("own-first")
    );
    assert_eq!(
        own.image_data().and_then(|child| child.id.as_deref()),
        Some("own-first")
    );
    assert_eq!(
        own.shadow().and_then(|child| child.id.as_deref()),
        Some("own-first")
    );
    assert_eq!(
        own.stroke().and_then(|child| child.id.as_deref()),
        Some("own-first")
    );
    assert_eq!(
        own.text_box().and_then(|child| child.id.as_deref()),
        Some("own-first")
    );
    assert_eq!(
        own.text_path().and_then(|child| child.id.as_deref()),
        Some("own-first")
    );
}

#[test]
fn a_shape_with_no_shapetype_gives_its_own_alone() {
    let types = [example_type("mytype")];
    let mut untyped_shape = typed(None, [None; 2], None, None);
    untyped_shape.fillcolor = Some(Box::from("teal"));
    let untyped = TypedShape::new(&untyped_shape, &types);
    assert_eq!(untyped.fill_color(), Some("teal"));
    assert_eq!(untyped.stroke_color(), None);
    assert_eq!(untyped.stroke_weight(), None);
    assert!(untyped.fill().is_none());

    let missing_shape = typed(Some("other"), [None; 2], None, None);
    let missing = TypedShape::new(&missing_shape, &types);
    assert_eq!(missing.fill_color(), None);
    assert!(missing.fill().is_none());
    assert!(missing.shadow().is_none());
}

#[test]
fn a_hidden_visibility_declaration_hides_the_shape() {
    assert_eq!(
        visibility(Some("position:absolute;visibility:hidden")),
        Visibility::Hidden
    );
    assert_eq!(
        visibility(Some(" Visibility : HIDDEN ")),
        Visibility::Hidden
    );
}

#[test]
fn any_other_visibility_value_is_inherit() {
    assert_eq!(visibility(Some("visibility:visible")), Visibility::Inherit);
    assert_eq!(visibility(Some("visibility:inherit")), Visibility::Inherit);
}

#[test]
fn the_last_visibility_declaration_wins() {
    assert_eq!(
        visibility(Some("visibility:hidden;visibility:inherit")),
        Visibility::Inherit
    );
    assert_eq!(
        visibility(Some("visibility:inherit;visibility:hidden")),
        Visibility::Hidden
    );
}

#[test]
fn no_visibility_declaration_or_no_style_is_inherit() {
    assert_eq!(visibility(Some("width:10pt")), Visibility::Inherit);
    assert_eq!(visibility(None), Visibility::Inherit);
}

#[test]
fn a_line_style_is_the_compound_line_its_words_pair_it_with() {
    for (written, member) in [
        ("single", CompoundLineTypeMember::Sng),
        ("thinThin", CompoundLineTypeMember::Dbl),
        ("thinThick", CompoundLineTypeMember::ThinThick),
        ("thickThin", CompoundLineTypeMember::ThickThin),
        ("thickBetweenThin", CompoundLineTypeMember::Tri),
        (" THICKTHIN ", CompoundLineTypeMember::ThickThin),
    ] {
        assert_eq!(
            line_style(Some(written)),
            Stated::Value(member),
            "{written}"
        );
    }
}

#[test]
fn an_absent_line_style_is_single_and_an_unreadable_one_is_unstated() {
    assert_eq!(line_style(None), Stated::Value(CompoundLineTypeMember::Sng));
    for written in ["", "double", "thin thin", "tri"] {
        assert_eq!(line_style(Some(written)), Stated::Unstated, "{written}");
    }
}

fn typed_stroke(stroke: Option<LineStrokeSettings>) -> ShapeDefinition {
    typed(None, [None; 2], None, stroke)
}

fn typed_fill(fill: Option<ShapeFillProperties>) -> ShapeDefinition {
    typed(None, [None; 2], fill, None)
}

const fn black() -> Rgba {
    Rgba::new(0, 0, 0, 100_000)
}

const fn white() -> Rgba {
    Rgba::new(0xFF, 0xFF, 0xFF, 100_000)
}

const fn sized_point(x: i64, y: i64) -> VmlPoint {
    VmlPoint {
        x: VmlCoordinate {
            thousandths: x,
            unit: VmlUnit::Pt,
        },
        y: VmlCoordinate {
            thousandths: y,
            unit: VmlUnit::Pt,
        },
    }
}

#[test]
fn a_stroke_states_its_own_fill() {
    let mut own = LineStrokeSettings::default();
    own.filltype = Some(ShapeFillType::from(ShapeFillTypeMember::Pattern));
    own.r_id = Some(Box::from("rId10"));
    own.relid = Some(Box::from("rId11"));
    own.src = Some(Box::from("myimage.gif"));
    own.href = Some(Box::from("original.gif"));
    own.imagesize = Some(Box::from("10pt,12.5pt"));
    own.imagealignshape = Some(truth("f"));
    own.imageaspect = Some(ImageScalingBehavior::from(String::from("atleast")));
    own.color = Some(Box::from("blue"));
    own.color2 = Some(Box::from("#ff0000"));
    let shape = typed_stroke(Some(own));
    let found = stroke_fill(&TypedShape::new(&shape, &[])).unwrap();
    assert_eq!(found.kind, VmlFillKind::Pattern);
    assert_eq!(found.relationship.as_deref(), Some("rId10"));
    assert_eq!(found.source.as_deref(), Some("myimage.gif"));
    assert_eq!(found.original.as_deref(), Some("original.gif"));
    assert_eq!(found.size, Some(sized_point(10_000, 12_500)));
    assert!(!found.aligned_with_shape);
    assert_eq!(found.aspect, VmlImageAspect::AtLeast);
    assert_eq!(found.color, Rgba::new(0, 0, 0xFF, 100_000));
    assert_eq!(found.color2, Some(Rgba::new(0xFF, 0, 0, 100_000)));
}

#[test]
fn a_stroke_that_states_nothing_fills_with_part_4s_defaults() {
    let shape = typed_stroke(Some(LineStrokeSettings::default()));
    let found = stroke_fill(&TypedShape::new(&shape, &[])).unwrap();
    assert_eq!(found.kind, VmlFillKind::Solid);
    assert_eq!(found.relationship, None);
    assert_eq!(found.source, None);
    assert_eq!(found.original, None);
    assert_eq!(found.size, None);
    assert!(found.aligned_with_shape);
    assert_eq!(found.aspect, VmlImageAspect::Ignore);
    assert_eq!(found.color, black());
    assert_eq!(found.color2, None);
    assert_eq!(
        stroke_fill(&TypedShape::new(&typed_stroke(None), &[])),
        None
    );
}

#[test]
fn a_stroke_reads_what_it_cannot_as_omitted() {
    let mut own = LineStrokeSettings::default();
    own.filltype = Some(ShapeFillType::from(String::from("stretch")));
    own.relid = Some(Box::from("rId11"));
    own.src = Some(Box::from("  "));
    own.imagesize = Some(Box::from("10pt"));
    own.imagealignshape = Some(truth("maybe"));
    own.imageaspect = Some(ImageScalingBehavior::from(String::from("fit")));
    own.color = Some(Box::from("buttonFace [67]"));
    own.color2 = Some(Box::from("none"));
    let mut shape = typed_stroke(Some(own));
    shape.strokecolor = Some(Box::from("lime"));
    let found = stroke_fill(&TypedShape::new(&shape, &[])).unwrap();
    assert_eq!(found.kind, VmlFillKind::Solid);
    assert_eq!(found.relationship.as_deref(), Some("rId11"));
    assert_eq!(found.source, None);
    assert_eq!(found.size, None);
    assert!(found.aligned_with_shape);
    assert_eq!(found.aspect, VmlImageAspect::Ignore);
    assert_eq!(found.color, Rgba::new(0, 0xFF, 0, 100_000));
    assert_eq!(found.color2, None);
}

#[test]
fn a_stroke_that_states_a_gradient_fills_solid() {
    for kind in ["gradient", "gradientRadial"] {
        let mut stated = LineStrokeSettings::default();
        stated.filltype = Some(ShapeFillType::from(String::from(kind)));
        let shape = typed_stroke(Some(stated));
        let found = stroke_fill(&TypedShape::new(&shape, &[])).unwrap();
        assert_eq!(found.kind, VmlFillKind::Solid, "{kind}");
    }
}

#[test]
fn a_stroke_takes_each_attribute_it_does_not_state_from_the_shapetype() {
    let mut kind = LineStrokeSettings::default();
    kind.filltype = Some(ShapeFillType::from(ShapeFillTypeMember::Tile));
    kind.src = Some(Box::from("type.gif"));
    let mut own = LineStrokeSettings::default();
    own.src = Some(Box::from("own.gif"));
    let shape = typed(Some("t"), [None; 2], None, Some(own));
    let types = [template("t", [None; 2], None, Some(kind))];
    let found = stroke_fill(&TypedShape::new(&shape, &types)).unwrap();
    assert_eq!(found.kind, VmlFillKind::Tile);
    assert_eq!(found.source.as_deref(), Some("own.gif"));
}

#[test]
fn a_fill_states_its_picture_and_the_two_colours_of_a_pattern() {
    let mut own = ShapeFillProperties::default();
    own.r#type = Some(ShapeFillType::from(ShapeFillTypeMember::Pattern));
    own.r_id = Some(Box::from("rId4"));
    own.src = Some(Box::from("myimage.gif"));
    own.href = Some(Box::from("original.gif"));
    own.size = Some(Box::from("1pt,2pt"));
    own.alignshape = Some(truth("false"));
    own.aspect = Some(ImageScalingBehavior::from(String::from("atmost")));
    own.color = Some(Box::from("red"));
    own.color2 = Some(Box::from("#00f"));
    let shape = typed_fill(Some(own));
    let found = fill_image(&TypedShape::new(&shape, &[])).unwrap();
    assert_eq!(found.kind, VmlFillKind::Pattern);
    assert_eq!(found.relationship.as_deref(), Some("rId4"));
    assert_eq!(found.source.as_deref(), Some("myimage.gif"));
    assert_eq!(found.original.as_deref(), Some("original.gif"));
    assert_eq!(found.size, Some(sized_point(1_000, 2_000)));
    assert!(!found.aligned_with_shape);
    assert_eq!(found.aspect, VmlImageAspect::AtMost);
    assert_eq!(found.color, Rgba::new(0xFF, 0, 0, 100_000));
    assert_eq!(found.color2, Some(Rgba::new(0, 0, 0xFF, 100_000)));
}

#[test]
fn a_fill_that_states_nothing_is_solid_white_with_part_4s_defaults() {
    let shape = typed_fill(Some(ShapeFillProperties::default()));
    let found = fill_image(&TypedShape::new(&shape, &[])).unwrap();
    assert_eq!(found.kind, VmlFillKind::Solid);
    assert_eq!(
        (found.relationship, found.source, found.original),
        (None, None, None)
    );
    assert_eq!(found.size, None);
    assert!(found.aligned_with_shape);
    assert_eq!(found.aspect, VmlImageAspect::Ignore);
    assert_eq!(found.color, white());
    assert_eq!(found.color2, Some(white()));
    assert_eq!(fill_image(&TypedShape::new(&typed_fill(None), &[])), None);
}

#[test]
fn a_fill_reads_what_it_cannot_as_omitted_and_takes_the_shapes_fillcolor() {
    let mut own = ShapeFillProperties::default();
    own.r#type = Some(ShapeFillType::from(String::from("stretch")));
    own.size = Some(Box::from("1pt,x"));
    own.alignshape = Some(truth("2"));
    own.aspect = Some(ImageScalingBehavior::from(String::from("fit")));
    own.color = Some(Box::from("windowText [8]"));
    own.color2 = Some(Box::from("#12"));
    let mut shape = typed_fill(Some(own));
    shape.fillcolor = Some(Box::from("yellow"));
    let found = fill_image(&TypedShape::new(&shape, &[])).unwrap();
    assert_eq!(found.kind, VmlFillKind::Solid);
    assert_eq!(found.size, None);
    assert!(found.aligned_with_shape);
    assert_eq!(found.aspect, VmlImageAspect::Ignore);
    assert_eq!(found.color, Rgba::new(0xFF, 0xFF, 0, 100_000));
    assert_eq!(found.color2, Some(white()));

    let mut gradient_own = ShapeFillProperties::default();
    gradient_own.r#type = Some(ShapeFillType::from(ShapeFillTypeMember::GradientRadial));
    let radial = typed_fill(Some(gradient_own));
    let kind = fill_image(&TypedShape::new(&radial, &[])).unwrap().kind;
    assert_eq!(kind, VmlFillKind::GradientRadial);
}

fn shadow_of(shadow_element: Option<ShadowEffect>) -> Option<VmlShadow> {
    let mut shape = ShapeDefinition::default();
    shape.content = shadow_element
        .map(ShapeDefinitionContent::from)
        .into_iter()
        .collect();
    shadow(&TypedShape::new(&shape, &[]))
}

const fn pt(thousandths: i64) -> VmlShadowDistance {
    VmlShadowDistance::Points(thousandths)
}

#[test]
fn a_shadow_that_states_nothing_has_part_4s_defaults() {
    let found = shadow_of(Some(ShadowEffect::default())).unwrap();
    assert!(found.on);
    assert_eq!(found.kind, VmlShadowKind::Single);
    assert_eq!(found.color, Rgba::new(128, 128, 128, 100_000));
    assert_eq!(found.color2, Rgba::new(203, 203, 203, 100_000));
    assert_eq!(
        found.offset,
        VmlShadowOffset {
            x: pt(2_000),
            y: pt(2_000)
        }
    );
    assert_eq!(
        found.offset2,
        VmlShadowOffset {
            x: pt(-2_000),
            y: pt(-2_000)
        }
    );
    assert!(!found.obscured);
    assert_eq!(found.matrix, None);
    assert_eq!(found.origin, [0, 0]);
    assert_eq!(shadow_of(None), None);
}

/// The `offset2` of a shadow of the type `kind` that states `offset` and `offset2`.
fn second_offset(kind: &str, offset: Option<&str>, offset2: Option<&str>) -> VmlShadowOffset {
    let mut own = ShadowEffect::default();
    own.r#type = Some(ShadowType::from(String::from(kind)));
    own.offset = offset.map(Box::from);
    own.offset2 = offset2.map(Box::from);
    shadow_of(Some(own)).unwrap().offset2
}

#[test]
fn an_emboss_with_no_second_offset_has_the_offset_turned_round() {
    for (offset, x, y) in [
        (Some("4pt,4pt"), pt(-4_000), pt(-4_000)),
        (Some("3pt,-1pt"), pt(-3_000), pt(1_000)),
        (
            Some("10%,-20%"),
            VmlShadowDistance::Share(-10_000),
            VmlShadowDistance::Share(20_000),
        ),
        (Some("-9223372036854775.808pt,0pt"), pt(i64::MAX), pt(0)),
        (None, pt(-2_000), pt(-2_000)),
    ] {
        let turned = VmlShadowOffset { x, y };
        assert_eq!(second_offset("emboss", offset, None), turned, "{offset:?}");
        assert_eq!(
            second_offset("emboss", offset, Some("1pt")),
            turned,
            "{offset:?}"
        );
    }
}

#[test]
fn a_shadow_of_another_type_with_no_second_offset_has_part_4s_default() {
    for kind in ["single", "double", "perspective"] {
        assert_eq!(
            second_offset(kind, Some("4pt,4pt"), None),
            VmlShadowOffset {
                x: pt(-2_000),
                y: pt(-2_000)
            },
            "{kind}"
        );
    }
}

#[test]
fn an_emboss_that_states_a_second_offset_keeps_it() {
    assert_eq!(
        second_offset("emboss", Some("4pt,4pt"), Some("1pt,1pt")),
        VmlShadowOffset {
            x: pt(1_000),
            y: pt(1_000)
        }
    );
}

#[test]
fn a_shadow_states_each_of_its_attributes() {
    let mut own = ShadowEffect::default();
    own.on = Some(truth("t"));
    own.r#type = Some(ShadowType::from(String::from("perspective")));
    own.color = Some(Box::from("green"));
    own.color2 = Some(Box::from("#0000ff"));
    own.opacity = Some(Box::from(".5"));
    own.offset = Some(Box::from("38pt,-6pt"));
    own.offset2 = Some(Box::from("1in, 10%"));
    own.obscured = Some(truth("true"));
    own.matrix = Some(Box::from("1.25,-2,,1.5,,.000001"));
    own.origin = Some(Box::from("10%,-10%"));
    let found = shadow_of(Some(own)).unwrap();
    assert!(found.on);
    assert_eq!(found.kind, VmlShadowKind::Perspective);
    assert_eq!(found.color, Rgba::new(0, 0x80, 0, 50_000));
    assert_eq!(found.color2, Rgba::new(0, 0, 0xFF, 50_000));
    assert_eq!(
        found.offset,
        VmlShadowOffset {
            x: pt(38_000),
            y: pt(-6_000)
        }
    );
    assert_eq!(
        found.offset2,
        VmlShadowOffset {
            x: pt(72_000),
            y: VmlShadowDistance::Share(10_000)
        }
    );
    assert!(found.obscured);
    assert_eq!(
        found.matrix,
        Some([
            Some(1_250_000_000),
            Some(-2_000_000_000),
            None,
            Some(1_500_000_000),
            None,
            Some(1_000)
        ])
    );
    assert_eq!(found.origin, [10_000, -10_000]);
}

#[test]
fn a_shadow_that_is_off_or_double_or_emboss_says_so() {
    for (written, kind) in [
        ("single", VmlShadowKind::Single),
        ("double", VmlShadowKind::Double),
        ("emboss", VmlShadowKind::Emboss),
        ("perspective", VmlShadowKind::Perspective),
    ] {
        let mut own = ShadowEffect::default();
        own.on = Some(truth("f"));
        own.r#type = Some(ShadowType::from(String::from(written)));
        let found = shadow_of(Some(own)).unwrap();
        assert!(!found.on);
        assert_eq!(found.kind, kind, "{written}");
    }
}

#[test]
fn an_offset_that_is_a_share_of_the_shape_is_a_share() {
    let mut own = ShadowEffect::default();
    own.offset = Some(Box::from("50%,25%"));
    let found = shadow_of(Some(own)).unwrap();
    assert_eq!(
        found.offset,
        VmlShadowOffset {
            x: VmlShadowDistance::Share(50_000),
            y: VmlShadowDistance::Share(25_000)
        }
    );
}

#[test]
fn an_offset_in_each_unit_is_worked_out_in_thousandths_of_a_point() {
    for (written, thousandths) in [
        ("1in", 72_000),
        ("2.54cm", 72_000),
        ("25.4mm", 72_000),
        ("1pc", 12_000),
        ("4px", 3_000),
        ("4", 3_000),
        ("-1.5pt", -1_500),
    ] {
        let mut own = ShadowEffect::default();
        own.offset = Some(Box::from(format!("{written},0pt")));
        let found = shadow_of(Some(own)).unwrap();
        assert_eq!(found.offset.x, pt(thousandths), "{written}");
    }
}

#[test]
fn a_shadow_reads_what_it_cannot_as_omitted() {
    let mut own = ShadowEffect::default();
    own.on = Some(truth("maybe"));
    own.r#type = Some(ShadowType::from(String::from("shaperelative")));
    own.color = Some(Box::from("buttonShadow [8]"));
    own.color2 = Some(Box::from("#12"));
    own.opacity = Some(Box::from("2"));
    own.offset = Some(Box::from("51%,0"));
    own.offset2 = Some(Box::from("1pt"));
    own.obscured = Some(truth("1x"));
    own.matrix = Some(Box::from("1,2,3"));
    own.origin = Some(Box::from("60%,0"));
    let found = shadow_of(Some(own)).unwrap();
    let defaults = shadow_of(Some(ShadowEffect::default())).unwrap();
    assert_eq!(found, defaults);

    let mut partial = ShadowEffect::default();
    partial.offset = Some(Box::from("1em,0"));
    partial.matrix = Some(Box::from("x,,,,,2"));
    partial.origin = Some(Box::from(".1,-.25"));
    let read = shadow_of(Some(partial)).unwrap();
    assert_eq!(read.offset, defaults.offset);
    assert_eq!(
        read.matrix,
        Some([None, None, None, None, None, Some(2_000_000_000)])
    );
    assert_eq!(read.origin, [10_000, -25_000]);
}

#[test]
fn a_shadow_is_the_shapes_else_the_shapetypes() {
    let mut kind = ShadowEffect::default();
    kind.color = Some(Box::from("red"));
    let shape = typed(Some("t"), [None; 2], None, None);
    let mut types = [template("t", [None; 2], None, None)];
    types[0].content = alloc::vec![ShapeElementContent::from(kind)];
    let found = shadow(&TypedShape::new(&shape, &types)).unwrap();
    assert_eq!(found.color, Rgba::new(0xFF, 0, 0, 100_000));
}

#[test]
fn a_rectangle_reads_its_own_shadow() {
    let mut own = ShadowEffect::default();
    own.color = Some(Box::from("red"));
    own.offset = Some(Box::from("3pt,4pt"));
    let mut element = Rectangle::default();
    element.content = vec![ShapeElementContent::from(own)];
    let found = shadow(&element).unwrap();
    assert_eq!(found.color, Rgba::new(0xFF, 0, 0, 100_000));
    assert_eq!(
        found.offset,
        VmlShadowOffset {
            x: pt(3_000),
            y: pt(4_000)
        }
    );
    assert_eq!(shadow(&Rectangle::default()), None);
}

#[test]
fn a_rectangles_stroke_fill_takes_its_strokecolor_unless_the_stroke_states_a_color() {
    let mut own = LineStrokeSettings::default();
    own.filltype = Some(ShapeFillType::from(ShapeFillTypeMember::Tile));
    own.src = Some(Box::from("line.gif"));
    let mut element = Rectangle::default();
    element.strokecolor = Some(Box::from("lime"));
    element.content = vec![ShapeElementContent::from(own.clone())];
    let found = stroke_fill(&element).unwrap();
    assert_eq!(found.kind, VmlFillKind::Tile);
    assert_eq!(found.source.as_deref(), Some("line.gif"));
    assert_eq!(found.color, Rgba::new(0, 0xFF, 0, 100_000));

    own.color = Some(Box::from("blue"));
    element.content = vec![ShapeElementContent::from(own)];
    let stated = stroke_fill(&element).unwrap();
    assert_eq!(stated.color, Rgba::new(0, 0, 0xFF, 100_000));
    assert_eq!(stroke_fill(&Rectangle::default()), None);
}

#[test]
fn a_shapes_stroke_colour_is_its_own_strokecolor_else_its_shapetypes() {
    let mut types = [template(
        "t",
        [None; 2],
        None,
        Some(LineStrokeSettings::default()),
    )];
    types[0].strokecolor = Some(Box::from("navy"));
    let mut shape = typed(Some("t"), [None; 2], None, None);
    let from_type = stroke_fill(&TypedShape::new(&shape, &types)).unwrap();
    assert_eq!(from_type.color, Rgba::new(0, 0, 0x80, 100_000));

    shape.strokecolor = Some(Box::from("teal"));
    let own = stroke_fill(&TypedShape::new(&shape, &types)).unwrap();
    assert_eq!(own.color, Rgba::new(0, 0x80, 0x80, 100_000));
}

/// The stroke fill and the shadow of `element`.
fn stroke_and_shadow<S>(element: &S) -> (Option<VmlImageFill>, Option<VmlShadow>)
where
    S: StrokeSource + ShadowSource + ?Sized,
{
    (stroke_fill(element), shadow(element))
}

#[test]
fn every_element_with_a_stroke_and_a_shadow_gives_them() {
    let mut own_stroke = LineStrokeSettings::default();
    own_stroke.filltype = Some(ShapeFillType::from(ShapeFillTypeMember::Pattern));
    let mut own_shadow = ShadowEffect::default();
    own_shadow.color = Some(Box::from("green"));
    let children = [
        ShapeElementContent::from(own_stroke.clone()),
        ShapeElementContent::from(own_shadow.clone()),
    ];
    let red = Some(Box::from("red"));
    let found = [
        {
            let mut element = Rectangle::default();
            element.strokecolor.clone_from(&red);
            element.content = children.to_vec();
            stroke_and_shadow(&element)
        },
        {
            let mut element = Oval::default();
            element.strokecolor.clone_from(&red);
            element.content = children.to_vec();
            stroke_and_shadow(&element)
        },
        {
            let mut element = RoundedRectangle::default();
            element.strokecolor.clone_from(&red);
            element.content = children.to_vec();
            stroke_and_shadow(&element)
        },
        {
            let mut element = Line::default();
            element.strokecolor.clone_from(&red);
            element.content = children.to_vec();
            stroke_and_shadow(&element)
        },
        {
            let mut element = ArcSegment::default();
            element.strokecolor.clone_from(&red);
            element.content = children.to_vec();
            stroke_and_shadow(&element)
        },
        {
            let mut element = BezierCurve::default();
            element.strokecolor.clone_from(&red);
            element.content = children.to_vec();
            stroke_and_shadow(&element)
        },
        {
            let mut element = ImageFile::default();
            element.strokecolor.clone_from(&red);
            element.content = children.to_vec();
            stroke_and_shadow(&element)
        },
        {
            let mut element = ShapeTemplate::default();
            element.strokecolor.clone_from(&red);
            element.content = children.to_vec();
            stroke_and_shadow(&element)
        },
        {
            let mut element = MultiplePathLine::default();
            element.strokecolor.clone_from(&red);
            element.content = vec![
                MultiplePathLineContent::from(own_stroke.clone()),
                MultiplePathLineContent::from(own_shadow.clone()),
            ];
            stroke_and_shadow(&element)
        },
        {
            let mut element = ShapeDefinition::default();
            element.strokecolor.clone_from(&red);
            element.content = vec![
                ShapeDefinitionContent::from(own_stroke.clone()),
                ShapeDefinitionContent::from(own_shadow.clone()),
            ];
            stroke_and_shadow(&element)
        },
    ];
    for (each_stroke, each_shadow) in found {
        let stroke_found = each_stroke.unwrap();
        assert_eq!(stroke_found.kind, VmlFillKind::Pattern);
        assert_eq!(stroke_found.color, Rgba::new(0xFF, 0, 0, 100_000));
        assert_eq!(each_shadow.unwrap().color, Rgba::new(0, 0x80, 0, 100_000));
    }

    let mut group = ShapeGroup::default();
    group.content = vec![
        ShapeGroupContent::from(own_stroke),
        ShapeGroupContent::from(own_shadow),
    ];
    let (group_stroke, group_shadow) = stroke_and_shadow(&group);
    let group_found = group_stroke.unwrap();
    assert_eq!(group_found.kind, VmlFillKind::Pattern);
    assert_eq!(group_found.color, black());
    assert_eq!(group_shadow.unwrap().color, Rgba::new(0, 0x80, 0, 100_000));
}

/// A `v:fill` of the `type` given, with `set` applied.
fn fill_with(
    kind: ShapeFillTypeMember,
    set: impl FnOnce(&mut ShapeFillProperties),
) -> ShapeFillProperties {
    let mut fill = gradient_fill(Some(ShapeFillType::from(kind)));
    set(&mut fill);
    fill
}

/// The focus rectangle of a gradient fill that states `position` and `size`.
fn focus_of(position: Option<&str>, size: Option<&str>) -> VmlFocusRectangle {
    let fill = fill_with(ShapeFillTypeMember::GradientRadial, |fill| {
        fill.focusposition = position.map(Box::from);
        fill.focussize = size.map(Box::from);
    });
    let shape = typed(None, [None; 2], Some(fill), None);
    focus_rectangle(&TypedShape::new(&shape, &[]))
}

/// The placement of a fill of `kind` that `set` fills in.
fn placement_of(
    kind: ShapeFillTypeMember,
    set: impl FnOnce(&mut ShapeFillProperties),
) -> Option<VmlFillPlacement> {
    let shape = typed(None, [None; 2], Some(fill_with(kind, set)), None);
    fill_placement(&TypedShape::new(&shape, &[]))
}

const fn focus_box(left: i64, top: i64, width: i64, height: i64) -> VmlFocusRectangle {
    VmlFocusRectangle {
        height,
        left,
        top,
        width,
    }
}

#[test]
fn every_element_with_a_fill_gives_its_gradient() {
    let fill = fill_with(ShapeFillTypeMember::Gradient, |fill| {
        fill.color2 = Some(Box::from("blue"));
        fill.focussize = Some(Box::from("25%,10%"));
    });
    let expected_stops = [
        stop([0xFF, 0, 0], 100_000, 0),
        stop([0, 0, 0xFF], 100_000, 100_000),
    ];
    let found = [
        {
            let mut element = Rectangle::default();
            element.fillcolor = Some(Box::from("red"));
            element.content = vec![ShapeElementContent::from(fill.clone())];
            gradient(&element)
        },
        {
            let mut element = Oval::default();
            element.fillcolor = Some(Box::from("red"));
            element.content = vec![ShapeElementContent::from(fill.clone())];
            gradient(&element)
        },
        {
            let mut element = RoundedRectangle::default();
            element.fillcolor = Some(Box::from("red"));
            element.content = vec![ShapeElementContent::from(fill.clone())];
            gradient(&element)
        },
        {
            let mut element = Line::default();
            element.fillcolor = Some(Box::from("red"));
            element.content = vec![ShapeElementContent::from(fill.clone())];
            gradient(&element)
        },
        {
            let mut element = ArcSegment::default();
            element.fillcolor = Some(Box::from("red"));
            element.content = vec![ShapeElementContent::from(fill.clone())];
            gradient(&element)
        },
        {
            let mut element = BezierCurve::default();
            element.fillcolor = Some(Box::from("red"));
            element.content = vec![ShapeElementContent::from(fill.clone())];
            gradient(&element)
        },
        {
            let mut element = ImageFile::default();
            element.fillcolor = Some(Box::from("red"));
            element.content = vec![ShapeElementContent::from(fill.clone())];
            gradient(&element)
        },
        {
            let mut element = MultiplePathLine::default();
            element.fillcolor = Some(Box::from("red"));
            element.content = vec![MultiplePathLineContent::from(fill)];
            gradient(&element)
        },
    ];
    for each in found {
        let each_gradient = each.unwrap();
        assert_eq!(each_gradient.stops, expected_stops);
        assert_eq!(
            each_gradient.focus_rectangle,
            focus_box(0, 0, 25_000, 10_000)
        );
    }
    assert_eq!(gradient(&Rectangle::default()), None);
}

#[test]
fn the_focus_rectangle_reads_its_position_and_size() {
    assert_eq!(
        focus_of(Some("25%,25%"), Some("10%,20%")),
        focus_box(25_000, 25_000, 10_000, 20_000)
    );
    assert_eq!(
        focus_of(Some(".5,16384f"), Some("0.1,100%")),
        focus_box(50_000, 25_000, 10_000, 100_000)
    );
}

#[test]
fn an_absent_focus_rectangle_is_the_default_of_zero() {
    assert_eq!(focus_of(None, None), focus_box(0, 0, 0, 0));
    assert_eq!(
        focus_of(None, Some("25%,25%")),
        focus_box(0, 0, 25_000, 25_000)
    );
}

#[test]
fn an_unreadable_focus_rectangle_reads_as_absent() {
    for written in ["", "25%", "a,b", "25%,", "25%,25%,25%", "1x,2", "1f2,1"] {
        assert_eq!(
            focus_of(Some(written), Some(written)),
            focus_box(0, 0, 0, 0),
            "{written}"
        );
    }
    assert_eq!(
        focus_of(Some("10%,x"), Some("20%,30%")),
        focus_box(0, 0, 20_000, 30_000)
    );
}

#[test]
fn a_fill_of_no_picture_type_has_no_placement() {
    for kind in [ShapeFillTypeMember::Solid, ShapeFillTypeMember::Gradient] {
        assert_eq!(placement_of(kind, |_| {}), None);
    }
    let shape = typed(None, [None; 2], None, None);
    assert_eq!(fill_placement(&TypedShape::new(&shape, &[])), None);
}

#[test]
fn a_picture_fill_that_states_nothing_takes_the_defaults() {
    for kind in [
        ShapeFillTypeMember::Tile,
        ShapeFillTypeMember::Pattern,
        ShapeFillTypeMember::Frame,
    ] {
        let found = placement_of(kind, |_| {}).unwrap();
        assert!(found.aligned_with_shape);
        assert_eq!(found.aspect, VmlImageAspect::Ignore);
        assert_eq!(
            found.origin,
            VmlSharePair {
                x: 50_000,
                y: 50_000
            }
        );
        assert_eq!(found.position, VmlSharePair { x: 0, y: 0 });
        assert_eq!(
            found.size,
            VmlFillSize {
                height: VmlFillLength::Native,
                width: VmlFillLength::Native,
            }
        );
    }
}

#[test]
fn a_picture_fill_gives_what_it_states() {
    let found = placement_of(ShapeFillTypeMember::Tile, |fill| {
        fill.alignshape = Some(BooleanValue::from(String::from("false")));
        fill.aspect = Some(ImageScalingBehavior::from(
            ImageScalingBehaviorMember::AtMost,
        ));
        fill.origin = Some(Box::from("0.25,-0.25"));
        fill.position = Some(Box::from("52429f,25%"));
        fill.size = Some(Box::from("25pt,50%"));
    })
    .unwrap();
    assert!(!found.aligned_with_shape);
    assert_eq!(found.aspect, VmlImageAspect::AtMost);
    assert_eq!(
        found.origin,
        VmlSharePair {
            x: 25_000,
            y: -25_000
        }
    );
    assert_eq!(
        found.position,
        VmlSharePair {
            x: 80_000,
            y: 25_000
        }
    );
    assert_eq!(
        found.size,
        VmlFillSize {
            height: VmlFillLength::Share(50_000),
            width: VmlFillLength::Length(VmlCoordinate {
                thousandths: 25_000,
                unit: VmlUnit::Pt,
            }),
        }
    );
    let at_least = placement_of(ShapeFillTypeMember::Frame, |fill| {
        fill.aspect = Some(ImageScalingBehavior::from(
            ImageScalingBehaviorMember::AtLeast,
        ));
    })
    .unwrap();
    assert_eq!(at_least.aspect, VmlImageAspect::AtLeast);
}

#[test]
fn an_unreadable_picture_fill_attribute_reads_as_absent() {
    let found = placement_of(ShapeFillTypeMember::Pattern, |fill| {
        fill.alignshape = Some(BooleanValue::from(String::from("maybe")));
        fill.aspect = Some(ImageScalingBehavior::from(String::from("wavy")));
        fill.origin = Some(Box::from("left,top"));
        fill.position = Some(Box::from("0.5"));
        fill.size = Some(Box::from("25pt,15furlongs"));
    })
    .unwrap();
    assert!(found.aligned_with_shape);
    assert_eq!(found.aspect, VmlImageAspect::Ignore);
    assert_eq!(
        found.origin,
        VmlSharePair {
            x: 50_000,
            y: 50_000
        }
    );
    assert_eq!(found.position, VmlSharePair { x: 0, y: 0 });
    assert_eq!(found.size.width, VmlFillLength::Native);
}

#[test]
fn a_picture_fill_takes_an_attribute_the_shape_leaves_out_from_its_shapetype() {
    let type_fill = fill_with(ShapeFillTypeMember::Tile, |fill| {
        fill.position = Some(Box::from("25%,25%"));
        fill.origin = Some(Box::from("0,0"));
    });
    let types = [template("t", [None; 2], Some(type_fill), None)];
    let mut own = fill_with(ShapeFillTypeMember::Tile, |fill| {
        fill.origin = Some(Box::from("1,1"));
    });
    own.size = Some(Box::from("10pt,10pt"));
    let shape = typed(Some("#t"), [None; 2], Some(own), None);
    let found = fill_placement(&TypedShape::new(&shape, &types)).unwrap();
    assert_eq!(
        found.origin,
        VmlSharePair {
            x: 100_000,
            y: 100_000
        }
    );
    assert_eq!(
        found.position,
        VmlSharePair {
            x: 25_000,
            y: 25_000
        }
    );
}

fn text_path_of(fitshape: Option<&str>, string: Option<&str>) -> TextLayoutPath {
    let mut path = TextLayoutPath::default();
    path.fitshape = fitshape.map(truth);
    path.string = string.map(Box::from);
    path
}

fn fitshape_of(path: &TextLayoutPath) -> Option<&BooleanValue> {
    path.fitshape.as_ref()
}

fn string_of(path: &TextLayoutPath) -> Option<&str> {
    path.string.as_deref()
}

/// A shapetype `kind` holding `path`, if any.
fn kind_with(path: Option<TextLayoutPath>) -> ShapeTemplate {
    let mut kind = ShapeTemplate::default();
    kind.id = Some(Box::from("kind"));
    kind.content = path.map(ShapeElementContent::from).into_iter().collect();
    kind
}

/// A shape of type `kind` holding `path`, if any.
fn shape_with(path: Option<TextLayoutPath>) -> ShapeDefinition {
    let mut shape = typed(Some("#kind"), [None; 2], None, None);
    shape.content = path.map(ShapeDefinitionContent::from).into_iter().collect();
    shape
}

#[test]
fn a_text_path_attribute_is_the_shapes_own_else_the_shapetypes() {
    let types = [kind_with(Some(text_path_of(Some("t"), Some("type"))))];

    let on_type = shape_with(Some(text_path_of(None, None)));
    let from_type = TypedShape::new(&on_type, &types);
    assert_eq!(
        from_type.text_path_attribute(fitshape_of),
        Some(&truth("t"))
    );
    assert_eq!(from_type.text_path_attribute(string_of), Some("type"));

    let bare_types = [kind_with(None)];
    let on_shape = shape_with(Some(text_path_of(Some("f"), Some("shape"))));
    let from_shape = TypedShape::new(&on_shape, &bare_types);
    assert_eq!(
        from_shape.text_path_attribute(fitshape_of),
        Some(&truth("f"))
    );
    assert_eq!(from_shape.text_path_attribute(string_of), Some("shape"));

    let on_both = shape_with(Some(text_path_of(Some("f"), Some("shape"))));
    let from_both = TypedShape::new(&on_both, &types);
    assert_eq!(
        from_both.text_path_attribute(fitshape_of),
        Some(&truth("f"))
    );
    assert_eq!(from_both.text_path_attribute(string_of), Some("shape"));

    let on_neither = shape_with(Some(text_path_of(None, None)));
    let silent_types = [kind_with(Some(text_path_of(None, None)))];
    let from_neither = TypedShape::new(&on_neither, &silent_types);
    assert_eq!(from_neither.text_path_attribute(fitshape_of), None);
    assert_eq!(from_neither.text_path_attribute(string_of), None);
}

fn image_with(gain: Option<&str>, black_level: Option<&str>, gamma: Option<&str>) -> ImageData {
    let mut data = ImageData::default();
    data.gain = gain.map(Box::from);
    data.blacklevel = black_level.map(Box::from);
    data.gamma = gamma.map(Box::from);
    data
}

fn near(found: Option<f64>, expected: f64) -> bool {
    found.is_some_and(|value| (value - expected).abs() < 1e-9_f64)
}

#[test]
fn an_image_level_reads_a_decimal_a_percent_and_65536ths() {
    assert!(near(image_level(Some("0.25")), 0.25));
    assert!(near(image_level(Some(".5")), 0.5));
    assert!(near(image_level(Some("2")), 2.0));
    assert!(near(image_level(Some("-0.5")), -0.5));
    assert!(near(image_level(Some("50%")), 0.5));
    assert!(near(image_level(Some("32768f")), 0.5));
    assert!(near(image_level(Some("19661f")), 19661.0 / 65536.0));
    assert!(near(image_level(Some("-19661f")), -19661.0 / 65536.0));
    assert!(near(image_level(Some("-50%")), -0.5));
}

#[test]
fn an_image_level_absent_or_unreadable_is_none() {
    for text in [
        None,
        Some(""),
        Some("."),
        Some("f"),
        Some("%"),
        Some("1.5f"),
        Some("abc"),
        Some("1e3"),
        Some("1.2.3"),
    ] {
        assert_eq!(image_level(text), None, "{text:?}");
    }
}

#[test]
fn an_image_level_is_the_shapes_own_else_the_shapetypes() {
    let mut kind = ShapeTemplate::default();
    kind.id = Some(Box::from("kind"));
    kind.content = vec![ShapeElementContent::from(image_with(
        Some("50%"),
        Some("32768f"),
        None,
    ))];
    let types = [kind];

    let mut own = typed(Some("#kind"), [None; 2], None, None);
    own.content = vec![ShapeDefinitionContent::from(image_with(
        Some("0.25"),
        None,
        None,
    ))];
    let from_own = TypedShape::new(&own, &types);
    assert!(near(from_own.image_gain(), 0.25));
    assert!(near(from_own.image_black_level(), 0.5));
    assert_eq!(from_own.image_gamma(), None);

    let bare = typed(Some("#kind"), [None; 2], None, None);
    let from_type = TypedShape::new(&bare, &types);
    assert!(near(from_type.image_gain(), 0.5));
    assert!(near(from_type.image_black_level(), 0.5));

    let none = [ShapeTemplate::default()];
    assert_eq!(TypedShape::new(&bare, &none).image_gain(), None);
}
