# Changelog

## 0.1.1

- The Cucumber panel is a web view: a feature tree (feature → Background → scenarios → steps).
- A click on any Given/When/Then opens its line in the editor; a click on a scenario opens its `Scenario:` line.
- ▶ on a feature runs the whole feature; ▶ on a scenario runs that scenario (Maven or Gradle). ↗ opens the feature or scenario in the editor.
- Refresh reindexes the project and redraws the panel.

## 0.1.0

- Gherkin (English and Turkish) parsing, formatting, structure symbols and Scenario Outline placeholder highlights.
- Step completion with Cucumber Expression and regex snippets, hover documentation with captured arguments.
- Diagnostics: ambiguous steps, Outline missing/unused Examples columns, placeholder misuse, data-table and Examples row cell-count checks.
- Quick fixes that create Java step definitions in the best matching step class (or a new `src/test/java/steps/StepDefinitions.java`).
- Cucumber tool window, project index refresh command, and Maven/Gradle run actions for features and scenarios.
