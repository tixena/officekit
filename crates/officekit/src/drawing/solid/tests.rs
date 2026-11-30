use officekit_markup::common_simple_types::HexadecimalColorValue;
use officekit_markup::drawing::{
    Apply3DShapeProperties, BackdropPlane, BevelPresets, BevelPresetsMember, BottomBevel, Cell3D,
    ColorContent, ColorScheme, ContourColor, Coordinate, EffectReference, EffectStyle,
    ExtrusionColor, FieldOfViewAngle, FormatScheme, LightRig, LightRigDirection,
    LightRigDirectionMember, LightRigType, LightRigTypeMember, NoTextIn3DScene, PositiveCoordinate,
    PositiveFixedAngle, PositivePercentageValueWithSign, PresetCameraType, PresetCameraTypeMember,
    PresetMaterialType, PresetMaterialTypeMember, RGBColorModelHexVariant, Rotation, Scene3d,
    SchemeColor, StSchemeColorVal, StSchemeColorValMember, StyleMatrixColumnIndex,
    TableCellProperties, Text3DContent, TopBevel,
};
use officekit_markup::{drawing, office_word_2010_wordprocessing_shape, wordprocessing_drawing};

use super::{
    Backdrop, Bevel, Body, Camera, Cell, Letters, Look, Material, MaterialColour, PresetBevel,
    PresetCamera, PresetMaterial, PresetRig, Rig, RigDirection, Scene, TextLook, Turn, Vector,
    cell, flat, look, material, text,
};
use crate::drawing::color::Rgba;
use crate::drawing::scheme::{SchemeMap, ThemeColors};
use crate::drawing::shape::Formats;

const BLACK: Option<MaterialColour> = Some(MaterialColour::Black);
const DARK: Option<MaterialColour> = Some(MaterialColour::DarkGray);
const DARKENED: Option<MaterialColour> = Some(MaterialColour::FillDarkenedWithBlack);
const GRAY: Option<MaterialColour> = Some(MaterialColour::Gray);
const LIGHT: Option<MaterialColour> = Some(MaterialColour::LightGray);
const WHITE: Option<MaterialColour> = Some(MaterialColour::White);

/// Each preset material, in the order of the section's table.
const MATERIALS: [PresetMaterialTypeMember; 15] = [
    PresetMaterialTypeMember::Clear,
    PresetMaterialTypeMember::DkEdge,
    PresetMaterialTypeMember::Flat,
    PresetMaterialTypeMember::LegacyMatte,
    PresetMaterialTypeMember::LegacyMetal,
    PresetMaterialTypeMember::LegacyPlastic,
    PresetMaterialTypeMember::LegacyWireframe,
    PresetMaterialTypeMember::Matte,
    PresetMaterialTypeMember::Metal,
    PresetMaterialTypeMember::Plastic,
    PresetMaterialTypeMember::Powder,
    PresetMaterialTypeMember::SoftEdge,
    PresetMaterialTypeMember::Softmetal,
    PresetMaterialTypeMember::TranslucentPowder,
    PresetMaterialTypeMember::WarmMatte,
];

/// What the section gives each material, in the order of [`MATERIALS`].
const ROWS: [Row; 15] = [
    (
        LIGHT,
        None,
        Some(fill(90_000)),
        Some(fill(90_000)),
        BLACK,
        Some(-8),
        Some(1),
    ),
    (
        WHITE,
        Some(35),
        None,
        Some(fill(100_000)),
        BLACK,
        Some(-2),
        None,
    ),
    (
        Some(MaterialColour::VeryLightGray),
        Some(50),
        BLACK,
        BLACK,
        Some(fill(100_000)),
        Some(-4),
        None,
    ),
    (
        BLACK,
        None,
        None,
        Some(fill(100_000)),
        BLACK,
        Some(-4),
        None,
    ),
    (
        Some(fill(100_000)),
        Some(32),
        DARKENED,
        DARKENED,
        BLACK,
        None,
        None,
    ),
    (
        WHITE,
        Some(32),
        None,
        Some(fill(100_000)),
        BLACK,
        None,
        None,
    ),
    (None, None, None, None, None, None, None),
    (BLACK, None, None, Some(fill(100_000)), BLACK, None, None),
    (
        Some(MaterialColour::FillPlusWhite {
            brightness: 150_000,
        }),
        Some(12),
        None,
        Some(fill(100_000)),
        BLACK,
        Some(4),
        None,
    ),
    (
        LIGHT,
        Some(12),
        None,
        Some(fill(100_000)),
        BLACK,
        None,
        None,
    ),
    (DARK, Some(10), GRAY, GRAY, BLACK, Some(2), None),
    (
        WHITE,
        Some(35),
        None,
        Some(fill(100_000)),
        BLACK,
        Some(4),
        Some(-10),
    ),
    (
        Some(MaterialColour::FillLightenedWithWhite { share: 50_000 }),
        Some(8),
        None,
        Some(fill(100_000)),
        BLACK,
        None,
        None,
    ),
    (
        DARK,
        Some(10),
        Some(fill(70_000)),
        Some(fill(70_000)),
        BLACK,
        Some(2),
        Some(-1),
    ),
    (DARK, Some(8), None, Some(fill(100_000)), BLACK, None, None),
];

