//! A dependency-free Gherkin parser for `.feature` files (English and Turkish
//! keywords), tuned for editor providers: it keeps line/column ranges, tables,
//! Scenario Outline Examples and doc strings so features can be validated,
//! formatted, navigated and run without an external parser.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    English,
    Turkish,
    Russian,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    Given,
    When,
    Then,
    And,
    But,
    Star,
}

impl StepKind {
    pub fn annotation(self) -> &'static str {
        match self {
            Self::Given => "Given",
            Self::When => "When",
            Self::Then => "Then",
            Self::And => "And",
            Self::But => "But",
            Self::Star => "Step",
        }
    }

}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScenarioKind {
    Background,
    Scenario,
    Outline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeaderKind {
    Feature,
    Rule,
    Background,
    Scenario,
    Outline,
    Examples,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub line: u32,
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cell {
    pub text: String,
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TableRow {
    pub line: u32,
    pub cells: Vec<Cell>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub kind: StepKind,
    pub keyword: String,
    pub text: String,
    /// 0-based line.
    pub line: u32,
    /// UTF-16 column where the step text starts (after keyword and spacing).
    pub start_col: u32,
    /// UTF-16 column where the trimmed step text ends.
    pub end_col: u32,
    /// A data table attached to the step (the first row is its header).
    pub table: Vec<TableRow>,
    pub docstring: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Examples {
    pub line: u32,
    pub keyword: String,
    pub name: String,
    pub name_start: u32,
    pub name_end: u32,
    pub tags: Vec<Tag>,
    pub header: Option<TableRow>,
    pub rows: Vec<TableRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub kind: ScenarioKind,
    pub keyword: String,
    pub name: String,
    pub line: u32,
    pub name_start: u32,
    pub name_end: u32,
    pub end_line: u32,
    pub tags: Vec<Tag>,
    pub rule: Option<String>,
    pub steps: Vec<Step>,
    pub examples: Vec<Examples>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureHeader {
    pub name: String,
    pub keyword: String,
    pub line: u32,
    pub name_start: u32,
    pub name_end: u32,
    pub tags: Vec<Tag>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleHeader {
    pub name: String,
    pub line: u32,
    pub tags: Vec<Tag>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ParsedFeature {
    pub dialect: Dialect,
    pub feature: Option<FeatureHeader>,
    pub scenarios: Vec<Scenario>,
    pub rules: Vec<RuleHeader>,
    pub line_count: u32,
}

impl Default for Dialect {
    fn default() -> Self {
        Self::English
    }
}

impl Default for StepKind {
    fn default() -> Self {
        Self::Given
    }
}

impl Default for ScenarioKind {
    fn default() -> Self {
        Self::Scenario
    }
}

impl Default for Examples {
    fn default() -> Self {
        Self {
            line: 0,
            keyword: String::new(),
            name: String::new(),
            name_start: 0,
            name_end: 0,
            tags: Vec::new(),
            header: None,
            rows: Vec::new(),
        }
    }
}

impl Default for FeatureHeader {
    fn default() -> Self {
        Self {
            name: String::new(),
            keyword: String::new(),
            line: 0,
            name_start: 0,
            name_end: 0,
            tags: Vec::new(),
        }
    }
}

impl Default for Scenario {
    fn default() -> Self {
        Self {
            kind: ScenarioKind::Scenario,
            keyword: String::new(),
            name: String::new(),
            line: 0,
            name_start: 0,
            name_end: 0,
            end_line: 0,
            tags: Vec::new(),
            rule: None,
            steps: Vec::new(),
            examples: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepLine {
    pub kind: StepKind,
    pub keyword: String,
    /// Byte offset in the line where the step text starts.
    pub text_start_byte: usize,
    pub text_start_col: u32,
    pub text_end_byte: usize,
    pub text_end_col: u32,
    pub text: String,
}

pub fn utf16_len(s: &str) -> u32 {
    s.chars().map(|c| c.len_utf16() as u32).sum()
}

pub fn utf16_col(line: &str, byte: usize) -> u32 {
    let byte = byte.min(line.len());
    utf16_len(&line[..byte])
}

pub fn detect_dialect(text: &str) -> Dialect {
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(rest) = t.strip_prefix('#') {
            let rest = rest.trim();
            if let Some(code) = rest.strip_prefix("language:") {
                let code = code.trim();
                if code.eq_ignore_ascii_case("tr") {
                    return Dialect::Turkish;
                }
                if code.eq_ignore_ascii_case("ru") {
                    return Dialect::Russian;
                }
            }
            continue;
        }
        break;
    }
    Dialect::English
}

fn header_keywords(dialect: Dialect) -> &'static [(&'static str, HeaderKind)] {
    match dialect {
        Dialect::English => &[
            ("Scenario Outline", HeaderKind::Outline),
            ("Scenario Template", HeaderKind::Outline),
            ("Examples", HeaderKind::Examples),
            ("Scenarios", HeaderKind::Examples),
            ("Scenario", HeaderKind::Scenario),
            ("Example", HeaderKind::Scenario),
            ("Background", HeaderKind::Background),
            ("Feature", HeaderKind::Feature),
            ("Rule", HeaderKind::Rule),
        ],
        Dialect::Turkish => &[
            ("Senaryo Taslağı", HeaderKind::Outline),
            ("Senaryo taslağı", HeaderKind::Outline),
            ("Senaryo şablonu", HeaderKind::Outline),
            ("Örnekler", HeaderKind::Examples),
            ("Değerler", HeaderKind::Examples),
            ("Senaryo", HeaderKind::Scenario),
            ("Özellik", HeaderKind::Feature),
            ("Yetenek", HeaderKind::Feature),
            ("Geçmiş", HeaderKind::Background),
            ("Arka Plan", HeaderKind::Background),
            ("Örnek", HeaderKind::Scenario),
            ("Kural", HeaderKind::Rule),
        ],
        Dialect::Russian => &[
            ("Структура сценария", HeaderKind::Outline),
            ("Шаблон сценария", HeaderKind::Outline),
            ("Примеры", HeaderKind::Examples),
            ("Значения", HeaderKind::Examples),
            ("Пример", HeaderKind::Scenario),
            ("Сценарий", HeaderKind::Scenario),
            ("Предыстория", HeaderKind::Background),
            ("Контекст", HeaderKind::Background),
            ("Функциональность", HeaderKind::Feature),
            ("Функция", HeaderKind::Feature),
            ("Функционал", HeaderKind::Feature),
            ("Свойство", HeaderKind::Feature),
            ("Фича", HeaderKind::Feature),
            ("Правило", HeaderKind::Rule),
        ],
    }
}

/// Parses a header line (after trimming leading whitespace) into
/// `(kind, keyword, name, name_start_col, name_end_col)`.
fn match_header(trimmed: &str, line: &str, indent_byte: usize, dialect: Dialect) -> Option<(HeaderKind, String, String, u32, u32)> {
    for &(kw, kind) in header_keywords(dialect) {
        if !trimmed.starts_with(kw) {
            continue;
        }
        let mut rest = &trimmed[kw.len()..];
        let kw_trimmed = rest.trim_start();
        if !kw_trimmed.starts_with(':') {
            continue;
        }
        rest = &kw_trimmed[1..];
        let lead = rest.len() - rest.trim_start().len();
        let name = rest.trim().to_owned();
        // Byte offset of the name in the original line.
        let kw_end_byte = indent_byte + kw.len() + (trimmed[kw.len()..].len() - kw_trimmed.len()) + 1 + lead;
        let name_start = utf16_col(line, kw_end_byte);
        let name_end = name_start + utf16_len(&name);
        return Some((kind, kw.to_owned(), name, name_start, name_end));
    }
    None
}

fn step_keywords(dialect: Dialect) -> &'static [(&'static str, StepKind)] {
    match dialect {
        Dialect::English => &[
            ("Given", StepKind::Given),
            ("When", StepKind::When),
            ("Then", StepKind::Then),
            ("And", StepKind::And),
            ("But", StepKind::But),
            ("*", StepKind::Star),
        ],
        Dialect::Turkish => &[
            ("Varsayılan olarak", StepKind::Given),
            ("Buna ek olarak", StepKind::And),
            ("Netice itibariyle", StepKind::Then),
            ("Buna binaen", StepKind::Then),
            ("Bunun üzerine", StepKind::Then),
            ("Farz edelim ki", StepKind::Given),
            ("Kabul edelim ki", StepKind::Given),
            ("Varsayalım ki", StepKind::Given),
            ("Halihazırda", StepKind::Given),
            ("Diyelim ki", StepKind::Given),
            ("Başlangıçta", StepKind::Given),
            ("Biliniyor ki", StepKind::Given),
            ("Ne zaman ki", StepKind::When),
            ("Bu durumda", StepKind::Then),
            ("O takdirde", StepKind::Then),
            ("Sonuç olarak", StepKind::Then),
            ("Ne zaman", StepKind::When),
            ("Meğer ki", StepKind::But),
            ("Buna mukabil", StepKind::But),
            ("Aksi halde", StepKind::But),
            ("Önceden", StepKind::Given),
            ("Geçmişte", StepKind::Given),
            ("Daha önce", StepKind::Given),
            ("Sistemde", StepKind::Given),
            ("Mevcut", StepKind::Given),
            ("Eğer ki", StepKind::When),
            ("Şayet", StepKind::When),
            ("Eğer", StepKind::When),
            ("O zaman", StepKind::Then),
            ("Beklenen", StepKind::Then),
            ("Böylece", StepKind::Then),
            ("Şu halde", StepKind::Then),
            ("Hem de", StepKind::And),
            ("Bir de", StepKind::And),
            ("Ayrıca", StepKind::And),
            ("İlaveten", StepKind::And),
            ("Fakat", StepKind::But),
            ("Yalnız", StepKind::But),
            ("Ancak", StepKind::But),
            ("Lakin", StepKind::But),
            ("Ama", StepKind::But),
            ("Zaten", StepKind::Given),
            ("Ve", StepKind::And),
            ("*", StepKind::Star),
        ],
        Dialect::Russian => &[
            ("Допустим", StepKind::Given),
            ("Дано", StepKind::Given),
            ("Пусть", StepKind::Given),
            ("Когда", StepKind::When),
            ("Если", StepKind::When),
            ("То", StepKind::Then),
            ("Затем", StepKind::Then),
            ("Тогда", StepKind::Then),
            ("И", StepKind::And),
            ("К тому же", StepKind::And),
            ("Также", StepKind::And),
            ("Но", StepKind::But),
            ("А", StepKind::But),
            ("Иначе", StepKind::But),
            ("*", StepKind::Star),
        ],
    }
}

/// Parses one line as a step, if it is one. Byte offsets refer to `line`.
pub fn step_line_info(line: &str, dialect: Dialect) -> Option<StepLine> {
    let indent = line.len() - line.trim_start().len();
    let trimmed_full = line.trim_end();
    let trimmed = &trimmed_full[indent..];
    for &(kw, kind) in step_keywords(dialect) {
        if !trimmed.starts_with(kw) {
            continue;
        }
        let after = &trimmed[kw.len()..];
        let ok = if kw == "*" {
            after.is_empty() || after.starts_with(char::is_whitespace)
        } else {
            after.starts_with(char::is_whitespace)
        };
        if !ok {
            continue;
        }
        let kw_end_byte = indent + kw.len();
        let after_bytes = &line[kw_end_byte..trimmed_full.len().max(kw_end_byte)];
        let lead = after_bytes.len() - after_bytes.trim_start().len();
        let text_start_byte = (kw_end_byte + lead).min(trimmed_full.len());
        let text_end_byte = trimmed_full.len();
        let raw_text = &line[text_start_byte..text_end_byte];
        let lead_trim = raw_text.len() - raw_text.trim_start().len();
        let start_byte = text_start_byte + lead_trim;
        let text = line[start_byte..text_end_byte].to_owned();
        return Some(StepLine {
            kind,
            keyword: kw.to_owned(),
            text_start_byte: start_byte,
            text_start_col: utf16_col(line, start_byte),
            text_end_byte,
            text_end_col: utf16_col(line, text_end_byte),
            text,
        });
    }
    None
}

pub fn parse_tags(line: &str, line_no: u32) -> Vec<Tag> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, ch) in line.char_indices() {
        if ch.is_whitespace() {
            if let Some(s) = start.take() {
                let name = line[s..i].to_owned();
                if name.starts_with('@') {
                    out.push(Tag { name, line: line_no, start: utf16_col(line, s), end: utf16_col(line, i) });
                }
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        let name = line[s..].to_owned();
        if name.starts_with('@') {
            out.push(Tag { name, line: line_no, start: utf16_col(line, s), end: utf16_col(line, line.len()) });
        }
    }
    out
}

/// Parses a Gherkin table row into cells with UTF-16 ranges. A pipe escaped as
/// `\|` stays inside its cell.
pub fn parse_table_row(line: &str, line_no: u32) -> TableRow {
    if !line.trim_start().starts_with('|') {
        return TableRow { line: line_no, cells: Vec::new() };
    }
    let mut parts: Vec<(usize, usize)> = Vec::new();
    let mut seg_start = 0usize;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
        } else if ch == '|' {
            parts.push((seg_start, i));
            seg_start = i + 1;
        }
    }
    parts.push((seg_start, line.len()));
    let mut cells = Vec::new();
    let count = parts.len();
    for (idx, (s, e)) in parts.into_iter().enumerate() {
        let raw = &line[s..e];
        if raw.trim().is_empty() && (idx == 0 || idx + 1 == count) {
            continue;
        }
        let lead = raw.len() - raw.trim_start().len();
        let trimmed = raw.trim();
        let byte_start = s + lead;
        let byte_end = byte_start + trimmed.len();
        cells.push(Cell {
            text: trimmed.to_owned(),
            start: utf16_col(line, byte_start),
            end: utf16_col(line, byte_end),
        });
    }
    TableRow { line: line_no, cells }
}

fn touch_scenario(parsed: &mut ParsedFeature, si: Option<usize>, line: u32) {
    if let Some(i) = si
        && let Some(s) = parsed.scenarios.get_mut(i)
    {
        s.end_line = s.end_line.max(line);
    }
}

/// Parses a `.feature` document. Malformed or incomplete text never panics;
/// unknown lines are kept out of the structure.
pub fn parse_feature(text: &str) -> ParsedFeature {
    let dialect = detect_dialect(text);
    let mut parsed = ParsedFeature {
        dialect,
        feature: None,
        scenarios: Vec::new(),
        rules: Vec::new(),
        line_count: text.lines().count() as u32,
    };
    let mut pending_tags: Vec<Tag> = Vec::new();
    let mut current_rule: Option<String> = None;
    let mut current_scenario: Option<usize> = None;
    let mut current_step: Option<usize> = None;
    let mut in_examples = false;
    let mut current_examples: Option<usize> = None;
    let mut docstring_fence: Option<&'static str> = None;

    for (idx, raw_line) in text.split('\n').enumerate() {
        let line_no = idx as u32;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed_full = line.trim_end();
        let indent = line.len() - line.trim_start().len();
        let trimmed = &trimmed_full[indent.min(trimmed_full.len())..];
        if trimmed.is_empty() {
            continue;
        }

        if let Some(fence) = docstring_fence {
            if trimmed.starts_with(fence) {
                docstring_fence = None;
            }
            continue;
        }

        if trimmed.starts_with('#') {
            continue;
        }

        // Doc string opening after a step.
        if trimmed.starts_with("\"\"\"") || trimmed.starts_with("```") {
            let fence = if trimmed.starts_with("\"\"\"") { "\"\"\"" } else { "```" };
            if let Some(si) = current_scenario
                && let Some(st) = current_step
                && let Some(sc) = parsed.scenarios.get_mut(si)
                && let Some(step) = sc.steps.get_mut(st)
            {
                step.docstring = true;
                docstring_fence = Some(fence);
                touch_scenario(&mut parsed, Some(si), line_no);
            }
            continue;
        }

        // Tag lines.
        if trimmed.starts_with('@') {
            pending_tags.extend(parse_tags(line, line_no));
            touch_scenario(&mut parsed, current_scenario, line_no);
            continue;
        }

        // Table rows.
        if trimmed.starts_with('|') {
            let row = parse_table_row(line, line_no);
            if row.cells.is_empty() {
                continue;
            }
            if in_examples {
                if let Some(si) = current_scenario
                    && let Some(ei) = current_examples
                    && let Some(sc) = parsed.scenarios.get_mut(si)
                    && let Some(ex) = sc.examples.get_mut(ei)
                {
                    if ex.header.is_none() {
                        ex.header = Some(row);
                    } else {
                        ex.rows.push(row);
                    }
                    touch_scenario(&mut parsed, Some(si), line_no);
                }
            } else if let Some(si) = current_scenario
                && let Some(st) = current_step
                && let Some(sc) = parsed.scenarios.get_mut(si)
                && let Some(step) = sc.steps.get_mut(st)
            {
                step.table.push(row);
                touch_scenario(&mut parsed, Some(si), line_no);
            }
            continue;
        }

        if let Some((kind, keyword, name, name_start, name_end)) =
            match_header(trimmed, line, indent, parsed.dialect)
        {
            let tags = std::mem::take(&mut pending_tags);
            match kind {
                HeaderKind::Feature => {
                    parsed.feature = Some(FeatureHeader {
                        name,
                        keyword,
                        line: line_no,
                        name_start,
                        name_end,
                        tags,
                    });
                    current_rule = None;
                    current_scenario = None;
                    current_step = None;
                    in_examples = false;
                    current_examples = None;
                }
                HeaderKind::Rule => {
                    parsed.rules.push(RuleHeader { name: name.clone(), line: line_no, tags });
                    current_rule = Some(name);
                    current_scenario = None;
                    current_step = None;
                    in_examples = false;
                    current_examples = None;
                }
                HeaderKind::Background | HeaderKind::Scenario | HeaderKind::Outline => {
                    let skind = match kind {
                        HeaderKind::Background => ScenarioKind::Background,
                        HeaderKind::Outline => ScenarioKind::Outline,
                        _ => ScenarioKind::Scenario,
                    };
                    parsed.scenarios.push(Scenario {
                        kind: skind,
                        keyword,
                        name,
                        line: line_no,
                        name_start,
                        name_end,
                        end_line: line_no,
                        tags,
                        rule: current_rule.clone(),
                        steps: Vec::new(),
                        examples: Vec::new(),
                    });
                    current_scenario = Some(parsed.scenarios.len() - 1);
                    current_step = None;
                    in_examples = false;
                    current_examples = None;
                }
                HeaderKind::Examples => {
                    if let Some(si) = current_scenario
                        && let Some(sc) = parsed.scenarios.get_mut(si)
                        && sc.kind == ScenarioKind::Outline
                    {
                        sc.examples.push(Examples {
                            line: line_no,
                            keyword,
                            name,
                            name_start,
                            name_end,
                            tags,
                            header: None,
                            rows: Vec::new(),
                        });
                        in_examples = true;
                        current_examples = Some(sc.examples.len() - 1);
                        current_step = None;
                        touch_scenario(&mut parsed, Some(si), line_no);
                    }
                }
            }
            continue;
        }

        if let Some(info) = step_line_info(line, parsed.dialect) {
            if let Some(si) = current_scenario
                && let Some(sc) = parsed.scenarios.get_mut(si)
            {
                sc.steps.push(Step {
                    kind: info.kind,
                    keyword: info.keyword,
                    text: info.text,
                    line: line_no,
                    start_col: info.text_start_col,
                    end_col: info.text_end_col,
                    table: Vec::new(),
                    docstring: false,
                });
                current_step = Some(sc.steps.len() - 1);
                in_examples = false;
                current_examples = None;
                touch_scenario(&mut parsed, Some(si), line_no);
            }
            continue;
        }
    }
    parsed
}

/// Placeholder occurrences such as `<name>` in a Scenario Outline variable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placeholder {
    pub name: String,
    /// UTF-16 offsets relative to the input string.
    pub start: u32,
    pub end: u32,
}

pub fn placeholders(text: &str) -> Vec<Placeholder> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].1 != '<' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < chars.len() && chars[j].1 != '>' && chars[j].1 != '<' && chars[j].1 != '\n' {
            j += 1;
        }
        if j < chars.len() && chars[j].1 == '>' && j > i + 1 {
            let start_byte = chars[i].0;
            let end_byte = chars[j].0 + 1;
            let name = text[start_byte + 1..chars[j].0].to_owned();
            out.push(Placeholder {
                name,
                start: utf16_len(&text[..start_byte]),
                end: utf16_len(&text[..end_byte]),
            });
            i = j + 1;
        } else {
            i += 1;
        }
    }
    out
}

