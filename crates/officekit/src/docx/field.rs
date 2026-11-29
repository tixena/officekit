//! A field's instruction as values: its type, its arguments and its switches (ECMA-376 Part 1,
//! section 17.16.1), and the switches of the fields a layout rebuilds (section 17.16.5).
//!
//! Nothing here evaluates a field, finds a heading or numbers a page: a reader gives what the
//! instruction states, and a default that depends on the document is stated, not applied.

#[cfg(test)]
mod tests;

use alloc::collections::BTreeSet;
use core::str::{Chars, FromStr};

/// The letters of the formatting switches `\*`, `\#` and `\@` (sections 17.16.4.1 to 17.16.4.3).
const FORMATTING: [char; 3] = ['*', '#', '@'];

/// The list separator a caller that gives none reads `\t` of `TOC` with.
const LIST_SEPARATOR: char = ',';

/// The on/off switches of `TOC`, each with its letter.
const TOC_SWITCHES: [(&str, TocSwitch); 5] = [
    ("h", TocSwitch::Hyperlinks),
    ("u", TocSwitch::OutlineLevels),
    ("w", TocSwitch::KeepsTabs),
    ("x", TocSwitch::KeepsNewlines),
    ("z", TocSwitch::HiddenInWebView),
];

/// Which heading levels a `TOC` field lists, by its switch `\o`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Headings {
    /// The headings of the levels of a range.
    Range(Levels),
    /// "If no heading range is specified, all heading levels used in the document are listed":
    /// which levels those are is the caller's to find.
    Used,
}

/// A field instruction as section 17.16.1 writes it: `field = field-type, [switches]`.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Instruction {
    /// The text tokens that are neither the field type nor a switch's argument, in order.
    pub arguments: Vec<String>,
    /// The field type name, in upper case.
    pub name: String,
    /// The switches, in order.
    pub switches: Vec<Switch>,
}

impl Instruction {
    /// The argument of the first switch whose letters are `letters`.
    fn argument(&self, letters: &str) -> Option<&str> {
        let switch = self.switch(letters)?;
        switch.argument.as_deref()
    }

    /// The field's arguments: the instruction's own, then the argument each switch of `bare`,
    /// the switches that take none, was given, in order.
    fn field_arguments(&self, bare: &[&str]) -> Vec<&str> {
        self.arguments
            .iter()
            .map(String::as_str)
            .chain(
                self.switches
                    .iter()
                    .filter(|switch| bare.contains(&switch.letters.as_str()))
                    .filter_map(|switch| switch.argument.as_deref()),
            )
            .collect()
    }

    /// Whether a switch's letters are `letters`.
    fn has(&self, letters: &str) -> bool {
        self.switch(letters).is_some()
    }

    /// The instruction `text` by the grammar of section 17.16.1, or `None` when it names no
    /// field type.
    ///
    /// The field type is the first token: "The names of fields are alphabetic tokens", or `=`,
    /// the type of a formula. "Field-type names are case-insensitive": `name` is in upper case.
    ///
    /// A switch is `"\", character, [character], [field-argument]`, where "no whitespace is
    /// permitted after the backslash", and it takes both characters when both are there. "The
    /// characters immediately following the "`\`" in field-specific-switch are case-insensitive":
    /// `letters` is in lower case, without the backslash. A formatting switch (sections 17.16.4.1
    /// to 17.16.4.3) has the one letter `*`, `#` or `@` and its argument, whose meaning is not
    /// read here.
    ///
    /// "If the text in a field-argument or switch-argument contains white space, the delimiting
    /// double-quote characters shall be present; otherwise, they are optional. To include a
    /// double-quote character in text, it shall be preceded with a backslash", and a backslash
    /// is preceded with another backslash.
    ///
    /// Whether a switch takes an argument is a property of the field, not of the grammar: `\h`
    /// of `TOC` takes none, `\o` may take one. So a switch is given the token after it when that
    /// token is not itself a switch, and each field's reader gives that argument back to the
    /// field's arguments when its switch takes none.
    ///
    /// Broken text never panics: an open quote takes the rest of the text, and a backslash
    /// followed by white space or by nothing is dropped.
    #[must_use = "this only returns the value"]
    pub fn parse(text: &str) -> Option<Self> {
        let mut tokens = Tokens {
            chars: text.chars(),
        }
        .peekable();
        let (name, first) = match tokens.next()? {
            Token::Text(token) => field_type(&token)?,
            Token::Quoted(_) | Token::Switch(_) => return None,
        };
        let mut arguments: Vec<String> = first.into_iter().collect();
        let mut switches = Vec::new();
        while let Some(token) = tokens.next() {
            match token {
                Token::Quoted(argument) | Token::Text(argument) => arguments.push(argument),
                Token::Switch(mut switch) => {
                    if switch.argument.is_none() {
                        switch.argument = tokens
                            .next_if(|after| !matches!(*after, Token::Switch(_)))
                            .and_then(Token::text);
                    }
                    switches.push(switch);
                }
            }
        }
        Some(Self {
            arguments,
            name,
            switches,
        })
    }

