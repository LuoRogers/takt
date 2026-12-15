# Takt Module Map (v1.2 — SSH Client Polish & Terminal Search)

一页纸索引：记录每个 `.rs` 文件的职责与公开接口签名。

## `src/main.rs`
- **职责**：程序入口、创建 `tokio` 多线程运行时、加载/生成 `config.toml` 与 `commands.toml`、Win11 暗色标题栏、字体回退、三阶炭灰去边框主题初始化及全局禁用 `selectable_labels`（消除静态文字误现 I-beam 光标）。

## `src/config.rs`
- **职责**：`config.toml`（`[connection]` 含 `identity_file` / `login_script` + `[transfer]`）向后兼容加载与热保存；短码/完整 IP/`[user@]host[:port]` 解析（拒绝 `0` 端口）、标签短显 `.25`、`workspace/ip_list.csv` 读取去重与单测。
- **公开接口**：`AppConfig` / `ConnectionConfig` / `TransferConfig` / `FirmwareLockInfo` / `ResolvedTarget` / `load_or_init` / `save` / `is_short_code_input` / `resolve_target` / `format_tab_label` / `load_ip_history_csv` / `parse_ip_history_csv`

## `src/commands.rs`
- **职责**：统一动作模型 `Action::Send` / `Action::Lua`、`commands.toml` 初始化与热保存、动态分组、关键字过滤与标星置顶稳定排序及单测。
- **公开接口**：`COMMANDS_FILE_NAME` / `Action` / `CommandItem` / `load_or_init` / `save` / `collect_groups` / `filter_commands` / `next_command_id`

## `src/echo_buffer.rs`
- **职责**：有界 128 KiB 环形 ANSI 清洗回显缓冲（跨包 UTF-8 保持）、可选实时会话日志落盘（`set_log_file` / `is_logging`，零额外解析开销）、事件驱动流式正则匹配（`tokio::sync::Notify`）与双触发 `CancelSignal` 及单测。
- **公开接口**：`CancelSignal` / `EchoMatch` / `AnsiStripState` / `EchoBuffer`（`push_bytes` / `mark` / `wait_for` / `set_log_file` / `is_logging`）/ `strip_ansi_into`

## `src/lua_runner.rs` & `src/lua_api.rs`
- **职责**：无头 `mlua`（Lua 5.4 vendored + async + send）执行器（200 指令步进急停钩子），注册 `term` / `xfer`（RAII 取消保护）/ `session` / `config` / `record`（并发锁 + RFC 4180 CSV 解析）/ `clipboard` / `ui` 宿主 API 与单测。

## `src/zmodem_util.rs` & `src/zmodem_bridge.rs`
- **职责**：ZModem 帧头探测、文件名清洗、`.tar.gz` 重名时间戳、流式 6 位短 SHA-256、委派调度 `dispatch_zmodem` 及基于 `zmodem2 0.7` 的流式大文件 `rz`/`sz` 引擎（保留 `trailing` 尾部字节防丢提示符、`std::thread::spawn` 非阻塞 `rfd`、10×CAN 急停恢复）。

## `src/ssh_transport.rs` & `src/ssh_session.rs`
- **职责**：`russh` 连接（10s 握手超时、2s 关闭超时、`15s×3` Keepalive 保活、可选 `identity_file` 公钥认证自动回退密码）、带去重标志的 60Hz 重绘节流、`SharedTerm` 网格锁、`EchoBuffer` 旁路喂入与实时日志开关、断线自动重连状态机与 ZModem 拦截委派。

## `src/ui/`
- `mod.rs`：UI 模块导出。
- `icons.rs`：统一抗锯齿矢量图标库（加号/关闭/上下箭头/三点/搜索/群发/滑块/电源/刷新/录制/急停/侧边栏/五角星/眼睛/文件夹/连接箭头/回底箭头/终端徽标/时钟）及 `icon_btn`。
- `widgets.rs`：商业级 UI 设计原语与色彩令牌（聚焦冷青高亮输入框 `input_frame`、发丝分隔线 `hairline_h`/`hairline_v`、品牌冷青主按钮 `primary_btn`、幽灵按钮 `ghost_btn`、现代滑动开关 `toggle_switch`、分段控制器 `segmented_two`、投影浮层 `popover_frame`、统一右键菜单项 `menu_item`、键帽 `kbd_chip`、微胶囊 `badge_pill` 与呼吸脉冲 `pulse_alpha`）。
- `welcome.rs`：空闲标签商业级欢迎页（矢量终端徽标、当前连接配置直达入口、居中快速连接输入条、2 列最近连接卡片与键帽快捷键速查）。
- `window_frame.rs`：无边框窗口框架控制（8 方向边缘/角落缩放与光标切换、非最大化 1px 外描边、标题栏拖拽与双击最大化、Windows 风格最小化/最大化还原/关闭矢量三键）。
- `app.rs`：`TaktApp` 主窗口骨架、多标签与快捷键（`Ctrl+Shift+F` 搜索、`Ctrl+Shift+L` 地址栏、`Ctrl+K` 命令、`Ctrl+T` 新建、`Ctrl+W` 关闭、`Ctrl+Tab`/`Ctrl+1..9` 切换、`F11` Zen）与配置热同步。
- `session_actions.rs`：`TabSession`（含单标签 `last_error` 与实时尺寸）、Login Hook 自动触发保护、单发/群发命令与 Lua 派发、`poll_all_tabs`、`stop_active`。
- `top_bar.rs` & `settings_popover.rs`：`38px` 合并栏（矢量品牌徽标、聚焦高亮短码地址栏与一键连接箭头、带投影的历史连接浮层、水平滚动标签条、激活底边高亮指示条、连接中呼吸脉冲点、独立矢量 `×` 与右键菜单）、带标题栏与现代滑动开关/矢量眼睛/文件夹图标的设置浮层（支持 `Ctrl+Enter` 保存）及异步 `FirmwareLockWatcher`。
- `status_bar.rs`：`26px` 常态 / `22px` Zen Mode / 原地 `ui.confirm` / `Lua · <脚本名>` + 叠加冷青进度条与暗红急停按钮，通过 `Sides::shrink_left` 隔离左右区，右侧集成 `cols×rows`、缩放重置、`REC` 录制胶囊、重连与断开矢量按钮。
- `cmd_panel.rs` & `cmd_editor.rs`：右侧可折叠抽屉（聚焦搜索框、固定尺寸防抖分组胶囊、矢量五角星、`RUN`/`LUA`/`↑N` 微胶囊、悬停独立 `↑`/`↓`/`···` 工具条与层级感知悬停）及带分段控制器、滑动开关、多行命令与多文件 `rz` 绑定的内联编辑器。
- `terminal.rs`、`term_render.rs`、`term_search.rs` & `term_codec.rs`：合批终端渲染器（短锁快照、连续背景与 ASCII run 合批、Bold-as-Bright、删除线、3px 滚动条、搜索匹配高亮）、`Ctrl+Shift+F` 回滚缓冲区搜索浮层、历史回看右下角「回到底部」悬浮胶囊、终端画布 `CursorIcon::Text` 光标、双击选词 / 三击选行、`Ctrl+=/−/0` 缩放、Windows 中文 IME、全套 xterm 修饰键编码、右键粘贴与 `Ctrl+C` 纯发 `SIGINT`。

## `scripts/`
- `login_sudo.lua` / `collect_ip.lua` / `batch_flash.lua`：开箱即用的自动化示例脚本。
