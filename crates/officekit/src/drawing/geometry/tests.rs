use officekit_markup::drawing::{
    AdjustableAngleMethods, AdjustableCoordinateMethods, CustomGeometry, DrawArcTo, DrawLineTo,
    ListOfShapeAdjustValues, ListOfShapeGuides, ListOfShapePaths, MovePathTo, PathFillMode,
    PositiveCoordinate, PresetShapeTypes, ShapeGuide, ShapePath, ShapePathContent, ShapePathPoint,
    ShapeTextRectangle,
};

use super::presets::PRESETS;
use super::text_warps::TEXT_WARPS;
use super::{
    ONE, Outline, OutlinePath, PathCommand, PathFill, Point, SCALE, TURN, TextRectangle, TextWarp,
    UnknownPreset, angle, between, custom, preset, preset_adjusts, sine_cosine, square_root,
    text_warp,
};

/// A 60000th of a degree as a guide's value.
const DEGREE: i128 = 60_000 * SCALE;

/// How far a sine or a cosine may be from the true value: 2^-54.
const SHARE_ERROR: i128 = ONE >> 54;
/// The width of the frame the text warps are tried in.
const WARP_WIDTH: i64 = 2_000_000;

/// The height of the frame the text warps are tried in.
const WARP_HEIGHT: i64 = 1_000_000;

/// The names `presetTextWarpDefinitions.xml` defines, sorted.
const TEXT_WARP_NAMES: [&str; 40] = [
    "textArchDown",
    "textArchDownPour",
    "textArchUp",
    "textArchUpPour",
    "textButton",
    "textButtonPour",
    "textCanDown",
    "textCanUp",
    "textCascadeDown",
    "textCascadeUp",
    "textChevron",
    "textChevronInverted",
    "textCircle",
    "textCirclePour",
    "textCurveDown",
    "textCurveUp",
    "textDeflate",
    "textDeflateBottom",
    "textDeflateInflate",
    "textDeflateInflateDeflate",
    "textDeflateTop",
    "textDoubleWave1",
    "textFadeDown",
    "textFadeLeft",
    "textFadeRight",
    "textFadeUp",
    "textInflate",
    "textInflateBottom",
    "textInflateTop",
    "textPlain",
    "textRingInside",
    "textRingOutside",
    "textSlantDown",
    "textSlantUp",
    "textStop",
    "textTriangle",
    "textTriangleInverted",
    "textWave1",
    "textWave2",
    "textWave4",
];

/// The point at `x` and `y`.
const fn at(x: i64, y: i64) -> Point {
    Point { x, y }
}

/// An `a:arcTo` of the radii `w_r` and `h_r` from the angle `start` through `swing`.
fn arc_to(w_r: &str, h_r: &str, start: &str, swing: &str) -> ShapePathContent {
    let mut arc = DrawArcTo::default();
    arc.w_r = Some(AdjustableCoordinateMethods::from(w_r.to_owned()));
    arc.h_r = Some(AdjustableCoordinateMethods::from(h_r.to_owned()));
    arc.st_ang = Some(AdjustableAngleMethods::from(start.to_owned()));
    arc.sw_ang = Some(AdjustableAngleMethods::from(swing.to_owned()));
    ShapePathContent::from(arc)
}

/// A custom geometry of `guides` and `paths`.
fn geometry(guides: Vec<ShapeGuide>, paths: Vec<ShapePath>) -> CustomGeometry {
    let mut geometry = CustomGeometry::default();
    if !guides.is_empty() {
        let mut list = ListOfShapeGuides::default();
        list.shape_guide = guides;
        geometry.list_of_shape_guides = Some(Box::new(list));
    }
    let mut list = ListOfShapePaths::default();
    list.shape_path = paths;
    geometry.list_of_shape_paths = Box::new(list);
    geometry
}

/// An `a:gd` named `name` of the formula `fmla`.
fn guide(name: &str, fmla: &str) -> ShapeGuide {
    let mut guide = ShapeGuide::default();
    guide.name = Some(Box::from(name));
    guide.fmla = Some(Box::from(fmla));
    guide
}

