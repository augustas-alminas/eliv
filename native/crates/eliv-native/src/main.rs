//! ELIV's experimental native GPUI desktop client.

mod api;
mod assets;
mod rail;
mod store;
mod terminal;
mod theme;

use gpui::{
    App, Bounds, Context, Entity, Focusable, ParentElement, Render, SharedString, Styled,
    Subscription, TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use veil_ui::{
    VeilStyled, palette,
    tokens::{px as space, role},
};

use crate::{
    api::Daemon,
    rail::{Rail, RailEvent},
    store::Store,
    terminal::{Status, TerminalView},
};

struct Args {
    host: String,
    port: u16,
}

impl Args {
    /// `--host`, `--port`; `--config` and `--data-dir` are accepted so the measurement scripts can start this app the
    /// way they start the Tauri one, but the spike never starts a daemon of its own.
    fn parse() -> Self {
        let mut args = Self {
            host: "127.0.0.1".into(),
            port: 7420,
        };
        let mut it = std::env::args().skip(1);
        while let Some(flag) = it.next() {
            match flag.as_str() {
                "--host" => args.host = it.next().unwrap_or(args.host),
                "--port" => args.port = it.next().and_then(|p| p.parse().ok()).unwrap_or(args.port),
                "--config" | "--data-dir" => {
                    it.next();
                }
                _ => {}
            }
        }
        args
    }
}

struct Workbench {
    store: Entity<Store>,
    rail: Entity<Rail>,
    selected: Option<String>,
    /// The selected session's terminal, and the session it shows.
    terminal: Option<(String, Entity<TerminalView>)>,
    _subscriptions: Vec<Subscription>,
}

impl Workbench {
    fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let rail = cx.new(|cx| Rail::new(store.clone(), cx));
        let subscriptions = vec![
            cx.subscribe_in(
                &rail,
                window,
                |this, rail, event: &RailEvent, window, cx| match event {
                    RailEvent::Select(id) => {
                        this.selected = Some(id.clone());
                        rail.update(cx, |rail, cx| rail.set_selected(Some(id.clone()), cx));
                        this.sync_terminal(window, cx);
                        cx.notify();
                    }
                },
            ),
            cx.observe_in(&store, window, |this, _, window, cx| {
                this.sync_terminal(window, cx);
                cx.notify();
            }),
        ];
        Self {
            store,
            rail,
            selected: None,
            terminal: None,
            _subscriptions: subscriptions,
        }
    }

    /// Shows the selected session's terminal while its PTY runs. A terminal that ended stays, with its reason,
    /// until another session is selected or the session runs again.
    fn sync_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let Some(session) = self.selected.as_deref().and_then(|id| store.session(id)) else {
            self.terminal = None;
            return;
        };
        let shown = self.terminal.as_ref().filter(|(id, _)| *id == session.id);
        let ended =
            shown.is_some_and(|(_, view)| matches!(view.read(cx).status(), Status::Ended(_)));
        if shown.is_some() && !(ended && session.pty_alive) {
            return;
        }
        if !session.pty_alive {
            self.terminal = None;
            return;
        }
        let id = session.id.clone();
        let url = store.daemon.pty_url(&id);
        let harness = SharedString::from(session.harness.clone());
        let font = store.terminal_font.clone();
        let view = cx.new(|cx| TerminalView::new(url, harness, font, window, cx));
        window.focus(&view.focus_handle(cx), cx);
        self.terminal = Some((id, view));
    }
}

impl Render for Workbench {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let header = self
            .selected
            .as_deref()
            .and_then(|id| store.session(id))
            .map(|session| {
                let project = store.project_name(&session.project_id).to_string();
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::SPACE_2))
                    .h(px(40.))
                    .px(px(space::SPACE_4))
                    .border_b(px(space::LINE_WIDTH))
                    .border_color(palette::LINE.hsla())
                    .type_role(role::LABEL_SM)
                    .child(div().text_color(palette::INK_3.hsla()).child(project))
                    .child(div().text_color(palette::INK_3.hsla()).child("/"))
                    .child(
                        div()
                            .text_color(palette::INK.hsla())
                            .child(session.title.clone()),
                    )
            });
        let not_running = self
            .selected
            .as_deref()
            .and_then(|id| store.session(id))
            .filter(|_| self.terminal.is_none())
            .map(|_| {
                div()
                    .p(px(space::SPACE_4))
                    .type_role(role::BODY_SM)
                    .text_color(palette::INK_3.hsla())
                    .child("This session isn't running.")
            });
        div()
            .flex()
            .size_full()
            .bg(palette::GROUND.hsla())
            .text_color(palette::INK.hsla())
            .type_role(role::BODY)
            .child(self.rail.clone())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .children(header)
                    .children(self.terminal.as_ref().map(|(_, view)| view.clone()))
                    .children(not_running),
            )
    }
}

fn main() {
    let args = Args::parse();
    gpui_platform::application()
        .with_assets(assets::AppAssets)
        .run(move |cx: &mut App| {
            gpui_tokio::init(cx);
            if let Err(error) = veil_ui::fonts::load(cx) {
                eprintln!("eliv-native: could not load Veil's fonts: {error:#}");
            }
            let store = cx.new(|cx| Store::new(Daemon::new(&args.host, args.port), cx));
            let bounds = Bounds::centered(None, size(px(1360.), px(880.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("ELIV".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| Workbench::new(store, window, cx)),
            )
            .expect("open the main window");
            cx.activate(true);
        });
}