    /// The first switch whose letters are `letters`.
    fn switch(&self, letters: &str) -> Option<&Switch> {
        self.switches
            .iter()
            .find(|switch| switch.letters == letters)
    }
}

/// A range of levels, "having the form startLevel-endLevel, where startLevel and endLevel are
/// integers, and startLevel has a value equal-to or less-than endLevel" (section 17.16.5.68).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Levels {
    /// The first level of the range.
    pub first: u32,
    /// The last level of the range, included.
    pub last: u32,
}

impl Levels {
    /// The levels from `first` to `last`.
    #[must_use = "this only builds the value"]
    pub const fn new(first: u32, last: u32) -> Self {
        Self { first, last }
    }

    /// The range `text` states, or `None` when it does not have the range's form.
    fn read(text: &str) -> Option<Self> {
        let (start, end) = text.split_once('-')?;
        let first = whole(start)?;
        let last = whole(end)?;
        (first <= last).then_some(Self { first, last })
    }
}

/// The levels a `TOC` field leaves without a page number, by its switch `\n`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Omitted {
    /// "Page numbers are omitted from all levels unless a range of entry levels is specified".
    All,
    /// The levels of a range.
    Range(Levels),
}

/// A `PAGEREF` field (section 17.16.5.45): "the number of the page containing the bookmark
/// specified by text in field-argument for a cross-reference."
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct PageRef {
    /// The bookmark the page number is of.
    pub bookmark: String,
    /// `\h`: "Creates a hyperlink to the bookmarked paragraph."
    pub hyperlink: bool,
    /// `\p`: "Causes the field to display its position relative to the source bookmark."
    pub relative: bool,
}

impl PageRef {
    /// The `PAGEREF` field `instruction` states, or `None` when its name is not `PAGEREF` or it
    /// names no bookmark.
    #[must_use = "this only returns the value"]
    pub fn read(instruction: &Instruction) -> Option<Self> {
        if instruction.name != "PAGEREF" {
            return None;
        }
        let bookmark = (*instruction.field_arguments(&["h", "p"]).first()?).to_owned();
        Some(Self {
            bookmark,
            hyperlink: instruction.has("h"),
            relative: instruction.has("p"),
        })
    }
}

/// A `SEQ` field (section 17.16.5.56), which "sequentially numbers chapters, tables, figures,
/// and other user-defined lists of items in a document."
///
/// "If no numeric-formatting-switch is present, `\* Arabic` is used": the formatting switches
/// are the instruction's.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Seq {
    /// The second argument: "text in field-argument specifies a bookmark name that refers to an
    /// item elsewhere in the document rather than in the current location."
    pub bookmark: Option<String>,
    /// `\h`: "Hides the field result unless a general-formatting-switch is also present."
    pub hidden: bool,
    /// "identifier is the name assigned to the series of items that are to be numbered", as the
    /// instruction writes it.
    pub identifier: String,
    /// `\n`: "Inserts the next sequence number for the specified item. This is the default."
    pub next: bool,
    /// `\c`: "Repeats the closest preceding sequence number."
    pub repeats: bool,
    /// `\s`: "Resets the sequence number to the built-in (integer) heading level specified by text
    /// in this switch's field-argument"; `None` also when the text is not a whole number.
    pub reset_at_heading: Option<u32>,
    /// `\r`: "Resets the sequence number to the integer number specified by text in this switch's
    /// field-argument"; `None` also when the text is not an integer.
    pub reset_to: Option<i64>,
}

