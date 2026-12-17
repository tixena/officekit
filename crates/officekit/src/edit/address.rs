//! Addresses: an element named by its part and its path, in the form `officekit validate` prints,
//! and a position in a run's text.

use core::cmp::Ordering;
use core::fmt;

use officekit_xml::packaging::part_name::PartName;
use serde_json::{Value, json};

use super::EditError;
use crate::validation::error::{Step, steps_text};

/// One element: its part and its path, as `officekit validate` prints them.
///
/// The path is valid for the document as it was read; an edit that inserts or deletes an element
/// changes the paths after it.
///
/// ```rust
/// use officekit::edit::Address;
///
/// # fn main() -> Result<(), Box<dyn core::error::Error>> {
/// let address = Address::parse("/word/document.xml /w:document[1]/w:body[1]/w:p[7]")?;
/// assert_eq!(address.part.as_str(), "/word/document.xml");
/// assert_eq!(address.path.len(), 3);
/// assert_eq!(address.to_string(), "/word/document.xml /w:document[1]/w:body[1]/w:p[7]");
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Address {
    /// The part that holds the element.
    pub part: PartName,
    /// The steps from the part's root to the element, the root's first.
    pub path: Vec<Step>,
}

/// A place in a run's text: the run's address and an offset counted in `char`s of the text Word
/// shows in that run, a tab or a line break counting one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub struct Position {
    /// The offset in the run's text.
    pub offset: usize,
    /// The run.
    pub run: Address,
}

impl Address {
    /// The address of the element at `path` in `part`.
    #[must_use = "this only builds the value"]
    pub const fn new(part: PartName, path: Vec<Step>) -> Self {
        Self { part, path }
    }

    /// The address written as `officekit validate` prints it: the part name, a space, and the
    /// path, such as `/word/document.xml /w:document[1]/w:body[1]/w:p[7]`.
    ///
    /// # Errors
    ///
    /// [`EditError::Address`] for text that is not a part name and a path.
    pub fn parse(text: &str) -> Result<Self, EditError> {
        let wrong = || EditError::Address(text.to_owned());
        let because = |error: &dyn fmt::Display| EditError::Address(format!("{text}: {error}"));
        let (written_part, path) = text.trim().split_once(' ').ok_or_else(wrong)?;
        let part = PartName::new(written_part).map_err(|error| because(&error))?;
        let mut steps = Vec::new();
        for step in path.trim().split('/').skip(1) {
            let (name, written_index) = step
                .strip_suffix(']')
                .and_then(|inner| inner.split_once('['))
                .ok_or_else(wrong)?;
            let index: u32 = written_index.parse().map_err(|error| because(&error))?;
            let (prefix, local) = name.split_once(':').unwrap_or(("", name));
            if local.is_empty() || index == 0 {
                return Err(wrong());
            }
            steps.push(Step::new(prefix, "", local, index));
        }
        if steps.is_empty() || !path.trim().starts_with('/') {
            return Err(wrong());
        }
        Ok(Self { part, path: steps })
    }

    /// The address as a JSON string.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        Value::String(self.to_string())
    }
}

/// Two addresses are equal when they print the same: a parsed address knows its prefixes, not
/// their namespaces.
impl PartialEq for Address {
    fn eq(&self, other: &Self) -> bool {
        self.to_string() == other.to_string()
    }
}

impl Eq for Address {}

impl PartialOrd for Address {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Address {
    fn cmp(&self, other: &Self) -> Ordering {
        self.to_string().cmp(&other.to_string())
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.part, steps_text(&self.path))
    }
}

impl Position {
    /// The position read from `{"run": "<address>", "offset": n}`.
    ///
    /// # Errors
    ///
    /// [`EditError::Batch`] for a value of another shape, and the errors of [`Address::parse`].
    pub fn from_json(value: &Value) -> Result<Self, EditError> {
        let run = value
            .get("run")
            .and_then(Value::as_str)
            .ok_or_else(|| EditError::Batch(format!("a position needs a run: {value}")))?;
        let offset = value
            .get("offset")
            .and_then(Value::as_u64)
            .and_then(|offset| usize::try_from(offset).ok())
            .ok_or_else(|| EditError::Batch(format!("a position needs an offset: {value}")))?;
        Ok(Self::new(Address::parse(run)?, offset))
    }

    /// The place `offset` `char`s into the text of the run at `run`.
    #[must_use = "this only builds the value"]
    pub const fn new(run: Address, offset: usize) -> Self {
        Self { offset, run }
    }

    /// The position as `{"run": "<address>", "offset": n}`.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({ "run": self.run.to_string(), "offset": self.offset })
    }
}
