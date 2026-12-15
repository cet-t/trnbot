use std::{iter::Peekable, slice::Iter};

use super::lexer::LexerToken;

pub struct TokenParser<'a> {
    tokens_iter: Peekable<Iter<'a, LexerToken>>,
}

impl<'a> TokenParser<'a> {
    pub fn new(tokens: &'a [LexerToken]) -> Self {
        let tokens_iter: Peekable<Iter<'a, LexerToken>> = tokens.iter().peekable();

        TokenParser { tokens_iter }
    }

    pub fn parse_expression(&mut self) -> anyhow::Result<f64> {
        let mut result = self.parse_term()?;

        while let Some(&token) = self.tokens_iter.peek() {
            match token {
                LexerToken::Plus => {
                    self.tokens_iter.next();
                    result += self.parse_term()?;
                }
                LexerToken::Minus => {
                    self.tokens_iter.next();
                    result -= self.parse_term()?;
                }
                _ => break,
            }
        }

        Ok(result)
    }

    fn parse_term(&mut self) -> anyhow::Result<f64> {
        let mut result = self.parse_factor()?;

        while let Some(&token) = self.tokens_iter.peek() {
            match token {
                LexerToken::Multiply => {
                    self.tokens_iter.next();
                    result *= self.parse_factor()?;
                }
                LexerToken::Divide => {
                    self.tokens_iter.next();
                    result /= self.parse_factor()?;
                }
                LexerToken::Power => {
                    self.tokens_iter.next();
                    result = result.powf(self.parse_factor()?);
                }
                LexerToken::Remain => {
                    self.tokens_iter.next();
                    result %= self.parse_factor()?;
                }
                _ => break,
            }
        }

        Ok(result)
    }

    fn parse_factor(&mut self) -> anyhow::Result<f64> {
        let res = match self.tokens_iter.next() {
            Some(&LexerToken::Number(value)) => value,
            Some(&LexerToken::LeftParen) => {
                let expression_value = self.parse_expression();
                match self.tokens_iter.next() {
                    Some(&LexerToken::RightParen) => expression_value?,
                    _ => anyhow::bail!("Expected ')' after expression"),
                }
            }
            _ => anyhow::bail!("Unexpected token"),
        };

        Ok(res)
    }
}
