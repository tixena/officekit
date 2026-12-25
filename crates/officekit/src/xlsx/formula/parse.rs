//! A formula's text read into a tree by the grammar of section 18.17.2 and the structured
//! references of [MS-OI29500] 3.2.3.1.1, and the tree written back.

#[cfg(test)]
mod tests;

use core::{fmt, mem};

use super::value::ErrorValue;
use crate::xlsx::reference::{LAST_COLUMN, LAST_ROW, area, cell};

/// The deepest a formula's tree may be.
///
/// The root is level 1, and a pair of grouping parentheses is a level of its own. Reading,
/// [`written`] and every walk of the tree recurse once a level, so a deeper formula is a
/// [`ParseError`] before it can exhaust the stack. 256 levels, four times the 64 nested calls
/// section 18.17.2.4 encourages, take under 1 MB of stack to read in a build without
/// optimizations, half of the 2 MB a spawned thread has.
pub const MAX_DEPTH: usize = 256;

/// The operators of section 18.17.2.2's table, one level a row, from the highest precedence to
/// the lowest. The section lists, from "highest" to "lowest": "Reference operators": `:` "Binary
/// range operator", `,` "Binary union operator", space "Binary intersection operator";
/// "Arithmetic operators": `-` "Unary minus", `%` "Percentage (unary postfix)", `^`
/// "Exponentiation", `*` "Multiplication", `/` "Division", `+` "Addition", `-` "Subtraction";
/// "Text operator": `&` "Text concatenation"; "Comparison operators": `=` "Equal-to", `<>`
/// "Not-equal-to", `<` "Less-than", `<=` "Less-than or equal-to", `>` "Greater-than", `>=`
/// "Greater-than-or-equal-to". "operators in expression having the same precedence associate
/// left-to-right." Multiplication and division share a level, as do addition and subtraction,
/// the comparisons, and the unary `+` with the unary minus.
const OPERATORS: [&[Operator]; 10] = [
    &[Operator::Infix(Infix::Range)],
    &[Operator::Infix(Infix::Union)],
    &[Operator::Infix(Infix::Intersection)],
    &[
        Operator::Prefix(Prefix::Minus),
        Operator::Prefix(Prefix::Plus),
    ],
    &[Operator::Postfix(Postfix::Percent)],
    &[Operator::Infix(Infix::Power)],
    &[
        Operator::Infix(Infix::Multiply),
        Operator::Infix(Infix::Divide),
    ],
    &[
        Operator::Infix(Infix::Add),
        Operator::Infix(Infix::Subtract),
    ],
    &[Operator::Infix(Infix::Concatenate)],
    &[
        Operator::Infix(Infix::Equal),
        Operator::Infix(Infix::NotEqual),
        Operator::Infix(Infix::Less),
        Operator::Infix(Infix::LessOrEqual),
        Operator::Infix(Infix::Greater),
        Operator::Infix(Infix::GreaterOrEqual),
    ],
];

/// Which list an expression is read in, which says what a comma is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Context {
    /// A function call's argument list, where a comma parts arguments.
    Argument,
    /// Grouping parentheses, where a comma is the union operator.
    Group,
    /// A defined name's formula, where a comma is the union operator.
    Name,
    /// A cell's formula, where a comma is no operator.
    Top,
}

/// A formula's tree (section 18.17.2).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Expression {
    /// An `array-constant`, its rows in order, each row's items in order. An item is a constant,
    /// or a [`Prefix`] on a number.
    Array(Vec<Vec<Self>>),
    /// A `function-call`: its name as written, and its arguments, `None` for one left empty.
    Call {
        arguments: Vec<Option<Self>>,
        name: String,
    },
    /// An `error-constant`.
    Error(ErrorValue),
    /// Two operands and the operator between them.
    Infix {
        left: Box<Self>,
        operator: Infix,
        right: Box<Self>,
    },
    /// A `logical-constant`, `TRUE` or `FALSE` in any case.
    Logical(bool),
    /// A `name` (section 18.17.2.5) that is no reference and no function call, with its prefix
    /// when it has one, as written.
    Name(String),
    /// A `numerical-constant`, which has no sign: a sign is a [`Prefix`].
    Number(f64),
    /// An operand and the operator after it.
    Postfix {
        operand: Box<Self>,
        operator: Postfix,
    },
    /// An operator and the operand after it.
    Prefix {
        operand: Box<Self>,
        operator: Prefix,
    },
    /// The text of a `cell-reference` as written: a cell, whole rows (`1:3`) or whole columns
    /// (`A:C`), each with or without `$` and a sheet's prefix (`Sheet2!`, `'My Sheet'!`,
    /// `Jan:Mar!`, `[1]Sheet1!`), or `#REF!` after a prefix. Two cells and the `:` between them
    /// are an [`Infix::Range`].
    Reference(String),
    /// A structured reference to a table's columns ([MS-OI29500] 3.2.3.1.1): the table's name
    /// when written, and its items as written, in order.
    StructuredReference {
        /// The items: keywords and columns, a column range, as the text writes them.
        items: Vec<StructuredItem>,
        /// The table's name, after its book prefix (`[1]!`) when written; `None` for a reference
        /// inside the table, as `[Retail]`.
        table: Option<String>,
    },
    /// A `string-constant`'s characters, a doubled double quote read as one.
    Text(String),
}

/// What [`Expression::Infix`] does with its operands (section 18.17.2.2).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Infix {
    /// `+`.
    Add,
    /// `&`, which joins text.
    Concatenate,
    /// `/`.
    Divide,
    /// `=`.
    Equal,
    /// `>`.
    Greater,
    /// `>=`.
    GreaterOrEqual,
    /// A space between two operands that can be references: the cells both hold.
    Intersection,
    /// `<`.
    Less,
    /// `<=`.
    LessOrEqual,
    /// `*`.
    Multiply,
    /// `<>`.
    NotEqual,
    /// `^`.
    Power,
    /// `:`: the cells from one reference to the other.
    Range,
    /// `-`.
    Subtract,
    /// `,` inside grouping parentheses: the cells of both references.
    Union,
}

impl Infix {
    /// The operator as a formula writes it.
    #[must_use = "this only returns the value"]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Concatenate => "&",
            Self::Divide => "/",
            Self::Equal => "=",
            Self::Greater => ">",
            Self::GreaterOrEqual => ">=",
            Self::Intersection => " ",
            Self::Less => "<",
            Self::LessOrEqual => "<=",
            Self::Multiply => "*",
            Self::NotEqual => "<>",
            Self::Power => "^",
            Self::Range => ":",
            Self::Subtract => "-",
            Self::Union => ",",
        }
    }
}

/// The lexical class of a token.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Kind {
    BraceClose,
    BraceOpen,
    Close,
    Comma,
    Error(ErrorValue),
    /// A function's name and the `(` right after it.
    Function(String),
    Infix(Infix),
    Logical(bool),
    Name(String),
    Number(f64),
    Open,
    Percent,
    Reference(String),
    Semicolon,
    /// White space, one character or more. Section 18.17.2 states: "In a formula, an arbitrary number of space
    /// characters (U+0020) can precede the first token or follow the final token. An arbitrary
    /// number of space characters can separate two adjacent tokens, except that no space
    /// characters shall separate a function-name from the left parenthesis (() that follows it."
    /// Excel also takes a line feed, a carriage return and a tab there, as in a formula written
    /// over several lines, and they are read as the standard's space.
    Space,
    /// A structured reference: its table's name when written, and its items.
    Structured(Option<String>, Vec<StructuredItem>),
    Text(String),
}

