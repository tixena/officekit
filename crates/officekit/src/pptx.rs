//! The `.pptx` file type.

pub mod color_map;
pub mod slides;
#[cfg(test)]
mod tests;

use std::path::Path;

use crate::parts::kinds::PresentationKind;
use crate::parts::{presentation, slide, slide_layout, slide_master, theme};
#[cfg(feature = "transitional")]
use crate::transitional::dates::SaveWarning;
use officekit_markup::presentation::Presentation;
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::write::WriteOptions;
use os_shim::System;
#[cfg(any(feature = "strict", feature = "transitional"))]
use os_shim::bucket::Condition;

use crate::compact::{self, Comments};
use crate::drawing::scheme::ThemeColors;
use crate::file;
use crate::new_parts;
use crate::pptx::slides::SlideParts;
use crate::validation::fix::{Fix, Validation};
use crate::validation::validator::Validator;

/// A `.pptx`-family file: its package, its presentation part, and the class and kind they give.
///
/// Make one with [`new`](Self::new), or open one with [`open`](Self::open) or
/// [`from_bytes`](Self::from_bytes). [`presentation`](Self::presentation) gives the presentation
/// part as a typed tree. The slides are parts of their own, which `officekit::parts::slide` loads
/// and stores.
///
/// A new presentation has a slide master, a blank layout and a theme, and no slides.
///
/// ```rust
/// use officekit::pptx::Pptx;
/// use officekit::parts::kinds::PresentationKind;
///
/// # fn main() -> Result<(), Box<dyn core::error::Error>> {
/// let pptx = Pptx::new(PresentationKind::Presentation)?;
/// assert_eq!(pptx.presentation_part().as_str(), "/ppt/presentation.xml");
/// assert!(pptx.presentation()?.list_of_slide_ids.is_none());
///
/// let xml = String::from_utf8(pptx.package().part_bytes(pptx.presentation_part())?)?;
/// assert!(xml.contains("<p:sldSz cx=\"12192000\" cy=\"6858000\"/>"));
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct Pptx {
    class: ConformanceClass,
    kind: PresentationKind,
    main: PartName,
    options: OpenOptions,
    package: Package,
    write_options: WriteOptions,
}

impl Pptx {
    /// Merge every stretch of neighbouring runs that render the same, in every part of the file
    /// and every Office document embedded in it.
    ///
    /// # Errors
    ///
    /// A part that cannot be read, parsed, or stored.
    pub fn compact_runs(&mut self, comments: Comments) -> Result<(), PackageError> {
        compact::compact_package(self.package_mut(), comments).map(|_| ())
    }

    /// The class the file was read in, the class every store through it writes.
    #[must_use = "this only returns the value"]
    pub const fn conformance_class(&self) -> ConformanceClass {
        self.class
    }

    /// A new presentation of `kind`, as [`new`](Self::new) makes it, written to `path` as the
    /// package is built, with no change of class. Needs the feature `transitional`.
    ///
    /// # Errors
    ///
    /// The errors of [`new`](Self::new), and [`PackageError::Io`] when the file cannot be written.
    #[cfg(feature = "transitional")]
    pub async fn create<S>(
        system: &S,
        path: &Path,
        kind: PresentationKind,
    ) -> Result<Self, PackageError>
    where
        S: System + ?Sized,
    {
        let pptx = Self::new(kind)?;
        pptx.package.save(system, path).await?;
        Ok(pptx)
    }

    /// The file whose bytes are `bytes`.
    ///
    /// # Errors
    ///
    /// The errors of [`Package::from_bytes`] and [`from_package`](Self::from_package).
    pub fn from_bytes(bytes: Vec<u8>, options: OpenOptions) -> Result<Self, PackageError> {
        Self::from_package(Package::from_bytes(bytes)?, options)
    }

    /// The file `package` holds. Its class is the one its `officeDocument` relationship's type
    /// names, its kind the one its main part's content type names; `options` applies to every part
    /// the file loads.
    ///
    /// # Errors
    ///
    /// [`PackageError::ClassNotEnabled`] for a class whose feature is off;
    /// [`PackageError::ContentType`] for a main part that is not a `PresentationML` one;
    /// [`PackageError::MissingPart`] when the package relates no main part.
    pub fn from_package(package: Package, options: OpenOptions) -> Result<Self, PackageError> {
        let main = file::main_part(&package)?;
        let kind = file::kind(
            &main,
            &PresentationKind::ALL,
            PresentationKind::main_content_type,
            "a PresentationML main part",
        )?;
        Ok(Self {
            class: main.class,
            kind,
            main: main.name,
            options,
            package,
            write_options: WriteOptions::default(),
        })
    }

