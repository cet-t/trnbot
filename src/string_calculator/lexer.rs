use std::iter::Peekable;
use std::str::Chars;

use super::builtin::{Constant, Function};

#[derive(Debug, PartialEq, Clone)]
pub enum LexerToken {
    Number(f64),
    Constant(Constant),
    Function(Function),
    Plus,
    Minus,
    Multiply,
    Divide,
    Power,
    Remain,
    Factorial,
    Comma,
    LeftParen,
    RightParen,
}

pub struct Lexer<'a> {
    input: Peekable<Chars<'a>>,
}

impl<'a> Lexer<'a> {
    pub fn new(input: &'a str) -> Self {
        Lexer {
            input: input.chars().peekable(),
        }
    }

    fn next_tokens(&mut self, tokens: &mut Vec<LexerToken>) -> anyhow::Result<bool> {
        while let Some(&c) = self.input.peek() {
            if c.is_whitespace() {
                self.input.next();
            } else {
                break;
            }
        }

        let Some(c) = self.input.next() else {
            return Ok(false);
        };

        match c {
            '0'..='9' => {
                let mut num_str = c.to_string();
                while let Some(&next_char) = self.input.peek() {
                    if next_char.is_ascii_digit() || next_char == '.' {
                        num_str.push(self.input.next().unwrap());
                    } else {
                        break;
                    }
                }
                tokens.push(LexerToken::Number(num_str.parse::<f64>()?));
            }
            'a'..='z' | 'A'..='Z' => {
                let mut ident = c.to_ascii_lowercase().to_string();
                while let Some(&next_char) = self.input.peek() {
                    if next_char.is_ascii_alphabetic() {
                        ident.push(self.input.next().unwrap().to_ascii_lowercase());
                    } else {
                        break;
                    }
                }

                if let Some(ident_tokens) = tokenize_ident(&ident) {
                    tokens.extend(ident_tokens);
                } else {
                    anyhow::bail!("Unknown identifier: {}", ident);
                }
            }
            '+' => tokens.push(LexerToken::Plus),
            '-' => tokens.push(LexerToken::Minus),
            '*' => tokens.push(LexerToken::Multiply),
            '/' => tokens.push(LexerToken::Divide),
            '^' => tokens.push(LexerToken::Power),
            '%' => tokens.push(LexerToken::Remain),
            '!' => tokens.push(LexerToken::Factorial),
            ',' => tokens.push(LexerToken::Comma),
            '(' => tokens.push(LexerToken::LeftParen),
            ')' => tokens.push(LexerToken::RightParen),
            _ => {
                let mut buf = [0u8; 4];
                if let Some(constant) = Constant::from_name(c.encode_utf8(&mut buf)) {
                    tokens.push(LexerToken::Constant(constant));
                } else {
                    anyhow::bail!("Invalid character: {}", c);
                }
            }
        }

        Ok(true)
    }

    pub fn get_tokens(&mut self) -> Option<Vec<LexerToken>> {
        let mut tokens = Vec::new();

        while self.next_tokens(&mut tokens).ok()? {}

        Some(tokens)
    }
}

fn tokenize_ident(ident: &str) -> Option<Vec<LexerToken>> {
    let mut tokens = Vec::new();
    let mut rest = ident;

    while !rest.is_empty() {
        let mut matched = None;
        for end in (1..=rest.len()).rev() {
            let prefix = &rest[..end];
            if let Some(func) = Function::from_name(prefix) {
                matched = Some((end, LexerToken::Function(func)));
                break;
            }
            if let Some(constant) = Constant::from_name(prefix) {
                matched = Some((end, LexerToken::Constant(constant)));
                break;
            }
        }

        let (end, token) = matched?;
        tokens.push(token);
        rest = &rest[end..];
    }

    Some(tokens)
}
