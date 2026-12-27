//! The 3-D look of a `DrawingML` shape: the scene and the body in force, and the reference values
//! of the preset materials.
//!
//! ECMA-376 Part 1, sections 20.1.4.1.26, 20.1.5 and 20.1.10. A value a file leaves out has the
//! schema's default.
//!
//! Section 20.1.10.50 says of the materials: "the exact values given for certain properties should
//! be understood to be relative values in order to provide a reference." The standard gives a
//! picture and no number for a camera, a light rig or a bevel; none is given here.
//!
//! An angle is in 60000ths of a degree, a length in English Metric Units, a percentage in
//! thousandths of a percent, as the file writes them.

#[cfg(test)]
mod tests;

use officekit_markup::Spelling as _;
use officekit_markup::drawing::{self, CoordinateMember};
use officekit_markup::{
    chart, chart_drawing, diagram, office_drawing_2007_8_2_chart, office_drawing_2008_diagram,
    office_drawing_2012_chart, office_drawing_2012_chart_style, office_drawing_2013_main_command,
    office_drawing_2014_chart, office_drawing_2014_chartex, office_drawing_2016_12_diagram,
    office_drawing_2017_model3d, office_word_2010_wordprocessing_shape, picture, presentation,
    spreadsheet_drawing, wordprocessing_drawing,
};
use officekit_xml::conformance::ConformanceClass;

pub use drawing::{
    BevelPresetsMember as PresetBevel, LightRigDirectionMember as RigDirection,
    LightRigTypeMember as PresetRig, PresetCameraTypeMember as PresetCamera,
    PresetMaterialTypeMember as PresetMaterial,
};

use super::color::{Rgba, color, positive_percentage};
use super::scheme::ThemeColors;
use super::shape::{Formats, StyleReferences, reference_color, referenced_effect_style};
use crate::docx::lines::universal_emu;

/// Implements [`SolidFormat`] for each `CT_ShapeProperties` node given, whose `a:sp3d` is the
/// field `$body`.
macro_rules! solid_format {
    ($body:ident: $($properties:ty),+ $(,)?) => {$(
        impl SolidFormat for $properties {
            fn body(&self) -> Option<&drawing::Apply3DShapeProperties> {
                self.$body.as_deref()
            }

            fn scene(&self) -> Option<&drawing::Scene3d> {
                self.scene3d.as_deref()
            }
        }
    )+};
}

/// Implements [`TextSolidFormat`] for each `CT_TextBodyProperties` node given.
macro_rules! text_solid_format {
    ($($properties:ty),+ $(,)?) => {$(
        impl TextSolidFormat for $properties {
            fn scene(&self) -> Option<&drawing::Scene3d> {
                self.scene3d.as_deref()
            }

            fn text(&self) -> Option<&drawing::Text3DContent> {
                self.text3d_content.as_deref()
            }
        }
    )+};
}

/// The 76200 English Metric Units that `w` and `h` of a bevel have when absent.
const BEVEL_SIZE: i64 = 76_200;

/// 100%, the `zoom` of a camera that states none, in thousandths of a percent.
const FULL_ZOOM: u32 = 100_000;

/// The alpha of the shape fill colour itself, in thousandths of a percent.
const OPAQUE: u32 = 100_000;

/// What the standard states of no material property: the value of a material's field the section
/// leaves out.
const UNSTATED: Material = Material {
    alpha_fresnel: None,
    ambient: None,
    diffuse: None,
    diffuse_fresnel: None,
    emissive: None,
    specular: None,
    specular_power: None,
};

/// A backdrop plane: an `a:backdrop` (section 20.1.4.1.1).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Backdrop {
    /// The `a:anchor`, a point in English Metric Units.
    pub anchor: Vector,
    /// The `a:norm`, the vector of the plane's normal.
    pub normal: Vector,
    /// The `a:up`, the vector that is up in relation to the plane's face.
    pub up: Vector,
}

/// A bevel: an `a:bevelT`, an `a:bevelB` or the `a:bevel` of a cell (section 20.1.5.2).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Bevel {
    /// `h` in English Metric Units; 76200 by default.
    pub height: i64,
    /// `prst`; `circle` by default.
    pub preset: PresetBevel,
    /// `w` in English Metric Units; 76200 by default.
    pub width: i64,
}

