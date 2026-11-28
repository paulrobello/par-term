//! Freshness gate for the annotated configuration examples in `examples/`.
//!
//! `examples/*.yaml` are hand-maintained documents that users copy keys from
//! (the root README links them as annotated configuration examples). Nothing
//! previously parsed them: generated config docs are enforced by
//! `make docs-settings` + `doc_config_values.rs`, and Default-vs-serde
//! agreement is pinned by `config_yaml_compat.rs` — but a key invented in an
//! example, or left behind by a field rename, compiled nowhere and shipped as
//! a broken example.
//!
//! For every `examples/*.yaml`, the top-level keys must be a subset of the
//! keys the default `Config` serialises to. The serialized default is the
//! known-key set: `#[serde(flatten)]` members contribute their own fields at
//! the top level, so the set is complete without per-struct maintenance.
//! Examples may legitimately omit keys; they must not invent them.

use par_term_config::Config;
use par_term_config::yaml::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Top-level example keys that are deliberately not `Config` fields.
///
/// Empty today; populate with `(key, reason)` if an example ever needs a key
/// that no config field serialises, instead of weakening the subset assertion.
const ALLOWED_EXTRA_KEYS: &[(&str, &str)] = &[];

/// The `examples/` directory: a sibling of this crate in the workspace root.
fn examples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("examples")
}

/// The known top-level key set: what a default `Config` serialises to.
fn known_keys() -> BTreeSet<String> {
    let value = par_term_config::yaml::to_value(Config::default()).expect("Config serialises");
    let Value::Mapping(mapping) = value else {
        panic!("Config must serialise as a mapping, got {value:?}");
    };
    mapping
        .into_iter()
        .map(|(k, _)| k.as_str().expect("config keys are strings").to_string())
        .collect()
}

/// Every example's top-level keys must exist in `Config`.
///
/// The parse itself is also the syntax gate: malformed YAML fails here with
/// the offending file named.
#[test]
fn example_top_level_keys_resolve_against_config() {
    let dir = examples_dir();
    let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "yaml"))
        .collect();
    entries.sort();

    assert!(
        entries.len() >= 4,
        "expected the four example files in {}, found {} — \
         if examples/ moved, update this gate's path",
        dir.display(),
        entries.len()
    );

    let known = known_keys();
    for path in &entries {
        let name = path.display();
        let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {name}: {e}"));
        let value: Value = par_term_config::yaml::from_str(&text)
            .unwrap_or_else(|e| panic!("{name} is not valid YAML: {e}"));
        let Value::Mapping(mapping) = value else {
            panic!("{name} must be a YAML mapping at the top level");
        };

        for key in mapping.keys() {
            let key = key.as_str().expect("config keys are strings");
            assert!(
                known.contains(key),
                "{name}: top-level key `{key}` does not exist in `Config` — \
                 update it to a live key or remove it"
            );
            assert!(
                ALLOWED_EXTRA_KEYS.iter().all(|(extra, _)| *extra != key),
                "{name}: key `{key}` is in ALLOWED_EXTRA_KEYS but also exists in `Config`; \
                 remove it from the allowlist"
            );
        }
    }
}