impl Seq {
    /// The `SEQ` field `instruction` states, or `None` when its name is not `SEQ` or it names no
    /// sequence.
    #[must_use = "this only returns the value"]
    pub fn read(instruction: &Instruction) -> Option<Self> {
        if instruction.name != "SEQ" {
            return None;
        }
        let arguments = instruction.field_arguments(&["c", "h", "n"]);
        let identifier = (*arguments.first()?).to_owned();
        Some(Self {
            bookmark: arguments.get(1).map(|&bookmark| bookmark.to_owned()),
            hidden: instruction.has("h"),
            identifier,
            next: instruction.has("n"),
            repeats: instruction.has("c"),
            reset_at_heading: instruction.argument("s").and_then(whole),
            reset_to: instruction.argument("r").and_then(whole),
        })
    }
}

/// One switch of an instruction: a field-specific switch or a formatting switch.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Switch {
    /// The text after it, when it is not a switch.
    pub argument: Option<String>,
    /// The characters after its backslash, in lower case.
    pub letters: String,
}

/// A `TC` field (section 17.16.5.63), which "defines the text and page number for a table of
/// contents (including a table of figures) entry".
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Tc {
    /// `\f`: "The type of items collected in a particular contents list." "If no list type is
    /// specified, the entry is listed in a table of contents."
    pub entries_of: Option<String>,
    /// `\l`: "The level of the TC entry." "If no level is specified, level 1 is assumed", nor when
    /// the text is not a whole number.
    pub level: u32,
    /// `\n`: "Omits the page number for the entry."
    pub no_page_number: bool,
    /// "The text of the entry is text in field-argument."
    pub text: String,
}

impl Tc {
    /// The `TC` field `instruction` states, or `None` when its name is not `TC` or it has no
    /// text.
    #[must_use = "this only returns the value"]
    pub fn read(instruction: &Instruction) -> Option<Self> {
        if instruction.name != "TC" {
            return None;
        }
        let text = (*instruction.field_arguments(&["n"]).first()?).to_owned();
        Some(Self {
            entries_of: instruction.argument("f").map(ToOwned::to_owned),
            level: instruction.argument("l").and_then(whole).unwrap_or(1),
            no_page_number: instruction.has("n"),
            text,
        })
    }
}

/// A `TOC` field (section 17.16.5.68), which "builds a table of contents (which can also be a
/// table of figures) using the entries specified by TC fields, their heading levels, and
/// specified styles".
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Toc {
    /// `\b`: "Includes entries only from the portion of the document marked by the bookmark named
    /// by text in this switch's field-argument."
    pub bookmark: Option<String>,
    /// `\a`: "Includes captioned items, but omits caption labels and numbers. The identifier
    /// designated by text in this switch's field-argument corresponds to the caption label."
    pub captions_without_labels: Option<String>,
    /// `\f`: "Includes only those TC fields whose identifier exactly matches the text in this
    /// switch's field-argument (which is typically a letter)."
    pub entries_of: Option<String>,
    /// `\l`: "Includes TC fields that assign entries to one of the levels specified by text in
    /// this switch's field-argument as a range"; "TC fields that assign entries to lower levels
    /// are skipped." `None` also when the text is not a range.
    pub entry_levels: Option<Levels>,
    /// `\o`: "Uses paragraphs formatted with all or the specified range of built-in heading
    /// styles", "where each integer corresponds to the style with a style ID of `HeadingX`".
    pub headings: Option<Headings>,
    /// `\n`: "Without field-argument, omits page numbers from the table of contents. Page numbers
    /// are omitted from all levels unless a range of entry levels is specified by text in this
    /// switch's field-argument."
    pub no_page_numbers: Option<Omitted>,
    /// `\s`: "For entries numbered with a SEQ field, adds a prefix to the page number." "text in
    /// this switch's field-argument shall match the identifier in the SEQ field."
    pub prefix_sequence: Option<String>,
    /// `\p`: "text in this switch's field-argument specifies a sequence of characters that
    /// separate an entry and its page number. The default is a tab with leader dots."
    pub separator: Option<String>,
    /// `\c`: "Includes figures, tables, charts, and other items that are numbered by a SEQ
    /// field." Its text "shall match the identifier in the corresponding SEQ field."
    pub sequence: Option<String>,
    /// `\d`: "When used with `\s`, the text in this switch's field-argument defines the separator
    /// between sequence and page numbers. The default separator is a hyphen (-)": the caller
    /// applies the hyphen when this is `None`.
    pub sequence_separator: Option<String>,
    /// `\t`: "Uses paragraphs formatted with styles other than the built-in heading styles",
    /// given "as a set of comma-separated doublets, with each doublet being a comma-separated set
    /// of style name and table of content level." A doublet whose level is not a whole number
    /// is left out.
    pub styles: Vec<(String, u32)>,
    /// The on/off switches `\h`, `\u`, `\w`, `\x` and `\z` the instruction states.
    pub switches: BTreeSet<TocSwitch>,
}

