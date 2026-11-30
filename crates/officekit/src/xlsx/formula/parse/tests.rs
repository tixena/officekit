use super::{
    ErrorValue, Expression, Infix, MAX_DEPTH, ParseError, ParseErrorReason, Postfix, Prefix, parse,
    parse_defined_name, written,
};

/// Every formula of the tests, each read and written back.
const FORMULAS: [&str; 52] = [
    "SUM(C3:C4)",
    "1+2*3^2",
    "-2^2",
    "2^3^2",
    "50%*2",
    "A1&\"x\"=B1",
    "\"say \"\"hi\"\"\"",
    "TRUE",
    "#N/A",
    "1.5E-3",
    ".5",
    "{1,2;3,4}",
    "{-1,\"a\",TRUE}",
    "IF(A1,,2)",
    "NOW()",
    "SUM((A1:A2,C1:C2))",
    "SUM(A1:A2,C1:C2)",
    "A1:C3 B2:D4",
    "SUM( A1 , B1 )",
    "Sheet2!A1",
    "'My Sheet'!$A$1",
    "Jan:Mar!C3",
    "Rate*2",
    "Tax_2024",
    "A1B",
    "=SUM(A:A)/COUNT($1:$3)",
    "Sheet1!A:C",
    "Sheet1!#REF!",
    "[1]Sheet1!$A$1",
    "LOG10(100)+LOG10",
    "(1+2)*3",
    "1-(2-3)",
    "(1-2)-3",
    "-(A1:B1)",
    "A1:-B1",
    "(-A1):B1",
    "-(5%)",
    "(A):C",
    "(Jan):Mar!C3",
    "(1):(2)",
    "(A1,B1 C1)",
    "(A1 (B1,C1))",
    "2^-2%",
    "1<>2",
    "1<=2>=3",
    "'It''s'!A1",
    "_xlfn.XLOOKUP(A1,B:B,C:C)",
    "SUM (A1)",
    "1E21+0.1",
    "{1,#DIV/0!;-2.5,+3}",
    "+A1",
    "\"\"",
];

fn call(name: &str, arguments: Vec<Option<Expression>>) -> Expression {
    Expression::Call {
        arguments,
        name: name.to_owned(),
    }
}

fn infix(left: Expression, operator: Infix, right: Expression) -> Expression {
    Expression::Infix {
        left: Box::new(left),
        operator,
        right: Box::new(right),
    }
}

fn name(text: &str) -> Expression {
    Expression::Name(text.to_owned())
}

fn percent(operand: Expression) -> Expression {
    Expression::Postfix {
        operand: Box::new(operand),
        operator: Postfix::Percent,
    }
}

fn prefix(operator: Prefix, operand: Expression) -> Expression {
    Expression::Prefix {
        operand: Box::new(operand),
        operator,
    }
}

fn reference(text: &str) -> Expression {
    Expression::Reference(text.to_owned())
}

fn text(value: &str) -> Expression {
    Expression::Text(value.to_owned())
}

/// When `formula` reads, the tree written back reads as the same tree.
fn round_trip(formula: &str) {
    if let Ok(tree) = parse(formula) {
        let again = written(&tree);
        assert_eq!(parse(&again), Ok(tree), "{formula} was written {again}");
    }
}

#[test]
fn a_sum_is_a_call_with_one_range() {
    assert_eq!(
        parse("SUM(C3:C4)"),
        Ok(call(
            "SUM",
            vec![Some(infix(reference("C3"), Infix::Range, reference("C4")))]
        ))
    );
}

