use std::path::Path;

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::setting::{
    NumberFieldOptions, SettingField, SettingGroup, SettingItem, SettingPage, Settings,
};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::*;

use crate::config::{AppConfig, CONFIG_FILE_NAME, CursorStyle, save};

pub struct GlobalConfigState {
    pub config: AppConfig,
    pub last_error: Option<String>,
    pub revision: u64,
}

impl Global for GlobalConfigState {}

impl GlobalConfigState {
    pub fn init(config: AppConfig, cx: &mut App) {
        cx.set_global(Self {
            config,
            last_error: None,
            revision: 0,
        });
    }

    pub fn update_and_save(cx: &mut App, mutate: impl FnOnce(&mut AppConfig)) {
        let mut next = cx.global::<Self>().config.clone();
        mutate(&mut next);
        match save(Path::new(CONFIG_FILE_NAME), &next) {
            Ok(()) => {
                let state = cx.global_mut::<Self>();
                state.config = next;
                state.last_error = None;
                state.revision = state.revision.wrapping_add(1);
            }
            Err(err) => {
                let state = cx.global_mut::<Self>();
                state.last_error = Some(err);
                state.revision = state.revision.wrapping_add(1);
            }
        }
    }
}

pub enum SettingsUiAction {
    Close,
    PickIdentityFile,
    PickLoginScript,
    PickDownloadDir,
    PickBatchFirmware,
}