/// Values of the first Examples row of a Scenario Outline, by column header.
pub fn outline_values(scenario: &Scenario) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for ex in &scenario.examples {
        let Some(header) = &ex.header else { continue };
        let Some(row) = ex.rows.first() else { continue };
        for (i, cell) in header.cells.iter().enumerate() {
            if let Some(value) = row.cells.get(i) {
                out.insert(cell.text.clone(), value.text.clone());
            }
        }
        break;
    }
    out
}

/// Replaces `<name>` placeholders with values from `values`, leaving unknown
/// placeholders untouched.
pub fn substitute_placeholders(text: &str, values: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut last = 0usize;
    for p in placeholders(text) {
        // Convert UTF-16 offsets back to bytes through a small scan of `text`.
        let start = byte_of_utf16(text, p.start).unwrap_or(last);
        let end = byte_of_utf16(text, p.end).unwrap_or(start);
        if start < last || end < start || end > text.len() {
            continue;
        }
        out.push_str(&text[last..start]);
        if let Some(v) = values.get(&p.name) {
            out.push_str(v);
        } else {
            out.push_str(&text[start..end]);
        }
        last = end;
    }
    out.push_str(&text[last.min(text.len())..]);
    out
}

fn byte_of_utf16(text: &str, mut offset: u32) -> Option<usize> {
    if offset == 0 {
        return Some(0);
    }
    for (byte, ch) in text.char_indices() {
        let w = ch.len_utf16() as u32;
        if offset == w {
            return Some(byte + ch.len_utf8());
        }
        if offset < w {
            return None;
        }
        offset -= w;
    }
    None
}