/// The form of a shape's solid: an `a:sp3d` (section 20.1.5.12).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Body {
    /// The `a:bevelB`, the bevel of the bottom, when the body has one.
    pub bevel_bottom: Option<Bevel>,
    /// The `a:bevelT`, the bevel of the top, when the body has one.
    pub bevel_top: Option<Bevel>,
    /// `contourW` in English Metric Units; 0 by default.
    pub contour: i64,
    /// The `a:contourClr`, resolved against the theme; `None` when the body states none or
    /// nothing gives it.
    pub contour_colour: Option<Rgba>,
    /// `extrusionH` in English Metric Units; 0 by default.
    pub depth: i64,
    /// The `a:extrusionClr`, resolved against the theme; `None` when the body states none or
    /// nothing gives it.
    pub extrusion_colour: Option<Rgba>,
    /// `prstMaterial`; `warmMatte` by default.
    pub material: PresetMaterial,
    /// `z` in English Metric Units; 0 by default.
    pub z: i64,
}

/// A camera: an `a:camera` (section 20.1.5.5).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Camera {
    /// `fov` in 60000ths of a degree, an angle from 0 to 180 degrees; `None` for the preset's own,
    /// as the schema gives it no default.
    pub field_of_view: Option<i64>,
    /// `prst`, which the schema requires.
    pub preset: PresetCamera,
    /// The camera's `a:rot`.
    pub turn: Option<Turn>,
    /// `zoom` in thousandths of a percent; 100000, "100%", by default.
    pub zoom: u32,
}

/// A table cell's 3-D form: an `a:cell3D` (section 21.1.3.1).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Cell {
    /// The `a:bevel`, which the schema requires.
    pub bevel: Bevel,
    /// `prstMaterial`; `plastic` by default.
    pub material: PresetMaterial,
    /// The `a:lightRig`: "the light rig associated with the table. The light rig comes into play
    /// when there is a 3D bevel applied to a cell."
    pub rig: Option<Rig>,
}

/// What a text body states of the form of its letters (sections 20.1.5.8 and 20.1.5.12).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Letters {
    /// `a:flatTx`: "Keep text out of 3D scene entirely."
    Flat {
        /// `z`, the place of the flat text in the scene; 0 by default.
        z: i64,
    },
    /// Neither `a:sp3d` nor `a:flatTx`.
    None,
    /// `a:sp3d`: the form of the letters.
    Solid(Body),
}

/// The 3-D look in force for a shape.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Look {
    /// The body in force; `None` when neither the shape nor its style states one.
    pub body: Option<Body>,
    /// The scene in force; `None` when no source states one.
    pub scene: Option<Scene>,
}

/// The reference values of a preset material (section 20.1.10.50). A field is `None` when the
/// section states nothing for it.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Material {
    /// "Alpha Fresnel effect": positive values make the material more opaque at glancing angles,
    /// negative values more transparent.
    pub alpha_fresnel: Option<i64>,
    /// "Ambient color".
    pub ambient: Option<MaterialColour>,
    /// "Diffuse color".
    pub diffuse: Option<MaterialColour>,
    /// "Diffuse Fresnel effect": positive values make the material brighter at glancing angles,
    /// negative values darker.
    pub diffuse_fresnel: Option<i64>,
    /// "Emissive color".
    pub emissive: Option<MaterialColour>,
    /// "Specular color".
    pub specular: Option<MaterialColour>,
    /// "Specular power".
    pub specular_power: Option<u32>,
}

/// A colour of a material, as section 20.1.10.50 words it.
///
/// The section gives no number for a grey: `DarkGray`, `Gray`, `LightGray` and `VeryLightGray` are
/// the words "dark gray", "gray", "light gray" and "very light gray". It gives no amount for the
/// black that darkens a colour either.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum MaterialColour {
    /// "black".
    Black,
    /// "dark gray".
    DarkGray,
    /// "shape fill color", with the share of it that stays: "with 90% alpha" is 90000, "with 30%
    /// transparency" 70000.
    FillColour {
        /// The alpha in thousandths of a percent; 100000 for the fill colour itself.
        alpha: u32,
    },
    /// "shape fill color darkened by adding black".
    FillDarkenedWithBlack,
    /// "shape fill color lightened with white by 50%".
    FillLightenedWithWhite {
        /// The share of white, in thousandths of a percent.
        share: u32,
    },
    /// "shape fill color plus white, which is brightened by 1.5 times the normal value".
    FillPlusWhite {
        /// The times the normal value, in thousandths of a percent: 1.5 is 150000.
        brightness: u32,
    },
    /// "gray".
    Gray,
    /// "light gray".
    LightGray,
    /// "very light gray".
    VeryLightGray,
    /// "white".
    White,
}

