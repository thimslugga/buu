//! The `/config` overlay and the changes that it and `/config KEY VALUE` make.

use std::path::PathBuf;

use buu_agent::service::Command;
use buu_config::settings::{self, Kind, Setting, Source};

use crate::overlay::{Outcome, Overlay, Row};
use crate::text::clip;
use crate::{App, KeyOutcome, theme};

/// Title of the overlay box.
pub const TITLE: &str = "config";

/// Widest value that a row shows.
const VALUE_W: usize = 30;

/// The keys that need a new agent, which `Command::Set` carries out.
const REBUILD: &[&str] = &["model", "model_effort", "subagent", "monty", "todos"];

/// What the UI knows about the configuration.
#[derive(Default)]
pub struct ConfigState {
    /// One row for each key, as `buu_config::settings::describe` made them.
    pub rows: Vec<Setting>,
    /// The file that a change is saved to.
    pub path: Option<PathBuf>,
    /// Sessions are off, so a new agent would lose the conversation.
    pub ephemeral: bool,
    /// The `/config` list, when it is open.
    pub overlay: Option<Overlay>,
    /// A list of the allowed values of one key, over the `/config` list.
    pub choice: Option<(String, Overlay)>,
    /// The agent profile in use.
    pub agent: Option<String>,
    /// The `/agent` list, when it is open.
    pub agents: Option<Overlay>,
    /// The model picker was opened from the `/config` list.
    pub model_from_config: bool,
}

impl ConfigState {
    /// The state at the start: the rows, the file, whether sessions are off, and the
    /// agent profile in use.
    pub fn new(
        rows: Vec<Setting>,
        path: Option<PathBuf>,
        ephemeral: bool,
        agent: Option<String>,
    ) -> Self {
        Self {
            rows,
            path,
            ephemeral,
            agent,
            ..Self::default()
        }
    }
}

/// The rows of the `/config` list.
pub fn overlay_rows(settings: &[Setting]) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut group = "";
    for s in settings {
        if s.group != group {
            group = s.group;
            rows.push(Row::Header(group.to_owned()));
        }
        rows.push(Row::Entry {
            id: s.key.to_owned(),
            note: format!("{}  {}", clip(&s.value, VALUE_W), s.source.label()),
            mark: false,
            enabled: s.kind.is_some(),
        });
    }
    rows
}

/// The values that a key allows, for a list. `None` when a toggle or the model
/// picker handles the key.
fn allowed(s: &Setting) -> Option<Vec<String>> {
    match (s.key, s.kind?) {
        ("theme", _) => Some(theme::NAMES.iter().map(|n| (*n).to_owned()).collect()),
        (_, Kind::OneOf(values)) => Some(values.iter().map(|v| (*v).to_owned()).collect()),
        _ => None,
    }
}

fn choice_rows(values: &[String], current: &str) -> Vec<Row> {
    values
        .iter()
        .map(|v| Row::Entry {
            id: v.clone(),
            note: String::new(),
            mark: v == current,
            enabled: true,
        })
        .collect()
}

impl App {
    fn setting(&self, key: &str) -> Option<&Setting> {
        self.config.rows.iter().find(|s| s.key == key)
    }

    /// Opens the `/config` list.
    pub fn open_config(&mut self) {
        let rows = overlay_rows(&self.config.rows);
        self.config.overlay = Some(Overlay::new(TITLE, rows, "model"));
    }

    pub(crate) fn refresh_config(&mut self) {
        let rows = overlay_rows(&self.config.rows);
        if let Some(o) = &mut self.config.overlay {
            o.set_rows(rows);
        }
    }