    /// The kind its main part's content type names.
    #[must_use = "this only returns the value"]
    pub const fn kind(&self) -> PresentationKind {
        self.kind
    }

    /// A new Transitional presentation of `kind`, in memory, with no slides: its presentation part,
    /// with the kind's content type, a 16:9 slide size, one slide master with one blank layout, and
    /// the theme the presentation and the master relate to. A new [`PresentationKind::AddIn`] is its
    /// presentation part alone, with the slide and notes sizes and no master, layout or theme:
    /// `PowerPoint` loads it once a VBA project is added.
    ///
    /// # Errors
    ///
    /// The errors of [`Package::set_part_bytes`] and [`Package::relate`].
    pub fn new(kind: PresentationKind) -> Result<Self, PackageError> {
        let content_type = kind.main_content_type();
        let (package, main) = if kind == PresentationKind::AddIn {
            new_parts::powerpoint_add_in(content_type)?
        } else {
            new_parts::powerpoint(content_type)?
        };
        Ok(Self {
            class: ConformanceClass::Transitional,
            kind,
            main,
            options: OpenOptions::default(),
            package,
            write_options: WriteOptions::default(),
        })
    }

    /// The file at `path`, read through `system`.
    ///
    /// # Errors
    ///
    /// The errors of [`Package::open`] and [`from_package`](Self::from_package).
    pub async fn open<S>(
        system: &S,
        path: &Path,
        options: OpenOptions,
    ) -> Result<Self, PackageError>
    where
        S: System + ?Sized,
    {
        Self::from_package(Package::open(system, path).await?, options)
    }

    /// The options every typed read of this file applies.
    #[must_use = "this only returns the value"]
    pub const fn options(&self) -> OpenOptions {
        self.options
    }

    /// The package, whose parts the generated part modules' `load` and `store_*` read and write.
    #[must_use = "this only returns the value"]
    pub const fn package(&self) -> &Package {
        &self.package
    }

    /// The package, to change its parts, relationships and content types directly.
    pub const fn package_mut(&mut self) -> &mut Package {
        &mut self.package
    }

    /// The typed root of the presentation part.
    ///
    /// # Errors
    ///
    /// The errors of [`presentation::load`].
    pub fn presentation(&self) -> Result<Presentation, PackageError> {
        presentation::load(&self.package, &self.main, self.options)
    }

    /// The presentation part, the one the `officeDocument` relationship names.
    #[must_use = "this only returns the value"]
    pub const fn presentation_part(&self) -> &PartName {
        &self.main
    }

    /// Write the file to `path` in the Strict class; nothing is written when it fails. Needs the
    /// feature `strict`.
    ///
    /// # Errors
    ///
    /// The errors of [`to_bytes_strict`](Self::to_bytes_strict), and [`PackageError::Io`] when the
    /// file cannot be written.
    #[cfg(feature = "strict")]
    pub async fn save_strict<S>(&self, system: &S, path: &Path) -> Result<(), PackageError>
    where
        S: System + ?Sized,
    {
        let bytes = self.to_bytes_strict()?;
        system.write(path, &bytes, Condition::None).await?;
        Ok(())
    }

    /// Write the file to `path` in the Transitional class; nothing is written when it fails.
    /// Returns the warnings of the save, which are always empty for a presentation. Needs the
    /// feature `transitional`.
    ///
    /// # Errors
    ///
    /// The errors of [`to_bytes_transitional`](Self::to_bytes_transitional), and
    /// [`PackageError::Io`] when the file cannot be written.
    #[cfg(feature = "transitional")]
    pub async fn save_transitional<S>(
        &self,
        system: &S,
        path: &Path,
    ) -> Result<Vec<SaveWarning>, PackageError>
    where
        S: System + ?Sized,
    {
        let (bytes, warnings) = self.to_bytes_transitional()?;
        system.write(path, &bytes, Condition::None).await?;
        Ok(warnings)
    }

    /// Store `presentation` into the presentation part in the file's class.
    ///
    /// # Errors
    ///
    /// The errors of [`part_root::store`](crate::parts::part_root::store).
    pub fn set_presentation(&mut self, presentation: &Presentation) -> Result<(), PackageError> {
        file::store(
            &mut self.package,
            &self.main,
            presentation,
            self.kind.main_content_type(),
            self.class,
            self.write_options,
        )
    }

