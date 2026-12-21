use std::f64::consts::PI;

use crate::string_calculator::{
    builtin::{Constant as BuiltinConstant, Function as BuiltinFunction},
    lexer::{Lexer, LexerToken::*},
    parser::TokenParser,
};

#[test]
fn test_lexer() {
    let input = "3.2 + 5 * (10 - 2) / 2";

    let expected_tokens = vec![
        Number(3.2),
        Plus,
        Number(5.0),
        Multiply,
        LeftParen,
        Number(10.0),
        Minus,
        Number(2.0),
        RightParen,
        Divide,
        Number(2.0),
    ];

    let mut lexer = Lexer::new(input);

    let actual_tokens = lexer.get_tokens().unwrap();

    assert_eq!(actual_tokens, expected_tokens);
}

fn parse(input: &str) -> Option<f64> {
    let mut lexer = Lexer::new(input);
    let binding = lexer.get_tokens()?;

    let mut parser = TokenParser::new(&binding);

    parser.parse_expression().ok()
}

#[test]
fn test_parser() {
    let inputs = [
        "3.2 + 5 * (10 - (2 + 3))",
        "32 - 7 * (104 / 2 + 3)",
        "6 * 4 - (10 - 2) / 2",
        "((312) + 32 * 0.5) - 14 / 2",
        "2^8 - 1",
        "10 % 3",
    ];

    let expected_answers = [28.2, -353.0, 20.0, 321.0, 255.0, 1.0];

    for (input, expected_answer) in inputs.iter().zip(expected_answers.iter()) {
        assert_eq!(expected_answer, &parse(input).unwrap());
    }
}

#[test]
fn test_lexer_factorial() {
    let input = "5! + (2 + 1)!!";
    let expected_tokens = vec![
        Number(5.0),
        Factorial,
        Plus,
        LeftParen,
        Number(2.0),
        Plus,
        Number(1.0),
        RightParen,
        Factorial,
        Factorial,
    ];

    let mut lexer = Lexer::new(input);
    let actual_tokens = lexer.get_tokens().unwrap();

    assert_eq!(actual_tokens, expected_tokens);
}

#[test]
fn test_parser_factorial() {
    let cases = [
        ("0!", 1.0),
        ("1!", 1.0),
        ("5!", 120.0),
        ("(2 + 3)!", 120.0),
        ("3! + 4!", 30.0),
        ("2 * 3!", 12.0),
        ("2^3!", 64.0),
        ("3!^2", 36.0),
        ("10 % 3!", 4.0),
        ("0!!", 1.0),
        ("1!!", 1.0),
        ("3!!", 3.0),
        ("4!!", 8.0),
        ("5!!", 15.0),
        ("6!!", 48.0),
        ("7!!", 105.0),
        ("5!!!", 10.0),
        ("6!!!", 18.0),
        ("(3!)!", 720.0),
        ("(3!)!!", 48.0),
        ("(3!!)!", 6.0),
        ("-3!!", -3.0),
        ("171!", f64::INFINITY),
        ("302!!", f64::INFINITY),
        ("1000000000!", f64::INFINITY),
        ("1000000000!!", f64::INFINITY),
    ];

    for (input, expected) in cases {
        assert_eq!(parse(input), Some(expected), "failed for input: {input}");
    }

    assert!(parse("170!").unwrap().is_finite());
    assert!(parse("300!!").unwrap().is_finite());
}

#[test]
fn test_parser_factorial_errors() {
    for input in ["(0 - 1)!", "(-3)!", "(-3)!!", "2.5!", "2.5!!", "!5"] {
        assert!(parse(input).is_none(), "expected error for input: {input}");
    }
}

fn assert_approx_eq(actual: f64, expected: f64, input: &str) {
    assert!(
        (actual - expected).abs() < 1e-12,
        "failed for input: {input} (actual: {actual}, expected: {expected})"
    );
}

#[test]
fn test_lexer_trig_and_pi() {
    let input = "sin(pi / 2) + COS(0) + tan(0) + asin(1) + acos(0) + atan(1)";
    let expected_tokens = vec![
        Function(BuiltinFunction::Sin),
        LeftParen,
        Constant(BuiltinConstant::Pi),
        Divide,
        Number(2.0),
        RightParen,
        Plus,
        Function(BuiltinFunction::Cos),
        LeftParen,
        Number(0.0),
        RightParen,
        Plus,
        Function(BuiltinFunction::Tan),
        LeftParen,
        Number(0.0),
        RightParen,
        Plus,
        Function(BuiltinFunction::Asin),
        LeftParen,
        Number(1.0),
        RightParen,
        Plus,
        Function(BuiltinFunction::Acos),
        LeftParen,
        Number(0.0),
        RightParen,
        Plus,
        Function(BuiltinFunction::Atan),
        LeftParen,
        Number(1.0),
        RightParen,
    ];

    let mut lexer = Lexer::new(input);
    assert_eq!(lexer.get_tokens().unwrap(), expected_tokens);

    let mut pi_lexer = Lexer::new("sin(π / 2)");
    assert_eq!(
        pi_lexer.get_tokens().unwrap(),
        vec![
            Function(BuiltinFunction::Sin),
            LeftParen,
            Constant(BuiltinConstant::Pi),
            Divide,
            Number(2.0),
            RightParen,
        ]
    );

    for unknown in [
        "arcsin(0.5)",
        "arccos(0.5)",
        "arctan(1)",
        "hello",
        "piano",
        "single",
        "foo(1)",
    ] {
        let mut lexer = Lexer::new(unknown);
        assert!(
            lexer.get_tokens().is_none(),
            "expected unknown identifier to fail lexing: {unknown}"
        );
    }
}