    /// Takes a key while a `/config` list is open. `None` when none is open.
    pub(crate) fn config_key(&mut self, key: crossterm::event::KeyEvent) -> Option<KeyOutcome> {
        if let Some((name, list)) = &mut self.config.choice {
            let outcome = match list.on_key(key) {
                Outcome::None => KeyOutcome::None,
                Outcome::Close => {
                    self.config.choice = None;
                    KeyOutcome::None
                }
                Outcome::Select(value) => {
                    let name = name.clone();
                    self.config.choice = None;
                    KeyOutcome::Change { key: name, value }
                }
            };
            return Some(outcome);
        }
        let list = self.config.overlay.as_mut()?;
        Some(match list.on_key(key) {
            Outcome::None => KeyOutcome::None,
            Outcome::Close => {
                self.config.overlay = None;
                KeyOutcome::None
            }
            Outcome::Select(name) => self.enter_row(&name),
        })
    }

    /// Enter on a row: switch a toggle, or open the list of values or the picker.
    fn enter_row(&mut self, name: &str) -> KeyOutcome {
        let Some(s) = self.setting(name).cloned() else {
            return KeyOutcome::None;
        };
        if let Some(values) = allowed(&s) {
            let rows = choice_rows(&values, &s.value);
            self.config.choice = Some((name.to_owned(), Overlay::new(TITLE, rows, &s.value)));
            return KeyOutcome::None;
        }
        match s.kind {
            Some(Kind::Bool) => KeyOutcome::Change {
                key: name.to_owned(),
                value: (s.value != "true").to_string(),
            },
            _ if name == "model" => {
                self.config.model_from_config = true;
                self.open_picker();
                KeyOutcome::None
            }
            _ => KeyOutcome::None,
        }
    }

    /// `/config KEY`: shows the value, its source and the allowed values.
    pub fn describe_key(&mut self, key: &str) {
        if let Some(s) = self.setting(key).cloned() {
            let how = match (s.kind, allowed(&s)) {
                (None, _) => format!("view only: edit {}", self.config_file()),
                (Some(_), Some(values)) => format!("values: {}", values.join(", ")),
                (Some(Kind::Bool), None) => "values: true, false, on, off".to_owned(),
                (Some(_), None) => "a text value".to_owned(),
            };
            self.notice(format!(
                "{}: {} ({})\n{how}",
                s.key,
                s.value,
                s.source.label()
            ));
        } else if let Err(e) = settings::check(key, "x") {
            self.notice(e);
        }
    }

    fn config_file(&self) -> String {
        self.config.path.as_ref().map_or_else(
            || "the configuration file".to_owned(),
            |p| p.display().to_string(),
        )
    }

    /// Changes a key. Returns the command for the agent when the key needs a new agent.
    /// Notices say what happened.
    pub fn change(&mut self, key: &str, value: &str) -> Option<Command> {
        if let Err(e) = settings::check(key, value) {
            let e = if e.contains("view only") {
                format!("{key} is view only here: edit {}", self.config_file())
            } else {
                e
            };
            self.notice(e);
            return None;
        }
        let value = if self.setting(key).and_then(|s| s.kind) == Some(Kind::Bool) {
            matches!(value.trim(), "true" | "on").to_string()
        } else {
            value.trim().to_owned()
        };
        match key {
            "theme" => {
                if theme::Theme::by_name(&value).is_none() {
                    self.notice(format!(
                        "theme cannot be \"{value}\" (values: {})",
                        theme::NAMES.join(", ")
                    ));
                    return None;
                }
                self.set_theme(Some(&value));
                self.save_setting(key, &value, false);
                None
            }
            // The banner shows at the start, so the change applies at the next start.
            "banner" => {
                self.save_setting(key, &value, true);
                None
            }
            "sidebar" => {
                self.show_sidebar = value == "true";
                self.save_setting(key, &value, false);
                None
            }
            _ if REBUILD.contains(&key) && self.config.ephemeral => {
                self.save_setting(key, &value, true);
                None
            }
            _ => Some(Command::Set {
                key: key.to_owned(),
                value,
            }),
        }
    }

    /// The agent changed `key`. Updates the UI and saves the value.
    pub(crate) fn setting_applied(&mut self, key: &str, value: &str) {
        if key == "model" {
            value.clone_into(&mut self.model);
        }
        self.save_setting(key, value, false);
    }