/// An expression read, and the levels it takes (see [`MAX_DEPTH`]).
struct Node {
    expression: Expression,
    height: usize,
}

/// An operator of [`OPERATORS`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operator {
    Infix(Infix),
    Postfix(Postfix),
    Prefix(Prefix),
}

/// Where a formula could not be read.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("the formula cannot be read at byte {at}: {reason}")]
#[non_exhaustive]
pub struct ParseError {
    /// The byte of the text where reading stopped: the start of what could not be read, or the
    /// text's length when the text ends too soon.
    pub at: usize,
    /// Why reading stopped.
    pub reason: ParseErrorReason,
}

impl ParseError {
    /// The error at byte `at` for `reason`.
    #[must_use = "this only builds the value"]
    pub const fn new(at: usize, reason: ParseErrorReason) -> Self {
        Self { at, reason }
    }
}

/// Why a formula could not be read.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ParseErrorReason {
    /// A number whose exponent has no digits, or whose value is beyond the largest double.
    NotANumber,
    /// An operator with no operand after it.
    OperatorWithoutOperand,
    /// A formula nested deeper than [`MAX_DEPTH`].
    TooDeep,
    /// An array constant with no `}`.
    UnclosedBrace,
    /// A function call or a group with no `)`.
    UnclosedParenthesis,
    /// A string constant, or a sheet's name in apostrophes, with no closing quote.
    UnclosedString,
    /// A character, or the end of the text, where the grammar allows none.
    UnexpectedCharacter,
}

impl fmt::Display for ParseErrorReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotANumber => "a number that is no number",
            Self::OperatorWithoutOperand => "an operator with no operand",
            Self::TooDeep => "the formula is nested too deep",
            Self::UnclosedBrace => "an unclosed brace",
            Self::UnclosedParenthesis => "an unclosed parenthesis",
            Self::UnclosedString => "an unclosed string",
            Self::UnexpectedCharacter => "an unexpected character",
        })
    }
}

/// What [`Expression::Postfix`] does with its operand (section 18.17.2.2).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Postfix {
    /// `%`, which divides its operand by 100.
    Percent,
}

impl Postfix {
    /// The operator as a formula writes it.
    #[must_use = "this only returns the value"]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Percent => "%",
        }
    }
}

/// What [`Expression::Prefix`] does with its operand (section 18.17.2.2).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Prefix {
    /// `-`.
    Minus,
    /// `+`, which leaves its operand as it is.
    Plus,
}

impl Prefix {
    /// The operator as a formula writes it.
    #[must_use = "this only returns the value"]
    pub const fn text(self) -> &'static str {
        match self {
            Self::Minus => "-",
            Self::Plus => "+",
        }
    }
}

/// The tokens of a formula and the place of the next one to read.
struct Reader {
    /// The text's length, the place of its end.
    end: usize,
    next: usize,
    tokens: Vec<Token>,
}

impl Reader {
    /// The `array-constant` whose `{` was just read: `"{", constant-list-rows, "}"`, where
    /// `constant-list-rows = constant-list-row, { semicolon, constant-list-row }` and
    /// `constant-list-row = constant, { comma, constant }`. "An array-constant shall not contain
    /// ... Columns or rows of unequal length."
    fn array(&mut self) -> Result<Node, ParseError> {
        let mut rows = Vec::new();
        let mut row = Vec::new();
        let mut width: Option<usize> = None;
        let mut height = 1;
        loop {
            self.skip_spaces();
            let item = self.array_item()?;
            height = height.max(item.height);
            row.push(item.expression);
            self.skip_spaces();
            let Some(token) = self.peek() else {
                return Err(ParseError::new(self.end, ParseErrorReason::UnclosedBrace));
            };
            let (fits, last) = match token.kind {
                Kind::Comma => (width.is_none_or(|columns| row.len() < columns), false),
                Kind::Semicolon => (width.is_none_or(|columns| row.len() == columns), false),
                Kind::BraceClose => (width.is_none_or(|columns| row.len() == columns), true),
                Kind::BraceOpen
                | Kind::Close
                | Kind::Error(_)
                | Kind::Function(_)
                | Kind::Infix(_)
                | Kind::Logical(_)
                | Kind::Name(_)
                | Kind::Number(_)
                | Kind::Open
                | Kind::Percent
                | Kind::Reference(_)
                | Kind::Space
                | Kind::Structured(..)
                | Kind::Text(_) => (false, false),
            };
            if !fits {
                return Err(unexpected(token.at));
            }
            if token.kind != Kind::Comma {
                width = Some(row.len());
                rows.push(mem::take(&mut row));
            }
            self.next += 1;
            if last {
                return Ok(Node {
                    expression: Expression::Array(rows),
                    height: height + 1,
                });
            }
        }
    }

    /// An item of an array constant: a `constant` other than an `array-constant`, where "Any
    /// numerical-constant in an array-constant can be preceded immediately by a prefix-operator."
    fn array_item(&mut self) -> Result<Node, ParseError> {
        let Some(token) = self.tokens.get_mut(self.next) else {
            return Err(ParseError::new(self.end, ParseErrorReason::UnclosedBrace));
        };
        let at = token.at;
        let kind = mem::replace(&mut token.kind, Kind::Space);
        self.next += 1;
        let constant = match kind {
            Kind::Error(value) => Expression::Error(value),
            Kind::Infix(Infix::Add) => return self.signed(Prefix::Plus),
            Kind::Infix(Infix::Subtract) => return self.signed(Prefix::Minus),
            Kind::Logical(value) => Expression::Logical(value),
            Kind::Number(value) => Expression::Number(value),
            Kind::Text(value) => Expression::Text(value),
            Kind::BraceClose
            | Kind::BraceOpen
            | Kind::Close
            | Kind::Comma
            | Kind::Function(_)
            | Kind::Infix(_)
            | Kind::Name(_)
            | Kind::Open
            | Kind::Percent
            | Kind::Reference(_)
            | Kind::Semicolon
            | Kind::Space
            | Kind::Structured(..) => return Err(unexpected(at)),
        };
        Ok(Node::leaf(constant))
    }

    /// The `function-call` whose name and `(` were just read: `function-name, "(",
    /// [argument-list], ")"`, where `argument-list = argument, { comma, argument }` and
    /// `argument = expression`. An argument left empty is `None`; `NAME()` has none.
    fn call(&mut self, name: String, depth: usize) -> Result<Node, ParseError> {
        let mut arguments = Vec::new();
        let mut height = 0;
        self.skip_spaces();
        if self.peek().is_some_and(|token| token.kind == Kind::Close) {
            self.next += 1;
        } else {
            loop {
                self.skip_spaces();
                let argument = match self.peek().map(|token| &token.kind) {
                    None => {
                        return Err(ParseError::new(
                            self.end,
                            ParseErrorReason::UnclosedParenthesis,
                        ));
                    }
                    Some(Kind::Close | Kind::Comma) => None,
                    Some(_) => {
                        let node = self.expression(0, Context::Argument, depth + 1, false)?;
                        height = height.max(node.height);
                        Some(node.expression)
                    }
                };
                arguments.push(argument);
                if self.close_or_comma()? {
                    break;
                }
            }
        }
        Ok(Node {
            expression: Expression::Call { arguments, name },
            height: height + 1,
        })
    }