#[test]
fn operators_bind_by_the_section_s_table() {
    assert_eq!(
        parse("1+2*3^2"),
        Ok(infix(
            Expression::Number(1.0),
            Infix::Add,
            infix(
                Expression::Number(2.0),
                Infix::Multiply,
                infix(
                    Expression::Number(3.0),
                    Infix::Power,
                    Expression::Number(2.0)
                )
            )
        ))
    );
    assert_eq!(
        parse("-2^2"),
        Ok(infix(
            prefix(Prefix::Minus, Expression::Number(2.0)),
            Infix::Power,
            Expression::Number(2.0)
        ))
    );
    assert_eq!(
        parse("2^3^2"),
        Ok(infix(
            infix(
                Expression::Number(2.0),
                Infix::Power,
                Expression::Number(3.0)
            ),
            Infix::Power,
            Expression::Number(2.0)
        ))
    );
    assert_eq!(
        parse("50%*2"),
        Ok(infix(
            percent(Expression::Number(50.0)),
            Infix::Multiply,
            Expression::Number(2.0)
        ))
    );
    assert_eq!(
        parse("8/2*2-1+1"),
        Ok(infix(
            infix(
                infix(
                    infix(
                        Expression::Number(8.0),
                        Infix::Divide,
                        Expression::Number(2.0)
                    ),
                    Infix::Multiply,
                    Expression::Number(2.0)
                ),
                Infix::Subtract,
                Expression::Number(1.0)
            ),
            Infix::Add,
            Expression::Number(1.0)
        ))
    );
    assert_eq!(
        parse("-A1:B1%"),
        Ok(percent(prefix(
            Prefix::Minus,
            infix(reference("A1"), Infix::Range, reference("B1"))
        )))
    );
    assert_eq!(
        parse("(A1:B1,C1 D1)"),
        Ok(infix(
            infix(
                infix(reference("A1"), Infix::Range, reference("B1")),
                Infix::Union,
                reference("C1")
            ),
            Infix::Intersection,
            reference("D1")
        ))
    );
}

#[test]
fn joining_binds_before_comparing() {
    assert_eq!(
        parse("A1&\"x\"=B1"),
        Ok(infix(
            infix(reference("A1"), Infix::Concatenate, text("x")),
            Infix::Equal,
            reference("B1")
        ))
    );
    assert_eq!(
        parse("1<>2"),
        Ok(infix(
            Expression::Number(1.0),
            Infix::NotEqual,
            Expression::Number(2.0)
        ))
    );
    assert_eq!(
        parse("1<=2>=3"),
        Ok(infix(
            infix(
                Expression::Number(1.0),
                Infix::LessOrEqual,
                Expression::Number(2.0)
            ),
            Infix::GreaterOrEqual,
            Expression::Number(3.0)
        ))
    );
}

#[test]
fn two_double_quotes_are_one() {
    assert_eq!(parse("\"say \"\"hi\"\"\""), Ok(text("say \"hi\"")));
    assert_eq!(parse("\"\""), Ok(text("")));
}

#[test]
fn constants() {
    assert_eq!(parse("TRUE"), Ok(Expression::Logical(true)));
    assert_eq!(parse("false"), Ok(Expression::Logical(false)));
    assert_eq!(parse("True"), Ok(Expression::Logical(true)));
    assert_eq!(
        parse("#N/A"),
        Ok(Expression::Error(ErrorValue::NotAvailable))
    );
    assert_eq!(parse("1.5E-3"), Ok(Expression::Number(0.0015)));
    assert_eq!(parse(".5"), Ok(Expression::Number(0.5)));
    assert_eq!(parse("1."), Ok(Expression::Number(1.0)));
    assert_eq!(parse("2e+2"), Ok(Expression::Number(200.0)));
    for value in ErrorValue::ALL {
        assert_eq!(parse(value.text()), Ok(Expression::Error(value)));
    }
}

