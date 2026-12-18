//! Cucumber Expression and regular-expression step patterns: matching a
//! feature step against a definition's pattern, and turning a pattern into a
//! readable label and a live-template snippet for completion.

use regex::{Regex, escape as regex_escape};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Compiled regexes are cached across provider calls: patterns rarely change
/// while typing, and editor providers must answer within their 50 ms budget.
fn cached_regex(source: &str) -> Option<Regex> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Regex>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut map) = cache.lock() {
        if let Some(found) = map.get(source) {
            return found.clone();
        }
        let compiled = Regex::new(source).ok();
        if map.len() >= 4096 {
            map.clear();
        }
        map.insert(source.to_owned(), compiled.clone());
        return compiled;
    }
    Regex::new(source).ok()
}

/// A pattern rendered for completion: readable label plus snippet text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snippet {
    /// Text shown in the completion list, e.g. `I have <int> cucumbers`.
    pub display: String,
    /// Snippet text inserted into the feature file, e.g. `I have ${1:0} cucumbers`.
    pub insert: String,
    /// Number of tab stops in `insert`.
    pub placeholders: u32,
}

/// Cucumber-JVM treats a pattern as a regular expression when it starts with
/// `^` or ends with `$` (the expression factory's own rule).
pub fn is_regex_pattern(raw: &str) -> bool {
    raw.starts_with('^') || raw.ends_with('$')
}

/// Matches `text` against a Cucumber Expression or a regular expression.
/// Returns the captured parameter values in order (empty when there are none).
pub fn match_step(pattern: &str, text: &str) -> Option<Vec<String>> {
    let (body, _names) = pattern_regex(pattern)?;
    let source = format!("^(?:{body})$");
    let re = cached_regex(&source)?;
    let caps = re.captures(text)?;
    let mut out = Vec::new();
    for i in 1..caps.len() {
        out.push(caps.get(i).map(|m| m.as_str().to_owned()).unwrap_or_default());
    }
    Some(out)
}

/// The regex source (without outer anchors) and parameter display names.
fn pattern_regex(pattern: &str) -> Option<(String, Vec<String>)> {
    if is_regex_pattern(pattern) {
        Some((pattern.to_owned(), Vec::new()))
    } else {
        build_expression_regex(pattern)
    }
}

fn build_expression_regex(expr: &str) -> Option<(String, Vec<String>)> {
    let chunks = split_chunks(expr);
    let mut out = String::new();
    let mut params = Vec::new();
    for (i, chunk) in chunks.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&chunk_regex(chunk, &mut params)?);
    }
    Some((out, params))
}

/// Splits on whitespace that is not nested inside `(...)` or `{...}`.
fn split_chunks(expr: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut paren = 0i32;
    let mut brace = 0i32;
    let mut escaped = false;
    for ch in expr.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' => {
                cur.push(ch);
                escaped = true;
            }
            '(' if brace == 0 => {
                paren += 1;
                cur.push(ch);
            }
            ')' if brace == 0 && paren > 0 => {
                paren -= 1;
                cur.push(ch);
            }
            '{' if paren == 0 => {
                brace += 1;
                cur.push(ch);
            }
            '}' if paren == 0 && brace > 0 => {
                brace -= 1;
                cur.push(ch);
            }
            c if c.is_whitespace() && paren == 0 && brace == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn chunk_regex(chunk: &str, params: &mut Vec<String>) -> Option<String> {
    let alts = split_alternatives(chunk);
    if alts.len() == 1 {
        alt_regex(&alts[0], params)
    } else {
        let mut out = String::from("(?:");
        for (i, alt) in alts.iter().enumerate() {
            if i > 0 {
                out.push('|');
            }
            out.push_str(&alt_regex(alt, params)?);
        }
        out.push(')');
        Some(out)
    }
}

