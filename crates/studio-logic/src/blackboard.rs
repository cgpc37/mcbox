//! Shared typed variable store ([`Blackboard`]) bridging `studio-logic`, `studio-scripting`
//! (Rhai), `studio-gameplay` (behaviors & RPG), HUD bindings, and save slots.

use crate::graph::Value;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Canonical typed variable store shared across all reactive Studio subsystems.
///
/// Mutations via [`Self::set`] and [`Self::add_number`] record changed keys in an internal
/// dirty list drained by [`Self::take_changed`] so the host can emit `"var.changed"` signals.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Blackboard {
    pub vars: BTreeMap<String, Value>,
    #[serde(skip)]
    dirty: Vec<String>,
}

impl Blackboard {
    /// Creates an empty [`Blackboard`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads a typed variable by key.
    pub fn get(&self, k: &str) -> Option<&Value> {
        self.vars.get(k)
    }

    /// Inserts or updates a variable.
    ///
    /// Returns `true` if the value changed (or the key was newly inserted) and records the key
    /// in the dirty list drained by [`Self::take_changed`].
    pub fn set(&mut self, k: impl Into<String>, v: Value) -> bool {
        let key = k.into();
        if self.vars.get(&key) == Some(&v) {
            return false;
        }
        self.vars.insert(key.clone(), v);
        if !self.dirty.contains(&key) {
            self.dirty.push(key);
        }
        true
    }

    /// Adds `delta` to numeric variable `k` (defaulting to `0.0`), updates the store, and returns
    /// the resulting value.
    pub fn add_number(&mut self, k: &str, delta: f64) -> f64 {
        let next = self.get_number(k) + delta;
        self.set(k.to_owned(), Value::Number(next));
        next
    }

    /// Reads `k` coerced to `f64`, returning `0.0` if absent.
    pub fn get_number(&self, k: &str) -> f64 {
        self.vars.get(k).map_or(0.0, Value::as_number)
    }

    /// Reads `k` coerced to `bool`, returning `false` if absent.
    pub fn get_bool(&self, k: &str) -> bool {
        self.vars.get(k).is_some_and(Value::as_bool)
    }

    /// Reads `k` coerced to `String`, returning an empty string if absent.
    pub fn get_string(&self, k: &str) -> String {
        self.vars.get(k).map_or_else(String::new, Value::as_text)
    }

    /// Drains and returns all variable keys modified since the previous call.
    pub fn take_changed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.dirty)
    }

    /// Clears all variables and pending dirty notifications.
    pub fn clear(&mut self) {
        self.vars.clear();
        self.dirty.clear();
    }

    /// Projects all variables to a string map for Rhai (`studio-scripting`) and behavior flags.
    pub fn to_string_map(&self) -> BTreeMap<String, String> {
        self.vars
            .iter()
            .map(|(k, v)| (k.clone(), v.as_text()))
            .collect()
    }

    /// Merges stringified variables (e.g. from Rhai or behaviors) back into the typed store.
    ///
    /// Parses `"true"`/`"false"` as [`Value::Bool`], finite numeric strings as [`Value::Number`],
    /// and preserves existing [`Value::Entity`] keys; everything else becomes [`Value::Text`].
    pub fn merge_string_map(&mut self, m: &BTreeMap<String, String>) {
        for (k, raw) in m {
            let parsed = parse_string_value(raw, self.vars.get(k));
            self.set(k.clone(), parsed);
        }
    }

    /// Projects all variables to plain JSON scalar values for save-slot persistence.
    pub fn to_json_map(&self) -> BTreeMap<String, serde_json::Value> {
        self.vars
            .iter()
            .map(|(k, v)| (k.clone(), value_to_json(v)))
            .collect()
    }

    /// Merges plain JSON values (e.g. from a save slot) back into the typed store.
    ///
    /// Also accepts tagged [`Value`] JSON objects (`{"type": ..., "value": ...}`) for forwards
    /// compatibility.
    pub fn merge_json_map(&mut self, m: &BTreeMap<String, serde_json::Value>) {
        for (k, jv) in m {
            let parsed = json_to_value(jv, self.vars.get(k));
            self.set(k.clone(), parsed);
        }
    }

    /// Replaces `{var:<name>}` placeholders in `template` with the corresponding stringified
    /// blackboard values. Unknown variables expand to `""`; non-`{var:...}` braces (such as
    /// `{stat:hp}`) are left untouched.
    pub fn interpolate(&self, template: &str) -> String {
        let mut out = String::with_capacity(template.len());
        let mut rest = template;
        while let Some(start) = rest.find("{var:") {
            out.push_str(&rest[..start]);
            let after_prefix = &rest[start + 5..];
            if let Some(end) = after_prefix.find('}') {
                let name = &after_prefix[..end];
                out.push_str(&self.get_string(name));
                rest = &after_prefix[end + 1..];
            } else {
                // Unclosed placeholder: copy verbatim and stop.
                out.push_str(&rest[start..]);
                return out;
            }
        }
        out.push_str(rest);
        out
    }
}

fn parse_string_value(raw: &str, existing: Option<&Value>) -> Value {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("true") {
        return Value::Bool(true);
    }
    if trimmed.eq_ignore_ascii_case("false") {
        return Value::Bool(false);
    }
    if !trimmed.is_empty()
        && let Ok(n) = trimmed.parse::<f64>()
        && n.is_finite()
    {
        return Value::Number(n);
    }
    if matches!(existing, Some(Value::Entity(_))) {
        Value::Entity(raw.to_owned())
    } else {
        Value::Text(raw.to_owned())
    }
}

fn value_to_json(v: &Value) -> serde_json::Value {
    match v {
        Value::Bool(b) => serde_json::Value::Bool(*b),
        Value::Number(n) => serde_json::Number::from_f64(*n)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        Value::Text(s) | Value::Entity(s) => serde_json::Value::String(s.clone()),
    }
}

fn json_to_value(jv: &serde_json::Value, existing: Option<&Value>) -> Value {
    match jv {
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => Value::Number(n.as_f64().unwrap_or(0.0)),
        serde_json::Value::String(s) => {
            if matches!(existing, Some(Value::Entity(_))) {
                Value::Entity(s.clone())
            } else {
                Value::Text(s.clone())
            }
        }
        serde_json::Value::Null => Value::Text(String::new()),
        serde_json::Value::Object(_) => {
            serde_json::from_value::<Value>(jv.clone()).unwrap_or_else(|_| Value::Text(jv.to_string()))
        }
        other => Value::Text(other.to_string()),
    }
}
