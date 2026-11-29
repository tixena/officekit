use alloc::collections::BTreeSet;

use super::{Headings, Instruction, Levels, Omitted, PageRef, Seq, Switch, Tc, Toc, TocSwitch};

/// The instruction `text`, which names a field type.
fn parse(text: &str) -> Instruction {
    Instruction::parse(text).unwrap()
}

/// The switch `letters` with `argument`.
fn switch(letters: &str, argument: Option<&str>) -> Switch {
    Switch {
        argument: argument.map(ToOwned::to_owned),
        letters: letters.to_owned(),
    }
}

/// The `TOC` field `text` states, its `\t` read with a comma.
fn toc(text: &str) -> Toc {
    Toc::read(&parse(text), ',').unwrap()
}

/// A `TOC` field with no switch.
fn toc_of_nothing() -> Toc {
    Toc {
        bookmark: None,
        captions_without_labels: None,
        entries_of: None,
        entry_levels: None,
        headings: None,
        no_page_numbers: None,
        prefix_sequence: None,
        separator: None,
        sequence: None,
        sequence_separator: None,
        styles: Vec::new(),
        switches: BTreeSet::new(),
    }
}

#[test]
fn the_standards_toc_example_gives_its_values() {
    let parsed = parse(
        r#"TOC \o "3-3" \h \z \t "Heading 1,1,Heading 2,2,Appendix 1,1,Appendix 2,2,Unnumbered Heading,1""#,
    );
    let read = Toc::read(&parsed, ',').unwrap();
    assert_eq!(read.headings, Some(Headings::Range(Levels::new(3, 3))));
    assert!(read.has(TocSwitch::Hyperlinks) && read.has(TocSwitch::HiddenInWebView));
    assert!(!read.has(TocSwitch::OutlineLevels));
    assert_eq!(read.styles.len(), 5);
    assert_eq!(read.styles.first(), Some(&("Heading 1".to_owned(), 1)));
    let mut expected = toc_of_nothing();
    expected.headings = Some(Headings::Range(Levels::new(3, 3)));
    expected.switches = BTreeSet::from([TocSwitch::HiddenInWebView, TocSwitch::Hyperlinks]);
    expected.styles = vec![
        ("Heading 1".to_owned(), 1),
        ("Heading 2".to_owned(), 2),
        ("Appendix 1".to_owned(), 1),
        ("Appendix 2".to_owned(), 2),
        ("Unnumbered Heading".to_owned(), 1),
    ];
    assert_eq!(read, expected);
}

#[test]
fn a_toc_with_no_switch_states_nothing() {
    let parsed = parse("TOC");
    assert_eq!(parsed.name, "TOC");
    assert!(parsed.arguments.is_empty() && parsed.switches.is_empty());
    assert_eq!(toc("TOC"), toc_of_nothing());
}

#[test]
fn every_switch_of_toc_is_read() {
    let read = toc(
        r#" TOC \a Figure \b Part \c Table \d ":" \f i \h \l "2-4" \n "1-1" \o "1-3" \p " " \s Chapter \t "Title,1" \u \w \x \z "#,
    );
    let expected = Toc {
        bookmark: Some("Part".to_owned()),
        captions_without_labels: Some("Figure".to_owned()),
        entries_of: Some("i".to_owned()),
        entry_levels: Some(Levels::new(2, 4)),
        headings: Some(Headings::Range(Levels::new(1, 3))),
        no_page_numbers: Some(Omitted::Range(Levels::new(1, 1))),
        prefix_sequence: Some("Chapter".to_owned()),
        separator: Some(" ".to_owned()),
        sequence: Some("Table".to_owned()),
        sequence_separator: Some(":".to_owned()),
        styles: vec![("Title".to_owned(), 1)],
        switches: BTreeSet::from([
            TocSwitch::HiddenInWebView,
            TocSwitch::Hyperlinks,
            TocSwitch::KeepsNewlines,
            TocSwitch::KeepsTabs,
            TocSwitch::OutlineLevels,
        ]),
    };
    assert_eq!(read, expected);
}