#[test]
fn array_constants_have_rows_and_items() {
    assert_eq!(
        parse("{1,2;3,4}"),
        Ok(Expression::Array(vec![
            vec![Expression::Number(1.0), Expression::Number(2.0)],
            vec![Expression::Number(3.0), Expression::Number(4.0)],
        ]))
    );
    assert_eq!(
        parse("{-1,\"a\",TRUE}"),
        Ok(Expression::Array(vec![vec![
            prefix(Prefix::Minus, Expression::Number(1.0)),
            text("a"),
            Expression::Logical(true),
        ]]))
    );
    assert_eq!(
        parse("{ #N/A ; +2 }"),
        Ok(Expression::Array(vec![
            vec![Expression::Error(ErrorValue::NotAvailable)],
            vec![prefix(Prefix::Plus, Expression::Number(2.0))],
        ]))
    );
}

#[test]
fn an_array_constant_holds_constants_in_rows_of_one_length() {
    assert_eq!(
        parse("{1,2;3}"),
        Err(ParseError::new(6, ParseErrorReason::UnexpectedCharacter))
    );
    assert_eq!(
        parse("{1;2,3}"),
        Err(ParseError::new(4, ParseErrorReason::UnexpectedCharacter))
    );
    assert_eq!(
        parse("{A1}"),
        Err(ParseError::new(1, ParseErrorReason::UnexpectedCharacter))
    );
    assert_eq!(
        parse("{- 1}"),
        Err(ParseError::new(2, ParseErrorReason::UnexpectedCharacter))
    );
    assert_eq!(
        parse("{-\"a\"}"),
        Err(ParseError::new(2, ParseErrorReason::UnexpectedCharacter))
    );
    assert_eq!(
        parse("{{1}}"),
        Err(ParseError::new(1, ParseErrorReason::UnexpectedCharacter))
    );
}

#[test]
fn an_argument_left_empty_is_none() {
    assert_eq!(
        parse("IF(A1,,2)"),
        Ok(call(
            "IF",
            vec![Some(reference("A1")), None, Some(Expression::Number(2.0))]
        ))
    );
    assert_eq!(parse("NOW()"), Ok(call("NOW", Vec::new())));
    assert_eq!(parse("F( , )"), Ok(call("F", vec![None, None])));
}

#[test]
fn a_comma_in_grouping_parentheses_is_a_union() {
    let first = infix(reference("A1"), Infix::Range, reference("A2"));
    let second = infix(reference("C1"), Infix::Range, reference("C2"));
    assert_eq!(
        parse("SUM((A1:A2,C1:C2))"),
        Ok(call(
            "SUM",
            vec![Some(infix(first.clone(), Infix::Union, second.clone()))]
        ))
    );
    assert_eq!(
        parse("SUM(A1:A2,C1:C2)"),
        Ok(call("SUM", vec![Some(first), Some(second)]))
    );
    assert_eq!(
        parse("A1,B1"),
        Err(ParseError::new(2, ParseErrorReason::UnexpectedCharacter))
    );
}

#[test]
fn a_comma_at_the_top_of_a_defined_name_is_a_union() {
    let titles = infix(
        reference("Sheet1!$A:$A"),
        Infix::Union,
        reference("Sheet1!$1:$1"),
    );
    let areas = infix(
        infix(reference("D3"), Infix::Range, reference("D5")),
        Infix::Union,
        infix(reference("E12"), Infix::Range, reference("F15")),
    );
    for (text, tree) in [
        ("Sheet1!$A:$A,Sheet1!$1:$1", titles),
        ("D3:D5,E12:F15", areas),
    ] {
        assert_eq!(parse_defined_name(text), Ok(tree.clone()));
        assert_eq!(
            parse(text),
            Err(ParseError::new(
                text.find(',').unwrap_or_default(),
                ParseErrorReason::UnexpectedCharacter
            ))
        );
        let again = written(&tree);
        assert_eq!(parse_defined_name(&again), Ok(tree.clone()));
        assert_eq!(parse(&again), Ok(tree));
    }
    assert_eq!(
        parse("Sheet1!$A:$A,Sheet1!$1:$1"),
        Err(ParseError::new(12, ParseErrorReason::UnexpectedCharacter))
    );
}

