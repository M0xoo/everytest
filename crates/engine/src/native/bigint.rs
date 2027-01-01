//! Whole numbers of any size.

use std::{cmp::Ordering, rc::Rc};

use everytest_language::{Binary, Name};
use num_bigint::BigInt;

use super::{
    World, builtins,
    value::{Flow, Host, Local, Stop, Value, is_space, miss},
};

pub struct Big(BigInt);

impl Big {
    fn value(number: BigInt) -> Value {
        Value::Host(Rc::new(Self(number)))
    }

    /// One that is written out: `12`, `0x1f`, `0b1` or `0o7`.
    pub fn read(text: &str) -> Flow<Value> {
        let digits = text.trim_matches(is_space);
        let radix = match digits.get(..2).unwrap_or_default().to_ascii_lowercase().as_str() {
            "0x" => 16,
            "0o" => 8,
            "0b" => 2,
            _ => 10,
        };
        let digits = if radix == 10 { digits } else { &digits[2..] };
        let is_empty = digits.is_empty() && radix == 10;
        let is_plain = !digits.contains('_') && (radix == 10 || !digits.starts_with(['+', '-']));
        let number =
            if is_empty { Some(BigInt::ZERO) } else { BigInt::parse_bytes(digits.as_bytes(), radix).filter(|_| is_plain) };
        number.map(Self::value).ok_or_else(|| Stop::named("SyntaxError", format!("Cannot convert {text} to a BigInt")))
    }

    /// `BigInt(value)`
    pub fn from(arguments: &[Value]) -> Flow<Value> {
        let value = builtins::argument(arguments, 0);
        match &value {
            Value::Number(number) if number.fract() == 0.0 => Self::read(&format!("{number:.0}")),
            Value::Number(number) => {
                let message = format!("The number {number} cannot be converted to a BigInt because it is not an integer");
                Err(Stop::named("RangeError", message))
            }
            Value::Bool(value) => Ok(Self::value(BigInt::from(u8::from(*value)))),
            Value::Text(text) => Self::read(text),
            value if value.as_host::<Self>().is_some() => Ok(value.clone()),
            value if value.is_nothing() => Err(Stop::type_error(format!("Cannot convert {} to a BigInt", value.show()))),
            _ => Err(Stop::gap("a BigInt of an object")),
        }
    }

    pub fn as_number(&self) -> f64 {
        self.0.to_string().parse().unwrap_or(f64::NAN)
    }

    pub fn negative(&self) -> Value {
        Self::value(-&self.0)
    }

    pub fn flipped(&self) -> Value {
        Self::value(-&self.0 - 1)
    }

    /// How it compares with any other value, if they can be compared.
    fn compare(&self, other: &Value) -> Option<Ordering> {
        match other.as_host::<Self>() {
            Some(other) => Some(self.0.cmp(&other.0)),
            None if other.as_text().is_some() => {
                miss("a BigInt beside a text");
                None
            }
            None => {
                let other = builtins::to_number(other);
                // As a number it may have been rounded to the other one.
                match (self.as_number().partial_cmp(&other)?, format!("{other:.0}").parse::<BigInt>()) {
                    (Ordering::Equal, Ok(exact)) => Some(self.0.cmp(&exact)),
                    (order, _) => Some(order),
                }
            }
        }
    }
}

impl Host for Big {
    fn kind(&self) -> &'static str {
        "bigint"
    }

    fn type_name(&self) -> &'static str {
        "bigint"
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        let radix = match builtins::argument(&arguments, 0) {
            Value::Undefined => Some(10),
            Value::Number(radix) if (2.0..37.0).contains(&radix) => Some(radix as u32),
            _ => None,
        };
        let answer = match &*method {
            "toString" if let Some(radix) = radix => Ok(self.0.to_str_radix(radix).into()),
            "valueOf" => Ok(Value::Host(self)),
            _ => Err(Stop::missing(&method)),
        };
        Box::pin(std::future::ready(answer))
    }

    fn describe(&self) -> String {
        self.0.to_string()
    }

    fn show(&self) -> String {
        format!("{}n", self.0)
    }

    fn is_true(&self) -> bool {
        self.0 != BigInt::ZERO
    }

    fn is_equal(&self, other: &Value) -> bool {
        other.as_host::<Self>().is_some_and(|other| self.0 == other.0)
    }

    fn takes_time(&self, _: &str) -> bool {
        false
    }
}

/// `a operator b`, if one of them is such a number.
pub fn binary(operator: Binary, a: &Value, b: &Value) -> Option<Flow<Value>> {
    let (big_a, big_b) = (a.as_host::<Big>(), b.as_host::<Big>());
    if big_a.is_none() && big_b.is_none() {
        return None;
    }
    let order = || match (&big_a, &big_b) {
        (Some(big), _) => big.compare(b),
        (None, Some(big)) => big.compare(a).map(Ordering::reverse),
        (None, None) => None,
    };
    let is_same = big_a.as_ref().is_some_and(|big| big.is_equal(b));
    let comparison = match operator {
        Binary::Equal => Some(is_same),
        Binary::NotEqual => Some(!is_same),
        Binary::LooselyEqual => Some(!a.is_nothing() && !b.is_nothing() && order() == Some(Ordering::Equal)),
        Binary::LooselyNotEqual => Some(a.is_nothing() || b.is_nothing() || order() != Some(Ordering::Equal)),
        Binary::Less => Some(order().is_some_and(Ordering::is_lt)),
        Binary::LessOrEqual => Some(order().is_some_and(Ordering::is_le)),
        Binary::Greater => Some(order().is_some_and(Ordering::is_gt)),
        Binary::GreaterOrEqual => Some(order().is_some_and(Ordering::is_ge)),
        _ => None,
    };
    if let Some(answer) = comparison {
        return Some(Ok(answer.into()));
    }
    if let (Binary::Add, Value::Text(_), _) | (Binary::Add, _, Value::Text(_)) = (operator, a, b) {
        return Some(Ok(format!("{}{}", a.to_text(), b.to_text()).into()));
    }
    let (Some(a), Some(b)) = (big_a, big_b) else {
        return Some(Err(Stop::type_error("Cannot mix BigInt and other types, use explicit conversions")));
    };
    Some(calculate(operator, &a.0, &b.0).map(Big::value))
}

fn calculate(operator: Binary, a: &BigInt, b: &BigInt) -> Flow<BigInt> {
    let range = |what: &str| Stop::named("RangeError", what);
    let small = |number: &BigInt| u32::try_from(number).map_err(|_| range("Maximum BigInt size exceeded"));
    Ok(match operator {
        Binary::Add => a + b,
        Binary::Subtract => a - b,
        Binary::Multiply => a * b,
        Binary::Divide | Binary::Remainder if *b == BigInt::ZERO => return Err(range("Division by zero")),
        Binary::Divide => a / b,
        Binary::Remainder => a % b,
        Binary::Power if *b < BigInt::ZERO => return Err(range("Exponent must be non-negative")),
        Binary::Power => a.pow(small(b)?),
        Binary::BitAnd => a & b,
        Binary::BitOr => a | b,
        Binary::BitXor => a ^ b,
        Binary::ShiftLeft if *b < BigInt::ZERO => a >> small(&-b)?,
        Binary::ShiftLeft => a << small(b)?,
        Binary::ShiftRight if *b < BigInt::ZERO => a << small(&-b)?,
        Binary::ShiftRight => a >> small(b)?,
        _ => return Err(Stop::type_error("BigInts have no such operation")),
    })
}
