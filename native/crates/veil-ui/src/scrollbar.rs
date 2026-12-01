//! An overlay scrollbar for GPUI's virtualized `list`: shown while the pointer is over the list or the thumb is being
//! dragged, drawn in the list's right gutter so it never covers content. The thumb is `--vl-line-strong` on a clear
//! track, as the web's `scrollbar-color` sets it, and takes `--vl-line-control` while hovered or dragged.

use std::{cell::Cell, rc::Rc};

use gpui::{
    Bounds, CursorStyle, DispatchPhase, Hitbox, HitboxBehavior, IntoElement, ListState,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Styled,
    canvas, div, point, px, size,
};

use crate::{palette, tokens};

/// Width of the gutter the scrollbar lives in; the list keeps this much padding on its right.
pub const GUTTER: f32 = tokens::px::SPACE_2;
const THUMB_WIDTH: f32 = 6.0;
const THUMB_MIN: f32 = 24.0;

/// A list's scrollbar. Keep one per list (it remembers where a drag took hold of the thumb) and render it inside the
/// list's container, which must be `relative()`.
#[derive(Clone)]
pub struct ListScrollbar {
    list: ListState,
    grab: Rc<Cell<Option<Pixels>>>,
}

#[derive(Clone, Copy)]
struct Geometry {
    track: Bounds<Pixels>,
    thumb: Bounds<Pixels>,
    max_offset: Pixels,
}

impl Geometry {
    fn travel(&self) -> Pixels {
        (self.track.size.height - self.thumb.size.height).max(px(0.))
    }
}

impl ListScrollbar {
    pub fn new(list: ListState) -> Self {
        Self {
            list,
            grab: Rc::new(Cell::new(None)),
        }
    }

    fn geometry(list: &ListState, track: Bounds<Pixels>) -> Option<Geometry> {
        let viewport = list.viewport_bounds().size.height;
        let max_offset = list.max_offset_for_scrollbar().y;
        if viewport <= px(0.) || max_offset <= px(0.) {
            return None;
        }
        let offset = (-list.scroll_px_offset_for_scrollbar().y).clamp(px(0.), max_offset);
        let height = (track.size.height * (viewport / (viewport + max_offset)))
            .max(px(THUMB_MIN))
            .min(track.size.height);
        let travel = (track.size.height - height).max(px(0.));
        let top = track.origin.y + travel * (offset / max_offset);
        let left = track.origin.x + track.size.width - px(THUMB_WIDTH) - px(1.);
        Some(Geometry {
            track,
            thumb: Bounds::new(point(left, top), size(px(THUMB_WIDTH), height)),
            max_offset,
        })
    }

    /// The scrollbar element, drawn only while `visible` (the pointer is over the list) or while dragging.
    pub fn render(&self, visible: bool) -> impl IntoElement {
        let list = self.list.clone();
        let grab = self.grab.clone();
        div()
            .absolute()
            .top_0()
            .right_0()
            .bottom_0()
            .w(px(GUTTER))
            .child(
                canvas(
                    {
                        let list = list.clone();
                        move |bounds, window, _cx| {
                            let shown = visible || list.is_scrollbar_dragging();
                            let geometry = Self::geometry(&list, bounds)?;
                            let hitbox: Option<Hitbox> = shown
                                .then(|| window.insert_hitbox(bounds, HitboxBehavior::BlockMouse));
                            Some((geometry, hitbox))
                        }
                    },
                    move |_bounds, prepared, window, _cx| {
                        let Some((geometry, hitbox)) = prepared else {
                            return;
                        };
                        let dragging = list.is_scrollbar_dragging();
                        let Some(hitbox) = hitbox else { return };
                        window.set_cursor_style(CursorStyle::Arrow, &hitbox);
                        let hot = dragging || hitbox.is_hovered(window);
                        let colour = if hot {
                            palette::LINE_CONTROL
                        } else {
                            palette::LINE_STRONG
                        };
                        window.paint_quad(
                            gpui::fill(geometry.thumb, colour.hsla())
                                .corner_radii(px(tokens::px::RADIUS_SM)),
                        );

                        let (down_list, down_grab, down_hitbox) =
                            (list.clone(), grab.clone(), hitbox.clone());
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble
                                || event.button != MouseButton::Left
                                || !down_hitbox.is_hovered(window)
                            {
                                return;
                            }
                            let y = event.position.y;
                            let thumb = geometry.thumb;
                            // On the thumb, hold it where it was taken; on the track, centre it under the pointer.
                            let held =
                                if y >= thumb.origin.y && y <= thumb.origin.y + thumb.size.height {
                                    y - thumb.origin.y
                                } else {
                                    thumb.size.height / 2.
                                };
                            down_grab.set(Some(held));
                            down_list.scrollbar_drag_started();
                            scroll_to_pointer(&down_list, geometry, y, held);
                            cx.stop_propagation();
                            window.refresh();
                        });

                        let (move_list, move_grab) = (list.clone(), grab.clone());
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble || !move_list.is_scrollbar_dragging()
                            {
                                return;
                            }
                            if let Some(held) = move_grab.get() {
                                scroll_to_pointer(&move_list, geometry, event.position.y, held);
                                cx.stop_propagation();
                                window.refresh();
                            }
                        });

                        let (up_list, up_grab) = (list.clone(), grab.clone());
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, window, _cx| {
                            if phase == DispatchPhase::Bubble && up_list.is_scrollbar_dragging() {
                                up_list.scrollbar_drag_ended();
                                up_grab.set(None);
                                window.refresh();
                            }
                        });
                    },
                )
                .size_full(),
            )
    }
}

fn scroll_to_pointer(list: &ListState, geometry: Geometry, pointer_y: Pixels, held: Pixels) {
    let travel = geometry.travel();
    if travel <= px(0.) {
        return;
    }
    let top = (pointer_y - geometry.track.origin.y - held).clamp(px(0.), travel);
    let offset = geometry.max_offset * (top / travel);
    list.set_offset_from_scrollbar(point(px(0.), -offset));
}
