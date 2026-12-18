use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{ActiveTheme as _, Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::editor::{CmdEditorState, EditorUiAction, render_inline_editor};
use crate::commands::{Action, CommandItem, collect_groups, filter_commands, next_command_id};
use crate::ui::theme::{color_connecting, color_cyan, color_online};

#[derive(Debug, Clone)]
pub enum CmdPanelEvent {
    Execute(usize),
    NoConnection,
    ToggleBroadcast,
    SaveCommand {
        edit_idx: Option<usize>,
        item: CommandItem,
    },
    DeleteCommand(usize),
    TogglePin(usize),
    MoveStep {
        idx: usize,
        up: bool,
    },
    MoveEdge {
        idx: usize,
        top: bool,
    },
    Duplicate(usize),
    HoverPreview(Option<String>),
    ReturnFocusTerminal,
}

pub struct CommandPanel {
    commands: Vec<CommandItem>,
    selected_group: String,
    search_input: Entity<InputState>,
    search_query: String,
    selected_row: Option<usize>,
    editor: Option<CmdEditorState>,
    broadcast: bool,
    target_label: String,
    can_execute: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<CmdPanelEvent> for CommandPanel {}

impl CommandPanel {
    pub fn new(commands: Vec<CommandItem>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索命令..."));

        let sub = cx.subscribe_in(
            &search_input,
            window,
            |this, state, event, _, cx| match event {
                InputEvent::Change => {
                    this.search_query = state.read(cx).value().to_string();
                    this.selected_row = if this.search_query.trim().is_empty() {
                        None
                    } else {
                        Some(0)
                    };
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.execute_selected(cx);
                }
                _ => {}
            },
        );

        Self {
            commands,
            selected_group: "全部".to_string(),
            search_input,
            search_query: String::new(),
            selected_row: None,
            editor: None,
            broadcast: false,
            target_label: "未连接".to_string(),
            can_execute: false,
            _subscriptions: vec![sub],
        }
    }

    pub fn set_commands(&mut self, commands: Vec<CommandItem>, cx: &mut Context<Self>) {
        self.commands = commands;
        cx.notify();
    }

    pub fn set_target_context(
        &mut self,
        broadcast: bool,
        target_label: String,
        can_execute: bool,
        cx: &mut Context<Self>,
    ) {
        if self.broadcast != broadcast
            || self.target_label != target_label
            || self.can_execute != can_execute
        {
            self.broadcast = broadcast;
            self.target_label = target_label;
            self.can_execute = can_execute;
            cx.notify();
        }
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor = None;
        self.search_input.update(cx, |input, cx| {
            input.focus(window, cx);
        });
        cx.notify();
    }

    pub fn close_editor_after_save(&mut self, cx: &mut Context<Self>) {
        self.editor = None;
        cx.notify();
    }

    pub fn set_editor_error(&mut self, msg: String, cx: &mut Context<Self>) {
        if let Some(ed) = self.editor.as_mut() {
            ed.validation_error = Some(msg);
            cx.notify();
        }
    }

    fn request_close_editor(&mut self, cx: &mut Context<Self>) {
        let is_dirty = self.editor.as_ref().is_some_and(|e| e.is_dirty(cx));
        if is_dirty {
            if let Some(ed) = self.editor.as_mut() {
                if ed.confirm_discard {
                    self.editor = None;
                    cx.emit(CmdPanelEvent::ReturnFocusTerminal);
                } else {
                    ed.confirm_discard = true;
                }
            }
        } else {
            self.editor = None;
            cx.emit(CmdPanelEvent::ReturnFocusTerminal);
        }
        cx.notify();
    }

    fn execute_selected(&mut self, cx: &mut Context<Self>) {
        let group = if self.selected_group == "全部" {
            None
        } else {
            Some(self.selected_group.as_str())
        };
        let filtered = filter_commands(&self.commands, group, &self.search_query);
        let row = self.selected_row.unwrap_or(0);
        if let Some((orig_idx, _)) = filtered.get(row) {
            if self.can_execute {
                cx.emit(CmdPanelEvent::Execute(*orig_idx));
                cx.emit(CmdPanelEvent::ReturnFocusTerminal);
            } else {
                cx.emit(CmdPanelEvent::NoConnection);
            }
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor.is_some() {
            if event.keystroke.key == "escape" {
                self.request_close_editor(cx);
                cx.stop_propagation();
            }
            return;
        }
        let group = if self.selected_group == "全部" {
            None
        } else {
            Some(self.selected_group.as_str())
        };
        let count = filter_commands(&self.commands, group, &self.search_query).len();
        match event.keystroke.key.as_str() {
            "down" if count > 0 => {
                let next = self.selected_row.map_or(0, |r| (r + 1) % count);
                self.selected_row = Some(next);
                cx.notify();
                cx.stop_propagation();
            }
            "up" if count > 0 => {
                let prev = self
                    .selected_row
                    .and_then(|r| r.checked_sub(1))
                    .unwrap_or(count - 1);
                self.selected_row = Some(prev);
                cx.notify();
                cx.stop_propagation();
            }
            "escape" => {
                if !self.search_query.is_empty() {
                    self.search_query.clear();
                    self.selected_row = None;
                    self.search_input.update(cx, |i, cx| {
                        i.set_value("", window, cx);
                    });
                }
                cx.emit(CmdPanelEvent::ReturnFocusTerminal);
                cx.notify();
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn handle_editor_action(
        &mut self,
        action: EditorUiAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            EditorUiAction::Save => {
                let Some(ed) = self.editor.as_mut() else {
                    return;
                };
                match ed.build_command(cx) {
                    Ok(item) => {
                        let edit_idx = ed.edit_idx;
                        ed.validation_error = None;
                        cx.emit(CmdPanelEvent::SaveCommand { edit_idx, item });
                    }
                    Err(err) => {
                        ed.validation_error = Some(err);
                        cx.notify();
                    }
                }
            }
            EditorUiAction::Cancel => {
                self.request_close_editor(cx);
            }
            EditorUiAction::ConfirmDiscard => {
                self.editor = None;
                cx.emit(CmdPanelEvent::ReturnFocusTerminal);
                cx.notify();
            }
            EditorUiAction::CancelDiscard => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.confirm_discard = false;
                    cx.notify();
                }
            }
            EditorUiAction::TogglePinned => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.pinned = !ed.pinned;
                    cx.notify();
                }
            }
            EditorUiAction::SetLua(is_lua) => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.is_lua = is_lua;
                    ed.validation_error = None;
                    cx.notify();
                }
            }
            EditorUiAction::ToggleEnter => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.enter = !ed.enter;
                    cx.notify();
                }
            }
            EditorUiAction::RemoveRzFile(i) => {
                if let Some(ed) = self.editor.as_mut()
                    && i < ed.rz_files.len()
                {
                    ed.rz_files.remove(i);
                    cx.notify();
                }
            }
            EditorUiAction::PickRzFiles => {
                let rx = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: true,
                    prompt: None,
                });
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = rx.await {
                        let _ = this.update(cx, |panel, cx| {
                            if let Some(ed) = panel.editor.as_mut() {
                                for p in paths {
                                    if !ed.rz_files.contains(&p) {
                                        ed.rz_files.push(p);
                                    }
                                }
                                cx.notify();
                            }
                        });
                    }
                })
                .detach();
            }
            EditorUiAction::PickLuaScript => {
                let rx = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: None,
                });
                let window_handle = window.window_handle();
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = rx.await
                        && let Some(first) = paths.into_iter().next()
                    {
                        let path_str = first.to_string_lossy().to_string();
                        let _ = cx.update_window(window_handle, |_, window, cx| {
                            let _ = this.update(cx, |panel, cx| {
                                if let Some(ed) = panel.editor.as_mut() {
                                    ed.script_input.update(cx, |i, cx| {
                                        i.set_value(path_str.clone(), window, cx);
                                    });
                                    cx.notify();
                                }
                            });
                        });
                    }
                })
                .detach();
            }
            EditorUiAction::RequestDelete => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.confirm_delete = true;
                    cx.notify();
                }
            }
            EditorUiAction::CancelDelete => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.confirm_delete = false;
                    cx.notify();
                }
            }
            EditorUiAction::ConfirmDelete => {
                if let Some(idx) = self.editor.as_ref().and_then(|e| e.edit_idx) {
                    cx.emit(CmdPanelEvent::DeleteCommand(idx));
                }
            }
        }
    }
}

