use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, Selectable as _, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::config::{AppConfig, is_short_code_input};
use crate::ssh::session::SessionState;
use crate::ui::theme::{color_connecting, color_cyan, color_error, color_idle, color_online};

pub const HEADER_HEIGHT: f32 = 44.0;

#[derive(Debug, Clone)]
pub enum TopBarAction {
    Connect,
    ConnectHistory(String),
    ConnectSaved(usize),
    NewSavedConnection,
    EditSavedConnection(usize),
    DeleteSavedConnection(usize),
    SaveAddressAsConnection,
    SaveTabConnection(usize),
    DuplicateTab(usize),
    ToggleSuggestions,
    SelectTab(usize),
    CloseTab(usize),
    NewTab,
    ToggleViewMode,
    GridPrevPage,
    GridNextPage,
    ToggleBroadcast,
    ToggleCmdPanel,
    ToggleSettings,
}

pub struct TabVisual {
    pub id: u64,
    pub label: String,
    pub tooltip: Option<String>,
    pub state: SessionState,
    pub active: bool,
    pub lua_waiting: bool,
    pub lua_failed: bool,
    pub can_save: bool,
}

pub struct TopBarRenderState<'a> {
    pub config: &'a AppConfig,
    pub address_input: &'a Entity<InputState>,
    pub address_text: &'a str,
    pub tabs: &'a [TabVisual],
    pub is_grid: bool,
    pub grid_page: usize,
    pub grid_total_pages: usize,
    pub cmd_panel_open: bool,
    pub settings_open: bool,
}

pub fn tab_dot_color(state: &SessionState) -> Hsla {
    match state {
        SessionState::Connected => color_online(),
        SessionState::Connecting | SessionState::Reconnecting { .. } => color_connecting(),
        SessionState::Error(_) => color_error(),
        SessionState::Disconnected => color_idle(),
    }
}

