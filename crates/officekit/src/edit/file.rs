//! The file kinds the editing core works on.

use core::fmt::Debug;

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;

use super::session::Session;
use super::{EditError, settings, workbook};
use crate::docx::Docx;
use crate::pptx::Pptx;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::Given;

/// A file the editing core works on: a package with a main part, read in one class.
pub trait EditedFile: Debug + Sized {
    /// What a refresh needs that no file holds: a workbook's locale and moment.
    type Given: Clone + Debug + Default;

    /// The class the file is written in.
    fn file_class(&self) -> ConformanceClass;

    /// The file `package` holds.
    ///
    /// # Errors
    ///
    /// The errors of the file type's own `from_package`.
    fn file_from_package(package: Package, options: OpenOptions) -> Result<Self, PackageError>;

    /// The options every typed read of the file applies.
    fn file_options(&self) -> OpenOptions;

    /// The file's package.
    fn file_package(&self) -> &Package;

    /// The file's package, to change.
    fn file_package_mut(&mut self) -> &mut Package;

    /// The part the `officeDocument` relationship names.
    fn main_part(&self) -> &PartName;

    /// The change a committed batch makes last: Word sets `w:updateFields`; a workbook is
    /// recalculated; a presentation has none. `before` is the file as it was before the batch.
    ///
    /// # Errors
    ///
    /// The errors of reading and storing the parts it changes.
    fn refresh(
        session: &mut Session<Self>,
        before: &Self,
        given: &Self::Given,
    ) -> Result<(), EditError>;
}

impl EditedFile for Docx {
    type Given = ();

    fn file_class(&self) -> ConformanceClass {
        self.conformance_class()
    }

    fn file_from_package(package: Package, options: OpenOptions) -> Result<Self, PackageError> {
        Self::from_package(package, options)
    }

    fn file_options(&self) -> OpenOptions {
        self.options()
    }

    fn file_package(&self) -> &Package {
        self.package()
    }

    fn file_package_mut(&mut self) -> &mut Package {
        self.package_mut()
    }

    fn main_part(&self) -> &PartName {
        self.main_document_part()
    }

    fn refresh(
        session: &mut Session<Self>,
        _before: &Self,
        _given: &Self::Given,
    ) -> Result<(), EditError> {
        settings::refresh_fields(session)
    }
}

impl EditedFile for Pptx {
    type Given = ();

    fn file_class(&self) -> ConformanceClass {
        self.conformance_class()
    }

    fn file_from_package(package: Package, options: OpenOptions) -> Result<Self, PackageError> {
        Self::from_package(package, options)
    }

    fn file_options(&self) -> OpenOptions {
        self.options()
    }

    fn file_package(&self) -> &Package {
        self.package()
    }

    fn file_package_mut(&mut self) -> &mut Package {
        self.package_mut()
    }

    fn main_part(&self) -> &PartName {
        self.presentation_part()
    }

    fn refresh(
        _session: &mut Session<Self>,
        _before: &Self,
        _given: &Self::Given,
    ) -> Result<(), EditError> {
        Ok(())
    }
}

impl EditedFile for Xlsx {
    type Given = Given;

    fn file_class(&self) -> ConformanceClass {
        self.conformance_class()
    }

    fn file_from_package(package: Package, options: OpenOptions) -> Result<Self, PackageError> {
        Self::from_package(package, options)
    }

    fn file_options(&self) -> OpenOptions {
        self.options()
    }

    fn file_package(&self) -> &Package {
        self.package()
    }

    fn file_package_mut(&mut self) -> &mut Package {
        self.package_mut()
    }

    fn main_part(&self) -> &PartName {
        self.workbook_part()
    }

    fn refresh(
        session: &mut Session<Self>,
        before: &Self,
        given: &Self::Given,
    ) -> Result<(), EditError> {
        let main = session.file().workbook_part().clone();
        // Adding `calcPr` to a broken list of children would change it.
        let root = session.address(&main, &[])?;
        let is_broken = session.is_broken(&root);
        session.flush()?;
        let formulas_changed = workbook::formulas_changed(before, session.file())?;
        let xlsx = session.file_mut();
        if formulas_changed {
            xlsx.remove_calculation_chain()?;
        }
        if !xlsx.recalculate(given)?.left.is_empty() && !is_broken {
            xlsx.calculate_on_load()?;
        }
        Ok(())
    }
}