#[test]
fn a_range_is_read_or_left_to_the_document() {
    assert_eq!(
        toc(r#"TOC \o "1-3""#).headings,
        Some(Headings::Range(Levels::new(1, 3)))
    );
    assert_eq!(
        toc(r"TOC \o 2-2").headings,
        Some(Headings::Range(Levels::new(2, 2)))
    );
    assert_eq!(toc(r"TOC \o").headings, Some(Headings::Used));
    assert_eq!(toc(r"TOC \o \h").headings, Some(Headings::Used));
    assert_eq!(toc(r#"TOC \o "3-1""#).headings, Some(Headings::Used));
    assert_eq!(toc(r#"TOC \o "x""#).headings, Some(Headings::Used));
    assert_eq!(toc(r#"TOC \l "1-3""#).entry_levels, Some(Levels::new(1, 3)));
    assert_eq!(toc(r#"TOC \l "2""#).entry_levels, None);
}

#[test]
fn no_page_numbers_is_every_level_or_a_range() {
    assert_eq!(toc(r"TOC \n").no_page_numbers, Some(Omitted::All));
    assert_eq!(
        toc(r"TOC \n 2-3").no_page_numbers,
        Some(Omitted::Range(Levels::new(2, 3)))
    );
    assert_eq!(toc(r"TOC \n \h").no_page_numbers, Some(Omitted::All));
}

#[test]
fn a_quoted_separator_keeps_its_spaces() {
    assert_eq!(toc(r#"TOC \p " - ""#).separator, Some(" - ".to_owned()));
}

#[test]
fn an_escaped_quote_and_backslash_are_text() {
    let read = Tc::read(&parse(r#"TC "a \"b\" c""#)).unwrap();
    assert_eq!(read.text, r#"a "b" c"#);
    assert_eq!(
        parse(r#"INCLUDETEXT "E:\\ReadMe.txt""#).arguments,
        vec![r"E:\ReadMe.txt".to_owned()]
    );
    assert_eq!(
        parse(r#"QUOTE a\"b\\c"#).arguments,
        vec![r#"a"b\c"#.to_owned()]
    );
    assert_eq!(parse(r#"QUOTE "a\b""#).arguments, vec![r"a\b".to_owned()]);
}

#[test]
fn names_and_switch_letters_are_case_insensitive() {
    assert_eq!(parse(r#"toc \O "1-2" \H"#), parse(r#"TOC \o "1-2" \h"#));
    assert_eq!(toc(r#"toc \O "1-2" \H"#), toc(r#"TOC \o "1-2" \h"#));
    assert_eq!(parse("pAgE").name, "PAGE");
}

#[test]
fn a_switch_takes_the_token_after_it_and_a_reader_gives_it_back() {
    let parsed = parse(r"PAGEREF \h Mark");
    assert_eq!(parsed.arguments, Vec::<String>::new());
    assert_eq!(parsed.switches, vec![switch("h", Some("Mark"))]);
    let read = PageRef::read(&parsed).unwrap();
    assert_eq!(read.bookmark, "Mark");
    assert!(read.hyperlink && !read.relative);
}

#[test]
fn tc_reads_its_text_level_list_and_page_number() {
    let entering = Tc::read(&parse(r#"TC "Entering Data" \l 4"#)).unwrap();
    assert_eq!(
        entering,
        Tc {
            entries_of: None,
            level: 4,
            no_page_number: false,
            text: "Entering Data".to_owned(),
        }
    );
    let listed = Tc::read(&parse(r#"TC "X" \f i \n"#)).unwrap();
    assert_eq!(
        listed,
        Tc {
            entries_of: Some("i".to_owned()),
            level: 1,
            no_page_number: true,
            text: "X".to_owned(),
        }
    );
    let given_back = Tc::read(&parse(r#"TC \n "Y" \l x"#)).unwrap();
    assert_eq!(given_back.text, "Y");
    assert_eq!(given_back.level, 1);
    assert!(given_back.no_page_number);
    assert_eq!(Tc::read(&parse(r"TC \l 2")), None);
}

#[test]
fn pageref_reads_its_bookmark_and_position() {
    let read = PageRef::read(&parse(r"PAGEREF Worldpop1990 \p")).unwrap();
    assert_eq!(
        read,
        PageRef {
            bookmark: "Worldpop1990".to_owned(),
            hyperlink: false,
            relative: true,
        }
    );
    let formatted = PageRef::read(&parse(r"PAGEREF _Toc1 \h \* MERGEFORMAT")).unwrap();
    assert_eq!(formatted.bookmark, "_Toc1");
    assert!(formatted.hyperlink);
    assert_eq!(PageRef::read(&parse(r"PAGEREF \h")), None);
}

#[test]
fn another_list_separator_splits_the_styles() {
    let parsed = parse(r#"TOC \t "Appendix;1""#);
    assert_eq!(
        Toc::read(&parsed, ';').unwrap().styles,
        vec![("Appendix".to_owned(), 1)]
    );
    assert_eq!(Toc::read(&parsed, ',').unwrap().styles, Vec::new());
    assert_eq!(
        Toc::read(&parse(r#"TOC \t "A,1,B,2""#), None)
            .unwrap()
            .styles,
        vec![("A".to_owned(), 1), ("B".to_owned(), 2)]
    );
    assert_eq!(
        toc(r#"TOC \t "A, 1, B,x, C,3,D""#).styles,
        vec![("A".to_owned(), 1), ("C".to_owned(), 3)]
    );
}

#[test]
fn broken_text_reads_as_far_as_it_goes() {
    assert_eq!(
        parse(r#"TC "open \l 2"#).arguments,
        vec![r"open \l 2".to_owned()]
    );
    assert_eq!(parse(r#"TC "open\"#).arguments, vec!["open".to_owned()]);
    let ended = parse(r"TOC \h \");
    assert_eq!(ended.switches, vec![switch("h", None)]);
    assert_eq!(parse(r"PAGE \ x").arguments, vec!["x".to_owned()]);
    assert_eq!(Instruction::parse(""), None);
    assert_eq!(Instruction::parse(" \t\r\n "), None);
    assert_eq!(Instruction::parse(r"\h"), None);
    assert_eq!(Instruction::parse(r#""TOC""#), None);
    assert_eq!(Instruction::parse("_Ref1 \\h"), None);
    assert_eq!(Instruction::parse(r"\"), None);
    assert_eq!(Instruction::parse(r#"""#), None);
}

#[test]
fn formatting_switches_keep_their_argument() {
    let parsed = parse(r#"DATE \@ "dddd, MMMM dd, yyyy" \h"#);
    assert_eq!(
        parsed.switches,
        vec![switch("@", Some("dddd, MMMM dd, yyyy")), switch("h", None)]
    );
    assert_eq!(
        parse(r"PAGE\*Arabic\#0").switches,
        vec![switch("*", Some("Arabic")), switch("#", Some("0"))]
    );
    assert_eq!(
        parse(r"PAGE \* MERGEFORMAT").switches,
        vec![switch("*", Some("MERGEFORMAT"))]
    );
}

#[test]
fn tokens_need_no_white_space_between_them() {
    let parsed = parse(r#"TOC\o"1-3"\h\z"#);
    assert_eq!(
        parsed.switches,
        vec![
            switch("o", Some("1-3")),
            switch("h", None),
            switch("z", None)
        ]
    );
    assert_eq!(parse("HYPERLINK\"a b\"").arguments, vec!["a b".to_owned()]);
    assert_eq!(parse(r"REF Mark\h").arguments, vec!["Mark".to_owned()]);
}

#[test]
fn a_switch_has_at_most_two_letters() {
    assert_eq!(parse(r"X \ab").switches, vec![switch("ab", None)]);
    assert_eq!(parse(r"X \AbC").switches, vec![switch("ab", Some("C"))]);
}

#[test]
fn a_formula_is_named_by_its_equals_sign() {
    let parsed = parse("=2+3");
    assert_eq!(parsed.name, "=");
    assert_eq!(parsed.arguments, vec!["2+3".to_owned()]);
    assert_eq!(
        parse("= SUM(ABOVE)").arguments,
        vec!["SUM(ABOVE)".to_owned()]
    );
}

#[test]
fn seq_reads_its_identifier_and_switches() {
    let plain = Seq::read(&parse("SEQ Figure")).unwrap();
    assert_eq!(
        plain,
        Seq {
            bookmark: None,
            hidden: false,
            identifier: "Figure".to_owned(),
            next: false,
            repeats: false,
            reset_at_heading: None,
            reset_to: None,
        }
    );
    assert_eq!(
        Seq::read(&parse(r"SEQ Figure \r 1")).unwrap().reset_to,
        Some(1)
    );
    assert_eq!(
        Seq::read(&parse(r"SEQ Figure \r x")).unwrap().reset_to,
        None
    );
    assert_eq!(
        Seq::read(&parse(r"SEQ Table \s 2"))
            .unwrap()
            .reset_at_heading,
        Some(2)
    );
    assert!(Seq::read(&parse(r"SEQ Figure \c")).unwrap().repeats);
    assert!(Seq::read(&parse(r"SEQ Figure \n")).unwrap().next);
    let hidden = Seq::read(&parse(r"SEQ \h Figure \* roman")).unwrap();
    assert!(hidden.hidden);
    assert_eq!(hidden.identifier, "Figure");
    assert_eq!(hidden.bookmark, None);
    let marked = Seq::read(&parse(r"SEQ Figure Mark \h")).unwrap();
    assert_eq!(marked.identifier, "Figure");
    assert_eq!(marked.bookmark, Some("Mark".to_owned()));
    assert_eq!(Seq::read(&parse(r"SEQ \c")), None);
}

#[test]
fn a_reader_reads_only_its_own_field() {
    let pageref = parse("PAGEREF Mark");
    assert_eq!(Toc::read(&pageref, None), None);
    assert_eq!(Tc::read(&pageref), None);
    assert_eq!(Seq::read(&pageref), None);
    assert_eq!(PageRef::read(&parse("TOC")), None);
}