#[test]
fn a_comma_in_a_call_of_a_defined_name_still_parts_arguments() {
    assert_eq!(
        parse_defined_name("SUM(A1,B1)"),
        Ok(call(
            "SUM",
            vec![Some(reference("A1")), Some(reference("B1"))]
        ))
    );
    assert_eq!(parse_defined_name("SUM(A1,B1)"), parse("SUM(A1,B1)"));
}

#[test]
fn a_defined_name_reads_what_a_cell_reads() {
    for formula in FORMULAS {
        assert_eq!(parse_defined_name(formula), parse(formula), "{formula}");
    }
}

#[test]
fn a_space_between_references_is_an_intersection() {
    assert_eq!(
        parse("A1:C3 B2:D4"),
        Ok(infix(
            infix(reference("A1"), Infix::Range, reference("C3")),
            Infix::Intersection,
            infix(reference("B2"), Infix::Range, reference("D4"))
        ))
    );
    assert_eq!(
        parse("SUM( A1 , B1 )"),
        Ok(call(
            "SUM",
            vec![Some(reference("A1")), Some(reference("B1"))]
        ))
    );
    assert_eq!(
        parse(" A1 + 1 "),
        Ok(infix(reference("A1"), Infix::Add, Expression::Number(1.0)))
    );
    assert_eq!(
        parse("SUM (A1)"),
        Ok(infix(name("SUM"), Infix::Intersection, reference("A1")))
    );
    assert_eq!(
        parse("A1 (1+2)"),
        Err(ParseError::new(3, ParseErrorReason::UnexpectedCharacter))
    );
    assert_eq!(
        parse("(1) (2)"),
        Err(ParseError::new(4, ParseErrorReason::UnexpectedCharacter))
    );
    assert_eq!(
        parse("A1 1"),
        Err(ParseError::new(3, ParseErrorReason::UnexpectedCharacter))
    );
}

#[test]
fn a_reference_keeps_its_text() {
    assert_eq!(parse("Sheet2!A1"), Ok(reference("Sheet2!A1")));
    assert_eq!(parse("'My Sheet'!$A$1"), Ok(reference("'My Sheet'!$A$1")));
    assert_eq!(parse("Jan:Mar!C3"), Ok(reference("Jan:Mar!C3")));
    assert_eq!(parse("'It''s'!A1"), Ok(reference("'It''s'!A1")));
    assert_eq!(parse("Sheet1!A:C"), Ok(reference("Sheet1!A:C")));
    assert_eq!(parse("Sheet1!#REF!"), Ok(reference("Sheet1!#REF!")));
    assert_eq!(parse("[1]Sheet1!$A$1"), Ok(reference("[1]Sheet1!$A$1")));
    assert_eq!(parse("$1:$3"), Ok(reference("$1:$3")));
    assert_eq!(parse("a:xfd"), Ok(reference("a:xfd")));
    assert_eq!(parse("Sheet1!Total"), Ok(name("Sheet1!Total")));
    assert_eq!(
        parse("Sheet1!A1:B2"),
        Ok(infix(reference("Sheet1!A1"), Infix::Range, reference("B2")))
    );
}

#[test]
fn a_name_is_no_reference() {
    assert_eq!(
        parse("Rate*2"),
        Ok(infix(
            name("Rate"),
            Infix::Multiply,
            Expression::Number(2.0)
        ))
    );
    assert_eq!(parse("Tax_2024"), Ok(name("Tax_2024")));
    assert_eq!(parse("A1B"), Ok(name("A1B")));
    assert_eq!(parse("XFE1"), Ok(name("XFE1")));
    assert_eq!(parse("A1048577"), Ok(name("A1048577")));
    assert_eq!(parse("\\Path.To"), Ok(name("\\Path.To")));
    assert_eq!(
        parse("A:B1"),
        Ok(infix(name("A"), Infix::Range, reference("B1")))
    );
}