    /// Past the `)` that closes a call or a group, after spaces; an error for anything else.
    fn close(&mut self) -> Result<(), ParseError> {
        if self.close_or_comma()? {
            Ok(())
        } else {
            Err(unexpected(self.tokens[self.next - 1].at))
        }
    }

    /// Past the `,` or `)` after spaces: whether it was `)`.
    fn close_or_comma(&mut self) -> Result<bool, ParseError> {
        self.skip_spaces();
        let Some(token) = self.peek() else {
            return Err(ParseError::new(
                self.end,
                ParseErrorReason::UnclosedParenthesis,
            ));
        };
        let closes = match token.kind {
            Kind::Close => true,
            Kind::Comma => false,
            Kind::BraceClose
            | Kind::BraceOpen
            | Kind::Error(_)
            | Kind::Function(_)
            | Kind::Infix(_)
            | Kind::Logical(_)
            | Kind::Name(_)
            | Kind::Number(_)
            | Kind::Open
            | Kind::Percent
            | Kind::Reference(_)
            | Kind::Semicolon
            | Kind::Space
            | Kind::Structured(..)
            | Kind::Text(_) => return Err(unexpected(token.at)),
        };
        self.next += 1;
        Ok(closes)
    }

    /// An `expression` whose operators all bind at least as tight as `floor`, its root at level
    /// `depth`: `"(", expression, ")" | constant | prefix-operator, expression | expression,
    /// infix-operator, expression | expression, postfix-operator | cell-reference |
    /// function-call | name`. `after_operator` says an operator comes just before it.
    fn expression(
        &mut self,
        floor: usize,
        context: Context,
        depth: usize,
        after_operator: bool,
    ) -> Result<Node, ParseError> {
        if depth > MAX_DEPTH {
            return Err(ParseError::new(self.place(), ParseErrorReason::TooDeep));
        }
        let mut left = self.operand(context, depth, after_operator)?;
        while let Some((operator, index)) = self.operator(context, &left.expression) {
            let binding = precedence(match operator {
                Following::Infix(infix) => Operator::Infix(infix),
                Following::Postfix(postfix) => Operator::Postfix(postfix),
            });
            if binding < floor {
                break;
            }
            let at = self.tokens[index].at;
            self.next = index + 1;
            left = match operator {
                Following::Infix(infix) => {
                    let right = self.expression(binding + 1, context, depth + 1, true)?;
                    if infix == Infix::Intersection && !can_be_reference(&right.expression) {
                        return Err(unexpected(self.tokens[index + 1].at));
                    }
                    Node {
                        height: left.height.max(right.height) + 1,
                        expression: Expression::Infix {
                            left: Box::new(left.expression),
                            operator: infix,
                            right: Box::new(right.expression),
                        },
                    }
                }
                Following::Postfix(postfix) => Node {
                    height: left.height + 1,
                    expression: Expression::Postfix {
                        operand: Box::new(left.expression),
                        operator: postfix,
                    },
                },
            };
            if depth + left.height - 1 > MAX_DEPTH {
                return Err(ParseError::new(at, ParseErrorReason::TooDeep));
            }
        }
        Ok(left)
    }

    /// The expression in grouping parentheses whose `(` was just read: `"(", expression, ")"`.
    fn group(&mut self, depth: usize) -> Result<Node, ParseError> {
        self.skip_spaces();
        if self.peek().is_none() {
            return Err(ParseError::new(
                self.end,
                ParseErrorReason::UnclosedParenthesis,
            ));
        }
        let inner = self.expression(0, Context::Group, depth + 1, false)?;
        self.close()?;
        Ok(Node {
            expression: inner.expression,
            height: inner.height + 1,
        })
    }

    /// An operand: a constant, a reference, a name, a call, a group, or a prefix operator and its
    /// operand.
    fn operand(
        &mut self,
        context: Context,
        depth: usize,
        after_operator: bool,
    ) -> Result<Node, ParseError> {
        self.skip_spaces();
        let missing = if after_operator {
            ParseErrorReason::OperatorWithoutOperand
        } else {
            ParseErrorReason::UnexpectedCharacter
        };
        let Some(token) = self.tokens.get_mut(self.next) else {
            return Err(ParseError::new(self.end, missing));
        };
        let at = token.at;
        let kind = mem::replace(&mut token.kind, Kind::Space);
        self.next += 1;
        let node = match kind {
            Kind::BraceOpen => self.array()?,
            Kind::Error(value) => Node::leaf(Expression::Error(value)),
            Kind::Function(name) => self.call(name, depth)?,
            Kind::Infix(Infix::Add) => self.prefixed(Prefix::Plus, context, depth)?,
            Kind::Infix(Infix::Subtract) => self.prefixed(Prefix::Minus, context, depth)?,
            Kind::Logical(value) => Node::leaf(Expression::Logical(value)),
            Kind::Name(name) => Node::leaf(Expression::Name(name)),
            Kind::Number(value) => Node::leaf(Expression::Number(value)),
            Kind::Open => self.group(depth)?,
            Kind::Reference(text) => Node::leaf(Expression::Reference(text)),
            Kind::Structured(table, items) => {
                Node::leaf(Expression::StructuredReference { items, table })
            }
            Kind::Text(text) => Node::leaf(Expression::Text(text)),
            Kind::BraceClose
            | Kind::Close
            | Kind::Comma
            | Kind::Infix(_)
            | Kind::Percent
            | Kind::Semicolon
            | Kind::Space => return Err(ParseError::new(at, missing)),
        };
        if depth + node.height - 1 > MAX_DEPTH {
            return Err(ParseError::new(at, ParseErrorReason::TooDeep));
        }
        Ok(node)
    }

    /// The operator after the operand `left`, and the index of its token; `None` when the next
    /// token is no operator here. A space is the intersection operator only between two operands
    /// that can be references; a comma is the union operator only in grouping parentheses and at
    /// the top of a defined name's formula.
    fn operator(&self, context: Context, left: &Expression) -> Option<(Following, usize)> {
        let spaced = self.peek().is_some_and(|token| token.kind == Kind::Space);
        let index = self.next + usize::from(spaced);
        let following = match self.tokens.get(index)?.kind {
            Kind::Infix(infix) => Following::Infix(infix),
            Kind::Percent => Following::Postfix(Postfix::Percent),
            Kind::Comma if matches!(context, Context::Group | Context::Name) => {
                Following::Infix(Infix::Union)
            }
            Kind::Function(_)
            | Kind::Name(_)
            | Kind::Open
            | Kind::Reference(_)
            | Kind::Structured(..)
                if spaced && can_be_reference(left) =>
            {
                return Some((Following::Infix(Infix::Intersection), self.next));
            }
            Kind::BraceClose
            | Kind::BraceOpen
            | Kind::Close
            | Kind::Comma
            | Kind::Error(_)
            | Kind::Function(_)
            | Kind::Logical(_)
            | Kind::Name(_)
            | Kind::Number(_)
            | Kind::Open
            | Kind::Reference(_)
            | Kind::Semicolon
            | Kind::Space
            | Kind::Structured(..)
            | Kind::Text(_) => return None,
        };
        Some((following, index))
    }

