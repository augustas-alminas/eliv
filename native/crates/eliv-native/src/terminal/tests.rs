//! The terminal without a daemon: the protocol driven frame by frame, and frames drawn headlessly from bytes fed
//! straight into the model.

use std::time::{Duration, Instant};

use alacritty_terminal::{grid::Dimensions, term::TermMode};
use gpui::{Entity, Task, TestAppContext, VisualTestContext};

use super::{
    hold::HOLD,
    model::GridSize,
    protocol::{Control, Effect, NUDGE, SETTLE, parse_control},
    *,
};

fn conn() -> (Conn, Arc<Model>) {
    let model = Arc::new(Model::new());
    (Conn::new(model.clone(), theme::terminal_palette()), model)
}

fn effects(conn: &mut Conn) -> Vec<Effect> {
    conn.take_effects().collect()
}

fn resize(cols: u16, rows: u16) -> Effect {
    Effect::Text(format!(
        r#"{{"type":"resize","cols":{cols},"rows":{rows}}}"#
    ))
}

fn screen_text(model: &Model) -> String {
    let term = model.term.lock();
    let content = term.renderable_content();
    let mut text = String::new();
    let mut row = None;
    for indexed in content.display_iter {
        if row.is_some_and(|row| row != indexed.point.line) {
            text = text.trim_end().to_string();
            text.push('\n');
        }
        row = Some(indexed.point.line);
        text.push(indexed.cell.c);
    }
    text.trim_end().to_string()
}

const START: &str = r#"{"type":"replay_start","cols":100,"rows":30,"truncated":false}"#;
const END: &str = r#"{"type":"replay_end"}"#;