#[test]
fn a_name_followed_by_a_parenthesis_is_a_function_call() {
    assert_eq!(
        parse("LOG10(100)+LOG10"),
        Ok(infix(
            call("LOG10", vec![Some(Expression::Number(100.0))]),
            Infix::Add,
            reference("LOG10")
        ))
    );
    assert_eq!(
        parse("_xlfn.XLOOKUP(A1,B:B,C:C)"),
        Ok(call(
            "_xlfn.XLOOKUP",
            vec![
                Some(reference("A1")),
                Some(reference("B:B")),
                Some(reference("C:C"))
            ]
        ))
    );
    assert_eq!(parse("TRUE()"), Ok(call("TRUE", Vec::new())));
}

#[test]
fn a_leading_equals_sign_is_dropped() {
    assert_eq!(parse("=A1"), parse("A1"));
    assert_eq!(
        parse("==A1"),
        Err(ParseError::new(1, ParseErrorReason::UnexpectedCharacter))
    );
}

#[test]
fn every_tree_is_written_back() {
    for formula in FORMULAS {
        let tree = parse(formula).unwrap();
        let again = written(&tree);
        assert_eq!(parse(&again), Ok(tree), "{formula} was written {again}");
    }
}

#[test]
fn parentheses_are_written_only_where_the_precedence_needs_them() {
    let cases = [
        ("(1+2)*3", "(1+2)*3"),
        ("((1))+(2)", "1+2"),
        ("1-(2-3)", "1-(2-3)"),
        ("(1-2)-3", "1-2-3"),
        ("A1:-B1", "A1:-B1"),
        ("(-A1):B1", "(-A1):B1"),
        ("-(5%)", "-(5%)"),
        ("(-5)%", "-5%"),
        ("(2^3)^2", "2^3^2"),
        ("2^(3^2)", "2^(3^2)"),
        ("(A):C", "(A):C"),
        ("A:(C)", "(A):C"),
        ("SUM((A1,B1))", "SUM((A1,B1))"),
        ("((A1,B1) C1)", "(A1,B1) C1"),
        ("=A1 & \"x\"", "A1&\"x\""),
        ("\"say \"\"hi\"\"\"", "\"say \"\"hi\"\"\""),
        ("1E21+0.1", "1E21+0.1"),
        ("100", "100"),
        ("true", "TRUE"),
        ("IF(A1,,2)", "IF(A1,,2)"),
        ("{ 1 , -2 ; 3 , 4 }", "{1,-2;3,4}"),
    ];
    for (formula, expected) in cases {
        assert_eq!(written(&parse(formula).unwrap()), expected, "{formula}");
    }
}

#[test]
fn an_error_says_where_reading_stopped() {
    assert_eq!(
        parse("SUM("),
        Err(ParseError::new(4, ParseErrorReason::UnclosedParenthesis))
    );
    assert_eq!(
        parse("\"abc"),
        Err(ParseError::new(4, ParseErrorReason::UnclosedString))
    );
    assert_eq!(
        parse("1+"),
        Err(ParseError::new(2, ParseErrorReason::OperatorWithoutOperand))
    );
    assert_eq!(
        parse("{1,2"),
        Err(ParseError::new(4, ParseErrorReason::UnclosedBrace))
    );
    assert_eq!(
        parse("(1"),
        Err(ParseError::new(2, ParseErrorReason::UnclosedParenthesis))
    );
    assert_eq!(
        parse("SUM(1,"),
        Err(ParseError::new(6, ParseErrorReason::UnclosedParenthesis))
    );
    assert_eq!(
        parse("1*/2"),
        Err(ParseError::new(2, ParseErrorReason::OperatorWithoutOperand))
    );
    assert_eq!(
        parse("1E"),
        Err(ParseError::new(2, ParseErrorReason::NotANumber))
    );
    assert_eq!(
        parse("1E999"),
        Err(ParseError::new(0, ParseErrorReason::NotANumber))
    );
    assert_eq!(
        parse("'Sheet"),
        Err(ParseError::new(6, ParseErrorReason::UnclosedString))
    );
    assert_eq!(
        parse(""),
        Err(ParseError::new(0, ParseErrorReason::UnexpectedCharacter))
    );
    assert_eq!(
        parse("#n/a"),
        Err(ParseError::new(0, ParseErrorReason::UnexpectedCharacter))
    );
    assert_eq!(
        parse("SUM(1))"),
        Err(ParseError::new(6, ParseErrorReason::UnexpectedCharacter))
    );
    assert_eq!(
        parse("A1\t+1"),
        Err(ParseError::new(2, ParseErrorReason::UnexpectedCharacter))
    );
    assert_eq!(
        ParseError::new(4, ParseErrorReason::UnclosedParenthesis).to_string(),
        "the formula cannot be read at byte 4: an unclosed parenthesis"
    );
}