    /// The next token.
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.next)
    }

    /// The place of the next token, or the end of the text.
    fn place(&self) -> usize {
        self.peek().map_or(self.end, |token| token.at)
    }

    /// The operand of the prefix operator `operator` just read: `prefix-operator, expression`.
    fn prefixed(
        &mut self,
        operator: Prefix,
        context: Context,
        depth: usize,
    ) -> Result<Node, ParseError> {
        let binding = precedence(Operator::Prefix(operator));
        let operand = self.expression(binding + 1, context, depth + 1, true)?;
        Ok(Node {
            expression: Expression::Prefix {
                operand: Box::new(operand.expression),
                operator,
            },
            height: operand.height + 1,
        })
    }

    /// The number right after the sign `operator` just read in an array constant.
    fn signed(&mut self, operator: Prefix) -> Result<Node, ParseError> {
        let Some(token) = self.peek() else {
            return Err(ParseError::new(self.end, ParseErrorReason::UnclosedBrace));
        };
        let Kind::Number(value) = token.kind else {
            return Err(unexpected(token.at));
        };
        self.next += 1;
        Ok(Node {
            expression: Expression::Prefix {
                operand: Box::new(Expression::Number(value)),
                operator,
            },
            height: 2,
        })
    }

    /// Past the spaces at the next token, when it is spaces.
    fn skip_spaces(&mut self) {
        if self.peek().is_some_and(|token| token.kind == Kind::Space) {
            self.next += 1;
        }
    }
}

/// An item of a structured reference ([MS-OI29500] 3.2.3.1.1): a keyword, a column, or a range
/// of columns.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum StructuredItem {
    /// `[#All]`: the whole table.
    All,
    /// A column, by its name with its escapes undone.
    Column(String),
    /// The columns from the first named to the second, `[A]:[B]`.
    ColumnRange(String, String),
    /// `[#Data]`: the rows between the header row and the totals row.
    Data,
    /// `[#Headers]`: the header row.
    Headers,
    /// `[#This Row]`, or Excel's `@`: the row of the formula's cell.
    ThisRow,
    /// `[#Totals]`: the totals row.
    Totals,
}

/// A token of a formula and the byte it starts at.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Token {
    pub at: usize,
    pub kind: Kind,
}

/// An operator that follows an operand.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Following {
    Infix(Infix),
    Postfix(Postfix),
}

impl Node {
    /// A constant, a reference or a name: one level.
    const fn leaf(expression: Expression) -> Self {
        Self {
            expression,
            height: 1,
        }
    }
}

/// The tree of the formula `text` (section 18.17.2): `formula = expression`. A leading `=` is
/// dropped, as a cell's `f` holds the formula without it.
///
/// # Errors
///
/// [`ParseError`] when `text` is no formula of the standard's grammar, or one nested deeper than
/// [`MAX_DEPTH`].
pub fn parse(text: &str) -> Result<Expression, ParseError> {
    read(text, Context::Top)
}

/// The tree of a defined name's formula (section 18.2.5): as [`parse`] reads a cell's, and a
/// comma at its top level is the union operator, as section 18.17.2.3 writes "D3:D5,E12:F15".
///
/// Section 18.17.2.3 says "D3:D5,E12:F15 designates two areas (the comma (,) being the union
/// operator)", and a defined name is where such a union stands: `_xlnm.Print_Titles` "specifies
/// the row(s) or column(s) to repeat", which are two areas when both repeat, written
/// `Sheet1!$A:$A,Sheet1!$1:$1`. A cell's formula keeps its rule: [`parse`] reads no comma at its
/// top level as an operator.
///
/// # Errors
///
/// [`ParseError`] when `text` is no formula of the standard's grammar, or one nested deeper than
/// [`MAX_DEPTH`].
pub fn parse_defined_name(text: &str) -> Result<Expression, ParseError> {
    read(text, Context::Name)
}

/// `expression` written back as a formula's text.
///
/// Parentheses stand only where the precedence needs them, and around a union, whose comma is an
/// operator only inside them. A number that is not finite is written `#NUM!`.
#[must_use = "this only returns the value"]
pub fn written(expression: &Expression) -> String {
    let mut text = String::new();
    write(&mut text, expression, false, 0);
    text
}

/// Whether `expression` can be a reference: a reference, a structured reference, a name, a call,
/// or a reference operator's result.
const fn can_be_reference(expression: &Expression) -> bool {
    match expression {
        Expression::Call {
            arguments: _arguments,
            name: _name,
        } => true,
        Expression::StructuredReference {
            items: _items,
            table: _table,
        } => true,
        Expression::Infix {
            left: _left,
            operator,
            right: _right,
        } => matches!(operator, Infix::Intersection | Infix::Range | Infix::Union),
        Expression::Name(_) | Expression::Reference(_) => true,
        Expression::Postfix {
            operand: _operand,
            operator: Postfix::Percent,
        }
        | Expression::Prefix {
            operand: _operand,
            operator: Prefix::Minus | Prefix::Plus,
        } => false,
        Expression::Array(_)
        | Expression::Error(_)
        | Expression::Logical(_)
        | Expression::Number(_)
        | Expression::Text(_) => false,
    }
}

/// The `column` at `at` and the byte after it: `simple-column-name | spaced-lbracket, {space},
/// simple-column-name, {space}, spaced-rbracket`.
fn column(text: &str, at: usize) -> Result<(String, usize), ParseError> {
    if !text[at..].starts_with('[') {
        return simple_column_name(text, at);
    }
    let (name, end) = simple_column_name(text, spaces_end(text, at + 1))?;
    let close = spaces_end(text, end);
    if text[close..].starts_with(']') {
        Ok((name, close + 1))
    } else {
        Err(unexpected(close))
    }
}

/// The columns the structured reference whose first `[` is at `at` and that ends at `end` names,
/// in order: the bytes of each name as written, and the name with its escapes undone.
pub(super) fn column_names(
    text: &str,
    at: usize,
    end: usize,
) -> Result<Vec<(usize, usize, String)>, ParseError> {
    let mut found = Vec::new();
    let mut index = at;
    // Whether a column's name may start here: after a `[`, a `,` or a `:`, not after a name.
    let mut expected = true;
    while index < end {
        if let Some((_item, next)) = keyword(text, index) {
            index = next;
            expected = false;
        } else if !expected {
            expected = text[index..].starts_with([',', ':']);
            index += 1;
        } else if text[index..].starts_with(['[', ' ']) {
            index += 1;
            if index == at + 1 && text[index..].starts_with('@') {
                index += 1;
            }
        } else if text[index..].starts_with(']') {
            index += 1;
            expected = false;
        } else {
            let (name, next) = simple_column_name(text, index)?;
            found.push((index, next, name));
            index = next;
            expected = false;
        }
    }
    Ok(found)
}

/// The `column-range` at `at` and the byte after it: `column, [":", column]`.
fn column_range(text: &str, at: usize) -> Result<(StructuredItem, usize), ParseError> {
    let (first, end) = column(text, at)?;
    if !text[end..].starts_with(':') {
        return Ok((StructuredItem::Column(first), end));
    }
    let (last, range_end) = column(text, end + 1)?;
    Ok((StructuredItem::ColumnRange(first, last), range_end))
}

/// The token after `<` or `>` at `at`: `<>`, `<=`, `<`, `>=` or `>`.
fn comparison(text: &str, at: usize) -> (Kind, usize) {
    let rest = &text[at..];
    let (operator, length) = if rest.starts_with("<>") {
        (Infix::NotEqual, 2)
    } else if rest.starts_with("<=") {
        (Infix::LessOrEqual, 2)
    } else if rest.starts_with(">=") {
        (Infix::GreaterOrEqual, 2)
    } else if rest.starts_with('<') {
        (Infix::Less, 1)
    } else {
        (Infix::Greater, 1)
    };
    (Kind::Infix(operator), at + length)
}

