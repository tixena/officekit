//! Part names: the `/word/document.xml` style identifiers of OPC parts.

use core::fmt::{self, Write as _};
use std::path::Path;

use crate::packaging::error::PackageError;

/// A validated OPC part name (ECMA-376 Part 2, section 9.1.1.1).
///
/// A part name starts with `/`, holds one or more non-empty segments separated
/// by single `/` characters, never ends in `/`, and never has a segment that is
/// `.`, `..`, or ends in `.`. Comparisons are exact; a package resolves names
/// without regard to ASCII case, as the specification requires, by filing each
/// part under its [`folded`](Self::folded) form. A non-ASCII character is held percent-encoded,
/// the form a zip item name must take.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(
    feature = "binary-format",
    derive(rkyv::Archive, rkyv::Deserialize, rkyv::Serialize)
)]
#[cfg_attr(feature = "binary-format", rkyv(attr(non_exhaustive)))]
pub struct PartName {
    name: String,
}

impl PartName {
    /// The name, leading `/` included, with any non-ASCII character percent-encoded.
    #[must_use = "this only returns the value"]
    pub fn as_str(&self) -> &str {
        &self.name
    }

    /// The folder holding the part: `/word` for `/word/document.xml`, the
    /// empty string for `/a.xml`.
    #[must_use = "this only returns the value"]
    pub fn directory(&self) -> &str {
        self.name
            .rsplit_once('/')
            .map_or("", |(directory, _)| directory)
    }

    /// The last segment's extension, ASCII-lowercased: `png` for
    /// `/word/media/image1.PNG`, the empty string when the segment has no `.`.
    #[must_use = "this only returns the value"]
    pub fn extension(&self) -> String {
        self.name
            .rsplit_once('/')
            .and_then(|(_, file)| file.rsplit_once('.'))
            .map_or_else(String::new, |(_, extension)| extension.to_ascii_lowercase())
    }

    /// The ASCII-lowercased form: the key a package files this name under.
    #[must_use = "this only returns the value"]
    pub fn folded(&self) -> String {
        self.name.to_ascii_lowercase()
    }

    /// Build a part name from a zip entry name, which carries no leading `/`.
    ///
    /// # Errors
    ///
    /// Returns [`PackageError::PartName`] when the entry name, once prefixed
    /// with `/`, is not a valid part name.
    pub fn from_zip_entry(entry: &str) -> Result<Self, PackageError> {
        Self::new(&format!("/{entry}"))
    }

    /// Validate `name` as a part name.
    ///
    /// # Errors
    ///
    /// Returns [`PackageError::PartName`] when `name` breaks any rule listed
    /// on [`PartName`].
    pub fn new(name: &str) -> Result<Self, PackageError> {
        if let Some(reason) = violation(name) {
            return Err(PackageError::PartName {
                name: name.to_owned(),
                reason,
            });
        }
        Ok(Self {
            name: percent_encode_non_ascii(name),
        })
    }

    /// The name with `{}` in place of the number its file's stem ends with, the template
    /// [`Package::free_part_name`](crate::packaging::package::Package::free_part_name) takes:
    /// `/word/media/image3.png` gives `/word/media/image{}.png`. The two hexadecimal digits of a
    /// percent-encoded octet are part of the name, not of a number.
    #[must_use = "this only returns the value"]
    pub fn numbered_template(&self) -> String {
        let (base, extension) = self.without_number();
        format!("{base}{{}}{extension}")
    }

    /// The part's file in a package's memory filesystem.
    pub(crate) fn path(&self) -> &Path {
        Path::new(&self.name)
    }

    /// The name of this part's relationship part:
    /// `/word/_rels/document.xml.rels` for `/word/document.xml`.
    #[must_use = "this only returns the value"]
    pub fn relationships_part(&self) -> String {
        let (directory, file) = self.name.rsplit_once('/').unwrap_or(("", &self.name));
        format!("{directory}/_rels/{file}.rels")
    }

    /// The name up to the number its file's stem ends with, and its extension with the `.`, empty
    /// for none.
    pub(crate) fn without_number(&self) -> (&str, &str) {
        let start = self.name.rfind('/').map_or(0, |slash| slash + 1);
        let stop = self.name[start..]
            .rfind('.')
            .map_or(self.name.len(), |dot| start + dot);
        let stem = &self.name[start..stop];
        let bare = stem
            .trim_end_matches(|character: char| character.is_ascii_digit())
            .len();
        let kept = stem[..bare]
            .rfind('%')
            .map_or(bare, |sign| (sign + "%XX".len()).min(stem.len()).max(bare));
        (&self.name[..start + kept], &self.name[stop..])
    }

    /// The name as a zip entry: the leading `/` dropped.
    #[must_use = "this only returns the value"]
    pub fn zip_entry_name(&self) -> &str {
        self.name.strip_prefix('/').unwrap_or(&self.name)
    }
}

impl fmt::Display for PartName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

/// The first part-name rule `name` breaks, if any.
/// `name` with every non-ASCII character percent-encoded in UTF-8 (ECMA-376 Part 2, 7.3.4).
pub(crate) fn percent_encode_non_ascii(name: &str) -> String {
    let mut encoded = String::with_capacity(name.len());
    for character in name.chars() {
        if character.is_ascii() {
            encoded.push(character);
        } else {
            let mut buffer = [0_u8; 4];
            for byte in character.encode_utf8(&mut buffer).bytes() {
                let _: fmt::Result = write!(encoded, "%{byte:02X}");
            }
        }
    }
    encoded
}

fn violation(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("must not be empty");
    }
    if !name.starts_with('/') {
        return Some("must start with '/'");
    }
    if name.ends_with('/') {
        return Some("must not end with '/'");
    }
    if name.split('/').skip(1).any(str::is_empty) {
        return Some("must not hold an empty segment");
    }
    if name
        .split('/')
        .skip(1)
        .any(|segment| segment.ends_with('.'))
    {
        return Some("must not hold a segment that ends with '.'");
    }
    None
}

#[cfg(test)]
mod tests;
