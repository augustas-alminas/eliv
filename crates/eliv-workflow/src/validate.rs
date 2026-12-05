//! Structural, type-compatibility, policy-static, secret-hygiene, and acyclicity validation
//! for [`WorkflowGraph`] (recursing into inline `workflow.subgraph` bodies).

use crate::catalog::{DynamicPortsKind, InputMode, NodeRegistry};
use crate::ir::{EdgeKind, GraphEdge, GraphNode, NodeGroup, SubgraphBody, WORKFLOW_SCHEMA_VERSION, WorkflowGraph};
use crate::types::{TYPE_FLOW, TYPE_JSON, TYPE_SKILL, TYPE_TOOL, TypeRegistry};
use eliv_core::workflows::looks_like_raw_secret;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationIssue {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_id: Option<String>,
    pub message: String,
}

impl ValidationIssue {
    fn new(
        code: impl Into<String>,
        node_id: Option<String>,
        edge_id: Option<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            node_id,
            edge_id,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone)]
struct ResolvedInputPort {
    type_id: String,
    mode: InputMode,
    multi: bool,
}

#[derive(Debug, Clone)]
struct ResolvedOutputPort {
    type_id: String,
    /// Agent exit ports act as both a `flow` control port and a structured `json` data output.
    also_flow: bool,
}

/// Validates a [`WorkflowGraph`] against the open [`TypeRegistry`] and [`NodeRegistry`].
pub fn validate_graph(
    graph: &WorkflowGraph,
    types: &TypeRegistry,
    nodes: &NodeRegistry,
) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();
    if graph.schema_version != WORKFLOW_SCHEMA_VERSION {
        issues.push(ValidationIssue::new(
            "unsupported_schema_version",
            None,
            None,
            format!(
                "Unsupported schema_version {} (expected {WORKFLOW_SCHEMA_VERSION})",
                graph.schema_version
            ),
        ));
    }
    validate_layer(
        &graph.groups,
        &graph.nodes,
        &graph.edges,
        None,
        types,
        nodes,
        &mut issues,
    );
    issues
}

