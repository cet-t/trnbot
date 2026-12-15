use std::iter::Peekable;
use std::str::Chars;

#[derive(Debug, PartialEq, Clone)]
pub enum LexerToken {
    Number(f64),
    Plus,
    Minus,
    Multiply,
    Divide,
    Power,
    Remain,
    LeftParen,
    RightParen,
    Eof,
}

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

    fn next_token(&mut self) -> anyhow::Result<LexerToken> {
        let r = match self.input.next() {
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
                    LexerToken::Number(num_str.parse::<f64>().unwrap())
                }
                '+' => LexerToken::Plus,
                '-' => LexerToken::Minus,
                '*' => LexerToken::Multiply,
                '/' => LexerToken::Divide,
                '^' => LexerToken::Power,
                '%' => LexerToken::Remain,
                '(' => LexerToken::LeftParen,
                ')' => LexerToken::RightParen,
                _ => anyhow::bail!("Invalid character: {}", c),
            },
            None => LexerToken::Eof,
        };
        Ok(r)
    }

    pub fn get_tokens(&mut self) -> Option<Vec<LexerToken>> {
        let mut tokens = Vec::new();

        loop {
            let token = self.next_token().ok()?;
            if token != LexerToken::Eof {
                tokens.push(token);
            } else {
                break;
            }
        }

        Some(tokens)
    }
}