    /// Saves `key` to the configuration file, updates the row and says what happened.
    /// `later` is true when the running session did not change.
    fn save_setting(&mut self, key: &str, value: &str, later: bool) {
        let Some(path) = self.config.path.clone() else {
            self.notice(format!(
                "{key}: {value} (not saved: no configuration directory)"
            ));
            return;
        };
        let before = self.setting(key).map(|s| s.source.clone());
        if let Err(e) = settings::save(&path, key, value) {
            self.notice(format!("{key}: {value} (not saved: {e})"));
            return;
        }
        if let Some(s) = self.config.rows.iter_mut().find(|s| s.key == key) {
            value.clone_into(&mut s.value);
            s.source = Source::File;
        }
        self.refresh_config();
        let how = match before {
            Some(Source::Profile(name)) => {
                format!("saved, but the profile \"{name}\" sets {key} and overrides the file")
            }
            Some(Source::Flag(flag)) => {
                format!("saved, but {flag} overrides the file at the next start")
            }
            _ if later => "saved, applies at the next start".to_owned(),
            _ => format!("saved to {}", path.display()),
        };
        self.notice(format!("{key}: {value} ({how})"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Item, draw};
    use buu_agent::driver::UiEvent;
    use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        }
    }

    fn screen(app: &App) -> String {
        let (w, h) = (100, 40);
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        let buf = t.backend().buffer().clone();
        (0..h)
            .map(|y| {
                (0..w)
                    .map(|x| buf[(x, y)].symbol().to_owned())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn last_notice(app: &App) -> String {
        match app.items.last() {
            Some(Item::Notice(m)) => m.clone(),
            other => panic!("not a notice: {other:?}"),
        }
    }

    /// An app whose configuration file is in `dir`, with `text` in it.
    fn app(dir: &tempfile::TempDir, text: &str, flags: &[(&str, String, String)]) -> App {
        let path = dir.path().join("config.toml");
        std::fs::write(&path, text).unwrap();
        let file = buu_config::config::read_table(&path).unwrap();
        let mut app = App::new("m".into(), "s".into());
        app.config.rows = settings::describe(file.as_ref(), None, flags);
        app.config.path = Some(path);
        app
    }

    fn file(dir: &tempfile::TempDir) -> String {
        std::fs::read_to_string(dir.path().join("config.toml")).unwrap()
    }

    #[test]
    fn the_overlay_shows_the_groups_values_and_sources() {
        let dir = tempfile::tempdir().unwrap();
        let flags = [("model", "a/b".to_owned(), "--model".to_owned())];
        let mut app = app(&dir, "todos = false\n", &flags);
        app.open_config();
        let shown = screen(&app);
        for want in [
            "config",
            "interface",
            "view only",
            "a/b",
            "--model",
            "config file",
            "default",
        ] {
            assert!(shown.contains(want), "{want}\n{shown}");
        }
    }

    #[test]
    fn the_cursor_skips_view_only_rows() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(&dir, "", &[]);
        app.open_config();
        for _ in 0..20 {
            app.on_key(key(KeyCode::Down));
        }
        assert_eq!(app.config.overlay.as_ref().unwrap().cursor(), Some("todos"));
    }

    #[test]
    fn enter_on_a_toggle_changes_and_saves_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(&dir, "# mine\n", &[]);
        app.open_config();
        for _ in 0..3 {
            app.on_key(key(KeyCode::Down));
        }
        assert_eq!(
            app.config.overlay.as_ref().unwrap().cursor(),
            Some("sidebar")
        );
        let KeyOutcome::Change { key: k, value } = app.on_key(key(KeyCode::Enter)) else {
            panic!("no change");
        };
        assert_eq!((k.as_str(), value.as_str()), ("sidebar", "false"));
        assert!(app.change(&k, &value).is_none());
        assert!(!app.show_sidebar);
        assert_eq!(file(&dir), "# mine\nsidebar = false\n");
        assert!(last_notice(&app).starts_with("sidebar: false (saved to "));
        // The row now comes from the file.
        let row = app.config.rows.iter().find(|s| s.key == "sidebar").unwrap();
        assert_eq!(row.source, Source::File);
    }

    #[test]
    fn enter_on_effort_opens_the_eight_levels() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(&dir, "", &[]);
        app.open_config();
        app.on_key(key(KeyCode::Down));
        assert_eq!(
            app.config.overlay.as_ref().unwrap().cursor(),
            Some("model_effort")
        );
        assert_eq!(app.on_key(key(KeyCode::Enter)), KeyOutcome::None);
        let shown = screen(&app);
        for level in buu_config::settings::EFFORTS {
            assert!(shown.contains(level), "{level}\n{shown}");
        }
        app.on_key(key(KeyCode::Down));
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            KeyOutcome::Change {
                key: "model_effort".into(),
                value: "off".into()
            }
        );
        // Esc goes back to the list, and a second Esc closes it.
        app.on_key(key(KeyCode::Enter));
        app.on_key(key(KeyCode::Esc));
        assert!(app.config.choice.is_none() && app.config.overlay.is_some());
        app.on_key(key(KeyCode::Esc));
        assert!(app.config.overlay.is_none());
    }

    #[test]
    fn a_rebuild_key_goes_to_the_agent_and_is_saved_when_it_is_applied() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(&dir, "model_effort = \"low\"\n", &[]);
        let command = app.change("model_effort", "high");
        assert_eq!(
            command,
            Some(Command::Set {
                key: "model_effort".into(),
                value: "high".into()
            })
        );
        assert_eq!(
            file(&dir),
            "model_effort = \"low\"\n",
            "not saved before it works"
        );
        app.apply_event(UiEvent::Setting {
            key: "model_effort".into(),
            value: "high".into(),
        });
        assert_eq!(file(&dir), "model_effort = \"high\"\n");
        app.apply_event(UiEvent::Setting {
            key: "model".into(),
            value: "a/b".into(),
        });
        assert_eq!(app.model, "a/b");
    }

    #[test]
    fn with_sessions_off_a_rebuild_key_is_saved_and_not_applied() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(&dir, "", &[]);
        app.config.ephemeral = true;
        assert_eq!(app.change("todos", "off"), None);
        assert_eq!(file(&dir), "todos = false\n");
        assert!(last_notice(&app).contains("applies at the next start"));
    }

    #[test]
    fn a_flag_that_overrides_the_file_is_named_in_the_notice() {
        let dir = tempfile::tempdir().unwrap();
        let flags = [(
            "model_effort",
            "low".to_owned(),
            "--model-effort".to_owned(),
        )];
        let mut app = app(&dir, "", &flags);
        app.setting_applied("model_effort", "high");
        assert!(last_notice(&app).contains("--model-effort overrides the file"));
    }

    #[test]
    fn bad_input_is_refused_and_the_file_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(&dir, "", &[]);
        for (k, v, want) in [
            ("protect", ".env", "view only here: edit"),
            ("speed", "1", "unknown key: speed"),
            ("model_effort", "fast", "cannot be \"fast\""),
            ("theme", "nope", "theme cannot be \"nope\""),
        ] {
            assert_eq!(app.change(k, v), None, "{k}");
            assert!(
                last_notice(&app).contains(want),
                "{k}: {}",
                last_notice(&app)
            );
        }
        assert_eq!(file(&dir), "");
    }

    #[test]
    fn config_with_a_key_shows_its_value_source_and_choices() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(&dir, "model_effort = \"high\"\n", &[]);
        app.describe_key("model_effort");
        let n = last_notice(&app);
        assert!(
            n.contains("model_effort: high (config file)") && n.contains("values: auto, off"),
            "{n}"
        );
        app.describe_key("protect");
        assert!(last_notice(&app).contains("view only"));
    }

    #[test]
    fn a_save_that_fails_leaves_the_change_in_the_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(&dir, "", &[]);
        app.config.path = Some(dir.path().join("config.toml").join("x").join("config.toml"));
        assert!(app.change("sidebar", "off").is_none());
        assert!(!app.show_sidebar);
        assert!(last_notice(&app).contains("not saved"));
    }
}
