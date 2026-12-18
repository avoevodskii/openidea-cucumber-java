//! Java/Kotlin step definitions: scans `@Given` / `@When` / `@Then` /
//! `@And` / `@But` / `@Step` annotations, detects Cucumber runner classes,
//! and generates Java step methods for undefined feature steps.

use crate::cucumber_expr::step_text_to_pattern;
use openidea_plugin::{Position, Range, TextEdit, text};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepDefinition {
    pub path: String,
    pub annotation: String,
    pub pattern: String,
    pub method_name: Option<String>,
    pub class_name: Option<String>,
    pub line: u32,
    /// Line of the pattern string literal.
    pub pattern_line: u32,
    pub pattern_start_col: u32,
    pub pattern_end_col: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedJava {
    pub path: String,
    pub package: Option<String>,
    pub class_name: Option<String>,
    /// Fully-qualified class to pass to Maven/Gradle `-Dtest` or `--tests`.
    pub runner_class: Option<String>,
    pub definitions: Vec<StepDefinition>,
}

const ANNOTATIONS: [&str; 6] = ["Given", "When", "Then", "And", "But", "Step"];

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn line_col(text: &str, byte: usize) -> (u32, u32) {
    let before = &text[..byte.min(text.len())];
    let line = before.bytes().filter(|b| *b == b'\n').count() as u32;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let col = before[line_start..].encode_utf16().count() as u32;
    (line, col)
}

/// Takes the Java string literal starting at `start` (which must be a `"`),
/// returning `(unescaped, content_start, content_end, after_closing_quote)`.
fn parse_java_string(text: &str, start: usize) -> Option<(String, usize, usize, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut out = String::new();
    let mut i = start + 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            return Some((out, start + 1, i, i + 1));
        }
        if b == b'\\' {
            i += 1;
            if i >= bytes.len() {
                return None;
            }
            match bytes[i] {
                b'n' => out.push('\n'),
                b't' => out.push('\t'),
                b'r' => out.push('\r'),
                b'b' => out.push('\u{8}'),
                b'f' => out.push('\u{c}'),
                b'"' => out.push('"'),
                b'\'' => out.push('\''),
                b'\\' => out.push('\\'),
                b'u' => {
                    if i + 4 < bytes.len() {
                        let hex = &text[i + 1..i + 5];
                        if let Ok(code) = u32::from_str_radix(hex, 16) {
                            if let Some(c) = char::from_u32(code) {
                                out.push(c);
                            }
                            i += 4;
                        }
                    }
                }
                other => out.push(other as char),
            }
            i += 1;
            continue;
        }
        // Copy one UTF-8 character.
        let ch = text[i..].chars().next()?;
        out.push(ch);
        i += ch.len_utf8();
    }
    None
}

fn skip_whitespace(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// Skips a parenthesised argument list starting at `open` (`(`). Handles
/// nested parentheses and string/character literals.
fn skip_parens(text: &str, open: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.get(open) != Some(&b'(') {
        return None;
    }
    let mut depth = 0i32;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let (_, _, _, after) = parse_java_string(text, i)?;
                i = after;
                continue;
            }
            b'\'' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'\'' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i += 1;
                continue;
            }
            b'(' => depth += 1,
            b')' => {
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

fn skip_annotation(bytes: &[u8], at: usize) -> usize {
    let mut j = at + 1;
    while j < bytes.len() && is_ident_char(bytes[j]) {
        j += 1;
    }
    let k = skip_whitespace(bytes, j);
    if bytes.get(k) == Some(&b'(') {
        // Find the matching paren with byte-level nesting (annotation values are short).
        let mut depth = 0i32;
        let mut m = k;
        while m < bytes.len() {
            match bytes[m] {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return m + 1;
                    }
                }
                b'"' => {
                    m += 1;
                    while m < bytes.len() && bytes[m] != b'"' {
                        if bytes[m] == b'\\' {
                            m += 1;
                        }
                        m += 1;
                    }
                }
                _ => {}
            }
            m += 1;
        }
        bytes.len()
    } else {
        j
    }
}

