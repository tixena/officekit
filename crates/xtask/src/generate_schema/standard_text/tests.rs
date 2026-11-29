use super::{
    Paper, PaperUnit, builtin_number_formats, cell_patterns, element_headings, indexed_colors,
    language_ids, paper_sizes, part_definitions, part_summary, preset_colors, preset_patterns,
    relationship_sections, shading_patterns, simple_type_headings, transitional_parts,
    transitional_relationships,
};

#[test]
fn a_body_heading_counts_and_its_table_of_contents_line_does_not() {
    let text = "     17.3.1.22 p (Paragraph) ........................ 235\n17.3.1.22        p (Paragraph)\n17.4.42       tblCellMar (Table Cell Margin Defaults)\n17.18.44 ST_Jc (Horizontal Alignment Type)\n17.3.1 Paragraphs\n";
    let headings: Vec<(String, String, String)> = element_headings(text)
        .into_iter()
        .map(|h| (h.section, h.local, h.title))
        .collect();
    let expected = [
        ("17.3.1.22", "p", "Paragraph"),
        ("17.4.42", "tblCellMar", "Table Cell Margin Defaults"),
    ];
    assert_eq!(
        headings,
        expected.map(|(s, l, t)| (s.to_owned(), l.to_owned(), t.to_owned()))
    );
    let simple: Vec<String> = simple_type_headings(text)
        .into_iter()
        .map(|h| h.title)
        .collect();
    assert_eq!(simple, ["Horizontal Alignment Type"]);
}

#[test]
fn a_part_definition_reads_wrapped_labels_across_a_page_break() {
    let text = concat!(
        "13.3.4         Notes Master Part\n",
        "Content Type:      application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml\n",
        "\n\n\n110\n\u{c}                                    13. PresentationML\n\n\n",
        "Root             http://purl.oclc.org/ooxml/presentationml/main\n",
        "Namespace:\n",
        "Source           http://purl.oclc.org/ooxml/officeDocument/relationships/notesMaster\n",
        "Relationship:\n\n\n",
        "An instance of this part type contains information about the content and formatting of all notes pages.\n",
        "The root element for a part of this content type shall be notesMaster.\n",
        "11.3.10         Main Document Part\n",
        "Content           application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\n",
        "Type(s):          application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml\n",
        "Root              http://purl.oclc.org/ooxml/wordprocessingml/main\n",
        "Namespace:\n",
        "15.2.16         Thumbnail Part\n",
        "Content Type:    Any supported image type.\n",
    );
    let parts = part_definitions(text);
    assert_eq!(parts.len(), 3);
    assert_eq!(
        parts[0].content_types,
        ["application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"]
    );
    assert_eq!(
        parts[0].root_namespace.as_deref(),
        Some("http://purl.oclc.org/ooxml/presentationml/main")
    );
    assert_eq!(
        parts[0].source_relationship.as_deref(),
        Some("http://purl.oclc.org/ooxml/officeDocument/relationships/notesMaster")
    );
    assert_eq!(parts[0].root_element.as_deref(), Some("notesMaster"));
    assert_eq!(parts[1].content_types.len(), 2);
    assert_eq!(parts[1].source_relationship, None);
    assert_eq!(
        parts[2].content_type_text.as_deref(),
        Some("Any supported image type.")
    );
}

#[test]
fn a_definition_that_names_its_part_names_the_root_element_too() {
    let text = concat!(
        "11.3.9          Header Part\n",
        "Content Type:     application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml\n",
        "Root              http://purl.oclc.org/ooxml/wordprocessingml/main\n",
        "Namespace:\n",
        "Source            http://purl.oclc.org/ooxml/officeDocument/relationships/header\n",
        "Relationship:\n\n\n",
        "An instance of this part type contains the information about a header.\n",
        "The root element for a Header part shall be hdr.\n",
        "11.3.11         Numbering Definitions Part\n",
        "Content Type:     application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\n",
        "The root element for a Numbering Definition part shall be numbering, with each numbering\n",
        "definition being\n",
        "15.2.1          Additional Characteristics Part\n",
        "Content Type:     application/xml\n",
        "A package is permitted to contain zero or one Additional Characteristics parts.\n",
    );
    let roots: Vec<Option<String>> = part_definitions(text)
        .into_iter()
        .map(|part| part.root_element)
        .collect();
    assert_eq!(
        roots,
        [Some("hdr".to_owned()), Some("numbering".to_owned()), None]
    );
}