impl Toc {
    /// Whether the instruction states the on/off switch `switch`.
    #[must_use = "this only returns the value"]
    pub fn has(&self, switch: TocSwitch) -> bool {
        self.switches.contains(&switch)
    }

    /// The `TOC` field `instruction` states, or `None` when its name is not `TOC`.
    ///
    /// The standard's example of `\t` writes a comma between its items, and the settings'
    /// `w:listSeparator` (section 17.15.1.56) "specifies the character that shall be interpreted
    /// as a list item separator when evaluating the contents of all fields in the current
    /// document": `separator` is that character, a comma when the caller gives none.
    #[must_use = "this only returns the value"]
    pub fn read<S>(instruction: &Instruction, separator: S) -> Option<Self>
    where
        S: Into<Option<char>>,
    {
        if instruction.name != "TOC" {
            return None;
        }
        let list_separator = separator.into().unwrap_or(LIST_SEPARATOR);
        let owned = |letters| instruction.argument(letters).map(ToOwned::to_owned);
        let range = |letters| instruction.argument(letters).and_then(Levels::read);
        Some(Self {
            bookmark: owned("b"),
            captions_without_labels: owned("a"),
            entries_of: owned("f"),
            entry_levels: range("l"),
            headings: instruction
                .has("o")
                .then(|| range("o").map_or(Headings::Used, Headings::Range)),
            no_page_numbers: instruction
                .has("n")
                .then(|| range("n").map_or(Omitted::All, Omitted::Range)),
            prefix_sequence: owned("s"),
            separator: owned("p"),
            sequence: owned("c"),
            sequence_separator: owned("d"),
            styles: instruction
                .argument("t")
                .map_or_default(|text| styles(text, list_separator)),
            switches: TOC_SWITCHES
                .iter()
                .filter(|&&(letters, _)| instruction.has(letters))
                .map(|&(_, switch)| switch)
                .collect(),
        })
    }
}

/// An on/off switch of a `TOC` field (section 17.16.5.68).
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum TocSwitch {
    /// `\z`: "Hides tab leader and page numbers in web page view."
    HiddenInWebView,
    /// `\h`: "Makes the table of contents entries hyperlinks."
    Hyperlinks,
    /// `\x`: "Preserves newline characters within table entries."
    KeepsNewlines,
    /// `\w`: "Preserves tab entries within table entries."
    KeepsTabs,
    /// `\u`: "Uses the applied paragraph outline level."
    OutlineLevels,
}

/// One token of an instruction's text.
enum Token {
    /// Text that double quotes delimit.
    Quoted(String),
    /// A switch, its argument the text that follows its letters with no white space between.
    Switch(Switch),
    /// Text that no double quote delimits.
    Text(String),
}

impl Token {
    /// The text of a text token.
    fn text(self) -> Option<String> {
        match self {
            Self::Quoted(text) | Self::Text(text) => Some(text),
            Self::Switch(_) => None,
        }
    }
}

