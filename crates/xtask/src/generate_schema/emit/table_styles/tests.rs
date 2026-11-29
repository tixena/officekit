use core::fmt::Write as _;

use super::{COUNT, Colour, Fill, Font, Format, PIVOT_COUNT, Style, read, render};

/// A file holding `styles`, then the table styles of the three families it does not hold, each
/// one whole table format, then `pivots` pivot table styles.
fn file(styles: &str, pivots: usize) -> Vec<u8> {
    let mut text =
        String::from("\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?><presetTableStyles>");
    text.push_str(styles);
    for (family, count) in [("Light", 21_u32), ("Medium", 28), ("Dark", 11)] {
        for number in 1..=count {
            let name = format!("TableStyle{family}{number}");
            if styles.contains(&format!("<{name}>")) {
                continue;
            }
            write!(
                text,
                "<{name}><dxfs count=\"1\"><dxf><font><color theme=\"1\"/></font></dxf></dxfs>\
                 <tableStyles count=\"1\"><tableStyle name=\"{name}\" pivot=\"0\" count=\"1\">\
                 <tableStyleElement type=\"wholeTable\" dxfId=\"1\"/></tableStyle></tableStyles>\
                 </{name}>"
            )
            .unwrap();
        }
    }
    for number in 0..pivots {
        write!(
            text,
            "<PivotStyle{number}><dxfs count=\"0\"/><tableStyles count=\"1\">\
             <tableStyle name=\"PivotStyle{number}\" table=\"0\" count=\"0\"/></tableStyles>\
             </PivotStyle{number}>"
        )
        .unwrap();
    }
    text.push_str("</presetTableStyles>");
    text.into_bytes()
}

/// The style `name` of `styles`.
fn named<'list>(styles: &'list [Style], name: &str) -> &'list Style {
    styles.iter().find(|style| style.name == name).unwrap()
}

/// A theme colour of a test.
fn theme(theme: &str, tint: Option<&str>) -> Colour {
    Colour {
        theme: theme.to_owned(),
        tint: tint.map(str::to_owned),
    }
}

/// `TableStyleMedium2` with one element of type `kind` naming `dxf_id`, and one format.
fn one_element(kind: &str, dxf_id: &str) -> String {
    format!(
        "<TableStyleMedium2><dxfs count=\"1\"><dxf><font><b/><color theme=\"1\"/></font></dxf>\
         </dxfs><tableStyles count=\"1\"><tableStyle name=\"TableStyleMedium2\" pivot=\"0\" \
         count=\"1\"><tableStyleElement type=\"{kind}\" dxfId=\"{dxf_id}\"/></tableStyle>\
         </tableStyles></TableStyleMedium2>"
    )
}

#[test]
fn reads_a_styles_formats_and_counts_its_dxf_ids_from_1() {
    let style = "<TableStyleMedium2><dxfs count=\"3\">\
        <dxf><fill><patternFill patternType=\"solid\">\
        <fgColor theme=\"4\" tint=\"0.79998168889431442\"/>\
        <bgColor theme=\"4\" tint=\"0.79998168889431442\"/></patternFill></fill></dxf>\
        <dxf><font><b/><color theme=\"1\"/></font>\
        <border><top style=\"double\"><color theme=\"4\"/></top></border></dxf>\
        <dxf><font><color theme=\"1\"/></font><border>\
        <left style=\"thin\"><color theme=\"4\" tint=\"0.39997558519241921\"/></left>\
        <horizontal style=\"thin\"><color theme=\"4\" tint=\"0.39997558519241921\"/></horizontal>\
        </border></dxf></dxfs>\
        <tableStyles count=\"1\" defaultTableStyle=\"TableStyleMedium9\">\
        <tableStyle name=\"TableStyleMedium2\" pivot=\"0\" count=\"3\">\
        <tableStyleElement type=\"wholeTable\" dxfId=\"3\"/>\
        <tableStyleElement type=\"totalRow\" dxfId=\"2\"/>\
        <tableStyleElement type=\"firstRowStripe\" dxfId=\"1\"/>\
        </tableStyle></tableStyles></TableStyleMedium2>";
    let styles = read(&file(style, PIVOT_COUNT)).unwrap();
    assert_eq!(styles.len(), COUNT);
    let medium = named(&styles, "TableStyleMedium2");
    assert_eq!(
        medium.elements,
        [
            ("wholeTable".to_owned(), 2),
            ("totalRow".to_owned(), 1),
            ("firstRowStripe".to_owned(), 0),
        ]
    );
    let tinted = theme("4", Some("0.39997558519241921"));
    assert_eq!(
        medium.formats,
        [
            Format {
                border: Vec::new(),
                fill: Some(Fill {
                    background: theme("4", Some("0.79998168889431442")),
                    foreground: theme("4", Some("0.79998168889431442")),
                    pattern: "solid".to_owned(),
                }),
                font: None,
            },
            Format {
                border: vec![("top".to_owned(), "double".to_owned(), theme("4", None))],
                fill: None,
                font: Some(Font {
                    bold: true,
                    colour: theme("1", None),
                }),
            },
            Format {
                border: vec![
                    ("left".to_owned(), "thin".to_owned(), tinted.clone()),
                    ("horizontal".to_owned(), "thin".to_owned(), tinted),
                ],
                fill: None,
                font: Some(Font {
                    bold: false,
                    colour: theme("1", None),
                }),
            },
        ]
    );
}