pub fn render_settings_view<F>(on_action: F, cx: &App) -> impl IntoElement
where
    F: Fn(SettingsUiAction, &mut Window, &mut App) + Clone + 'static,
{
    let theme = cx.theme();
    let on_close = on_action.clone();
    let on_key = on_action.clone();
    let on_script = on_action.clone();
    let on_dl = on_action.clone();
    let on_fw = on_action;

    let connection_page = SettingPage::new("连接")
        .default_open(true)
        .group(
            SettingGroup::new()
                .title("默认目标与凭据")
                .item(SettingItem::new(
                    "网段短码前缀",
                    SettingField::input(
                        |cx: &App| {
                            cx.global::<GlobalConfigState>()
                                .config
                                .connection
                                .ip_prefix
                                .clone()
                                .into()
                        },
                        |val: SharedString, cx: &mut App| {
                            GlobalConfigState::update_and_save(cx, |cfg| {
                                cfg.connection.ip_prefix = val.to_string();
                            });
                        },
                    ),
                ))
                .item(SettingItem::new(
                    "默认端口",
                    SettingField::number_input(
                        NumberFieldOptions {
                            min: 1.0,
                            max: 65535.0,
                            step: 1.0,
                        },
                        |cx: &App| {
                            f64::from(
                                cx.global::<GlobalConfigState>()
                                    .config
                                    .connection
                                    .default_port,
                            )
                        },
                        |val: f64, cx: &mut App| {
                            let port = val.round().clamp(1.0, 65535.0) as u16;
                            GlobalConfigState::update_and_save(cx, |cfg| {
                                cfg.connection.default_port = port;
                            });
                        },
                    ),
                ))
                .item(SettingItem::new(
                    "用户名",
                    SettingField::input(
                        |cx: &App| {
                            cx.global::<GlobalConfigState>()
                                .config
                                .connection
                                .username
                                .clone()
                                .into()
                        },
                        |val: SharedString, cx: &mut App| {
                            GlobalConfigState::update_and_save(cx, |cfg| {
                                cfg.connection.username = val.to_string();
                            });
                        },
                    ),
                ))
                .item(SettingItem::new(
                    "密码",
                    SettingField::input(
                        |cx: &App| {
                            cx.global::<GlobalConfigState>()
                                .config
                                .connection
                                .password
                                .clone()
                                .into()
                        },
                        |val: SharedString, cx: &mut App| {
                            GlobalConfigState::update_and_save(cx, |cfg| {
                                cfg.connection.password = val.to_string();
                            });
                        },
                    ),
                ))
                .item(SettingItem::new(
                    "私钥文件",
                    SettingField::render(move |_, _, cx| {
                        let current = cx
                            .global::<GlobalConfigState>()
                            .config
                            .connection
                            .identity_file
                            .clone();
                        let on_pick = on_key.clone();
                        path_picker_row("set-pick-key", current, cx, move |w, cx| {
                            on_pick(SettingsUiAction::PickIdentityFile, w, cx);
                        })
                    }),
                ))
                .item(SettingItem::new(
                    "登录脚本",
                    SettingField::render(move |_, _, cx| {
                        let current = cx
                            .global::<GlobalConfigState>()
                            .config
                            .connection
                            .login_script
                            .clone();
                        let on_pick = on_script.clone();
                        path_picker_row("set-pick-script", current, cx, move |w, cx| {
                            on_pick(SettingsUiAction::PickLoginScript, w, cx);
                        })
                    }),
                )),
        )
        .group(
            SettingGroup::new()
                .title("断线重连")
                .item(SettingItem::new(
                    "自动重连",
                    SettingField::switch(
                        |cx: &App| {
                            cx.global::<GlobalConfigState>()
                                .config
                                .connection
                                .auto_reconnect
                        },
                        |val: bool, cx: &mut App| {
                            GlobalConfigState::update_and_save(cx, |cfg| {
                                cfg.connection.auto_reconnect = val;
                            });
                        },
                    ),
                ))
                .item(SettingItem::new(
                    "重连间隔 (秒)",
                    SettingField::number_input(
                        NumberFieldOptions {
                            min: 1.0,
                            max: 60.0,
                            step: 1.0,
                        },
                        |cx: &App| {
                            cx.global::<GlobalConfigState>()
                                .config
                                .connection
                                .reconnect_interval_secs as f64
                        },
                        |val: f64, cx: &mut App| {
                            let secs = val.round().clamp(1.0, 60.0) as u64;
                            GlobalConfigState::update_and_save(cx, |cfg| {
                                cfg.connection.reconnect_interval_secs = secs;
                            });
                        },
                    ),
                )),
        );

    let terminal_page = SettingPage::new("终端").group(
        SettingGroup::new()
            .title("显示与交互")
            .item(SettingItem::new(
                "字体大小",
                SettingField::number_input(
                    NumberFieldOptions {
                        min: 10.0,
                        max: 24.0,
                        step: 0.5,
                    },
                    |cx: &App| {
                        f64::from(cx.global::<GlobalConfigState>().config.terminal.font_size)
                    },
                    |val: f64, cx: &mut App| {
                        let sz = (val as f32).clamp(10.0, 24.0);
                        GlobalConfigState::update_and_save(cx, |cfg| {
                            cfg.terminal.font_size = sz;
                        });
                    },
                ),
            ))
            .item(SettingItem::new(
                "行高倍数",
                SettingField::number_input(
                    NumberFieldOptions {
                        min: 1.0,
                        max: 1.8,
                        step: 0.05,
                    },
                    |cx: &App| {
                        f64::from(cx.global::<GlobalConfigState>().config.terminal.line_height)
                    },
                    |val: f64, cx: &mut App| {
                        let lh = (val as f32).clamp(1.0, 1.8);
                        GlobalConfigState::update_and_save(cx, |cfg| {
                            cfg.terminal.line_height = lh;
                        });
                    },
                ),
            ))
            .item(SettingItem::new(
                "光标样式",
                SettingField::dropdown(
                    vec![
                        ("block".into(), "块状".into()),
                        ("bar".into(), "竖线".into()),
                        ("underline".into(), "下划线".into()),
                    ],
                    |cx: &App| match cx
                        .global::<GlobalConfigState>()
                        .config
                        .terminal
                        .cursor_style
                    {
                        CursorStyle::Block => "block".into(),
                        CursorStyle::Bar => "bar".into(),
                        CursorStyle::Underline => "underline".into(),
                    },
                    |val: SharedString, cx: &mut App| {
                        let style = match val.as_ref() {
                            "bar" => CursorStyle::Bar,
                            "underline" => CursorStyle::Underline,
                            _ => CursorStyle::Block,
                        };
                        GlobalConfigState::update_and_save(cx, |cfg| {
                            cfg.terminal.cursor_style = style;
                        });
                    },
                ),
            ))
            .item(SettingItem::new(
                "划选自动复制",
                SettingField::switch(
                    |cx: &App| {
                        cx.global::<GlobalConfigState>()
                            .config
                            .terminal
                            .copy_on_select
                    },
                    |val: bool, cx: &mut App| {
                        GlobalConfigState::update_and_save(cx, |cfg| {
                            cfg.terminal.copy_on_select = val;
                        });
                    },
                ),
            ))
            .item(SettingItem::new(
                "右键直接粘贴",
                SettingField::switch(
                    |cx: &App| {
                        cx.global::<GlobalConfigState>()
                            .config
                            .terminal
                            .right_click_paste
                    },
                    |val: bool, cx: &mut App| {
                        GlobalConfigState::update_and_save(cx, |cfg| {
                            cfg.terminal.right_click_paste = val;
                        });
                    },
                ),
            )),
    );

    let grid_page = SettingPage::new("平铺").group(
        SettingGroup::new()
            .title("网格参数")
            .item(SettingItem::new(
                "窗格间距 (px)",
                SettingField::number_input(
                    NumberFieldOptions {
                        min: 1.0,
                        max: 6.0,
                        step: 1.0,
                    },
                    |cx: &App| f64::from(cx.global::<GlobalConfigState>().config.grid.gap_px),
                    |val: f64, cx: &mut App| {
                        let gap = (val as f32).clamp(1.0, 6.0);
                        GlobalConfigState::update_and_save(cx, |cfg| {
                            cfg.grid.gap_px = gap;
                        });
                    },
                ),
            ))
            .item(SettingItem::new(
                "平铺字号缩减",
                SettingField::number_input(
                    NumberFieldOptions {
                        min: 0.0,
                        max: 6.0,
                        step: 0.5,
                    },
                    |cx: &App| {
                        f64::from(
                            cx.global::<GlobalConfigState>()
                                .config
                                .grid
                                .compact_font_delta,
                        )
                    },
                    |val: f64, cx: &mut App| {
                        let delta = (val as f32).clamp(0.0, 6.0);
                        GlobalConfigState::update_and_save(cx, |cfg| {
                            cfg.grid.compact_font_delta = delta;
                        });
                    },
                ),
            ))
            .item(SettingItem::new(
                "平铺刷新率 (Hz)",
                SettingField::number_input(
                    NumberFieldOptions {
                        min: 10.0,
                        max: 60.0,
                        step: 5.0,
                    },
                    |cx: &App| cx.global::<GlobalConfigState>().config.grid.refresh_hz as f64,
                    |val: f64, cx: &mut App| {
                        let hz = val.round().clamp(10.0, 60.0) as u64;
                        GlobalConfigState::update_and_save(cx, |cfg| {
                            cfg.grid.refresh_hz = hz;
                        });
                    },
                ),
            ))
            .item(SettingItem::new(
                "显示空槽新建入口",
                SettingField::switch(
                    |cx: &App| cx.global::<GlobalConfigState>().config.grid.show_add_slot,
                    |val: bool, cx: &mut App| {
                        GlobalConfigState::update_and_save(cx, |cfg| {
                            cfg.grid.show_add_slot = val;
                        });
                    },
                ),
            )),
    );

    let transfer_page = SettingPage::new("传输").group(
        SettingGroup::new()
            .title("ZModem 与批次锁定")
            .item(SettingItem::new(
                "sz 下载目录",
                SettingField::render(move |_, _, cx| {
                    let current = cx
                        .global::<GlobalConfigState>()
                        .config
                        .transfer
                        .sz_download_dir
                        .clone();
                    let on_pick = on_dl.clone();
                    path_picker_row("set-pick-dl", current, cx, move |w, cx| {
                        on_pick(SettingsUiAction::PickDownloadDir, w, cx);
                    })
                }),
            ))
            .item(SettingItem::new(
                "批次锁定开关",
                SettingField::switch(
                    |cx: &App| {
                        cx.global::<GlobalConfigState>()
                            .config
                            .transfer
                            .batch_lock_enabled
                    },
                    |val: bool, cx: &mut App| {
                        GlobalConfigState::update_and_save(cx, |cfg| {
                            cfg.transfer.batch_lock_enabled = val;
                        });
                    },
                ),
            ))
            .item(SettingItem::new(
                "批次锁定文件",
                SettingField::render(move |_, _, cx| {
                    let current = cx
                        .global::<GlobalConfigState>()
                        .config
                        .transfer
                        .batch_firmware
                        .clone();
                    let on_pick = on_fw.clone();
                    path_picker_row("set-pick-fw", current, cx, move |w, cx| {
                        on_pick(SettingsUiAction::PickBatchFirmware, w, cx);
                    })
                }),
            )),
    );

    let shortcuts_page = SettingPage::new("快捷键").group(
        SettingGroup::new()
            .title("常用快捷键")
            .item(shortcut_item("地址栏", "ctrl-shift-l"))
            .item(shortcut_item("命令搜索", "ctrl-k"))
            .item(shortcut_item("终端搜索", "ctrl-shift-f"))
            .item(shortcut_item("复制选区", "ctrl-shift-c"))
            .item(shortcut_item("粘贴剪贴板", "ctrl-shift-v"))
            .item(shortcut_item("新建标签", "ctrl-t"))
            .item(shortcut_item("关闭标签", "ctrl-w"))
            .item(shortcut_item("极简模式", "f11"))
            .item(shortcut_item("平铺视图", "alt-g"))
            .item(shortcut_item("Lua 日志", "ctrl-shift-j"))
            .item(shortcut_item("打开/关闭设置", "ctrl-,")),
    );

    v_flex()
        .size_full()
        .bg(theme.background)
        .child(
            h_flex()
                .w_full()
                .px(px(20.0))
                .py(px(12.0))
                .items_center()
                .justify_between()
                .bg(theme.secondary)
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child("设置"),
                )
                .child(
                    Button::new("settings-close")
                        .ghost()
                        .small()
                        .icon(LucideIcon::X)
                        .on_click(move |_, window, cx| {
                            on_close(SettingsUiAction::Close, window, cx);
                        }),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .child(Settings::new("takt-settings").pages(vec![
                    connection_page,
                    terminal_page,
                    grid_page,
                    transfer_page,
                    shortcuts_page,
                ])),
        )
}

fn shortcut_item(name: &'static str, keystroke_str: &'static str) -> SettingItem {
    SettingItem::new(
        name,
        SettingField::render(move |_, _, _| match Keystroke::parse(keystroke_str) {
            Ok(ks) => Kbd::new(ks).into_any_element(),
            Err(_) => div().text_xs().child(keystroke_str).into_any_element(),
        }),
    )
}

fn path_picker_row(
    id: &'static str,
    current: String,
    cx: &App,
    on_pick: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let theme = cx.theme();
    let is_empty = current.trim().is_empty();
    let display = if is_empty {
        "未设置".to_string()
    } else {
        current
    };
    let text_color = if is_empty {
        theme.muted_foreground
    } else {
        theme.foreground
    };
    h_flex()
        .gap(px(8.0))
        .items_center()
        .max_w(px(300.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .text_color(text_color)
                .truncate()
                .child(display),
        )
        .child(
            Button::new(id)
                .outline()
                .small()
                .icon(LucideIcon::FolderOpen)
                .on_click(move |_, window, cx| {
                    on_pick(window, cx);
                }),
        )
        .into_any_element()
}
