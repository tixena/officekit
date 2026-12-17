//! The `.docx` file type, and hand-written operations over the generated `WordprocessingML` types.

pub mod anchor;
pub mod chart;
pub mod effective;
pub mod field;
pub mod fonts;
pub mod frame;
mod header_footer;
pub mod hyphenation;
pub mod image;
pub mod lines;
pub mod math;
mod merge;
pub mod notes;
pub mod numbering;
pub mod protection;
pub mod section;
pub mod table;
pub mod table_style;
#[cfg(test)]
mod tests;
pub mod text_box_story;
pub mod text_direction;

use std::path::Path;

use crate::parts::kinds::WordprocessingKind;
use crate::parts::{
    document_settings, header, main_document, numbering_definitions, style_definitions, theme,
};
#[cfg(feature = "transitional")]
use crate::transitional::dates::SaveWarning;
use officekit_markup::drawing::Theme;
use officekit_markup::wordprocessing::{
    BlockContent, Document, DocumentProtectionTypesMember, DocumentSettings, Footer, Header,
    HeaderOrFooterTypeMember, TextRun,
};
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::image::Image;
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelatedPart, RelationshipType, Target};
use officekit_xml::write::WriteOptions;
use os_shim::System;
#[cfg(any(feature = "strict", feature = "transitional"))]
use os_shim::bucket::Condition;

use crate::compact::{self, Comments};
use crate::docx::effective::StyleSheet;
use crate::docx::fonts::ThemeFonts;
use crate::docx::numbering::Numbering;
use crate::drawing::scheme::{SchemeMap, ThemeColors};
use crate::file;
use crate::new_parts;
use crate::validation::fix::{Fix, Validation};
use crate::validation::validator::Validator;

/// A `.docx`-family file: its package, its main document part, and the class and kind they give.
///
/// Make one with [`new`](Self::new), or open one with [`open`](Self::open) or
/// [`from_bytes`](Self::from_bytes). Read the main document as a typed tree with
/// [`main_document`](Self::main_document), change the tree, and store it back with
/// [`set_main_document`](Self::set_main_document). The saves write the file in either class.
///
/// This adds a table to a new document and reads it back.
///
/// ```rust
/// use officekit::docx::Docx;
/// use officekit::docx::table::TableRows as _;
/// use officekit_markup::wordprocessing::{BlockContent, Table};
/// use officekit::parts::kinds::WordprocessingKind;
///
/// # fn main() -> Result<(), Box<dyn core::error::Error>> {
/// let mut docx = Docx::new(WordprocessingKind::Document)?;
/// let mut document = docx.main_document()?;
///
/// let mut table = Table::default();
/// table.append_row(&["Item", "Price"]);
/// table.append_row(&["Pen", "2"]);
/// table.repeat_header_rows(1);
/// document
///     .body
///     .as_mut()
///     .ok_or("the document has no body")?
///     .content
///     .push(BlockContent::from(table));
/// docx.set_main_document(&document)?;
///
/// let again = docx.main_document()?;
/// let body = again.body.as_ref().ok_or("the document has no body")?;
/// let rows = body.content.iter().find_map(|block| match block {
///     BlockContent::Table(table) => Some(table.table_rows().count()),
///     _ => None,
/// });
/// assert_eq!(rows, Some(2));
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct Docx {
    class: ConformanceClass,
    kind: WordprocessingKind,
    main: PartName,
    options: OpenOptions,
    package: Package,
    write_options: WriteOptions,
}

impl Docx {
    /// Give section `section` a footer of type `kind`, holding `content`: a new footer part,
    /// referenced from the section's properties. A footer of the same type already there is
    /// replaced, and its part removed once no section references it. An even-page footer turns on
    /// `w:evenAndOddHeaders` in the settings. Sections count from 0; the last is the body's own.
    ///
    /// # Errors
    ///
    /// [`PackageError::Read`] for a footer with no block or a section the document does not have,
    /// and the errors of the package operations.
    pub fn add_footer(
        &mut self,
        section: usize,
        kind: HeaderOrFooterTypeMember,
        content: &Footer,
    ) -> Result<PartName, PackageError> {
        header_footer::add(
            self,
            section,
            kind,
            header_footer::Which::Footer,
            content,
            content.content.len(),
        )
    }