/// Splits `a/b/c` at top-level `/` while respecting escapes and parentheses.
fn split_alternatives(chunk: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut escaped = false;
    let mut brace = 0i32;
    for ch in chunk.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' => {
                cur.push(ch);
                escaped = true;
            }
            '{' => {
                brace += 1;
                cur.push(ch);
            }
            '}' if brace > 0 => {
                brace -= 1;
                cur.push(ch);
            }
            '(' if brace == 0 => {
                depth += 1;
                cur.push(ch);
            }
            ')' if brace == 0 && depth > 0 => {
                depth -= 1;
                cur.push(ch);
            }
            '/' if brace == 0 && depth == 0 => {
                out.push(std::mem::take(&mut cur));
            }
            c => cur.push(c),
        }
    }
    out.push(cur);
    out
}

fn alt_regex(text: &str, params: &mut Vec<String>) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut out = String::new();
    while i < chars.len() {
        match chars[i] {
            '\\' => {
                i += 1;
                let c = *chars.get(i)?;
                out.push_str(&regex_escape(&c.to_string()));
                i += 1;
            }
            '{' => {
                let close = find_closing(&chars, i, '{', '}')?;
                let name: String = chars[i + 1..close].iter().collect();
                let (regex, display) = parameter_regex(&name);
                params.push(display);
                out.push_str(&regex);
                i = close + 1;
            }
            '(' => {
                let close = find_closing(&chars, i, '(', ')')?;
                let inner: String = chars[i + 1..close].iter().collect();
                let inner_re = chunk_regex(&inner, params)?;
                out.push_str(&format!("(?:{inner_re})?"));
                i = close + 1;
            }
            '/' => {
                // Only reached for a slash nested in alternatives we already
                // split? Keep a literal slash when it survives.
                out.push('/');
                i += 1;
            }
            c => {
                out.push_str(&regex_escape(&c.to_string()));
                i += 1;
            }
        }
    }
    Some(out)
}