/// Each command's letter: `M` a move, `L` a line, `Q` and `C` the curves, `Z` a close.
fn letters(commands: &[PathCommand]) -> String {
    commands
        .iter()
        .map(|command| match *command {
            PathCommand::Close => 'Z',
            PathCommand::CubicTo {
                control_1: _first,
                control_2: _second,
                end: _end,
            } => 'C',
            PathCommand::LineTo(_) => 'L',
            PathCommand::MoveTo(_) => 'M',
            PathCommand::QuadTo {
                control: _control,
                end: _end,
            } => 'Q',
        })
        .collect()
}

/// An `a:lnTo` to `x` and `y`.
fn line_to(x: &str, y: &str) -> ShapePathContent {
    let mut line = DrawLineTo::default();
    line.shape_path_point = Box::new(point(x, y));
    ShapePathContent::from(line)
}

/// An `a:moveTo` to `x` and `y`.
fn move_to(x: &str, y: &str) -> ShapePathContent {
    let mut moved = MovePathTo::default();
    moved.shape_path_point = Box::new(point(x, y));
    ShapePathContent::from(moved)
}

/// An `a:path` of `content`.
fn path(content: Vec<ShapePathContent>) -> ShapePath {
    let mut path = ShapePath::default();
    path.content = content;
    path
}

/// An `a:pt` at `x` and `y`.
fn point(x: &str, y: &str) -> ShapePathPoint {
    let mut point = ShapePathPoint::default();
    point.x = Some(AdjustableCoordinateMethods::from(x.to_owned()));
    point.y = Some(AdjustableCoordinateMethods::from(y.to_owned()));
    point
}

/// The x of a move to each of `texts`, in a frame 1 828 800 by 914 400.
fn moved_x(texts: &[&str]) -> Vec<i64> {
    let moves = texts.iter().map(|x| move_to(x, "0")).collect();
    let outline = custom(&geometry(Vec::new(), vec![path(moves)]), 1_828_800, 914_400);
    points(&outline).iter().map(|place| place.x).collect()
}

/// Every point of an outline.
fn points(outline: &Outline) -> Vec<Point> {
    outline
        .paths
        .iter()
        .flat_map(|path| &path.commands)
        .flat_map(|command| match *command {
            PathCommand::CubicTo {
                control_1,
                control_2,
                end,
            } => vec![control_1, control_2, end],
            PathCommand::LineTo(to) | PathCommand::MoveTo(to) => vec![to],
            PathCommand::QuadTo { control, end } => vec![control, end],
            PathCommand::Close => Vec::new(),
        })
        .collect()
}

/// The commands of the only path of `outline`.
fn only_path(outline: &Outline) -> &[PathCommand] {
    assert_eq!(outline.paths.len(), 1);
    &outline.paths[0].commands
}

#[test]
fn right_arrow_in_100_by_60() {
    let outline = preset("rightArrow", None, 100, 60).unwrap();
    assert_eq!(
        only_path(&outline),
        [
            PathCommand::MoveTo(at(0, 15)),
            PathCommand::LineTo(at(70, 15)),
            PathCommand::LineTo(at(70, 0)),
            PathCommand::LineTo(at(100, 30)),
            PathCommand::LineTo(at(70, 60)),
            PathCommand::LineTo(at(70, 45)),
            PathCommand::LineTo(at(0, 45)),
            PathCommand::Close,
        ]
    );
    assert_eq!(outline.paths[0].fill, PathFill::Norm);
    assert!(outline.paths[0].stroke);
}

#[test]
fn the_table_and_up_arrow_are_the_187_members_of_st_shape_type() {
    // The file's 187 definitions hold `upDownArrow` twice and no `upArrow`.
    assert_eq!(PRESETS.len(), 186);
    assert!(PRESETS.is_sorted_by(|left, right| left.name < right.name));
    assert!(PRESETS.iter().all(|found| found.name != "upArrow"));
    let names = PRESETS.iter().map(|found| found.name).chain(["upArrow"]);
    for name in names {
        assert!(
            PresetShapeTypes::from(name.to_owned()).value().is_ok(),
            "{name}"
        );
    }
}

#[test]
fn every_preset_gives_a_path_in_both_frames() {
    let names = PRESETS.iter().map(|found| found.name).chain(["upArrow"]);
    for name in names {
        let sized = PRESETS
            .iter()
            .find(|found| found.name == name)
            .is_some_and(|found| {
                found
                    .paths
                    .iter()
                    .any(|path| path.w.is_some() || path.h.is_some())
            });
        for (width, height) in [(100, 60), (914_400, 914_400)] {
            let outline = preset(name, None, width, height).unwrap();
            assert!(!outline.paths.is_empty(), "{name} has no path");
            if sized {
                continue;
            }
            for found in points(&outline) {
                assert!(
                    (-width..=2 * width).contains(&found.x)
                        && (-height..=2 * height).contains(&found.y),
                    "{name} in {width} by {height} has the point {found:?}"
                );
            }
        }
    }
}