type Properties = drawing::ShapeProperties;
type Style = drawing::ShapeStyle;

/// What the section gives a material: the specular colour and power, the diffuse and ambient
/// colours, the emissive colour and the two Fresnel values.
type Row = (
    Option<MaterialColour>,
    Option<u32>,
    Option<MaterialColour>,
    Option<MaterialColour>,
    Option<MaterialColour>,
    Option<i64>,
    Option<i64>,
);

/// An `a:srgbClr` of six hexadecimal digits.
fn hex(digits: &str) -> ColorContent {
    let mut color = RGBColorModelHexVariant::default();
    color.val = Some(HexadecimalColorValue::from(digits.to_owned()));
    ColorContent::from(color)
}

/// An `a:schemeClr` of `name`.
fn scheme_color(name: StSchemeColorValMember) -> ColorContent {
    let mut color = SchemeColor::default();
    color.val = Some(StSchemeColorVal::from(name));
    ColorContent::from(color)
}

/// The colours of a theme whose `accent1` is 4472C4 and `accent2` ED7D31.
fn theme_colors() -> ThemeColors {
    let mut colors = ColorScheme::default();
    *colors.accent_1.content = hex("4472C4");
    *colors.accent_2.content = hex("ED7D31");
    ThemeColors::new(Some(&colors), SchemeMap::default())
}

const fn rgba(red: u8, green: u8, blue: u8) -> Rgba {
    Rgba::new(red, green, blue, 100_000)
}

fn emu(text: &str) -> PositiveCoordinate {
    PositiveCoordinate::from(text.to_owned())
}

fn angle(text: &str) -> PositiveFixedAngle {
    PositiveFixedAngle::from(text.to_owned())
}

fn coordinate(text: &str) -> Coordinate {
    Coordinate::from(text.to_owned())
}

/// An `a:rot` of `lat`, `lon` and `rev`.
fn rotation(lat: &str, lon: &str, rev: &str) -> Rotation {
    let mut turn = Rotation::default();
    turn.lat = Some(angle(lat));
    turn.lon = Some(angle(lon));
    turn.rev = Some(angle(rev));
    turn
}

/// An `a:lightRig` of `threePt` from the top.
fn light_rig() -> LightRig {
    let mut rig = LightRig::default();
    rig.dir = Some(LightRigDirection::from(LightRigDirectionMember::T));
    rig.rig = Some(LightRigType::from(LightRigTypeMember::ThreePt));
    rig
}

/// The rig of [`light_rig`] as [`Rig`] reads it.
const fn three_point_rig() -> Rig {
    Rig {
        direction: RigDirection::T,
        preset: PresetRig::ThreePt,
        turn: None,
    }
}

/// An `a:scene3d` whose camera is `preset`, with the light rig of [`light_rig`].
fn scene_of(preset: PresetCameraTypeMember) -> Scene3d {
    let mut scene = Scene3d::default();
    scene.camera.prst = Some(PresetCameraType::from(preset));
    *scene.light_rig = light_rig();
    scene
}

/// The scene of [`scene_of`] as [`Scene`] reads it, with the camera's defaults.
const fn expected_scene(preset: PresetCamera) -> Scene {
    Scene {
        backdrop: None,
        camera: Camera {
            field_of_view: None,
            preset,
            turn: None,
            zoom: 100_000,
        },
        rig: three_point_rig(),
    }
}

/// An `a:sp3d` stating `extrusionH`.
fn body_of_depth(depth: &str) -> Apply3DShapeProperties {
    let mut body = Apply3DShapeProperties::default();
    body.extrusion_h = Some(emu(depth));
    body
}