    /// Give section `section` a header of type `kind`, holding `content`: a new header part,
    /// referenced from the section's properties. A header of the same type already there is
    /// replaced, and its part removed once no section references it. A first-page header turns on
    /// `w:titlePg` in the section, an even-page one `w:evenAndOddHeaders` in the settings.
    /// Sections count from 0; the last is the body's own.
    ///
    /// # Errors
    ///
    /// [`PackageError::Read`] for a header with no block or a section the document does not have,
    /// and the errors of the package operations.
    pub fn add_header(
        &mut self,
        section: usize,
        kind: HeaderOrFooterTypeMember,
        content: &Header,
    ) -> Result<PartName, PackageError> {
        header_footer::add(
            self,
            section,
            kind,
            header_footer::Which::Header,
            content,
            content.content.len(),
        )
    }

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

    /// A new document of `kind`, as [`new`](Self::new) makes it, written to `path` as the package
    /// is built, with no change of class. Needs the feature `transitional`.
    ///
    /// # Errors
    ///
    /// The errors of [`new`](Self::new), and [`PackageError::Io`] when the file cannot be written.
    #[cfg(feature = "transitional")]
    pub async fn create<S>(
        system: &S,
        path: &Path,
        kind: WordprocessingKind,
    ) -> Result<Self, PackageError>
    where
        S: System + ?Sized,
    {
        let docx = Self::new(kind)?;
        docx.package.save(system, path).await?;
        Ok(docx)
    }

