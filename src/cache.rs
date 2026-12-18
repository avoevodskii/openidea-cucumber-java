//! In-memory project index kept by the document indexer: parsed feature files
//! and Java/Kotlin step definitions. Editor providers answer from it within
//! their 50 ms budget; the Refresh command rebuilds it from project files.

use crate::gherkin::{ParsedFeature, parse_feature};
use crate::java_steps::{ParsedJava, StepDefinition, parse_java};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct CucumberCache {
    pub features: BTreeMap<String, ParsedFeature>,
    pub java: BTreeMap<String, ParsedJava>,
}

/// Normalised path-under-root test (either separator, case-insensitive for
/// drive-letter paths). `/proj-x/a` is not under `/proj`.
pub fn is_under(path: &str, root: &str) -> bool {
    let p = path.replace('\\', "/");
    let r = root.replace('\\', "/");
    let r = r.trim_end_matches('/');
    if r.is_empty() {
        return true;
    }
    let p_cmp = if r.as_bytes().get(1) == Some(&b':') { p.to_lowercase() } else { p.clone() };
    let r_cmp = if r.as_bytes().get(1) == Some(&b':') { r.to_lowercase() } else { r.to_owned() };
    p_cmp == r_cmp || p_cmp.strip_prefix(&r_cmp).is_some_and(|rest| rest.starts_with('/'))
}

pub fn is_feature_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".feature")
}

pub fn is_java_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".java") || lower.ends_with(".kt")
}

pub fn file_stem(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    stem.to_owned()
}

pub fn relative_to(path: &str, root: &str) -> String {
    let p = path.replace('\\', "/");
    let r = root.replace('\\', "/");
    let r = r.trim_end_matches('/');
    if let Some(rest) = p.strip_prefix(r) {
        rest.trim_start_matches('/').to_owned()
    } else {
        p
    }
}

impl CucumberCache {
    /// Updates the cache for one document. Called by the document indexer for
    /// every `.feature`, `.java` and `.kt` document.
    pub fn update(&mut self, path: &str, text: &str) {
        if is_feature_path(path) {
            self.features.insert(path.to_owned(), parse_feature(text));
        } else if is_java_path(path) {
            let parsed = parse_java(path, text);
            if parsed.definitions.is_empty() && parsed.runner_class.is_none() {
                self.java.remove(path);
            } else {
                self.java.insert(path.to_owned(), parsed);
            }
        }
    }

    /// All step definitions under `root` (or every project when `None`).
    pub fn definitions(&self, root: Option<&str>) -> Vec<&StepDefinition> {
        self.java
            .values()
            .filter(|j| root.is_none_or(|r| is_under(&j.path, r)))
            .flat_map(|j| j.definitions.iter())
            .collect()
    }

    pub fn features(&self, root: Option<&str>) -> Vec<(&String, &ParsedFeature)> {
        self.features
            .iter()
            .filter(|(path, _)| root.is_none_or(|r| is_under(path, r)))
            .collect()
    }

    /// The project's Cucumber runner class (JUnit Platform Suite or
    /// `@RunWith(Cucumber.class)`), when one was indexed.
    pub fn runner_class(&self, root: &str) -> Option<String> {
        self.java
            .values()
            .filter(|j| is_under(&j.path, root))
            .filter_map(|j| j.runner_class.clone())
            .next()
    }

    /// The Java/Kotlin file new step definitions should go into: one named
    /// after the feature first, otherwise the one with the most definitions.
    pub fn best_step_file(&self, root: &str, feature_path: Option<&str>) -> Option<(&str, &ParsedJava)> {
        let feature_stem = feature_path.map(|p| file_stem(p).to_lowercase()).unwrap_or_default();
        let stem_key: String = feature_stem.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let mut best: Option<(&str, &ParsedJava, (u8, usize))> = None;
        for (path, java) in &self.java {
            if !is_under(path, root) || java.definitions.is_empty() {
                continue;
            }
            let file_compact: String = file_stem(path).to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
            let name_match = !stem_key.is_empty() && file_compact.contains(&stem_key);
            let score = (u8::from(name_match), java.definitions.len());
            if best.is_none_or(|(_, _, s)| score > s) {
                best = Some((path.as_str(), java, score));
            }
        }
        best.map(|(p, j, _)| (p, j))
    }

    pub fn existing_methods(&self, root: &str, path: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        // Methods of the target file itself.
        if let Some(java) = self.java.get(path) {
            for d in &java.definitions {
                if let Some(m) = &d.method_name {
                    out.insert(m.clone());
                }
            }
        }
        // Methods elsewhere in the project make generated names globally unique too.
        for java in self.java.values() {
            if is_under(&java.path, root) && java.path != path {
                for d in &java.definitions {
                    if let Some(m) = &d.method_name {
                        out.insert(m.clone());
                    }
                }
            }
        }
        out
    }

    pub fn counts(&self, root: Option<&str>) -> (usize, usize, usize) {
        let features = self.features(root);
        let scenarios: usize = features
            .iter()
            .map(|(_, f)| f.scenarios.iter().filter(|s| s.kind != crate::gherkin::ScenarioKind::Background).count())
            .sum();
        let defs = self.definitions(root).len();
        (features.len(), scenarios, defs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_containment_checks_separators_and_prefixes() {
        assert!(is_under("/proj/features/a.feature", "/proj"));
        assert!(is_under("/proj/features/a.feature", "/proj/"));
        assert!(!is_under("/proj-x/features/a.feature", "/proj"));
        assert!(is_under("C:\\proj\\a.feature", "C:\\proj"));
        assert!(is_under("/any/a.feature", "/"));
    }

    #[test]
    fn cache_filters_by_root_and_picks_step_file() {
        let mut cache = CucumberCache::default();
        cache.update("/p/features/login.feature", "Feature: Login\nScenario: A\n  Given a step\n");
        cache.update(
            "/p/src/test/java/steps/LoginSteps.java",
            "package steps;\nimport io.cucumber.java.en.Given;\npublic class LoginSteps {\n@Given(\"a step\")\npublic void aStep() {}\n}\n",
        );
        cache.update(
            "/p/src/test/java/steps/OtherSteps.java",
            "package steps;\nimport io.cucumber.java.en.Given;\npublic class OtherSteps {\n@Given(\"other\")\npublic void other() {}\n@Given(\"more\")\npublic void more() {}\n}\n",
        );
        cache.update("/other/features/x.feature", "Feature: X\nScenario: B\n  Given a step\n");
        assert_eq!(cache.features(Some("/p")).len(), 1);
        assert_eq!(cache.definitions(Some("/p")).len(), 3);
        assert_eq!(cache.definitions(None).len(), 3);
        let (path, _) = cache.best_step_file("/p", Some("/p/features/login.feature")).unwrap();
        assert_eq!(path, "/p/src/test/java/steps/LoginSteps.java");
        assert_eq!(cache.existing_methods("/p", path).len(), 3);
    }
}
