use std::path::PathBuf;

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::commands::{Action, CommandItem};
use crate::ui::theme::color_error;

#[derive(PartialEq, Eq)]
struct CmdSnapshot {
    group: String,
    name: String,
    pinned: bool,
    is_lua: bool,
    text: String,
    enter: bool,
    rz_files: Vec<PathBuf>,
    script: String,
}

pub struct CmdEditorState {
    pub edit_idx: Option<usize>,
    pub id: String,
    pub group_input: Entity<InputState>,
    pub name_input: Entity<InputState>,
    pub text_input: Entity<TextareaState>,
    pub script_input: Entity<InputState>,
    pub pinned: bool,
    pub is_lua: bool,
    pub enter: bool,
    pub rz_files: Vec<PathBuf>,
    pub validation_error: Option<String>,
    pub confirm_delete: bool,
    pub confirm_discard: bool,
    initial: CmdSnapshot,
}

impl CmdEditorState {
    pub fn new_blank(id: String, default_group: &str, window: &mut Window, cx: &mut App) -> Self {
        let group_val = if default_group.is_empty() || default_group == "全部" {
            "Diag".to_string()
        } else {
            default_group.to_string()
        };
        let initial = CmdSnapshot {
            group: group_val.clone(),
            name: String::new(),
            pinned: false,
            is_lua: false,
            text: String::new(),
            enter: true,
            rz_files: Vec::new(),
            script: String::new(),
        };
        let group_input = cx.new(|cx| InputState::new(window, cx).default_value(group_val));
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("命令名称"));
        let text_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(5)
                .placeholder("输入命令文本...")
        });
        let script_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("scripts/example.lua"));
        name_input.update(cx, |i, cx| i.focus(window, cx));
        Self {
            edit_idx: None,
            id,
            group_input,
            name_input,
            text_input,
            script_input,
            pinned: false,
            is_lua: false,
            enter: true,
            rz_files: Vec::new(),
            validation_error: None,
            confirm_delete: false,
            confirm_discard: false,
            initial,
        }
    }

    pub fn from_item(
        edit_idx: usize,
        item: &CommandItem,
        confirm_delete: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let (is_lua, text_val, enter, rz_files, script_val) = match &item.action {
            Action::Send {
                text,
                enter,
                rz_files,
            } => (false, text.clone(), *enter, rz_files.clone(), String::new()),
            Action::Lua { script } => (
                true,
                String::new(),
                true,
                Vec::new(),
                script.to_string_lossy().to_string(),
            ),
        };
        let initial = CmdSnapshot {
            group: item.group.clone(),
            name: item.name.clone(),
            pinned: item.pinned,
            is_lua,
            text: text_val.clone(),
            enter,
            rz_files: rz_files.clone(),
            script: script_val.clone(),
        };
        let group_input =
            cx.new(|cx| InputState::new(window, cx).default_value(item.group.clone()));
        let name_input = cx.new(|cx| InputState::new(window, cx).default_value(item.name.clone()));
        let text_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(5)
                .default_value(text_val)
        });
        let script_input = cx.new(|cx| InputState::new(window, cx).default_value(script_val));
        Self {
            edit_idx: Some(edit_idx),
            id: item.id.clone(),
            group_input,
            name_input,
            text_input,
            script_input,
            pinned: item.pinned,
            is_lua,
            enter,
            rz_files,
            validation_error: None,
            confirm_delete,
            confirm_discard: false,
            initial,
        }
    }

    pub fn is_dirty(&self, cx: &App) -> bool {
        let cur = CmdSnapshot {
            group: self.group_input.read(cx).value().to_string(),
            name: self.name_input.read(cx).value().to_string(),
            pinned: self.pinned,
            is_lua: self.is_lua,
            text: self.text_input.read(cx).value().to_string(),
            enter: self.enter,
            rz_files: self.rz_files.clone(),
            script: self.script_input.read(cx).value().to_string(),
        };
        cur != self.initial
    }

    pub fn build_command(&self, cx: &App) -> Result<CommandItem, String> {
        let group = self.group_input.read(cx).value().trim().to_string();
        let name = self.name_input.read(cx).value().trim().to_string();
        if group.is_empty() {
            return Err("分组不能为空".to_string());
        }
        if name.is_empty() {
            return Err("名称不能为空".to_string());
        }
        let action = if self.is_lua {
            let script = self.script_input.read(cx).value().trim().to_string();
            if script.is_empty() {
                return Err("Lua 脚本路径不能为空".to_string());
            }
            Action::Lua {
                script: PathBuf::from(script),
            }
        } else {
            let text = self.text_input.read(cx).value().to_string();
            if text.trim().is_empty() {
                return Err("命令内容不能为空".to_string());
            }
            Action::Send {
                text,
                enter: self.enter,
                rz_files: self.rz_files.clone(),
            }
        };
        Ok(CommandItem {
            id: self.id.clone(),
            group,
            name,
            pinned: self.pinned,
            action,
        })
    }
}

