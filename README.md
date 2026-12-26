# officekit

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.1.1-7F6DF2.svg)](Cargo.toml)
[![Rust](https://img.shields.io/badge/rust-1.98%2B-orange.svg)](https://rustup.rs)
[![Made by Tixena Labs](https://img.shields.io/badge/made_by-Tixena_Labs-7F6DF2.svg)](https://tixenalabs.com/)

> Read, write, and validate Office Open XML documents (`.docx`, `.xlsx`, `.pptx`) in Rust.

Officekit reads, edits, writes, and validates Office Open XML files in either
conformance class of ECMA-376, Transitional or Strict. It ships as a library
(`officekit`) and a CLI (`officekit-cli`). The typed tree and the part modules
are generated from the ECMA-376 schemas and the extension schema data of the
[Open XML SDK](https://github.com/dotnet/Open-XML-SDK); the validator is
checked against SDK 3.5.1, which serves as its oracle.

## Status

Built and tested:

- the Open Packaging Conventions container: part names, content types,
  relationships, and the zip archive, parsed from an in-memory buffer;
- the generic element tree and the typed tree, one module per namespace, with
  transforms, visitors, and write-through;
- the Transitional and Strict readers and writers of every node;
- one module per part type, with its content type and its relationship type in
  both classes;
- the `.docx`, `.xlsx`, and `.pptx` file types, with their saves in either
  class and the operations over the typed tree;
- streaming a part and a package;
- the validator: schema, markup compatibility, package, and semantic checks
  against an Office version, 2010 to 365;
- the CLI: `parts`, `cat`, `validate`, `down`, `up`, `format`, `get`, and
  `save`. `get` reads a file of either class, and `get` and `save` write a Word,
  Excel or PowerPoint file in Transitional.

## Layout

```
crates/officekit               library: element trees, file types, the part modules, the Transitional class, the validator
crates/officekit-markdown      library: a Word file from markdown, and markdown from a Word file
crates/officekit-markup        library: the typed tree, one module per namespace, with readers, writers and hooks
crates/officekit-markup-base   library: the typed tree's runtime, and the namespaces its cycle depends on
crates/officekit-markup-core   library: the typed tree's namespaces that reference each other in a cycle
crates/officekit-strict        library: the Strict class: read and write of every node
crates/officekit-traversal     library: the typed tree's transforms, visitors and write-through
crates/officekit-xml           library: element tree, names, values, part reader and writer; the package, part names, content types, relationships, images
crates/officekit-cli           CLI binary
crates/xtask                   dev tooling (`cargo xtask <subcommand>`), never installed
```

## Modules

`officekit` is organized by what each part of a document is:

| Module | Covers | Holds |
|---|---|---|
| `docx`, `xlsx`, `pptx` | The three file types | A package with its main part, its class, and its kind; the saves in either class; the operations over the typed tree |
| `embedded` | A document stored in a part of another | A `.docx`, `.xlsx`, or `.pptx` inside a package |
| `compact` | Run compaction | The merge of neighbouring runs that render the same |
| `edit` | The editors | The outline of a Word document, a workbook or a presentation, search, reads as JSON or markdown, comments, and batches of edits kept only when they add no finding |
| `folder` | Expanded documents | A `.docx` as a folder of its parts, and back |
| `parts` | Part types | One generated module per part type of ECMA-376 Part 1 and of Microsoft's extensions: its content type, its relationship type in both classes' spelling, and the load and store of its root |
| `transitional` | The Transitional class (feature `transitional`) | The generated read and write of every node as Transitional, and the conversion of date cells |
| `validation` | The validator | Schema, markup compatibility, package and semantic checks, and their generated tables |

The crate `officekit-markdown` turns markdown into a Word document and back:
`from_markdown`, `from_markdown_text` and `save_markdown`, and the traits
`DocxMarkdown` and `OfficeFileMarkdown`, which add `from_arky`, `to_arky`,
`save_markdown` and `from_input` to officekit's `Docx` and `OfficeFile`.
Its `EditorMarkdown` is the Word editor's markdown converter: it writes markdown
into an existing document's own styles, lists and relationships, draws a
`mermaid` block through a `DiagramRenderer` the caller gives, and fetches a web
picture through a `PictureFetcher`. `WorkbookCells` and `PresentationText` are
the workbook editor's and the presentation editor's.

### What a paragraph looks like in a Word file

`Docx::style_sheet` reads the styles part, and `StyleSheet` applies the rule of
ECMA-376 Part 1, sections 17.7.1 to 17.7.3: the document defaults, the
paragraph style's chain, the character style's chain, then the node's own
properties. Table styles and numbering levels are not applied, and a theme font
stays a reference.

```rust
use officekit::docx::Docx;
use officekit_markup::wordprocessing::BlockContent;
use officekit_xml::packaging::package::OpenOptions;

let docx = Docx::from_bytes(bytes, OpenOptions::default())?;
let styles = docx.style_sheet()?;
let document = docx.main_document()?;
let Some(BlockContent::Paragraph(first)) = document.body.as_deref().and_then(|body| body.content.first()) else {
    return Ok(());
};
let paragraph = styles.paragraph(first.properties.as_deref());
// `paragraph.style` is `Some("Heading1")`, `paragraph.run_properties` holds the size the style
// gives over the document defaults, and `paragraph.properties` its spacing.
```

## Features

`officekit` has three features:

| Feature | Default | Enables |
|---|---|---|
| `transitional` | yes | The `transitional` module (ECMA-376 Part 1 with the migration features of Part 4): the generated read and write of every node of the typed tree as Transitional, and the conversion of date cells to number cells before a Transitional save |
| `strict` | no | The `officekit-strict` crate (ECMA-376 Part 1), an optional dependency: the generated read and write of every node as Strict, and the generated rules that rename, unpack, and refuse what Strict spells differently |
| `binary-format` | no | The `binary` module: officekit's binary form, a file's whole model as an rkyv archive, and back. It turns on rkyv and the archive of every type of the typed tree, the package and the part modules; without it none of that compiles |

`officekit-markdown` writes a Word document as markdown with its pictures in a
folder beside the file or inside the markdown as data URIs. Its feature
`binary-format` turns on officekit's binary form and arky's. Markdown to Word
and back changes five things, and nothing else:

- A code block loses its language and arguments.
- A wiki link `[[target|text]]` comes back as `[text](target)`.
- A loose list comes back tight, unless one of its items holds two paragraphs one after the other.
- A simple table, or a grid table with exactly one head row whose cells each hold one line, comes back as a pipe table.
- A paragraph comes back as one line.

Pictures also come back under the media folder (`report_media/image1.png`), and a WebP as a PNG.

```bash
cargo build -p officekit                                                 # transitional
cargo build -p officekit --no-default-features --features strict         # strict only
cargo build -p officekit --all-features                                  # both
cargo build -p officekit-markdown                                        # markdown
```

## Design rules

- **Every byte in or out of the operating system passes through
  [`os-shim`](https://github.com/tixena/os-shim).** Library functions that
  touch files take a `&S where S: os_shim::System + ?Sized`. The CLI hands in
  `RealSystem`; tests hand in `MemorySystem` and never touch disk. Those
  functions are async, because only the caller knows what its system's futures
  wait on. Synchronous code with one of those two systems runs them with
  `officekit_xml::ready::ready_now`.
- **The zip container is parsed from an in-memory buffer**, not a stream.
  Office files in the wild use data descriptors (the archive's central
  directory holds the sizes, the local headers do not), and a streaming reader
  fails on those. The bytes still arrive through `System::read`.
- **Part names are resolved without regard to ASCII case**, as ECMA-376 Part 2
  requires. `PartName` keeps the spelling it was given; `Package` files each
  part under the case-folded name.

## CLI

```bash
officekit parts report.docx                  # one part name per line
officekit parts deck.pptx --json             # {"file": ..., "parts": [...]}
officekit cat report.docx /word/document.xml # the bytes of one part on standard output
officekit validate report.docx               # one line per error
officekit validate book.xlsx --json --target 2016 --max-errors 50
officekit down --src docs/ --tgt parts/      # expand every .docx under docs/ into folders
officekit up --src parts/ --tgt out/         # zip the folders back into .docx files
officekit format --dir parts/                # re-indent the XML parts of the folders
officekit outline report.docx                # headings, tables, pictures, section breaks
officekit search report.docx "net 30"        # each match with its start and end
officekit read report.docx "/word/document.xml /w:document[1]/w:body[1]" -f markdown --limit 20
officekit comments report.docx --json        # comments with their replies
officekit edit report.docx batch.json -o out.docx
```

### Editing a document

`outline`, `search`, `read`, `comments` and `edit` open any Word document,
workbook or presentation, macro-enabled files and templates included, and one
that does not validate against Microsoft 365. The content type of the main part
says which of the three a file is; its name does not matter.

Every element has an address, its part and its path in the form `validate`
prints: `/word/document.xml /w:document[1]/w:body[1]/w:p[7]`. A position in text
is a run's address and an offset in its text, counted in characters, a tab or a
line break counting one. The cells of a workbook have a cell reference too, as
formulas write it: `Data!C5`, `'Q1 sales'!A1:D20`, or `Data!` for the whole
sheet. A slide has its number, from 1.

| Command | Word document | Workbook | Presentation |
|---|---|---|---|
| `outline` | Headings, tables, pictures and section breaks | Sheets, tables, defined names, charts and pivot tables | Slides, then sections |
| `search` | The text Word shows, in every story | The text Excel shows in the cells, and with `--formulas` the text of the formulas | The text of the shapes, the tables and the speaker notes |
| `comments` | Comments with their replies | `threaded` comments with their replies, and `note`s | `modern` comments with their replies, and `legacy` ones |

Each prints one line per entry, or JSON with `--json`. A line of a workbook or a
presentation has its columns separated by tabs, the cell reference or the slide
number first, and a line break or a tab inside a text written as a space.
Search does not read a Word document's deleted text and field codes, and it
marks a match in hidden text, a hidden sheet, row or column, or a hidden slide.

`read <FILE> [TARGET]` prints one JSON object with a part of the file, its
content in the JSON form or as markdown (`-f json|markdown`), paged with
`--offset` and `--limit`. The target has one of three forms:

| Target | File | Reads | `--offset` and `--limit` count |
|---|---|---|---|
| An address | Word document | The blocks (paragraphs and tables) of any element that holds them: the body, a cell, a header, a footnote or a comment | Blocks |
| An address | Workbook, presentation | The child elements of the element, as JSON only | Child elements |
| A cell reference, `'Q1 sales'!A1:D20` | Workbook | The cells: value, shown text, formula and style as JSON, or a table of the shown text as markdown | Rows |
| A slide number, `3` | Presentation | The shapes of the slide, and in markdown its speaker notes | |
| None | Presentation | Every slide | Slides |

The JSON form of an element is the element tree: each element's `name`, its
`namespaces`, its `attributes` and its `children`, a text node a string.

```bash
officekit outline book.xlsx
officekit search book.xlsx "B1*2" --formulas
officekit read book.xlsx "Data!A1:C20" -f markdown
officekit comments book.xlsx
officekit edit book.xlsx batch.json -o out.xlsx

officekit outline deck.pptx --json
officekit search deck.pptx "net 30"
officekit read deck.pptx 3 -f markdown       # one slide
officekit read deck.pptx --limit 5           # the first five slides
officekit comments deck.pptx
officekit edit deck.pptx batch.json --dry-run
```

`edit <FILE> <BATCH.json>` applies a JSON array of operations to a copy of the
file, validates the copy once, and writes it to `-o OUT` or over the file
only when it holds no finding the file did not already have. A batch that
changes a list of children that already has a finding, or gives one more
element a duplicated value, is refused unless it repairs it. Each operation
addresses the file as the ones before it left it. The file keeps its kind, and a
macro part its bytes.

```json
[
  {"op": "set_cells", "at": "Data!A1", "values": [["Total", 5, {"formula": "B1*2"}]]},
  {"op": "add_comment", "cell": "Data!C1", "kind": "note", "author": "Ana", "text": "Twice B1"}
]
```

These operations work on every kind of file. Content is `json`, an element or an
array, or in a Word document `markdown`:

| Operation | Fields |
|---|---|
| `insert_before`, `insert_after`, `replace` | `target`, and `json` or `markdown` |
| `delete` | `target` |
| `move` | `target`, `before` |

A Word document also takes:

| Operation | Fields |
|---|---|
| `replace_text` | `start`, `end` (`{"run": "<address>", "offset": n}`), `text` |
| `add_comment` | `start`, `end`, `author`, `initials`, `text` (markdown) |
| `reply_to_comment` | `parent` (a comment id), `author`, `initials`, `text` |
| `resolve_comment` | `id`, `resolved` (default `true`) |

A workbook also takes:

| Operation | Fields |
|---|---|
| `set_cells` | `at` (one cell), `values` (rows of strings, numbers, booleans, `null` to clear a cell, `{"formula": "SUM(B1:B3)"}` or `{"date": "2026-12-17"}`) |
| `set_markdown` | `at` (one cell), `markdown` |
| `clear_cells` | `range` |
| `insert_rows`, `insert_columns` | `sheet`, `before` (a row's number or a column's letters), `count` |
| `delete_rows`, `delete_columns` | `sheet`, `at` (a row's number or a column's letters), `count` |
| `add_sheet` | `name`, `after` (a sheet's name; first without it) |
| `rename_sheet` | `sheet`, `name` |
| `move_sheet` | `sheet`, `after` (a sheet's name; first without it) |
| `delete_sheet` | `sheet` |
| `add_comment` | `cell`, `kind` (`threaded` or `note`), `author`, `text` |
| `reply_comment` | `comment` (its id), `author`, `text` |
| `resolve_comment` | `comment`, `resolved` |
| `delete_comment` | `comment` (a thread's id, a reply's id or a note's name) |

A presentation also takes:

| Operation | Fields |
|---|---|
| `replace_text` | `start`, `end` (`{"run": "<address>", "offset": n}`), `text` |
| `set_text` | `shape` (an address), `markdown` |
| `set_notes` | `slide`, `markdown` |
| `add_slide` | `layout` (its name), `after` (a slide's number, 0 to be the first) |
| `duplicate_slide` | `slide`, `after` |
| `move_slide` | `slide`, `to` |
| `delete_slide` | `slide` |
| `add_picture` | `slide`, `picture` (a file, a data URI or a `mermaid` block), and optionally `at` (`[x, y]`) and `size` (`[cx, cy]`) in English Metric Units |
| `add_section` | `name`, `before` (the slide it starts at) |
| `rename_section` | `section` (its number), `name` |
| `move_section` | `section`, `after` (a section's number, 0 to be the first) |
| `delete_section` | `section` |
| `add_comment` | `slide`, `kind` (`modern` or `legacy`), `author`, `text`, and optionally `shape` (an address) for a modern one or `at` (`[x, y]`) for a legacy one |
| `reply_comment` | `comment` (its id), `author`, `text` |
| `resolve_comment` | `comment`, `resolved` |
| `delete_comment` | `comment` |

In a Word document, a deleted paragraph that ends a section is refused; a
bookmark or comment range with one end inside moves to the nearest kept
paragraph; a footnote, endnote or comment it references is deleted with it.
Markdown that replaces a paragraph refuses one that holds a note or comment
reference, a field, a content control, a drawing other than a picture, an
embedded object or a tracked change. A committed batch sets `w:updateFields`, so
Word offers to refresh the fields when it opens the document.

In a workbook, inserting or deleting rows or columns moves every reference to the
cells that move, and renaming a sheet renames it in every reference. A committed
batch recalculates the workbook. `NOW` and `TODAY` keep their stored values, and
Excel calculates them when it opens the workbook.

In a Word document or a presentation, a `mermaid` block becomes a picture, drawn
by the crate `merman`; a picture with a web address is refused, since the CLI
makes no network call. A relative picture path starts at the batch file's folder.

`edit` prints the changed addresses, or the findings and the operation that
refused the batch, as JSON. `--dry-run` writes nothing, and
`--fail-on-warnings` refuses a batch for a warning it adds, as for an error.
Exit status: `0` committed, `1` refused, `2` the command could not run.

`get -f binary` and `save` need the CLI's `binary-format` feature, on by default.
Built with `--no-default-features`, both exit 2 with an error that says so.

`validate` takes:

| Option | Meaning |
|---|---|
| `--target <2010\|2013\|2016\|2019\|2021\|365>` | The Office version to check against; default `365` |
| `--max-errors <N>` | Stop after N errors; `0` means no limit; default `1000` |
| `--json` | Output one JSON array of records |
| `--fail-on-warnings` | Fail on a warning as on an error |

A finding is an error, which ECMA-376 makes non-conformant, or a warning, which
it allows and the reader ignores, such as a reference to a style that does not
exist. A warning's line carries `warning` after its kind, and each JSON record
has a `severity`.

Exit status of `validate`: `0` when the file has no error and, with
`--fail-on-warnings`, no warning; `1` when it has one; `2` when the check
cannot run (the file cannot be read, for example); the reason goes to standard
error.

## Building

```bash
just check    # the gate for each change: fmt, then clippy, build and tests of the workspace with every feature on
just full     # the full gate: lint, build, test, audit
just all      # lint, build, test
just lint     # clippy (restriction + pedantic + nursery denied) on the workspace, then officekit in each feature build and officekit-markdown with all features; fmt check; rustfmt check of every tests.rs
just build
just test     # the workspace, then officekit and officekit-markdown with all features, then officekit with strict alone
just docs     # the docs of each library crate, as docs.rs builds them
just audit    # cargo audit
just bpublish # build the CLI for this machine's target and add it to the GitHub release of the version
```

`just all` never needs .NET or the generator's inputs.

## The generator and its inputs

`cargo xtask generate-schema` writes the typed tree into
`crates/officekit-markup-base/src`, `crates/officekit-markup-core/src` and
`crates/officekit-markup/src`, its traversals into
`crates/officekit-traversal/src`, the conformance classes into
`crates/officekit/src/transitional` and `crates/officekit-strict/src`, the
part modules into `crates/officekit/src/parts`, the validation tables into
`crates/officekit/src/validation/generated/`, the name table of
`officekit-xml` (`crates/officekit-xml/src/name/table.rs`), and the
relationship types of its `packaging` module
(`crates/officekit-xml/src/packaging/relationship_type.rs`).
Those files are generated and are never edited by hand; change the generator
in `crates/xtask` and run it again.
The generator's hand-written inputs live in `crates/xtask/data/`.

Its downloaded inputs go to `inputs/`, which is git-ignored:

```bash
just inputs            # download ECMA-376 5th edition, the SDK's data/ folder, the Open Specifications schemas
just semantic-inputs   # read SDK 3.5.1's semantic constraints by reflection (needs .NET 10)
cargo xtask generate-schema
```

## Parity with SDK 3.5.1

```bash
just parity DIR
```

validates every `.docx`, `.xlsx`, and `.pptx` in `DIR` with SDK 3.5.1 and with
`officekit validate` for each Office version, and prints every error the SDK
reports that officekit lacks, with a count per kind. It needs .NET 10 and
NuGet, and it is not part of `just all`. `just oracle FOLDER` prints the SDK's
errors for a folder as JSON.

## License

MIT, Copyright (c) 2026 Tixena. See [LICENSE](LICENSE).