#[test]
fn names_a_style_by_its_element_and_sorts_the_styles_by_name() {
    let style = "<TableStyleLight14><dxfs count=\"10\"><dxf><font><color theme=\"1\"/></font></dxf>\
        </dxfs><tableStyles count=\"1\"><tableStyle name=\"TableStyleLight14 \" pivot=\"0\" \
        count=\"1\"><tableStyleElement type=\"wholeTable\" dxfId=\"1\"/></tableStyle>\
        </tableStyles></TableStyleLight14>";
    let styles = read(&file(style, PIVOT_COUNT)).unwrap();
    assert_eq!(named(&styles, "TableStyleLight14").formats.len(), 1);
    assert_eq!(styles[0].name, "TableStyleDark1");
    assert_eq!(styles[1].name, "TableStyleDark10");
    assert_eq!(styles[COUNT - 1].name, "TableStyleMedium9");
}

#[test]
fn refuses_a_dxf_id_of_0() {
    let error = read(&file(&one_element("headerRow", "0"), PIVOT_COUNT)).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "in TableStyleMedium2: the headerRow names dxfId 0, no format of the style"
    );
}

#[test]
fn refuses_a_dxf_id_past_the_formats() {
    let error = read(&file(&one_element("headerRow", "2"), PIVOT_COUNT)).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "in TableStyleMedium2: the headerRow names dxfId 2, no format of the style"
    );
}

#[test]
fn refuses_a_type_of_a_pivot_table() {
    let error = read(&file(&one_element("pageFieldLabels", "1"), PIVOT_COUNT)).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "in TableStyleMedium2: a tableStyleElement of type pageFieldLabels"
    );
}

#[test]
fn refuses_a_band_size() {
    let style = one_element("firstRowStripe", "1").replace("dxfId=", "size=\"2\" dxfId=");
    let error = read(&file(&style, PIVOT_COUNT)).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "in TableStyleMedium2: tableStyleElement has the attribute size"
    );
}

#[test]
fn refuses_a_colour_that_is_no_theme_colour() {
    let style = one_element("headerRow", "1").replace("theme=\"1\"", "rgb=\"FF000000\"");
    let error = read(&file(&style, PIVOT_COUNT)).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "in TableStyleMedium2: color has the attribute rgb"
    );
}

#[test]
fn refuses_a_dxf_child_it_does_not_know() {
    let style = one_element("headerRow", "1").replace(
        "</font></dxf>",
        "</font><alignment horizontal=\"center\"/></dxf>",
    );
    let error = read(&file(&style, PIVOT_COUNT)).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "in TableStyleMedium2: dxf has the child alignment"
    );
}

#[test]
fn refuses_a_count_of_pivot_table_styles_other_than_84() {
    let error = read(&file("", PIVOT_COUNT - 1)).unwrap_err();
    assert_eq!(error.to_string(), "83 pivot table styles, not 84");
}

#[test]
fn refuses_a_count_of_table_styles_other_than_60() {
    let extra = one_element("wholeTable", "1").replace("TableStyleMedium2", "TableStyleMedium29");
    let error = read(&file(&extra, PIVOT_COUNT)).unwrap_err();
    assert_eq!(error.to_string(), "61 table styles, not 60");
}

#[test]
fn refuses_names_other_than_the_families() {
    let mut text = String::from_utf8(file("", PIVOT_COUNT)).unwrap();
    text = text.replace("TableStyleDark11", "TableStyleDark12");
    let error = read(text.as_bytes()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "the table styles are not TableStyleLight1 to 21, TableStyleMedium1 to 28 and \
         TableStyleDark1 to 11"
    );
}

#[test]
fn renders_the_table_as_rustfmt_lays_it_out() {
    let style = Style {
        elements: vec![("wholeTable".to_owned(), 1), ("headerRow".to_owned(), 0)],
        formats: vec![
            Format {
                border: Vec::new(),
                fill: Some(Fill {
                    background: theme("4", None),
                    foreground: theme("4", None),
                    pattern: "solid".to_owned(),
                }),
                font: Some(Font {
                    bold: true,
                    colour: theme("0", None),
                }),
            },
            Format {
                border: vec![
                    (
                        "left".to_owned(),
                        "thin".to_owned(),
                        theme("4", Some("0.39997558519241921")),
                    ),
                    ("vertical".to_owned(), "thin".to_owned(), theme("0", None)),
                ],
                fill: None,
                font: None,
            },
        ],
        name: "TableStyleMedium2".to_owned(),
    };
    let expected = "// header

//! The built-in table styles of ECMA-376 Part 1's `presetTableStyles.xml`, Annex G.

use super::{BorderLine, Preset, PresetFill, PresetFont, PresetFormat, ThemeColour};

/// The 1 table styles the standard's `presetTableStyles.xml` defines, sorted by name: each
/// style's differential formats, and each of its elements' type and format, counted from 0.
pub(super) static PRESETS: [Preset; 1] = [
    Preset {
        elements: &[(\"wholeTable\", 1), (\"headerRow\", 0)],
        formats: &[
            PresetFormat {
                border: &[],
                fill: Some(PresetFill {
                    background: ThemeColour(\"4\", None),
                    foreground: ThemeColour(\"4\", None),
                    pattern: \"solid\",
                }),
                font: Some(PresetFont {
                    bold: true,
                    colour: ThemeColour(\"0\", None),
                }),
            },
            PresetFormat {
                border: &[
                    (
                        BorderLine::Left,
                        \"thin\",
                        ThemeColour(\"4\", Some(\"0.39997558519241921\")),
                    ),
                    (BorderLine::Vertical, \"thin\", ThemeColour(\"0\", None)),
                ],
                fill: None,
                font: None,
            },
        ],
        name: \"TableStyleMedium2\",
    },
];
";
    assert_eq!(render("// header\n", &[style]), expected);
}
