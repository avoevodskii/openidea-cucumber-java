//! Cucumber Java for OpenIDEA: Gherkin completion, hover documentation,
//! Scenario Outline and data-table diagnostics, Java step-definition
//! generation, formatting, a project step index and scenario run integration.

mod cache;
mod panel;
mod cucumber_expr;
mod format;
mod gherkin;
mod java_steps;

use cache::{CucumberCache, is_feature_path, is_java_path, relative_to};
use serde_json::json;
use cucumber_expr::{match_step, snippet_for_pattern};
use format::{FormatSettings, format_feature};
use gherkin::{
    Dialect, ParsedFeature, ScenarioKind, detect_dialect, matched_step_text, parse_feature, placeholders,
    step_at_line, step_line_info, utf16_len,
};
use java_steps::{
    GeneratedStep, StepDefinition, append_steps_to_java, cucumber_runner_info, existing_method_names,
    generate_step_with_annotation, new_step_file,
};

use openidea_plugin::diagnostics::DiagnosticsProvider;
use openidea_plugin::file_actions::{FileAction, FileActions, FileOperation};
use openidea_plugin::hover::{Hover, HoverProvider};
use openidea_plugin::indexing::{Document as IndexDoc, DocumentIndexer, Edges};
use openidea_plugin::language_features::{
    CodeLens, DocumentSymbol, FormatOptions, GutterAction, Highlight, LanguageFeatures,
};
use openidea_plugin::providers::{CompletionItem, CompletionKind, Document as EdDoc, Providers};
use openidea_plugin::views::{View, ViewEvent, Viewport, Views};
use panel::PageMessage;
use openidea_plugin::{
    Diagnostic, Error, Event, Invocation, Location, Plugin, Position, Project, Range, RelatedInformation, Severity,
    TextEdit, TextQuery, host, register_plugin,
    text,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};


#[derive(Default)]
pub struct Main {
    cache: CucumberCache,
    /// Projects whose files were already scanned by the Refresh/view fallback.
    scanned: BTreeSet<String>,
}

// ------------------------------------------------------------------ helpers

fn project_root_of(path: &str) -> Option<String> {
    host::project_of(path).and_then(|p| p.root().ok())
}

fn byte_of_utf16_col(line: &str, col: u32) -> usize {
    let mut units = 0u32;
    for (i, ch) in line.char_indices() {
        if units >= col {
            return i;
        }
        units += ch.len_utf16() as u32;
    }
    line.len()
}

fn join_root(root: &str, rel: &str) -> String {
    let r = root.trim_end_matches(['/', '\\']);
    if r.is_empty() {
        rel.to_owned()
    } else {
        format!("{r}/{rel}")
    }
}

fn is_cucumber_source_text(text: &str) -> bool {
    text.contains("io.cucumber")
        || text.contains("@Given(")
        || text.contains("@When(")
        || text.contains("@Then(")
        || text.contains("@And(")
        || text.contains("@But(")
        || text.contains("@Step(")
        || text.contains("@RunWith")
        || text.contains("@Cucumber")
}

fn truncate_label(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        text.to_owned()
    } else {
        let mut s: String = chars[..max].iter().collect();
        s.push('…');
        s
    }
}

// ------------------------------------------------------------------ indexing

impl DocumentIndexer for Main {
    fn index(&mut self, doc: &IndexDoc) -> Edges {
        if is_feature_path(&doc.path) {
            self.cache.update(&doc.path, &doc.text);
        } else if cache::is_java_path(&doc.path) && is_cucumber_source_text(&doc.text) {
            self.cache.update(&doc.path, &doc.text);
        }
        Edges::default()
    }
}

impl Main {
    fn remove_root(&mut self, root: &str) {
        self.cache.features.retain(|p, _| !cache::is_under(p, root));
        self.cache.java.retain(|p, _| !cache::is_under(p, root));
    }

    /// Scans candidate Java/Kotlin files found by a text search.
    fn scan_java_candidates(&mut self, project: &Project, root: &str) -> Result<usize, Error> {
        let query = TextQuery {
            pattern: "io\\.cucumber|@(Given|When|Then|And|But|Step)\\s*\\(|@RunWith\\(|@Cucumber".to_owned(),
            regex: true,
            case_sensitive: true,
            whole_word: false,
            include: Vec::new(),
            exclude: Vec::new(),
        };
        let found = project.search_text(&query, 2000)?;
        let mut paths: BTreeSet<String> = BTreeSet::new();
        for m in found.matches {
            if cache::is_java_path(&m.location.path) && cache::is_under(&m.location.path, root) {
                paths.insert(m.location.path);
            }
        }
        let mut count = 0usize;
        for path in paths {
            // If an editor has unsaved text, read_file returns the saved version;
            // the indexer keeps open documents fresh while editing.
            if let Ok(text) = project.read_file(&path) {
                self.cache.update(&path, &text);
                if self.cache.java.get(&path).is_some_and(|j| !j.definitions.is_empty()) {
                    count += 1;
                }
            }
        }
        Ok(count)
    }

    /// Rebuilds the cache for one project from its feature and step files.
    fn scan_project(&mut self, project: &Project, root: &str) -> Result<(usize, usize), Error> {
        self.remove_root(root);
        let task = host::begin_task("Cucumber Java: index project", true);
        let feature_paths = project.find_files("**/*.feature", 1000)?;
        let mut features = 0usize;
        for path in &feature_paths {
            if let Ok(text) = project.read_file(path) {
                self.cache.update(path, &text);
                features += 1;
            }
        }
        let java_files = self.scan_java_candidates(project, root)?;
        let defs = self.cache.definitions(Some(root)).len();
        if task.is_cancelled() {
            // Keep what we have; the next indexer pass fills the rest.
            task.report(1, Some(1), Some("Cancelled"));
        } else {
            task.report(1, Some(1), None);
        }
        self.scanned.insert(root.to_owned());
        Ok((features, defs.max(java_files)))
    }

    fn refresh_command(&mut self, ctx: &Invocation) -> Result<Option<String>, Error> {
        let project = ctx.project().ok_or("Open a project first")?;
        let root = project.root()?;
        let (features, defs) = self.scan_project(&project, &root)?;
        self.send_tree(ctx)?;
        Ok(Some(format!("Cucumber Java: indexed {features} feature file(s) and {defs} step definition(s).")))
    }
}

// ------------------------------------------------------------------ completion

fn collect_used_steps(cache: &CucumberCache, root: Option<&str>, current_path: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (path, feature) in cache.features(root) {
        if path == current_path {
            continue;
        }
        for sc in &feature.scenarios {
            for step in &sc.steps {
                if !step.text.is_empty() && !step.text.contains('<') {
                    out.insert(step.text.clone());
                }
            }
        }
    }
    out
}

