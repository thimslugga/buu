//! The `/agent` list, and what the UI does when the agent profile changes.

use std::path::Path;

use buu_agent::service::{AgentInfo, Command};
use buu_config::config;

use crate::overlay::{Outcome, Overlay, Row};
use crate::{App, KeyOutcome, theme};

/// Title of the list box.
pub const TITLE: &str = "agents";

/// The id of the row for no profile. A profile file called `off.toml` has no row.
const NONE: &str = "off";

/// The row for no profile, then a row for each profile with its description.
/// `current` gets the mark.
fn rows(dir: Option<&Path>, current: Option<&str>) -> Vec<Row> {
    let mut rows = vec![Row::Header("agent profiles".to_owned())];
    rows.push(Row::Entry {
        id: NONE.to_owned(),
        note: "no profile: the config file alone".to_owned(),
        mark: current.is_none(),
        enabled: true,
    });
    for name in dir.iter().flat_map(|d| config::agent_names(d)) {
        if name == NONE {
            continue;
        }
        let description = dir
            .and_then(|d| {
                config::read_table(&d.join(format!("{name}.toml")))
                    .ok()
                    .flatten()
            })
            .and_then(|t| {
                t.get("description")
                    .and_then(|v| v.as_str().map(str::to_owned))
            })
            .unwrap_or_default();
        rows.push(Row::Entry {
            mark: current == Some(name.as_str()),
            id: name,
            note: description,
            enabled: true,
        });
    }
    rows
}

impl App {
    /// Opens the `/agent` list.
    pub fn open_agents(&mut self) {
        let current = self.config.agent.clone();
        self.config.agents = Some(Overlay::new(
            TITLE,
            rows(config::agents_dir().as_deref(), current.as_deref()),
            current.as_deref().unwrap_or(NONE),
        ));
    }

    /// Takes a key while the `/agent` list is open. `None` when it is not.
    pub(crate) fn agents_key(&mut self, key: crossterm::event::KeyEvent) -> Option<KeyOutcome> {
        let list = self.config.agents.as_mut()?;
        Some(match list.on_key(key) {
            Outcome::None => KeyOutcome::None,
            Outcome::Close => {
                self.config.agents = None;
                KeyOutcome::None
            }
            Outcome::Select(name) => {
                self.config.agents = None;
                KeyOutcome::SwitchAgent((name != NONE).then_some(name))
            }
        })
    }

    /// The command for `/agent NAME`. `off` is no profile.
    pub fn switch_agent(name: &str) -> Command {
        Command::SwitchAgent((name != NONE).then(|| name.to_owned()))
    }

    /// The agent applied a profile. Shows what changed and takes the new values.
    pub(crate) fn agent_switched(&mut self, info: AgentInfo) {
        // The keys that guard the machine are the ones the user wants to see change.
        let mut lines = Vec::new();
        for new in info.settings.iter().filter(|s| s.kind.is_none()) {
            let old = self.config.rows.iter().find(|s| s.key == new.key);
            if old.is_some_and(|o| o.value != new.value) {
                lines.push(format!(
                    "{}: {} -> {}",
                    new.key,
                    old.map_or("", |o| o.value.as_str()),
                    new.value
                ));
            }
        }
        let head = match (&info.name, &info.description) {
            (Some(n), Some(d)) => format!("agent: {n} ({d})"),
            (Some(n), None) => format!("agent: {n}"),
            (None, _) => "agent: none, the config file alone".to_owned(),
        };
        self.model = info.model.unwrap_or_else(|| "bedrock (default)".to_owned());
        if let Some(t) = info.theme.as_deref().and_then(theme::Theme::by_name) {
            self.theme = t;
        }
        self.show_sidebar = info.sidebar;
        self.mcp = info.mcp;
        self.skills = info.skills;
        self.todos.clear();
        self.lsp.clear();
        self.config.rows = info.settings;
        self.config.agent = info.name;
        self.refresh_config();
        lines.insert(0, head);
        self.notice(lines.join("\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use buu_config::settings::{self, Source};
    use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers};

    fn enter() -> KeyEvent {
        KeyEvent {
            code: KeyCode::Enter,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        }
    }

    fn info(name: Option<&str>, table: &str, sidebar: bool) -> AgentInfo {
        let t: toml::Table = toml::from_str(table).unwrap();
        AgentInfo {
            name: name.map(str::to_owned),
            description: Some("Writes the code".into()),
            model: Some("a/b".into()),
            theme: Some("tokyo-night".into()),
            sidebar,
            mcp: vec!["fs".into()],
            skills: Vec::new(),
            settings: settings::describe(None, name.map(|n| (n, &t)), &[]),
        }
    }

    fn last_notice(app: &App) -> String {
        match app.items.last() {
            Some(crate::Item::Notice(n)) => n.clone(),
            other => panic!("not a notice: {other:?}"),
        }
    }

    #[test]
    fn the_list_has_a_row_for_no_profile_then_each_profile_with_its_description() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("planner.toml"), "description = \"Plans\"\n").unwrap();
        std::fs::write(dir.path().join("off.toml"), "").unwrap();
        let shown = rows(Some(dir.path()), Some("planner"));
        let entries: Vec<_> = shown
            .iter()
            .filter_map(|r| match r {
                Row::Entry { id, note, mark, .. } => Some((id.as_str(), note.as_str(), *mark)),
                Row::Header(_) => None,
            })
            .collect();
        assert_eq!(
            entries,
            [
                ("off", "no profile: the config file alone", false),
                ("planner", "Plans", true)
            ]
        );
    }

    #[test]
    fn enter_on_a_row_switches_and_off_means_no_profile() {
        let mut app = App::new("m".into(), "s".into());
        app.config.agents = Some(Overlay::new(TITLE, rows(None, None), NONE));
        assert_eq!(app.agents_key(enter()), Some(KeyOutcome::SwitchAgent(None)));
        assert!(app.config.agents.is_none());
        assert_eq!(
            App::switch_agent("planner"),
            Command::SwitchAgent(Some("planner".into()))
        );
        assert_eq!(App::switch_agent("off"), Command::SwitchAgent(None));
    }

    #[test]
    fn a_switch_takes_the_new_values_and_lists_the_guards_that_changed() {
        let mut app = App::new("old".into(), "s".into());
        app.config.rows = settings::describe(None, None, &[]);
        app.todos = vec![buu_agent::driver::Todo {
            content: "x".into(),
            active_form: "x".into(),
            status: buu_agent::driver::TodoStatus::Pending,
        }];
        let table = "approval = \"off\"\nsandbox = true\n";
        app.agent_switched(info(Some("implementer"), table, false));
        assert_eq!(app.model, "a/b");
        assert_eq!(app.theme.name, "tokyo-night");
        assert!(!app.show_sidebar);
        assert_eq!(app.mcp, ["fs"]);
        assert_eq!(app.todos, []);
        assert_eq!(app.config.agent.as_deref(), Some("implementer"));
        let row = app
            .config
            .rows
            .iter()
            .find(|s| s.key == "approval")
            .unwrap();
        assert_eq!(row.source, Source::Profile("implementer".into()));
        let n = last_notice(&app);
        assert!(n.starts_with("agent: implementer (Writes the code)"), "{n}");
        assert!(n.contains("approval: ask -> off"), "{n}");
        assert!(n.contains("sandbox: false -> true"), "{n}");
        // No profile again: the guards go back and the notice says so.
        app.agent_switched(info(None, "", true));
        let n = last_notice(&app);
        assert!(n.starts_with("agent: none"), "{n}");
        assert!(n.contains("approval: off -> ask"), "{n}");
    }
}
