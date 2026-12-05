//! Open, namespaced `TypeRegistry` for workflow ports and parameters.
//!
//! Port types are open strings (never a closed enum) so built-in primitives, static & dynamic
//! provider-backed enums (`eliv.harness`, `eliv.model`, `eliv.project`, `eliv.profile`), and
//! future extension types (`ext.<extension_id>.<type>`) plug into the same compatibility and
//! validation rules from day one.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use thiserror::Error;

pub const TYPE_FLOW: &str = "flow";
pub const TYPE_TEXT: &str = "text";
pub const TYPE_NUMBER: &str = "number";
pub const TYPE_BOOL: &str = "bool";
pub const TYPE_FILES: &str = "files";
pub const TYPE_JSON: &str = "json";
pub const TYPE_TOOL: &str = "tool";
pub const TYPE_SKILL: &str = "skill";

pub const TYPE_ELIV_HARNESS: &str = "eliv.harness";
pub const TYPE_ELIV_MODEL: &str = "eliv.model";
pub const TYPE_ELIV_PROJECT: &str = "eliv.project";
pub const TYPE_ELIV_PROFILE: &str = "eliv.profile";

pub const TYPE_GITHUB_PR_OP: &str = "github.pr_operation";
pub const TYPE_GITHUB_REVIEW_VERDICT: &str = "github.review_verdict";
pub const TYPE_HTTP_METHOD: &str = "http.method";
pub const TYPE_NOTIFY_TONE: &str = "notify.tone";
pub const TYPE_AGENT_RUNNER: &str = "agent.runner";
pub const TYPE_AGENT_CONTEXT_MODE: &str = "agent.context_mode";
pub const TYPE_BUILTIN_TOOL: &str = "tool.builtin_kind";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TypeError {
    #[error("invalid type id '{0}': must be lowercase namespaced identifier (e.g. 'text', 'eliv.model', 'ext.foo.bar')")]
    InvalidTypeId(String),
}

