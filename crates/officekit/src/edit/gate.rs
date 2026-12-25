//! The gate: a batch works on a copy of the file, and the copy is kept when it passes.

use super::file::EditedFile;
use super::session::Session;
use super::{Applied, Refused};
use crate::validation::error::Severity;
use crate::validation::validator::Validator;

#[cfg(test)]
mod tests;

/// A file open for editing.
#[derive(Debug)]
pub struct Gate<F>
where
    F: EditedFile,
{
    pub fail_on_warnings: bool,
    pub file: F,
    /// What every refresh is given.
    pub given: F::Given,
    pub validator: Validator,
}

impl<F> Gate<F>
where
    F: EditedFile,
{
    /// A session over a copy of the file.
    pub fn begin(&self) -> Result<Session<F>, Box<Refused>> {
        self.file
            .file_package()
            .duplicate()
            .and_then(|package| F::file_from_package(package, self.file.file_options()))
            .map(Session::new)
            .map_err(|error| Refused::of(error.into()))
    }

    /// Refresh the session's file, validate it once, and keep it when it passes, unless `dry_run`.
    pub fn finish(
        &mut self,
        mut session: Session<F>,
        dry_run: bool,
    ) -> Result<Applied, Box<Refused>> {
        F::refresh(&mut session, &self.file, &self.given).map_err(Refused::of)?;
        let changed = session.changed_addresses().map_err(Refused::of)?;
        let result = session.into_file().map_err(Refused::of)?;
        let validation = self
            .validator
            .validate(result.file_package(), self.fail_on_warnings);
        if !validation.passed {
            let fail_on_warnings = self.fail_on_warnings;
            return Err(Box::new(Refused {
                error: None,
                findings: validation
                    .errors
                    .into_iter()
                    .filter(|error| fail_on_warnings || error.code.severity() == Severity::Error)
                    .collect(),
                operation: None,
            }));
        }
        if !dry_run {
            self.file = result;
        }
        Ok(Applied {
            changed,
            warnings: validation
                .errors
                .into_iter()
                .filter(|error| error.code.severity() == Severity::Warning)
                .collect(),
        })
    }
}
