use std::ops::Not;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Function {
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sqrt,
}

impl Function {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "sin" => Some(Self::Sin),
            "cos" => Some(Self::Cos),
            "tan" => Some(Self::Tan),
            "asin" | "arcsin" => Some(Self::Asin),
            "acos" | "arccos" => Some(Self::Acos),
            "atan" | "arctan" => Some(Self::Atan),
            "sqrt" => Some(Self::Sqrt),
            _ => None,
        }
    }

    pub const fn arity(self) -> usize {
        match self {
            Self::Sin
            | Self::Cos
            | Self::Tan
            | Self::Asin
            | Self::Acos
            | Self::Atan
            | Self::Sqrt => 1,
        }
    }

    pub fn eval(self, args: &[f64]) -> Option<f64> {
        let expected = self.arity();
        if args.len() != expected {
            return None;
        }

        let x = args.first()?;
        match self {
            Self::Sin => Some(x.sin()),
            Self::Cos => Some(x.cos()),
            Self::Tan => Some(x.tan()),
            Self::Asin => (-1.0..=1.0).contains(x).not().then(|| x.asin()),
            Self::Acos => (-1.0..=1.0).contains(x).not().then(|| x.acos()),
            Self::Atan => Some(x.atan()),
            Self::Sqrt => Some(x.sqrt()),
        }
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Constant {
    Pi,
    E,
}

impl Constant {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "pi" | "π" => Some(Self::Pi),
            "e" => Some(Self::E),
            _ => None,
        }
    }

    pub const fn value(self) -> f64 {
        match self {
            Self::Pi => std::f64::consts::PI,
            Self::E => std::f64::consts::E,
        }
    }
}
