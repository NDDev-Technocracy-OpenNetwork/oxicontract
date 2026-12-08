use std::collections::BTreeSet;

#[derive(Debug)]
pub(crate) struct Predicate<'a> {
    pub(crate) parameters: BTreeSet<&'a str>,
    pub(crate) columns: BTreeSet<&'a str>,
}

pub(crate) fn identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub(crate) fn table_name(name: &str) -> bool {
    let (schema, table) = name.split_once('.').unwrap_or(("", name));
    identifier(table) && (!name.contains('.') || identifier(schema))
}

pub(crate) fn parse<'a>(
    source: &'a str,
    allowed: &BTreeSet<&str>,
) -> Result<Predicate<'a>, String> {
    let mut parser = Parser {
        remaining: source,
        allowed,
        found: Predicate {
            parameters: BTreeSet::new(),
            columns: BTreeSet::new(),
        },
    };
    let bound = parser.expression(0)?;
    if parser.next().is_some() {
        return Err("unexpected text after the predicate".into());
    }
    if !bound {
        return Err("every OR branch must compare a column to a subject parameter with =".into());
    }
    Ok(parser.found)
}

struct Parser<'a, 'p> {
    remaining: &'a str,
    allowed: &'p BTreeSet<&'p str>,
    found: Predicate<'a>,
}

impl<'a> Parser<'a, '_> {
    fn next(&mut self) -> Option<&'a str> {
        let source = self.remaining.trim_start();
        let first = source.as_bytes().first().copied()?;
        let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        let len = match first {
            b'$' => 1 + source.bytes().skip(1).take_while(|b| word(*b)).count(),
            b'<' | b'>' | b'!' if matches!(source.as_bytes().get(1), Some(b'=' | b'>')) => 2,
            b if word(b) => source.bytes().take_while(|b| word(*b)).count(),
            _ => source.chars().next()?.len_utf8(),
        };
        let (token, rest) = source.split_at(len);
        self.remaining = rest;
        Some(token)
    }

    fn take(&mut self, token: &str) -> bool {
        let rest = self.remaining;
        if self
            .next()
            .is_some_and(|value| value.eq_ignore_ascii_case(token))
        {
            true
        } else {
            self.remaining = rest;
            false
        }
    }

    fn expression(&mut self, depth: usize) -> Result<bool, String> {
        let mut bound = self.conjunction(depth)?;
        while self.take("OR") {
            bound &= self.conjunction(depth)?;
        }
        Ok(bound)
    }

    fn conjunction(&mut self, depth: usize) -> Result<bool, String> {
        let mut bound = self.term(depth)?;
        while self.take("AND") {
            bound |= self.term(depth)?;
        }
        Ok(bound)
    }

    fn term(&mut self, depth: usize) -> Result<bool, String> {
        if self.take("(") {
            if depth >= 64 {
                return Err("predicate nesting exceeds 64 levels".into());
            }
            let bound = self.expression(depth + 1)?;
            if !self.take(")") {
                return Err("expected ) after the nested predicate".into());
            }
            return Ok(bound);
        }
        let column = self
            .next()
            .filter(|name| identifier(name))
            .ok_or_else(|| "expected a column name".to_owned())?;
        self.found.columns.insert(column);

        if self.take("IS") {
            self.take("NOT");
            return if self.take("NULL") {
                Ok(false)
            } else {
                Err("expected NULL after IS or IS NOT".into())
            };
        }

        let operator = self
            .next()
            .filter(|op| matches!(*op, "=" | "!=" | "<>" | "<" | ">" | "<=" | ">="))
            .ok_or_else(|| "expected a comparison or IS [NOT] NULL".to_owned())?;
        let name = self
            .next()
            .and_then(|token| token.strip_prefix('$'))
            .filter(|name| identifier(name))
            .ok_or_else(|| "expected a $parameter after the comparison".to_owned())?;
        if !self.allowed.contains(name) {
            return Err(format!("undeclared subject parameter ${name}"));
        }
        self.found.parameters.insert(name);
        Ok(operator == "=")
    }
}