/// Substitutes placeholders using the first Examples row; other text is unchanged.
pub fn matched_step_text(scenario: &Scenario, step: &Step) -> String {
    if scenario.kind == ScenarioKind::Outline {
        let values = outline_values(scenario);
        if !values.is_empty() {
            return substitute_placeholders(&step.text, &values);
        }
    }
    step.text.clone()
}

/// The step on a line, with its owning scenario.
pub fn step_at_line(parsed: &ParsedFeature, line: u32) -> Option<(&Scenario, &Step)> {
    for sc in &parsed.scenarios {
        for step in &sc.steps {
            if step.line == line {
                return Some((sc, step));
            }
        }
    }
    None
}

/// Parses one table row into raw cell texts (trimmed, escape kept), used by the formatter.
pub fn raw_table_cells(line: &str) -> Vec<String> {
    let row = parse_table_row(line, 0);
    row.cells.into_iter().map(|c| c.text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEATURE: &str = r#"@login
Feature: Login
  As a user I want to log in

  Background:
    Given the app is running

  @smoke
  Scenario: Successful login
    Given the user opens the login page
    When the user enters "alice" and 3 attempts
      | field | value |
      | name  | alice |
    Then the dashboard is shown
    """
    a doc string
    """

  Scenario Outline: Wrong passwords
    Given the user tries <password>
    Then the error <error> appears

    Examples:
      | password | error |
      | wrong    | bad   |
"#;

    #[test]
    fn parses_feature_scenarios_steps_tables_examples() {
        let f = parse_feature(FEATURE);
        assert_eq!(f.dialect, Dialect::English);
        let head = f.feature.expect("feature");
        assert_eq!(head.name, "Login");
        assert_eq!(head.line, 1);
        assert_eq!(head.tags[0].name, "@login");
        assert_eq!(f.scenarios.len(), 3);
        let bg = &f.scenarios[0];
        assert_eq!(bg.kind, ScenarioKind::Background);
        assert_eq!(bg.steps.len(), 1);
        assert_eq!(bg.steps[0].text, "the app is running");

        let login = &f.scenarios[1];
        assert_eq!(login.tags[0].name, "@smoke");
        assert_eq!(login.steps.len(), 3);
        let when = &login.steps[1];
        assert_eq!(when.text, r#"the user enters "alice" and 3 attempts"#);
        assert_eq!(when.table.len(), 2);
        assert_eq!(when.table[0].cells[0].text, "field");
        assert_eq!(when.table[1].cells[1].text, "alice");
        assert!(login.steps[2].docstring);

        let outline = &f.scenarios[2];
        assert_eq!(outline.kind, ScenarioKind::Outline);
        assert_eq!(outline.examples.len(), 1);
        assert_eq!(outline.examples[0].header.as_ref().unwrap().cells[0].text, "password");
        assert_eq!(outline.examples[0].rows.len(), 1);
        assert_eq!(matched_step_text(outline, &outline.steps[0]), "the user tries wrong");
        assert_eq!(matched_step_text(outline, &outline.steps[1]), "the error bad appears");
    }

    #[test]
    fn finds_placeholders_with_utf16_ranges() {
        let ps = placeholders("the <name> has <count>");
        assert_eq!(ps.len(), 2);
        assert_eq!(ps[0].name, "name");
        assert_eq!((ps[0].start, ps[0].end), (4, 10));
        assert_eq!(ps[1].name, "count");
    }

    #[test]
    fn step_line_info_handles_indentation_and_keywords() {
        let info = step_line_info("    Given the user logs in", Dialect::English).unwrap();
        assert_eq!(info.kind, StepKind::Given);
        assert_eq!(info.text, "the user logs in");
        assert_eq!(info.keyword, "Given");
        assert_eq!(info.text_start_col, 10);
        let star = step_line_info("  * something", Dialect::English).unwrap();
        assert_eq!(star.kind, StepKind::Star);
        assert_eq!(star.text, "something");
        assert!(step_line_info("  Givenx not a step", Dialect::English).is_none());
    }

    #[test]
    fn parses_turkish_dialect() {
        let text = "# language: tr\nÖzellik: Giriş\n  Senaryo: Başarılı giriş\n    Diyelim ki kullanıcı giriş yapar\n    O zaman panel görünür\n";
        let f = parse_feature(text);
        assert_eq!(f.dialect, Dialect::Turkish);
        assert_eq!(f.feature.unwrap().name, "Giriş");
        assert_eq!(f.scenarios.len(), 1);
        assert_eq!(f.scenarios[0].steps.len(), 2);
        assert_eq!(f.scenarios[0].steps[0].kind, StepKind::Given);
        assert_eq!(f.scenarios[0].steps[0].text, "kullanıcı giriş yapar");
        assert_eq!(f.scenarios[0].steps[1].kind, StepKind::Then);
    }

    #[test]
    fn parses_russian_dialect() {
        let text = "#language:ru\nФункциональность: Вход\n  Сценарий: Успешный вход\n    Дано пользователь открывает страницу\n    Когда пользователь вводит данные\n    Тогда панель видна\n";
        let f = parse_feature(text);
        assert_eq!(f.dialect, Dialect::Russian);
        assert_eq!(f.feature.unwrap().name, "Вход");
        assert_eq!(f.scenarios.len(), 1);
        assert_eq!(f.scenarios[0].steps.len(), 3);
        assert_eq!(f.scenarios[0].steps[0].kind, StepKind::Given);
        assert_eq!(f.scenarios[0].steps[0].text, "пользователь открывает страницу");
        assert_eq!(f.scenarios[0].steps[1].kind, StepKind::When);
        assert_eq!(f.scenarios[0].steps[2].kind, StepKind::Then);
    }

    #[test]
    fn table_cells_keep_escaped_pipes() {
        let row = parse_table_row("      | a \\| b | c |", 0);
        assert_eq!(row.cells.len(), 2);
        assert_eq!(row.cells[0].text, "a \\| b");
    }
}