const JAVA_MODIFIERS: [&str; 14] = [
    "public", "private", "protected", "static", "final", "abstract", "synchronized", "native", "strictfp", "default",
    "transient", "volatile", "sealed", "non-sealed",
];

const CONTROL_WORDS: [&str; 10] = ["if", "for", "while", "switch", "catch", "try", "return", "new", "throw", "else"];

/// Finds the method declared after an annotation's closing paren.
fn find_method_after(text: &str, start: usize) -> Option<(String, u32)> {
    let bytes = text.as_bytes();
    let mut i = start;
    let mut guard = 0;
    while i < bytes.len() && guard < 4000 {
        guard += 1;
        i = skip_whitespace(bytes, i);
        if i >= bytes.len() {
            return None;
        }
        let b = bytes[i];
        if b == b'@' {
            i = skip_annotation(bytes, i);
            continue;
        }
        if b == b'{' || b == b';' || b == b'}' {
            return None;
        }
        if is_ident_char(b) && !b.is_ascii_digit() {
            let word_start = i;
            let mut j = i;
            while j < bytes.len() && is_ident_char(bytes[j]) {
                j += 1;
            }
            let word = &text[word_start..j];
            let after = skip_whitespace(bytes, j);
            if bytes.get(after) == Some(&b'(') {
                if JAVA_MODIFIERS.contains(&word) || CONTROL_WORDS.contains(&word) {
                    i = after;
                    continue;
                }
                return Some((word.to_owned(), line_col(text, word_start).0));
            }
            if JAVA_MODIFIERS.contains(&word) {
                i = j;
                continue;
            }
            // A type name or generic method parameter: continue scanning.
            i = j;
            continue;
        }
        // Punctuation such as `<`, `>`, `,`, `[`, `]`, `*` in generics/types.
        i += 1;
    }
    None
}

fn read_package(text: &str) -> Option<String> {
    for line in text.lines().take(80) {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("package ") {
            if let Some(end) = rest.find(';') {
                let name = rest[..end].trim();
                if !name.is_empty() {
                    return Some(name.to_owned());
                }
            }
        }
    }
    None
}

fn find_type_with_position(text: &str) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    for kw in ["class", "interface", "object", "record", "enum"] {
        let mut from = 0usize;
        while let Some(pos) = text[from..].find(kw) {
            let at = from + pos;
            from = at + kw.len();
            let prev_ok = at == 0 || !is_ident_char(bytes[at - 1]);
            let after_kw = at + kw.len();
            let next_ok = after_kw < bytes.len() && bytes[after_kw].is_ascii_whitespace();
            if !prev_ok || !next_ok {
                continue;
            }
            let mut j = skip_whitespace(bytes, after_kw);
            if j >= bytes.len() || !is_ident_char(bytes[j]) {
                continue;
            }
            let start = j;
            while j < bytes.len() && is_ident_char(bytes[j]) {
                j += 1;
            }
            let name = &text[start..j];
            if !name.is_empty() {
                return Some((name.to_owned(), start));
            }
        }
    }
    None
}

fn find_type_name(text: &str) -> Option<String> {
    find_type_with_position(text).map(|(name, _)| name)
}

/// A test runner class (JUnit 4, JUnit Platform Suite or TestNG) together
/// with the 0-based line of its class declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunnerInfo {
    pub class: String,
    pub line: u32,
}

/// Returns the Cucumber runner class and line for a Java/Kotlin source file,
/// or `None` when the file does not declare one.
pub fn cucumber_runner_info(text: &str) -> Option<RunnerInfo> {
    if !is_cucumber_runner(text) {
        return None;
    }
    let package = read_package(text);
    let (class, byte) = find_type_with_position(text)?;
    let (line, _) = line_col(text, byte);
    let class = match package.filter(|p| !p.is_empty()) {
        Some(p) => format!("{p}.{class}"),
        None => class,
    };
    Some(RunnerInfo { class, line })
}