#[test]
fn control_frames_parse() {
    assert_eq!(
        parse_control(r#"{"type":"replay_start","cols":80,"rows":24,"truncated":true}"#),
        Some(Control::ReplayStart {
            cols: 80,
            rows: 24,
            truncated: true
        })
    );
    assert_eq!(parse_control(END), Some(Control::ReplayEnd));
    assert_eq!(
        parse_control(r#"{"type":"closed","reason":"exited"}"#),
        Some(Control::Closed {
            reason: "exited".into()
        })
    );
    assert_eq!(parse_control(r#"{"type":"something_new"}"#), None);
    assert_eq!(parse_control("not json"), None);
}

#[test]
fn a_replay_starts_over_at_the_ptys_size() {
    let (mut conn, model) = conn();
    let now = Instant::now();
    conn.on_binary(b"stale output", now);
    conn.on_text(START, now);
    conn.on_binary(b"snapshot", now);
    conn.on_text(END, now);
    assert_eq!(
        GridSize::of(&*model.term.lock()),
        GridSize {
            cols: 100,
            rows: 30
        }
    );
    assert_eq!(screen_text(&model), "snapshot");
}

#[test]
fn a_replay_reflows_to_the_views_size_and_tells_the_pty() {
    let (mut conn, model) = conn();
    let now = Instant::now();
    conn.on_resize(
        GridSize {
            cols: 120,
            rows: 40,
        },
        now,
    );
    assert!(effects(&mut conn).contains(&resize(120, 40)));
    // Mid-stream, the daemon's snapshot comes at another size.
    conn.on_text(START, now);
    conn.on_binary(b"snapshot", now);
    conn.on_text(END, now);
    assert!(
        effects(&mut conn).contains(&resize(120, 40)),
        "the drift is corrected"
    );
    assert_eq!(
        GridSize::of(&*model.term.lock()),
        GridSize {
            cols: 120,
            rows: 40
        }
    );
    assert_eq!(screen_text(&model), "snapshot");
}

#[test]
fn resizes_settle_and_never_repeat() {
    let (mut conn, model) = conn();
    let t0 = Instant::now();
    conn.on_resize(GridSize { cols: 90, rows: 30 }, t0);
    assert_eq!(
        effects(&mut conn)
            .iter()
            .filter(|e| matches!(e, Effect::Text(_)))
            .count(),
        1
    );
    // A drag: changes inside the settle window wait.
    conn.on_resize(
        GridSize { cols: 95, rows: 30 },
        t0 + Duration::from_millis(10),
    );
    conn.on_resize(
        GridSize { cols: 99, rows: 31 },
        t0 + Duration::from_millis(20),
    );
    assert!(
        !effects(&mut conn)
            .iter()
            .any(|e| matches!(e, Effect::Text(_)))
    );
    assert_eq!(
        conn.deadline(),
        Some(t0 + Duration::from_millis(20) + SETTLE)
    );
    conn.on_timer(t0 + Duration::from_millis(20) + SETTLE);
    assert!(effects(&mut conn).contains(&resize(99, 31)));
    assert_eq!(
        GridSize::of(&*model.term.lock()),
        GridSize { cols: 99, rows: 31 }
    );
    // The same size again sends nothing.
    conn.on_resize(GridSize { cols: 99, rows: 31 }, t0 + Duration::from_secs(1));
    assert!(effects(&mut conn).is_empty());
}

#[test]
fn cursor_position_queries_are_answered_live_but_not_from_history() {
    let (mut conn, _) = conn();
    let now = Instant::now();
    conn.on_text(START, now);
    conn.on_binary(b"\x1b[6n", now);
    conn.on_text(END, now);
    assert!(
        !effects(&mut conn)
            .iter()
            .any(|e| matches!(e, Effect::Binary(_)))
    );
    conn.on_binary(b"ab\x1b[6n", now);
    assert!(effects(&mut conn).contains(&Effect::Binary(b"\x1b[1;3R".to_vec())));
}

#[test]
fn palette_queries_wait_for_a_foreground_or_background_query() {
    let (mut conn, _) = conn();
    let now = Instant::now();
    let answers = |conn: &mut Conn| {
        effects(conn)
            .into_iter()
            .filter(|e| matches!(e, Effect::Binary(_)))
            .count()
    };
    conn.on_binary(b"\x1b]4;1;?\x07", now);
    assert_eq!(
        answers(&mut conn),
        0,
        "ConPTY swallowed OSC 10/11: stay quiet"
    );
    conn.on_binary(b"\x1b]11;?\x07", now);
    assert_eq!(answers(&mut conn), 1);
    conn.on_binary(b"\x1b]4;1;?\x07", now);
    assert_eq!(answers(&mut conn), 1);
}

#[test]
fn closed_ends_the_view() {
    let (mut conn, _) = conn();
    conn.on_text(r#"{"type":"closed","reason":"exited"}"#, Instant::now());
    assert_eq!(effects(&mut conn), vec![Effect::Closed("exited".into())]);
}

#[test]
fn redraws_merge_until_the_ui_draws() {
    let (mut conn, model) = conn();
    let now = Instant::now();
    conn.on_binary(b"one", now);
    conn.on_binary(b"two", now);
    assert_eq!(effects(&mut conn), vec![Effect::Redraw]);
    model.take_dirty();
    conn.on_binary(b"three", now);
    assert_eq!(effects(&mut conn), vec![Effect::Redraw]);
}

#[test]
fn a_bare_clear_holds_until_its_repaint_or_deadline() {
    let (mut conn, model) = conn();
    let now = Instant::now();
    conn.on_binary(b"keep", now);
    model.take_dirty();
    effects(&mut conn);
    conn.on_binary(b"\x1b[2J", now);
    assert!(effects(&mut conn).is_empty(), "nothing drawn yet");
    assert_eq!(screen_text(&model), "keep");
    conn.on_timer(now + HOLD);
    assert_eq!(effects(&mut conn), vec![Effect::Redraw]);
    assert_eq!(screen_text(&model), "");
}

#[test]
fn a_cut_replay_in_the_alternate_screen_asks_for_a_full_repaint() {
    let (mut conn, model) = conn();
    let now = Instant::now();
    conn.on_resize(
        GridSize {
            cols: 100,
            rows: 30,
        },
        now,
    );
    conn.on_timer(now + SETTLE);
    effects(&mut conn);
    conn.on_text(
        r#"{"type":"replay_start","cols":100,"rows":30,"truncated":true}"#,
        now,
    );
    conn.on_binary(b"\x1b[?1049hpartial", now);
    conn.on_text(END, now);
    assert!(model.term.lock().mode().contains(TermMode::ALT_SCREEN));
    assert!(effects(&mut conn).contains(&resize(100, 29)));
    conn.on_timer(now + NUDGE);
    assert!(effects(&mut conn).contains(&resize(100, 30)));
}

fn font() -> TerminalFont {
    TerminalFont {
        family: "Cascadia Mono".into(),
        size: 14.,
        line_height: 1.,
    }
}

fn open<'a>(
    harness: &str,
    cx: &'a mut TestAppContext,
) -> (
    Entity<TerminalView>,
    Conn,
    mpsc::UnboundedReceiver<Outbound>,
    &'a mut VisualTestContext,
) {
    let model = Arc::new(Model::new());
    let conn = Conn::new(model.clone(), theme::terminal_palette());
    let (outbound, outbound_rx) = mpsc::unbounded();
    let harness = SharedString::from(harness.to_string());
    let (view, cx) = cx.add_window_view(|window, cx| {
        TerminalView::build(
            model,
            outbound,
            Task::ready(()),
            harness,
            font(),
            window,
            cx,
        )
    });
    (view, conn, outbound_rx, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// Everything a cell can be: colours of every kind, attributes, wide and combining characters, box drawing.
const TORTURE: &str = concat!(
    "\x1b[1mbold\x1b[0m \x1b[3mitalic\x1b[0m \x1b[4munder\x1b[0m \x1b[4:3mcurl\x1b[0m \x1b[9mstrike\x1b[0m\r\n",
    "\x1b[31mred \x1b[38;5;208m208 \x1b[38;2;10;200;30mtrue \x1b[2mdim \x1b[7minverse\x1b[8mhidden\x1b[0m\r\n",
    "\x1b[44m  blue ground  \x1b[0m 漢字 ✅ e\u{301} 👩‍💻\r\n",
    "╭──────╮\r\n│ box  │\r\n╰──────╯\r\n",
);

#[gpui::test]
fn bytes_fed_in_draw_without_panics(cx: &mut TestAppContext) {
    let (view, mut conn, mut outbound, cx) = open("claude", cx);
    let now = Instant::now();
    conn.on_binary(TORTURE.as_bytes(), now);
    draw(cx);
    let Ok(Outbound::Resize(size)) = outbound.try_recv() else {
        panic!("the first frame asks for its size");
    };
    conn.on_resize(size, now);
    conn.on_binary(TORTURE.as_bytes(), now);
    draw(cx);
    // Every cursor shape, the alternate screen, and history scrolled into view.
    for shape in ["\x1b[1 q", "\x1b[3 q", "\x1b[5 q", "\x1b[?25l"] {
        conn.on_binary(shape.as_bytes(), now);
        draw(cx);
    }
    conn.on_binary(b"\x1b[?25h\x1b[?1049h\x1b[2;5Hin the alternate screen", now);
    draw(cx);
    conn.on_binary(b"\x1b[?1049l", now);
    for line in 0..200 {
        conn.on_binary(format!("line {line}\r\n").as_bytes(), now);
    }
    view.update(cx, |view, _| {
        view.model.term.lock().scroll_display(Scroll::Delta(50));
    });
    draw(cx);
}

#[gpui::test]
fn a_tiny_terminal_draws(cx: &mut TestAppContext) {
    let (view, mut conn, _outbound, cx) = open("shell", cx);
    conn.on_resize(GridSize { cols: 2, rows: 1 }, Instant::now());
    conn.on_binary(TORTURE.as_bytes(), Instant::now());
    draw(cx);
    view.update(cx, |view, _| {
        assert_eq!(view.model.term.lock().columns(), 2);
    });
}

#[gpui::test]
fn an_ime_composition_draws_at_the_cursor(cx: &mut TestAppContext) {
    let (view, _conn, _outbound, cx) = open("claude", cx);
    view.update(cx, |view, cx| {
        view.marked = Some("にほん".into());
        cx.notify();
    });
    draw(cx);
}

/// End to end through a real daemon's socket, with no window: start an `echo` session on the test daemon
/// (`native/perf/env.ps1 live -Kind echo`), then
/// `ELIV_NATIVE_PTY=ws://127.0.0.1:7499/ws/pty/<id> cargo test live_session -- --ignored`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs a daemon with a live echo session"]
async fn a_live_session_echoes_through_the_socket() {
    let url = std::env::var("ELIV_NATIVE_PTY").expect("ELIV_NATIVE_PTY names the session's socket");
    let model = Arc::new(Model::new());
    let (outbound, outbound_rx) = mpsc::unbounded();
    let (notices, mut notice_rx) = mpsc::unbounded();
    let conn = Conn::new(model.clone(), theme::terminal_palette());
    let socket = tokio::spawn(pty::run(url, conn, outbound_rx, notices));
    let size = GridSize {
        cols: 100,
        rows: 30,
    };
    outbound.unbounded_send(Outbound::Resize(size)).unwrap();
    outbound
        .unbounded_send(Outbound::Input(b"native".to_vec()))
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !screen_text(&model).contains("native") {
        match tokio::time::timeout_at(deadline, notice_rx.next()).await {
            Ok(Some(Notice::Redraw)) => model.take_dirty(),
            Ok(Some(Notice::Ended(reason))) => panic!("the terminal ended: {reason}"),
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => panic!("no echo; the screen reads {:?}", screen_text(&model)),
        }
    }
    assert_eq!(GridSize::of(&*model.term.lock()), size);
    drop(outbound);
    socket.await.unwrap();
}
