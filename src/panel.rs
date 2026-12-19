//! The Cucumber panel: a web view that shows the project's features as a tree.
//!
//! The plugin owns the data and the actions; the page (web/) only draws the tree and sends
//! clicks back. Lines are the IDE's 0-based lines everywhere in this module, the same numbers
//! `host::open_location` and the run arguments use. The page shows them 1-based.

use crate::cache::{file_stem, relative_to};
use crate::gherkin::{ParsedFeature, ScenarioKind, Step};
use serde::Deserialize;
use serde_json::{Value, json};

/// The view id from `plugin.toml`.
pub const VIEW: &str = "cucumber";

/// What the page can ask for.
#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PageMessage {
    /// The page has loaded and wants the tree (it repeats this until the tree arrives).
    Ready,
    /// The Refresh button: rescan the project, then send the tree again.
    Refresh,
    /// A click on a feature, scenario or step: open the editor at that line.
    Open { path: String, line: u32 },
    /// A ▶ click: run one scenario (`line` set) or the whole feature (`line` absent).
    Run {
        path: String,
        #[serde(default)]
        line: Option<u32>,
    },
}

pub fn parse_message(text: &str) -> Option<PageMessage> {
    serde_json::from_str(text).ok()
}

/// The JSON the page renders: every feature with its background, scenarios and steps.
pub fn tree_message(features: &[(&String, &ParsedFeature)], root: &str, status: &str) -> String {
    let items: Vec<Value> = features.iter().map(|(path, parsed)| feature_json(path, parsed, root)).collect();
    json!({ "type": "tree", "status": status, "features": items }).to_string()
}

/// A message for the page when there is nothing to show (no project, no features).
pub fn notice_message(text: &str) -> String {
    json!({ "type": "notice", "text": text }).to_string()
}

fn feature_json(path: &str, parsed: &ParsedFeature, root: &str) -> Value {
    let name = parsed
        .feature
        .as_ref()
        .map(|f| f.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| file_stem(path));
    let line = parsed.feature.as_ref().map_or(0, |f| f.line);
    let background = parsed
        .scenarios
        .iter()
        .find(|s| s.kind == ScenarioKind::Background)
        .map(|s| json!({ "line": s.line, "steps": steps_json(&s.steps) }));
    let scenarios: Vec<Value> = parsed
        .scenarios
        .iter()
        .filter(|s| s.kind != ScenarioKind::Background)
        .map(|s| {
            json!({
                "keyword": s.keyword,
                "name": s.name,
                "line": s.line,
                "steps": steps_json(&s.steps),
            })
        })
        .collect();
    json!({
        "name": name,
        "file": relative_to(path, root),
        "path": path,
        "line": line,
        "background": background,
        "scenarios": scenarios,
    })
}

fn steps_json(steps: &[Step]) -> Vec<Value> {
    steps
        .iter()
        .map(|s| json!({ "keyword": s.keyword, "text": s.text, "line": s.line }))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_messages_parse() {
        assert_eq!(parse_message(r#"{"type":"ready"}"#), Some(PageMessage::Ready));
        assert_eq!(parse_message(r#"{"type":"refresh"}"#), Some(PageMessage::Refresh));
        assert_eq!(
            parse_message(r#"{"type":"open","path":"/p/a.feature","line":7}"#),
            Some(PageMessage::Open { path: "/p/a.feature".into(), line: 7 })
        );
        assert_eq!(
            parse_message(r#"{"type":"run","path":"/p/a.feature"}"#),
            Some(PageMessage::Run { path: "/p/a.feature".into(), line: None })
        );
        assert_eq!(parse_message(r#"{"type":"nope"}"#), None);
        assert_eq!(parse_message("not json"), None);
    }

    #[test]
    fn tree_message_keeps_lines_and_separates_background() {
        let text = "Feature: Login\n\n  Background:\n    Given the app is open\n\n  Scenario: Works\n    When I log in\n    Then I see home\n";
        let parsed = crate::gherkin::parse_feature(text);
        let path = "/proj/src/test/resources/login.feature".to_owned();
        let root = "/proj".to_owned();
        let features = vec![(&path, &parsed)];
        let msg: Value = serde_json::from_str(&tree_message(&features, &root, "1 features")).unwrap();
        assert_eq!(msg["type"], "tree");
        let f = &msg["features"][0];
        assert_eq!(f["name"], "Login");
        assert_eq!(f["file"], "src/test/resources/login.feature");
        assert_eq!(f["background"]["steps"][0]["text"], "the app is open");
        assert_eq!(f["scenarios"].as_array().unwrap().len(), 1);
        assert_eq!(f["scenarios"][0]["name"], "Works");
        assert_eq!(f["scenarios"][0]["steps"][1]["line"], 7);
    }
}
