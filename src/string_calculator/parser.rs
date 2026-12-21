use std::{iter::Peekable, slice::Iter};

use anyhow::Context;

use super::builtin::Function;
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
        let result = self.parse_add_sub()?;
        if self.tokens_iter.peek().is_some() {
            anyhow::bail!("Unexpected trailing token");
        }
        Ok(result)
    }

    fn parse_add_sub(&mut self) -> anyhow::Result<f64> {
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
        let mut result = self.parse_unary()?;

        while let Some(&token) = self.tokens_iter.peek() {
            match token {
                LexerToken::Multiply => {
                    self.tokens_iter.next();
                    result *= self.parse_unary()?;
                }
                LexerToken::Divide => {
                    self.tokens_iter.next();
                    result /= self.parse_unary()?;
                }
                LexerToken::Remain => {
                    self.tokens_iter.next();
                    result %= self.parse_unary()?;
                }
                _ => break,
            }
        }

        Ok(result)
    }

    fn parse_unary(&mut self) -> anyhow::Result<f64> {
        match self.tokens_iter.peek() {
            Some(&LexerToken::Plus) => {
                self.tokens_iter.next();
                self.parse_unary()
            }
            Some(&LexerToken::Minus) => {
                self.tokens_iter.next();
                Ok(-self.parse_unary()?)
            }
            _ => self.parse_implicit_mul(),
        }
    }

    fn parse_implicit_mul(&mut self) -> anyhow::Result<f64> {
        let mut result = self.parse_power()?;

        while matches!(
            self.tokens_iter.peek(),
            Some(&LexerToken::Constant(_))
                | Some(&LexerToken::Function(_))
                | Some(&LexerToken::LeftParen)
        ) {
            result *= self.parse_power()?;
        }

        Ok(result)
    }

    fn parse_power(&mut self) -> anyhow::Result<f64> {
        let base = self.parse_factor()?;

        if matches!(self.tokens_iter.peek(), Some(&LexerToken::Power)) {
            self.tokens_iter.next();
            let exponent = self.parse_power_exponent()?;
            Ok(base.powf(exponent))
        } else {
            Ok(base)
        }
    }

    fn parse_power_exponent(&mut self) -> anyhow::Result<f64> {
        match self.tokens_iter.peek() {
            Some(&LexerToken::Plus) => {
                self.tokens_iter.next();
                self.parse_power_exponent()
            }
            Some(&LexerToken::Minus) => {
                self.tokens_iter.next();
                Ok(-self.parse_power_exponent()?)
            }
            _ => self.parse_power(),
        }
    }

    fn parse_factor(&mut self) -> anyhow::Result<f64> {
        let mut res = match self.tokens_iter.next() {
            Some(&LexerToken::Number(value)) => value,
            Some(&LexerToken::Constant(constant)) => constant.value(),
            Some(&LexerToken::Function(func)) => self.parse_function_call(func)?,
            Some(&LexerToken::LeftParen) => {
                let expression_value = self.parse_add_sub()?;
                match self.tokens_iter.next() {
                    Some(&LexerToken::RightParen) => expression_value,
                    _ => anyhow::bail!("Expected ')' after expression"),
                }
            }
            _ => anyhow::bail!("Unexpected token"),
        };

        let mut factorial_order = 0usize;
        while let Some(&LexerToken::Factorial) = self.tokens_iter.peek() {
            self.tokens_iter.next();
            factorial_order += 1;
        }
        if factorial_order > 0 {
            res = multifactorial(res, factorial_order)?;
        }

        Ok(res)
    }

    fn parse_function_call(&mut self, func: Function) -> anyhow::Result<f64> {
        if matches!(self.tokens_iter.peek(), Some(&LexerToken::LeftParen)) {
            self.tokens_iter.next();

            let mut args = Vec::new();
            if !matches!(self.tokens_iter.peek(), Some(&LexerToken::RightParen)) {
                loop {
                    args.push(self.parse_add_sub()?);
                    match self.tokens_iter.peek() {
                        Some(&LexerToken::Comma) => {
                            self.tokens_iter.next();
                        }
                        _ => break,
                    }
                }
            }

            match self.tokens_iter.next() {
                Some(&LexerToken::RightParen) => func.eval(&args).context(""),
                _ => anyhow::bail!("Expected ')' after function arguments"),
            }
        } else if func.arity() == 1 {
            let arg = self.parse_function_arg()?;
            func.eval(&[arg]).context("")
        } else {
            anyhow::bail!("Expected '(' after function");
        }
    }

    fn parse_function_arg(&mut self) -> anyhow::Result<f64> {
        match self.tokens_iter.peek() {
            Some(&LexerToken::Plus) => {
                self.tokens_iter.next();
                self.parse_function_arg()
            }
            Some(&LexerToken::Minus) => {
                self.tokens_iter.next();
                Ok(-self.parse_function_arg()?)
            }
            Some(&LexerToken::Function(_)) => self.parse_power(),
            _ => {
                let mut result = self.parse_power()?;
                while matches!(
                    self.tokens_iter.peek(),
                    Some(&LexerToken::Constant(_)) | Some(&LexerToken::LeftParen)
                ) {
                    result *= self.parse_power()?;
                }
                Ok(result)
            }
        }
    }
}

fn multifactorial(n: f64, step: usize) -> anyhow::Result<f64> {
    if !n.is_finite() || n < 0.0 || n.fract() != 0.0 {
        anyhow::bail!("Factorial is only defined for non-negative integers");
    }
    if n <= 1.0 {
        return Ok(1.0);
    }

    let step = step as f64;
    let mut result = 1.0;
    let mut current = n;
    while current > 1.0 {
        result *= current;
        if result.is_infinite() {
            return Ok(f64::INFINITY);
        }
        current -= step;
    }

    Ok(result)
}
