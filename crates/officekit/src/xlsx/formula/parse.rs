//! A formula's text read into a tree by the grammar of section 18.17.2, and the tree written back.

#[cfg(test)]
mod tests;

use core::{fmt, mem};

use crate::xlsx::reference::{area, cell};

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

/// An `error-constant` (section 18.17.2.1), each of the production's; section 18.17.3 gives what
/// each means.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ErrorValue {
    /// `#DIV/0!`.
    DivideByZero,
    /// `#GETTING_DATA`.
    GettingData,
    /// `#NAME?`.
    Name,
    /// `#N/A`.
    NotAvailable,
    /// `#NULL!`.
    Null,
    /// `#NUM!`.
    Number,
    /// `#REF!`.
    Reference,
    /// `#VALUE!`.
    Value,
}

impl ErrorValue {
    /// Every error value, in the production's order.
    pub const ALL: [Self; 8] = [
        Self::DivideByZero,
        Self::NotAvailable,
        Self::Name,
        Self::Null,
        Self::Number,
        Self::Reference,
        Self::Value,
        Self::GettingData,
    ];

    /// The constant as a formula writes it, such as `#N/A`.
    #[must_use = "this only returns the value"]
    pub const fn text(self) -> &'static str {
        match self {
            Self::DivideByZero => "#DIV/0!",
            Self::GettingData => "#GETTING_DATA",
            Self::Name => "#NAME?",
            Self::NotAvailable => "#N/A",
            Self::Null => "#NULL!",
            Self::Number => "#NUM!",
            Self::Reference => "#REF!",
            Self::Value => "#VALUE!",
        }
    }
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
enum Kind {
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
    /// One space or more.
    Space,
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
            | Kind::Space => return Err(unexpected(at)),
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
            Kind::Function(_) | Kind::Name(_) | Kind::Open | Kind::Reference(_)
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

/// A token of a formula and the byte it starts at.
#[derive(Clone, Debug, PartialEq)]
struct Token {
    at: usize,
    kind: Kind,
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

/// Whether `expression` can be a reference: a reference, a name, a call, or a reference
/// operator's result.
const fn can_be_reference(expression: &Expression) -> bool {
    match expression {
        Expression::Call {
            arguments: _arguments,
            name: _name,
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

/// Whether `run` is a `name`'s characters: `name-start-character, [ name-characters ]`, where
/// `name-start-character = letter | underscore | backslash` and `name-character = letter |
/// decimal-digit | underscore | full-stop`. A letter is any alphabetic character, as a sheet's
/// name may hold.
fn is_name(run: &str) -> bool {
    let mut characters = run.chars();
    characters
        .next()
        .is_some_and(|first| first.is_alphabetic() || matches!(first, '_' | '\\'))
        && characters.all(|character| character.is_alphanumeric() || matches!(character, '_' | '.'))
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
/// `#REF!`, whole rows or columns, a cell, or a name.
fn prefixed(text: &str, start: usize, after: usize) -> Result<(Kind, usize), ParseError> {
    let reference_end = if text[after..].starts_with(ErrorValue::Reference.text()) {
        after + ErrorValue::Reference.text().len()
    } else if let Some(span_end) = span(text, after) {
        span_end
    } else {
        let run = run_end(text, after);
        if cell(&text[after..run]).is_none() {
            return if is_name(&text[after..run]) {
                Ok((Kind::Name(text[start..run].to_owned()), run))
            } else {
                Err(unexpected(after))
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
fn sheet_prefix(text: &str, at: usize) -> Option<usize> {
    let mut index = at;
    if text[index..].starts_with('[') {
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
    if end > index && text[end..].starts_with(':') {
        let second = sheet_name_end(text, end + 1);
        if second > end + 1 && text[second..].starts_with('!') {
            end = second;
        }
    }
    (text[end..].starts_with('!') && end > at).then_some(end + 1)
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

/// The token at `at`, which starts with `character`, and the byte after it.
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
        ' ' => {
            return Ok((
                Kind::Space,
                at + text[at..].len() - text[at..].trim_start_matches(' ').len(),
            ));
        }
        '"' => return string_constant(text, at),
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
fn tokens(text: &str, start: usize) -> Result<Vec<Token>, ParseError> {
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
/// a sheet's prefix, a function's name and its `(`, whole rows or columns, a cell, `TRUE` or
/// `FALSE`, or a name. A name followed by `(` is a function call, even one with a cell's form.
fn word(text: &str, at: usize) -> Result<(Kind, usize), ParseError> {
    if let Some(after) = sheet_prefix(text, at) {
        return prefixed(text, at, after);
    }
    let end = run_end(text, at);
    let run = &text[at..end];
    if is_name(run) && text[end..].starts_with('(') {
        return Ok((Kind::Function(run.to_owned()), end + 1));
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