/// The body [`body_of_depth`] states, as [`Body`] reads it.
const fn expected_body(depth: i64) -> Body {
    Body {
        bevel_bottom: None,
        bevel_top: None,
        contour: 0,
        contour_colour: None,
        depth,
        extrusion_colour: None,
        material: PresetMaterial::WarmMatte,
        z: 0,
    }
}

fn properties_with(body: Option<Apply3DShapeProperties>, scene: Option<Scene3d>) -> Properties {
    let mut properties = Properties::default();
    properties.apply_3d = body.map(Box::new);
    properties.scene3d = scene.map(Box::new);
    properties
}

/// A theme with two effect styles: the first states nothing, the second `body` and `scene`.
fn scheme_with(body: Option<Apply3DShapeProperties>, scene: Option<Scene3d>) -> FormatScheme {
    let mut second = EffectStyle::default();
    second.apply_3d_shape_properties = body.map(Box::new);
    second.scene3d = scene.map(Box::new);
    let mut scheme = FormatScheme::default();
    scheme.effect_style_list.effect_style = vec![EffectStyle::default(), second];
    scheme
}

/// A style whose `a:effectRef` names the second effect style in `accent1`.
fn style() -> Style {
    let mut reference = EffectReference::default();
    reference.idx = Some(StyleMatrixColumnIndex::from("2".to_owned()));
    reference.content = Some(Box::new(scheme_color(StSchemeColorValMember::Accent1)));
    let mut style = Style::default();
    *style.effect_reference = reference;
    style
}

fn look_of(properties: &Properties, group: Option<&Scene3d>) -> Look {
    look(
        properties,
        None::<&Style>,
        Formats::new(&theme_colors(), None),
        group,
    )
}

fn themed_look(properties: &Properties, scheme: &FormatScheme, group: Option<&Scene3d>) -> Look {
    let colors = theme_colors();
    look(
        properties,
        Some(&style()),
        Formats::new(&colors, Some(scheme)),
        group,
    )
}

fn text_look(body: &drawing::BodyProperties) -> TextLook {
    text(body, Formats::new(&theme_colors(), None))
}

fn bevel_node(width: &str, height: &str, preset: BevelPresetsMember) -> TopBevel {
    let mut bevel = TopBevel::default();
    bevel.w = Some(emu(width));
    bevel.h = Some(emu(height));
    bevel.prst = Some(BevelPresets::from(preset));
    bevel
}

const fn fill(alpha: u32) -> MaterialColour {
    MaterialColour::FillColour { alpha }
}

#[test]
fn a_shape_that_states_nothing_has_an_empty_look_that_is_flat() {
    let found = look_of(&Properties::default(), None);
    assert_eq!(
        found,
        Look {
            body: None,
            scene: None
        }
    );
    assert!(flat(&found));
}

#[test]
fn an_sp3d_with_nothing_has_the_schemas_defaults() {
    let found = look_of(
        &properties_with(Some(Apply3DShapeProperties::default()), None),
        None,
    );
    assert_eq!(found.body, Some(expected_body(0)));
    assert_eq!(found.scene, None);
    assert!(flat(&found));
}

#[test]
fn a_bevel_with_nothing_is_a_circle_of_76200_by_76200() {
    let mut body = Apply3DShapeProperties::default();
    body.top_bevel = Some(Box::<TopBevel>::default());
    body.bottom_bevel = Some(Box::<BottomBevel>::default());
    let found = look_of(&properties_with(Some(body), None), None);
    let bevel = Bevel {
        height: 76_200,
        preset: PresetBevel::Circle,
        width: 76_200,
    };
    let stated = found.body.unwrap();
    assert_eq!(stated.bevel_top, Some(bevel.clone()));
    assert_eq!(stated.bevel_bottom, Some(bevel));
    assert!(!flat(&Look {
        body: Some(stated),
        scene: None
    }));
}