#[test]
fn test_parser_implicit_mul_and_parenless_calls() {
    let cases = [
        ("2π", 2.0 * PI),
        ("2pi", 2.0 * PI),
        ("2 pi", 2.0 * PI),
        ("-2π", -2.0 * PI),
        ("2(3 + 4)", 14.0),
        ("(1 + 2)(3 + 4)", 21.0),
        ("3!π", 6.0 * PI),
        ("3!(2 + 1)", 18.0),
        ("2π^2", 2.0 * PI * PI),
        ("(2π)^2", 4.0 * PI * PI),
        ("2^3π", 8.0 * PI),
        ("1 / 2π", 1.0 / (2.0 * PI)),
        ("π / 2π", 0.5),
        ("sinπ", 0.0),
        ("sinpi", 0.0),
        ("sin pi", 0.0),
        ("cosπ", -1.0),
        ("cospi", -1.0),
        ("sin2π", 0.0),
        ("sin 2π", 0.0),
        ("cos2π", 1.0),
        ("sin0", 0.0),
        ("cos0", 1.0),
        ("sin -π", 0.0),
        ("cos -π", -1.0),
        ("2sin(π / 2)", 2.0),
        ("2cosπ", -2.0),
        ("sin(π / 2)cos(0)", 1.0),
        ("cos0 sin(π / 2)", 1.0),
        ("cosπ cosπ", 1.0),
        ("sinπ + cos0", 1.0),
        ("cosπ / 2", -0.5),
        ("sin cos 0", 1.0_f64.sin()),
        ("asin sin 0.5", 0.5),
        ("2^-3", 0.125),
        ("2^3^2", 512.0),
    ];

    for (input, expected) in cases {
        let actual = parse(input).unwrap_or_else(|| panic!("failed to parse: {input}"));
        assert_approx_eq(actual, expected, input);
    }
}

#[test]
fn test_parser_trig_and_inverse() {
    let cases = [
        ("pi", PI),
        ("π", PI),
        ("sin(0)", 0.0),
        ("sin(pi / 2)", 1.0),
        ("sin(π / 2)", 1.0),
        ("sin(-pi / 2)", -1.0),
        ("sin(-π / 2)", -1.0),
        ("sin(pi / 6)", 0.5),
        ("cos(0)", 1.0),
        ("cos(pi)", -1.0),
        ("cos(π)", -1.0),
        ("cos(pi / 3)", 0.5),
        ("tan(0)", 0.0),
        ("tan(pi / 4)", 1.0),
        ("tan(π / 4)", 1.0),
        ("asin(0)", 0.0),
        ("asin(0.5)", PI / 6.0),
        ("asin(1)", PI / 2.0),
        ("asin(-1)", -PI / 2.0),
        ("acos(1)", 0.0),
        ("acos(0)", PI / 2.0),
        ("acos(-1)", PI),
        ("atan(0)", 0.0),
        ("atan(1)", PI / 4.0),
        ("atan(-1)", -PI / 4.0),
        ("asin(sin(0.5))", 0.5),
        ("acos(cos(1.2))", 1.2),
        ("atan(tan(0.7))", 0.7),
        ("-sin(pi / 2)", -1.0),
        ("-3!", -6.0),
        ("sin(0)!", 1.0),
        ("(2 * cos(0) + 1)!", 6.0),
    ];

    for (input, expected) in cases {
        let actual = parse(input).unwrap_or_else(|| panic!("failed to parse: {input}"));
        assert_approx_eq(actual, expected, input);
    }
}

#[test]
fn test_parser_trig_errors() {
    for input in [
        "asin(1.5)",
        "asin(-1.5)",
        "acos(2)",
        "acos(-2)",
        "sin()",
        "sin(1, 2)",
        "sin(1",
        "sin",
        "sin+",
        "1 2",
        "π 2",
        "1.2.3",
        "1 + 2)",
        "5!3",
    ] {
        assert!(parse(input).is_none(), "expected error for input: {input}");
    }
}