#[test]
fn an_arc_of_a_quarter_turn_is_one_cubic_curve() {
    let shape = geometry(
        Vec::new(),
        vec![path(vec![
            move_to("100", "50"),
            arc_to("50", "50", "0", "5400000"),
        ])],
    );
    assert_eq!(
        only_path(&custom(&shape, 100, 100)),
        [
            PathCommand::MoveTo(at(100, 50)),
            PathCommand::CubicTo {
                control_1: at(100, 78),
                control_2: at(78, 100),
                end: at(50, 100),
            },
        ]
    );
}

#[test]
fn an_arc_of_three_quarters_is_three_curves_ending_on_the_ray() {
    let shape = geometry(
        Vec::new(),
        vec![path(vec![
            move_to("90", "30"),
            arc_to("40", "20", "0", "16200000"),
        ])],
    );
    let outline = custom(&shape, 100, 100);
    assert_eq!(letters(only_path(&outline)), "MCCC");
    let ends: Vec<Point> = points(&outline).into_iter().skip(3).step_by(3).collect();
    assert_eq!(ends, [at(50, 50), at(10, 30), at(50, 10)]);
}

#[test]
fn an_arc_starts_and_ends_where_the_rays_meet_the_ellipse() {
    // The ray at 45 degrees meets the ellipse of radii 40 and 20 at (17.889, 17.889) from its
    // centre, so the centre is at (50.111, 50.111) and the ray at 90 degrees ends the arc 20 below.
    let shape = geometry(
        Vec::new(),
        vec![path(vec![
            move_to("68", "68"),
            arc_to("40", "20", "2700000", "2700000"),
        ])],
    );
    let outline = custom(&shape, 100, 100);
    assert_eq!(letters(only_path(&outline)), "MC");
    assert_eq!(points(&outline).last(), Some(&at(50, 70)));
}

#[test]
fn an_arc_with_no_radius_or_no_swing_draws_nothing() {
    let shape = geometry(
        Vec::new(),
        vec![
            path(vec![move_to("10", "10"), arc_to("0", "20", "0", "5400000")]),
            path(vec![move_to("10", "10"), arc_to("20", "20", "0", "0")]),
        ],
    );
    let outline = custom(&shape, 100, 100);
    for found in &outline.paths {
        assert_eq!(found.commands, [PathCommand::MoveTo(at(10, 10))]);
    }
}

#[test]
fn the_shapes_own_adjust_value_replaces_the_presets() {
    let mut own = ListOfShapeAdjustValues::default();
    own.shape_guide = vec![guide("adj1", "val 100000")];
    let outline = preset("rightArrow", Some(&own), 100, 60).unwrap();
    assert_eq!(only_path(&outline)[0], PathCommand::MoveTo(at(0, 0)));
}

#[test]
fn up_arrow_is_down_arrow_turned_top_to_bottom() {
    let up = preset("upArrow", None, 100, 60).unwrap();
    let down = preset("downArrow", None, 100, 60).unwrap();
    let turned: Vec<Point> = points(&down)
        .into_iter()
        .map(|found| at(found.x, 60 - found.y))
        .collect();
    assert_eq!(points(&up), turned);
    assert_eq!(
        (up.text_rectangle.top, up.text_rectangle.bottom),
        (
            60 - down.text_rectangle.bottom,
            60 - down.text_rectangle.top
        )
    );
}

#[test]
fn an_unknown_name_is_an_error() {
    assert_eq!(
        preset("noSuchShape", None, 1, 1),
        Err(UnknownPreset("noSuchShape".to_owned()))
    );
}