/// The tokens of an instruction's text, one at a time.
struct Tokens<'text> {
    chars: Chars<'text>,
}

impl Iterator for Tokens<'_> {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        loop {
            while self.peek().is_some_and(is_space) {
                self.chars.next();
            }
            match self.chars.next()? {
                '"' => return Some(Token::Quoted(self.quoted())),
                '\\' => match self.peek() {
                    None => return None,
                    Some(escaped @ ('\\' | '"')) => {
                        self.chars.next();
                        return Some(Token::Text(self.unquoted(String::from(escaped))));
                    }
                    Some(after) if is_space(after) => {}
                    Some(_) => return Some(self.switch()),
                },
                first => return Some(Token::Text(self.unquoted(String::from(first)))),
            }
        }
    }
}

impl Tokens<'_> {
    /// The character after the next one.
    fn after_next(&self) -> Option<char> {
        self.chars.clone().nth(1)
    }

    /// The next character, left unread.
    fn peek(&self) -> Option<char> {
        self.chars.clone().next()
    }

    /// The text of a quoted token, its opening quote read: up to its closing quote, or to the
    /// end of the text when it has none.
    fn quoted(&mut self) -> String {
        let mut text = String::new();
        while let Some(character) = self.chars.next() {
            match character {
                '"' => break,
                '\\' => match self.peek() {
                    Some(escaped @ ('\\' | '"')) => {
                        self.chars.next();
                        text.push(escaped);
                    }
                    Some(_) => text.push('\\'),
                    None => {}
                },
                other => text.push(other),
            }
        }
        text
    }

    /// A switch, its backslash read and the character after it a letter of it.
    fn switch(&mut self) -> Token {
        let mut letters = String::new();
        if let Some(first) = self.chars.next() {
            letters.extend(first.to_lowercase());
            if !FORMATTING.contains(&first)
                && let Some(second) = self.peek().filter(|&next| !ends_token(next))
            {
                self.chars.next();
                letters.extend(second.to_lowercase());
            }
        }
        let rest = self.unquoted(String::new());
        Token::Switch(Switch {
            argument: (!rest.is_empty()).then_some(rest),
            letters,
        })
    }

    /// The rest of an unquoted token that starts with `text`: up to white space, a double quote,
    /// or a backslash that does not escape a backslash or a double quote.
    fn unquoted(&mut self, mut text: String) -> String {
        while let Some(next) = self.peek().filter(|&next| !is_space(next) && next != '"') {
            if next == '\\' {
                match self.after_next() {
                    Some(escaped @ ('\\' | '"')) => {
                        self.chars.nth(1);
                        text.push(escaped);
                    }
                    _ => break,
                }
            } else {
                self.chars.next();
                text.push(next);
            }
        }
        text
    }
}

/// Whether `character` ends the letters of a switch.
const fn ends_token(character: char) -> bool {
    is_space(character) || matches!(character, '"' | '\\')
}

/// The field type name a first token `token` gives, and the argument that follows it with no
/// white space between, or `None` when it is no field type.
fn field_type(token: &str) -> Option<(String, Option<String>)> {
    if let Some(formula) = token.strip_prefix('=') {
        return Some((
            "=".to_owned(),
            (!formula.is_empty()).then(|| formula.to_owned()),
        ));
    }
    (!token.is_empty()
        && token
            .chars()
            .all(|character| character.is_ascii_alphabetic()))
    .then(|| (token.to_ascii_uppercase(), None))
}

/// Whether `character` is white space: XML's, as the standard takes its characters from XML 1.0.
const fn is_space(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\r' | '\n')
}

/// The doublets of style name and level `text` gives, its items separated by `separator`.
fn styles(text: &str, separator: char) -> Vec<(String, u32)> {
    let items: Vec<&str> = text.split(separator).collect();
    items
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|&[style, level]| {
            let name = style.trim();
            let number = whole(level)?;
            (!name.is_empty()).then(|| (name.to_owned(), number))
        })
        .collect()
}

/// The whole number `text` writes, white space around it allowed.
fn whole<T>(text: &str) -> Option<T>
where
    T: FromStr,
{
    text.trim().parse().ok()
}