    /// The options every store through the file writes with, its saves included.
    pub const fn set_write_options(&mut self, options: WriteOptions) {
        self.write_options = options;
    }

    /// The theme's colours under the colour map in force for the slide `parts` names (ECMA-376
    /// Part 1, section 19.3.1.7).
    ///
    /// # Errors
    ///
    /// The errors of loading the slide, its layout, its master and, when it has one, its theme:
    /// those of [`slide::load`], [`slide_layout::load`], [`slide_master::load`] and
    /// [`theme::load`].
    pub fn slide_colors(&self, parts: &SlideParts) -> Result<ThemeColors, PackageError> {
        let slide_root = slide::load(&self.package, &parts.slide, self.options)?;
        let layout = slide_layout::load(&self.package, &parts.layout, self.options)?;
        let master = slide_master::load(&self.package, &parts.master, self.options)?;
        let theme_root = parts
            .theme
            .as_ref()
            .map(|name| theme::load(&self.package, name, self.options))
            .transpose()?;
        Ok(color_map::theme_colors(
            &slide_root,
            &layout,
            &master,
            theme_root.as_ref(),
        ))
    }

    /// The slides of this presentation in the order of `p:sldIdLst` (ECMA-376 Part 1, section
    /// 19.2.1.34), each with its part, its layout's, its master's and its theme's. An entry whose
    /// relationship names no part of this package is passed over.
    ///
    /// # Errors
    ///
    /// [`PackageError::Read`] naming a slide part that relates to no layout part or a layout part
    /// that relates to no master part; the errors of [`Pptx::presentation`] and
    /// [`Package::related`].
    pub fn slides(&self) -> Result<Vec<SlideParts>, PackageError> {
        slides::of(&self.package, &self.main, &self.presentation()?)
    }

    /// Everything [`to_bytes_strict`](Self::to_bytes_strict) refuses, in one call: one row per part
    /// and refused content. Empty when the save takes every part. Needs the feature `strict`.
    ///
    /// # Errors
    ///
    /// The errors of reading a part, as the save has them.
    #[cfg(feature = "strict")]
    pub fn strict_refusals(&self) -> Result<Vec<crate::StrictRefusal>, PackageError> {
        file::strict_refusals(&self.package, self.class, self.options)
    }

    /// The file's bytes in the Strict class: as they are when it was read Strict, else every
    /// part a part module knows written again in Strict, every relationship type in Strict's
    /// spelling, and every other part as it is. Needs the feature `strict`.
    ///
    /// # Errors
    ///
    /// [`PackageError::Write`] naming the first part that holds content Strict has no form for
    /// and the errors of reading a part and of building the archive.
    #[cfg(feature = "strict")]
    pub fn to_bytes_strict(&self) -> Result<Vec<u8>, PackageError> {
        file::to_bytes_in_class(
            &self.package,
            self.class,
            ConformanceClass::Strict,
            self.options,
            self.write_options,
            &mut |_, _, _| Ok(false),
        )
    }

    /// The file's bytes in the Transitional class. Needs the feature `transitional`.
    ///
    /// They are the package as it is when the file was read Transitional. Otherwise every part a
    /// part module knows is written again in Transitional, each of its values in Transitional's
    /// own spelling (`start` is `left`, `234pt` is `4680`), every relationship type takes
    /// Transitional's spelling, and every other part stays as it is.
    ///
    /// The list of warnings is always empty: a presentation has no date cells to convert, and an
    /// embedded workbook is a part carried as it is.
    ///
    /// # Errors
    ///
    /// The errors of reading a part and of building the archive.
    #[cfg(feature = "transitional")]
    pub fn to_bytes_transitional(&self) -> Result<(Vec<u8>, Vec<SaveWarning>), PackageError> {
        let bytes = file::to_bytes_in_class(
            &self.package,
            self.class,
            ConformanceClass::Transitional,
            self.options,
            self.write_options,
            &mut |_, _, _| Ok(false),
        )?;
        Ok((bytes, Vec::new()))
    }

    /// Validation of the file's package by `validator`, after the repairs `fix` names; with
    /// `fail_on_warnings`, a warning fails it as an error does.
    ///
    /// # Errors
    ///
    /// The errors of [`Validator::validate_fixing`].
    pub fn validate(
        &mut self,
        validator: &Validator,
        fix: Fix,
        fail_on_warnings: bool,
    ) -> Result<Validation, PackageError> {
        validator.validate_fixing(self.package_mut(), fix, fail_on_warnings)
    }
}
