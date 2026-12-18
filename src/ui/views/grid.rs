use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::config::GridConfig;
use crate::ui::session_actions::TabSession;
use crate::ui::theme::{bg_canvas, color_connecting, color_cyan};
use crate::ui::window::top_bar::tab_dot_color;

pub const GRID_PAGE_SIZE: usize = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    #[default]
    Tabs,
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridPage {
    pub page: usize,
    pub total_pages: usize,
    pub start: usize,
    pub end: usize,
}

impl GridPage {
    pub fn visible_count(self) -> usize {
        self.end.saturating_sub(self.start)
    }
}

pub fn compute_grid_layout(visible_count: usize) -> (usize, usize) {
    match visible_count {
        0 | 1 => (1, 1),
        2 => (1, 2),
        3 | 4 => (2, 2),
        5 | 6 => (2, 3),
        _ => (3, 3),
    }
}

pub fn paginate_grid(total: usize, page: usize) -> GridPage {
    let total_pages = total.max(1).div_ceil(GRID_PAGE_SIZE);
    let clamped_page = page.min(total_pages - 1);
    let start = (clamped_page * GRID_PAGE_SIZE).min(total);
    let end = (start + GRID_PAGE_SIZE).min(total);
    GridPage {
        page: clamped_page,
        total_pages,
        start,
        end,
    }
}

#[derive(Debug, Clone)]
pub enum GridAction {
    Focus(usize),
    DrillDown(usize),
    Close(usize),
    New,
}