impl Render for CommandPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(editor) = self.editor.as_ref() {
            let entity = cx.entity().clone();
            return div()
                .size_full()
                .on_key_down(cx.listener(Self::handle_key_down))
                .child(render_inline_editor(
                    editor,
                    move |act, window, cx| {
                        entity.update(cx, |this, cx| this.handle_editor_action(act, window, cx));
                    },
                    cx,
                ))
                .into_any_element();
        }

        let theme = cx.theme();
        let sidebar_bg = theme.sidebar;
        let border = theme.border;
        let hover_bg = theme.accent;
        let fg = theme.foreground;
        let muted = theme.muted_foreground;

        let mut groups = vec!["全部".to_string()];
        groups.extend(collect_groups(&self.commands));
        if !groups.contains(&self.selected_group) {
            self.selected_group = "全部".to_string();
        }
        let group_count = groups.len().saturating_sub(1);

        let group_filter = if self.selected_group == "全部" {
            None
        } else {
            Some(self.selected_group.as_str())
        };
        let filtered = filter_commands(&self.commands, group_filter, &self.search_query);
        let can_execute = self.can_execute;
        let panel_entity = cx.entity().clone();

        let group_pills: Vec<AnyElement> = groups
            .into_iter()
            .map(|g| {
                let active = g == self.selected_group;
                let g_clone = g.clone();
                let btn = Button::new(SharedString::from(format!("cmd-grp-{g}")))
                    .xsmall()
                    .label(g)
                    .when(active, |b| b.primary())
                    .when(!active, |b| b.outline())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_group = g_clone.clone();
                        this.selected_row = None;
                        cx.notify();
                    }));
                btn.into_any_element()
            })
            .collect();

        let rows: Vec<AnyElement> = filtered
            .into_iter()
            .enumerate()
            .map(|(vis_idx, (orig_idx, item))| {
                let is_selected = self.selected_row == Some(vis_idx);
                let (dot_color, type_badge) = match &item.action {
                    Action::Lua { .. } => (
                        color_cyan(),
                        Tag::info()
                            .outline()
                            .xsmall()
                            .child("LUA")
                            .into_any_element(),
                    ),
                    Action::Send { enter: true, .. } => (
                        color_online(),
                        Tag::success()
                            .outline()
                            .xsmall()
                            .child("↵")
                            .into_any_element(),
                    ),
                    Action::Send { enter: false, .. } => (
                        muted,
                        Tag::secondary()
                            .outline()
                            .xsmall()
                            .child("填入")
                            .into_any_element(),
                    ),
                };
                let preview = item.preview_text();
                let name = item.name.clone();
                let pinned = item.pinned;
                let panel_menu = panel_entity.clone();

                h_flex()
                    .id(("cmd-row", orig_idx))
                    .w_full()
                    .h(px(34.0))
                    .px(px(10.0))
                    .gap(px(8.0))
                    .rounded(px(6.0))
                    .items_center()
                    .cursor_pointer()
                    .when(is_selected, |el| el.bg(hover_bg))
                    .hover(move |s| s.bg(hover_bg))
                    .on_hover(cx.listener(move |_this, hovered, _, cx| {
                        if *hovered {
                            cx.emit(CmdPanelEvent::HoverPreview(Some(preview.clone())));
                        } else {
                            cx.emit(CmdPanelEvent::HoverPreview(None));
                        }
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.can_execute {
                            cx.emit(CmdPanelEvent::Execute(orig_idx));
                            cx.emit(CmdPanelEvent::ReturnFocusTerminal);
                        } else {
                            cx.emit(CmdPanelEvent::NoConnection);
                        }
                    }))
                    .context_menu(move |menu, _, _| {
                        let p1 = panel_menu.clone();
                        let p2 = panel_menu.clone();
                        let p3 = panel_menu.clone();
                        let p4 = panel_menu.clone();
                        let p5 = panel_menu.clone();
                        let p6 = panel_menu.clone();
                        let p7 = panel_menu.clone();
                        let p8 = panel_menu.clone();
                        menu.item(
                            PopupMenuItem::new("编辑命令")
                                .icon(LucideIcon::Pencil)
                                .on_click(move |_, window, cx| {
                                    p1.update(cx, |this, cx| {
                                        if let Some(cmd) = this.commands.get(orig_idx) {
                                            this.editor = Some(CmdEditorState::from_item(
                                                orig_idx, cmd, false, window, cx,
                                            ));
                                            cx.notify();
                                        }
                                    });
                                }),
                        )
                        .item(
                            PopupMenuItem::new(if pinned {
                                "取消置顶"
                            } else {
                                "置顶星标"
                            })
                            .icon(LucideIcon::Star)
                            .on_click(move |_, _, cx| {
                                p2.update(cx, |_, cx| {
                                    cx.emit(CmdPanelEvent::TogglePin(orig_idx));
                                });
                            }),
                        )
                        .item(
                            PopupMenuItem::new("复制命令")
                                .icon(LucideIcon::Copy)
                                .on_click(move |_, _, cx| {
                                    p3.update(cx, |_, cx| {
                                        cx.emit(CmdPanelEvent::Duplicate(orig_idx));
                                    });
                                }),
                        )
                        .separator()
                        .item(
                            PopupMenuItem::new("上移")
                                .icon(LucideIcon::ArrowUp)
                                .on_click(move |_, _, cx| {
                                    p4.update(cx, |_, cx| {
                                        cx.emit(CmdPanelEvent::MoveStep {
                                            idx: orig_idx,
                                            up: true,
                                        });
                                    });
                                }),
                        )
                        .item(
                            PopupMenuItem::new("下移")
                                .icon(LucideIcon::ArrowDown)
                                .on_click(move |_, _, cx| {
                                    p5.update(cx, |_, cx| {
                                        cx.emit(CmdPanelEvent::MoveStep {
                                            idx: orig_idx,
                                            up: false,
                                        });
                                    });
                                }),
                        )
                        .item(
                            PopupMenuItem::new("移到顶部")
                                .icon(LucideIcon::ArrowUpToLine)
                                .on_click(move |_, _, cx| {
                                    p7.update(cx, |_, cx| {
                                        cx.emit(CmdPanelEvent::MoveEdge {
                                            idx: orig_idx,
                                            top: true,
                                        });
                                    });
                                }),
                        )
                        .item(
                            PopupMenuItem::new("移到底部")
                                .icon(LucideIcon::ArrowDownToLine)
                                .on_click(move |_, _, cx| {
                                    p8.update(cx, |_, cx| {
                                        cx.emit(CmdPanelEvent::MoveEdge {
                                            idx: orig_idx,
                                            top: false,
                                        });
                                    });
                                }),
                        )
                        .separator()
                        .item(
                            PopupMenuItem::new("删除命令")
                                .icon(LucideIcon::Trash)
                                .on_click(move |_, window, cx| {
                                    p6.update(cx, |this, cx| {
                                        if let Some(cmd) = this.commands.get(orig_idx) {
                                            this.editor = Some(CmdEditorState::from_item(
                                                orig_idx, cmd, true, window, cx,
                                            ));
                                            cx.notify();
                                        }
                                    });
                                }),
                        )
                    })
                    .child(
                        div()
                            .id(("cmd-pin", orig_idx))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(CmdPanelEvent::TogglePin(orig_idx));
                            }))
                            .child(
                                Icon::new(LucideIcon::Star)
                                    .with_size(px(13.0))
                                    .text_color(if pinned { color_connecting() } else { muted }),
                            ),
                    )
                    .child(
                        div()
                            .size(px(6.0))
                            .rounded_full()
                            .bg(dot_color)
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(if can_execute { fg } else { muted })
                            .truncate()
                            .child(name),
                    )
                    .child(div().flex_shrink_0().child(type_badge))
                    .into_any_element()
            })
            .collect();

        let search_kbd = Keystroke::parse("ctrl-k").ok().map(Kbd::new);

        v_flex()
            .size_full()
            .bg(sidebar_bg)
            .border_l_1()
            .border_color(border)
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(
                v_flex()
                    .w_full()
                    .p(px(12.0))
                    .gap(px(10.0))
                    .border_b_1()
                    .border_color(border)
                    .child(
                        Input::new(&self.search_input)
                            .small()
                            .prefix(Icon::new(LucideIcon::Search).xsmall().text_color(muted))
                            .when_some(search_kbd, |input, kbd| input.suffix(kbd)),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(
                                h_flex()
                                    .gap(px(4.0))
                                    .items_center()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(format!("分组 · {group_count}")),
                                    )
                                    .child(
                                        Button::new("cmd-new")
                                            .ghost()
                                            .xsmall()
                                            .icon(LucideIcon::Plus)
                                            .tooltip("新建命令")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let id = next_command_id(&this.commands);
                                                this.editor = Some(CmdEditorState::new_blank(
                                                    id,
                                                    &this.selected_group,
                                                    window,
                                                    cx,
                                                ));
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                Button::new("cmd-toggle-broadcast")
                                    .ghost()
                                    .xsmall()
                                    .icon(LucideIcon::Radio)
                                    .label(if self.broadcast { "群发" } else { "当前" })
                                    .tooltip(self.target_label.clone())
                                    .when(self.broadcast, |b| {
                                        b.selected(true).text_color(color_connecting())
                                    })
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(CmdPanelEvent::ToggleBroadcast);
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .id("cmd-groups-bar")
                            .w_full()
                            .overflow_x_scroll()
                            .gap(px(6.0))
                            .children(group_pills),
                    ),
            )
            .child(
                v_flex()
                    .id("cmd-list-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(8.0))
                    .gap(px(3.0))
                    .children(rows),
            )
            .into_any_element()
    }
}