#[test]
fn a_stated_body_gives_each_value_and_its_colours_against_the_theme() {
    let mut body = Apply3DShapeProperties::default();
    body.extrusion_h = Some(emu("165100"));
    body.contour_w = Some(emu("50800"));
    body.prst_material = Some(PresetMaterialType::from(PresetMaterialTypeMember::Plastic));
    body.z = Some(coordinate("-2000"));
    body.top_bevel = Some(Box::new(bevel_node(
        "254000",
        "190500",
        BevelPresetsMember::Angle,
    )));
    let mut extrusion = ExtrusionColor::default();
    *extrusion.content = hex("FF0000");
    body.extrusion_color = Some(Box::new(extrusion));
    let mut contour = ContourColor::default();
    *contour.content = scheme_color(StSchemeColorValMember::Accent2);
    body.contour_color = Some(Box::new(contour));
    let found = look_of(&properties_with(Some(body), None), None);
    assert_eq!(
        found.body,
        Some(Body {
            bevel_bottom: None,
            bevel_top: Some(Bevel {
                height: 190_500,
                preset: PresetBevel::Angle,
                width: 254_000,
            }),
            contour: 50_800,
            contour_colour: Some(rgba(0xED, 0x7D, 0x31)),
            depth: 165_100,
            extrusion_colour: Some(rgba(0xFF, 0, 0)),
            material: PresetMaterial::Plastic,
            z: -2000,
        })
    );
    assert!(!flat(&found));
}

#[test]
fn a_z_in_a_universal_measure_is_in_english_metric_units() {
    let mut body = Apply3DShapeProperties::default();
    body.z = Some(coordinate("1in"));
    let found = look_of(&properties_with(Some(body), None), None);
    assert_eq!(found.body.unwrap().z, 914_400);
}

#[test]
fn a_style_gives_the_body_and_the_scene_of_its_effect_style() {
    let mut themed = body_of_depth("100000");
    let mut extrusion = ExtrusionColor::default();
    *extrusion.content = scheme_color(StSchemeColorValMember::PhClr);
    themed.extrusion_color = Some(Box::new(extrusion));
    let scheme = scheme_with(
        Some(themed),
        Some(scene_of(PresetCameraTypeMember::PerspectiveFront)),
    );
    let found = themed_look(&Properties::default(), &scheme, None);
    let mut expected = expected_body(100_000);
    expected.extrusion_colour = Some(rgba(0x44, 0x72, 0xC4));
    assert_eq!(found.body, Some(expected));
    assert_eq!(
        found.scene,
        Some(expected_scene(PresetCamera::PerspectiveFront))
    );
}

#[test]
fn the_shapes_own_body_and_scene_win_over_the_effect_styles() {
    let scheme = scheme_with(
        Some(body_of_depth("100000")),
        Some(scene_of(PresetCameraTypeMember::PerspectiveFront)),
    );
    let own = properties_with(
        Some(body_of_depth("5")),
        Some(scene_of(PresetCameraTypeMember::IsometricTopUp)),
    );
    let found = themed_look(&own, &scheme, None);
    assert_eq!(found.body, Some(expected_body(5)));
    assert_eq!(
        found.scene,
        Some(expected_scene(PresetCamera::IsometricTopUp))
    );
}

#[test]
fn a_groups_scene_is_the_shapes_over_the_effect_styles() {
    let group = scene_of(PresetCameraTypeMember::ObliqueTopLeft);
    let alone = look_of(&Properties::default(), Some(&group));
    assert_eq!(
        alone.scene,
        Some(expected_scene(PresetCamera::ObliqueTopLeft))
    );
    assert_eq!(alone.body, None);
    let scheme = scheme_with(
        None,
        Some(scene_of(PresetCameraTypeMember::PerspectiveFront)),
    );
    let themed = themed_look(&Properties::default(), &scheme, Some(&group));
    assert_eq!(
        themed.scene,
        Some(expected_scene(PresetCamera::ObliqueTopLeft))
    );
    let own = properties_with(None, Some(scene_of(PresetCameraTypeMember::IsometricTopUp)));
    assert_eq!(
        look_of(&own, Some(&group)).scene,
        Some(expected_scene(PresetCamera::IsometricTopUp))
    );
}

#[test]
fn a_scene_without_a_required_attribute_is_not_a_scene() {
    let mut no_camera = Scene3d::default();
    *no_camera.light_rig = light_rig();
    let mut no_rig = scene_of(PresetCameraTypeMember::PerspectiveFront);
    no_rig.light_rig.dir = None;
    let group = scene_of(PresetCameraTypeMember::ObliqueTopLeft);
    for stated in [no_camera, no_rig] {
        let own = properties_with(None, Some(stated));
        assert_eq!(
            look_of(&own, Some(&group)).scene,
            Some(expected_scene(PresetCamera::ObliqueTopLeft))
        );
        assert_eq!(look_of(&own, None).scene, None);
    }
}