/// A light rig: an `a:lightRig` (section 20.1.5.9).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Rig {
    /// `dir`, which the schema requires.
    pub direction: RigDirection,
    /// `rig`, which the schema requires.
    pub preset: PresetRig,
    /// The rig's `a:rot`.
    pub turn: Option<Turn>,
}

/// A scene: an `a:scene3d` (section 20.1.4.1.26).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Scene {
    /// The `a:backdrop`, when the scene has one.
    pub backdrop: Option<Backdrop>,
    /// The `a:camera`, which the schema requires.
    pub camera: Camera,
    /// The `a:lightRig`, which the schema requires.
    pub rig: Rig,
}

/// A shape's properties: an `spPr` of any namespace, with its scene and its body.
pub trait SolidFormat {
    /// The shape's own `a:sp3d`.
    fn body(&self) -> Option<&drawing::Apply3DShapeProperties>;
    /// The shape's own `a:scene3d`.
    fn scene(&self) -> Option<&drawing::Scene3d>;
}

/// What a text body states in 3-D: a `bodyPr` of any namespace.
pub trait TextSolidFormat {
    /// The text body's own `a:scene3d`.
    fn scene(&self) -> Option<&drawing::Scene3d>;
    /// The text body's `a:sp3d` or `a:flatTx`.
    fn text(&self) -> Option<&drawing::Text3DContent>;
}

/// The look of a text body: its scene and the form of its letters.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct TextLook {
    /// The form of the letters.
    pub letters: Letters,
    /// The text body's own scene, read as a shape's; `None` when it states none.
    pub scene: Option<Scene>,
}

/// A rotation: an `a:rot` (section 20.1.5.11), "a latitude coordinate, a longitude coordinate, and
/// a revolution about the axis".
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Turn {
    /// `lat` in 60000ths of a degree.
    pub latitude: i64,
    /// `lon` in 60000ths of a degree.
    pub longitude: i64,
    /// `rev` in 60000ths of a degree.
    pub revolution: i64,
}

/// Three coordinates in English Metric Units, the `x`, `y` and `z` of a point or the `dx`, `dy` and
/// `dz` of a vector.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Vector {
    /// The first coordinate.
    pub x: i64,
    /// The second coordinate.
    pub y: i64,
    /// The third coordinate.
    pub z: i64,
}

solid_format!(
    apply_3d: chart::ShapeProperties,
    chart_drawing::ShapeProperties,
    diagram::ShapeProperties,
    drawing::ShapeProperties,
    picture::ShapeProperties,
    presentation::ShapeProperties,
    spreadsheet_drawing::ShapeProperties,
    wordprocessing_drawing::ShapeProperties,
);

solid_format!(
    apply_3d_shape_properties: office_drawing_2007_8_2_chart::SpPr,
    office_drawing_2008_diagram::SpPr,
    office_drawing_2012_chart::SpPr,
    office_drawing_2012_chart_style::SpPr,
    office_drawing_2014_chart::SpPr,
    office_drawing_2014_chartex::SpPr,
    office_drawing_2016_12_diagram::SpPr,
    office_drawing_2017_model3d::SpPr,
    office_word_2010_wordprocessing_shape::SpPr,
);

text_solid_format!(
    drawing::BodyProperties,
    office_drawing_2012_chart_style::BodyPr,
    office_drawing_2013_main_command::BodyPr,
    office_word_2010_wordprocessing_shape::BodyPr,
    wordprocessing_drawing::BodyProperties,
);

impl Material {
    /// A material that states `specular_power` and nothing else.
    const fn with_power(specular_power: u32) -> Self {
        Self {
            specular_power: Some(specular_power),
            ..UNSTATED
        }
    }
}

/// The bevel with the `h`, `prst` and `w` a typed bevel states.
fn bevel(
    height: Option<&drawing::PositiveCoordinate>,
    preset: Option<&drawing::BevelPresets>,
    width: Option<&drawing::PositiveCoordinate>,
) -> Bevel {
    Bevel {
        height: length(height, BEVEL_SIZE),
        preset: preset
            .and_then(|stated| stated.value().ok())
            .unwrap_or(PresetBevel::Circle),
        width: length(width, BEVEL_SIZE),
    }
}