/// Validates an open namespaced type identifier (`^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)*$`).
pub fn validate_type_id(id: &str) -> Result<(), TypeError> {
    if id.is_empty() || id.len() > 96 {
        return Err(TypeError::InvalidTypeId(id.to_string()));
    }
    for segment in id.split('.') {
        let mut chars = segment.chars();
        let Some(first) = chars.next() else {
            return Err(TypeError::InvalidTypeId(id.to_string()));
        };
        if !first.is_ascii_lowercase() {
            return Err(TypeError::InvalidTypeId(id.to_string()));
        }
        if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            return Err(TypeError::InvalidTypeId(id.to_string()));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnumOption {
    pub value: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl EnumOption {
    pub fn simple(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            description: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SocketShape {
    Circle,
    Diamond,
    Square,
    Pill,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TypeKind {
    Primitive,
    StaticEnum {
        options: Vec<EnumOption>,
    },
    DynamicEnum {
        provider: String,
        #[serde(default)]
        options: Vec<EnumOption>,
    },
    Custom {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema: Option<Value>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypeDescriptor {
    pub id: String,
    pub label: String,
    #[serde(flatten)]
    pub kind: TypeKind,
    /// Semantic Veil token hint (e.g. `accent`, `info`, `ok`, `warn`, `muted`).
    pub color_hint: String,
    pub shape_hint: SocketShape,
    /// Explicit downstream target types that values of this type may wire into.
    #[serde(default)]
    pub coerces_to: Vec<String>,
}

/// Open registry of port and parameter types.
#[derive(Debug, Clone, Default)]
pub struct TypeRegistry {
    types: BTreeMap<String, TypeDescriptor>,
}

impl TypeRegistry {
    pub fn with_builtins() -> Self {
        let mut reg = Self::default();
        let builtins = [
            TypeDescriptor {
                id: TYPE_FLOW.to_string(),
                label: "Flow".to_string(),
                kind: TypeKind::Primitive,
                color_hint: "accent".to_string(),
                shape_hint: SocketShape::Circle,
                coerces_to: vec![],
            },
            TypeDescriptor {
                id: TYPE_TEXT.to_string(),
                label: "Text".to_string(),
                kind: TypeKind::Primitive,
                color_hint: "info".to_string(),
                shape_hint: SocketShape::Circle,
                coerces_to: vec![TYPE_JSON.to_string()],
            },
            TypeDescriptor {
                id: TYPE_NUMBER.to_string(),
                label: "Number".to_string(),
                kind: TypeKind::Primitive,
                color_hint: "ok".to_string(),
                shape_hint: SocketShape::Circle,
                coerces_to: vec![TYPE_TEXT.to_string(), TYPE_JSON.to_string()],
            },
            TypeDescriptor {
                id: TYPE_BOOL.to_string(),
                label: "Boolean".to_string(),
                kind: TypeKind::Primitive,
                color_hint: "warn".to_string(),
                shape_hint: SocketShape::Circle,
                coerces_to: vec![TYPE_TEXT.to_string(), TYPE_JSON.to_string()],
            },
            TypeDescriptor {
                id: TYPE_FILES.to_string(),
                label: "Files".to_string(),
                kind: TypeKind::Primitive,
                color_hint: "info".to_string(),
                shape_hint: SocketShape::Pill,
                coerces_to: vec![TYPE_JSON.to_string()],
            },
            TypeDescriptor {
                id: TYPE_JSON.to_string(),
                label: "JSON".to_string(),
                kind: TypeKind::Primitive,
                color_hint: "muted".to_string(),
                shape_hint: SocketShape::Circle,
                coerces_to: vec![TYPE_TEXT.to_string()],
            },
            TypeDescriptor {
                id: TYPE_TOOL.to_string(),
                label: "Tool".to_string(),
                kind: TypeKind::Primitive,
                color_hint: "ok".to_string(),
                shape_hint: SocketShape::Square,
                coerces_to: vec![],
            },
            TypeDescriptor {
                id: TYPE_SKILL.to_string(),
                label: "Skill".to_string(),
                kind: TypeKind::Primitive,
                color_hint: "accent".to_string(),
                shape_hint: SocketShape::Diamond,
                coerces_to: vec![],
            },
            // Dynamic provider-backed enums
            TypeDescriptor {
                id: TYPE_ELIV_HARNESS.to_string(),
                label: "Harness".to_string(),
                kind: TypeKind::DynamicEnum {
                    provider: "eliv.providers".to_string(),
                    options: vec![
                        EnumOption::simple("claude", "Claude Code"),
                        EnumOption::simple("agy", "Antigravity"),
                        EnumOption::simple("pi", "Pi"),
                    ],
                },
                color_hint: "accent".to_string(),
                shape_hint: SocketShape::Pill,
                coerces_to: vec![TYPE_TEXT.to_string()],
            },
            TypeDescriptor {
                id: TYPE_ELIV_MODEL.to_string(),
                label: "Model".to_string(),
                kind: TypeKind::DynamicEnum {
                    provider: "eliv.models".to_string(),
                    options: vec![],
                },
                color_hint: "accent".to_string(),
                shape_hint: SocketShape::Pill,
                coerces_to: vec![TYPE_TEXT.to_string()],
            },
            TypeDescriptor {
                id: TYPE_ELIV_PROJECT.to_string(),
                label: "Project".to_string(),
                kind: TypeKind::DynamicEnum {
                    provider: "eliv.projects".to_string(),
                    options: vec![],
                },
                color_hint: "info".to_string(),
                shape_hint: SocketShape::Pill,
                coerces_to: vec![TYPE_TEXT.to_string()],
            },
            TypeDescriptor {
                id: TYPE_ELIV_PROFILE.to_string(),
                label: "Profile".to_string(),
                kind: TypeKind::DynamicEnum {
                    provider: "eliv.profiles".to_string(),
                    options: vec![],
                },
                color_hint: "info".to_string(),
                shape_hint: SocketShape::Pill,
                coerces_to: vec![TYPE_TEXT.to_string()],
            },
            // Static enums
            TypeDescriptor {
                id: TYPE_GITHUB_PR_OP.to_string(),
                label: "GitHub PR Operation".to_string(),
                kind: TypeKind::StaticEnum {
                    options: vec![
                        EnumOption::simple("comment", "Post Comment"),
                        EnumOption::simple("review", "Submit Review"),
                        EnumOption::simple("approve", "Approve (LGTM)"),
                        EnumOption::simple("request_changes", "Request Changes"),
                        EnumOption::simple("label", "Add Label"),
                    ],
                },
                color_hint: "warn".to_string(),
                shape_hint: SocketShape::Pill,
                coerces_to: vec![TYPE_TEXT.to_string()],
            },
            TypeDescriptor {
                id: TYPE_GITHUB_REVIEW_VERDICT.to_string(),
                label: "GitHub Review Verdict".to_string(),
                kind: TypeKind::StaticEnum {
                    options: vec![
                        EnumOption::simple("comment", "Comment"),
                        EnumOption::simple("approve", "Approve (LGTM)"),
                        EnumOption::simple("request_changes", "Request Changes"),
                    ],
                },
                color_hint: "warn".to_string(),
                shape_hint: SocketShape::Pill,
                coerces_to: vec![TYPE_TEXT.to_string()],
            },
            TypeDescriptor {
                id: TYPE_HTTP_METHOD.to_string(),
                label: "HTTP Method".to_string(),
                kind: TypeKind::StaticEnum {
                    options: vec![
                        EnumOption::simple("GET", "GET"),
                        EnumOption::simple("POST", "POST"),
                        EnumOption::simple("PUT", "PUT"),
                        EnumOption::simple("PATCH", "PATCH"),
                        EnumOption::simple("DELETE", "DELETE"),
                    ],
                },
                color_hint: "info".to_string(),
                shape_hint: SocketShape::Pill,
                coerces_to: vec![TYPE_TEXT.to_string()],
            },
            TypeDescriptor {
                id: TYPE_NOTIFY_TONE.to_string(),
                label: "Notification Tone".to_string(),
                kind: TypeKind::StaticEnum {
                    options: vec![
                        EnumOption::simple("info", "Info"),
                        EnumOption::simple("ok", "Success"),
                        EnumOption::simple("warn", "Warning"),
                        EnumOption::simple("danger", "Error"),
                    ],
                },
                color_hint: "info".to_string(),
                shape_hint: SocketShape::Pill,
                coerces_to: vec![TYPE_TEXT.to_string()],
            },
            TypeDescriptor {
                id: TYPE_AGENT_RUNNER.to_string(),
                label: "Agent Runner".to_string(),
                kind: TypeKind::StaticEnum {
                    options: vec![
                        EnumOption::simple("direct_api", "Direct API"),
                        EnumOption::simple("local_pty", "Local PTY Session"),
                        EnumOption::simple("managed_agent", "Managed Cloud Agent"),
                    ],
                },
                color_hint: "accent".to_string(),
                shape_hint: SocketShape::Pill,
                coerces_to: vec![TYPE_TEXT.to_string()],
            },
            TypeDescriptor {
                id: TYPE_AGENT_CONTEXT_MODE.to_string(),
                label: "Agent Context Mode".to_string(),
                kind: TypeKind::StaticEnum {
                    options: vec![
                        EnumOption::simple("workspace", "Workspace"),
                        EnumOption::simple("instructions", "Instructions Only"),
                    ],
                },
                color_hint: "info".to_string(),
                shape_hint: SocketShape::Pill,
                coerces_to: vec![TYPE_TEXT.to_string()],
            },
            TypeDescriptor {
                id: TYPE_BUILTIN_TOOL.to_string(),
                label: "Built-in Tool".to_string(),
                kind: TypeKind::StaticEnum {
                    options: vec![
                        EnumOption::simple("fs.workspace", "Workspace Files (read-only)"),
                        EnumOption::simple("git.read", "Git Read (lock-free)"),
                        EnumOption::simple("gh.pr.read", "GitHub PR Read"),
                    ],
                },
                color_hint: "ok".to_string(),
                shape_hint: SocketShape::Pill,
                coerces_to: vec![TYPE_TEXT.to_string()],
            },
        ];
        for desc in builtins {
            reg.types.insert(desc.id.clone(), desc);
        }
        reg
    }

    pub fn register(&mut self, desc: TypeDescriptor) -> Result<(), TypeError> {
        validate_type_id(&desc.id)?;
        self.types.insert(desc.id.clone(), desc);
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&TypeDescriptor> {
        self.types.get(id)
    }

    pub fn list(&self) -> Vec<TypeDescriptor> {
        self.types.values().cloned().collect()
    }

    /// Updates the live option list of a registered `DynamicEnum` (e.g. `eliv.model`, `eliv.profile`).
    pub fn set_dynamic_options(&mut self, type_id: &str, options: Vec<EnumOption>) -> bool {
        if let Some(desc) = self.types.get_mut(type_id)
            && let TypeKind::DynamicEnum {
                options: ref mut slot,
                ..
            } = desc.kind
        {
            *slot = options;
            return true;
        }
        false
    }

    /// True if an output of type `from` may wire into an input of type `to`.
    pub fn can_connect(&self, from: &str, to: &str) -> bool {
        if from == to {
            return self.types.contains_key(from);
        }
        // Control spine and capability edges never coerce to/from data types.
        if matches!(from, TYPE_FLOW | TYPE_TOOL | TYPE_SKILL)
            || matches!(to, TYPE_FLOW | TYPE_TOOL | TYPE_SKILL)
        {
            return false;
        }
        let Some(from_desc) = self.types.get(from) else {
            return false;
        };
        let Some(to_desc) = self.types.get(to) else {
            return false;
        };
        if from_desc.coerces_to.iter().any(|allowed| allowed == to) {
            return true;
        }
        // `text` may wire into static/dynamic enum inputs (runtime validates membership).
        from == TYPE_TEXT
            && matches!(
                to_desc.kind,
                TypeKind::StaticEnum { .. } | TypeKind::DynamicEnum { .. }
            )
    }

    /// Validates a runtime value against a registered type descriptor.
    pub fn validate_value(&self, type_id: &str, value: &Value) -> Result<(), String> {
        let Some(desc) = self.types.get(type_id) else {
            return Err(format!("Unknown type '{type_id}'"));
        };
        match (&desc.kind, type_id) {
            (TypeKind::Primitive, TYPE_TEXT) => value
                .as_str()
                .map(|_| ())
                .ok_or_else(|| "Expected string for text value".to_string()),
            (TypeKind::Primitive, TYPE_NUMBER) => value
                .as_f64()
                .map(|_| ())
                .ok_or_else(|| "Expected number for number value".to_string()),
            (TypeKind::Primitive, TYPE_BOOL) => value
                .as_bool()
                .map(|_| ())
                .ok_or_else(|| "Expected boolean for bool value".to_string()),
            (TypeKind::Primitive, TYPE_FILES) => {
                let Some(arr) = value.as_array() else {
                    return Err("Expected array of file paths for files value".to_string());
                };
                if arr.iter().all(Value::is_string) {
                    Ok(())
                } else {
                    Err("All entries in files array must be path strings".to_string())
                }
            }
            (TypeKind::Primitive, TYPE_JSON | TYPE_FLOW | TYPE_TOOL | TYPE_SKILL) => Ok(()),
            (TypeKind::Primitive, _) => Ok(()),
            (TypeKind::StaticEnum { options }, _) => {
                let Some(s) = value.as_str() else {
                    return Err(format!("Expected string for enum '{type_id}'"));
                };
                if options.iter().any(|opt| opt.value == s) {
                    Ok(())
                } else {
                    Err(format!("Value '{s}' is not a valid option for '{type_id}'"))
                }
            }
            (TypeKind::DynamicEnum { options, .. }, _) => {
                let Some(s) = value.as_str() else {
                    return Err(format!("Expected string for dynamic enum '{type_id}'"));
                };
                if options.is_empty() || options.iter().any(|opt| opt.value == s) {
                    Ok(())
                } else {
                    Err(format!("Value '{s}' is not a valid option for '{type_id}'"))
                }
            }
            (TypeKind::Custom { .. }, _) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn type_registry_supports_core_enums_and_extension_types() {
        let mut reg = TypeRegistry::with_builtins();

        // Core & coercion rules
        assert!(reg.can_connect(TYPE_FLOW, TYPE_FLOW));
        assert!(!reg.can_connect(TYPE_FLOW, TYPE_TEXT));
        assert!(!reg.can_connect(TYPE_TOOL, TYPE_JSON));
        assert!(reg.can_connect(TYPE_ELIV_HARNESS, TYPE_TEXT));
        assert!(reg.can_connect(TYPE_TEXT, TYPE_ELIV_HARNESS));
        assert!(reg.can_connect(TYPE_NUMBER, TYPE_TEXT));
        assert!(!reg.can_connect(TYPE_FILES, TYPE_NUMBER));

        // Extension custom type registration
        reg.register(TypeDescriptor {
            id: "ext.linear.issue".to_string(),
            label: "Linear Issue".to_string(),
            kind: TypeKind::Custom { schema: None },
            color_hint: "accent".to_string(),
            shape_hint: SocketShape::Pill,
            coerces_to: vec![TYPE_JSON.to_string()],
        })
        .unwrap();
        assert!(reg.can_connect("ext.linear.issue", "ext.linear.issue"));
        assert!(reg.can_connect("ext.linear.issue", TYPE_JSON));
        assert!(!reg.can_connect("ext.linear.issue", TYPE_FILES));
        assert!(validate_type_id("Bad.Type").is_err());

        // Enum validation
        assert!(reg.validate_value(TYPE_GITHUB_PR_OP, &json!("approve")).is_ok());
        assert!(reg.validate_value(TYPE_GITHUB_PR_OP, &json!("merge_force")).is_err());
        assert!(reg.validate_value(TYPE_ELIV_HARNESS, &json!("claude")).is_ok());
        assert!(reg.validate_value(TYPE_ELIV_HARNESS, &json!("unknown")).is_err());
    }
}
