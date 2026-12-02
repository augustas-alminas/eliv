//! Native OS file drag-and-drop bridge for the desktop shell.
//!
//! Forwards Tauri v2's `WindowEvent::DragDrop` events (real local file paths and physical
//! coordinates) as `eliv:file-drop` `CustomEvent`s strictly when the main webview is on the
//! active local daemon origin.

use serde::Serialize;
use std::path::PathBuf;
use tauri::{DragDropEvent, PhysicalPosition, WebviewWindow};

const FILE_DROP_EVENT: &str = "eliv:file-drop";

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum FileDropPayload {
    Enter {
        paths: Vec<String>,
        x: f64,
        y: f64,
        #[serde(rename = "scaleFactor")]
        scale_factor: f64,
    },
    Over {
        x: f64,
        y: f64,
        #[serde(rename = "scaleFactor")]
        scale_factor: f64,
    },
    Drop {
        paths: Vec<String>,
        x: f64,
        y: f64,
        #[serde(rename = "scaleFactor")]
        scale_factor: f64,
    },
    Leave,
}

#[derive(Default)]
pub(crate) struct DragDropTracker {
    active: bool,
    last_position: Option<(i64, i64)>,
}

impl DragDropTracker {
    pub(crate) fn on_event(
        &mut self,
        event: &DragDropEvent,
        scale_factor: f64,
    ) -> Option<FileDropPayload> {
        let scale_factor = sanitize_scale_factor(scale_factor);
        match event {
            DragDropEvent::Enter { paths, position } => {
                let paths = paths_to_strings(paths);
                if paths.is_empty() {
                    self.active = false;
                    self.last_position = None;
                    return None;
                }
                self.active = true;
                self.last_position = Some(round_position(*position));
                Some(FileDropPayload::Enter {
                    paths,
                    x: position.x,
                    y: position.y,
                    scale_factor,
                })
            }
            DragDropEvent::Over { position } => {
                if !self.active {
                    return None;
                }
                let rounded = round_position(*position);
                if self.last_position == Some(rounded) {
                    return None;
                }
                self.last_position = Some(rounded);
                Some(FileDropPayload::Over {
                    x: position.x,
                    y: position.y,
                    scale_factor,
                })
            }
            DragDropEvent::Drop { paths, position } => {
                let was_active = std::mem::replace(&mut self.active, false);
                self.last_position = None;
                let paths = paths_to_strings(paths);
                if paths.is_empty() {
                    return was_active.then_some(FileDropPayload::Leave);
                }
                Some(FileDropPayload::Drop {
                    paths,
                    x: position.x,
                    y: position.y,
                    scale_factor,
                })
            }
            DragDropEvent::Leave => {
                let was_active = std::mem::replace(&mut self.active, false);
                self.last_position = None;
                was_active.then_some(FileDropPayload::Leave)
            }
            _ => None,
        }
    }
}

pub(crate) fn handle_drag_drop(
    window: &WebviewWindow,
    daemon_origin: &str,
    event: &DragDropEvent,
    tracker: &mut DragDropTracker,
) {
    let scale_factor = window.scale_factor().unwrap_or(1.0);
    let Some(payload) = tracker.on_event(event, scale_factor) else {
        return;
    };
    let window_origin = window.url().ok().map(|u| u.origin().ascii_serialization());
    if !is_daemon_origin(window_origin.as_deref(), daemon_origin) {
        return;
    }
    if let Some(script) = dispatch_script(&payload) {
        let _ = window.eval(&script);
    }
}

fn is_daemon_origin(window_origin: Option<&str>, daemon_origin: &str) -> bool {
    matches!(window_origin, Some(origin) if origin.eq_ignore_ascii_case(daemon_origin))
}

fn sanitize_scale_factor(scale_factor: f64) -> f64 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

fn round_position(pos: PhysicalPosition<f64>) -> (i64, i64) {
    (pos.x.round() as i64, pos.y.round() as i64)
}

fn paths_to_strings(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .filter(|path| !path.is_empty())
        .collect()
}