/// The body `source` states; `placeholder` is the colour `phClr` stands for.
fn body(
    source: &drawing::Apply3DShapeProperties,
    colors: &ThemeColors,
    placeholder: Option<Rgba>,
) -> Body {
    Body {
        bevel_bottom: source
            .bottom_bevel
            .as_deref()
            .map(|stated| bevel(stated.h.as_ref(), stated.prst.as_ref(), stated.w.as_ref())),
        bevel_top: source
            .top_bevel
            .as_deref()
            .map(|stated| bevel(stated.h.as_ref(), stated.prst.as_ref(), stated.w.as_ref())),
        contour: length(source.contour_w.as_ref(), 0),
        contour_colour: source
            .contour_color
            .as_deref()
            .and_then(|stated| color(&stated.content, colors, placeholder)),
        depth: length(source.extrusion_h.as_ref(), 0),
        extrusion_colour: source
            .extrusion_color
            .as_deref()
            .and_then(|stated| color(&stated.content, colors, placeholder)),
        material: preset_material(source.prst_material.as_ref(), PresetMaterial::WarmMatte),
        z: coordinate(source.z.as_ref()).unwrap_or(0),
    }
}

/// The camera `source` states; `None` when its required `prst` is absent or no value.
fn camera(source: &drawing::Camera) -> Option<Camera> {
    Some(Camera {
        field_of_view: source.fov.as_ref().and_then(|stated| stated.value().ok()),
        preset: source.prst.as_ref()?.value().ok()?,
        turn: source.rotation.as_deref().and_then(turn),
        zoom: source
            .zoom
            .as_ref()
            .and_then(|stated| {
                positive_percentage(&stated.spelling(ConformanceClass::Transitional))
            })
            .unwrap_or(FULL_ZOOM),
    })
}

/// The 3-D form of the table cell of `properties` (section 21.1.3.1); `None` when it has no
/// `a:cell3D`.
#[must_use = "this only returns the value"]
pub fn cell(properties: &drawing::TableCellProperties) -> Option<Cell> {
    properties.cell_3_d.as_deref().map(cell_form)
}

/// The 3-D form `stated` gives a table cell.
pub(crate) fn cell_form(stated: &drawing::Cell3D) -> Cell {
    Cell {
        bevel: bevel(
            stated.bevel.h.as_ref(),
            stated.bevel.prst.as_ref(),
            stated.bevel.w.as_ref(),
        ),
        material: preset_material(stated.prst_material.as_ref(), PresetMaterial::Plastic),
        rig: stated.light_rig.as_deref().and_then(rig),
    }
}

/// An `ST_Coordinate` in English Metric Units; `None` when it is absent or no value.
pub(crate) fn coordinate(value: Option<&drawing::Coordinate>) -> Option<i64> {
    let stated = value?;
    match stated.value().ok()? {
        CoordinateMember::StCoordinateUnqualified(units) => Some(units),
        CoordinateMember::UniversalMeasurement(measure) => universal_emu(
            &stated.spelling(ConformanceClass::Transitional),
            measure.unit,
        ),
        _ => None,
    }
}

/// Whether the look changes nothing of how the shape is seen.
///
/// That is when both hold. The shape has no body, or a body with a depth of 0, a contour of 0 and
/// no bevel, top or bottom. And it has no scene, or a scene whose camera is `orthographicFront`
/// with no turn, no field of view and a zoom of 100 percent.
#[must_use = "this only returns the value"]
pub fn flat(look: &Look) -> bool {
    let body_flat = look.body.as_ref().is_none_or(|body| {
        body.depth == 0
            && body.contour == 0
            && body.bevel_top.is_none()
            && body.bevel_bottom.is_none()
    });
    let scene_flat = look.scene.as_ref().is_none_or(|scene| {
        let camera = &scene.camera;
        camera.preset == PresetCamera::OrthographicFront
            && camera.turn.is_none()
            && camera.field_of_view.is_none()
            && camera.zoom == FULL_ZOOM
    });
    body_flat && scene_flat
}

/// The English Metric Units an `ST_PositiveCoordinate` states; `default` when it is absent or no
/// value.
fn length(value: Option<&drawing::PositiveCoordinate>, default: i64) -> i64 {
    value
        .and_then(|stated| stated.value().ok())
        .unwrap_or(default)
}