fn validate_layer(
    groups: &[NodeGroup],
    layer_nodes: &[GraphNode],
    edges: &[GraphEdge],
    enclosing_subgraph: Option<&SubgraphBody>,
    types: &TypeRegistry,
    registry: &NodeRegistry,
    issues: &mut Vec<ValidationIssue>,
) {
    let mut group_ids = BTreeSet::new();
    for g in groups {
        if !group_ids.insert(g.id.as_str()) {
            issues.push(ValidationIssue::new(
                "duplicate_group_id",
                None,
                None,
                format!("Duplicate container id '{}'", g.id),
            ));
        }
    }

    let mut node_map: BTreeMap<&str, &GraphNode> = BTreeMap::new();
    let mut resolved_inputs: BTreeMap<&str, BTreeMap<String, ResolvedInputPort>> = BTreeMap::new();
    let mut resolved_outputs: BTreeMap<&str, BTreeMap<String, ResolvedOutputPort>> = BTreeMap::new();

    for node in layer_nodes {
        if node_map.insert(node.id.as_str(), node).is_some() {
            issues.push(ValidationIssue::new(
                "duplicate_node_id",
                Some(node.id.clone()),
                None,
                format!("Duplicate node id '{}'", node.id),
            ));
            continue;
        }
        if let Ok(cfg_str) = serde_json::to_string(&node.config)
            && let Some(secret_kind) = looks_like_raw_secret(&cfg_str)
        {
            issues.push(ValidationIssue::new(
                "raw_secret_detected",
                Some(node.id.clone()),
                None,
                format!(
                    "Node '{}' config appears to contain a raw {secret_kind}; use '{{{{secret.NAME}}}}'",
                    node.id
                ),
            ));
        }
        let Some(desc) = registry.get(&node.kind) else {
            issues.push(ValidationIssue::new(
                "unknown_node_kind",
                Some(node.id.clone()),
                None,
                format!("Unknown node kind '{}'", node.kind),
            ));
            continue;
        };

        let mut ins = BTreeMap::new();
        for inp in &desc.inputs {
            ins.insert(
                inp.id.clone(),
                ResolvedInputPort {
                    type_id: inp.type_id.clone(),
                    mode: inp.mode,
                    multi: inp.multi,
                },
            );
        }
        let mut outs = BTreeMap::new();
        for outp in &desc.outputs {
            outs.insert(
                outp.id.clone(),
                ResolvedOutputPort {
                    type_id: outp.type_id.clone(),
                    also_flow: false,
                },
            );
        }

        // Dynamic ports
        match desc.dynamic_outputs {
            DynamicPortsKind::None => {}
            DynamicPortsKind::RouterBranches => {
                if let Some(branches) = node.config.get("branches").and_then(|v| v.as_array()) {
                    for br in branches {
                        if let Some(port) = br.get("port").and_then(|v| v.as_str())
                            && !port.trim().is_empty()
                        {
                            outs.insert(
                                port.to_string(),
                                ResolvedOutputPort {
                                    type_id: TYPE_FLOW.to_string(),
                                    also_flow: false,
                                },
                            );
                        }
                    }
                }
                if let Some(def) = node.config.get("default_port").and_then(|v| v.as_str())
                    && !def.trim().is_empty()
                {
                    outs.insert(
                        def.to_string(),
                        ResolvedOutputPort {
                            type_id: TYPE_FLOW.to_string(),
                            also_flow: false,
                        },
                    );
                }
            }
            DynamicPortsKind::AgentExitPorts => {
                if let Some(ports) = node.config.get("outputs").and_then(|v| v.as_array()) {
                    for p in ports {
                        if let Some(port) = p.get("port").and_then(|v| v.as_str())
                            && !port.trim().is_empty()
                        {
                            outs.insert(
                                port.to_string(),
                                ResolvedOutputPort {
                                    type_id: TYPE_JSON.to_string(),
                                    also_flow: true,
                                },
                            );
                        }
                    }
                }
            }
            DynamicPortsKind::SubgraphBoundary => {
                if node.kind == "workflow.subgraph" {
                    if let Some(body) = node.subgraph.as_deref() {
                        for p in &body.inputs {
                            ins.insert(
                                p.id.clone(),
                                ResolvedInputPort {
                                    type_id: p.type_id.clone(),
                                    mode: InputMode::WireOnly,
                                    multi: p.type_id == TYPE_FLOW,
                                },
                            );
                        }
                        for p in &body.outputs {
                            outs.insert(
                                p.id.clone(),
                                ResolvedOutputPort {
                                    type_id: p.type_id.clone(),
                                    also_flow: false,
                                },
                            );
                        }
                        validate_layer(
                            &body.groups,
                            &body.nodes,
                            &body.edges,
                            Some(body),
                            types,
                            registry,
                            issues,
                        );
                    } else {
                        issues.push(ValidationIssue::new(
                            "missing_subgraph_body",
                            Some(node.id.clone()),
                            None,
                            format!("Subgraph node '{}' has no embedded subgraph body", node.id),
                        ));
                    }
                } else if node.kind == "logic.for_each" {
                    if let Some(body) = node.subgraph.as_deref() {
                        validate_layer(
                            &body.groups,
                            &body.nodes,
                            &body.edges,
                            Some(body),
                            types,
                            registry,
                            issues,
                        );
                    }
                } else if node.kind == "subgraph.input" {
                    if let Some(body) = enclosing_subgraph {
                        for p in &body.inputs {
                            outs.insert(
                                p.id.clone(),
                                ResolvedOutputPort {
                                    type_id: p.type_id.clone(),
                                    also_flow: false,
                                },
                            );
                        }
                    }
                } else if node.kind == "subgraph.output"
                    && let Some(body) = enclosing_subgraph
                {
                    for p in &body.outputs {
                        ins.insert(
                            p.id.clone(),
                            ResolvedInputPort {
                                type_id: p.type_id.clone(),
                                mode: InputMode::WireOnly,
                                multi: p.type_id == TYPE_FLOW,
                            },
                        );
                    }
                }
            }
        }

        resolved_inputs.insert(node.id.as_str(), ins);
        resolved_outputs.insert(node.id.as_str(), outs);
    }

    // Edge validation + degree map for cycle check
    let mut edge_ids = BTreeSet::new();
    let mut incoming_per_port: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut in_degree: BTreeMap<&str, usize> =
        node_map.keys().map(|id| (*id, 0usize)).collect();

    for edge in edges {
        if !edge_ids.insert(edge.id.as_str()) {
            issues.push(ValidationIssue::new(
                "duplicate_edge_id",
                None,
                Some(edge.id.clone()),
                format!("Duplicate edge id '{}'", edge.id),
            ));
        }
        if edge.from == edge.to {
            issues.push(ValidationIssue::new(
                "self_loop",
                Some(edge.from.clone()),
                Some(edge.id.clone()),
                format!("Edge '{}' connects node '{}' to itself", edge.id, edge.from),
            ));
            continue;
        }
        if !node_map.contains_key(edge.from.as_str()) {
            issues.push(ValidationIssue::new(
                "missing_source_node",
                None,
                Some(edge.id.clone()),
                format!("Edge '{}' references unknown source node '{}'", edge.id, edge.from),
            ));
            continue;
        }
        if !node_map.contains_key(edge.to.as_str()) {
            issues.push(ValidationIssue::new(
                "missing_target_node",
                None,
                Some(edge.id.clone()),
                format!("Edge '{}' references unknown target node '{}'", edge.id, edge.to),
            ));
            continue;
        }

        adj.entry(edge.from.as_str()).or_default().push(edge.to.as_str());
        *in_degree.entry(edge.to.as_str()).or_default() += 1;

        let Some(from_ports) = resolved_outputs.get(edge.from.as_str()) else {
            continue;
        };
        let Some(to_ports) = resolved_inputs.get(edge.to.as_str()) else {
            continue;
        };
        let Some(from_port) = from_ports.get(&edge.from_port) else {
            issues.push(ValidationIssue::new(
                "unknown_source_port",
                Some(edge.from.clone()),
                Some(edge.id.clone()),
                format!(
                    "Node '{}' has no output port '{}'",
                    edge.from, edge.from_port
                ),
            ));
            continue;
        };
        let Some(to_port) = to_ports.get(&edge.to_port) else {
            issues.push(ValidationIssue::new(
                "unknown_target_port",
                Some(edge.to.clone()),
                Some(edge.id.clone()),
                format!("Node '{}' has no input port '{}'", edge.to, edge.to_port),
            ));
            continue;
        };

        // Security invariant: policy_static controls are strictly non-wirable!
        if to_port.mode == InputMode::PolicyStatic {
            issues.push(ValidationIssue::new(
                "policy_static_wired",
                Some(edge.to.clone()),
                Some(edge.id.clone()),
                format!(
                    "Input '{}.{}' is a policy_static control and cannot be driven by a wire",
                    edge.to, edge.to_port
                ),
            ));
            continue;
        }

        let effective_from_type = if edge.kind == EdgeKind::Flow && from_port.also_flow {
            TYPE_FLOW
        } else {
            from_port.type_id.as_str()
        };

        // Edge kind alignment
        let expected_kind = match effective_from_type {
            TYPE_FLOW => EdgeKind::Flow,
            TYPE_TOOL => EdgeKind::Tool,
            TYPE_SKILL => EdgeKind::Skill,
            _ => EdgeKind::Data,
        };
        if edge.kind != expected_kind {
            issues.push(ValidationIssue::new(
                "edge_kind_mismatch",
                Some(edge.to.clone()),
                Some(edge.id.clone()),
                format!(
                    "Edge '{}' has kind {:?} but source port '{}.{}' is type '{}'",
                    edge.id, edge.kind, edge.from, edge.from_port, effective_from_type
                ),
            ));
        }

        if !types.can_connect(effective_from_type, &to_port.type_id) {
            issues.push(ValidationIssue::new(
                "type_mismatch",
                Some(edge.to.clone()),
                Some(edge.id.clone()),
                format!(
                    "Cannot connect '{}.{}' ({}) to '{}.{}' ({})",
                    edge.from,
                    edge.from_port,
                    effective_from_type,
                    edge.to,
                    edge.to_port,
                    to_port.type_id
                ),
            ));
        }

        let count = incoming_per_port
            .entry((edge.to.as_str(), edge.to_port.as_str()))
            .or_default();
        *count += 1;
        if *count > 1 && !to_port.multi {
            issues.push(ValidationIssue::new(
                "multiple_inputs",
                Some(edge.to.clone()),
                Some(edge.id.clone()),
                format!(
                    "Input '{}.{}' accepts at most one incoming wire",
                    edge.to, edge.to_port
                ),
            ));
        }
    }

    // Kahn's topological sort for acyclicity check
    let mut queue: VecDeque<&str> = in_degree
        .iter()
        .filter(|&(_, &deg)| deg == 0)
        .map(|(&id, _)| id)
        .collect();
    let mut visited = 0usize;
    while let Some(curr) = queue.pop_front() {
        visited += 1;
        if let Some(nexts) = adj.get(curr) {
            for &nxt in nexts {
                if let Some(deg) = in_degree.get_mut(nxt) {
                    *deg -= 1;
                    if *deg == 0 {
                        queue.push_back(nxt);
                    }
                }
            }
        }
    }
    if visited < node_map.len() {
        let cycle_nodes: Vec<String> = in_degree
            .into_iter()
            .filter(|&(_, deg)| deg > 0)
            .map(|(id, _)| id.to_string())
            .collect();
        issues.push(ValidationIssue::new(
            "cycle_detected",
            cycle_nodes.first().cloned(),
            None,
            format!("Workflow graph contains a cycle involving: {}", cycle_nodes.join(", ")),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{NodeState, NodeUi, SubgraphPort};
    use serde_json::json;

    fn node(id: &str, kind: &str, config: serde_json::Value) -> GraphNode {
        GraphNode {
            id: id.to_string(),
            kind: kind.to_string(),
            label: id.to_string(),
            config,
            state: NodeState::Normal,
            pinned: false,
            collapsed: false,
            color: None,
            subgraph: None,
            ui: NodeUi::default(),
        }
    }

    #[test]
    fn validator_accepts_pr_review_dag_and_enforces_policy_static_and_cycles() {
        let types = TypeRegistry::with_builtins();
        let nodes = NodeRegistry::with_builtins();

        let valid = WorkflowGraph {
            schema_version: 1,
            id: "pr-review".to_string(),
            name: "PR Review".to_string(),
            description: String::new(),
            groups: vec![],
            nodes: vec![
                node("trig", "trigger.github_pr", json!({})),
                node(
                    "router",
                    "logic.router",
                    json!({
                        "branches": [{"port": "code", "expr": "true"}],
                        "default_port": "ignored"
                    }),
                ),
                node("tool_ws", "tool.builtin", json!({"tool": "fs.workspace"})),
                node("skill_1", "skill.card", json!({"body": "Check tests"})),
                node(
                    "agent_1",
                    "agent",
                    json!({"outputs": [{"port": "lgtm"}, {"port": "needs_changes"}]}),
                ),
                node("act_lgtm", "action.github_pr", json!({"operation": "approve"})),
            ],
            edges: vec![
                GraphEdge { id: "e1".into(), kind: EdgeKind::Flow, from: "trig".into(), from_port: "out".into(), to: "router".into(), to_port: "in".into() },
                GraphEdge { id: "e2".into(), kind: EdgeKind::Flow, from: "router".into(), from_port: "code".into(), to: "agent_1".into(), to_port: "entry".into() },
                GraphEdge { id: "e3".into(), kind: EdgeKind::Tool, from: "tool_ws".into(), from_port: "tool".into(), to: "agent_1".into(), to_port: "tools".into() },
                GraphEdge { id: "e4".into(), kind: EdgeKind::Skill, from: "skill_1".into(), from_port: "skill".into(), to: "agent_1".into(), to_port: "skills".into() },
                GraphEdge { id: "e5".into(), kind: EdgeKind::Flow, from: "agent_1".into(), from_port: "lgtm".into(), to: "act_lgtm".into(), to_port: "in".into() },
            ],
        };
        assert_eq!(validate_graph(&valid, &types, &nodes), Vec::new());

        // Attempting to wire a bool primitive into `require_approval` MUST fail with `policy_static_wired`!
        let mut wired_policy = valid.clone();
        wired_policy.nodes.push(node("p_false", "primitive.bool", json!({"value": false})));
        wired_policy.edges.push(GraphEdge {
            id: "e_bad".into(),
            kind: EdgeKind::Data,
            from: "p_false".into(),
            from_port: "value".into(),
            to: "act_lgtm".into(),
            to_port: "require_approval".into(),
        });
        let issues = validate_graph(&wired_policy, &types, &nodes);
        assert!(issues.iter().any(|i| i.code == "policy_static_wired"));

        // Adding a cycle MUST fail with `cycle_detected`!
        let mut cyclic = valid.clone();
        cyclic.edges.push(GraphEdge {
            id: "e_cyc".into(),
            kind: EdgeKind::Flow,
            from: "act_lgtm".into(),
            from_port: "out".into(),
            to: "router".into(),
            to_port: "in".into(),
        });
        let cyc_issues = validate_graph(&cyclic, &types, &nodes);
        assert!(cyc_issues.iter().any(|i| i.code == "cycle_detected"));
    }

    #[test]
    fn validator_validates_inline_subgraphs_recursively() {
        let types = TypeRegistry::with_builtins();
        let nodes = NodeRegistry::with_builtins();

        let sub = SubgraphBody {
            inputs: vec![
                SubgraphPort { id: "in".into(), label: "In".into(), type_id: "flow".into() },
                SubgraphPort { id: "msg".into(), label: "Msg".into(), type_id: "text".into() },
            ],
            outputs: vec![SubgraphPort { id: "out".into(), label: "Out".into(), type_id: "flow".into() }],
            groups: vec![],
            nodes: vec![
                node("sub_in", "subgraph.input", json!({})),
                node("notify", "notify.eliv", json!({})),
                node("sub_out", "subgraph.output", json!({})),
            ],
            edges: vec![
                GraphEdge { id: "s1".into(), kind: EdgeKind::Flow, from: "sub_in".into(), from_port: "in".into(), to: "notify".into(), to_port: "in".into() },
                GraphEdge { id: "s2".into(), kind: EdgeKind::Data, from: "sub_in".into(), from_port: "msg".into(), to: "notify".into(), to_port: "message".into() },
                GraphEdge { id: "s3".into(), kind: EdgeKind::Flow, from: "notify".into(), from_port: "out".into(), to: "sub_out".into(), to_port: "out".into() },
            ],
        };
        let mut sub_node = node("sg1", "workflow.subgraph", json!({}));
        sub_node.subgraph = Some(Box::new(sub));

        let g = WorkflowGraph {
            schema_version: 1,
            id: "with-sub".into(),
            name: "With Subgraph".into(),
            description: String::new(),
            groups: vec![],
            nodes: vec![
                node("t", "trigger.action", json!({})),
                sub_node,
            ],
            edges: vec![
                GraphEdge { id: "e1".into(), kind: EdgeKind::Flow, from: "t".into(), from_port: "out".into(), to: "sg1".into(), to_port: "in".into() },
                GraphEdge { id: "e2".into(), kind: EdgeKind::Data, from: "t".into(), from_port: "notes".into(), to: "sg1".into(), to_port: "msg".into() },
            ],
        };
        assert_eq!(validate_graph(&g, &types, &nodes), Vec::new());
    }
}