fn dispatch_script(payload: &FileDropPayload) -> Option<String> {
    let json = serde_json::to_string(payload).ok()?;
    Some(format!(
        "window.dispatchEvent(new CustomEvent('{FILE_DROP_EVENT}', {{ detail: {json} }}));"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(x: f64, y: f64) -> PhysicalPosition<f64> {
        PhysicalPosition::new(x, y)
    }

    #[test]
    fn tracker_emits_lifecycle_and_deduplicates_stationary_over() {
        let mut tracker = DragDropTracker::default();
        let enter = DragDropEvent::Enter {
            paths: vec![PathBuf::from(r"C:\Users\me\shot.png")],
            position: pos(120.4, 240.2),
        };
        assert_eq!(
            tracker.on_event(&enter, 1.5),
            Some(FileDropPayload::Enter {
                paths: vec![r"C:\Users\me\shot.png".to_string()],
                x: 120.4,
                y: 240.2,
                scale_factor: 1.5,
            })
        );

        // Same rounded pixel is deduplicated.
        assert_eq!(
            tracker.on_event(&DragDropEvent::Over { position: pos(120.1, 240.4) }, 1.5),
            None
        );

        // Moved pixel emits an Over payload.
        assert_eq!(
            tracker.on_event(&DragDropEvent::Over { position: pos(150.0, 260.0) }, 1.5),
            Some(FileDropPayload::Over {
                x: 150.0,
                y: 260.0,
                scale_factor: 1.5,
            })
        );

        // Drop emits paths and resets active state.
        let drop = DragDropEvent::Drop {
            paths: vec![PathBuf::from(r"C:\Users\me\shot.png")],
            position: pos(150.0, 260.0),
        };
        assert_eq!(
            tracker.on_event(&drop, 1.5),
            Some(FileDropPayload::Drop {
                paths: vec![r"C:\Users\me\shot.png".to_string()],
                x: 150.0,
                y: 260.0,
                scale_factor: 1.5,
            })
        );

        // Subsequent Leave or Over after Drop is ignored.
        assert_eq!(tracker.on_event(&DragDropEvent::Leave, 1.5), None);
        assert_eq!(
            tracker.on_event(&DragDropEvent::Over { position: pos(10.0, 10.0) }, 1.5),
            None
        );
    }

    #[test]
    fn tracker_ignores_non_file_drags_and_recovers_from_empty_drop() {
        let mut tracker = DragDropTracker::default();
        let empty_enter = DragDropEvent::Enter {
            paths: vec![],
            position: pos(10.0, 20.0),
        };
        assert_eq!(tracker.on_event(&empty_enter, 1.0), None);
        assert_eq!(
            tracker.on_event(&DragDropEvent::Over { position: pos(30.0, 40.0) }, 1.0),
            None
        );
        assert_eq!(tracker.on_event(&DragDropEvent::Leave, 1.0), None);

        // If an active drag ends with an empty Drop payload, emit Leave so UI clears hover state.
        let valid_enter = DragDropEvent::Enter {
            paths: vec![PathBuf::from("/tmp/a.png")],
            position: pos(10.0, 20.0),
        };
        assert!(tracker.on_event(&valid_enter, 1.0).is_some());
        let empty_drop = DragDropEvent::Drop {
            paths: vec![],
            position: pos(15.0, 25.0),
        };
        assert_eq!(tracker.on_event(&empty_drop, 1.0), Some(FileDropPayload::Leave));
    }

    #[test]
    fn tracker_emits_leave_only_when_active() {
        let mut tracker = DragDropTracker::default();
        assert_eq!(tracker.on_event(&DragDropEvent::Leave, 1.0), None);
        let enter = DragDropEvent::Enter {
            paths: vec![PathBuf::from("/tmp/a.png")],
            position: pos(5.0, 5.0),
        };
        assert!(tracker.on_event(&enter, 0.0).is_some());
        assert_eq!(tracker.on_event(&DragDropEvent::Leave, 1.0), Some(FileDropPayload::Leave));
        assert_eq!(tracker.on_event(&DragDropEvent::Leave, 1.0), None);
    }

    #[test]
    fn origin_gate_and_script_serialization_are_strict() {
        assert!(is_daemon_origin(
            Some("http://127.0.0.1:7420"),
            "http://127.0.0.1:7420"
        ));
        assert!(is_daemon_origin(
            Some("HTTP://127.0.0.1:7420"),
            "http://127.0.0.1:7420"
        ));
        assert!(!is_daemon_origin(
            Some("http://tauri.localhost"),
            "http://127.0.0.1:7420"
        ));
        assert!(!is_daemon_origin(None, "http://127.0.0.1:7420"));

        let payload = FileDropPayload::Drop {
            paths: vec![r#"C:\My Files\shot "1".png"#.to_string()],
            x: 300.0,
            y: 400.0,
            scale_factor: 1.25,
        };
        let script = dispatch_script(&payload).expect("serialize script");
        assert!(script.starts_with("window.dispatchEvent(new CustomEvent('eliv:file-drop', { detail: "));
        assert!(script.contains("\"kind\":\"drop\""));
        assert!(script.contains("\"scaleFactor\":1.25"));
    }
}