/// The 3-D look of a shape whose properties are `properties` and whose style is `style`, in a
/// group whose scene is `group`.
///
/// The body is the shape's own `a:sp3d`, else the one of the effect style its `a:effectRef` names.
/// The scene is the shape's own `a:scene3d`, else the group's, else the effect style's. Part 1
/// states no order between the three sources (sections 20.1.4.1.11, 20.1.4.1.26 and 20.1.4.2.8);
/// this is the order of a fill, which is the shape's own, else its style's. A scene whose
/// `a:camera` has no `prst` or whose `a:lightRig` has no `rig` or `dir`, which the schema
/// requires, is not a scene.
#[must_use = "this only returns the value"]
pub fn look<P, S>(
    properties: &P,
    style: Option<&S>,
    formats: Formats<'_>,
    group: Option<&drawing::Scene3d>,
) -> Look
where
    P: SolidFormat + ?Sized,
    S: StyleReferences + ?Sized,
{
    let reference = style.and_then(StyleReferences::effect_reference);
    let themed = reference.and_then(|stated| referenced_effect_style(stated, formats));
    let placeholder =
        reference.and_then(|stated| reference_color(stated.content.as_deref(), formats));
    let own_body = properties
        .body()
        .map(|stated| body(stated, formats.colors, None));
    let themed_body = || {
        themed
            .and_then(|stated| stated.apply_3d_shape_properties.as_deref())
            .map(|stated| body(stated, formats.colors, placeholder))
    };
    Look {
        body: own_body.or_else(themed_body),
        scene: properties
            .scene()
            .and_then(scene)
            .or_else(|| group.and_then(scene))
            .or_else(|| {
                themed
                    .and_then(|stated| stated.scene3d.as_deref())
                    .and_then(scene)
            }),
    }
}

/// The reference values of `preset` (section 20.1.10.50).
///
/// Each arm quotes the section's lines for the preset. The values are relative, "to provide a
/// reference".
#[must_use = "this only returns the value"]
pub const fn material(preset: PresetMaterial) -> Material {
    let fill = MaterialColour::FillColour { alpha: OPAQUE };
    match preset {
        // Specular Color: light gray; Diffuse Color: shape fill color with 90% alpha; Ambient
        // Color: shape fill color with 90% alpha; Emissive Color: black; Diffuse Fresnel value:
        // -8; Alpha Fresnel value: 1.
        PresetMaterial::Clear => Material {
            alpha_fresnel: Some(1),
            ambient: Some(MaterialColour::FillColour { alpha: 90_000 }),
            diffuse: Some(MaterialColour::FillColour { alpha: 90_000 }),
            diffuse_fresnel: Some(-8),
            emissive: Some(MaterialColour::Black),
            specular: Some(MaterialColour::LightGray),
            specular_power: None,
        },
        // Specular Color: white; Specular Power value: 35; Ambient Color: shape fill color;
        // Emissive Color: black; Diffuse Fresnel value: -2.
        PresetMaterial::DkEdge => Material {
            ambient: Some(fill),
            diffuse_fresnel: Some(-2),
            emissive: Some(MaterialColour::Black),
            specular: Some(MaterialColour::White),
            ..Material::with_power(35)
        },
        // Specular Color: very light gray; Specular Power value: 50; Diffuse Color: black;
        // Ambient Color: black; Emissive Color: shape fill color; Diffuse Fresnel value: -4.
        PresetMaterial::Flat => Material {
            ambient: Some(MaterialColour::Black),
            diffuse: Some(MaterialColour::Black),
            diffuse_fresnel: Some(-4),
            emissive: Some(fill),
            specular: Some(MaterialColour::VeryLightGray),
            ..Material::with_power(50)
        },
        // Specular Color: black; Ambient Color: shape fill color; Emissive Color: black; Diffuse
        // Fresnel value: -4.
        PresetMaterial::LegacyMatte => Material {
            ambient: Some(fill),
            diffuse_fresnel: Some(-4),
            emissive: Some(MaterialColour::Black),
            specular: Some(MaterialColour::Black),
            ..UNSTATED
        },
        // Specular Color: shape fill color; Specular Power value: 32; Diffuse Color: shape fill
        // color darkened by adding black; Ambient Color: shape fill color darkened by adding
        // black; Emissive Color: black.
        PresetMaterial::LegacyMetal => Material {
            ambient: Some(MaterialColour::FillDarkenedWithBlack),
            diffuse: Some(MaterialColour::FillDarkenedWithBlack),
            emissive: Some(MaterialColour::Black),
            specular: Some(fill),
            ..Material::with_power(32)
        },
        // Specular Color: white; Specular Power value: 32; Ambient Color: shape fill color;
        // Emissive Color: black.
        PresetMaterial::LegacyPlastic => Material {
            ambient: Some(fill),
            emissive: Some(MaterialColour::Black),
            specular: Some(MaterialColour::White),
            ..Material::with_power(32)
        },
        // Specular Color: black; Ambient Color: shape fill color; Emissive Color: black.
        PresetMaterial::Matte => Material {
            ambient: Some(fill),
            emissive: Some(MaterialColour::Black),
            specular: Some(MaterialColour::Black),
            ..UNSTATED
        },
        PresetMaterial::Metal
        | PresetMaterial::Plastic
        | PresetMaterial::Powder
        | PresetMaterial::SoftEdge
        | PresetMaterial::Softmetal
        | PresetMaterial::TranslucentPowder
        | PresetMaterial::WarmMatte => material_after_matte(preset),
        // "none of the associated material properties and is based on a wireframe interpretation
        // of the shape".
        PresetMaterial::LegacyWireframe | _ => UNSTATED,
    }
}

