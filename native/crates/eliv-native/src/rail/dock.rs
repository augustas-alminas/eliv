//! The dock: Working and Settled in one scroll under the body. Plain at its natural height when its rows fit 44% of
//! the rail, as the web lays it out; past that, one virtualized list at the full share with the current drawer's head
//! pinned over it (CSS `position: sticky` within each drawer).

use gpui::{
    AnyElement, Context, IntoElement, ParentElement, Pixels, Styled, Window, div, list, prelude::*,
    px, relative,
};
use veil_ui::{palette, scrollbar::GUTTER, tokens::px as size};

use super::{DockItem, Drawer, Rail, cards::work_line, heads::drawer_head};

/// `.eliv-rail-dock { max-height: 44% }`.
const DOCK_SHARE: f32 = 0.44;
/// Heights used to decide whether the dock's rows fit its share: a drawer head, a flat card with and without its work
/// row, a compact card (each with the gap below it).
pub(super) const HEAD_H: f32 = size::SPACE_2 * 2. + 16.;
const FLAT_H: f32 = 76.;
const FLAT_SHORT_H: f32 = 58.;
const COMPACT_H: f32 = 26.;

impl Rail {
    /// The dock's natural height, from the row heights above.
    fn dock_content_height(&self, cx: &Context<Self>) -> Pixels {
        let store = self.store.read(cx);
        let total: f32 = self
            .dock
            .iter()
            .map(|item| match item {
                DockItem::Head(..) => HEAD_H,
                DockItem::Card { compact: true, .. } => COMPACT_H,
                DockItem::Card { id, compact: false } => match store.session(id).map(work_line) {
                    Some((branch, ins, del)) if branch.is_some() || ins > 0 || del > 0 => FLAT_H,
                    _ => FLAT_SHORT_H,
                },
            })
            .sum();
        px(total + size::SPACE_1 + size::LINE_WIDTH)
    }

    /// The head that sits pinned over the dock's scroll: the drawer the topmost row belongs to, once its own head has
    /// scrolled away, pushed up by the next head as it arrives (CSS `position: sticky` within each drawer).
    fn pinned_head(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let top = self.dock_list.logical_scroll_top();
        let heads: Vec<(usize, Drawer, usize)> = self
            .dock
            .iter()
            .enumerate()
            .filter_map(|(ix, item)| match item {
                DockItem::Head(drawer, count) => Some((ix, *drawer, *count)),
                DockItem::Card { .. } => None,
            })
            .collect();
        let current = heads.iter().rposition(|(ix, ..)| *ix <= top.item_ix)?;
        let (head_ix, drawer, count) = heads[current];
        if top.item_ix == head_ix && top.offset_in_item <= px(0.) {
            return None; // the real head is still in place
        }
        let mut shift = px(0.);
        if let Some((next_ix, ..)) = heads.get(current + 1)
            && let Some(bounds) = self.dock_list.bounds_for_item(*next_ix)
        {
            let next_top = bounds.origin.y - self.dock_list.viewport_bounds().origin.y;
            if next_top < px(HEAD_H) {
                shift = next_top - px(HEAD_H);
            }
        }
        Some(
            div()
                .absolute()
                .top(shift)
                .left(px(size::SPACE_2))
                .right(px(GUTTER))
                .child(drawer_head(drawer, count, self.is_open(drawer), cx)),
        )
    }

    pub(super) fn render_dock(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.dock.is_empty() {
            return None;
        }
        let dock = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .border_t(px(size::LINE_WIDTH))
            .border_color(palette::LINE.hsla())
            .bg(palette::GROUND.hsla());

        // Everything fits the dock's share: lay it out at its natural height, as the web does.
        let share = window.viewport_size().height * DOCK_SHARE;
        if self.dock_content_height(cx) <= share {
            let rows: Vec<AnyElement> = (0..self.dock.len())
                .map(|ix| self.render_dock_item(ix, cx))
                .collect();
            return Some(
                dock.pl(px(size::SPACE_2))
                    .pr(px(GUTTER))
                    .pb(px(size::SPACE_1))
                    .children(rows)
                    .into_any_element(),
            );
        }

        // Too much for the share: one virtualized scroll at the full share, with the current drawer's head pinned.
        let this = cx.entity().downgrade();
        let pinned = self.pinned_head(cx);
        Some(
            dock.h(relative(DOCK_SHARE))
                .child(
                    div()
                        .id("rail-dock")
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .on_hover(cx.listener(|rail, hovered: &bool, _, cx| {
                            rail.dock_hovered = *hovered;
                            cx.notify();
                        }))
                        .child(
                            list(self.dock_list.clone(), move |ix, _window, cx| {
                                this.update(cx, |rail, cx| rail.render_dock_item(ix, cx))
                                    .unwrap_or_else(|_| div().into_any_element())
                            })
                            .size_full()
                            .pl(px(size::SPACE_2))
                            .pr(px(GUTTER))
                            .pb(px(size::SPACE_1)),
                        )
                        .children(pinned)
                        .child(self.dock_scrollbar.render(self.dock_hovered)),
                )
                .into_any_element(),
        )
    }
}
