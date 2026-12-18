use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::config::{ConnectionConfig, resolve_target};
use crate::connections::SavedConnection;
use crate::ui::theme::color_error;

#[derive(PartialEq, Eq)]
struct ConnSnapshot {
    name: String,
    host: String,
    port: String,
    user: String,
    password: String,
    key: String,
    script: String,
}

pub struct ConnectionEditorState {
    pub edit_idx: Option<usize>,
    pub name_input: Entity<InputState>,
    pub host_input: Entity<InputState>,
    pub port_input: Entity<InputState>,
    pub user_input: Entity<InputState>,
    pub password_input: Entity<InputState>,
    pub key_input: Entity<InputState>,
    pub script_input: Entity<InputState>,
    pub validation_error: Option<String>,
    pub confirm_delete: bool,
    pub confirm_discard: bool,
    initial: ConnSnapshot,
}

impl ConnectionEditorState {
    pub fn new_blank(
        defaults: &ConnectionConfig,
        prefill_host: Option<&str>,
        prefill_port: Option<u16>,
        prefill_user: Option<&str>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let host = prefill_host.unwrap_or("").to_string();
        let port = prefill_port.unwrap_or(defaults.default_port).to_string();
        let user = prefill_user
            .unwrap_or(defaults.username.as_str())
            .to_string();
        let initial = ConnSnapshot {
            name: String::new(),
            host: host.clone(),
            port: port.clone(),
            user: user.clone(),
            password: defaults.password.clone(),
            key: defaults.identity_file.clone(),
            script: defaults.login_script.clone(),
        };
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("例如：CBOX-25"));
        let host_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("主机或短码")
                .default_value(host)
        });
        let port_input = cx.new(|cx| InputState::new(window, cx).default_value(port));
        let user_input = cx.new(|cx| InputState::new(window, cx).default_value(user));
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .default_value(defaults.password.clone())
        });
        let key_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("可选私钥路径")
                .default_value(defaults.identity_file.clone())
        });
        let script_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("可选登录脚本路径")
                .default_value(defaults.login_script.clone())
        });
        name_input.update(cx, |i, cx| i.focus(window, cx));
        Self {
            edit_idx: None,
            name_input,
            host_input,
            port_input,
            user_input,
            password_input,
            key_input,
            script_input,
            validation_error: None,
            confirm_delete: false,
            confirm_discard: false,
            initial,
        }
    }

    pub fn from_saved(
        idx: usize,
        conn: &SavedConnection,
        defaults: &ConnectionConfig,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let port = conn.port.unwrap_or(defaults.default_port).to_string();
        let user = conn
            .username
            .clone()
            .unwrap_or_else(|| defaults.username.clone());
        let pass = conn
            .password
            .clone()
            .unwrap_or_else(|| defaults.password.clone());
        let key = conn
            .identity_file
            .clone()
            .unwrap_or_else(|| defaults.identity_file.clone());
        let script = conn
            .login_script
            .clone()
            .unwrap_or_else(|| defaults.login_script.clone());
        let initial = ConnSnapshot {
            name: conn.name.clone(),
            host: conn.host.clone(),
            port: port.clone(),
            user: user.clone(),
            password: pass.clone(),
            key: key.clone(),
            script: script.clone(),
        };
        let name_input = cx.new(|cx| InputState::new(window, cx).default_value(conn.name.clone()));
        let host_input = cx.new(|cx| InputState::new(window, cx).default_value(conn.host.clone()));
        let port_input = cx.new(|cx| InputState::new(window, cx).default_value(port));
        let user_input = cx.new(|cx| InputState::new(window, cx).default_value(user));
        let password_input =
            cx.new(|cx| InputState::new(window, cx).masked(true).default_value(pass));
        let key_input = cx.new(|cx| InputState::new(window, cx).default_value(key));
        let script_input = cx.new(|cx| InputState::new(window, cx).default_value(script));
        Self {
            edit_idx: Some(idx),
            name_input,
            host_input,
            port_input,
            user_input,
            password_input,
            key_input,
            script_input,
            validation_error: None,
            confirm_delete: false,
            confirm_discard: false,
            initial,
        }
    }

    pub fn is_dirty(&self, cx: &App) -> bool {
        let cur = ConnSnapshot {
            name: self.name_input.read(cx).value().to_string(),
            host: self.host_input.read(cx).value().to_string(),
            port: self.port_input.read(cx).value().to_string(),
            user: self.user_input.read(cx).value().to_string(),
            password: self.password_input.read(cx).value().to_string(),
            key: self.key_input.read(cx).value().to_string(),
            script: self.script_input.read(cx).value().to_string(),
        };
        cur != self.initial
    }

    pub fn build_saved(
        &self,
        defaults: &ConnectionConfig,
        existing: &[SavedConnection],
        cx: &App,
    ) -> Result<SavedConnection, String> {
        let name = self.name_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return Err("连接名称不能为空".to_string());
        }
        let dup = existing
            .iter()
            .enumerate()
            .any(|(i, c)| Some(i) != self.edit_idx && c.name.trim().eq_ignore_ascii_case(&name));
        if dup {
            return Err(format!("已存在同名连接: {name}"));
        }

        let raw_host = self.host_input.read(cx).value().trim().to_string();
        let port_str = self.port_input.read(cx).value().trim().to_string();
        let port: u16 = port_str
            .parse()
            .ok()
            .filter(|&p| p > 0)
            .ok_or_else(|| "端口必须为 1–65535 的整数".to_string())?;

        let resolved = resolve_target(&raw_host, &defaults.ip_prefix, port)?;
        let user = self.user_input.read(cx).value().trim().to_string();
        let password = self.password_input.read(cx).value().to_string();
        let identity_file = self.key_input.read(cx).value().trim().to_string();
        let login_script = self.script_input.read(cx).value().trim().to_string();

        Ok(SavedConnection {
            name,
            host: resolved.host,
            port: Some(resolved.port),
            username: Some(if user.is_empty() {
                resolved.username.unwrap_or_default()
            } else {
                user
            }),
            password: Some(password),
            identity_file: Some(identity_file),
            login_script: Some(login_script),
        })
    }
}