/// The reference values of the presets after `matte` in the schema's order, `metal` to
/// `warmMatte`, which `material` hands to it.
const fn material_after_matte(preset: PresetMaterial) -> Material {
    let fill = MaterialColour::FillColour { alpha: OPAQUE };
    match preset {
        // Specular Color: shape fill color plus white, which is brightened by 1.5 times the
        // normal value; Specular Power value: 12; Ambient Color: shape fill color; Emissive
        // Color: black; Diffuse Fresnel value: 4.
        PresetMaterial::Metal => Material {
            ambient: Some(fill),
            diffuse_fresnel: Some(4),
            emissive: Some(MaterialColour::Black),
            specular: Some(MaterialColour::FillPlusWhite {
                brightness: 150_000,
            }),
            ..Material::with_power(12)
        },
        // Specular Color: light gray; Specular Power value: 12; Ambient Color: shape fill color;
        // Emissive Color: black.
        PresetMaterial::Plastic => Material {
            ambient: Some(fill),
            emissive: Some(MaterialColour::Black),
            specular: Some(MaterialColour::LightGray),
            ..Material::with_power(12)
        },
        // Specular Color: dark gray; Specular Power value: 10; Diffuse Color: gray; Ambient
        // Color: gray; Emissive Color: black; Diffuse Fresnel value: 2.
        PresetMaterial::Powder => Material {
            ambient: Some(MaterialColour::Gray),
            diffuse: Some(MaterialColour::Gray),
            diffuse_fresnel: Some(2),
            emissive: Some(MaterialColour::Black),
            specular: Some(MaterialColour::DarkGray),
            ..Material::with_power(10)
        },
        // Specular Color: white; Specular Power value: 35; Ambient Color: shape fill color;
        // Emissive Color: black; Diffuse Fresnel value: 4; Alpha Fresnel value: -10.
        PresetMaterial::SoftEdge => Material {
            alpha_fresnel: Some(-10),
            ambient: Some(fill),
            diffuse_fresnel: Some(4),
            emissive: Some(MaterialColour::Black),
            specular: Some(MaterialColour::White),
            ..Material::with_power(35)
        },
        // Specular Color: shape fill color lightened with white by 50%; Specular Power value: 8;
        // Ambient Color: shape fill color; Emissive Color: black.
        PresetMaterial::Softmetal => Material {
            ambient: Some(fill),
            emissive: Some(MaterialColour::Black),
            specular: Some(MaterialColour::FillLightenedWithWhite { share: 50_000 }),
            ..Material::with_power(8)
        },
        // Specular Color: dark gray; Specular Power value: 10; Diffuse Color: shape fill color
        // with 30% transparency; Ambient Color: shape fill color with 30% transparency; Emissive
        // Color: black; Diffuse Fresnel value: 2; Alpha Fresnel value: -1.
        PresetMaterial::TranslucentPowder => Material {
            alpha_fresnel: Some(-1),
            ambient: Some(MaterialColour::FillColour { alpha: 70_000 }),
            diffuse: Some(MaterialColour::FillColour { alpha: 70_000 }),
            diffuse_fresnel: Some(2),
            emissive: Some(MaterialColour::Black),
            specular: Some(MaterialColour::DarkGray),
            ..Material::with_power(10)
        },
        // Specular Color: dark gray; Specular Power value: 8; Ambient Color: shape fill color;
        // Emissive Color: black.
        PresetMaterial::WarmMatte => Material {
            ambient: Some(fill),
            emissive: Some(MaterialColour::Black),
            specular: Some(MaterialColour::DarkGray),
            ..Material::with_power(8)
        },
        PresetMaterial::Clear
        | PresetMaterial::DkEdge
        | PresetMaterial::Flat
        | PresetMaterial::LegacyMatte
        | PresetMaterial::LegacyMetal
        | PresetMaterial::LegacyPlastic
        | PresetMaterial::LegacyWireframe
        | PresetMaterial::Matte
        | _ => UNSTATED,
    }
}