#[test]
fn the_text_rectangle_is_the_rect_or_the_whole_frame() {
    let rounded = preset("roundRect", None, 100, 60).unwrap();
    assert_eq!(
        rounded.text_rectangle,
        TextRectangle {
            bottom: 57,
            left: 3,
            right: 97,
            top: 3,
        }
    );
    let plain = custom(
        &geometry(Vec::new(), vec![path(vec![move_to("0", "0")])]),
        100,
        60,
    );
    assert_eq!(
        plain.text_rectangle,
        TextRectangle {
            bottom: 60,
            left: 0,
            right: 100,
            top: 0,
        }
    );
    let mut rect = ShapeTextRectangle::default();
    rect.l = Some(AdjustableCoordinateMethods::from("wd4".to_owned()));
    rect.t = Some(AdjustableCoordinateMethods::from("5".to_owned()));
    rect.r = Some(AdjustableCoordinateMethods::from("hc".to_owned()));
    rect.b = Some(AdjustableCoordinateMethods::from("vc".to_owned()));
    let mut shape = geometry(Vec::new(), vec![path(vec![move_to("0", "0")])]);
    shape.shape_text_rectangle = Some(Box::new(rect));
    assert_eq!(
        custom(&shape, 100, 60).text_rectangle,
        TextRectangle {
            bottom: 30,
            left: 25,
            right: 50,
            top: 5,
        }
    );
}

#[test]
fn a_path_of_its_own_size_is_stretched_to_the_frame() {
    let mut sized = path(vec![move_to("0", "0"), line_to("10", "10")]);
    sized.w = Some(PositiveCoordinate::from("10".to_owned()));
    sized.h = Some(PositiveCoordinate::from("10".to_owned()));
    let outline = custom(&geometry(Vec::new(), vec![sized]), 100, 60);
    assert_eq!(
        only_path(&outline),
        [
            PathCommand::MoveTo(at(0, 0)),
            PathCommand::LineTo(at(100, 60))
        ]
    );
}

#[test]
fn fill_modes_and_stroke_are_kept_in_order() {
    let mut paths = Vec::new();
    for fill in ["none", "darken", "lightenLess"] {
        let mut filled = path(vec![move_to("0", "0")]);
        filled.fill = Some(PathFillMode::from(fill.to_owned()));
        paths.push(filled);
    }
    let mut unstroked = path(vec![move_to("0", "0")]);
    unstroked.stroke = Some(Box::from("false"));
    paths.push(unstroked);
    let outline = custom(&geometry(Vec::new(), paths), 10, 10);
    let found: Vec<(PathFill, bool)> = outline
        .paths
        .iter()
        .map(|path: &OutlinePath| (path.fill, path.stroke))
        .collect();
    assert_eq!(
        found,
        [
            (PathFill::None, true),
            (PathFill::Darken, true),
            (PathFill::LightenLess, true),
            (PathFill::Norm, false),
        ]
    );
}

#[test]
fn each_formula_gives_the_value_its_definition_gives() {
    let formulas = [
        ("*/ 6 4 3", 8),
        ("+- 5 4 2", 7),
        ("+/ 5 4 3", 3),
        ("?: -1 4 9", 9),
        ("?: 1 4 9", 4),
        ("abs -6", 6),
        ("at2 1 1", 2_700_000),
        ("at2 -1 -1", -8_100_000),
        ("cat2 10 3 4", 6),
        ("cat2 10 -3 4", -6),
        ("cos 10 3600000", 5),
        ("max 3 8", 8),
        ("min 3 8", 3),
        ("mod 2 3 6", 7),
        ("pin 0 15 10", 10),
        ("sat2 10 3 4", 8),
        ("sin 10 1800000", 5),
        ("sqrt 49", 7),
        ("tan 10 2700000", 10),
        ("val 7", 7),
    ];
    let guides = formulas
        .iter()
        .enumerate()
        .map(|(index, (formula, _))| guide(&format!("g{index}"), formula))
        .collect();
    let moves = (0..formulas.len())
        .map(|index| move_to(&format!("g{index}"), "0"))
        .collect();
    let outline = custom(&geometry(guides, vec![path(moves)]), 100, 100);
    let found: Vec<i64> = points(&outline).iter().map(|place| place.x).collect();
    let expected: Vec<i64> = formulas.iter().map(|(_, value)| *value).collect();
    assert_eq!(found, expected);
}

#[test]
fn a_name_nothing_defines_and_a_division_by_zero_are_0() {
    let shape = geometry(
        vec![guide("zero", "*/ 1 1 0")],
        vec![path(vec![move_to("zero", "nothing")])],
    );
    assert_eq!(
        only_path(&custom(&shape, 100, 100)),
        [PathCommand::MoveTo(at(0, 0))]
    );
}