#[test]
fn a_formula_deeper_than_the_bound_is_an_error() {
    let deepest = format!("{}1", "-".repeat(MAX_DEPTH - 1));
    assert_eq!(parse(&deepest).map(|tree| written(&tree)), Ok(deepest));
    let deeper = format!("{}1", "-".repeat(MAX_DEPTH));
    assert_eq!(
        parse(&deeper),
        Err(ParseError::new(MAX_DEPTH, ParseErrorReason::TooDeep))
    );

    let longest = format!("1{}", "+1".repeat(MAX_DEPTH - 1));
    assert_eq!(
        parse(&longest).map(|tree| written(&tree)),
        Ok(longest.clone())
    );
    let longer = format!("{longest}+1");
    assert_eq!(
        parse(&longer),
        Err(ParseError::new(longest.len(), ParseErrorReason::TooDeep))
    );

    let nested = format!(
        "{}1{}",
        "(".repeat(MAX_DEPTH - 1),
        ")".repeat(MAX_DEPTH - 1)
    );
    assert_eq!(parse(&nested), Ok(Expression::Number(1.0)));
    let deeper_nested = format!("{}1{}", "(".repeat(MAX_DEPTH), ")".repeat(MAX_DEPTH));
    assert_eq!(
        parse(&deeper_nested),
        Err(ParseError::new(MAX_DEPTH, ParseErrorReason::TooDeep))
    );

    let calls = format!("{}1{}", "F(".repeat(MAX_DEPTH), ")".repeat(MAX_DEPTH));
    assert_eq!(
        parse(&calls),
        Err(ParseError::new(2 * MAX_DEPTH, ParseErrorReason::TooDeep))
    );
}

#[test]
fn no_text_makes_reading_panic() {
    for formula in FORMULAS {
        for (end, _) in formula.char_indices() {
            round_trip(&formula[..end]);
        }
    }

    let pieces = [
        "(", ")", "\"", "'", "{", "}", ",", ";", " ", "-", "+", "%", ":", "!", "#", "A", "1", ".",
        "E", "$", "[", "]", "^", "<", ">", "=", "\u{e9}", "#REF!", "TRUE", "S(",
    ];
    for first in pieces {
        round_trip(first);
        for second in pieces {
            round_trip(&format!("{first}{second}"));
            for third in pieces {
                round_trip(&format!("{first}{second}{third}"));
            }
        }
    }

    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    for _ in 0..4000_u32 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let length = usize::try_from(state % 24).unwrap();
        let mut bytes = Vec::with_capacity(length);
        for _ in 0..length {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let byte = u8::try_from(state >> 56_u32).unwrap();
            bytes.push(if (state >> 32_u32).is_multiple_of(2) {
                byte
            } else {
                b"()\"'{},; -+%:!#A1.E$[]^<>=&*/"[usize::from(byte % 29)]
            });
        }
        round_trip(&String::from_utf8_lossy(&bytes));
    }
}
