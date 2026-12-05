//! JSON with comments and trailing commas (VS Code's `mcp.json` may have them), read with the place of each object's
//! members in the text, so that one member can be added, replaced or removed and the rest of the file stays as it was.

use serde_json::Value;

/// A parsed value: objects keep where their braces and members are.
#[derive(Debug)]
pub enum Node {
    Object {
        /// The `{`'s offset.
        open: usize,
        /// The `}`'s offset.
        close: usize,
        members: Vec<Member>,
    },
    Other(Value),
}

#[derive(Debug)]
pub struct Member {
    pub key: String,
    /// The key's opening quote.
    pub start: usize,
    /// The value's first character.
    pub value_start: usize,
    /// Past the value's last character.
    pub end: usize,
    pub value: Node,
}

impl Node {
    pub fn members(&self) -> Option<&[Member]> {
        match self {
            Node::Object { members, .. } => Some(members),
            Node::Other(_) => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Member> {
        self.members()?.iter().find(|member| member.key == key)
    }

    pub fn to_value(&self) -> Value {
        match self {
            Node::Object { members, .. } => Value::Object(
                members
                    .iter()
                    .map(|member| (member.key.clone(), member.value.to_value()))
                    .collect(),
            ),
            Node::Other(value) => value.clone(),
        }
    }
}

/// The text's one value, or where and why it isn't JSON.
pub fn parse(text: &str) -> Result<Node, String> {
    let mut parser = Parser { text, pos: 0 };
    let node = parser.value()?;
    parser.skip()?;
    if parser.pos < text.len() {
        return Err(parser.error("more after the end of the JSON"));
    }
    Ok(node)
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
}

impl Parser<'_> {
    fn error(&self, what: &str) -> String {
        let before = &self.text[..self.pos];
        let line = before.matches('\n').count() + 1;
        let column = before.len() - before.rfind('\n').map_or(0, |at| at + 1) + 1;
        format!("not valid JSON at line {line}, column {column}: {what}")
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    /// Past whitespace and comments.
    fn skip(&mut self) -> Result<(), String> {
        loop {
            let rest = &self.text[self.pos..];
            let trimmed = rest.trim_start();
            self.pos += rest.len() - trimmed.len();
            if trimmed.starts_with("//") {
                self.pos += trimmed.find('\n').unwrap_or(trimmed.len());
            } else if let Some(comment) = trimmed.strip_prefix("/*") {
                let end = comment
                    .find("*/")
                    .ok_or_else(|| self.error("a comment that doesn't end"))?;
                self.pos += end + 4;
            } else {
                return Ok(());
            }
        }
    }

    fn value(&mut self) -> Result<Node, String> {
        self.skip()?;
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array().map(Node::Other),
            Some(b'"') => self
                .string()
                .map(|string| Node::Other(Value::String(string))),
            Some(_) => self.scalar().map(Node::Other),
            None => Err(self.error("a value expected, the file ends")),
        }
    }

    fn object(&mut self) -> Result<Node, String> {
        let open = self.pos;
        self.pos += 1;
        let mut members = Vec::new();
        loop {
            self.skip()?;
            match self.peek() {
                Some(b'}') => break,
                Some(b'"') => {}
                _ => return Err(self.error("a key or } expected")),
            }
            let start = self.pos;
            let key = self.string()?;
            self.skip()?;
            if self.peek() != Some(b':') {
                return Err(self.error(": expected"));
            }
            self.pos += 1;
            self.skip()?;
            let value_start = self.pos;
            let value = self.value()?;
            members.push(Member {
                key,
                start,
                value_start,
                end: self.pos,
                value,
            });
            self.skip()?;
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => break,
                _ => return Err(self.error(", or } expected")),
            }
        }
        let close = self.pos;
        self.pos += 1;
        Ok(Node::Object {
            open,
            close,
            members,
        })
    }