#[test]
fn a_line_to_a_measure_ends_at_its_length_in_emus() {
    let shape = geometry(
        Vec::new(),
        vec![path(vec![move_to("0", "0"), line_to("1in", "2.54cm")])],
    );
    assert_eq!(
        only_path(&custom(&shape, 1_828_800, 914_400)),
        [
            PathCommand::MoveTo(at(0, 0)),
            PathCommand::LineTo(at(914_400, 914_400)),
        ]
    );
}

#[test]
fn an_inch_in_each_unit_is_914_400_emus() {
    assert_eq!(
        moved_x(&["1in", "2.54cm", "25.4mm", "72pt", "6pc", "6pi"]),
        [914_400; 6]
    );
}

#[test]
fn a_measure_keeps_its_sign_and_rounds_its_fraction_once() {
    // 0.0001 mm is 3.6 EMUs.
    assert_eq!(moved_x(&["-0.5in", "0.0001mm"]), [-457_200, 4]);
}

#[test]
fn a_measure_of_any_length_counts_while_its_emus_fit() {
    assert_eq!(
        moved_x(&[
            "1.000000000000000000000000in",
            "99999999999999999999999999999in"
        ]),
        [914_400, 0]
    );
}

#[test]
fn a_text_that_is_no_measure_counts_as_0() {
    assert_eq!(
        moved_x(&["2cm", "2.cm", "2CM", ".5in", "2px", "cm", "-in", "+1in"]),
        [720_000, 0, 0, 0, 0, 0, 0, 0]
    );
}

#[test]
fn an_arc_of_measured_radii_ends_where_its_radii_say() {
    let shape = geometry(
        Vec::new(),
        vec![path(vec![
            move_to("914400", "457200"),
            arc_to("0.5in", "0.5in", "0", "5400000"),
        ])],
    );
    let outline = custom(&shape, 914_400, 914_400);
    assert_eq!(letters(only_path(&outline)), "MC");
    assert_eq!(points(&outline).last(), Some(&at(457_200, 914_400)));
}

#[test]
fn a_measured_text_rectangle_edge_counts_its_emus() {
    let mut rect = ShapeTextRectangle::default();
    rect.l = Some(AdjustableCoordinateMethods::from("0.1in".to_owned()));
    rect.t = Some(AdjustableCoordinateMethods::from("0".to_owned()));
    rect.r = Some(AdjustableCoordinateMethods::from("w".to_owned()));
    rect.b = Some(AdjustableCoordinateMethods::from("b".to_owned()));
    let mut shape = geometry(Vec::new(), vec![path(vec![move_to("0", "0")])]);
    shape.shape_text_rectangle = Some(Box::new(rect));
    assert_eq!(
        custom(&shape, 914_400, 914_400).text_rectangle,
        TextRectangle {
            bottom: 914_400,
            left: 91_440,
            right: 914_400,
            top: 0,
        }
    );
}

#[test]
fn a_measure_in_a_path_of_its_own_size_is_stretched_like_a_number() {
    let mut sized = path(vec![move_to("0", "0"), line_to("1in", "0.5in")]);
    sized.w = Some(PositiveCoordinate::from("1828800".to_owned()));
    sized.h = Some(PositiveCoordinate::from("914400".to_owned()));
    let outline = custom(&geometry(Vec::new(), vec![sized]), 100, 60);
    assert_eq!(
        only_path(&outline),
        [
            PathCommand::MoveTo(at(0, 0)),
            PathCommand::LineTo(at(50, 30))
        ]
    );
}

#[test]
fn the_sine_is_exact_at_each_quarter_turn_and_close_at_30_degrees() {
    assert_eq!(sine_cosine(0), (0, ONE));
    assert_eq!(sine_cosine(90 * DEGREE), (ONE, 0));
    assert_eq!(sine_cosine(180 * DEGREE), (0, -ONE));
    assert_eq!(sine_cosine(270 * DEGREE), (-ONE, 0));
    assert_eq!(sine_cosine(-90 * DEGREE), (-ONE, 0));
    let (sine, cosine) = sine_cosine(30 * DEGREE);
    assert!((sine - ONE / 2).abs() <= SHARE_ERROR, "{sine}");
    let (other_sine, other_cosine) = sine_cosine(60 * DEGREE);
    assert!(
        (other_cosine - ONE / 2).abs() <= SHARE_ERROR,
        "{other_cosine}"
    );
    assert_eq!((sine, cosine), (other_cosine, other_sine));
}

