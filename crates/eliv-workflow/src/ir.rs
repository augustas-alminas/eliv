//! ComfyUI-ready typed DAG IR (`WorkflowGraph`) with optional Containers (`groups`),
//! `Normal | Bypass | Mute` node/container states, and inline Subgraphs (`workflow.subgraph`).

use eliv_core::workflows::looks_like_raw_secret;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

pub const WORKFLOW_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum IrError {
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("raw secret detected ({0}); store credentials via '{{{{secret.NAME}}}}' or 'env:VAR'")]
    RawSecretDetected(&'static str),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeState {
    #[default]
    Normal,
    Bypass,
    Mute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Flow,
    Data,
    Tool,
    Skill,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeUi {
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
}

/// Optional visual & execution container grouping nodes by 2D bounds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeGroup {
    pub id: String,
    pub title: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default)]
    pub state: NodeState,
    #[serde(default)]
    pub pinned: bool,
    /// Legacy alias for `state: NodeState::Bypass`.
    #[serde(default)]
    pub bypassed: bool,
}

impl NodeGroup {
    pub fn effective_state(&self) -> NodeState {
        if self.state != NodeState::Normal {
            self.state
        } else if self.bypassed {
            NodeState::Bypass
        } else {
            NodeState::Normal
        }
    }

    /// True if `node`'s anchor position lies inside this container's bounding box.
    pub fn contains_node(&self, node: &GraphNode) -> bool {
        let nx = node.ui.x;
        let ny = node.ui.y;
        nx >= self.x && nx <= self.x + self.width && ny >= self.y && ny <= self.y + self.height
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubgraphPort {
    pub id: String,
    pub label: String,
    pub type_id: String,
}

/// Nested graph stored inside a `workflow.subgraph` node.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SubgraphBody {
    #[serde(default)]
    pub inputs: Vec<SubgraphPort>,
    #[serde(default)]
    pub outputs: Vec<SubgraphPort>,
    #[serde(default)]
    pub groups: Vec<NodeGroup>,
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    #[serde(default)]
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: String,
    pub kind: String,
    pub label: String,
    #[serde(default = "default_config")]
    pub config: Value,
    #[serde(default)]
    pub state: NodeState,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subgraph: Option<Box<SubgraphBody>>,
    #[serde(default)]
    pub ui: NodeUi,
}

fn default_config() -> Value {
    Value::Object(serde_json::Map::new())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphEdge {
    pub id: String,
    pub kind: EdgeKind,
    pub from: String,
    pub from_port: String,
    pub to: String,
    pub to_port: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowGraph {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub groups: Vec<NodeGroup>,
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    #[serde(default)]
    pub edges: Vec<GraphEdge>,
}

fn default_schema_version() -> u32 {
    WORKFLOW_SCHEMA_VERSION
}

impl WorkflowGraph {
    pub fn from_json_str(raw: &str) -> Result<Self, IrError> {
        if let Some(secret_kind) = looks_like_raw_secret(raw) {
            return Err(IrError::RawSecretDetected(secret_kind));
        }
        Ok(serde_json::from_str(raw)?)
    }

    pub fn to_json_pretty(&self) -> Result<String, IrError> {
        let json = serde_json::to_string_pretty(self)?;
        if let Some(secret_kind) = looks_like_raw_secret(&json) {
            return Err(IrError::RawSecretDetected(secret_kind));
        }
        Ok(json)
    }

    pub fn node(&self, id: &str) -> Option<&GraphNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Computes effective execution state combining the node's own state with any enclosing containers.
    /// `Mute` takes precedence over `Bypass`, which takes precedence over `Normal`.
    pub fn effective_node_state(&self, node: &GraphNode) -> NodeState {
        let mut state = node.state;
        for group in &self.groups {
            if group.contains_node(node) {
                match (state, group.effective_state()) {
                    (_, NodeState::Mute) => state = NodeState::Mute,
                    (NodeState::Normal, NodeState::Bypass) => state = NodeState::Bypass,
                    _ => {}
                }
            }
        }
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn workflow_graph_json_roundtrip_and_container_state_inheritance() {
        let raw = json!({
            "schema_version": 1,
            "id": "demo",
            "name": "Demo",
            "groups": [
                { "id": "g1", "title": "Bypassed Group", "x": 0.0, "y": 0.0, "width": 400.0, "height": 400.0, "bypassed": true }
            ],
            "nodes": [
                { "id": "n1", "kind": "primitive.text", "label": "Inside", "config": {"value": "hi"}, "ui": {"x": 50.0, "y": 50.0} },
                { "id": "n2", "kind": "primitive.text", "label": "Muted inside", "state": "mute", "config": {"value": "no"}, "ui": {"x": 80.0, "y": 80.0} },
                { "id": "n3", "kind": "primitive.text", "label": "Outside", "config": {"value": "ok"}, "ui": {"x": 600.0, "y": 50.0} }
            ],
            "edges": []
        })
        .to_string();

        let graph = WorkflowGraph::from_json_str(&raw).unwrap();
        assert_eq!(graph.effective_node_state(graph.node("n1").unwrap()), NodeState::Bypass);
        assert_eq!(graph.effective_node_state(graph.node("n2").unwrap()), NodeState::Mute);
        assert_eq!(graph.effective_node_state(graph.node("n3").unwrap()), NodeState::Normal);

        let exported = graph.to_json_pretty().unwrap();
        assert!(exported.contains("\"schema_version\": 1"));

        // Raw secret rejected on import
        let leaked = json!({"schema_version": 1, "id": "x", "name": "x", "nodes": [{"id": "n", "kind": "primitive.text", "label": "L", "config": {"value": "sk-ant-api03-1234567890abcdef"}}]}).to_string();
        assert!(matches!(
            WorkflowGraph::from_json_str(&leaked),
            Err(IrError::RawSecretDetected(_))
        ));
    }
}
