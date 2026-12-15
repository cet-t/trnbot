use crate::string_calculator::{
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
    let binding = lexer.get_tokens().unwrap();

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
