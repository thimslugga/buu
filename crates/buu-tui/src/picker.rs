//! The rows of the `/models` picker, from the model catalog.

use buu_agent::models::{ProviderModels, Source};

use crate::overlay::Row;

/// Title of the picker box.
pub const TITLE: &str = "models";

/// A header for each provider, then its models. `current` gets the mark. The models of
/// a provider without credentials are not enabled.
pub fn rows(catalog: &[ProviderModels], current: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    for p in catalog {
        let status = match (&p.missing, &p.source) {
            (Some(what), _) => what.clone(),
            (None, Source::Live) => "live".to_owned(),
            (None, Source::BuiltIn) => "built-in".to_owned(),
            (None, Source::LiveFailed(why)) => format!("built-in ({why})"),
        };
        rows.push(Row::Header(format!("{} · {status}", p.provider)));
        rows.extend(p.models.iter().map(|m| Row::Entry {
            id: m.id.clone(),
            note: m.label.clone().unwrap_or_default(),
            mark: m.id == current,
            enabled: p.missing.is_none(),
        }));
    }
    rows
}
