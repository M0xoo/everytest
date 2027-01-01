//! Splits what a program prints into text and control sequences.

/// One thing a program asks the terminal to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Token {
    Print(char),
    /// A control character, such as a line feed.
    Control(u8),
    /// `ESC` with characters in between, such as `ESC ( 0`.
    Escape {
        between: Vec<u8>,
        last: u8,
    },
    /// `ESC [`, parameters, and what to do with them.
    Csi {
        prefix: Option<u8>,
        params: Params,
        between: Vec<u8>,
        last: u8,
    },
    /// `ESC ]`: a request that has text in it.
    Osc(String),
}

/// The numbers of a control sequence. Those joined by colons belong together.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Params(pub Vec<Vec<Option<u16>>>);

impl Params {
    /// A number, or `default` when it is left out or zero.
    pub fn count(&self, at: usize) -> usize {
        self.get(at).filter(|value| *value > 0).unwrap_or(1).into()
    }

    pub fn get(&self, at: usize) -> Option<u16> {
        self.0.get(at)?.first().copied()?
    }
}

#[derive(Debug, Clone, Default)]
enum State {
    #[default]
    Ground,
    Escape(Vec<u8>),
    Csi(Vec<u8>),
    Osc(Vec<u8>),
    OscEscape(Vec<u8>),
    /// A string nothing here understands, up to its end.
    Skip,
    SkipEscape,
}

/// Longer sequences are garbage.
const LONGEST_CSI: usize = 1024;
const LONGEST_OSC: usize = 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub struct Parser {
    state: State,
    /// The beginning of a character whose other bytes have not arrived.
    partial: Vec<u8>,
}

impl Parser {
    pub fn feed(&mut self, bytes: &[u8], mut each: impl FnMut(Token)) {
        for &byte in bytes {
            self.step(byte, &mut each);
        }
    }

    fn step(&mut self, byte: u8, each: &mut impl FnMut(Token)) {
        self.state = match std::mem::take(&mut self.state) {
            State::Ground => self.ground(byte, each),
            // These end whatever is going on, except for strings.
            State::Escape(_) | State::Csi(_) if matches!(byte, 0x18 | 0x1a) => State::Ground,
            State::Escape(_) | State::Csi(_) if byte == 0x1b => State::Escape(Vec::new()),
            State::Escape(between) if byte < 0x20 => {
                each(Token::Control(byte));
                State::Escape(between)
            }
            State::Csi(body) if byte < 0x20 => {
                each(Token::Control(byte));
                State::Csi(body)
            }
            State::Escape(mut between) => match byte {
                b'[' if between.is_empty() => State::Csi(Vec::new()),
                b']' if between.is_empty() => State::Osc(Vec::new()),
                b'P' | b'X' | b'^' | b'_' if between.is_empty() => State::Skip,
                0x20..=0x2f => {
                    between.push(byte);
                    State::Escape(between)
                }
                last => {
                    each(Token::Escape { between, last });
                    State::Ground
                }
            },
            State::Csi(mut body) => match byte {
                0x40..=0x7e => {
                    each(csi(&body, byte));
                    State::Ground
                }
                _ if body.len() > LONGEST_CSI => State::Ground,
                _ => {
                    body.push(byte);
                    State::Csi(body)
                }
            },
            State::Osc(body) if byte == 0x1b => State::OscEscape(body),
            State::Osc(body) if byte == 0x07 => osc(&body, each),
            State::Osc(mut body) => {
                if body.len() < LONGEST_OSC {
                    body.push(byte);
                }
                State::Osc(body)
            }
            State::OscEscape(body) => {
                let next = osc(&body, each);
                if byte == b'\\' { next } else { return self.again(byte, each) }
            }
            State::Skip if byte == 0x1b => State::SkipEscape,
            State::Skip if matches!(byte, 0x18 | 0x1a) => State::Ground,
            State::Skip => State::Skip,
            State::SkipEscape if byte == b'\\' => State::Ground,
            State::SkipEscape => return self.again(byte, each),
        };
    }

    /// Takes a byte as the one after an `ESC` that ended a string.
    fn again(&mut self, byte: u8, each: &mut impl FnMut(Token)) {
        self.state = State::Escape(Vec::new());
        self.step(byte, each);
    }

    fn ground(&mut self, byte: u8, each: &mut impl FnMut(Token)) -> State {
        if !self.partial.is_empty() && !(0x80..0xc0).contains(&byte) {
            self.partial.clear();
            each(Token::Print(char::REPLACEMENT_CHARACTER));
        }
        match byte {
            0x1b => return State::Escape(Vec::new()),
            0x7f => {}
            0..0x20 => each(Token::Control(byte)),
            0x20..0x7f => each(Token::Print(byte.into())),
            _ => {
                self.partial.push(byte);
                match str::from_utf8(&self.partial) {
                    Ok(text) => {
                        text.chars().for_each(|character| each(Token::Print(character)));
                        self.partial.clear();
                    }
                    Err(error) if error.error_len().is_some() => {
                        self.partial.clear();
                        each(Token::Print(char::REPLACEMENT_CHARACTER));
                    }
                    Err(_) => {}
                }
            }
        }
        State::Ground
    }
}

fn osc(body: &[u8], each: &mut impl FnMut(Token)) -> State {
    each(Token::Osc(String::from_utf8_lossy(body).into_owned()));
    State::Ground
}

fn csi(body: &[u8], last: u8) -> Token {
    let (prefix, body) = match body {
        [prefix @ b'<'..=b'?', rest @ ..] => (Some(*prefix), rest),
        _ => (None, body),
    };
    let numbers = body.iter().position(|byte| (0x20..0x30).contains(byte)).unwrap_or(body.len());
    let (numbers, between) = body.split_at(numbers);
    let params = if numbers.is_empty() {
        Vec::new()
    } else {
        let number = |digits: &[u8]| {
            let digits = str::from_utf8(digits).ok().filter(|digits| !digits.is_empty())?;
            Some(digits.parse().unwrap_or(u16::MAX))
        };
        numbers.split(|byte| *byte == b';').map(|part| part.split(|byte| *byte == b':').map(number).collect()).collect()
    };
    Token::Csi { prefix, params: Params(params), between: between.to_vec(), last }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(pieces: &[&[u8]]) -> Vec<Token> {
        let mut parser = Parser::default();
        let mut all = Vec::new();
        for piece in pieces {
            parser.feed(piece, |token| all.push(token));
        }
        all
    }

    #[test]
    fn reads_sequences_that_arrive_in_pieces() {
        let whole = tokens(&[b"a\x1b[1;38:5:12mb\x1b]0;title\x07\x1b(0"]);
        let halves = tokens(&[b"a\x1b", b"[1;38", b":5:12mb\x1b]0;ti", b"tle\x1b\\\x1b(", b"0"]);
        assert_eq!(whole, halves);
        assert_eq!(whole[0], Token::Print('a'));
        let params = Params(vec![vec![Some(1)], vec![Some(38), Some(5), Some(12)]]);
        assert_eq!(whole[1], Token::Csi { prefix: None, params, between: Vec::new(), last: b'm' });
        assert_eq!(whole[3], Token::Osc("0;title".to_owned()));
        assert_eq!(whole[4], Token::Escape { between: vec![b'('], last: b'0' });
    }

    #[test]
    fn reads_characters_that_arrive_in_pieces() {
        assert_eq!(tokens(&[b"\xe2\x9c", b"\x93"]), [Token::Print('✓')]);
        assert_eq!(tokens(&[b"\xe2\x9cA"]), [Token::Print('\u{fffd}'), Token::Print('A')]);
    }
}
