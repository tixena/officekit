use officekit_markdown::DiagramRenderer as _;
use std::io;

use officekit_xml::element::Element;
use officekit_xml::name::Namespace;
use officekit_xml::parse::parse;
use officekit_xml::ready::ready_now;

use super::Mermaid;

const SOURCES: [(&str, &str); 7] = [
    (
        "class",
        "classDiagram\n  class Animal {\n    +name\n  }\n  Animal <|-- Dog",
    ),
    ("er", "erDiagram\n  CUSTOMER ||--o{ ORDER : places"),
    (
        "flowchart",
        "flowchart LR\n  A[Draft] --> B{Approved?}\n  B -- yes --> C[Signed]\n  B -- no --> A",
    ),
    (
        "gantt",
        "gantt\n  dateFormat YYYY-MM-DD\n  section Work\n  Task one :a1, 2024-01-01, 5d",
    ),
    ("pie", "pie title Pets\n  \"Dogs\" : 5\n  \"Cats\" : 3"),
    ("sequence", "sequenceDiagram\n  Alice->>Bob: Hello"),
    ("state", "stateDiagram-v2\n  [*] --> Still\n  Still --> [*]"),
];

fn drawn(source: &str) -> String {
    let renderer = Mermaid::new().unwrap();
    let bytes = ready_now(async {
        renderer
            .render("mermaid", source)
            .await
            .map_err(|error| io::Error::other(error.to_string()))
    })
    .unwrap();
    String::from_utf8(bytes).unwrap()
}

fn no_filter(element: &Element) -> bool {
    &*element.name.local != "filter"
        && element
            .attributes
            .iter()
            .all(|attribute| &*attribute.name.local != "filter")
        && element.child_elements().all(no_filter)
}

fn assert_for_word(label: &str, text: &str) {
    let root = parse(text.as_bytes()).unwrap().root;
    assert!(no_filter(&root), "{label}: {text}");
    assert!(
        root.child_elements().next().is_some_and(|first| {
            &*first.name.local == "rect"
                && first.attribute(&Namespace::None, "fill") == Some("#ffffff")
        }),
        "{label}: {text}"
    );
}

#[test]
fn a_mermaid_picture_has_no_filter_and_a_white_background() {
    let text = drawn("flowchart LR\n  A[Draft] --> B{Approved?}");
    assert!(!text.contains("filter"), "{text}");
    assert!(text.contains(r##"fill="#ffffff""##), "{text}");
    assert_for_word("flowchart", &text);
}

#[test]
fn every_diagram_kind_is_clean_for_word() {
    for (label, source) in SOURCES {
        assert_for_word(label, &drawn(source));
    }
}

#[test]
fn the_background_covers_the_view_box() {
    let text = drawn("sequenceDiagram\n  Alice->>Bob: Hello");
    let root = parse(text.as_bytes()).unwrap().root;
    let view_box = root.attribute(&Namespace::None, "viewBox").unwrap();
    let rect = root.child_elements().next().unwrap();
    let numbers = |value: &str| -> Vec<f64> {
        value
            .split_whitespace()
            .map(|part| part.parse().unwrap())
            .collect()
    };
    let attribute = |name: &str| {
        rect.attribute(&Namespace::None, name)
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    assert_eq!(
        numbers(view_box),
        vec![
            attribute("x"),
            attribute("y"),
            attribute("width"),
            attribute("height")
        ]
    );
}
