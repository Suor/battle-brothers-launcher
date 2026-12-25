//! Versions and conditions on them, as bbtales/store.py reads them: vkey() and match(). The cases
//! both must agree on are in tests/versions.json.
use std::cmp::Ordering;

/// Numbers go before words, which Python refuses to compare at all.
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Piece {
    Number(u64),
    Word(String),
}

/// A release goes after its pre-releases.
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Key {
    numbers: Vec<u64>,
    release: bool,
    pre: Vec<Piece>,
}

fn number(s: &str) -> u64 {
    s.parse().unwrap_or(u64::MAX)
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

pub fn key(version: &str) -> Option<Key> {
    let v = version.split('+').next()?.trim_start_matches('v');
    let mut end = 0;
    loop {
        let from = if end == 0 { 0 } else if v[end..].starts_with('.') { end + 1 } else { break };
        let digits = v[from..].bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            break;
        }
        end = from + digits;
    }
    if end == 0 {
        return None;
    }
    let mut numbers: Vec<_> = v[..end].split('.').map(number).collect();
    while numbers.len() > 1 && numbers.last() == Some(&0) {
        numbers.pop();
    }
    let pre = v[end..].trim_start_matches(['-', '.']);
    let piece = |s: &str| match all_digits(s) {
        true => Piece::Number(number(s)),
        false => Piece::Word(s.into()),
    };
    let pieces = if pre.is_empty() { vec![] } else { pre.split(['-', '.']).map(piece).collect() };
    Some(Key { numbers, release: pre.is_empty(), pre: pieces })
}

/// None when either isn't a version.
pub fn compare(a: &str, b: &str) -> Option<Ordering> {
    Some(key(a)?.cmp(&key(b)?))
}

const OPS: [&str; 7] = ["==", "!=", ">=", "<=", "~=", ">", "<"];

/// Whether the version fits `>=1.2,<2`; None: the condition makes no sense.
pub fn matches(version: &str, spec: &str) -> Option<bool> {
    let clauses = || spec.split(',').map(str::trim).filter(|c| !c.is_empty());
    let Some(k) = key(version) else {
        let same = |c| c == format!("=={version}");
        return Some(["", "*"].contains(&spec.trim()) || clauses().any(same));
    };
    for clause in clauses().filter(|c| *c != "*") {
        let (op, want) = OPS
            .into_iter()
            .filter_map(|op| Some((op, clause.strip_prefix(op)?.trim())))
            .find(|(_, want)| !want.is_empty())?;
        let Some(w) = key(want) else {
            if op == "==" && version == want {
                continue;
            }
            return Some(false);
        };
        let fits = match op {
            "==" => k == w,
            "!=" => k != w,
            ">=" => k >= w,
            "<=" => k <= w,
            ">" => k > w,
            "<" => k < w,
            _ => {
                let n = &w.numbers;
                let prefix = &n[..if n.len() > 1 { (n.len() - 1).max(2) } else { 1 }];
                let at = |i: usize| k.numbers.get(i).copied().unwrap_or(0);
                k >= w && prefix.iter().enumerate().all(|(i, x)| at(i) == *x)
            }
        };
        if !fits {
            return Some(false);
        }
    }
    Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Cases {
        order: Vec<Vec<String>>,
        matches: Vec<(String, String, Option<bool>)>,
    }

    fn cases() -> Cases {
        serde_json::from_str(include_str!("../tests/versions.json")).unwrap()
    }

    #[test]
    fn versions_go_in_order() {
        let order = cases().order;
        for (i, a) in order.iter().enumerate() {
            for (j, b) in order.iter().enumerate() {
                for (a, b) in a.iter().flat_map(|a| b.iter().map(move |b| (a, b))) {
                    assert_eq!(compare(a, b), Some(i.cmp(&j)), "{a} and {b}");
                }
            }
        }
    }

    #[test]
    fn versions_match_conditions() {
        for (version, spec, fits) in cases().matches {
            assert_eq!(matches(&version, &spec), fits, "{version} {spec}");
        }
    }
}