/// The end of the decimal digits at `at`.
fn digits_end(text: &str, at: usize) -> usize {
    text[at..]
        .find(|character: char| !character.is_ascii_digit())
        .map_or(text.len(), |offset| at + offset)
}

/// The `error-constant` at `at`: `"#DIV/0!" | "#N/A" | "#NAME?" | "#NULL!" | "#NUM!" | "#REF!" |
/// "#VALUE!" | "#GETTING_DATA"`.
fn error_constant(text: &str, at: usize) -> Result<(Kind, usize), ParseError> {
    ErrorValue::ALL
        .into_iter()
        .find(|value| text[at..].starts_with(value.text()))
        .map(|value| (Kind::Error(value), at + value.text().len()))
        .ok_or_else(|| unexpected(at))
}

/// The `inner-reference` at `at` and the byte after it: `keyword-list | [keyword-list,
/// spaced-comma], column-range`, where `keyword-list = keyword | "[#Headers]", spaced-comma,
/// "[#Data]" | "[#Data]", spaced-comma, "[#Totals]"`: "#This Row must not be combined with any of
/// #Headers, #Total Row, #Data, #All."
fn inner_reference(text: &str, at: usize) -> Result<(Vec<StructuredItem>, usize), ParseError> {
    let mut items = Vec::new();
    let mut index = at;
    while let Some((item, end)) = keyword(text, index) {
        let follows = match items.as_slice() {
            [] => true,
            [StructuredItem::Headers] => item == StructuredItem::Data,
            [StructuredItem::Data] => item == StructuredItem::Totals,
            _ => false,
        };
        if !follows {
            return Err(unexpected(index));
        }
        items.push(item);
        let Some(next) = spaced_comma(text, end) else {
            return Ok((items, end));
        };
        index = next;
    }
    let (range, end) = column_range(text, index)?;
    items.push(range);
    Ok((items, end))
}

/// The `intra-table-reference` at `at`, a `[`, and the byte after it: `spaced-lbracket,
/// inner-reference, spaced-rbracket | keyword | '[', [simple-column-name], ']'`, where
/// `spaced-lbracket = "[", [space]` and `spaced-rbracket = [space], "]"`. Excel writes `@` for
/// `[#This Row],`: `[@Sales]` is `[[#This Row],[Sales]]`, and `[@]` is `[#This Row]`.
///
/// [MS-XLSX] 2.2.2 writes `column = "[" simple-column-name "]"`, `column-range = column ":"
/// column`, and a `keyword-list` of the two pairs only, so it reads no bare column name in an
/// `inner-reference`, no space in a column's brackets, and no lone keyword or column in brackets
/// of its own, as `Table1[[Sales]]`; this reads them, as [MS-OI29500] does. [MS-OI29500] also
/// reads `[A:B]` as the columns from `A` to `B`, which Microsoft has acknowledged is an error: a
/// bare column name keeps its colons, but for one right before a `[`.
fn intra_table(text: &str, at: usize) -> Result<(Vec<StructuredItem>, usize), ParseError> {
    if let Some((item, end)) = keyword(text, at) {
        return Ok((vec![item], end));
    }
    let rest = &text[at + 1..];
    if rest.starts_with(']') {
        return Ok((Vec::new(), at + 2));
    }
    if rest.starts_with('@') {
        return this_row(text, at + 2);
    }
    let (items, end) = inner_reference(text, at + 1 + usize::from(rest.starts_with(' ')))?;
    let close = end + usize::from(text[end..].starts_with(' '));
    if text[close..].starts_with(']') {
        Ok((items, close + 1))
    } else {
        Err(unexpected(close))
    }
}

/// Whether `character` is written after an apostrophe in a column's name: the grammar's four
/// `escape-column-character`s, `"'" | "[" | "]" | "#"`, and the `@` that Excel's support page on
/// structured references lists with them:
/// <https://support.microsoft.com/office/f5ed2452-2337-4f71-bed3-c8ae6d2b276e>.
const fn is_column_escape(character: char) -> bool {
    matches!(character, '\'' | '[' | ']' | '#' | '@')
}

/// Whether `run` is a `name`'s characters. Section 18.17.2.5 gives the rules: `name= [
/// workbook-name, "!" ], name-start-character, [ name-characters ]`; `name-start-character=
/// letter | underscore | backslash`; `name-characters= name-character, {name-character}`; and
/// `name-character= letter | decimal-digit | underscore | full-stop`. So a backslash after the
/// first character and a question mark are not a name's. A letter is any alphabetic character, as
/// a sheet's name may hold.
fn is_name(run: &str) -> bool {
    let mut characters = run.chars();
    characters
        .next()
        .is_some_and(|first| first.is_alphabetic() || matches!(first, '_' | '\\'))
        && characters.all(|character| character.is_alphanumeric() || matches!(character, '_' | '.'))
}

/// Whether `run` is an A1 reference to a cell, or an R1C1 reference: `R` and `C`, each with an
/// optional number, at least one of them there.
fn is_reference(run: &str) -> bool {
    if cell(run).is_some() {
        return true;
    }
    let Some((row, after_row)) = r1c1_edge(run, 'R', LAST_ROW) else {
        return false;
    };
    let Some((column, rest)) = r1c1_edge(after_row, 'C', LAST_COLUMN) else {
        return false;
    };
    rest.is_empty() && (row || column)
}

/// Whether `text` starts with `letter` in either case, and the text after it and its number;
/// `None` for a number off the sheet, from 1 to `last`.
fn r1c1_edge(text: &str, letter: char, last: u32) -> Option<(bool, &str)> {
    let Some(after) = text.strip_prefix([letter, letter.to_ascii_lowercase()]) else {
        return Some((false, text));
    };
    let end = after
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(after.len());
    let (digits, rest) = after.split_at(end);
    let in_sheet = digits
        .parse::<u32>()
        .is_ok_and(|number| (1..=last).contains(&number));
    (digits.is_empty() || in_sheet).then_some((true, rest))
}

/// The `keyword` at `at` and the byte after it, when one is there.
fn keyword(text: &str, at: usize) -> Option<(StructuredItem, usize)> {
    [
        StructuredItem::All,
        StructuredItem::Data,
        StructuredItem::Headers,
        StructuredItem::ThisRow,
        StructuredItem::Totals,
    ]
    .into_iter()
    .find_map(|item| {
        let written = keyword_text(&item)?;
        text[at..]
            .starts_with(written)
            .then_some((item, at + written.len()))
    })
}

/// The `keyword` that writes `item`: `"[#All]" | "[#Data]" | "[#Headers]" | "[#Totals]" |
/// "[#This Row]"`; `None` for a column or a range of columns.
const fn keyword_text(item: &StructuredItem) -> Option<&'static str> {
    match item {
        StructuredItem::All => Some("[#All]"),
        StructuredItem::Data => Some("[#Data]"),
        StructuredItem::Headers => Some("[#Headers]"),
        StructuredItem::ThisRow => Some("[#This Row]"),
        StructuredItem::Totals => Some("[#Totals]"),
        StructuredItem::Column(_) | StructuredItem::ColumnRange(..) => None,
    }
}