/// Whether a source file declares a Cucumber test runner for JUnit 4,
/// JUnit Platform Suite or TestNG.
fn is_cucumber_runner(text: &str) -> bool {
    let junit4 = text.contains("@RunWith") && text.contains("Cucumber");
    let junit_platform = (text.contains("@Suite") || text.contains("IncludeEngines"))
        && (text.contains("IncludeEngines(\"cucumber\")")
            || text.contains("IncludeEngines(\"cucumber-junit-platform-engine\")")
            || text.contains("io.cucumber.junit.platform.engine"));
    let testng = text.contains("AbstractTestNGCucumberTests")
        || text.contains("io.cucumber.testng")
        || text.contains("@CucumberOptions");
    let annotated = text.contains("@Cucumber");
    junit4 || junit_platform || testng || annotated
}

/// Parses a Java or Kotlin source file for Cucumber step annotations and runner classes.
pub fn parse_java(path: &str, text: &str) -> ParsedJava {
    let package = read_package(text);
    let class_name = find_type_name(text);
    let looks_relevant = text.contains("io.cucumber")
        || text.contains("AbstractTestNGCucumberTests")
        || text.contains("@CucumberOptions")
        || text.contains("@Given(")
        || text.contains("@When(")
        || text.contains("@Then(")
        || text.contains("@And(")
        || text.contains("@But(")
        || text.contains("@Step(")
        || text.contains("@RunWith")
        || text.contains("@Cucumber");
    if !looks_relevant {
        return ParsedJava { path: path.to_owned(), package, class_name, runner_class: None, definitions: Vec::new() };
    }

    let is_runner = class_name.is_some() && is_cucumber_runner(text);
    let runner_class = if is_runner {
        class_name.as_ref().map(|c| match &package {
            Some(p) => format!("{p}.{c}"),
            None => c.clone(),
        })
    } else {
        None
    };

    let mut definitions = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'@' {
            i += 1;
            continue;
        }
        let at = i;
        let mut j = i + 1;
        while j < bytes.len() && is_ident_char(bytes[j]) {
            j += 1;
        }
        let ident = &text[i + 1..j];
        if !ANNOTATIONS.contains(&ident) {
            i = j.max(i + 1);
            continue;
        }
        let k = skip_whitespace(bytes, j);
        if bytes.get(k) != Some(&b'(') {
            i = j;
            continue;
        }
        let mut arg = skip_whitespace(bytes, k + 1);
        // Support `@Given(value = "…")` too.
        if bytes.get(arg) != Some(&b'"') {
            if let Some(eq) = text[arg..].find('=') {
                let between = &text[arg..arg + eq];
                if between.trim() == "value" {
                    arg = skip_whitespace(bytes, arg + eq + 1);
                }
            }
        }
        let Some((pattern, content_start, content_end, after_quote)) = parse_java_string(text, arg) else {
            i = j;
            continue;
        };
        let Some(close_paren) = skip_parens(text, k) else {
            i = j;
            continue;
        };
        if after_quote > close_paren {
            i = close_paren + 1;
            continue;
        }
        let (line, _) = line_col(text, at);
        let (pattern_line, pattern_start_col) = line_col(text, content_start);
        let (_, pattern_end_col) = line_col(text, content_end);
        let (method_name, method_line) = match find_method_after(text, close_paren + 1) {
            Some((m, l)) => (Some(m), l),
            None => (None, line),
        };
        definitions.push(StepDefinition {
            path: path.to_owned(),
            annotation: ident.to_owned(),
            pattern,
            method_name,
            class_name: class_name.clone(),
            line,
            pattern_line,
            pattern_start_col,
            pattern_end_col,
        });
        let _ = method_line;
        i = close_paren + 1;
    }

    ParsedJava { path: path.to_owned(), package, class_name, runner_class, definitions }
}

/// Escapes text for a Java double-quoted string literal.
pub fn escape_java_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