#[test]
fn the_angle_of_the_tangents_0_1_and_minus_1() {
    assert_eq!(angle(SCALE, 0), 0);
    assert!((angle(SCALE, SCALE) - TURN / 8).abs() <= 1);
    assert!((angle(SCALE, -SCALE) + TURN / 8).abs() <= 1);
    assert_eq!(angle(-SCALE, 0), TURN / 2);
    assert_eq!(angle(0, SCALE), TURN / 4);
    assert_eq!(angle(0, -SCALE), -TURN / 4);
    assert_eq!(angle(0, 0), 0);
}

#[test]
fn the_square_roots_of_0_1_2_and_10_to_the_18() {
    assert_eq!(square_root(0), 0);
    assert_eq!(square_root(1), 1);
    assert_eq!(square_root(2), 1);
    assert_eq!(square_root(1_000_000_000_000_000_000), 1_000_000_000);
    assert_eq!(square_root(-4), 0);
    // sqrt 2 as a guide's value: 1.41421356 units are 92681.9 parts.
    assert_eq!(square_root(2 * SCALE * SCALE), 92_681);
}

/// Where each step of `commands` ends.
fn ends(commands: &[PathCommand]) -> Vec<Point> {
    commands
        .iter()
        .filter_map(|command| step_points(*command).last().copied())
        .collect()
}

/// The points of one step: a curve's control points, then where the step ends.
fn step_points(command: PathCommand) -> Vec<Point> {
    match command {
        PathCommand::CubicTo {
            control_1,
            control_2,
            end,
        } => vec![control_1, control_2, end],
        PathCommand::LineTo(to) | PathCommand::MoveTo(to) => vec![to],
        PathCommand::QuadTo { control, end } => vec![control, end],
        PathCommand::Close => Vec::new(),
    }
}

/// A path of one line from `from` to `to`.
const fn line(from: Point, to: Point) -> [PathCommand; 2] {
    [PathCommand::MoveTo(from), PathCommand::LineTo(to)]
}

/// The adjust values of `guides`, as an `a:avLst` of a text warp.
fn warp_adjust(guides: Vec<ShapeGuide>) -> ListOfShapeAdjustValues {
    let mut list = ListOfShapeAdjustValues::default();
    list.shape_guide = guides;
    list
}

/// Every point of a text warp's paths.
fn warp_points(warp: &TextWarp) -> Vec<Point> {
    warp.paths
        .iter()
        .flatten()
        .flat_map(|command| step_points(*command))
        .collect()
}

#[test]
fn the_text_warp_table_holds_the_40_names_of_the_file_sorted() {
    let names: Vec<&str> = TEXT_WARPS.iter().map(|found| found.name).collect();
    assert_eq!(names, TEXT_WARP_NAMES);
}

#[test]
fn every_text_warp_gives_paths_that_each_start_with_a_move() {
    for name in TEXT_WARP_NAMES {
        let warp = text_warp(name, None, WARP_WIDTH, WARP_HEIGHT).unwrap();
        assert!(!warp.paths.is_empty(), "{name} has no path");
        for path in &warp.paths {
            assert!(
                matches!(path.first(), Some(PathCommand::MoveTo(_))),
                "{name} has the path {path:?}"
            );
        }
    }
}

#[test]
fn arch_down_starts_at_the_left_end_of_the_frames_ellipse() {
    // adj is 0, so adval is 0 and v1 is 10,800,000; nv1 is not above 0, so stAng is v1, half a
    // turn. w2, v1 and w1 are above 0, so c0 is d1, adval - stAng, and stAng above 0 makes it
    // swAng: minus half a turn. wt2 is wd2 sin 180 degrees, 0, and ht2 is hd2 cos 180 degrees, -hd2;
    // so dx2, cat2 wd2 ht2 wt2, is wd2 ht2 / |ht2|, -wd2, and dy2, sat2 hd2 ht2 wt2, is 0. The path
    // moves to (hc - wd2, vc) and swings back half a turn through the bottom of the ellipse of
    // radii wd2 and hd2 to its right end, in two curves.
    let warp = text_warp("textArchDown", None, WARP_WIDTH, WARP_HEIGHT).unwrap();
    assert_eq!(warp.paths.len(), 1);
    assert_eq!(letters(&warp.paths[0]), "MCC");
    assert_eq!(
        ends(&warp.paths[0]),
        [
            at(WARP_WIDTH / 2 - WARP_WIDTH / 2, WARP_HEIGHT / 2),
            at(WARP_WIDTH / 2, WARP_HEIGHT / 2 + WARP_HEIGHT / 2),
            at(WARP_WIDTH / 2 + WARP_WIDTH / 2, WARP_HEIGHT / 2),
        ]
    );
}