/// The `numerical-constant` at `at`: `whole-number-part, [full-stop], [exponent-part] |
/// full-stop, fractional-part, [exponent-part] | whole-number-part, full-stop, fractional-part
/// [exponent-part]`, where `exponent-part = "e" [ sign ] digit-sequence | "E" [ sign ]
/// digit-sequence`.
fn number(text: &str, at: usize) -> Result<(Kind, usize), ParseError> {
    let whole = digits_end(text, at);
    let mut end = whole;
    if text[end..].starts_with('.') {
        end = digits_end(text, end + 1);
    }
    if whole == at && end == at + 1 {
        return Err(unexpected(at));
    }
    if text[end..].starts_with(['e', 'E']) {
        let mut digits = end + 1;
        if text[digits..].starts_with(['+', '-']) {
            digits += 1;
        }
        end = digits_end(text, digits);
        if end == digits {
            return Err(ParseError::new(digits, ParseErrorReason::NotANumber));
        }
    }
    match text[at..end].parse::<f64>() {
        Ok(value) if value.is_finite() => Ok((Kind::Number(value), end)),
        Ok(_) | Err(_) => Err(ParseError::new(at, ParseErrorReason::NotANumber)),
    }
}

/// The token at `at` that starts with a digit or a full stop: whole rows, a reference or a name
/// after a sheet's prefix, or a number.
fn numeric(text: &str, at: usize) -> Result<(Kind, usize), ParseError> {
    if let Some(after) = sheet_prefix(text, at) {
        return prefixed(text, at, after);
    }
    if let Some(end) = span(text, at) {
        return Ok((Kind::Reference(text[at..end].to_owned()), end));
    }
    number(text, at)
}

/// Whether `operand`, written next to an operator of precedence `binding`, needs parentheses;
/// `right` when it is the operator's right operand, `follow` the precedence of the operator
/// written after it, 0 for none, which a prefix operator's operand would take in.
fn parenthesized(operand: &Expression, binding: usize, right: bool, follow: usize) -> bool {
    match operand {
        Expression::Infix {
            left: _left,
            operator,
            right: _right,
        } => {
            let own = precedence(Operator::Infix(*operator));
            own < binding || (right && own == binding)
        }
        Expression::Postfix {
            operand: _operand,
            operator,
        } => right && precedence(Operator::Postfix(*operator)) <= binding,
        Expression::Prefix {
            operand: _operand,
            operator,
        } => precedence(Operator::Prefix(*operator)) < follow,
        Expression::Call {
            arguments: _arguments,
            name: _name,
        } => false,
        Expression::StructuredReference {
            items: _items,
            table: _table,
        } => false,
        Expression::Array(_)
        | Expression::Error(_)
        | Expression::Logical(_)
        | Expression::Name(_)
        | Expression::Number(_)
        | Expression::Reference(_)
        | Expression::Text(_) => false,
    }
}

/// The precedence of `operator`: [`OPERATORS`]'s levels counted from the lowest, 1, up.
fn precedence(operator: Operator) -> usize {
    OPERATORS
        .iter()
        .position(|level| level.contains(&operator))
        .map_or(0, |index| OPERATORS.len() - index)
}

/// The reference or name after the sheet's prefix that starts at `start` and ends at `after`:
/// `#REF!`, whole rows or columns, a cell, a name, or a table's name and its structured reference.
fn prefixed(text: &str, start: usize, after: usize) -> Result<(Kind, usize), ParseError> {
    let reference_end = if text[after..].starts_with(ErrorValue::Reference.text()) {
        after + ErrorValue::Reference.text().len()
    } else if let Some(span_end) = span(text, after) {
        span_end
    } else {
        let run = run_end(text, after);
        if cell(&text[after..run]).is_none() {
            if !is_name(&text[after..run]) {
                return Err(unexpected(after));
            }
            let name = text[start..run].to_owned();
            return if text[run..].starts_with('[') {
                structured(text, run, Some(name))
            } else {
                Ok((Kind::Name(name), run))
            };
        }
        run
    };
    Ok((
        Kind::Reference(text[start..reference_end].to_owned()),
        reference_end,
    ))
}

/// The token at `at` that starts with an apostrophe: `work-sheet-prefix-special`, an apostrophe,
/// the sheet's name with two apostrophes for one, an apostrophe and `!`, then what it prefixes.
fn quoted(text: &str, at: usize) -> Result<(Kind, usize), ParseError> {
    let mut index = at + 1;
    loop {
        let Some(offset) = text[index..].find('\'') else {
            return Err(ParseError::new(
                text.len(),
                ParseErrorReason::UnclosedString,
            ));
        };
        index += offset + 1;
        if !text[index..].starts_with('\'') {
            break;
        }
        index += 1;
    }
    if text[index..].starts_with('!') {
        prefixed(text, at, index + 1)
    } else {
        Err(unexpected(index))
    }
}

/// The tree of `text`, its top level read in `context`.
fn read(text: &str, context: Context) -> Result<Expression, ParseError> {
    let mut reader = Reader {
        end: text.len(),
        next: 0,
        tokens: tokens(text, usize::from(text.starts_with('=')))?,
    };
    let tree = reader.expression(0, context, 1, false)?;
    reader.skip_spaces();
    match reader.peek() {
        Some(token) => Err(unexpected(token.at)),
        None => Ok(tree.expression),
    }
}

/// The end of the run at `at` of the characters a name, a reference or a sheet's name is made of.
fn run_end(text: &str, at: usize) -> usize {
    text[at..]
        .find(|character: char| {
            !(character.is_alphanumeric() || matches!(character, '_' | '.' | '\\' | '$'))
        })
        .map_or(text.len(), |offset| at + offset)
}

/// The end of the sheet's name at `at`: `sheet-name-character`s, which here are letters, digits,
/// underscores and full stops.
fn sheet_name_end(text: &str, at: usize) -> usize {
    text[at..]
        .find(|character: char| !(character.is_alphanumeric() || matches!(character, '_' | '.')))
        .map_or(text.len(), |offset| at + offset)
}

/// The byte after the `!` of the unquoted `work-sheet-prefix` at `at`, when one is there:
/// `sheet-name, "!" | sheet-name, ":", sheet-name, "!" | "[", workbook-name, "]", sheet-name,
/// ":", sheet-name, "!"`, a workbook's `[...]` taken before one sheet or none as well.
///
/// A span's first name that is an A1 or an R1C1 reference is not read as a prefix: `A1:Sheet1!B2`
/// is the range operator between `A1` and `Sheet1!B2`. The grammar's `sheet-name, ":",
/// sheet-name, "!"` also matches `A1:Sheet1!` and does not say which reading applies; [MS-XLSX]
/// 2.2.2 has no sentence on an unquoted sheet name shaped like a reference either (its
/// `sheet-name-character` excludes only an operator, `'`, `[`, `]`, `\` and `?`), so this is
/// officekit's choice: such a name cannot be told from the reference, and a quoted prefix
/// (`'A1:Sheet1'!B2`), read by [`quoted`], keeps it.
fn sheet_prefix(text: &str, at: usize) -> Option<usize> {
    let mut index = at;
    let bracketed = text[at..].starts_with('[');
    if bracketed {
        let close = index
            + 1
            + text[index + 1..].find(|character: char| {
                matches!(
                    character,
                    '[' | ']'
                        | '\''
                        | '?'
                        | ':'
                        | ','
                        | ' '
                        | '^'
                        | '*'
                        | '/'
                        | '+'
                        | '-'
                        | '&'
                        | '='
                        | '<'
                        | '>'
                        | '%'
                )
            })?;
        if close == index + 1 || !text[close..].starts_with(']') {
            return None;
        }
        index = close + 1;
    }
    let mut end = sheet_name_end(text, index);
    if end > index
        && text[end..].starts_with(':')
        && (bracketed || !is_reference(&text[index..end]))
    {
        let second = sheet_name_end(text, end + 1);
        if second > end + 1 && text[second..].starts_with('!') {
            end = second;
        }
    }
    (text[end..].starts_with('!') && end > at).then_some(end + 1)
}