    /// The footer parts the main document relates to.
    ///
    /// # Errors
    ///
    /// The errors of [`Package::related_by_type`].
    pub fn footers(&self) -> Result<Vec<RelatedPart>, PackageError> {
        self.package
            .related_by_type(Some(&self.main), &RelationshipType::FOOTER)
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
    /// [`PackageError::ContentType`] for a main part that is not a `WordprocessingML` one;
    /// [`PackageError::MissingPart`] when the package relates no main part.
    pub fn from_package(package: Package, options: OpenOptions) -> Result<Self, PackageError> {
        let main = file::main_part(&package)?;
        let kind = file::kind(
            &main,
            &WordprocessingKind::ALL,
            WordprocessingKind::main_content_type,
            "a WordprocessingML main part",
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

    /// The typed root of the header part `name`.
    ///
    /// # Errors
    ///
    /// The errors of [`header::load`].
    pub fn header(&self, name: &PartName) -> Result<Header, PackageError> {
        header::load(&self.package, name, self.options)
    }

    /// The header parts the main document relates to.
    ///
    /// # Errors
    ///
    /// The errors of [`Package::related_by_type`].
    pub fn headers(&self) -> Result<Vec<RelatedPart>, PackageError> {
        self.package
            .related_by_type(Some(&self.main), &RelationshipType::HEADER)
    }

    /// Copy the body of `source` into this file so that it keeps working there.
    ///
    /// The result is `source`'s body blocks without its final `w:sectPr` (the section settings),
    /// rewritten so that every id they use resolves in this file, for its main document
    /// `document`: each relationship, comment, footnote, endnote, style, list, range, and drawing
    /// id the blocks use names a part or entry this package holds, copied from `source` when it is
    /// not this file's own. `document`'s root gains the source root's namespace declarations and
    /// ignorable prefixes; the caller places the blocks and stores `document`.
    ///
    /// # Errors
    ///
    /// [`PackageError::Read`] when a prefix is bound to different namespaces in the two roots of
    /// the main documents, or of a notes, styles, or numbering part the import adds to; the errors
    /// of reading and writing the parts the blocks name.
    pub fn import_body(
        &mut self,
        document: &mut Document,
        source: &Self,
    ) -> Result<Vec<BlockContent>, PackageError> {
        merge::import_body(self, document, source)
    }

    /// The kind its main part's content type names.
    #[must_use = "this only returns the value"]
    pub const fn kind(&self) -> WordprocessingKind {
        self.kind
    }

    /// The typed root of the main document part.
    ///
    /// # Errors
    ///
    /// The errors of [`main_document::load`].
    pub fn main_document(&self) -> Result<Document, PackageError> {
        main_document::load(&self.package, &self.main, self.options)
    }

    /// The main document part, the one the `officeDocument` relationship names.
    #[must_use = "this only returns the value"]
    pub const fn main_document_part(&self) -> &PartName {
        &self.main
    }

    /// A new Transitional document of `kind`, in memory: its main document part, holding one empty
    /// paragraph, with the kind's content type.
    ///
    /// # Errors
    ///
    /// The errors of [`Package::set_part_bytes`] and [`Package::relate`].
    pub fn new(kind: WordprocessingKind) -> Result<Self, PackageError> {
        let (package, main) = new_parts::word(kind.main_content_type())?;
        Ok(Self {
            class: ConformanceClass::Transitional,
            kind,
            main,
            options: OpenOptions::default(),
            package,
            write_options: WriteOptions::default(),
        })
    }

    /// The numbering definitions of this file, ready to answer which level a paragraph is
    /// numbered with; empty when the main part relates to no numbering part.
    ///
    /// # Errors
    ///
    /// The errors of [`Package::related_by_type`], [`numbering_definitions::load`] and
    /// [`Docx::style_sheet`].
    pub fn numbering(&self) -> Result<Numbering, PackageError> {
        let Some(name) = self.numbering_part()? else {
            return Ok(Numbering::default());
        };
        let definitions = numbering_definitions::load(&self.package, &name, self.options)?;
        Ok(Numbering::new(&definitions, &self.style_sheet()?))
    }

    /// The name of the numbering part the main part relates to, the part [`Docx::numbering`]
    /// loads and the one the relationships of a numbering picture are read from; `None` when the
    /// main part relates to none.
    ///
    /// # Errors
    ///
    /// The errors of [`Package::related_by_type`].
    pub fn numbering_part(&self) -> Result<Option<PartName>, PackageError> {
        self.related_part(&numbering_definitions::RELATIONSHIP_TYPE)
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

    /// Restrict how the document may be edited, with a password or without one.
    ///
    /// This puts one `w:documentProtection` entry into the settings part, in place of the one
    /// there or else at its place in the schema's order, making and relating the part when the
    /// file has none. `class` picks the form of the hash (see [`entry`](protection::entry)); an
    /// empty `password` gives the restriction alone. The setting does not encrypt the file, and
    /// the caller gives the 16 bytes of `salt`.
    ///
    /// # Errors
    ///
    /// The errors of [`Package::related_by_type`], [`Package::free_part_name`],
    /// [`Package::relate`], [`document_settings::load`], and
    /// [`part_root::store`](crate::parts::part_root::store).
    pub fn protect(
        &mut self,
        edit: DocumentProtectionTypesMember,
        password: &str,
        salt: &[u8; 16],
        class: ConformanceClass,
    ) -> Result<(), PackageError> {
        let existing = self
            .package
            .related_by_type(Some(&self.main), &RelationshipType::SETTINGS)?
            .into_iter()
            .find_map(|related| {
                if let Target::Part(name) = related.target {
                    Some(name)
                } else {
                    None
                }
            });
        let (name, mut settings) = if let Some(name) = existing {
            let settings = document_settings::load(&self.package, &name, self.options)?;
            (name, settings)
        } else {
            let usual = PartName::new("/word/settings.xml")?;
            let name = if self.package.contains(&usual) {
                self.package.free_part_name("/word/settings{}.xml")?
            } else {
                usual
            };
            self.package.relate(
                Some(&self.main),
                &name,
                RelationshipType::SETTINGS.in_class(self.class),
            )?;
            (name, DocumentSettings::default())
        };
        settings.document_editing_restrictions =
            Some(Box::new(protection::entry(edit, password, salt, class)));
        file::store(
            &mut self.package,
            &name,
            &settings,
            document_settings::CONTENT_TYPE,
            self.class,
            self.write_options,
        )
    }

    /// Update the values a chart shows from the workbook embedded in it.
    ///
    /// This refills every `c:numCache` and `c:strCache` (the copies of the cell values a chart
    /// keeps) of the chart part `chart` from the workbook embedded in it, the target of the
    /// chart's `package` relationship: `c:ptCount` is the number of cells the `c:f` names, and
    /// each cell holding a value gives one `c:pt` at its place in the area, counted row by row.
    /// A `c:f` that is not one area of one sheet of the workbook (several areas, a defined name,
    /// a missing sheet) leaves its cache as it is. The workbook is not
    /// changed; the chart is stored back with the file's write options.
    ///
    /// # Errors
    ///
    /// [`PackageError::Read`] for a chart that embeds no workbook, and the errors of reading the
    /// workbook and the chart and of storing the chart.
    pub fn refresh_chart_caches(
        &mut self,
        chart: &PartName,
        ranges: chart::ChartRanges,
    ) -> Result<(), PackageError> {
        chart::refresh(self, chart, ranges)
    }

    /// The first part the main part relates to by `relationship_type`.
    fn related_part(
        &self,
        relationship_type: &RelationshipType,
    ) -> Result<Option<PartName>, PackageError> {
        Ok(self
            .package
            .related_by_type(Some(&self.main), relationship_type)?
            .into_iter()
            .find_map(|item| {
                if let Target::Part(name) = item.target {
                    Some(name)
                } else {
                    None
                }
            }))
    }

    /// Remove section `section`'s footer of type `kind`; its part goes once no section references
    /// it. `w:titlePg` and `w:evenAndOddHeaders` stay as they are. Returns the removed part, if
    /// one was.
    ///
    /// # Errors
    ///
    /// [`PackageError::Read`] for a section the document does not have, and the errors of the
    /// package operations.
    pub fn remove_footer(
        &mut self,
        section: usize,
        kind: HeaderOrFooterTypeMember,
    ) -> Result<Option<PartName>, PackageError> {
        header_footer::remove(self, section, kind, header_footer::Which::Footer)
    }

    /// Remove section `section`'s header of type `kind`; its part goes once no section references
    /// it. `w:titlePg` and `w:evenAndOddHeaders` stay as they are. Returns the removed part, if
    /// one was.
    ///
    /// # Errors
    ///
    /// [`PackageError::Read`] for a section the document does not have, and the errors of the
    /// package operations.
    pub fn remove_header(
        &mut self,
        section: usize,
        kind: HeaderOrFooterTypeMember,
    ) -> Result<Option<PartName>, PackageError> {
        header_footer::remove(self, section, kind, header_footer::Which::Header)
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
    /// Returns the warnings of the save, which are always empty for a Word file. Needs the feature
    /// `transitional`.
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

    /// Store `content` into the header part `name` in the file's class.
    ///
    /// # Errors
    ///
    /// The errors of [`part_root::store`](crate::parts::part_root::store).
    pub fn set_header(&mut self, name: &PartName, content: &Header) -> Result<(), PackageError> {
        file::store(
            &mut self.package,
            name,
            content,
            header::CONTENT_TYPE,
            self.class,
            self.write_options,
        )
    }

    /// Store `document` into the main document part in the file's class.
    ///
    /// # Errors
    ///
    /// The errors of [`part_root::store`](crate::parts::part_root::store).
    pub fn set_main_document(&mut self, document: &Document) -> Result<(), PackageError> {
        file::store(
            &mut self.package,
            &self.main,
            document,
            self.kind.main_content_type(),
            self.class,
            self.write_options,
        )
    }

    /// Replace the picture a run holds with `image`.
    ///
    /// This puts `image` into a new image part related from `part` (`media/image{n}.<extension>`
    /// beside it), points the run's first `a:blip` (the drawing element that names an image) at
    /// it through `r:embed`, and sizes the picture's frame as `fit` says. The blip is the first
    /// one inside a `w:drawing`, in typed content or in the markup compatibility around one.
    /// Returns the relationship id the blip named before; it and its part stay, for the caller to
    /// remove with [`Package::remove_relationship`] once no markup names it.
    ///
    /// # Errors
    ///
    /// [`PackageError::Read`] when the run holds no picture, and the errors of
    /// [`Package::add_image`].
    pub fn set_picture(
        &mut self,
        part: &PartName,
        run: &mut TextRun,
        image: &Image,
        fit: image::PictureFit,
    ) -> Result<Option<String>, PackageError> {
        image::set_picture(self, part, run, image, fit)
    }

    /// The options every store through the file writes with, its saves included.
    pub const fn set_write_options(&mut self, options: WriteOptions) {
        self.write_options = options;
    }

    /// The settings part's root; `None` when the main part relates to no settings part.
    ///
    /// # Errors
    ///
    /// The errors of [`Package::related_by_type`] and [`document_settings::load`].
    pub fn settings(&self) -> Result<Option<DocumentSettings>, PackageError> {
        self.related_part(&document_settings::RELATIONSHIP_TYPE)?
            .map(|name| document_settings::load(&self.package, &name, self.options))
            .transpose()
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

    /// The styles of this file, ready to answer what a paragraph or a run looks like; empty when
    /// the main part relates to no styles part.
    ///
    /// # Errors
    ///
    /// The errors of [`Package::related_by_type`] and [`style_definitions::load`].
    pub fn style_sheet(&self) -> Result<StyleSheet, PackageError> {
        let Some(name) = self.related_part(&style_definitions::RELATIONSHIP_TYPE)? else {
            return Ok(StyleSheet::default());
        };
        Ok(StyleSheet::new(&style_definitions::load(
            &self.package,
            &name,
            self.options,
        )?))
    }

    /// The theme part's root; `None` when the main part relates to no theme part.
    ///
    /// # Errors
    ///
    /// The errors of [`Package::related_by_type`] and [`theme::load`].
    pub fn theme(&self) -> Result<Option<Theme>, PackageError> {
        self.related_part(&theme::RELATIONSHIP_TYPE)?
            .map(|name| theme::load(&self.package, &name, self.options))
            .transpose()
    }

    /// The theme's colours under this file's mapping (ECMA-376 Part 1, section 17.15.1.20): the
    /// settings part's `w:clrSchemeMapping`, and the mapping the standard gives a file that
    /// states none. A file with no theme part gives no colour for any name.
    ///
    /// # Errors
    ///
    /// The errors of [`Docx::theme`] and [`Docx::settings`].
    pub fn theme_colors(&self) -> Result<ThemeColors, PackageError> {
        let found = self.theme()?;
        let map = self
            .settings()?
            .and_then(|settings| settings.theme_color_mappings)
            .map_or_else(SchemeMap::default, |mapping| SchemeMap::from_word(&mapping));
        Ok(ThemeColors::new(
            found.as_ref().map(|root| &*root.elements.color_scheme),
            map,
        ))
    }

    /// The theme's fonts for this file (ECMA-376 Part 1, sections 17.18.96 and 17.15.1.88): the
    /// theme part's `a:fontScheme` with the settings part's `w:themeFontLang`. A file with no
    /// theme part gives no family for any theme value.
    ///
    /// # Errors
    ///
    /// The errors of [`Docx::theme`] and [`Docx::settings`].
    pub fn theme_fonts(&self) -> Result<ThemeFonts, PackageError> {
        let found = self.theme()?;
        let languages = self
            .settings()?
            .and_then(|settings| settings.theme_font_languages);
        Ok(ThemeFonts::new(found.as_ref(), languages.as_deref()))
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
    /// The list of warnings is always empty: a Word file has no date cells to convert, and an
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
