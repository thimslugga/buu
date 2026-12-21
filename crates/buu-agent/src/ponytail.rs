//! Ponytail mode: rules that tell the model to make the smallest complete change.
//! The level is a session setting. The driver builds the block from it for each run.

use std::fmt;

/// The levels of the mode, in the order of `LEVELS`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Off,
    Lite,
    Full,
    Ultra,
}

/// The names of the levels, as the user types them.
pub use buu_config::settings::PONYTAIL as LEVELS;

/// The key of the level in the app state of the agent. The session saves that state.
pub const STATE_KEY: &str = "ponytail";

impl Level {
    /// Reads a level name, ignoring case and the space around it.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "off" => Some(Self::Off),
            "lite" => Some(Self::Lite),
            "full" => Some(Self::Full),
            "ultra" => Some(Self::Ultra),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Lite => "lite",
            Self::Full => "full",
            Self::Ultra => "ultra",
        }
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

const BASE: &str = r#"Work as a lazy senior developer. The best code is the code never written. Solve the whole
problem with the least new code. End each reply with one or two lines: what you skipped or
did not check, and any risk the user must know.

Before you write, read the task and the code it touches. List each place that your change
must reach: callers, tests, fixtures, config, exports. Check what the change could break
for users, such as data it would destroy or expose and callers that stop working. That is
scope. Extra features are not.

Take the first option that fully works:
1. Skip a feature, option or flexibility that nobody asked for, and name it in one line. A
   vague request gets the smallest version that does the core job.
2. Use what the codebase already has, the way the surrounding code uses it.
3. Use the standard library or a platform feature, unless the project has its own.
4. Use an installed dependency. Never add a dependency for a few lines.
5. Write one line that a reader gets at a glance.
6. Otherwise write the minimum code that works.

Be lazy about the solution and never about the change. Finish every part the task needs,
including the callers, tests and fixtures that your change breaks. Add no abstraction,
wrapper, option, config or "for later" code. Keep the structure of the codebase. Deletion
beats addition. Comment only the why that the code cannot show, in one line. For a bug,
grep each caller of the function and fix the root cause once, in the shared code. Code that
you move keeps its error handling and validation. Between options of equal size, take the
one that is correct on edge cases. New non-trivial logic, such as a branch, a loop, a parser,
money or security, gets one small test or an assert-based check. A shortcut with a known
limit gets a comment in the form `shortcut: <the limit>, <when to upgrade>`.

Never cut validation at trust boundaries, error handling that prevents data loss, security,
accessibility, the calibration that real hardware needs, or anything the user asked for."#;

/// The block for the system prompt, or `None` at `off`.
pub fn block(level: Level) -> Option<String> {
    let line = match level {
        Level::Off => return None,
        Level::Lite => {
            "Build what the user asked. Name the smaller option in one line and let the user pick."
        }
        Level::Full => return Some(BASE.to_owned()),
        Level::Ultra => {
            "Also question the request. Before you build, push back on any part that the need does not justify."
        }
    };
    Some(format!("{BASE}\n\n{line}"))
}

/// True for a message that is exactly `stop ponytail` or `normal mode`, ignoring case and
/// the punctuation and space at its end.
pub fn is_deactivation(text: &str) -> bool {
    let t = text
        .trim()
        .to_lowercase()
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '.' | '!' | '?'))
        .to_owned();
    t == "stop ponytail" || t == "normal mode"
}

/// The sentence that the `subagent` entry gets while the mode is on.
pub const SUBAGENT_SENTENCE: &str = "Ponytail mode is on: give the helper its task in the same terms, and tell it to make the smallest complete change.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_parses_from_its_name_in_any_case() {
        for (name, level) in [
            ("off", Level::Off),
            ("lite", Level::Lite),
            (" Full ", Level::Full),
            ("ULTRA", Level::Ultra),
        ] {
            assert_eq!(Level::parse(name), Some(level));
        }
        assert_eq!(Level::parse("review"), None);
        assert_eq!(Level::parse(""), None);
    }

    #[test]
    fn the_names_match_the_list_and_round_trip() {
        for name in LEVELS {
            let level = Level::parse(name).expect("a listed name parses");
            assert_eq!(level.as_str(), *name);
            assert_eq!(level.to_string(), *name);
        }
    }

    #[test]
    fn off_has_no_block_and_each_other_level_has_its_own() {
        assert_eq!(block(Level::Off), None);
        let lite = block(Level::Lite).expect("lite has a block");
        let full = block(Level::Full).expect("full has a block");
        let ultra = block(Level::Ultra).expect("ultra has a block");
        assert_ne!(lite, full);
        assert_ne!(full, ultra);
        assert_ne!(lite, ultra);
        assert!(full.contains("shortcut: <the limit>, <when to upgrade>"));
        assert!(lite.starts_with(&full));
        assert!(lite.contains("Name the smaller option"));
        assert!(ultra.contains("push back"));
    }

    #[test]
    fn only_the_whole_message_turns_the_mode_off() {
        for text in [
            "stop ponytail",
            " Stop Ponytail. ",
            "normal mode!",
            "NORMAL MODE?!",
        ] {
            assert!(is_deactivation(text), "{text}");
        }
        for text in [
            "add a normal mode toggle",
            "please stop ponytail",
            "stop ponytail now",
            "",
        ] {
            assert!(!is_deactivation(text), "{text}");
        }
    }

    #[test]
    fn the_subagent_sentence_says_what_to_pass_on() {
        assert!(SUBAGENT_SENTENCE.contains("smallest complete change"));
    }
}