pub enum EditorUiAction {
    Save,
    Cancel,
    ConfirmDiscard,
    CancelDiscard,
    TogglePinned,
    SetLua(bool),
    ToggleEnter,
    PickRzFiles,
    RemoveRzFile(usize),
    PickLuaScript,
    RequestDelete,
    ConfirmDelete,
    CancelDelete,
}

pub fn render_inline_editor<F>(editor: &CmdEditorState, on_action: F, cx: &App) -> impl IntoElement
where
    F: Fn(EditorUiAction, &mut Window, &mut App) + Clone + 'static,
{
    let theme = cx.theme();
    let fg = theme.foreground;
    let muted = theme.muted_foreground;
    let border = theme.border;
    let secondary = theme.secondary;

    let title = if editor.edit_idx.is_some() {
        "编辑命令"
    } else {
        "新建命令"
    };
    let on_cancel = on_action.clone();
    let on_save = on_action.clone();
    let on_pin = on_action.clone();
    let on_mode_send = on_action.clone();
    let on_mode_lua = on_action.clone();
    let on_enter = on_action.clone();
    let on_pick_rz = on_action.clone();
    let on_pick_lua = on_action.clone();
    let on_req_del = on_action.clone();
    let on_conf_del = on_action.clone();
    let on_canc_del = on_action.clone();
    let on_conf_disc = on_action.clone();
    let on_canc_disc = on_action.clone();

    let rz_rows: Vec<AnyElement> = editor
        .rz_files
        .iter()
        .enumerate()
        .map(|(i, path)| {
            let on_rem = on_action.clone();
            let display = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(ToString::to_string)
                .unwrap_or_else(|| path.display().to_string());
            h_flex()
                .w_full()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .bg(secondary)
                .border_1()
                .border_color(border)
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(fg)
                        .truncate()
                        .child(display),
                )
                .child(
                    Button::new(("cmd-rz-rem", i))
                        .ghost()
                        .xsmall()
                        .icon(LucideIcon::X)
                        .on_click(move |_, window, cx| {
                            on_rem(EditorUiAction::RemoveRzFile(i), window, cx);
                        }),
                )
                .into_any_element()
        })
        .collect();

    v_flex()
        .size_full()
        .bg(theme.sidebar)
        .border_l_1()
        .border_color(border)
        .child(
            h_flex()
                .w_full()
                .px(px(14.0))
                .py(px(10.0))
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(border)
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(title),
                )
                .child(
                    Button::new("cmd-ed-close")
                        .ghost()
                        .small()
                        .icon(LucideIcon::X)
                        .on_click(move |_, window, cx| {
                            on_cancel(EditorUiAction::Cancel, window, cx);
                        }),
                ),
        )
        .child(
            v_flex()
                .id("cmd-ed-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(14.0))
                .gap(px(12.0))
                .child(form_field(
                    "名称",
                    Input::new(&editor.name_input).small(),
                    muted,
                ))
                .child(form_field(
                    "分组",
                    Input::new(&editor.group_input).small(),
                    muted,
                ))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().text_color(muted).child("置顶星标"))
                        .child(Switch::new("cmd-ed-pin").checked(editor.pinned).on_click(
                            move |_, window, cx| {
                                on_pin(EditorUiAction::TogglePinned, window, cx);
                            },
                        )),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap(px(6.0))
                        .child(
                            Button::new("cmd-ed-type-send")
                                .small()
                                .flex_1()
                                .label("发送命令")
                                .when(!editor.is_lua, |b| b.primary())
                                .when(editor.is_lua, |b| b.outline())
                                .on_click(move |_, window, cx| {
                                    on_mode_send(EditorUiAction::SetLua(false), window, cx);
                                }),
                        )
                        .child(
                            Button::new("cmd-ed-type-lua")
                                .small()
                                .flex_1()
                                .label("Lua 脚本")
                                .when(editor.is_lua, |b| b.primary())
                                .when(!editor.is_lua, |b| b.outline())
                                .on_click(move |_, window, cx| {
                                    on_mode_lua(EditorUiAction::SetLua(true), window, cx);
                                }),
                        ),
                )
                .when(!editor.is_lua, |col| {
                    col.child(
                        v_flex()
                            .w_full()
                            .gap(px(6.0))
                            .child(div().text_xs().text_color(muted).child("命令内容"))
                            .child(div().w_full().child(Textarea::new(&editor.text_input))),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(div().text_xs().text_color(muted).child("自动回车"))
                            .child(Switch::new("cmd-ed-enter").checked(editor.enter).on_click(
                                move |_, window, cx| {
                                    on_enter(EditorUiAction::ToggleEnter, window, cx);
                                },
                            )),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(6.0))
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .child(div().text_xs().text_color(muted).child("绑定 rz 文件"))
                                    .child(
                                        Button::new("cmd-ed-pick-rz")
                                            .outline()
                                            .xsmall()
                                            .icon(LucideIcon::Plus)
                                            .label("添加")
                                            .on_click(move |_, window, cx| {
                                                on_pick_rz(EditorUiAction::PickRzFiles, window, cx);
                                            }),
                                    ),
                            )
                            .children(rz_rows),
                    )
                })
                .when(editor.is_lua, |col| {
                    col.child(
                        v_flex()
                            .w_full()
                            .gap(px(6.0))
                            .child(div().text_xs().text_color(muted).child("脚本路径"))
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(px(6.0))
                                    .items_center()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(Input::new(&editor.script_input).small()),
                                    )
                                    .child(
                                        Button::new("cmd-ed-pick-lua")
                                            .outline()
                                            .small()
                                            .icon(LucideIcon::FolderOpen)
                                            .on_click(move |_, window, cx| {
                                                on_pick_lua(
                                                    EditorUiAction::PickLuaScript,
                                                    window,
                                                    cx,
                                                );
                                            }),
                                    ),
                            ),
                    )
                })
                .when_some(editor.validation_error.as_ref(), |col, err| {
                    col.child(div().text_xs().text_color(color_error()).child(err.clone()))
                }),
        )
        .child(if editor.confirm_discard {
            h_flex()
                .w_full()
                .px(px(14.0))
                .py(px(10.0))
                .gap(px(8.0))
                .items_center()
                .justify_between()
                .border_t_1()
                .border_color(border)
                .child(div().text_xs().text_color(muted).child("放弃未保存改动？"))
                .child(
                    h_flex()
                        .gap(px(6.0))
                        .child(
                            Button::new("cmd-ed-disc-confirm")
                                .danger()
                                .small()
                                .label("放弃")
                                .on_click(move |_, window, cx| {
                                    on_conf_disc(EditorUiAction::ConfirmDiscard, window, cx);
                                }),
                        )
                        .child(
                            Button::new("cmd-ed-disc-cancel")
                                .outline()
                                .small()
                                .label("继续编辑")
                                .on_click(move |_, window, cx| {
                                    on_canc_disc(EditorUiAction::CancelDiscard, window, cx);
                                }),
                        ),
                )
        } else {
            h_flex()
                .w_full()
                .px(px(14.0))
                .py(px(10.0))
                .gap(px(8.0))
                .items_center()
                .justify_between()
                .border_t_1()
                .border_color(border)
                .child(if editor.edit_idx.is_some() {
                    if editor.confirm_delete {
                        h_flex()
                            .gap(px(6.0))
                            .child(
                                Button::new("cmd-ed-del-confirm")
                                    .danger()
                                    .small()
                                    .label("确认删除")
                                    .on_click(move |_, window, cx| {
                                        on_conf_del(EditorUiAction::ConfirmDelete, window, cx);
                                    }),
                            )
                            .child(
                                Button::new("cmd-ed-del-cancel")
                                    .ghost()
                                    .small()
                                    .label("取消")
                                    .on_click(move |_, window, cx| {
                                        on_canc_del(EditorUiAction::CancelDelete, window, cx);
                                    }),
                            )
                            .into_any_element()
                    } else {
                        Button::new("cmd-ed-del")
                            .ghost()
                            .small()
                            .label("删除")
                            .text_color(color_error())
                            .on_click(move |_, window, cx| {
                                on_req_del(EditorUiAction::RequestDelete, window, cx);
                            })
                            .into_any_element()
                    }
                } else {
                    div().into_any_element()
                })
                .child(
                    Button::new("cmd-ed-save")
                        .primary()
                        .small()
                        .label("保存")
                        .on_click(move |_, window, cx| {
                            on_save(EditorUiAction::Save, window, cx);
                        }),
                )
        })
}

fn form_field(label: &'static str, input: impl IntoElement, muted: Hsla) -> impl IntoElement {
    v_flex()
        .w_full()
        .gap(px(4.0))
        .child(div().text_xs().text_color(muted).child(label))
        .child(div().w_full().child(input))
}