#[test]
fn a_camera_gives_its_turn_its_field_of_view_and_its_zoom() {
    let mut stated = scene_of(PresetCameraTypeMember::PerspectiveRelaxed);
    stated.camera.fov = Some(FieldOfViewAngle::from("2700000".to_owned()));
    stated.camera.zoom = Some(PositivePercentageValueWithSign::from("150%".to_owned()));
    stated.camera.rotation = Some(Box::new(rotation("60000", "120000", "180000")));
    stated.light_rig.rotation = Some(Box::new(rotation("0", "0", "5400000")));
    let found = look_of(&properties_with(None, Some(stated)), None)
        .scene
        .unwrap();
    assert_eq!(found.camera.field_of_view, Some(2_700_000));
    assert_eq!(found.camera.zoom, 150_000);
    assert_eq!(
        found.camera.turn,
        Some(Turn {
            latitude: 60_000,
            longitude: 120_000,
            revolution: 180_000,
        })
    );
    assert_eq!(
        found.rig.turn,
        Some(Turn {
            latitude: 0,
            longitude: 0,
            revolution: 5_400_000,
        })
    );
}

#[test]
fn a_backdrop_gives_its_three_vectors() {
    let mut stated = scene_of(PresetCameraTypeMember::OrthographicFront);
    let mut backdrop = BackdropPlane::default();
    backdrop.anchor_point.x = Some(coordinate("1"));
    backdrop.anchor_point.y = Some(coordinate("-2"));
    backdrop.anchor_point.z = Some(coordinate("3"));
    backdrop.normal.dx = Some(coordinate("0"));
    backdrop.normal.dy = Some(coordinate("0"));
    backdrop.normal.dz = Some(coordinate("1"));
    backdrop.up_vector.dx = Some(coordinate("0"));
    backdrop.up_vector.dy = Some(coordinate("1"));
    backdrop.up_vector.dz = Some(coordinate("0"));
    stated.backdrop_plane = Some(Box::new(backdrop));
    let found = look_of(&properties_with(None, Some(stated)), None)
        .scene
        .unwrap();
    assert_eq!(
        found.backdrop,
        Some(Backdrop {
            anchor: Vector { x: 1, y: -2, z: 3 },
            normal: Vector { x: 0, y: 0, z: 1 },
            up: Vector { x: 0, y: 1, z: 0 },
        })
    );
}

#[test]
fn a_look_is_flat_when_nothing_of_it_changes_how_the_shape_is_seen() {
    let scene = || Some(scene_of(PresetCameraTypeMember::OrthographicFront));
    let flat_look = look_of(
        &properties_with(Some(Apply3DShapeProperties::default()), scene()),
        None,
    );
    assert!(flat(&flat_look));
    let deep = look_of(&properties_with(Some(body_of_depth("1")), scene()), None);
    assert!(!flat(&deep));
    let mut contoured = Apply3DShapeProperties::default();
    contoured.contour_w = Some(emu("1"));
    assert!(!flat(&look_of(
        &properties_with(Some(contoured), scene()),
        None
    )));
    let mut beveled = Apply3DShapeProperties::default();
    beveled.bottom_bevel = Some(Box::default());
    assert!(!flat(&look_of(
        &properties_with(Some(beveled), scene()),
        None
    )));
    let mut zoomed = scene_of(PresetCameraTypeMember::OrthographicFront);
    zoomed.camera.zoom = Some(PositivePercentageValueWithSign::from("101%".to_owned()));
    assert!(!flat(&look_of(&properties_with(None, Some(zoomed)), None)));
    let mut wide = scene_of(PresetCameraTypeMember::OrthographicFront);
    wide.camera.fov = Some(FieldOfViewAngle::from("0".to_owned()));
    assert!(!flat(&look_of(&properties_with(None, Some(wide)), None)));
    let mut turned = scene_of(PresetCameraTypeMember::OrthographicFront);
    turned.camera.rotation = Some(Box::new(rotation("0", "0", "0")));
    assert!(!flat(&look_of(&properties_with(None, Some(turned)), None)));
    let perspective = scene_of(PresetCameraTypeMember::PerspectiveFront);
    assert!(!flat(&look_of(
        &properties_with(None, Some(perspective)),
        None
    )));
}