/// `the user opens the login page` -> `theUserOpensTheLoginPage`.
pub fn method_name_for(text: &str) -> String {
    let mut words = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            cur.push(c);
        } else if !cur.is_empty() {
            words.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    let mut name = String::new();
    for (idx, w) in words.iter().enumerate() {
        let lower = w.to_ascii_lowercase();
        if idx == 0 {
            name.push_str(&lower);
        } else {
            let mut ch = lower.chars();
            if let Some(first) = ch.next() {
                name.push(first.to_ascii_uppercase());
                name.push_str(ch.as_str());
            }
        }
    }
    if name.is_empty() {
        name.push_str("step");
    }
    if name.as_bytes().first().is_some_and(|b| b.is_ascii_digit()) {
        name.insert_str(0, "step");
    }
    name.truncate(64);
    name
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedStep {
    pub annotation: String,
    pub pattern: String,
    pub method: String,
    pub step_text: String,
}

/// Generates a Java step definition for a feature step with an explicit
/// annotation name (`Given`, `When`, `Then`, `And`, `But`, `Step`).
pub fn generate_step_with_annotation(
    step_text: &str,
    annotation: &str,
    existing_methods: &BTreeSet<String>,
) -> GeneratedStep {
    let base = method_name_for(step_text);
    let mut method = base.clone();
    let mut n = 2u32;
    while existing_methods.contains(&method) {
        method = format!("{base}{n}");
        n += 1;
    }
    GeneratedStep {
        annotation: annotation.to_owned(),
        pattern: step_text_to_pattern(step_text),
        method,
        step_text: step_text.to_owned(),
    }
}

fn render_method(step: &GeneratedStep, indent: &str) -> String {
    let pattern = escape_java_string(&step.pattern);
    format!(
        "{indent}@{annotation}(\"{pattern}\")\n{indent}public void {method}() throws Throwable {{\n{indent}    // Write code here that turns the phrase above into concrete actions\n{indent}    throw new io.cucumber.java.PendingException();\n{indent}}}",
        indent = indent,
        annotation = step.annotation,
        pattern = pattern,
        method = step.method,
    )
}

/// Contents of a fresh `StepDefinitions.java` holding `steps`.
pub fn new_step_file(package: Option<&str>, class_name: &str, steps: &[GeneratedStep]) -> String {
    let package = package.unwrap_or("steps");
    let mut out = String::new();
    if !package.is_empty() {
        out.push_str(&format!("package {package};\n\n"));
    }
    out.push_str("import io.cucumber.java.en.*;\n\n");
    out.push_str(&format!("public class {class_name} {{\n"));
    for (i, step) in steps.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&render_method(step, "    "));
        out.push('\n');
    }
    out.push_str("}\n");
    out
}

/// Builds edits that append `steps` to an existing Java step class and add
/// any missing `io.cucumber.java.en.*` imports. Returns `(edits, method names)`.
pub fn append_steps_to_java(original: &str, steps: &[GeneratedStep]) -> Result<(Vec<TextEdit>, Vec<String>), String> {
    let close = original.rfind('}').ok_or_else(|| "the target file has no closing '}'".to_owned())?;
    let mut edits = Vec::new();
    let mut import_lines = String::new();
    if !original.contains("import io.cucumber.java.en.*;") {
        let mut needed: BTreeSet<&str> = BTreeSet::new();
        for step in steps {
            needed.insert(step.annotation.as_str());
        }
        let missing: Vec<&str> = needed
            .into_iter()
            .filter(|a| !original.contains(&format!("import io.cucumber.java.en.{a};")))
            .collect();
        if !missing.is_empty() {
            for a in &missing {
                import_lines.push_str(&format!("import io.cucumber.java.en.{a};\n"));
            }
            // Insert after the package declaration when there is one.
            let mut line_start = 0usize;
            let mut pos = Position::new(0, 0);
            for line in original.split_inclusive('\n') {
                let trimmed = line.trim_start();
                if trimmed.starts_with("package ") {
                    let next = line_start + line.len();
                    pos = text::position(original, next);
                    break;
                }
                line_start += line.len();
            }
            edits.push(TextEdit { range: Range::new(pos, pos), text: import_lines });
        }
    }

    let mut block = String::new();
    for step in steps {
        block.push('\n');
        block.push_str(&render_method(step, "    "));
    }
    block.push('\n');
    let pos = text::position(original, close);
    edits.push(TextEdit { range: Range::new(pos, pos), text: block });
    let methods = steps.iter().map(|s| s.method.clone()).collect();
    Ok((edits, methods))
}