#[test]
fn plain_is_the_frames_top_edge_and_its_bottom_edge() {
    // adj is 50,000, so a is 50,000, mid is w / 2 and midDir, mid - hc, is 0. dx is dl2, twice
    // mid - l: w. xr is l + dx, w, and xl is r - dx, 0. midDir is not above 0, so tlx is xl, trx
    // is r, blx is l and brx is xr.
    let warp = text_warp("textPlain", None, WARP_WIDTH, WARP_HEIGHT).unwrap();
    assert_eq!(
        warp.paths,
        [
            line(at(0, 0), at(WARP_WIDTH, 0)).to_vec(),
            line(at(0, WARP_HEIGHT), at(WARP_WIDTH, WARP_HEIGHT)).to_vec(),
        ]
    );
}

#[test]
fn the_warps_own_adjust_value_replaces_the_definitions() {
    // adj 60,000: mid is 6/10 of w and midDir is above 0, so dx is dr2, twice r - mid: 8/10 of w.
    // tlx is l, trx is xr, l + dx, blx is xl, r - dx, and brx is r.
    let own = warp_adjust(vec![guide("adj", "val 60000")]);
    let warp = text_warp("textPlain", Some(&own), WARP_WIDTH, WARP_HEIGHT).unwrap();
    assert_ne!(
        warp,
        text_warp("textPlain", None, WARP_WIDTH, WARP_HEIGHT).unwrap()
    );
    assert_eq!(
        warp.paths,
        [
            line(at(0, 0), at(WARP_WIDTH * 8 / 10, 0)).to_vec(),
            line(
                at(WARP_WIDTH * 2 / 10, WARP_HEIGHT),
                at(WARP_WIDTH, WARP_HEIGHT)
            )
            .to_vec(),
        ]
    );
}

#[test]
fn an_unknown_text_warp_is_an_error() {
    for name in ["textNoShape", "textNothing"] {
        assert_eq!(
            text_warp(name, None, WARP_WIDTH, WARP_HEIGHT),
            Err(UnknownPreset(name.to_owned()))
        );
    }
}

#[test]
fn a_wave_in_a_frame_twice_as_wide_has_every_x_twice_as_large() {
    let narrow = warp_points(&text_warp("textWave1", None, WARP_WIDTH, WARP_HEIGHT).unwrap());
    let wide = warp_points(&text_warp("textWave1", None, 2 * WARP_WIDTH, WARP_HEIGHT).unwrap());
    assert_eq!(narrow.len(), wide.len());
    for (left, right) in narrow.iter().zip(&wide) {
        assert!(
            (right.x - 2 * left.x).abs() <= 1 && right.y == left.y,
            "{left:?} and {right:?}"
        );
    }
}

#[test]
fn between_two_level_lines_is_a_share_of_the_way_down() {
    let top = line(at(0, 0), at(1000, 0));
    let bottom = line(at(0, 400), at(1000, 400));
    assert_eq!(
        between(&top, &bottom, 500_000, 250_000),
        Some(at(1000 / 2, 400 / 4))
    );
}

#[test]
fn between_paths_of_different_lengths_measures_each_along_its_own() {
    // A quarter of the way along the bottom line, which runs from 200 to 800.
    let top = line(at(0, 0), at(1000, 0));
    let bottom = line(at(200, 400), at(800, 400));
    assert_eq!(
        between(&top, &bottom, 250_000, 1_000_000),
        Some(at(200 + (800 - 200) / 4, 400))
    );
}

#[test]
fn halfway_along_a_quarter_circle_is_at_45_degrees() {
    // The quarter circle of radius 1000 about the origin as one cubic curve, its handles 4/3
    // tan(22.5 degrees) of the radius long: 552. Its point at 45 degrees is 1000 / sqrt 2 along
    // each axis.
    let top = [
        PathCommand::MoveTo(at(1000, 0)),
        PathCommand::CubicTo {
            control_1: at(1000, 552),
            control_2: at(552, 1000),
            end: at(0, 1000),
        },
    ];
    let bottom = line(at(0, 0), at(1000, 0));
    let found = between(&top, &bottom, 500_000, 0).unwrap();
    let diagonal = i64::try_from(square_root(1000 * 1000 / 2)).unwrap();
    assert!(
        (found.x - diagonal).abs() <= 2 && (found.y - diagonal).abs() <= 2,
        "{found:?}"
    );
}