#[allow(clippy::too_many_arguments)]
pub fn render_grid_view<F>(
    tabs: &[TabSession],
    active_tab: usize,
    page_info: GridPage,
    ip_prefix: &str,
    default_port: u16,
    grid_cfg: &GridConfig,
    broadcast: bool,
    on_action: F,
    cx: &App,
) -> impl IntoElement
where
    F: Fn(GridAction, &mut Window, &mut App) + Clone + 'static,
{
    let theme = cx.theme();
    let fg = theme.foreground;
    let muted = theme.muted_foreground;
    let border = theme.border;
    let bar_bg = theme.secondary;
    let hover_bg = theme.accent;

    let visible_count = page_info.visible_count();
    let (rows, cols) = compute_grid_layout(visible_count);
    let gap = grid_cfg.gap_px.clamp(2.0, 8.0);

    let mut row_els: Vec<AnyElement> = Vec::with_capacity(rows);
    for r in 0..rows {
        let mut col_els: Vec<AnyElement> = Vec::with_capacity(cols);
        for c in 0..cols {
            let slot = r * cols + c;
            let tab_idx = page_info.start + slot;
            if tab_idx < page_info.end
                && let Some(tab) = tabs.get(tab_idx)
            {
                let is_active = tab_idx == active_tab;
                let pane_border = if broadcast {
                    color_connecting()
                } else if is_active {
                    color_cyan()
                } else {
                    border
                };
                let label = tab.label(ip_prefix, default_port);
                let tip = tab.tooltip();
                let dot = tab_dot_color(&tab.session.snapshot().state);
                let on_focus = on_action.clone();
                let on_drill = on_action.clone();
                let on_drill_dbl = on_action.clone();
                let on_close = on_action.clone();

                let body: AnyElement = if let Some(tv) = tab.terminal.as_ref() {
                    tv.clone().into_any_element()
                } else {
                    div().size_full().bg(bg_canvas()).into_any_element()
                };

                col_els.push(
                    v_flex()
                        .id(("grid-pane", tab.id))
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .h_full()
                        .rounded(px(6.0))
                        .overflow_hidden()
                        .bg(bg_canvas())
                        .border_1()
                        .border_color(pane_border)
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            on_focus(GridAction::Focus(tab_idx), window, cx);
                        })
                        .child(
                            h_flex()
                                .id(("grid-header", tab.id))
                                .w_full()
                                .h(px(28.0))
                                .px(px(10.0))
                                .gap(px(6.0))
                                .items_center()
                                .justify_between()
                                .bg(bar_bg)
                                .border_b_1()
                                .border_color(border)
                                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                    if ev.click_count >= 2 {
                                        on_drill_dbl(GridAction::DrillDown(tab_idx), window, cx);
                                        cx.stop_propagation();
                                    }
                                })
                                .when_some(tip, |hdr, text| {
                                    hdr.tooltip(move |window, cx| {
                                        Tooltip::new(text.clone()).build(window, cx)
                                    })
                                })
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap(px(6.0))
                                        .items_center()
                                        .child(
                                            div()
                                                .size(px(6.0))
                                                .rounded_full()
                                                .bg(dot)
                                                .flex_shrink_0(),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_xs()
                                                .text_color(if is_active { fg } else { muted })
                                                .truncate()
                                                .child(label),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap(px(2.0))
                                        .flex_shrink_0()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .child(
                                            Button::new(("grid-expand", tab.id))
                                                .ghost()
                                                .xsmall()
                                                .icon(LucideIcon::Maximize2)
                                                .tooltip("单屏放大")
                                                .on_click(move |_, window, cx| {
                                                    on_drill(
                                                        GridAction::DrillDown(tab_idx),
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                        )
                                        .child(
                                            Button::new(("grid-close", tab.id))
                                                .ghost()
                                                .xsmall()
                                                .icon(LucideIcon::X)
                                                .on_click(move |_, window, cx| {
                                                    on_close(
                                                        GridAction::Close(tab_idx),
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                        ),
                                ),
                        )
                        .child(div().flex_1().min_h_0().w_full().child(body))
                        .into_any_element(),
                );
            } else if grid_cfg.show_add_slot {
                let on_new = on_action.clone();
                col_els.push(
                    div()
                        .id(("grid-empty-slot", slot))
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .rounded(px(6.0))
                        .bg(bar_bg)
                        .border_1()
                        .border_color(border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(move |_, window, cx| {
                            on_new(GridAction::New, window, cx);
                        })
                        .child(Icon::new(LucideIcon::Plus).small().text_color(muted))
                        .child(div().text_sm().text_color(muted).child("新建标签"))
                        .into_any_element(),
                );
            } else {
                col_els.push(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .bg(bg_canvas())
                        .into_any_element(),
                );
            }
        }
        row_els.push(
            h_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .items_stretch()
                .gap(px(gap))
                .children(col_els)
                .into_any_element(),
        );
    }

    v_flex()
        .size_full()
        .p(px(gap))
        .gap(px(gap))
        .bg(theme.background)
        .children(row_els)
}

#[cfg(test)]
mod tests {
    use super::{GRID_PAGE_SIZE, compute_grid_layout, paginate_grid};

    #[test]
    fn computes_expected_grid_dimensions() {
        assert_eq!(compute_grid_layout(0), (1, 1));
        assert_eq!(compute_grid_layout(1), (1, 1));
        assert_eq!(compute_grid_layout(2), (1, 2));
        assert_eq!(compute_grid_layout(3), (2, 2));
        assert_eq!(compute_grid_layout(4), (2, 2));
        assert_eq!(compute_grid_layout(5), (2, 3));
        assert_eq!(compute_grid_layout(6), (2, 3));
        assert_eq!(compute_grid_layout(7), (3, 3));
        assert_eq!(compute_grid_layout(9), (3, 3));
    }

    #[test]
    fn paginates_and_clamps_correctly() {
        assert_eq!(GRID_PAGE_SIZE, 9);
        let p0 = paginate_grid(0, 0);
        assert_eq!((p0.page, p0.total_pages, p0.start, p0.end), (0, 1, 0, 0));

        let p1 = paginate_grid(12, 0);
        assert_eq!((p1.page, p1.total_pages, p1.start, p1.end), (0, 2, 0, 9));

        let p2 = paginate_grid(12, 5);
        assert_eq!((p2.page, p2.total_pages, p2.start, p2.end), (1, 2, 9, 12));
    }
}
