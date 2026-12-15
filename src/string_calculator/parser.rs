use std::{iter::Peekable, slice::Iter};

use super::token::Token;

pub struct Parser<'a> {
    tokens_iter: Peekable<Iter<'a, Token>>,
}

impl<'a> Parser<'a> {
    pub fn new(tokens: &'a [Token]) -> Self {
        let tokens_iter: Peekable<Iter<'a, Token>> = tokens.iter().peekable();

        Parser { tokens_iter }
    }

    pub fn parse_expression(&mut self) -> f64 {
        let mut result = self.parse_term();

        while let Some(&token) = self.tokens_iter.peek() {
            match token {
                Token::Plus => {
                    self.tokens_iter.next();
                    result += self.parse_term();
                }
                Token::Minus => {
                    self.tokens_iter.next();
                    result -= self.parse_term();
                }
                _ => break,
            }
        }

        result
    }

    fn parse_term(&mut self) -> f64 {
        let mut result = self.parse_factor();

        while let Some(&token) = self.tokens_iter.peek() {
            match token {
                Token::Multiply => {
                    self.tokens_iter.next();
                    result *= self.parse_factor();
                }
                Token::Divide => {
                    self.tokens_iter.next();
                    result /= self.parse_factor();
                }
                Token::Power => {
                    self.tokens_iter.next();
                    result = result.powf(self.parse_factor());
                }
                Token::Remain => {
                    self.tokens_iter.next();
                    result %= self.parse_factor();
                }
                _ => break,
            }
        }

        result
    }

    fn parse_factor(&mut self) -> f64 {
        match self.tokens_iter.next() {
            Some(&Token::Number(value)) => value,
            Some(&Token::LeftParen) => {
                let expression_value = self.parse_expression();
                match self.tokens_iter.next() {
                    Some(&Token::RightParen) => expression_value,
                    _ => panic!("Expected ')' after expression"),
                }
            }
            _ => panic!("Unexpected token"),
        }
    }
}