#[test]
fn a_transitional_part_names_its_part_1_section() {
    let text = "9.2.10          Main Document Part (Part 1, \u{a7}11.3.10)\nRoot              http://schemas.openxmlformats.org/wordprocessingml/2006/main\nNamespace:\nSource            http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\nRelationship:\n";
    let parts = transitional_parts(text);
    assert_eq!(parts[0].part_1_section, "11.3.10");
    assert_eq!(
        parts[0].root_namespace.as_deref(),
        Some("http://schemas.openxmlformats.org/wordprocessingml/2006/main")
    );
}

#[test]
fn a_wrapped_uri_is_joined_without_a_space_and_a_residue_after_it_is_dropped() {
    let text = concat!(
        "10.2.22         Volatile Dependencies Part (Part 1, §12.3.22)\n",
        "Root              http://schemas.openxmlformats.org/spreadsheetml/2006/main\n",
        "Namespace:\n",
        "Source            http://schemas.openxmlformats.org/officeDocument/2006/relationships/volatileDependencie\n",
        "Relationship:     s\n\n",
        "13.2.10         Core File Properties Part (Part 1, §15.2.12.1)\n",
        "Source            http://schemas.openxmlformats.org/officedocument/2006/relationships/metadata/core-\n",
        "Relationship:     properties\n\n",
    );
    let parts = transitional_parts(text);
    let relationships: Vec<_> = parts
        .iter()
        .map(|part| part.source_relationship.as_deref())
        .collect();
    assert_eq!(
        relationships[0],
        Some(
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/volatileDependencies"
        )
    );
    assert_eq!(
        relationships[1],
        Some(
            "http://schemas.openxmlformats.org/officedocument/2006/relationships/metadata/core-properties"
        )
    );
    let notes_slide = concat!(
        "13.3.5          Notes Slide Part\n",
        "Content Type:     application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml\n",
        "Root              http://purl.oclc.org/ooxml/presentationml/main ain\n",
        "Namespace:\n",
        "Source           http://purl.oclc.org/ooxml/officeDocument/relationships/notesSlide\n",
    );
    let definitions = part_definitions(notes_slide);
    assert_eq!(
        definitions[0].root_namespace.as_deref(),
        Some("http://purl.oclc.org/ooxml/presentationml/main")
    );
}

#[test]
fn a_prose_value_is_joined_with_spaces() {
    let text = concat!(
        "9.2.12          VML Drawing Part (Part 1, \u{a7}11.3.12)\n",
        "Root             not applicable\n",
        "Namespace:\n",
        "Source           http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing\n",
    );
    let parts = transitional_parts(text);
    assert_eq!(parts[0].root_namespace.as_deref(), Some("not applicable"));
}