pub fn render_top_bar<F>(
    state: TopBarRenderState<'_>,
    on_action: F,
    window: &Window,
    cx: &App,
) -> impl IntoElement
where
    F: Fn(TopBarAction, &mut Window, &mut App) + Clone + 'static,
{
    let theme = cx.theme();
    let show_prefix = is_short_code_input(state.address_text, &state.config.connection.ip_prefix);
    let ip_prefix = state.config.connection.ip_prefix.clone();

    let on_connect = on_action.clone();
    let on_suggest = on_action.clone();
    let on_new_tab = on_action.clone();
    let on_grid = on_action.clone();
    let on_prev = on_action.clone();
    let on_next = on_action.clone();
    let on_cmd = on_action.clone();
    let on_settings = on_action.clone();

    let tab_active_bg = theme.secondary;
    let tab_hover_bg = theme.accent;
    let fg = theme.foreground;
    let muted = theme.muted_foreground;
    let border = theme.border;
    let is_maximized = window.is_maximized();

    let tab_elements: Vec<AnyElement> = state
        .tabs
        .iter()
        .enumerate()
        .map(|(idx, tab)| {
            let dot = tab_dot_color(&tab.state);
            let active = tab.active;
            let can_save = tab.can_save;
            let tip = tab.tooltip.clone();
            let on_select = on_action.clone();
            let on_close = on_action.clone();
            let on_menu = on_action.clone();

            h_flex()
                .id(("takt-tab", tab.id))
                .relative()
                .flex_shrink_0()
                .h(px(28.0))
                .max_w(px(176.0))
                .px(px(10.0))
                .gap(px(6.0))
                .rounded(px(6.0))
                .items_center()
                .cursor_pointer()
                .when(active, |el| el.bg(tab_active_bg))
                .hover(move |s| s.bg(tab_hover_bg))
                .on_click(move |_, window, cx| {
                    on_select(TopBarAction::SelectTab(idx), window, cx);
                })
                .when_some(tip, |el, text| {
                    el.tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
                })
                .context_menu(move |menu, _, _| {
                    let cb_save = on_menu.clone();
                    let cb_dup = on_menu.clone();
                    let cb_close = on_menu.clone();
                    let menu = if can_save {
                        menu.item(
                            PopupMenuItem::new("保存为连接")
                                .icon(LucideIcon::Bookmark)
                                .on_click(move |_, window, cx| {
                                    cb_save(TopBarAction::SaveTabConnection(idx), window, cx);
                                }),
                        )
                        .item(
                            PopupMenuItem::new("复制标签")
                                .icon(LucideIcon::Copy)
                                .on_click(move |_, window, cx| {
                                    cb_dup(TopBarAction::DuplicateTab(idx), window, cx);
                                }),
                        )
                        .separator()
                    } else {
                        menu
                    };
                    menu.item(PopupMenuItem::new("关闭标签").icon(LucideIcon::X).on_click(
                        move |_, window, cx| {
                            cb_close(TopBarAction::CloseTab(idx), window, cx);
                        },
                    ))
                })
                .child(div().size(px(6.0)).rounded_full().bg(dot).flex_shrink_0())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .text_color(if active { fg } else { muted })
                        .truncate()
                        .child(tab.label.clone()),
                )
                .when(tab.lua_waiting || tab.lua_failed, |el| {
                    let badge_color = if tab.lua_failed {
                        color_error()
                    } else {
                        color_connecting()
                    };
                    el.child(
                        div()
                            .size(px(6.0))
                            .rounded_full()
                            .bg(badge_color)
                            .flex_shrink_0(),
                    )
                })
                .child(
                    div()
                        .id(("takt-tab-close", tab.id))
                        .size(px(18.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .text_color(muted)
                        .hover(move |s| s.text_color(fg))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, window, cx| {
                            on_close(TopBarAction::CloseTab(idx), window, cx);
                        })
                        .child(Icon::new(LucideIcon::X).with_size(px(12.0))),
                )
                .when(active, |el| {
                    el.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left(px(10.0))
                            .right(px(10.0))
                            .h(px(2.0))
                            .rounded_full()
                            .bg(color_cyan()),
                    )
                })
                .into_any_element()
        })
        .collect();

    let mut addr_input = Input::new(state.address_input).small().suffix(
        h_flex()
            .gap(px(2.0))
            .items_center()
            .child(
                Button::new("top-addr-go")
                    .ghost()
                    .xsmall()
                    .icon(LucideIcon::ArrowRight)
                    .on_click(move |_, window, cx| {
                        on_connect(TopBarAction::Connect, window, cx);
                    }),
            )
            .child(
                Button::new("top-addr-suggest")
                    .ghost()
                    .xsmall()
                    .icon(LucideIcon::ChevronDown)
                    .on_click(move |_, window, cx| {
                        on_suggest(TopBarAction::ToggleSuggestions, window, cx);
                    }),
            ),
    );
    if show_prefix && !ip_prefix.is_empty() {
        addr_input = addr_input.prefix(
            div()
                .text_sm()
                .text_color(muted)
                .flex_shrink_0()
                .child(ip_prefix),
        );
    }

    h_flex()
        .id("takt-header")
        .w_full()
        .h(px(HEADER_HEIGHT))
        .pl(px(12.0))
        .gap(px(10.0))
        .items_center()
        .bg(theme.title_bar)
        .border_b_1()
        .border_color(border)
        .flex_shrink_0()
        // Brand (draggable handle)
        .child(
            h_flex()
                .gap(px(7.0))
                .items_center()
                .flex_shrink_0()
                .h_full()
                .window_control_area(WindowControlArea::Drag)
                .child(
                    div()
                        .size(px(24.0))
                        .rounded(px(6.0))
                        .bg(theme.secondary)
                        .border_1()
                        .border_color(border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(LucideIcon::SquareTerminal)
                                .with_size(px(14.0))
                                .text_color(color_cyan()),
                        ),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child("Takt"),
                ),
        )
        // Address input (interactive, NOT in WindowControlArea::Drag)
        .child(div().w(px(280.0)).flex_shrink_0().child(addr_input))
        // Tabs strip (interactive) + trailing drag spacer
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .gap(px(4.0))
                .child(
                    h_flex()
                        .id("takt-tabs-strip")
                        .overflow_x_scroll()
                        .max_w_full()
                        .gap(px(4.0))
                        .items_center()
                        .children(tab_elements),
                )
                .child(
                    Button::new("top-new-tab")
                        .ghost()
                        .small()
                        .icon(LucideIcon::Plus)
                        .tooltip("新建标签 (Ctrl+T)")
                        .on_click(move |_, window, cx| {
                            on_new_tab(TopBarAction::NewTab, window, cx);
                        }),
                )
                // Dedicated empty drag zone so window dragging never swallows button clicks
                .child(
                    div()
                        .flex_1()
                        .min_w(px(24.0))
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                ),
        )
        // Right tool buttons (interactive, NOT in WindowControlArea::Drag)
        .child(
            h_flex()
                .gap(px(4.0))
                .items_center()
                .flex_shrink_0()
                .when(state.is_grid && state.grid_total_pages > 1, |row| {
                    row.child(
                        Button::new("top-grid-prev")
                            .ghost()
                            .small()
                            .icon(LucideIcon::ChevronLeft)
                            .on_click(move |_, window, cx| {
                                on_prev(TopBarAction::GridPrevPage, window, cx);
                            }),
                    )
                    .child(div().text_xs().text_color(muted).child(format!(
                        "{}/{}",
                        state.grid_page + 1,
                        state.grid_total_pages
                    )))
                    .child(
                        Button::new("top-grid-next")
                            .ghost()
                            .small()
                            .icon(LucideIcon::ChevronRight)
                            .on_click(move |_, window, cx| {
                                on_next(TopBarAction::GridNextPage, window, cx);
                            }),
                    )
                })
                .child(
                    Button::new("top-toggle-grid")
                        .ghost()
                        .small()
                        .icon(LucideIcon::LayoutGrid)
                        .tooltip("平铺视图 (Alt+G)")
                        .when(state.is_grid, |b| b.selected(true).text_color(color_cyan()))
                        .on_click(move |_, window, cx| {
                            on_grid(TopBarAction::ToggleViewMode, window, cx);
                        }),
                )
                .child(
                    Button::new("top-toggle-cmd")
                        .ghost()
                        .small()
                        .icon(LucideIcon::PanelRight)
                        .tooltip("命令抽屉")
                        .when(state.cmd_panel_open, |b| {
                            b.selected(true).text_color(color_cyan())
                        })
                        .on_click(move |_, window, cx| {
                            on_cmd(TopBarAction::ToggleCmdPanel, window, cx);
                        }),
                )
                .child(
                    Button::new("top-toggle-settings")
                        .ghost()
                        .small()
                        .icon(LucideIcon::SlidersHorizontal)
                        .tooltip("设置 (Ctrl+,)")
                        .when(state.settings_open, |b| {
                            b.selected(true).text_color(color_cyan())
                        })
                        .on_click(move |_, window, cx| {
                            on_settings(TopBarAction::ToggleSettings, window, cx);
                        }),
                ),
        )
        // Divider between app tools and system window controls
        .child(div().w(px(1.0)).h(px(16.0)).bg(border).flex_shrink_0())
        // Native Windows window control areas (preserves Win11 Snap Layouts)
        .child(
            h_flex()
                .h_full()
                .flex_shrink_0()
                .items_center()
                .child(window_ctrl_btn(
                    "win-ctrl-min",
                    LucideIcon::Minus,
                    WindowControlArea::Min,
                    tab_hover_bg,
                    fg,
                    muted,
                ))
                .child(window_ctrl_btn(
                    "win-ctrl-max",
                    if is_maximized {
                        LucideIcon::Copy
                    } else {
                        LucideIcon::Square
                    },
                    WindowControlArea::Max,
                    tab_hover_bg,
                    fg,
                    muted,
                ))
                .child(window_ctrl_btn(
                    "win-ctrl-close",
                    LucideIcon::X,
                    WindowControlArea::Close,
                    rgb(0xC42B1C).into(),
                    rgb(0xFFFFFF).into(),
                    muted,
                )),
        )
}

fn window_ctrl_btn(
    id: &'static str,
    icon: LucideIcon,
    area: WindowControlArea,
    hover_bg: Hsla,
    hover_fg: Hsla,
    fg: Hsla,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(42.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(fg)
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .window_control_area(area)
        .child(Icon::new(icon).with_size(px(14.0)))
}