fn collect_tags(cache: &CucumberCache, root: Option<&str>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (_, feature) in cache.features(root) {
        if let Some(head) = &feature.feature {
            for t in &head.tags {
                out.insert(t.name.clone());
            }
        }
        for r in &feature.rules {
            for t in &r.tags {
                out.insert(t.name.clone());
            }
        }
        for sc in &feature.scenarios {
            for t in &sc.tags {
                out.insert(t.name.clone());
            }
            for ex in &sc.examples {
                for t in &ex.tags {
                    out.insert(t.name.clone());
                }
            }
        }
    }
    out
}

fn tag_completion_items(
    line: &str,
    line_no: u32,
    at_col: u32,
    tags: &BTreeSet<String>,
) -> Option<Vec<CompletionItem>> {
    let caret = byte_of_utf16_col(line, at_col);
    let before = line.get(..caret)?;
    let first_non_space = before.len() - before.trim_start().len();
    if !before[first_non_space..].starts_with('@') {
        return None;
    }
    let token_start = before
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    let token = &before[token_start..];
    if !token.starts_with('@') {
        return None;
    }
    if !token.chars().skip(1).all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.')) {
        return None;
    }
    let end = line[caret..].find(char::is_whitespace).map_or(line.len(), |i| caret + i);
    let start_col = utf16_len(&line[..token_start]);
    let end_col = utf16_len(&line[..end]);
    let replace = Range::new(Position::new(line_no, start_col), Position::new(line_no, end_col));
    let mut items = Vec::new();
    for tag in tags {
        if tag.starts_with(token) {
            let mut item = CompletionItem::new(tag, CompletionKind::Value);
            item.detail = Some("Tag used in this project".into());
            item.insert_text = tag.clone();
            item.replace = Some(replace);
            item.filter_text = Some(tag.clone());
            items.push(item);
        }
    }
    Some(items)
}

fn step_completion_items(
    feature_path: &str,
    line: &str,
    line_no: u32,
    at_col: u32,
    dialect: Dialect,
    defs: &[&StepDefinition],
    root: Option<&str>,
    used_steps: &BTreeSet<String>,
) -> Vec<CompletionItem> {
    let Some(info) = step_line_info(line, dialect) else { return Vec::new() };
    if at_col < info.text_start_col {
        return Vec::new();
    }
    let caret = byte_of_utf16_col(line, at_col);
    if caret < info.text_start_byte || caret > line.len() {
        return Vec::new();
    }
    let typed = line[info.text_start_byte..caret].trim_start().to_lowercase();
    let replace = Range::new(
        Position::new(line_no, info.text_start_col),
        Position::new(line_no, utf16_len(line)),
    );
    let root_str = root.unwrap_or("");
    let mut scored: Vec<(u8, u8, String, CompletionItem)> = Vec::new();
    let mut seen_patterns: BTreeSet<String> = BTreeSet::new();
    for d in defs {
        if !seen_patterns.insert(d.pattern.clone()) {
            continue;
        }
        let snippet = snippet_for_pattern(&d.pattern);
        let display_lower = snippet.display.to_lowercase();
        let prefix = if typed.is_empty() || display_lower.starts_with(&typed) {
            0
        } else if display_lower.contains(&typed) {
            1
        } else {
            2
        };
        let weight = u8::from(d.annotation != info.kind.annotation());
        let rel = relative_to(&d.path, root_str);
        let mut item = CompletionItem::new(&snippet.display, CompletionKind::Method);
        item.detail = Some(format!(
            "Cucumber step @{} — {}:{}",
            d.annotation,
            rel,
            d.line + 1
        ));
        item.insert_text = snippet.insert.clone();
        item.snippet = snippet.placeholders > 0;
        item.replace = Some(replace);
        item.filter_text = Some(snippet.display.clone());
        let mut doc = format!("**@{}** `{}`\n\n`{}:{}`", d.annotation, d.pattern, rel, d.line + 1);
        if let Some(m) = &d.method_name {
            doc.push_str(&format!(" · `{m}()`"));
        }
        item.documentation = Some(doc);
        let sort = format!("{prefix}{weight}{}", snippet.display.to_lowercase());
        scored.push((prefix, weight, sort, item));
    }
    scored.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    let mut items: Vec<CompletionItem> = scored.into_iter().map(|(_, _, _, i)| i).collect();
    // Step texts already used elsewhere in the project.
    let mut used_count = 0usize;
    for step_text in used_steps {
        if used_count >= 80 {
            break;
        }
        let lower = step_text.to_lowercase();
        if !typed.is_empty() && !lower.starts_with(&typed) && !lower.contains(&typed) {
            continue;
        }
        if step_text == &info.text && feature_path.is_empty() {
            continue;
        }
        let mut item = CompletionItem::new(step_text, CompletionKind::Text);
        item.detail = Some("Step text used in project features".into());
        item.insert_text = step_text.clone();
        item.replace = Some(replace);
        item.filter_text = Some(step_text.clone());
        item.sort_text = Some(format!("1{lower}"));
        items.push(item);
        used_count += 1;
        if items.len() >= 200 {
            break;
        }
    }
    items.truncate(200);
    items
}

impl Providers for Main {
    fn completion(&mut self, doc: &EdDoc, at: Position, _trigger: Option<&str>) -> Vec<CompletionItem> {
        if !is_feature_path(&doc.path) && doc.language != "gherkin" {
            return Vec::new();
        }
        let line = doc.text.split('\n').nth(at.line as usize).unwrap_or("").trim_end_matches('\r');
        let root = project_root_of(&doc.path);
        let tags = collect_tags(&self.cache, root.as_deref());
        if let Some(items) = tag_completion_items(line, at.line, at.character, &tags) {
            if !items.is_empty() {
                return items;
            }
        }
        let dialect = detect_dialect(&doc.text);
        let defs = self.cache.definitions(root.as_deref());
        let used = collect_used_steps(&self.cache, root.as_deref(), &doc.path);
        step_completion_items(&doc.path, line, at.line, at.character, dialect, &defs, root.as_deref(), &used)
    }
}

// ------------------------------------------------------------------ hover

fn hover_markdown(
    parsed: &ParsedFeature,
    line: u32,
    root: Option<&str>,
    defs: &[&StepDefinition],
) -> Option<Hover> {
    let (scenario, step) = step_at_line(parsed, line)?;
    let matched = matched_step_text(scenario, step);
    let root_str = root.unwrap_or("");
    let mut hits: Vec<(&StepDefinition, Vec<String>)> = Vec::new();
    for d in defs {
        if let Some(caps) = match_step(&d.pattern, &matched) {
            hits.push((d, caps));
        }
    }
    if hits.is_empty() {
        return None;
    }
    let mut md = String::from("**Cucumber step definition**\n\n");
    for (d, caps) in &hits {
        let rel = relative_to(&d.path, root_str);
        md.push_str(&format!("- `@{}` `{}` — `{}:{}`", d.annotation, d.pattern, rel, d.line + 1));
        if let Some(m) = &d.method_name {
            md.push_str(&format!(" (`{}()`)", m));
        }
        md.push('\n');
        if !caps.is_empty() {
            let args: Vec<String> = caps
                .iter()
                .enumerate()
                .map(|(i, c)| format!("`#{}` = `{}`", i + 1, c))
                .collect();
            md.push_str(&format!("  - arguments: {}\n", args.join(", ")));
        }
    }
    if hits.len() > 1 {
        md.push_str("\n_Ambiguous step: more than one definition matches._\n");
    }
    let range = Range::new(
        Position::new(step.line, step.start_col),
        Position::new(step.line, step.end_col),
    );
    Some(Hover::new(md).range(range))
}