#[test]
fn a_relationship_section_outside_the_part_definitions_states_its_type() {
    let text = concat!(
        "11.3.1          Alternative Format Import Part\n",
        "Source           http://purl.oclc.org/ooxml/officeDocument/relationships/aFChunk\n",
        "Relationship:\n\n",
        "11.4        Document Template\n",
        "Source           http://purl.oclc.org/ooxml/officeDocument/relationships/attachedTemplate\n",
        "Relationship:\n\n\n",
        "A document template can be represented by an instance of a WordprocessingML package.\n",
        "15.3       Hyperlinks\n",
        "Source           http://purl.oclc.org/ooxml/officeDocument/relationships/hyperlink\n",
        "Relationship:\n\n",
        "15.4       Custom Properties\n",
        "A section with no field.\n",
    );
    let sections: Vec<_> = relationship_sections(text)
        .into_iter()
        .map(|found| (found.section, found.title, found.source_relationship))
        .collect();
    assert_eq!(
        sections,
        [
            (
                "11.4".to_owned(),
                "Document Template".to_owned(),
                "http://purl.oclc.org/ooxml/officeDocument/relationships/attachedTemplate"
                    .to_owned()
            ),
            (
                "15.3".to_owned(),
                "Hyperlinks".to_owned(),
                "http://purl.oclc.org/ooxml/officeDocument/relationships/hyperlink".to_owned()
            ),
        ]
    );
}

#[test]
fn a_uri_split_after_a_slash_is_joined_to_the_next_word_of_its_line() {
    let text = concat!(
        "11.3      HTML Publish Location (Part 1, \u{a7}13.4)\n",
        "Source            http://schemas.openxmlformats.org/officeDocument/2006/relationships/ htmlPubSaveAs\n",
        "Relationship:\n\n",
        "11.4      Slide Synchronization Server Location (Part 1, \u{a7}13.5)\n",
        "Source            http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideUpdateUrl\n",
        "Relationship:\n",
    );
    let restated = transitional_relationships(text);
    assert_eq!(restated[0].part_1_section, "13.4");
    assert_eq!(
        restated[0].source_relationship.as_deref(),
        Some("http://schemas.openxmlformats.org/officeDocument/2006/relationships/htmlPubSaveAs")
    );
    assert_eq!(restated[1].part_1_section, "13.5");
}

#[test]
fn the_part_summary_joins_wrapped_cells_and_skips_page_furniture() {
    let text = concat!(
        "      16.5   Shared Summary ................. 164\n",
        "      Part      Root Element      Ref.\n",
        "      Elsewhere      other      \u{a7}1.1\n",
        "16.5     Shared Summary\n",
        "                          Part               Root Element             Ref.\n",
        "       Additional Characteristics        additionalCharacteri   \u{a7}22.7.2.1\n",
        "                                         stics\n",
        "       Audio                             Not applicable         n/a\n",
        "       Bibliography                      Sources                \u{a7}22.6.2.60\n",
        "       Custom XML Data Storage           datastoreItem          \u{a7}22.5.2.1\n",
        "       Properties\n",
        "       Digital Signature XML Signature   Signature              Defined in\n",
        "                                                                ECMA-376-2\n",
        "       Printer Settings                  Not applicable         n/a\n",
        "\n\n                                                                                          165\n",
        "\u{c}ECMA-376 Part 1\n\n\n",
        "                           Part       Root Element         Ref.\n",
        "       Thumbnail                  Not applicable     n/a\n",
        "        Video                     Not applicable     n/a\n",
        "End of informative text.\n",
        "Unrelated                         text                   here\n",
    );
    let rows: Vec<(String, Option<String>)> = part_summary(text)
        .into_iter()
        .map(|row| (row.part, row.root_element))
        .collect();
    let expected = [
        (
            "Additional Characteristics",
            Some("additionalCharacteristics"),
        ),
        ("Audio", None),
        ("Bibliography", Some("Sources")),
        ("Custom XML Data Storage Properties", Some("datastoreItem")),
        ("Digital Signature XML Signature", None),
        ("Printer Settings", None),
        ("Thumbnail", None),
        ("Video", None),
    ];
    assert_eq!(
        rows,
        expected.map(|(part, root)| (part.to_owned(), root.map(str::to_owned)))
    );
}