/// The `simple-column-name` at `at`, its escapes undone, and the byte after its last character:
/// `[any-nospace-column-character, {any-column-character}], any-nospace-column-character`, where
/// `any-column-character = character - escape-column-character | "'", escape-column-character`.
/// A colon right before a `[` ends it, as the colon of a `column-range`.
fn simple_column_name(text: &str, at: usize) -> Result<(String, usize), ParseError> {
    let mut name = String::new();
    let mut length = 0;
    let mut end = at;
    let mut index = at;
    while let Some(character) = text[index..].chars().next() {
        let rest = &text[index + character.len_utf8()..];
        let (value, width) = match character {
            '[' | ']' | '#' => break,
            ':' if rest.starts_with('[') => break,
            '\'' => {
                let Some(escaped) = rest.chars().next().filter(|next| is_column_escape(*next))
                else {
                    return Err(unexpected(index));
                };
                (escaped, 2)
            }
            _ => (character, character.len_utf8()),
        };
        name.push(value);
        index += width;
        if value != ' ' {
            length = name.len();
            end = index;
        }
    }
    if length == 0 || text[at..].starts_with(' ') {
        return Err(unexpected(at));
    }
    name.truncate(length);
    Ok((name, end))
}

/// The byte after the `spaced-comma` at `at`, when one is there: `[space], ",", [space]`.
fn spaced_comma(text: &str, at: usize) -> Option<usize> {
    let comma = at + usize::from(text[at..].starts_with(' '));
    text[comma..]
        .strip_prefix(',')
        .map(|rest| comma + 1 + usize::from(rest.starts_with(' ')))
}

/// The end of the spaces at `at`.
fn spaces_end(text: &str, at: usize) -> usize {
    at + text[at..].len() - text[at..].trim_start_matches(' ').len()
}

/// The end of the whole rows or whole columns at `at` (section 18.17.2.3.1): `A1-column, ":",
/// A1-column | A1-row, ":", A1-row`, within a sheet's limits.
fn span(text: &str, at: usize) -> Option<usize> {
    let first = run_end(text, at);
    if !text[first..].starts_with(':') {
        return None;
    }
    let end = run_end(text, first + 1);
    (cell(&text[at..first]).is_none() && area(&text[at..end]).is_some()).then_some(end)
}

/// The `string-constant` at `at`: `double-quote, [string-chars], double-quote`, where
/// `string-char = '""' | character - double-quote`.
fn string_constant(text: &str, at: usize) -> Result<(Kind, usize), ParseError> {
    let mut value = String::new();
    let mut index = at + 1;
    loop {
        let rest = &text[index..];
        let Some(character) = rest.chars().next() else {
            return Err(ParseError::new(
                text.len(),
                ParseErrorReason::UnclosedString,
            ));
        };
        if character != '"' {
            value.push(character);
            index += character.len_utf8();
        } else if rest[1..].starts_with('"') {
            value.push('"');
            index += 2;
        } else {
            return Ok((Kind::Text(value), index + 1));
        }
    }
}

/// The token of the `structure-reference` whose `intra-table-reference` is at `at`, its table's
/// name `table` read before it: `structure-reference = [table-identifier],
/// intra-table-reference`, where `table-identifier = [book-prefix], table-name` and `table-name =
/// name`.
fn structured(text: &str, at: usize, table: Option<String>) -> Result<(Kind, usize), ParseError> {
    let (items, end) = intra_table(text, at)?;
    Ok((Kind::Structured(table, items), end))
}

/// The items of Excel's `[@...]` whose `@` ends before `at`, and the byte after its `]`: `[#This
/// Row]` and the `column-range` written after the `@`, when one is.
fn this_row(text: &str, at: usize) -> Result<(Vec<StructuredItem>, usize), ParseError> {
    let mut items = vec![StructuredItem::ThisRow];
    let end = if text[at..].starts_with(']') {
        at
    } else {
        let (range, range_end) = column_range(text, at)?;
        items.push(range);
        range_end
    };
    if text[end..].starts_with(']') {
        Ok((items, end + 1))
    } else {
        Err(unexpected(end))
    }
}

/// The token at `at`, which starts with `character`, and the byte after it. A `!` with no sheet
/// before it, as in a defined name's `!A1` and `!Rate` ([MS-OI29500] 3.2.3.1.4 lists `"!",
/// A1-reference` and `"!", name`), is read as a sheet's prefix is, its `!` kept in the text. The
/// grammar does not say which sheet it names: officekit takes the sheet of the cell that uses it.
fn token(text: &str, at: usize, character: char) -> Result<(Kind, usize), ParseError> {
    let single = match character {
        '&' => Kind::Infix(Infix::Concatenate),
        '(' => Kind::Open,
        ')' => Kind::Close,
        '*' => Kind::Infix(Infix::Multiply),
        '+' => Kind::Infix(Infix::Add),
        ',' => Kind::Comma,
        '-' => Kind::Infix(Infix::Subtract),
        '/' => Kind::Infix(Infix::Divide),
        ':' => Kind::Infix(Infix::Range),
        ';' => Kind::Semicolon,
        '=' => Kind::Infix(Infix::Equal),
        '^' => Kind::Infix(Infix::Power),
        '{' => Kind::BraceOpen,
        '}' => Kind::BraceClose,
        '%' => Kind::Percent,
        ' ' | '\n' | '\r' | '\t' => return Ok((Kind::Space, white_end(text, at))),
        '"' => return string_constant(text, at),
        '!' => return prefixed(text, at, at + 1),
        '#' => return error_constant(text, at),
        '\'' => return quoted(text, at),
        '<' | '>' => return Ok(comparison(text, at)),
        '.' | '0'..='9' => return numeric(text, at),
        _ if character.is_alphabetic() || matches!(character, '_' | '\\' | '$' | '[') => {
            return word(text, at);
        }
        _ => return Err(unexpected(at)),
    };
    Ok((single, at + 1))
}

/// The tokens of `text` from byte `start`.
pub(super) fn tokens(text: &str, start: usize) -> Result<Vec<Token>, ParseError> {
    let mut tokens = Vec::new();
    let mut at = start;
    while let Some(character) = text[at..].chars().next() {
        let (kind, end) = token(text, at, character)?;
        tokens.push(Token { at, kind });
        at = end;
    }
    Ok(tokens)
}

/// An unexpected character at `at`.
const fn unexpected(at: usize) -> ParseError {
    ParseError::new(at, ParseErrorReason::UnexpectedCharacter)
}