#[test]
fn between_holds_a_share_past_the_whole_at_the_whole() {
    let top = line(at(0, 0), at(1000, 0));
    let bottom = line(at(0, 400), at(1000, 400));
    assert_eq!(
        between(&top, &bottom, 3_000_000, 2_000_000),
        Some(at(1000, 400))
    );
}

#[test]
fn between_a_path_that_draws_nothing_is_none() {
    let drawn = line(at(0, 0), at(1000, 0));
    assert_eq!(
        between(&[PathCommand::MoveTo(at(5, 5))], &drawn, 0, 0),
        None
    );
    assert_eq!(between(&drawn, &[], 0, 0), None);
}

#[test]
fn a_close_draws_back_to_where_the_path_moved_to() {
    // 2000 long: 1000 out and 1000 back; three quarters of it is halfway back.
    let out_and_back = [
        PathCommand::MoveTo(at(0, 0)),
        PathCommand::LineTo(at(1000, 0)),
        PathCommand::Close,
    ];
    assert_eq!(
        between(&out_and_back, &out_and_back, 750_000, 0),
        Some(at(1000 / 2, 0))
    );
}

#[test]
fn a_straight_curve_is_measured_as_its_line() {
    let quadratic = [
        PathCommand::MoveTo(at(0, 0)),
        PathCommand::QuadTo {
            control: at(500, 0),
            end: at(1000, 0),
        },
    ];
    let cubic = [
        PathCommand::MoveTo(at(0, 400)),
        PathCommand::CubicTo {
            control_1: at(1000 / 3, 400),
            control_2: at(2000 / 3, 400),
            end: at(1000, 400),
        },
    ];
    for down in [0, 1_000_000] {
        let found = between(&quadratic, &cubic, 300_000, down).unwrap();
        assert!(
            (found.x - 1000 * 3 / 10).abs() <= 1 && found.y == 400 * i64::from(down / 1_000_000),
            "{found:?}"
        );
    }
}

#[test]
fn between_the_plain_warps_paths_is_the_place_in_the_frame() {
    let warp = text_warp("textPlain", None, WARP_WIDTH, WARP_HEIGHT).unwrap();
    assert_eq!(
        between(&warp.paths[0], &warp.paths[1], 250_000, 500_000),
        Some(at(WARP_WIDTH / 4, WARP_HEIGHT / 2))
    );
}

#[test]
fn a_fraction_handle_is_a_hundred_thousandths_of_the_adjust() {
    assert_eq!(
        preset_adjusts("roundRect", &[(1, ".35")]),
        Ok(vec![("adj", 35_000)])
    );
}

#[test]
fn an_angle_handle_is_in_degrees() {
    assert_eq!(
        preset_adjusts("arc", &[(1, "270"), (2, "90.5")]),
        Ok(vec![("adj1", 16_200_000), ("adj2", 5_430_000)])
    );
    assert_eq!(
        preset_adjusts("pie", &[(2, "-10")]),
        Ok(vec![("adj2", -600_000)])
    );
}

#[test]
fn a_handle_picks_the_adjust_by_its_index_from_one() {
    assert_eq!(
        preset_adjusts("round2SameRect", &[(2, "0.25")]),
        Ok(vec![("adj2", 25_000)])
    );
    assert_eq!(
        preset_adjusts("upArrow", &[(1, "0.5")]),
        preset_adjusts("downArrow", &[(1, "0.5")])
    );
}

#[test]
fn a_handle_past_the_adjusts_or_with_no_number_is_left_out() {
    assert_eq!(
        preset_adjusts("roundRect", &[(2, ".35"), (0, ".35")]),
        Ok(vec![])
    );
    assert_eq!(
        preset_adjusts(
            "round2SameRect",
            &[(1, "x"), (2, "NaN"), (1, "INF"), (2, "1")]
        ),
        Ok(vec![("adj2", 100_000)])
    );
    assert_eq!(
        preset_adjusts("nothing", &[(1, "1")]),
        Err(UnknownPreset("nothing".to_owned()))
    );
}