#[test]
fn the_preset_colours_are_read_from_their_section_across_a_page_break_and_a_wrapped_title() {
    let text = concat!(
        "20.1.10.48   ST_PresetColorVal (Preset Color Value) ........................ 2967\n",
        "20.1.10.47        ST_PresetCameraType (Preset Camera Type)\n",
        "aqua (Aqua Preset Color)                Specifies a color with RGB value (1,1,1)\n",
        "20.1.10.48        ST_PresetColorVal (Preset Color Value)\n",
        "This simple type represents a preset color value.\n",
        "                  Enumeration Value                                Description\n",
        "aliceBlue (Alice Blue Preset Color)          Specifies a color with RGB value (240,248,255)\n",
        "lightGoldenrodYellow (Light Goldenrod Yellow Preset   Specifies a color with RGB value (250,250,210)\n",
        "Color)\n",
        "\n\n                                                                          2968\n",
        "\u{c}                                20. DrawingML - Framework Reference Material\n",
        "black (Black Preset Color)                   Specifies a color with RGB value (0,0,0)\n",
        "broken (Broken Preset Color)                 Specifies a color with RGB value (0,256,0)\n",
        "20.1.10.49        ST_PresetLineDashVal (Preset Line Dash Value)\n",
        "white (White Preset Color)                   Specifies a color with RGB value (255,255,255)\n",
    );
    let expected = [
        ("aliceBlue", [240, 248, 255]),
        ("lightGoldenrodYellow", [250, 250, 210]),
        ("black", [0, 0, 0]),
    ];
    assert_eq!(
        preset_colors(text),
        expected.map(|(name, rgb)| (name.to_owned(), rgb))
    );
}

#[test]
fn the_preset_patterns_are_the_rows_of_their_section_across_a_page_break() {
    let text = concat!(
        "20.1.10.51   ST_PresetPatternVal (Preset Pattern Value) ................... 2983\n",
        "20.1.10.50        ST_PresetMaterialType (Preset Material Type)\n",
        "warmMatte (Warm Matte)                     The warmMatte material type has the following\n",
        "20.1.10.51        ST_PresetPatternVal (Preset Pattern Value)\n",
        "This simple type indicates a preset type of pattern fill. The description of each value contains an illustration of\n",
        "[Note: These presets correspond to members of the HatchStyle enumeration in the Microsoft .NET Framework.\n",
        "us/library/system.drawing.drawing2d.hatchstyle.aspx. end note]\n",
        "                  Enumeration Value                                               Description\n",
        "cross (Cross)\n",
        "\n\n                                                                          2983\n",
        "\u{c}ECMA-376 Part 1\n",
        "                    Enumeration Value   Description\n",
        "dashUpDiag (Dashed Upward DIagonal)\n",
        "\n",
        "pct10 (10%)\n",
        "[Note: The W3C XML Schema definition of this simple type’s content model (ST_PresetPatternVal) is located in\n",
        "20.1.10.52          ST_PresetShadowVal (Preset Shadow Type)\n",
        "shdw1 (Top Left Drop Shadow)\n",
    );
    assert_eq!(preset_patterns(text), ["cross", "dashUpDiag", "pct10"]);
}

#[test]
fn the_shading_patterns_are_the_rows_of_their_section_with_their_titles() {
    let text = concat!(
        " 17.18.78    ST_Shd (Shading Patterns)........................................ 1474\n",
        "17.18.78 ST_Shd (Shading Patterns)\n",
        "pattern color should be shown. Each of these possible masks is shown in the enumeration values below. In each\n",
        "fill attribute), and white has been used as the pattern color (the parent element’s color attribute). When the\n",
        "   <w:shd w:val=\"pct10\" …/>\n",
        "                  Enumeration Value                                                Description\n",
        "clear (No Pattern)                                           Specifies that the following mask shall be applied as\n",
        "                                                             the shading pattern:\n",
        "\n\n                                                                                                              1475\n",
        "\u{c}ECMA-376 Part 1\n",
        "pct12 (12.5% Fill Pattern)             Specifies that the following mask shall be applied as\n",
        "thinReverseDiagStripe (Thin Reverse Diagonal Stripe   Specifies that the following mask shall be applied as\n",
        "Pattern)                                              the shading pattern:\n",
        "[Note: The W3C XML Schema definition of this simple type’s content model (ST_Shd) is located in §A.1. end\n",
        "17.18.79 ST_ShortHexNumber (Four Digit Hexadecimal Value)\n",
        "solid (Solid)                         Specifies a value\n",
    );
    assert_eq!(
        shading_patterns(text),
        [
            ("clear", "No Pattern"),
            ("pct12", "12.5% Fill Pattern"),
            ("thinReverseDiagStripe", "Thin Reverse Diagonal Stripe"),
        ]
        .map(|(name, title)| (name.to_owned(), title.to_owned()))
    );
}