pub enum ConnectionUiAction {
    Save,
    Cancel,
    ConfirmDiscard,
    CancelDiscard,
    PickKeyFile,
    PickLoginScript,
    RequestDelete,
    ConfirmDelete,
    CancelDelete,
}

pub fn render_connection_editor<F>(
    editor: &ConnectionEditorState,
    on_action: F,
    cx: &App,
) -> impl IntoElement
where
    F: Fn(ConnectionUiAction, &mut Window, &mut App) + Clone + 'static,
{
    let theme = cx.theme();
    let fg = theme.foreground;
    let muted = theme.muted_foreground;
    let border = theme.border;

    let title = if editor.edit_idx.is_some() {
        "编辑连接"
    } else {
        "新建连接"
    };
    let on_cancel = on_action.clone();
    let on_save = on_action.clone();
    let on_key = on_action.clone();
    let on_script = on_action.clone();
    let on_req_del = on_action.clone();
    let on_conf_del = on_action.clone();
    let on_canc_del = on_action.clone();
    let on_conf_disc = on_action.clone();
    let on_canc_disc = on_action;

    v_flex()
        .size_full()
        .bg(theme.background)
        .child(
            h_flex()
                .w_full()
                .px(px(24.0))
                .py(px(14.0))
                .items_center()
                .justify_between()
                .bg(theme.secondary)
                .border_b_1()
                .border_color(border)
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(title),
                )
                .child(
                    Button::new("conn-ed-close")
                        .ghost()
                        .small()
                        .icon(LucideIcon::X)
                        .on_click(move |_, window, cx| {
                            on_cancel(ConnectionUiAction::Cancel, window, cx);
                        }),
                ),
        )
        .child(
            v_flex()
                .id("conn-ed-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .items_center()
                .p(px(32.0))
                .child(
                    v_flex()
                        .w_full()
                        .max_w(px(540.0))
                        .gap(px(14.0))
                        .child(conn_row(
                            "名称",
                            Input::new(&editor.name_input),
                            None,
                            muted,
                        ))
                        .child(conn_row(
                            "地址",
                            Input::new(&editor.host_input),
                            None,
                            muted,
                        ))
                        .child(conn_row(
                            "端口",
                            Input::new(&editor.port_input),
                            None,
                            muted,
                        ))
                        .child(conn_row(
                            "用户名",
                            Input::new(&editor.user_input),
                            None,
                            muted,
                        ))
                        .child(conn_row(
                            "密码",
                            Input::new(&editor.password_input).mask_toggle(),
                            None,
                            muted,
                        ))
                        .child(conn_row(
                            "私钥",
                            Input::new(&editor.key_input),
                            Some(
                                Button::new("conn-pick-key")
                                    .outline()
                                    .icon(LucideIcon::FolderOpen)
                                    .on_click(move |_, window, cx| {
                                        on_key(ConnectionUiAction::PickKeyFile, window, cx);
                                    })
                                    .into_any_element(),
                            ),
                            muted,
                        ))
                        .child(conn_row(
                            "登录脚本",
                            Input::new(&editor.script_input),
                            Some(
                                Button::new("conn-pick-script")
                                    .outline()
                                    .icon(LucideIcon::FolderOpen)
                                    .on_click(move |_, window, cx| {
                                        on_script(ConnectionUiAction::PickLoginScript, window, cx);
                                    })
                                    .into_any_element(),
                            ),
                            muted,
                        ))
                        .when_some(editor.validation_error.as_ref(), |col, err| {
                            col.child(div().text_sm().text_color(color_error()).child(err.clone()))
                        })
                        .child(if editor.confirm_discard {
                            h_flex()
                                .pt(px(12.0))
                                .w_full()
                                .items_center()
                                .justify_between()
                                .child(div().text_sm().text_color(muted).child("放弃未保存改动？"))
                                .child(
                                    h_flex()
                                        .gap(px(8.0))
                                        .child(
                                            Button::new("conn-disc-confirm")
                                                .danger()
                                                .label("放弃")
                                                .on_click(move |_, window, cx| {
                                                    on_conf_disc(
                                                        ConnectionUiAction::ConfirmDiscard,
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                        )
                                        .child(
                                            Button::new("conn-disc-cancel")
                                                .outline()
                                                .label("继续编辑")
                                                .on_click(move |_, window, cx| {
                                                    on_canc_disc(
                                                        ConnectionUiAction::CancelDiscard,
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                        ),
                                )
                        } else {
                            h_flex()
                                .pt(px(12.0))
                                .w_full()
                                .items_center()
                                .justify_between()
                                .child(if editor.edit_idx.is_some() {
                                    if editor.confirm_delete {
                                        h_flex()
                                            .gap(px(8.0))
                                            .child(
                                                Button::new("conn-del-confirm")
                                                    .danger()
                                                    .label("确认删除")
                                                    .on_click(move |_, window, cx| {
                                                        on_conf_del(
                                                            ConnectionUiAction::ConfirmDelete,
                                                            window,
                                                            cx,
                                                        );
                                                    }),
                                            )
                                            .child(
                                                Button::new("conn-del-cancel")
                                                    .outline()
                                                    .label("取消")
                                                    .on_click(move |_, window, cx| {
                                                        on_canc_del(
                                                            ConnectionUiAction::CancelDelete,
                                                            window,
                                                            cx,
                                                        );
                                                    }),
                                            )
                                            .into_any_element()
                                    } else {
                                        Button::new("conn-del")
                                            .ghost()
                                            .label("删除连接")
                                            .text_color(color_error())
                                            .on_click(move |_, window, cx| {
                                                on_req_del(
                                                    ConnectionUiAction::RequestDelete,
                                                    window,
                                                    cx,
                                                );
                                            })
                                            .into_any_element()
                                    }
                                } else {
                                    div().into_any_element()
                                })
                                .child(
                                    Button::new("conn-save")
                                        .primary()
                                        .label("保存连接")
                                        .on_click(move |_, window, cx| {
                                            on_save(ConnectionUiAction::Save, window, cx);
                                        }),
                                )
                        }),
                ),
        )
}

fn conn_row(
    label: &'static str,
    field: impl IntoElement,
    trailing: Option<AnyElement>,
    muted: Hsla,
) -> impl IntoElement {
    h_flex()
        .w_full()
        .gap(px(12.0))
        .items_center()
        .child(
            div()
                .w(px(72.0))
                .flex_shrink_0()
                .text_sm()
                .text_color(muted)
                .child(label),
        )
        .child(div().flex_1().min_w_0().child(field))
        .when_some(trailing, |row, el| row.child(el))
}
