//! A workbook's formulas (ECMA-376 Part 1, section 18.17): a formula's text read into a tree, the
//! tree written back as text, and what its references and names stand for in a [`Book`].
//!
//! A formula is worked out on demand by [`evaluate`] or a [`Calculation`], each function a line of
//! [`FUNCTIONS`]; [`Xlsx::recalculate`](super::Xlsx::recalculate) works out every formula of a
//! workbook and writes each value beside its formula.
//!
//! ```
//! use officekit::xlsx::formula::{Expression, Infix, parse, written};
//!
//! let tree = parse("SUM(C3:C4)*2")?;
//! let range = Expression::Infix {
//!     left: Box::new(Expression::Reference("C3".to_owned())),
//!     operator: Infix::Range,
//!     right: Box::new(Expression::Reference("C4".to_owned())),
//! };
//! let sum = Expression::Call {
//!     arguments: vec![Some(range)],
//!     name: "SUM".to_owned(),
//! };
//! assert_eq!(
//!     tree,
//!     Expression::Infix {
//!         left: Box::new(sum),
//!         operator: Infix::Multiply,
//!         right: Box::new(Expression::Number(2.0)),
//!     }
//! );
//! assert_eq!(written(&tree), "SUM(C3:C4)*2");
//! # Ok::<(), officekit::xlsx::formula::ParseError>(())
//! ```

mod book;
pub mod criteria;
mod dates;
mod evaluate;
#[cfg(test)]
mod fixture;
mod functions;
mod helpers;
mod logic;
mod lookups;
mod parse;
mod shared;
pub mod shift;
mod sums;
mod text;
pub mod value;
mod write;

pub use book::{
    Book, Code, Defined, Definition, Reference, References, Sheets, intersection, range,
    references, references_at, resolve, resolve_r1c1, structured, union,
};
pub(crate) use book::{same_column, same_name};
pub use evaluate::{Calculation, Given, Left, Why, evaluate, holds};
pub use functions::{Argument, Context, FUNCTIONS, Function, Ranges, Source, function};
pub use parse::{
    Expression, Infix, MAX_DEPTH, ParseError, ParseErrorReason, Postfix, Prefix, StructuredItem,
    parse, parse_defined_name, written,
};
pub use shared::{Array, Held, Reason, Record, moved, wrapped};
pub use value::{DateOrder, ErrorValue, Locale, Operand, Value};
pub use write::Recalculated;
pub(crate) use write::written as number_text;
pub(in crate::xlsx) use write::{apply, work};