fn find_closing(chars: &[char], start: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0i32;
    let mut i = start;
    while i < chars.len() {
        match chars[i] {
            '\\' => {
                i += 2;
                continue;
            }
            c if c == open => depth += 1,
            c if c == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// `(regex with one capturing group, parameter display name)`.
fn parameter_regex(name: &str) -> (String, String) {
    let n = name.trim();
    match n {
        "string" => ("[\"']([^\"']*)[\"']".into(), "string".into()),
        "int" | "byte" | "short" | "long" | "biginteger" => ("(-?\\d+)".into(), n.into()),
        "float" | "double" | "bigdecimal" => ("(-?\\d+(?:[.,]\\d+)?)".into(), n.into()),
        "word" => ("(\\S+)".into(), "word".into()),
        "" => ("(.*)".into(), "value".into()),
        other => ("(.+?)".into(), other.into()),
    }
}

/// Renders a pattern for completion: a readable label and snippet text.
pub fn snippet_for_pattern(pattern: &str) -> Snippet {
    let mut b = Builder::default();
    if is_regex_pattern(pattern) {
        regex_snippet(pattern, &mut b);
    } else {
        expression_snippet(pattern, &mut b);
    }
    if b.count == 0 {
        Snippet { display: b.display.clone(), insert: b.display, placeholders: 0 }
    } else {
        // Leave the final caret after the last placeholder.
        let mut insert = b.insert;
        insert.push_str("$0");
        Snippet { display: b.display, insert, placeholders: b.count }
    }
}

#[derive(Default)]
struct Builder {
    display: String,
    insert: String,
    count: u32,
}

impl Builder {
    fn literal(&mut self, text: &str) {
        self.display.push_str(text);
        for c in text.chars() {
            if c == '$' {
                self.insert.push_str("\\$");
            } else {
                self.insert.push(c);
            }
        }
    }

    fn placeholder(&mut self, label: &str, default: &str) {
        self.count += 1;
        self.display.push('<');
        self.display.push_str(label);
        self.display.push('>');
        let safe: String = default.replace('$', "\\$");
        self.insert.push_str(&format!("${{{}:{safe}}}", self.count));
    }
}

fn expression_snippet(expr: &str, b: &mut Builder) {
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' => {
                i += 1;
                if let Some(c) = chars.get(i) {
                    b.literal(&c.to_string());
                }
                i += 1;
            }
            '{' => {
                if let Some(close) = find_closing(&chars, i, '{', '}') {
                    let name: String = chars[i + 1..close].iter().collect();
                    let n = name.trim();
                    match n {
                        "string" => {
                            b.literal("\"");
                            b.placeholder("string", "value");
                            b.literal("\"");
                        }
                        "int" | "byte" | "short" | "long" | "biginteger" => b.placeholder(n, "0"),
                        "float" | "double" | "bigdecimal" => b.placeholder(n, "0.0"),
                        "word" => b.placeholder("word", "word"),
                        "" => b.placeholder("value", "value"),
                        other => {
                            let default_placeholder = "value";
                            b.placeholder(other, default_placeholder);
                        }
                    }
                    i = close + 1;
                } else {
                    b.literal("{");
                    i += 1;
                }
            }
            '(' => {
                if let Some(close) = find_closing(&chars, i, '(', ')') {
                    let inner: String = chars[i + 1..close].iter().collect();
                    // Optional text gets included in the concrete inserted step.
                    expression_snippet(&inner, b);
                    i = close + 1;
                } else {
                    b.literal("(");
                    i += 1;
                }
            }
            '/' => {
                // Alternatives: keep the first choice and skip the rest of the word.
                i += 1;
                while i < chars.len() && !chars[i].is_whitespace() && !matches!(chars[i], ')' | '(' | '{' | '}' | '/') {
                    if chars[i] == '\\' {
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
            }
            c => {
                b.literal(&c.to_string());
                i += 1;
            }
        }
    }
}

fn regex_snippet(pattern: &str, b: &mut Builder) {
    let chars: Vec<char> = pattern.chars().collect();
    let mut start = 0;
    let mut end = chars.len();
    if chars.first() == Some(&'^') {
        start += 1;
    }
    if end > start && chars[end - 1] == '$' && (end < 2 || chars[end - 2] != '\\') {
        end -= 1;
    }
    regex_sequence(&chars[start..end], b);
}

fn regex_sequence(chars: &[char], b: &mut Builder) {
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' => {
                if i + 1 < chars.len() {
                    let next = chars[i + 1];
                    if matches!(next, 'd' | 'D' | 'w' | 'W' | 's' | 'S' | 'b' | 'B' | 'A' | 'z' | 'Z') {
                        // A character class outside a group: treat it as a value.
                        let label = if matches!(next, 'd' | 'D') { "int" } else { "value" };
                        let default = if label == "int" { "0" } else { "value" };
                        b.placeholder(label, default);
                        i += 2;
                        // Skip a following quantifier.
                        while i < chars.len() && matches!(chars[i], '+' | '*' | '?') {
                            i += 1;
                        }
                        continue;
                    }
                    b.literal(&next.to_string());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            '(' => {
                if let Some(close) = find_closing(chars, i, '(', ')') {
                    let inner: Vec<char> = chars[i + 1..close].to_vec();
                    if inner.first() == Some(&'?') {
                        let mut prefix_len = 1;
                        if inner.get(1) == Some(&'<') {
                            // Named group `(?<name>...)`: treat the body as a group.
                            if let Some(gt) = inner.iter().position(|&c| c == '>') {
                                let body = &inner[gt + 1..];
                                regex_group_body(body, b);
                                i = close + 1;
                                continue;
                            }
                        } else if matches!(inner.get(1), Some(':') | Some('|') | Some('i') | Some('s') | Some('m')) {
                            prefix_len = 2;
                            while prefix_len < inner.len() && inner[prefix_len] != ':' && inner[prefix_len] != ')' {
                                if inner[prefix_len] == ':' {
                                    break;
                                }
                                prefix_len += 1;
                            }
                            if inner.get(prefix_len) != Some(&':') {
                                prefix_len = 2;
                            } else {
                                prefix_len += 1;
                            }
                        }
                        if prefix_len > 0 && matches!(inner.get(1), Some('=') | Some('!') | Some('<') | Some('>')) {
                            // Lookarounds are zero-width: skip them.
                        } else if inner.get(1) == Some(&'=') || inner.get(1) == Some(&'!') {
                            // lookahead: skip
                        } else {
                            let body = &inner[prefix_len.min(inner.len())..];
                            regex_group_body(body, b);
                        }
                    } else {
                        regex_group_body(&inner, b);
                    }
                    i = close + 1;
                    // Optional/quantified group: skip the quantifier.
                    while i < chars.len() && matches!(chars[i], '+' | '*' | '?') {
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
            '[' => {
                // Character class outside a group.
                let mut j = i + 1;
                if chars.get(j) == Some(&'^') {
                    j += 1;
                }
                if chars.get(j) == Some(&']') {
                    j += 1;
                }
                while j < chars.len() && chars[j] != ']' {
                    if chars[j] == '\\' {
                        j += 1;
                    }
                    j += 1;
                }
                b.placeholder("value", "value");
                i = (j + 1).min(chars.len());
                while i < chars.len() && matches!(chars[i], '+' | '*' | '?' | '{') {
                    if chars[i] == '{' {
                        if let Some(k) = chars[i..].iter().position(|&c| c == '}') {
                            i += k + 1;
                            continue;
                        }
                    }
                    i += 1;
                }
            }
            '*' | '+' | '?' => {
                // Quantifier left over from a literal/group; skip it.
                i += 1;
            }
            '{' => {
                if let Some(k) = chars[i..].iter().position(|&c| c == '}') {
                    let qualifier: String = chars[i + 1..i + k].iter().collect();
                    if qualifier.chars().all(|c| c.is_ascii_digit() || c == ',') {
                        i += k + 1;
                        continue;
                    }
                }
                b.literal("{");
                i += 1;
            }
            '.' => {
                b.placeholder("value", "value");
                i += 1;
                while i < chars.len() && matches!(chars[i], '+' | '*' | '?') {
                    i += 1;
                }
            }
            c => {
                b.literal(&c.to_string());
                i += 1;
            }
        }
    }
}

fn regex_group_body(inner: &[char], b: &mut Builder) {
    let text: String = inner.iter().collect();
    let label = if text.contains("\\d") || text.contains("[0-9") || text.contains("[^0-9") {
        "int"
    } else {
        "value"
    };
    let default = if label == "int" { "0" } else { "value" };
    b.placeholder(label, default);
}

/// Turns a concrete feature step into a Cucumber Expression pattern suitable
/// for a freshly generated Java step definition: quoted strings and numbers
/// become parameters, reserved characters are escaped.
pub fn step_text_to_pattern(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut escaped = false;
    while i < chars.len() {
        let c = chars[i];
        if escaped {
            out.push_str(&escape_expression_char(c));
            escaped = false;
            i += 1;
            continue;
        }
        match c {
            '\\' => {
                // A literal backslash in the step text.
                out.push_str("\\\\");
                i += 1;
            }
            '"' => {
                // A quoted string literal becomes {string}.
                if let Some(close) = find_quoted(&chars, i, '"') {
                    out.push_str("{string}");
                    i = close + 1;
                } else {
                    out.push_str("\\\"");
                    i += 1;
                }
            }
            c if c.is_ascii_digit() && (i == 0 || !is_word_char_prev(&chars, i)) => {
                let start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                let mut is_float = false;
                if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                    is_float = true;
                    i += 1;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                } else if i + 1 < chars.len() && chars[i] == ',' && chars[i + 1].is_ascii_digit() {
                    is_float = true;
                    i += 1;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                // Don't turn a number embedded in a word (e.g. `sha256`) into a parameter.
                let end_word = i < chars.len() && chars[i].is_alphanumeric() && chars[i] != ' ';
                if end_word {
                    for &ch in &chars[start..i] {
                        out.push(ch);
                    }
                } else if is_float {
                    out.push_str("{float}");
                } else {
                    out.push_str("{int}");
                }
                let _ = start;
            }
            c if c.is_whitespace() => {
                out.push(' ');
                // Collapse runs of whitespace like Gherkin's step text.
                while i + 1 < chars.len() && chars[i + 1].is_whitespace() {
                    i += 1;
                }
                i += 1;
            }
            c => {
                out.push_str(&escape_expression_char(c));
                i += 1;
            }
        }
    }
    out.trim().to_owned()
}

fn is_word_char_prev(chars: &[char], i: usize) -> bool {
    i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_')
}

fn find_quoted(chars: &[char], start: usize, quote: char) -> Option<usize> {
    let mut i = start + 1;
    while i < chars.len() {
        if chars[i] == '\\' {
            i += 2;
            continue;
        }
        if chars[i] == quote {
            return Some(i);
        }
        if chars[i] == '\n' {
            return None;
        }
        i += 1;
    }
    None
}

fn escape_expression_char(c: char) -> String {
    match c {
        '\\' | '{' | '}' | '(' | ')' | '/' => format!("\\{c}"),
        c => c.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions_match_and_capture() {
        assert_eq!(
            match_step("I have {int} cucumbers in my belly", "I have 42 cucumbers in my belly"),
            Some(vec!["42".into()])
        );
        assert_eq!(
            match_step("the user {string} logs in", "the user \"alice\" logs in"),
            Some(vec!["alice".into()])
        );
        assert!(match_step("I have {int} cucumbers", "I have many cucumbers").is_none());
    }

    #[test]
    fn optional_text_and_alternatives_match() {
        assert!(match_step("I have cucumber(s)", "I have cucumbers").is_some());
        assert!(match_step("I have cucumber(s)", "I have cucumber").is_some());
        assert!(match_step("I am in the belly/stomach", "I am in the belly").is_some());
        assert!(match_step("I am in the belly/stomach", "I am in the stomach").is_some());
        assert!(match_step("I am in the belly/stomach", "I am in the head").is_none());
    }

    #[test]
    fn regex_patterns_match_whole_text() {
        let pat = r#"^the user "([^"]*)" sends (\d+) requests$"#;
        assert_eq!(
            match_step(pat, r#"the user "bob" sends 3 requests"#),
            Some(vec!["bob".into(), "3".into()])
        );
        assert!(match_step(pat, r#"the user "bob" sends three requests"#).is_none());
        assert!(match_step(pat, r#"prefix the user "bob" sends 3 requests"#).is_none());
    }

    #[test]
    fn expression_snippet_has_tab_stops() {
        let s = snippet_for_pattern("I have {int} cucumbers");
        assert_eq!(s.display, "I have <int> cucumbers");
        assert!(s.insert.starts_with("I have ${1:0} cucumbers"), "{}", s.insert);
        assert_eq!(s.placeholders, 1);

        let s = snippet_for_pattern("the user {string} logs in");
        assert_eq!(s.display, "the user \"<string>\" logs in");
        assert!(s.insert.contains("${1:value}"), "{}", s.insert);

        let s = snippet_for_pattern("I have cucumber(s) in my belly/stomach");
        assert_eq!(s.display, "I have cucumbers in my belly");
    }

    #[test]
    fn regex_snippet_turns_groups_into_placeholders() {
        let s = snippet_for_pattern(r#"^the user "([^"]*)" sends (\d+) requests$"#);
        assert_eq!(s.display, "the user \"<value>\" sends <int> requests");
        assert!(s.insert.contains("${1:value}"), "{}", s.insert);
        assert!(s.insert.contains("${2:0}"), "{}", s.insert);
    }

    #[test]
    fn step_text_is_turned_into_an_expression() {
        assert_eq!(
            step_text_to_pattern(r#"the user "alice" has 3 items"#),
            "the user {string} has {int} items"
        );
        assert_eq!(step_text_to_pattern("a plain step"), "a plain step");
        assert_eq!(step_text_to_pattern(r#"cost is 12.5 (approx)"#), "cost is {float} \\(approx\\)");
    }
}