#[test]
fn the_cell_patterns_are_the_rows_of_their_section_across_a_page_break() {
    let text = concat!(
        "18.18.55   ST_PatternType (Pattern Type) ...................................... 2470\n",
        "18.18.54 ST_ParameterType (Parameter Type)\n",
        "cell (Parameter From Cell)                                    Get the parameter value from a cell on each refresh.\n",
        "18.18.55 ST_PatternType (Pattern Type)\n",
        "Indicates the style of fill pattern being used for a cell format.\n",
        "The examples below use yellow background and black foreground colors.\n",
        "                   Enumeration Value                                                  Description\n",
        "darkDown (Dark Down)                                          The fill style is 'dark down'.\n",
        "                                                              [Example:\n",
        "\n\n2470\n",
        "\u{c}                                                         18. SpreadsheetML Reference Material\n",
        "                                      end example]\n",
        "gray0625 (Gray 0.0625)                The fill style is grayscale of 0.0625 (1/16) value.\n",
        "solid (Solid)                                                The fill style is solid. When solid is specified, the\n",
        "                                                             foreground color (fgColor) is the only color rendered,\n",
        "[Note: The W3C XML Schema definition of this simple type’s content model (ST_PatternType) is located in §A.2.\n",
        "18.18.56 ST_PhoneticAlignment (Phonetic Alignment Types)\n",
        "center (Center Alignment)                                    Center alignment.\n",
    );
    assert_eq!(cell_patterns(text), ["darkDown", "gray0625", "solid"]);
}

fn paper(code: u32, width: (&str, PaperUnit), height: (&str, PaperUnit)) -> Paper {
    Paper {
        code,
        height: (height.0.to_owned(), height.1),
        width: (width.0.to_owned(), width.1),
    }
}

#[test]
fn the_paper_sizes_are_read_from_the_first_list_of_their_section_in_both_spellings() {
    let text = concat!(
        "18.3.1.63   pageSetup (Page Setup Settings)........................................ 1655\n",
        "18.3.1.62        pageMargins (Page Margins)\n",
        "                      0 = Before paper (1 in. by 1 in.)\n",
        "18.3.1.63         pageSetup (Page Setup Settings)\n",
        "paperSize (Paper      Paper size\n",
        "Size)                 1 = Letter paper (8.5 in. by 11 in.)\n",
        "                      9 = A4 paper (210 mm by 297 mm)\n",
        "                      37 = Monarch envelope (3.875 in. by 7.5 in.).\n",
        "\n\n                                                                          1658\n",
        "\u{c}                            18. SpreadsheetML Reference Material\n",
        "             70 = A6 (105 mm x 148 mm)\n",
        "             71 = Japanese Envelope Kaku #2\n",
        "             75 = Letter Rotated (11in x 8 1/2 11 in)\n",
        "             90 = (12 in x 11 in)\n",
        "             95 = PRC 32K(Big) (97 mm x 151 mm)\n",
        "                      10 - 10%\n",
        "18.3.1.64         pageSetup (Chart Sheet Page Setup)\n",
        "                      1 = Letter paper (8.5 in. by 11 in.)\n",
    );
    let inch = PaperUnit::Inch;
    let millimetre = PaperUnit::Millimetre;
    assert_eq!(
        paper_sizes(text),
        [
            paper(1, ("8.5", inch), ("11", inch)),
            paper(9, ("210", millimetre), ("297", millimetre)),
            paper(37, ("3.875", inch), ("7.5", inch)),
            paper(70, ("105", millimetre), ("148", millimetre)),
            paper(90, ("12", inch), ("11", inch)),
            paper(95, ("97", millimetre), ("151", millimetre)),
        ]
    );
}