impl HoverProvider for Main {
    fn hover(&mut self, doc: &EdDoc, at: Position) -> Option<Hover> {
        if !is_feature_path(&doc.path) && doc.language != "gherkin" {
            return None;
        }
        let parsed = parse_feature(&doc.text);
        let root = project_root_of(&doc.path);
        let defs = self.cache.definitions(root.as_deref());
        hover_markdown(&parsed, at.line, root.as_deref(), &defs)
    }
}

// ------------------------------------------------------------------ diagnostics

fn range_on(line: &str, line_no: u32, start: u32, end: u32) -> Range {
    let len = utf16_len(line);
    let s = start.min(len);
    let e = end.max(s).min(len);
    Range::new(Position::new(line_no, s), Position::new(line_no, e))
}

fn location_at_line(path: &str, line: u32) -> Location {
    Location { path: path.to_owned(), range: Range::new(Position::new(line, 0), Position::new(line, 0)) }
}

fn diagnostics_for_feature(text: &str, defs: &[&StepDefinition], root: Option<&str>) -> Vec<Diagnostic> {
    let parsed = parse_feature(text);
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let line_of = |line: u32| lines.get(line as usize).copied().unwrap_or("");
    let root_str = root.unwrap_or("");
    let mut out: Vec<Diagnostic> = Vec::new();

    for sc in &parsed.scenarios {
        let is_outline = sc.kind == ScenarioKind::Outline;
        let mut outline_placeholder_names: BTreeSet<String> = BTreeSet::new();
        for step in &sc.steps {
            let phs = placeholders(&step.text);
            if is_outline {
                for p in &phs {
                    outline_placeholder_names.insert(p.name.clone());
                }
            } else {
                for p in &phs {
                    let line = line_of(step.line);
                    let range = range_on(
                        line,
                        step.line,
                        step.start_col + p.start,
                        step.start_col + p.end,
                    );
                    out.push(
                        Diagnostic::new(
                            range,
                            Severity::Warning,
                            format!("Placeholder <{}> is only allowed in Scenario Outlines", p.name),
                        )
                        .code("outline-placeholder"),
                    );
                }
            }

            // Data table column consistency.
            if let Some(header) = step.table.first() {
                let expected = header.cells.len();
                for row in step.table.iter().skip(1) {
                    if row.cells.len() != expected {
                        let line = line_of(row.line);
                        let start = row.cells.first().map(|c| c.start).unwrap_or(0);
                        let end = row.cells.last().map(|c| c.end).unwrap_or(utf16_len(line));
                        out.push(
                            Diagnostic::new(
                                range_on(line, row.line, start, end),
                                Severity::Warning,
                                format!(
                                    "Data table row has {} cell(s); the header has {expected}",
                                    row.cells.len()
                                ),
                            )
                            .code("data-table-columns"),
                        );
                    }
                }
            }

            // Ambiguous steps: only when at least one definition exists in the project.
            if !defs.is_empty() {
                let matched = matched_step_text(sc, step);
                let hits: Vec<&&StepDefinition> =
                    defs.iter().filter(|d| match_step(&d.pattern, &matched).is_some()).collect();
                if hits.len() > 1 {
                    let line = line_of(step.line);
                    let related: Vec<RelatedInformation> = hits
                        .iter()
                        .map(|d| RelatedInformation {
                            location: location_at_line(&d.path, d.line),
                            message: format!(
                                "@{} \"{}\" ({})",
                                d.annotation,
                                d.pattern,
                                relative_to(&d.path, root_str)
                            ),
                        })
                        .collect();
                    let mut diag = Diagnostic::new(
                        range_on(line, step.line, step.start_col, step.end_col),
                        Severity::Error,
                        format!(
                            "Ambiguous step: {} step definitions match '{}'",
                            hits.len(),
                            truncate_label(&matched, 60)
                        ),
                    )
                    .code("ambiguous-step");
                    diag.related = related;
                    out.push(diag);
                }
            }
        }

        if is_outline {
            let line = line_of(sc.line);
            let name_range = range_on(line, sc.line, sc.name_start, sc.name_end.max(sc.name_start + 1));
            if sc.examples.is_empty() {
                out.push(
                    Diagnostic::new(
                        name_range,
                        Severity::Warning,
                        "Scenario Outline has no Examples table",
                    )
                    .code("outline-no-examples"),
                );
            }
            let headers: BTreeSet<String> = sc
                .examples
                .iter()
                .filter_map(|e| e.header.as_ref())
                .flat_map(|h| h.cells.iter().map(|c| c.text.clone()))
                .collect();
            for step in &sc.steps {
                let line = line_of(step.line);
                for p in placeholders(&step.text) {
                    if !headers.contains(&p.name) {
                        out.push(
                            Diagnostic::new(
                                range_on(line, step.line, step.start_col + p.start, step.start_col + p.end),
                                Severity::Warning,
                                format!(
                                    "No Examples column '{}' for placeholder <{}> in this Scenario Outline",
                                    p.name, p.name
                                ),
                            )
                            .code("outline-parameter"),
                        );
                    }
                }
            }
            for ex in &sc.examples {
                if let Some(header) = &ex.header {
                    let expected = header.cells.len();
                    for cell in &header.cells {
                        if !outline_placeholder_names.contains(&cell.text) {
                            let line = line_of(header.line);
                            out.push(
                                Diagnostic::new(
                                    range_on(line, header.line, cell.start, cell.end),
                                    Severity::Warning,
                                    format!(
                                        "Examples column '{}' is not used by any step of this Scenario Outline",
                                        cell.text
                                    ),
                                )
                                .code("unused-example-column"),
                            );
                        }
                    }
                    for row in &ex.rows {
                        if row.cells.len() != expected {
                            let line = line_of(row.line);
                            let start = row.cells.first().map(|c| c.start).unwrap_or(0);
                            let end = row.cells.last().map(|c| c.end).unwrap_or(utf16_len(line));
                            out.push(
                                Diagnostic::new(
                                    range_on(line, row.line, start, end),
                                    Severity::Warning,
                                    format!(
                                        "Examples row has {} cell(s); the header has {expected}",
                                        row.cells.len()
                                    ),
                                )
                                .code("examples-columns"),
                            );
                        }
                    }
                }
            }
        }
    }
    out.truncate(5000);
    out
}

