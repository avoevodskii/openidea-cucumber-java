//! Gherkin formatter: indentation by section, aligned data tables, collapsed
//! blank lines and trimmed whitespace. Used by the `formatting` language
//! feature (Reformat Code / format on save).

use crate::gherkin::{Dialect, detect_dialect, raw_table_cells, step_line_info};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatSettings {
    pub tab_size: u32,
    pub insert_spaces: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Header {
    Feature,
    Rule,
    Scenario,
    Examples,
}

fn header_kind(trimmed: &str, dialect: Dialect) -> Option<Header> {
    const EN: &[(&str, Header)] = &[
        ("Scenario Outline", Header::Scenario),
        ("Scenario Template", Header::Scenario),
        ("Feature", Header::Feature),
        ("Rule", Header::Rule),
        ("Background", Header::Scenario),
        ("Scenario", Header::Scenario),
        ("Example", Header::Scenario),
        ("Examples", Header::Examples),
        ("Scenarios", Header::Examples),
    ];
    const TR: &[(&str, Header)] = &[
        ("Senaryo Taslağı", Header::Scenario),
        ("Senaryo taslağı", Header::Scenario),
        ("Senaryo şablonu", Header::Scenario),
        ("Örnekler", Header::Examples),
        ("Değerler", Header::Examples),
        ("Özellik", Header::Feature),
        ("Yetenek", Header::Feature),
        ("Senaryo", Header::Scenario),
        ("Örnek", Header::Scenario),
        ("Geçmiş", Header::Scenario),
        ("Arka Plan", Header::Scenario),
        ("Kural", Header::Rule),
    ];
    let list = if dialect == Dialect::Turkish { TR } else { EN };
    for &(kw, kind) in list {
        if trimmed.starts_with(kw) {
            let rest = trimmed[kw.len()..].trim_start();
            if rest.starts_with(':') {
                return Some(kind);
            }
        }
    }
    None
}

/// Formats a `.feature` document. Returns the formatted text (without
/// changing whether the document ends with a newline).
pub fn format_feature(text: &str, settings: FormatSettings) -> String {
    if text.trim().is_empty() {
        return String::new();
    }
    let dialect = detect_dialect(text);
    let unit = if settings.insert_spaces {
        " ".repeat(settings.tab_size.max(1) as usize)
    } else {
        "\t".to_string()
    };
    let ind = |level: u32| unit.repeat(level as usize);

    let raw_lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let mut out: Vec<String> = Vec::new();
    let mut pending_tags: Vec<String> = Vec::new();
    let mut want_blank = false;
    let mut in_feature = false;
    let mut in_rule = false;
    let mut scenario_indent: u32 = 1;
    let mut step_indent: u32 = 2;
    let mut examples_indent: u32 = 2;
    let mut in_examples = false;
    let mut docstring_fence: Option<&'static str> = None;
    let mut docstring_indent: u32 = 2;
    let mut context_indent: u32 = 0;
    let mut i = 0usize;

    let flush_blank = |out: &mut Vec<String>, want_blank: &mut bool| {
        if *want_blank && !out.is_empty() {
            out.push(String::new());
        }
        *want_blank = false;
    };
    let flush_tags = |out: &mut Vec<String>, tags: &mut Vec<String>, level: u32, ind: &dyn Fn(u32) -> String, want_blank: &mut bool| {
        if tags.is_empty() {
            return;
        }
        flush_blank(out, want_blank);
        for tag in tags.drain(..) {
            let parts: Vec<&str> = tag.split_whitespace().collect();
            out.push(format!("{}{}", ind(level), parts.join(" ")));
        }
    };

    while i < raw_lines.len() {
        let raw = raw_lines[i];
        let line = raw.trim_end();
        let trimmed = line.trim_start();

        // Inside a doc string: keep content verbatim (trailing whitespace trimmed).
        if let Some(fence) = docstring_fence {
            if trimmed.starts_with(fence) {
                out.push(format!("{}{}", ind(docstring_indent), fence));
                docstring_fence = None;
            } else {
                out.push(line.to_owned());
            }
            i += 1;
            continue;
        }

        if trimmed.is_empty() {
            want_blank = true;
            i += 1;
            continue;
        }

        if trimmed.starts_with('#') {
            flush_blank(&mut out, &mut want_blank);
            let level = if in_feature { context_indent } else { 0 };
            out.push(format!("{}{}", ind(level), trimmed));
            i += 1;
            continue;
        }

        // Consecutive tag lines are placed above their element.
        if trimmed.starts_with('@') {
            pending_tags.push(trimmed.to_owned());
            i += 1;
            continue;
        }

        // Consecutive table rows are aligned together.
        if trimmed.starts_with('|') {
            let table_indent = if in_examples { examples_indent + 1 } else { step_indent + 1 };
            let mut rows: Vec<Vec<String>> = Vec::new();
            while i < raw_lines.len() {
                let r = raw_lines[i].trim_end();
                if !r.trim_start().starts_with('|') {
                    break;
                }
                rows.push(raw_table_cells(r.trim_start()));
                i += 1;
            }
            let mut widths: Vec<usize> = Vec::new();
            for row in &rows {
                for (c, cell) in row.iter().enumerate() {
                    let w = cell.chars().count();
                    if widths.len() <= c {
                        widths.push(w);
                    } else {
                        widths[c] = widths[c].max(w);
                    }
                }
            }
            flush_tags(&mut out, &mut pending_tags, table_indent, &ind, &mut want_blank);
            flush_blank(&mut out, &mut want_blank);
            for row in rows {
                let mut line = String::new();
                line.push_str(&ind(table_indent));
                line.push('|');
                for (c, cell) in row.iter().enumerate() {
                    let width = widths.get(c).copied().unwrap_or(0);
                    let pad = width.saturating_sub(cell.chars().count());
                    line.push(' ');
                    line.push_str(cell);
                    line.push_str(&" ".repeat(pad));
                    line.push_str(" |");
                }
                out.push(line);
            }
            continue;
        }

        if trimmed.starts_with("\"\"\"") || trimmed.starts_with("```") {
            let fence = if trimmed.starts_with("\"\"\"") { "\"\"\"" } else { "```" };
            docstring_indent = step_indent + 1;
            flush_blank(&mut out, &mut want_blank);
            out.push(format!("{}{}", ind(docstring_indent), fence));
            docstring_fence = Some(fence);
            i += 1;
            continue;
        }

        if let Some(kind) = header_kind(trimmed, dialect) {
            match kind {
                Header::Feature => {
                    in_feature = true;
                    in_rule = false;
                    in_examples = false;
                    scenario_indent = 1;
                    step_indent = 2;
                    examples_indent = 2;
                    context_indent = 1;
                    flush_tags(&mut out, &mut pending_tags, 0, &ind, &mut want_blank);
                    flush_blank(&mut out, &mut want_blank);
                    out.push(trimmed.to_owned());
                }
                Header::Rule => {
                    in_rule = true;
                    in_examples = false;
                    let level = if in_feature { 1 } else { 0 };
                    context_indent = level + 1;
                    flush_tags(&mut out, &mut pending_tags, level, &ind, &mut want_blank);
                    flush_blank(&mut out, &mut want_blank);
                    out.push(format!("{}{}", ind(level), trimmed));
                }
                Header::Scenario => {
                    let level = if in_rule { 2 } else if in_feature { 1 } else { 0 };
                    scenario_indent = level;
                    step_indent = level + 1;
                    examples_indent = level + 1;
                    in_examples = false;
                    context_indent = level + 1;
                    flush_tags(&mut out, &mut pending_tags, level, &ind, &mut want_blank);
                    flush_blank(&mut out, &mut want_blank);
                    out.push(format!("{}{}", ind(level), trimmed));
                }
                Header::Examples => {
                    let level = scenario_indent + 1;
                    examples_indent = level;
                    in_examples = true;
                    context_indent = level + 1;
                    flush_tags(&mut out, &mut pending_tags, level, &ind, &mut want_blank);
                    flush_blank(&mut out, &mut want_blank);
                    out.push(format!("{}{}", ind(level), trimmed));
                }
            }
            i += 1;
            continue;
        }

        if let Some(info) = step_line_info(line, dialect) {
            in_examples = false;
            flush_tags(&mut out, &mut pending_tags, step_indent, &ind, &mut want_blank);
            flush_blank(&mut out, &mut want_blank);
            let normalized = if info.text.is_empty() {
                info.keyword.clone()
            } else {
                format!("{} {}", info.keyword, info.text)
            };
            out.push(format!("{}{}", ind(step_indent), normalized));
            i += 1;
            continue;
        }

        // Free-form description lines.
        flush_tags(&mut out, &mut pending_tags, context_indent, &ind, &mut want_blank);
        flush_blank(&mut out, &mut want_blank);
        out.push(format!("{}{}", ind(context_indent), trimmed));
        i += 1;
    }

    if out.is_empty() {
        return String::new();
    }
    let mut result = out.join("\n");
    if text.ends_with('\n') {
        result.push('\n');
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: FormatSettings = FormatSettings { tab_size: 2, insert_spaces: true };

    #[test]
    fn formats_indentation_tables_and_blank_lines() {
        let input = "@smoke\nFeature: Login\nDescription here\n\n\n  Background:\n  Given the app runs\n\n  @ui @slow\n  Scenario Outline: Run <n>\n  Given step <n>\n    | a | longcell |\n    | bb | x |\n\n  Examples:\n  | n |\n  | 1 |\n";
        let out = format_feature(input, SETTINGS);
        let expected = "@smoke\nFeature: Login\n  Description here\n\n  Background:\n    Given the app runs\n\n  @ui @slow\n  Scenario Outline: Run <n>\n    Given step <n>\n      | a  | longcell |\n      | bb | x        |\n\n    Examples:\n      | n |\n      | 1 |\n";
        assert_eq!(out, expected);
    }

    #[test]
    fn keeps_doc_strings_trimmed_and_closes_them_at_step_indent() {
        let input = "Feature: X\nScenario: Y\n    Given a\n    \"\"\"\n    line with trailing   \n      indented\n    \"\"\"\n    Then b";
        let out = format_feature(input, SETTINGS);
        let expected = "Feature: X\n  Scenario: Y\n    Given a\n      \"\"\"\n    line with trailing\n      indented\n      \"\"\"\n    Then b";
        assert_eq!(out, expected);
    }

    #[test]
    fn formats_rules_and_turkish_keywords() {
        let input = "# language: tr\nÖzellik: Giriş\nKural: giriş kuralı\nSenaryo: başarılı\nDiyelim ki kullanıcı giriş yapar\nO zaman panel görünür\n";
        let out = format_feature(input, SETTINGS);
        let expected = "# language: tr\nÖzellik: Giriş\n  Kural: giriş kuralı\n    Senaryo: başarılı\n      Diyelim ki kullanıcı giriş yapar\n      O zaman panel görünür\n";
        assert_eq!(out, expected);
    }
}