#[test]
fn each_material_has_the_values_of_the_section() {
    for (member, row) in MATERIALS.into_iter().zip(ROWS) {
        let (specular, specular_power, diffuse, ambient, emissive, diffuse_fresnel, alpha_fresnel) =
            row;
        assert_eq!(
            material(member),
            Material {
                alpha_fresnel,
                ambient,
                diffuse,
                diffuse_fresnel,
                emissive,
                specular,
                specular_power,
            },
            "{member:?}"
        );
    }
}

#[test]
fn a_text_body_gives_its_solid_its_flat_text_or_nothing() {
    let mut solid = drawing::BodyProperties::default();
    solid.text3d_content = Some(Box::new(Text3DContent::Apply3DShapeProperties(Box::new(
        body_of_depth("12700"),
    ))));
    solid.scene3d = Some(Box::new(scene_of(PresetCameraTypeMember::PerspectiveFront)));
    assert_eq!(
        text_look(&solid),
        TextLook {
            letters: Letters::Solid(expected_body(12_700)),
            scene: Some(expected_scene(PresetCamera::PerspectiveFront)),
        }
    );
    let mut with_z = NoTextIn3DScene::default();
    with_z.z = Some(coordinate("-30"));
    let mut flat_text = drawing::BodyProperties::default();
    flat_text.text3d_content = Some(Box::new(Text3DContent::NoTextIn3DScene(Box::new(with_z))));
    assert_eq!(
        text_look(&flat_text),
        TextLook {
            letters: Letters::Flat { z: -30 },
            scene: None,
        }
    );
    let mut bare = drawing::BodyProperties::default();
    bare.text3d_content = Some(Box::new(Text3DContent::NoTextIn3DScene(Box::default())));
    assert_eq!(text_look(&bare).letters, Letters::Flat { z: 0 });
    assert_eq!(
        text_look(&drawing::BodyProperties::default()),
        TextLook {
            letters: Letters::None,
            scene: None,
        }
    );
}

#[test]
fn a_cell_with_a_bevel_only_has_a_plastic_cell_and_no_rig() {
    let mut properties = TableCellProperties::default();
    assert_eq!(cell(&properties), None);
    properties.cell_3_d = Some(Box::<Cell3D>::default());
    assert_eq!(
        cell(&properties),
        Some(Cell {
            bevel: Bevel {
                height: 76_200,
                preset: PresetBevel::Circle,
                width: 76_200,
            },
            material: PresetMaterial::Plastic,
            rig: None,
        })
    );
}

#[test]
fn a_cell_gives_its_stated_bevel_material_and_rig() {
    let mut stated = Cell3D::default();
    stated.bevel.w = Some(emu("12700"));
    stated.bevel.h = Some(emu("25400"));
    stated.bevel.prst = Some(BevelPresets::from(BevelPresetsMember::Cross));
    stated.prst_material = Some(PresetMaterialType::from(PresetMaterialTypeMember::Metal));
    stated.light_rig = Some(Box::new(light_rig()));
    let mut properties = TableCellProperties::default();
    properties.cell_3_d = Some(Box::new(stated));
    assert_eq!(
        cell(&properties),
        Some(Cell {
            bevel: Bevel {
                height: 25_400,
                preset: PresetBevel::Cross,
                width: 12_700,
            },
            material: PresetMaterial::Metal,
            rig: Some(three_point_rig()),
        })
    );
}

#[test]
fn every_shape_properties_type_gives_its_own_body_and_scene() {
    let colors = theme_colors();
    let formats = Formats::new(&colors, None);
    let mut word = office_word_2010_wordprocessing_shape::SpPr::default();
    word.apply_3d_shape_properties = Some(Box::new(body_of_depth("7")));
    word.scene3d = Some(Box::new(scene_of(
        PresetCameraTypeMember::LegacyPerspectiveFront,
    )));
    let found = look(&word, None::<&Style>, formats, None);
    assert_eq!(found.body, Some(expected_body(7)));
    assert_eq!(
        found.scene,
        Some(expected_scene(PresetCamera::LegacyPerspectiveFront))
    );
    let mut anchored = wordprocessing_drawing::ShapeProperties::default();
    anchored.apply_3d = Some(Box::new(body_of_depth("8")));
    let anchored_look = look(&anchored, None::<&Style>, formats, None);
    assert_eq!(anchored_look.body, Some(expected_body(8)));
}