impl DiagnosticsProvider for Main {
    fn diagnostics(&mut self, doc: &EdDoc) -> Vec<Diagnostic> {
        if !is_feature_path(&doc.path) && doc.language != "gherkin" {
            return Vec::new();
        }
        let root = project_root_of(&doc.path);
        let defs = self.cache.definitions(root.as_deref());
        diagnostics_for_feature(&doc.text, &defs, root.as_deref())
    }
}

// ------------------------------------------------------------------ language features

impl Main {
    fn code_lens_command(path: &str, line: Option<u32>) -> (String, String) {
        let arg = serde_json::json!({ "path": path, "line": line }).to_string();
        ("run-scenario".to_owned(), arg)
    }

    fn feature_symbols(parsed: &ParsedFeature) -> Vec<DocumentSymbol> {
        let mut out: Vec<DocumentSymbol> = Vec::new();
        let total_lines = parsed.line_count.max(1);
        let feature_idx = if let Some(f) = &parsed.feature {
            let idx = out.len() as u32;
            let line = f.line;
            let sel = Range::new(Position::new(line, f.name_start), Position::new(line, f.name_end.max(f.name_start + 1)));
            out.push(DocumentSymbol {
                name: f.name.clone(),
                detail: "Feature".into(),
                kind: "module".into(),
                range: Range::new(Position::new(line, 0), Position::new(total_lines.saturating_sub(1), 0)),
                selection_range: sel,
                parent: None,
            });
            Some(idx)
        } else {
            None
        };
        // Rules first so scenario parents always precede their children.
        let mut rule_indices: BTreeMap<String, u32> = BTreeMap::new();
        for rule in &parsed.rules {
            let idx = out.len() as u32;
            out.push(DocumentSymbol {
                name: rule.name.clone(),
                detail: "Rule".into(),
                kind: "namespace".into(),
                range: Range::new(Position::new(rule.line, 0), Position::new(rule.line, 0)),
                selection_range: Range::new(Position::new(rule.line, 0), Position::new(rule.line, 0)),
                parent: feature_idx,
            });
            rule_indices.insert(rule.name.clone(), idx);
        }
        for sc in &parsed.scenarios {
            let parent = sc.rule.as_ref().and_then(|r| rule_indices.get(r).copied()).or(feature_idx);
            let idx = out.len() as u32;
            let kind = match sc.kind {
                ScenarioKind::Background => "method",
                ScenarioKind::Scenario => "class",
                ScenarioKind::Outline => "class",
            };
            let detail = match sc.kind {
                ScenarioKind::Background => "Background",
                ScenarioKind::Scenario => "Scenario",
                ScenarioKind::Outline => "Scenario Outline",
            };
            out.push(DocumentSymbol {
                name: if sc.name.is_empty() { sc.keyword.clone() } else { sc.name.clone() },
                detail: detail.into(),
                kind: kind.into(),
                range: Range::new(Position::new(sc.line, 0), Position::new(sc.end_line.max(sc.line), 0)),
                selection_range: Range::new(
                    Position::new(sc.line, sc.name_start),
                    Position::new(sc.line, sc.name_end.max(sc.name_start + 1)),
                ),
                parent,
            });
            let _ = idx;
            for ex in &sc.examples {
                let name = if ex.name.is_empty() { ex.keyword.clone() } else { ex.name.clone() };
                out.push(DocumentSymbol {
                    name,
                    detail: "Examples".into(),
                    kind: "enum".into(),
                    range: Range::new(Position::new(ex.line, 0), Position::new(ex.line, 0)),
                    selection_range: Range::new(
                        Position::new(ex.line, ex.name_start),
                        Position::new(ex.line, ex.name_end.max(ex.name_start + 1)),
                    ),
                    parent: Some(idx),
                });
            }
        }
        out
    }
}

impl LanguageFeatures for Main {
    fn format(&mut self, doc: &EdDoc, _range: Option<Range>, options: FormatOptions) -> Result<Vec<TextEdit>, Error> {
        if !is_feature_path(&doc.path) && doc.language != "gherkin" {
            return Ok(Vec::new());
        }
        let formatted = format_feature(
            &doc.text,
            FormatSettings { tab_size: options.tab_size, insert_spaces: options.insert_spaces },
        );
        if formatted == doc.text {
            return Ok(Vec::new());
        }
        let end = text::position(&doc.text, doc.text.len());
        Ok(vec![TextEdit {
            range: Range::new(Position::new(0, 0), end),
            text: formatted,
        }])
    }

    fn document_highlights(&mut self, doc: &EdDoc, at: Position) -> Vec<Highlight> {
        if !is_feature_path(&doc.path) && doc.language != "gherkin" {
            return Vec::new();
        }
        let parsed = parse_feature(&doc.text);
        // Find the placeholder under the caret, then highlight all equal ones in the scenario.
        let mut target: Option<(usize, String)> = None;
        for (si, sc) in parsed.scenarios.iter().enumerate() {
            for step in &sc.steps {
                if step.line != at.line {
                    continue;
                }
                for p in placeholders(&step.text) {
                    let start = step.start_col + p.start;
                    let end = step.start_col + p.end;
                    if at.character >= start && at.character <= end {
                        target = Some((si, p.name.clone()));
                        break;
                    }
                }
            }
        }
        let Some((si, name)) = target else { return Vec::new() };
        let mut out = Vec::new();
        let sc = &parsed.scenarios[si];
        for step in &sc.steps {
            for p in placeholders(&step.text) {
                if p.name == name {
                    out.push(Highlight {
                        range: Range::new(
                            Position::new(step.line, step.start_col + p.start),
                            Position::new(step.line, step.start_col + p.end),
                        ),
                        kind: "text".into(),
                    });
                }
            }
        }
        // Equal columns in the Examples header/rows.
        for ex in &sc.examples {
            if let Some(h) = &ex.header {
                for cell in &h.cells {
                    if cell.text == name {
                        out.push(Highlight {
                            range: Range::new(Position::new(h.line, cell.start), Position::new(h.line, cell.end)),
                            kind: "write".into(),
                        });
                    }
                }
            }
        }
        out
    }