/// The token at `at` that starts with a letter, `_`, `\`, `$` or `[`: a reference or a name after
/// a sheet's prefix, a structured reference, a function's name and its `(`, whole rows or
/// columns, a cell, `TRUE` or `FALSE`, or a name. A name followed by `(` is a function call, and
/// one followed by `[` a table's name, even one with a cell's form.
fn word(text: &str, at: usize) -> Result<(Kind, usize), ParseError> {
    if let Some(after) = sheet_prefix(text, at) {
        return prefixed(text, at, after);
    }
    if text[at..].starts_with('[') {
        return structured(text, at, None);
    }
    let end = run_end(text, at);
    let run = &text[at..end];
    if is_name(run) && text[end..].starts_with('(') {
        return Ok((Kind::Function(run.to_owned()), end + 1));
    }
    if is_name(run) && text[end..].starts_with('[') {
        return structured(text, end, Some(run.to_owned()));
    }
    if let Some(span_end) = span(text, at) {
        return Ok((Kind::Reference(text[at..span_end].to_owned()), span_end));
    }
    if cell(run).is_some() {
        return Ok((Kind::Reference(run.to_owned()), end));
    }
    if !is_name(run) {
        return Err(unexpected(at));
    }
    let kind = if run.eq_ignore_ascii_case("TRUE") {
        Kind::Logical(true)
    } else if run.eq_ignore_ascii_case("FALSE") {
        Kind::Logical(false)
    } else {
        Kind::Name(run.to_owned())
    };
    Ok((kind, end))
}

/// The end of the white space at `at` between two tokens: spaces, line feeds, carriage returns and
/// tabs.
fn white_end(text: &str, at: usize) -> usize {
    at + text[at..].len() - text[at..].trim_start_matches([' ', '\n', '\r', '\t']).len()
}

/// Write `expression` into `text`; `grouped` inside grouping parentheses, where a comma is a
/// union, and `follow` the precedence of the operator written after it, 0 for none.
fn write(text: &mut String, expression: &Expression, grouped: bool, follow: usize) {
    match expression {
        Expression::Array(rows) => write_array(text, rows),
        Expression::Call { arguments, name } => {
            text.push_str(name);
            text.push('(');
            for (index, argument) in arguments.iter().enumerate() {
                if index > 0 {
                    text.push(',');
                }
                if let Some(given) = argument {
                    write(text, given, false, 0);
                }
            }
            text.push(')');
        }
        Expression::Error(value) => text.push_str(value.text()),
        Expression::Infix {
            left,
            operator,
            right,
        } => write_infix(text, left, *operator, right, grouped, follow),
        Expression::Logical(value) => text.push_str(if *value { "TRUE" } else { "FALSE" }),
        Expression::Name(name) | Expression::Reference(name) => text.push_str(name),
        Expression::Number(value) => write_number(text, *value),
        Expression::Postfix { operand, operator } => {
            let binding = precedence(Operator::Postfix(*operator));
            let around = parenthesized(operand, binding, false, binding);
            write_operand(text, operand, around, grouped, binding);
            text.push_str(operator.text());
        }
        Expression::Prefix { operand, operator } => {
            text.push_str(operator.text());
            let binding = precedence(Operator::Prefix(*operator));
            let around = parenthesized(operand, binding, true, 0);
            write_operand(text, operand, around, grouped, follow);
        }
        Expression::StructuredReference { items, table } => {
            write_structured(text, table.as_deref(), items);
        }
        Expression::Text(value) => {
            text.push('"');
            text.push_str(&value.replace('"', "\"\""));
            text.push('"');
        }
    }
}

/// Write the rows of an array constant into `text`.
fn write_array(text: &mut String, rows: &[Vec<Expression>]) {
    text.push('{');
    for (row_index, row) in rows.iter().enumerate() {
        if row_index > 0 {
            text.push(';');
        }
        for (index, item) in row.iter().enumerate() {
            if index > 0 {
                text.push(',');
            }
            write(text, item, false, 0);
        }
    }
    text.push('}');
}

/// Write a column's name into `text` in brackets.
fn write_bracketed(text: &mut String, name: &str) {
    text.push('[');
    write_column_name(text, name);
    text.push(']');
}

/// Write a column's name into `text`, an apostrophe before each `escape-column-character`.
pub(super) fn write_column_name(text: &mut String, name: &str) {
    for character in name.chars() {
        if is_column_escape(character) {
            text.push('\'');
        }
        text.push(character);
    }
}

/// Write `left`, `operator` and `right` into `text`. The left operand of `:` is put in
/// parentheses when the text on both sides of the `:` would read as one token, as `A:C` does.
fn write_infix(
    text: &mut String,
    left: &Expression,
    operator: Infix,
    right: &Expression,
    grouped: bool,
    follow: usize,
) {
    if operator == Infix::Union && !grouped {
        text.push('(');
        write_infix(text, left, operator, right, true, 0);
        text.push(')');
        return;
    }
    let binding = precedence(Operator::Infix(operator));
    let start = text.len();
    let around = parenthesized(left, binding, false, binding);
    write_operand(text, left, around, grouped, binding);
    let left_end = text.len();
    text.push_str(operator.text());
    let right_start = text.len();
    write_operand(
        text,
        right,
        parenthesized(right, binding, true, follow),
        grouped,
        follow,
    );
    if operator == Infix::Range
        && !around
        && !colon_stands(&text[start..left_end], &text[right_start..])
    {
        let right_text = text.split_off(right_start);
        text.truncate(start);
        write_operand(text, left, true, grouped, binding);
        text.push_str(operator.text());
        text.push_str(&right_text);
    }
}

/// Write an item of a structured reference into `text`: its keyword, or each column in brackets.
fn write_item(text: &mut String, item: &StructuredItem) {
    match item {
        StructuredItem::Column(name) => write_bracketed(text, name),
        StructuredItem::ColumnRange(first, last) => {
            write_bracketed(text, first);
            text.push(':');
            write_bracketed(text, last);
        }
        StructuredItem::All
        | StructuredItem::Data
        | StructuredItem::Headers
        | StructuredItem::ThisRow
        | StructuredItem::Totals => text.push_str(keyword_text(item).unwrap_or_default()),
    }
}

/// Write a number into `text`: the shorter of its plain and its exponent form.
fn write_number(text: &mut String, value: f64) {
    if !value.is_finite() {
        text.push_str(ErrorValue::Number.text());
        return;
    }
    let plain = format!("{value}");
    let exponent = format!("{value:E}");
    text.push_str(if exponent.len() < plain.len() {
        &exponent
    } else {
        &plain
    });
}

/// Write `operand` into `text`, in parentheses when `around`.
fn write_operand(
    text: &mut String,
    operand: &Expression,
    around: bool,
    grouped: bool,
    follow: usize,
) {
    if around {
        text.push('(');
        write(text, operand, true, 0);
        text.push(')');
    } else {
        write(text, operand, grouped, follow);
    }
}

/// Write a structured reference into `text`: `[@Column]` for `[#This Row]` and one column, a lone
/// keyword or column in one pair of brackets, and every other list of items in brackets around
/// them, parted by commas.
fn write_structured(text: &mut String, table: Option<&str>, items: &[StructuredItem]) {
    if let Some(name) = table {
        text.push_str(name);
    }
    match items {
        [StructuredItem::ThisRow, StructuredItem::Column(name)] => {
            text.push_str("[@");
            write_column_name(text, name);
            text.push(']');
        }
        [StructuredItem::Column(name)] => write_bracketed(text, name),
        [item] if keyword_text(item).is_some() => write_item(text, item),
        _ => {
            text.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    text.push(',');
                }
                write_item(text, item);
            }
            text.push(']');
        }
    }
}

/// Whether the `:` between `left` and `right` reads as the range operator rather than as part of
/// a token that spans it.
fn colon_stands(left: &str, right: &str) -> bool {
    let joined = format!("{left}:{right}");
    tokens(&joined, 0).is_ok_and(|tokens| {
        tokens
            .iter()
            .any(|token| token.at == left.len() && token.kind == Kind::Infix(Infix::Range))
    })
}
