use std::path::Path;

use super::PartName;
use crate::packaging::error::PackageError;

fn reason_for(name: &str) -> Option<&'static str> {
    let Err(PackageError::PartName {
        name: _name,
        reason,
    }) = PartName::new(name)
    else {
        return None;
    };
    Some(reason)
}

#[test]
fn accepts_well_formed_names() {
    for name in [
        "/word/document.xml",
        "/_rels/.rels",
        "/[Content_Types].xml",
        "/a",
    ] {
        let part = PartName::new(name).unwrap();
        assert_eq!(part.as_str(), name);
        assert_eq!(part.to_string(), name);
    }
}

#[test]
fn rejects_empty_name() {
    assert_eq!(reason_for(""), Some("must not be empty"));
}

#[test]
fn rejects_relative_name() {
    assert_eq!(reason_for("word/document.xml"), Some("must start with '/'"));
}

#[test]
fn rejects_trailing_slash() {
    assert_eq!(reason_for("/word/"), Some("must not end with '/'"));
}

#[test]
fn rejects_empty_segment() {
    assert_eq!(
        reason_for("/word//document.xml"),
        Some("must not hold an empty segment")
    );
}

#[test]
fn rejects_dot_segments() {
    let expected = Some("must not hold a segment that ends with '.'");
    assert_eq!(reason_for("/word/./document.xml"), expected);
    assert_eq!(reason_for("/word/../document.xml"), expected);
    assert_eq!(reason_for("/word/document."), expected);
}

#[test]
fn zip_entry_round_trip_drops_and_restores_the_leading_slash() {
    let part = PartName::from_zip_entry("word/document.xml").unwrap();
    assert_eq!(part.as_str(), "/word/document.xml");
    assert_eq!(part.zip_entry_name(), "word/document.xml");
}

#[test]
fn zip_entry_with_its_own_leading_slash_is_rejected() {
    let err = PartName::from_zip_entry("/word/document.xml").unwrap_err();
    assert!(
        matches!(
            &err,
            PackageError::PartName {
                name: _name,
                reason: _reason
            }
        ),
        "got {err:?}"
    );
}

#[test]
fn comparisons_are_exact_and_folding_lowercases_ascii() {
    let lower = PartName::new("/word/document.xml").unwrap();
    let upper = PartName::new("/WORD/Document.XML").unwrap();
    assert_ne!(lower, upper);
    assert_eq!(upper.folded(), "/word/document.xml");
    assert_eq!(lower.folded(), upper.folded());
}

#[test]
fn directory_is_the_folder_holding_the_part() {
    assert_eq!(
        PartName::new("/word/document.xml").unwrap().directory(),
        "/word"
    );
    assert_eq!(
        PartName::new("/word/charts/chart1.xml")
            .unwrap()
            .directory(),
        "/word/charts"
    );
    assert_eq!(PartName::new("/a.xml").unwrap().directory(), "");
}

#[test]
fn extension_is_the_last_segments_lowercased() {
    assert_eq!(
        PartName::new("/word/media/image1.PNG").unwrap().extension(),
        "png"
    );
    assert_eq!(PartName::new("/_rels/.rels").unwrap().extension(), "rels");
    assert_eq!(PartName::new("/folder.d/data").unwrap().extension(), "");
}

#[test]
fn a_numbered_template_takes_the_number_and_keeps_percent_encoded_characters() {
    for (name, template) in [
        ("/word/media/image3.png", "/word/media/image{}.png"),
        ("/word/media/image.png", "/word/media/image{}.png"),
        ("/word/media/%C3%B3.png", "/word/media/%C3%B3{}.png"),
        ("/word/media/a%20.png", "/word/media/a%20{}.png"),
        ("/word/media/%C3%B37.png", "/word/media/%C3%B3{}.png"),
        ("/word/media/a%207.png", "/word/media/a%20{}.png"),
        ("/customXml/item12", "/customXml/item{}"),
        ("/folder.d/item12", "/folder.d/item{}"),
        ("/image3.png", "/image{}.png"),
    ] {
        assert_eq!(PartName::new(name).unwrap().numbered_template(), template);
    }
}

#[test]
fn relationships_part_sits_in_the_folders_rels_folder() {
    assert_eq!(
        PartName::new("/word/document.xml")
            .unwrap()
            .relationships_part(),
        "/word/_rels/document.xml.rels"
    );
    assert_eq!(
        PartName::new("/a.xml").unwrap().relationships_part(),
        "/_rels/a.xml.rels"
    );
}

#[test]
fn path_is_the_name_as_a_path() {
    let part = PartName::new("/word/document.xml").unwrap();
    assert_eq!(part.path(), Path::new("/word/document.xml"));
}

#[test]
fn a_non_ascii_character_is_held_percent_encoded() {
    let part = PartName::new("/word/m\u{e9}dia/\u{65e5}.xml").unwrap();
    assert_eq!(part.as_str(), "/word/m%C3%A9dia/%E6%97%A5.xml");
    assert_eq!(part.zip_entry_name(), "word/m%C3%A9dia/%E6%97%A5.xml");
    assert_eq!(
        part,
        PartName::new("/word/m%C3%A9dia/%E6%97%A5.xml").unwrap()
    );
}