    fn code_lenses(&mut self, doc: &EdDoc) -> Vec<CodeLens> {
        if is_java_path(&doc.path) || matches!(doc.language.as_str(), "java" | "kotlin") {
            let Some(info) = cucumber_runner_info(&doc.text) else { return Vec::new() };
            let line = doc.text.split('\n').nth(info.line as usize).unwrap_or("");
            let arg = serde_json::json!({ "path": doc.path, "runnerClass": info.class }).to_string();
            return vec![CodeLens {
                range: Range::new(
                    Position::new(info.line, 0),
                    Position::new(info.line, utf16_len(line.trim_end_matches('\r'))),
                ),
                title: "Run Cucumber Tests".into(),
                command: "run-scenario".into(),
                argument: Some(arg),
            }];
        }
        if !is_feature_path(&doc.path) && doc.language != "gherkin" {
            return Vec::new();
        }
        let parsed = parse_feature(&doc.text);
        let Some(feature) = &parsed.feature else { return Vec::new() };
        let (command, argument) = Self::code_lens_command(&doc.path, None);
        vec![CodeLens {
            range: Range::new(
                Position::new(feature.line, feature.name_start),
                Position::new(feature.line, feature.name_end.max(feature.name_start + 1)),
            ),
            title: "Run Feature".into(),
            command,
            argument: Some(argument),
        }]
    }

    fn document_symbols(&mut self, doc: &EdDoc) -> Vec<DocumentSymbol> {
        if !is_feature_path(&doc.path) && doc.language != "gherkin" {
            return Vec::new();
        }
        Self::feature_symbols(&parse_feature(&doc.text))
    }

    fn gutter_actions(&mut self, doc: &EdDoc) -> Vec<GutterAction> {
        if is_java_path(&doc.path) || matches!(doc.language.as_str(), "java" | "kotlin") {
            let Some(info) = cucumber_runner_info(&doc.text) else { return Vec::new() };
            let arg = serde_json::json!({ "path": doc.path, "runnerClass": info.class }).to_string();
            return vec![GutterAction {
                line: info.line,
                icon: Some("run".into()),
                tooltip: "Run Cucumber Tests".into(),
                command: "run-scenario".into(),
                argument: Some(arg),
            }];
        }
        if !is_feature_path(&doc.path) && doc.language != "gherkin" {
            return Vec::new();
        }
        let parsed = parse_feature(&doc.text);
        let mut out = Vec::new();
        if let Some(feature) = &parsed.feature {
            let arg = serde_json::json!({ "path": doc.path }).to_string();
            out.push(GutterAction {
                line: feature.line,
                icon: Some("run".into()),
                tooltip: "Run Feature".into(),
                command: "run-scenario".into(),
                argument: Some(arg),
            });
        }
        for sc in &parsed.scenarios {
            if sc.kind == ScenarioKind::Background {
                continue;
            }
            let arg = serde_json::json!({ "path": doc.path, "line": sc.line }).to_string();
            out.push(GutterAction {
                line: sc.line,
                icon: Some("run".into()),
                tooltip: format!("Run Scenario '{}'", sc.name),
                command: "run-scenario".into(),
                argument: Some(arg),
            });
        }
        out
    }
}