/// Collects existing method names from Java source text (best-effort): any
/// `void name(` declaration.
pub fn existing_method_names(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut from = 0usize;
    while let Some(pos) = text[from..].find("void ") {
        let start = from + pos + 5;
        let bytes = text.as_bytes();
        let mut j = skip_whitespace(bytes, start);
        let name_start = j;
        while j < bytes.len() && is_ident_char(bytes[j]) {
            j += 1;
        }
        if j > name_start {
            out.insert(text[name_start..j].to_owned());
        }
        from = start;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEPS: &str = r#"package com.acme.steps;

import io.cucumber.java.en.Given;
import io.cucumber.java.en.When;

public class LoginSteps {
    @Given("the user opens the login page")
    public void theUserOpensTheLoginPage() {
        // no-op
    }

    @When(value = "the user enters \"([^\"]*)\" and (\\d+) attempts")
    public void theUserEntersAndAttempts(String user, int attempts) {
    }

    @Then("^the dashboard is shown$")
    public void theDashboardIsShown() throws Throwable {
    }
}
"#;

    #[test]
    fn parses_annotations_patterns_and_positions() {
        let parsed = parse_java("/p/LoginSteps.java", STEPS);
        assert_eq!(parsed.package.as_deref(), Some("com.acme.steps"));
        assert_eq!(parsed.class_name.as_deref(), Some("LoginSteps"));
        assert_eq!(parsed.definitions.len(), 3);
        let first = &parsed.definitions[0];
        assert_eq!(first.annotation, "Given");
        assert_eq!(first.pattern, "the user opens the login page");
        assert_eq!(first.method_name.as_deref(), Some("theUserOpensTheLoginPage"));
        assert_eq!(first.line, 6);
        let second = &parsed.definitions[1];
        assert_eq!(second.annotation, "When");
        assert_eq!(second.pattern, r#"the user enters "([^"]*)" and (\d+) attempts"#);
        assert_eq!(second.method_name.as_deref(), Some("theUserEntersAndAttempts"));
        let third = &parsed.definitions[2];
        assert_eq!(third.pattern, "^the dashboard is shown$");
        assert_eq!(third.method_name.as_deref(), Some("theDashboardIsShown"));
    }

    #[test]
    fn detects_runner_class_with_package() {
        let text = r#"package com.acme;

import io.cucumber.junit.platform.engine.Constants;
import org.junit.platform.suite.api.IncludeEngines;
import org.junit.platform.suite.api.Suite;

@Suite
@IncludeEngines("cucumber")
public class RunCucumberTest {
}
"#;
        let parsed = parse_java("/p/RunCucumberTest.java", text);
        assert_eq!(parsed.runner_class.as_deref(), Some("com.acme.RunCucumberTest"));

        let plain = parse_java("/p/UserService.java", "package com.acme;\npublic class UserService {}\n");
        assert!(plain.definitions.is_empty());
        assert!(plain.runner_class.is_none());
    }

    #[test]
    fn detects_testng_runner_classes() {
        let annotated = r#"package com.acme.runners;

import io.cucumber.testng.AbstractTestNGCucumberTests;
import io.cucumber.testng.CucumberOptions;
import org.testng.annotations.DataProvider;

@CucumberOptions(features = "classpath:features", glue = "com.acme")
public class RunCucumberTest extends AbstractTestNGCucumberTests {
    @Override
    @DataProvider(parallel = false)
    public Object[][] scenarios() {
        return super.scenarios();
    }
}
"#;
        let parsed = parse_java("/p/RunCucumberTest.java", annotated);
        assert_eq!(parsed.runner_class.as_deref(), Some("com.acme.runners.RunCucumberTest"));
        assert!(parsed.definitions.is_empty());
        let info = cucumber_runner_info(annotated).expect("runner info");
        assert_eq!(info.class, "com.acme.runners.RunCucumberTest");
        assert_eq!(info.line, 7);

        let plain_base = "package com.acme;\nimport io.cucumber.testng.AbstractTestNGCucumberTests;\npublic class CucumberTest extends AbstractTestNGCucumberTests {}\n";
        let parsed = parse_java("/p/CucumberTest.java", plain_base);
        assert_eq!(parsed.runner_class.as_deref(), Some("com.acme.CucumberTest"));

        let fully_qualified = "package com.acme;\n@io.cucumber.testng.CucumberOptions(features = \"classpath:features\")\npublic class CucumberIT {}\n";
        let parsed = parse_java("/p/CucumberIT.java", fully_qualified);
        assert_eq!(parsed.runner_class.as_deref(), Some("com.acme.CucumberIT"));

        let step_class = r#"package com.acme.steps;
import io.cucumber.java.en.Given;
public class LoginSteps {
    @Given("a step")
    public void aStep() {}
}
"#;
        let parsed = parse_java("/p/LoginSteps.java", step_class);
        assert!(parsed.runner_class.is_none());
    }

    #[test]
    fn generates_unique_method_names_and_new_file() {
        let mut existing = BTreeSet::new();
        let step = generate_step_with_annotation(r#"the user "alice" sends 3 requests"#, "When", &existing);
        assert_eq!(step.annotation, "When");
        assert_eq!(step.pattern, "the user {string} sends {int} requests");
        assert_eq!(step.method, "theUserAliceSends3Requests");
        existing.insert(step.method.clone());
        let dup = generate_step_with_annotation(r#"the user "alice" sends 3 requests"#, "When", &existing);
        assert_eq!(dup.method, "theUserAliceSends3Requests2");
        assert_eq!(method_name_for("123 go"), "step123Go");

        let file = new_step_file(None, "StepDefinitions", &[step]);
        assert!(file.contains("package steps;"));
        assert!(file.contains("import io.cucumber.java.en.*;"));
        assert!(file.contains("@When(\"the user {string} sends {int} requests\")"));
        assert!(file.contains("throws Throwable"));
    }

    #[test]
    fn appends_steps_and_missing_imports() {
        let original = "package com.acme;\n\nimport io.cucumber.java.en.Given;\n\npublic class Steps {\n}\n";
        let step = GeneratedStep {
            annotation: "Then".into(),
            pattern: "the end".into(),
            method: "theEnd".into(),
            step_text: "the end".into(),
        };
        let (edits, methods) = append_steps_to_java(original, &[step]).unwrap();
        assert_eq!(methods, vec!["theEnd".to_owned()]);
        assert_eq!(edits.len(), 2);
        assert!(edits[0].text.contains("import io.cucumber.java.en.Then;"));
        assert!(!edits[0].text.contains("import io.cucumber.java.en.Given;"));
        assert!(edits[1].text.contains("@Then(\"the end\")"));
        // Applying the edits in reverse order yields valid Java with the import before the class.
        let mut out = original.to_owned();
        for edit in edits.iter().rev() {
            // Convert positions to byte offsets for the test.
            let start = byte_offset(&out, edit.range.start);
            let end = byte_offset(&out, edit.range.end);
            out.replace_range(start..end, &edit.text);
        }
        assert!(out.contains("import io.cucumber.java.en.Then;\n"));
        assert!(out.contains("    @Then(\"the end\")\n"));
        assert!(out.ends_with("}\n"));
    }

    fn byte_offset(text: &str, pos: Position) -> usize {
        let mut line_start = 0usize;
        for _ in 0..pos.line {
            line_start += text[line_start..].find('\n').unwrap() + 1;
        }
        let mut units = 0u32;
        for (i, ch) in text[line_start..].char_indices() {
            if units >= pos.character {
                return line_start + i;
            }
            units += ch.len_utf16() as u32;
        }
        text.len()
    }
}
