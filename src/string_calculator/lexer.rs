use std::iter::Peekable;
use std::str::Chars;

use crate::string_calculator::token::Token;

pub struct Lexer<'a> {
    input: Peekable<Chars<'a>>,
}

impl<'a> Lexer<'a> {
    pub fn new(input: &str) -> Self {
        // Remove spaces
        let input_no_spaces: &'a str = Box::leak(input.replace(' ', "").into_boxed_str());

        Lexer {
            input: input_no_spaces.chars().peekable(),
        }
    }

    fn next_token(&mut self) -> Token {
        match self.input.next() {
            Some(c) => match c {
                '0'..='9' => {
                    let mut num_str = c.to_string();
                    while let Some(&next_char) = self.input.peek() {
                        if next_char.is_ascii_digit() || next_char == '.' {
                            num_str.push(self.input.next().unwrap());
                        } else {
                            break;
                        }
                    }
                    Token::Number(num_str.parse::<f64>().unwrap())
                }
                '+' => Token::Plus,
                '-' => Token::Minus,
                '*' => Token::Multiply,
                '/' => Token::Divide,
                '^' => Token::Power,
                '%' => Token::Remain,
                '(' => Token::LeftParen,
                ')' => Token::RightParen,
                _ => panic!("Invalid character: {}", c),
            },
            None => Token::Eof,
        }
    }

    pub fn get_tokens(&mut self) -> Vec<Token> {
        let mut tokens = Vec::new();

        loop {
            let token = self.next_token();
            if token != Token::Eof {
                tokens.push(token);
            } else {
                break;
            }
        }

        tokens
    }
}