// ------------------------------------------------------------------ file actions (create steps)

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ActionStep {
    line: u32,
    annotation: String,
    text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CreateActionData {
    feature: String,
    steps: Vec<ActionStep>,
}

impl Main {
    fn undefined_steps_in(text: &str, selection: Range, defs: &[&StepDefinition]) -> Vec<ActionStep> {
        let parsed = parse_feature(text);
        let mut out = Vec::new();
        for sc in &parsed.scenarios {
            for step in &sc.steps {
                if step.line < selection.start.line || step.line > selection.end.line {
                    continue;
                }
                let matched = matched_step_text(sc, step);
                if defs.iter().any(|d| match_step(&d.pattern, &matched).is_some()) {
                    continue;
                }
                out.push(ActionStep {
                    line: step.line,
                    annotation: step.kind.annotation().to_owned(),
                    text: matched,
                });
            }
        }
        out
    }
}

impl FileActions for Main {
    fn file_actions(&mut self, doc: &EdDoc, selection: Range) -> Vec<FileAction> {
        if !is_feature_path(&doc.path) && doc.language != "gherkin" {
            return Vec::new();
        }
        let root = project_root_of(&doc.path);
        let defs = self.cache.definitions(root.as_deref());
        let undefined = Self::undefined_steps_in(&doc.text, selection, &defs);
        if undefined.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        if undefined.len() == 1 {
            let step = undefined[0].clone();
            let title = format!(
                "Cucumber Java: Create step definition for '{}'",
                truncate_label(&step.text, 50)
            );
            let data = CreateActionData { feature: doc.path.clone(), steps: vec![step] };
            out.push(FileAction {
                title,
                kind: Some("quickfix".into()),
                preferred: true,
                operations: Vec::new(),
                edits: Vec::new(),
                open: None,
                data: Some(serde_json::to_string(&data).unwrap_or_default()),
            });
        } else {
            let n = undefined.len();
            let data = CreateActionData { feature: doc.path.clone(), steps: undefined };
            out.push(FileAction {
                title: format!("Cucumber Java: Create {n} undefined step definitions"),
                kind: Some("quickfix".into()),
                preferred: true,
                operations: Vec::new(),
                edits: Vec::new(),
                open: None,
                data: Some(serde_json::to_string(&data).unwrap_or_default()),
            });
        }
        out
    }

    fn resolve_file_action(&mut self, doc: &EdDoc, mut action: FileAction) -> Result<FileAction, Error> {
        let Some(raw) = action.data.clone() else { return Ok(action) };
        let data: CreateActionData =
            serde_json::from_str(&raw).map_err(|e| Error::Invalid(format!("bad step action: {e}")))?;
        let feature_path = if data.feature.is_empty() { doc.path.clone() } else { data.feature.clone() };
        let project = host::project_of(&feature_path).ok_or_else(|| Error::NotFound(feature_path.clone()))?;
        let root = project.root()?;
        if self.cache.java.is_empty() {
            let _ = self.scan_java_candidates(&project, &root);
        }

        let target = self.cache.best_step_file(&root, Some(&feature_path)).map(|(p, _)| p.to_owned());
        let mut existing = if let Some(path) = &target {
            let mut set = self.cache.existing_methods(&root, path);
            if let Ok(original) = project.read_file(path) {
                set.extend(existing_method_names(&original));
            }
            set
        } else {
            self.cache.existing_methods(&root, "")
        };
        let mut generated: Vec<GeneratedStep> = Vec::new();
        for step in &data.steps {
            let g = generate_step_with_annotation(&step.text, &step.annotation, &existing);
            existing.insert(g.method.clone());
            generated.push(g);
        }

        if let Some(path) = target {
            let original = project.read_file(&path)?;
            let (edits, _) =
                append_steps_to_java(&original, &generated).map_err(|e| Error::Failed(format!("{path}: {e}")))?;
            action.operations = Vec::new();
            action.edits = vec![(path.clone(), edits)];
            action.open = Some(path);
        } else {
            let path = join_root(&root, "src/test/java/steps/StepDefinitions.java");
            let content = new_step_file(None, "StepDefinitions", &generated);
            action.operations = vec![FileOperation::Create { path: path.clone(), text: content, overwrite: false }];
            action.edits = Vec::new();
            action.open = Some(path);
        }
        action.data = None;
        Ok(action)
    }
}

// ------------------------------------------------------------------ views

impl Views for Main {
    fn render(&mut self, view: &str, _viewport: Option<Viewport>, _ctx: &Invocation) -> Result<View, Error> {
        if view != panel::VIEW {
            return Err(Error::NotFound(view.to_owned()));
        }
        // The panel is a web view: the IDE shows its page, not a rendered view.
        Ok(View::message("The Cucumber panel opens in its web view."))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if view != panel::VIEW {
            return Ok(());
        }
        let ViewEvent::Message(text) = event else {
            return Ok(());
        };
        let Some(message) = panel::parse_message(&text) else {
            return Ok(());
        };
        match message {
            PageMessage::Ready => self.send_tree(ctx)?,
            PageMessage::Refresh => {
                if let Some(project) = ctx.project() {
                    let root = project.root()?;
                    let _ = self.scan_project(&project, &root);
                }
                self.send_tree(ctx)?;
            }
            PageMessage::Open { path, line } => host::open_location(&path, line, 0)?,
            PageMessage::Run { path, line } => {
                let arg = json!({ "path": path, "line": line }).to_string();
                if let Err(e) = self.run_scenario_command(ctx, Some(&arg)) {
                    host::post_view_message(panel::VIEW, &panel::notice_message(&e.to_string()))?;
                }
            }
        }
        Ok(())
    }
}

impl Main {
    /// Sends the project's features to the panel page; a no-op when no page is listening.
    fn send_tree(&mut self, ctx: &Invocation) -> Result<(), Error> {
        let Some(project) = ctx.project() else {
            return host::post_view_message(panel::VIEW, &panel::notice_message("Open a project to see its Cucumber features."));
        };
        let root = project.root()?;
        if self.cache.features(Some(&root)).is_empty() && !self.scanned.contains(&root) {
            let _ = self.scan_project(&project, &root);
        }
        let features = self.cache.features(Some(&root));
        let message = if features.is_empty() {
            panel::notice_message("No .feature files found in this project. Create one with File › New, then press Refresh.")
        } else {
            let scenario_count: usize = features
                .iter()
                .map(|(_, parsed)| parsed.scenarios.iter().filter(|s| s.kind != ScenarioKind::Background).count())
                .sum();
            let (feature_count, _, def_count) = self.cache.counts(Some(&root));
            let status = format!("{feature_count} features · {scenario_count} scenarios · {def_count} step definitions");
            panel::tree_message(&features, &root, &status)
        };
        host::post_view_message(panel::VIEW, &message)
    }
}

// ------------------------------------------------------------------ runs

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BuildTool {
    Maven,
    Gradle,
}

fn build_scenario_args(tool: BuildTool, feature_rel: &str, line: Option<u32>, runner: Option<&str>) -> Vec<String> {
    let spec = match line {
        // IDE lines are 0-based; Cucumber's `file.feature:line` filter is 1-based.
        Some(l) => format!("{feature_rel}:{}", l + 1),
        None => feature_rel.to_owned(),
    };
    let mut args = Vec::new();
    match tool {
        BuildTool::Maven => {
            if let Some(r) = runner {
                args.push(format!("-Dtest={r}"));
            }
            args.push(format!("-Dcucumber.features={spec}"));
        }
        BuildTool::Gradle => {
            if let Some(r) = runner {
                args.push("--tests".to_owned());
                args.push(r.to_owned());
            }
            args.push(format!("-Dcucumber.features={spec}"));
        }
    }
    args
}

fn build_runner_args(tool: BuildTool, runner: &str) -> Vec<String> {
    match tool {
        BuildTool::Maven => vec![format!("-Dtest={runner}")],
        BuildTool::Gradle => vec!["--tests".to_owned(), runner.to_owned()],
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RunTargetArg {
    path: String,
    #[serde(default)]
    line: Option<u32>,
    #[serde(default)]
    runner_class: Option<String>,
}

impl Main {
    fn run_scenario_command(&mut self, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
        let raw = arg.ok_or("Run this from a feature file's Run action.")?;
        let target: RunTargetArg =
            serde_json::from_str(raw).map_err(|e| Error::Invalid(format!("bad run argument: {e}")))?;
        let project = ctx.project().or_else(|| host::project_of(&target.path)).ok_or("Open a project first")?;
        let root = project.root()?;
        let (tool, config_id) = if project.exists("pom.xml").unwrap_or(false) {
            (BuildTool::Maven, "cucumber-mvn")
        } else if project.exists("build.gradle").unwrap_or(false)
            || project.exists("build.gradle.kts").unwrap_or(false)
        {
            (BuildTool::Gradle, "cucumber-gradle")
        } else {
            return Err(Error::Failed(
                "Cucumber Java: no pom.xml or build.gradle found in the project root".into(),
            ));
        };
        let args = if let Some(runner) = target.runner_class.as_deref().filter(|r| !r.is_empty()) {
            build_runner_args(tool, runner)
        } else {
            if self.cache.java.is_empty() {
                let _ = self.scan_java_candidates(&project, &root);
            }
            let rel = relative_to(&target.path, &root);
            let runner = self.cache.runner_class(&root);
            build_scenario_args(tool, &rel, target.line, runner.as_deref())
        };
        let program = match tool {
            BuildTool::Maven => "mvn",
            BuildTool::Gradle => "gradle",
        };
        host::start_run(config_id, &args, false).map_err(|e| match e {
            Error::Denied(cap) => Error::Failed(format!(
                "Cucumber Java needs the '{cap}' permission to run tests. Allow it in Settings › Plugins › Cucumber Java, and make sure {program} is on PATH or selected as the executable."
            )),
            Error::NotFound(msg) if msg.contains("no owned run configuration") => Error::Failed(format!(
                "Cucumber Java's run configuration is not active. Allow 'process:{program}' in Settings › Plugins › Cucumber Java (or select the {program} executable) and make sure a pom.xml / build.gradle exists in the project root, then try again."
            )),
            other => other,
        })?;
        Ok(None)
    }
}

// ------------------------------------------------------------------ plugin entry

impl Plugin for Main {
    fn activate(&mut self, _ctx: &openidea_plugin::Context) -> Result<(), Error> {
        Ok(())
    }

    fn run_command(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            "refresh" => self.refresh_command(ctx),
            "run-scenario" => self.run_scenario_command(ctx, arg),
            "reveal" => {
                host::reveal_view(panel::VIEW)?;
                Ok(None)
            }
            _ => Err(Error::NotFound(format!("command {id}"))),
        }
    }

    fn handle_events(&mut self, _events: &[Event], _ctx: &Invocation) {}
}

register_plugin!(
    Main,
    providers,
    hover,
    diagnostics,
    language_features,
    file_actions,
    indexing,
    views
);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::providers::Document as EdDoc;

    fn defs() -> Vec<StepDefinition> {
        vec![
            StepDefinition {
                path: "/p/src/test/java/steps/LoginSteps.java".into(),
                annotation: "Given".into(),
                pattern: "the user opens the login page".into(),
                method_name: Some("theUserOpensTheLoginPage".into()),
                class_name: Some("LoginSteps".into()),
                line: 6,
                pattern_line: 6,
                pattern_start_col: 0,
                pattern_end_col: 0,
            },
            StepDefinition {
                path: "/p/src/test/java/steps/LoginSteps.java".into(),
                annotation: "When".into(),
                pattern: "the user enters {string} and {int} attempts".into(),
                method_name: Some("theUserEnters".into()),
                class_name: Some("LoginSteps".into()),
                line: 10,
                pattern_line: 10,
                pattern_start_col: 0,
                pattern_end_col: 0,
            },
        ]
    }

    #[test]
    fn completion_returns_definitions_with_snippets() {
        let defs = defs();
        let refs: Vec<&StepDefinition> = defs.iter().collect();
        let items = step_completion_items(
            "/p/features/login.feature",
            "    Given the user",
            4,
            20,
            Dialect::English,
            &refs,
            Some("/p"),
            &BTreeSet::new(),
        );
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label, "the user opens the login page");
        assert_eq!(items[0].snippet, false);
        assert!(items[0].detail.as_deref().unwrap().contains("LoginSteps.java:7"));
        let when_item = items
            .iter()
            .find(|i| i.label.contains("<string>"))
            .expect("When completion");
        assert!(when_item.snippet);
        assert!(when_item.insert_text.contains("${1:value}"));
    }

    #[test]
    fn tag_completion_suggests_known_tags() {
        let line = "  @smo";
        let items = tag_completion_items(line, 2, 6, &BTreeSet::from(["@smoke".into(), "@ui".into()]))
            .expect("tag completion");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "@smoke");
        assert!(tag_completion_items("  Scenario: @smoke", 2, 15, &BTreeSet::new()).is_none());
    }

    #[test]
    fn hover_shows_matching_definitions_and_captures() {
        let text = "Feature: Login\nScenario: A\n  When the user enters \"alice\" and 3 attempts\n";
        let parsed = parse_feature(text);
        let defs = defs();
        let refs: Vec<&StepDefinition> = defs.iter().collect();
        let hover = hover_markdown(&parsed, 2, Some("/p"), &refs).expect("hover");
        assert!(hover.markdown.contains("the user enters {string} and {int} attempts"));
        assert!(hover.markdown.contains("LoginSteps.java:11"));
        assert!(hover.markdown.contains("`alice`"));
        assert!(hover.markdown.contains("`3`"));
    }

    #[test]
    fn diagnostics_report_outline_and_table_problems() {
        let text = "Feature: X\nScenario Outline: S\n  Given step <missing>\n\n  Examples:\n    | unused |\n    | a | extra |\n\nScenario: Plain\n  Then plain <bad>\n";
        let defs = defs();
        let refs: Vec<&StepDefinition> = defs.iter().collect();
        let diags = diagnostics_for_feature(text, &refs, Some("/p"));
        let codes: Vec<&str> = diags.iter().filter_map(|d| d.code.as_deref()).collect();
        assert!(codes.contains(&"outline-placeholder"));
        assert!(codes.contains(&"outline-parameter"));
        assert!(codes.contains(&"unused-example-column"));
        assert!(codes.contains(&"examples-columns"));
        assert!(!codes.contains(&"ambiguous-step"));
    }

    #[test]
    fn diagnostics_report_ambiguous_steps() {
        let text = "Feature: X\nScenario: S\n  Given the user opens the login page\n";
        let mut ds = defs();
        ds.push(StepDefinition {
            path: "/p/OtherSteps.java".into(),
            annotation: "Given".into(),
            pattern: "the user opens the {word} page".into(),
            method_name: None,
            class_name: None,
            line: 1,
            pattern_line: 1,
            pattern_start_col: 0,
            pattern_end_col: 0,
        });
        let refs: Vec<&StepDefinition> = ds.iter().collect();
        let diags = diagnostics_for_feature(text, &refs, Some("/p"));
        let amb = diags.iter().find(|d| d.code.as_deref() == Some("ambiguous-step")).expect("ambiguous");
        assert_eq!(amb.severity, Severity::Error);
        assert_eq!(amb.related.len(), 2);
    }

    #[test]
    fn symbols_and_code_lenses_cover_the_feature() {
        let doc = EdDoc {
            path: "/p/features/login.feature".into(),
            language: "gherkin".into(),
            version: 1,
            text: "Feature: Login\n  Rule: R\n    Scenario Outline: S\n      Given <n>\n      Examples:\n        | n |\n        | 1 |\n".into(),
        };
        let mut main = Main::default();
        let symbols = main.document_symbols(&doc);
        let names: Vec<&str> = symbols.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["Login", "R", "S", "Examples"]);
        let lenses = main.code_lenses(&doc);
        assert_eq!(lenses.len(), 1);
        assert_eq!(lenses[0].title, "Run Feature");
        let gutter = main.gutter_actions(&doc);
        assert_eq!(gutter.len(), 2);
        assert_eq!(gutter[0].line, 0);
        assert_eq!(gutter[0].tooltip, "Run Feature");
        assert_eq!(gutter[1].line, 2);
        assert!(gutter[1].tooltip.starts_with("Run Scenario"));
    }

    #[test]
    fn cucumber_runner_java_file_gets_run_lens_and_gutter() {
        let runner = r#"package com.acme.runners;

import io.cucumber.testng.AbstractTestNGCucumberTests;
import io.cucumber.testng.CucumberOptions;

@CucumberOptions(features = "classpath:features", glue = "com.acme")
public class RunCucumberTest extends AbstractTestNGCucumberTests {
}
"#;
        let doc = EdDoc {
            path: "/p/src/test/java/com/acme/runners/RunCucumberTest.java".into(),
            language: "java".into(),
            version: 1,
            text: runner.into(),
        };
        let mut main = Main::default();
        let lenses = main.code_lenses(&doc);
        assert_eq!(lenses.len(), 1);
        assert_eq!(lenses[0].title, "Run Cucumber Tests");
        assert_eq!(lenses[0].command, "run-scenario");
        assert!(lenses[0].argument.as_deref().unwrap().contains("\"runnerClass\":\"com.acme.runners.RunCucumberTest\""));
        let gutter = main.gutter_actions(&doc);
        assert_eq!(gutter.len(), 1);
        assert_eq!(gutter[0].line, 6);
        assert_eq!(gutter[0].icon.as_deref(), Some("run"));
        assert_eq!(gutter[0].command, "run-scenario");
    }

    #[test]
    fn runner_arguments_filter_the_runner_class() {
        assert_eq!(
            build_runner_args(BuildTool::Maven, "com.acme.RunCucumberTest"),
            vec!["-Dtest=com.acme.RunCucumberTest".to_owned()]
        );
        assert_eq!(
            build_runner_args(BuildTool::Gradle, "com.acme.RunCucumberTest"),
            vec!["--tests".to_owned(), "com.acme.RunCucumberTest".to_owned()]
        );
    }

    #[test]
    fn run_arguments_pass_feature_line_and_runner() {
        assert_eq!(
            build_scenario_args(BuildTool::Maven, "src/test/resources/login.feature", Some(4), Some("com.acme.RunCucumberTest")),
            vec![
                "-Dtest=com.acme.RunCucumberTest".to_owned(),
                "-Dcucumber.features=src/test/resources/login.feature:5".to_owned()
            ]
        );
        assert_eq!(
            build_scenario_args(BuildTool::Gradle, "features/login.feature", None, None),
            vec!["-Dcucumber.features=features/login.feature".to_owned()]
        );
    }

    #[test]
    fn resolve_creates_step_definition_in_best_step_file() {
        use openidea_plugin::mock::MockHost;
        let host = MockHost::install().with_capabilities(&["project.read"]);
        host.set_project_root(Some("/p"));
        let feature = "Feature: Login\nScenario: A\n  Given the user opens the login page\n  Then a new thing happens\n";
        let java = "package steps;\n\nimport io.cucumber.java.en.Given;\n\npublic class LoginSteps {\n    @Given(\"the user opens the login page\")\n    public void theUserOpensTheLoginPage() {\n    }\n}\n";
        host.add_file("/p/features/login.feature", feature);
        host.add_file("/p/src/test/java/steps/LoginSteps.java", java);
        let mut main = Main::default();
        main.cache.update("/p/features/login.feature", feature);
        main.cache.update("/p/src/test/java/steps/LoginSteps.java", java);
        let doc = EdDoc {
            path: "/p/features/login.feature".into(),
            language: "gherkin".into(),
            version: 1,
            text: feature.into(),
        };
        let actions = main.file_actions(&doc, Range::new(Position::new(0, 0), Position::new(4, 0)));
        assert_eq!(actions.len(), 1);
        assert!(actions[0].title.contains("a new thing happens"));
        let resolved = main.resolve_file_action(&doc, actions[0].clone()).expect("resolved action");
        assert!(resolved.data.is_none());
        assert_eq!(resolved.edits.len(), 1);
        assert_eq!(resolved.edits[0].0, "/p/src/test/java/steps/LoginSteps.java");
        let texts: Vec<&str> = resolved.edits[0].1.iter().map(|e| e.text.as_str()).collect();
        assert!(texts.iter().any(|t| t.contains("@Then(\"a new thing happens\")")));
        assert!(texts.iter().any(|t| t.contains("import io.cucumber.java.en.Then;")));
        assert_eq!(resolved.open.as_deref(), Some("/p/src/test/java/steps/LoginSteps.java"));
    }

    #[test]
    fn creates_a_new_step_file_when_none_exists() {
        use openidea_plugin::mock::MockHost;
        let host = MockHost::install().with_capabilities(&["project.read"]);
        host.set_project_root(Some("/p2"));
        let feature = "Feature: Fresh\nScenario: A\n  Given something new\n";
        host.add_file("/p2/features/fresh.feature", feature);
        let mut main = Main::default();
        let doc = EdDoc {
            path: "/p2/features/fresh.feature".into(),
            language: "gherkin".into(),
            version: 1,
            text: feature.into(),
        };
        let actions = main.file_actions(&doc, Range::new(Position::new(0, 0), Position::new(3, 0)));
        assert_eq!(actions.len(), 1);
        let resolved = main.resolve_file_action(&doc, actions[0].clone()).expect("resolved action");
        match &resolved.operations[0] {
            FileOperation::Create { path, text, overwrite } => {
                assert_eq!(path, "/p2/src/test/java/steps/StepDefinitions.java");
                assert!(!overwrite);
                assert!(text.contains("@Given(\"something new\")"));
                assert!(text.contains("package steps;"));
            }
            other => panic!("unexpected operation {other:?}"),
        }
    }

    #[test]
    fn undefined_steps_are_detected_with_annotation() {
        let defs = defs();
        let refs: Vec<&StepDefinition> = defs.iter().collect();
        let text = "Feature: X\nScenario: S\n  Given the user opens the login page\n  Then a new thing happens\n";
        let selection = Range::new(Position::new(0, 0), Position::new(3, 0));
        let undefined = Main::undefined_steps_in(text, selection, &refs);
        assert_eq!(undefined.len(), 1);
        assert_eq!(undefined[0].annotation, "Then");
        assert_eq!(undefined[0].text, "a new thing happens");
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    fn setup() -> MockHost {
        let host = MockHost::install().with_capabilities(&["project.read"]);
        host.set_project_root(Some("/p"));
        host.add_file("pom.xml", "<project/>");
        host.add_file(
            "/p/src/test/resources/login.feature",
            "Feature: Login\n\n  Scenario: Works\n    When I log in\n",
        );
        host
    }

    fn last_view_message(host: &MockHost) -> serde_json::Value {
        let (view, msg) = host.view_messages().last().cloned().expect("a message to the panel");
        assert_eq!(view, panel::VIEW);
        serde_json::from_str(&msg).unwrap()
    }

    #[test]
    fn ready_sends_the_tree_and_open_jumps_to_the_line() {
        let host = setup();
        let inv = host.invocation();
        let mut main = Main::default();
        main.handle(panel::VIEW, ViewEvent::Message(r#"{"type":"ready"}"#.into()), &inv).unwrap();
        let tree = last_view_message(&host);
        assert_eq!(tree["type"], "tree");
        assert_eq!(tree["features"][0]["name"], "Login");
        assert_eq!(tree["features"][0]["scenarios"][0]["steps"][0]["line"], 3);

        let open = r#"{"type":"open","path":"/p/src/test/resources/login.feature","line":3}"#;
        main.handle(panel::VIEW, ViewEvent::Message(open.into()), &inv).unwrap();
        assert_eq!(host.opened_locations().last().cloned(), Some(("/p/src/test/resources/login.feature".into(), 3, 0)));
    }

    #[test]
    fn run_failure_is_reported_to_the_page() {
        let host = setup();
        let inv = host.invocation();
        let mut main = Main::default();
        let run = r#"{"type":"run","path":"/p/src/test/resources/login.feature","line":3}"#;
        main.handle(panel::VIEW, ViewEvent::Message(run.into()), &inv).unwrap();
        let notice = last_view_message(&host);
        assert_eq!(notice["type"], "notice");
        // The mock has no run configuration registered, so the run fails; the page must hear about it.
        assert!(!notice["text"].as_str().unwrap().is_empty(), "{notice}");
    }
}