    fn array(&mut self) -> Result<Value, String> {
        self.pos += 1;
        let mut items = Vec::new();
        loop {
            self.skip()?;
            if self.peek() == Some(b']') {
                break;
            }
            items.push(self.value()?.to_value());
            self.skip()?;
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => break,
                _ => return Err(self.error(", or ] expected")),
            }
        }
        self.pos += 1;
        Ok(Value::Array(items))
    }

    fn string(&mut self) -> Result<String, String> {
        let start = self.pos;
        let bytes = self.text.as_bytes();
        let mut at = start + 1;
        loop {
            match bytes.get(at) {
                Some(b'\\') => at += 2,
                Some(b'"') => break,
                Some(b'\n') | None => return Err(self.error("a string that doesn't end")),
                Some(_) => at += 1,
            }
        }
        let string = serde_json::from_str(&self.text[start..=at])
            .map_err(|error| self.error(&format!("a bad string ({error})")))?;
        self.pos = at + 1;
        Ok(string)
    }

    fn scalar(&mut self) -> Result<Value, String> {
        let rest = &self.text[self.pos..];
        let len = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || "+-.".contains(c)))
            .unwrap_or(rest.len());
        let value = serde_json::from_str(&rest[..len])
            .ok()
            .filter(|_| len > 0)
            .ok_or_else(|| self.error("a value expected"))?;
        self.pos += len;
        Ok(value)
    }
}

/// The indentation of one level: that of the root's first member, else two spaces.
pub fn indent_unit(text: &str, root: &Node) -> String {
    let Some(first) = root.members().and_then(<[Member]>::first) else {
        return "  ".into();
    };
    let line = &text[text[..first.start].rfind('\n').map_or(0, |at| at + 1)..first.start];
    if !line.is_empty() && line.chars().all(|c| c == ' ' || c == '\t') {
        line.into()
    } else {
        "  ".into()
    }
}

/// An object written out at `depth`, its members one per line.
pub fn object_text(members: &[(&str, String)], unit: &str, depth: usize) -> String {
    if members.is_empty() {
        return "{}".into();
    }
    let inner = unit.repeat(depth + 1);
    let lines: Vec<String> = members
        .iter()
        .map(|(key, value)| format!("{inner}{}: {value}", Value::from(*key)))
        .collect();
    format!("{{\n{}\n{}}}", lines.join(",\n"), unit.repeat(depth))
}

/// `members` added to the end of the object at `depth`.
pub fn insert(
    text: &str,
    object: &Node,
    depth: usize,
    key: &str,
    value: &str,
    unit: &str,
) -> String {
    let Node::Object {
        open,
        close,
        members,
    } = object
    else {
        unreachable!("insert into an object only")
    };
    match members.last() {
        None => {
            let whole = object_text(&[(key, value.to_owned())], unit, depth);
            format!("{}{whole}{}", &text[..*open], &text[close + 1..])
        }
        Some(last) => {
            let line = format!(",\n{}{}: {value}", unit.repeat(depth + 1), Value::from(key));
            format!("{}{line}{}", &text[..last.end], &text[last.end..])
        }
    }
}

/// The member's value replaced.
pub fn replace(text: &str, member: &Member, value: &str) -> String {
    format!(
        "{}{value}{}",
        &text[..member.value_start],
        &text[member.end..]
    )
}

/// The object's member `index` removed, with the comma and line between it and its neighbour.
pub fn remove(text: &str, object: &Node, index: usize) -> String {
    let Node::Object {
        open,
        close,
        members,
    } = object
    else {
        unreachable!("remove from an object only")
    };
    let (from, to) = if members.len() == 1 {
        (open + 1, *close)
    } else if index > 0 {
        (members[index - 1].end, members[index].end)
    } else {
        (members[0].start, members[1].start)
    };
    format!("{}{}", &text[..from], &text[to..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_comments_and_trailing_commas() {
        let node =
            parse("// servers\n{\n  /* one */ \"servers\": {\"a\": [1, 2,],},\n}\n").unwrap();

        assert_eq!(node.to_value(), json!({"servers": {"a": [1, 2]}}));
    }

    #[test]
    fn says_where_it_isnt_json() {
        assert_eq!(
            parse("{\n  \"servers\": {\n    \"a\": 1\n    \"b\": 2\n  }\n}").unwrap_err(),
            "not valid JSON at line 4, column 5: , or } expected"
        );
        assert_eq!(
            parse("{\"a\": tru}").unwrap_err(),
            "not valid JSON at line 1, column 7: a value expected"
        );
        assert_eq!(
            parse("{} {}").unwrap_err(),
            "not valid JSON at line 1, column 4: more after the end of the JSON"
        );
    }

    #[test]
    fn the_indentation_of_the_file() {
        let text = "{\n\t\"a\": 1\n}";
        assert_eq!(indent_unit(text, &parse(text).unwrap()), "\t");

        let text = "{\"a\": 1}";
        assert_eq!(indent_unit(text, &parse(text).unwrap()), "  ");
    }
}