/// The material a `prstMaterial` states; `default` when it is absent or no value.
fn preset_material(
    value: Option<&drawing::PresetMaterialType>,
    default: PresetMaterial,
) -> PresetMaterial {
    value
        .and_then(|stated| stated.value().ok())
        .unwrap_or(default)
}

/// The light rig `source` states; `None` when its required `rig` or `dir` is absent or no value.
fn rig(source: &drawing::LightRig) -> Option<Rig> {
    Some(Rig {
        direction: source.dir.as_ref()?.value().ok()?,
        preset: source.rig.as_ref()?.value().ok()?,
        turn: source.rotation.as_deref().and_then(turn),
    })
}

/// The scene `source` states; `None` when its camera or its light rig is not one.
fn scene(source: &drawing::Scene3d) -> Option<Scene> {
    Some(Scene {
        backdrop: source.backdrop_plane.as_deref().and_then(backdrop),
        camera: camera(&source.camera)?,
        rig: rig(&source.light_rig)?,
    })
}

/// The look of the text body `body`: its own `a:scene3d`, read as a shape's, and the form of its
/// letters. `formats` resolves the colours of an `a:sp3d`.
#[must_use = "this only returns the value"]
pub fn text<B>(body_properties: &B, formats: Formats<'_>) -> TextLook
where
    B: TextSolidFormat + ?Sized,
{
    let letters = match body_properties.text() {
        Some(drawing::Text3DContent::Apply3DShapeProperties(stated)) => {
            Letters::Solid(body(stated, formats.colors, None))
        }
        Some(drawing::Text3DContent::NoTextIn3DScene(stated)) => Letters::Flat {
            z: coordinate(stated.z.as_ref()).unwrap_or(0),
        },
        Some(drawing::Text3DContent::Other(_) | _) | None => Letters::None,
    };
    TextLook {
        letters,
        scene: body_properties.scene().and_then(scene),
    }
}

/// The rotation `source` states; `None` when its `lat`, `lon` or `rev`, which the schema
/// requires, is absent or no value.
fn turn(source: &drawing::Rotation) -> Option<Turn> {
    Some(Turn {
        latitude: source.lat.as_ref()?.value().ok()?,
        longitude: source.lon.as_ref()?.value().ok()?,
        revolution: source.rev.as_ref()?.value().ok()?,
    })
}

/// The backdrop `source` states; `None` when an `x`, `y`, `z`, `dx`, `dy` or `dz`, which the
/// schema requires, is absent or no value.
fn backdrop(source: &drawing::BackdropPlane) -> Option<Backdrop> {
    let anchor = &source.anchor_point;
    let normal = &source.normal;
    let up = &source.up_vector;
    Some(Backdrop {
        anchor: vector([&anchor.x, &anchor.y, &anchor.z])?,
        normal: vector([&normal.dx, &normal.dy, &normal.dz])?,
        up: vector([&up.dx, &up.dy, &up.dz])?,
    })
}

/// The vector of three coordinates; `None` when one is absent or no value.
fn vector(coordinates: [&Option<drawing::Coordinate>; 3]) -> Option<Vector> {
    let [x, y, z] = coordinates.map(|stated| coordinate(stated.as_ref()));
    Some(Vector {
        x: x?,
        y: y?,
        z: z?,
    })
}
