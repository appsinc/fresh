//! The arithmetic a numeric inspector field accepts.
//!
//! Split from `inspector.rs` at the 800-line cap when grid mode's fields
//! (D-054) pushed it over; the grammar and its tests moved unchanged.

/// Evaluate the arithmetic a numeric field accepts: `120/3`, `40+8*2`,
/// parentheses, unary minus. Figma takes expressions here and hands do not
/// stop knowing that because they switched tools.
///
/// A tiny recursive descent over `+ - * /` rather than a dependency: the
/// grammar is four operators and will not grow, because anything beyond
/// arithmetic belongs in a token, not a field.
#[must_use]
pub(crate) fn eval(expression: &str) -> Option<f32> {
    let mut chars = expression
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<Vec<_>>();
    chars.push('\0');
    let mut at = 0usize;
    let value = sum(&chars, &mut at)?;
    (chars[at] == '\0' && value.is_finite()).then_some(value)
}

fn sum(chars: &[char], at: &mut usize) -> Option<f32> {
    let mut left = product(chars, at)?;
    loop {
        match chars[*at] {
            '+' => {
                *at += 1;
                left += product(chars, at)?;
            }
            '-' => {
                *at += 1;
                left -= product(chars, at)?;
            }
            _ => return Some(left),
        }
    }
}

fn product(chars: &[char], at: &mut usize) -> Option<f32> {
    let mut left = atom(chars, at)?;
    loop {
        match chars[*at] {
            '*' => {
                *at += 1;
                left *= atom(chars, at)?;
            }
            '/' => {
                *at += 1;
                let divisor = atom(chars, at)?;
                left /= divisor;
            }
            _ => return Some(left),
        }
    }
}

fn atom(chars: &[char], at: &mut usize) -> Option<f32> {
    match chars[*at] {
        '-' => {
            *at += 1;
            atom(chars, at).map(|v| -v)
        }
        '(' => {
            *at += 1;
            let inner = sum(chars, at)?;
            if chars[*at] != ')' {
                return None;
            }
            *at += 1;
            Some(inner)
        }
        c if c.is_ascii_digit() || c == '.' => {
            let start = *at;
            while chars[*at].is_ascii_digit() || chars[*at] == '.' {
                *at += 1;
            }
            chars[start..*at].iter().collect::<String>().parse().ok()
        }
        _ => None,
    }
}

#[cfg(test)]
mod eval_tests {
    use super::eval;

    #[test]
    fn the_field_arithmetic_figma_hands_expect() {
        assert_eq!(eval("120/3"), Some(40.0));
        assert_eq!(eval("40+8"), Some(48.0));
        assert_eq!(eval("40 + 8 * 2"), Some(56.0));
        assert_eq!(eval("(40+8)*2"), Some(96.0));
        assert_eq!(eval("-4+10"), Some(6.0));
        assert_eq!(eval("12.5"), Some(12.5));
        assert_eq!(eval(""), None);
        assert_eq!(eval("4+"), None);
        assert_eq!(eval("(4"), None);
        assert_eq!(eval("abc"), None);
        assert_eq!(eval("4/0"), None, "a division by zero is not a length");
    }
}