#[test]
fn the_builtin_number_formats_are_the_list_for_all_languages_across_a_page_break() {
    let text = concat!(
        "18.8.30   numFmt (Number Format) .............................................. 1776\n",
        "All Languages\n",
        "         7            0.0\n",
        "18.8.30            numFmt (Number Format)\n",
        "This element specifies number format properties.\n",
        "All Languages\n",
        "\n",
        "              ID              formatCode\n",
        "         0            General\n",
        "         4            #,##0.00\n",
        "\n\n                                                                          1776\n",
        "\u{c}                            18. SpreadsheetML Reference Material\n",
        "             ID            formatCode\n",
        "        18         h:mm AM/PM\n",
        "        37         #,##0 ;(#,##0)\n",
        "        49         @\n",
        "\n",
        "\"General\" Format\n",
        "        50         yyyy\n",
        "18.8.31            numFmts (Number Formats)\n",
        "         0            General\n",
    );
    let expected = [
        (0, "General"),
        (4, "#,##0.00"),
        (18, "h:mm AM/PM"),
        (37, "#,##0 ;(#,##0)"),
        (49, "@"),
    ];
    assert_eq!(
        builtin_number_formats(text),
        expected.map(|(id, code)| (id, code.to_owned()))
    );
}

#[test]
fn each_language_id_of_the_tables_goes_to_the_locale_of_its_column() {
    let text = concat!(
        "18.8.30            numFmt (Number Format)\n",
        "        27    [$-409]m/d                           yyyy\n",
        "zh-tw and zh-cn\n",
        "        ID             zh-tw formatCode                   zh-cn formatCode\n",
        "        27    [$-404]e/m/d                         yyyy\"\u{5e74}\"m\"\u{6708}\"\n",
        "        30    m/d/yy                               m-d-yy\n",
        "ja-jp and ko-kr\n",
        "        ID             ja-jp formatCode                  ko-kr formatCode\n",
        "        28    [$-411]ggge\"\u{5e74}\"m\"\u{6708}\"            [$-412]mm-dd\n",
        "        29    [$-XYZ]g                              mm-dd\n",
        "18.8.31            numFmts (Number Formats)\n",
        "        ID             en-us formatCode\n",
        "        27    [$-409]m/d\n",
    );
    assert_eq!(
        language_ids(text),
        [
            (0x404, "zh-tw".to_owned()),
            (0x411, "ja-jp".to_owned()),
            (0x412, "ko-kr".to_owned()),
        ]
    );
}

#[test]
fn the_indexed_colours_are_the_lines_of_eight_digits_of_their_section() {
    let text = concat!(
        "18.8.27 indexedColors (Color Indexes) .......................................... 1772\n",
        "18.8.26        hyperlink (Hyperlink)\n",
        " indexed=\"9\"         00FFFFFF\n",
        "18.8.27        indexedColors (Color Indexes)\n",
        " Color Index         ARGB Value            [Example:\n",
        " indexed=\"0\"         00000000\n",
        "\n\n                                                                          1772\n",
        "\u{c}                            18. SpreadsheetML Reference Material\n",
        "(none)        (none)\n",
        "indexed=\"10\" 00FF0000\n",
        " indexed=\"63\" 00333333\n",
        " indexed=\"64\" System Foreground         n/a\n",
        " indexed=\"65\" 00ZZ0000\n",
        "18.8.28      mruColors (MRU Colors)\n",
        " indexed=\"1\"         00FFFFFF\n",
    );
    assert_eq!(
        indexed_colors(text),
        [(0, 0), (10, 0x00FF_0000), (63, 0x0033_3333)]
    );
}
