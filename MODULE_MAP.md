# Takt Module Map (v1.0 — Stage 5 Complete)

一页纸索引：记录每个 `.rs` 文件的职责与公开接口签名（全工程单文件 ≤ 500 行）。

## `src/main.rs`（203 行）
- **职责**：程序入口、创建 `tokio` 多线程运行时、加载/生成 `config.toml` 与 `commands.toml`、Win11 暗色标题栏、字体回退与三阶炭灰去边框主题初始化。

## `src/config.rs`（352 行）
- **职责**：`config.toml`（`[connection]` 含 `login_script` + `[transfer]`）向后兼容加载与热保存；短码/完整 IP/`[user@]host[:port]` 解析、标签短显 `.25`、`workspace/ip_list.csv` 读取去重与单测。
- **公开接口**：`AppConfig` / `ConnectionConfig` / `TransferConfig` / `FirmwareLockInfo` / `ResolvedTarget` / `load_or_init` / `save` / `is_short_code_input` / `resolve_target` / `format_tab_label` / `load_ip_history_csv` / `parse_ip_history_csv`

## `src/commands.rs`（255 行）
- **职责**：统一动作模型 `Action::Send` / `Action::Lua`、`commands.toml` 初始化与热保存、动态分组、关键字过滤与标星置顶稳定排序及单测。
- **公开接口**：`COMMANDS_FILE_NAME` / `Action` / `CommandItem` / `load_or_init` / `save` / `collect_groups` / `filter_commands` / `next_command_id`

## `src/echo_buffer.rs`（292 行）
- **职责**：有界 128 KiB 环形 ANSI 清洗回显缓冲、事件驱动流式正则匹配（`tokio::sync::Notify`，零轮询 `sleep`）与轻量双触发 `CancelSignal`（`AtomicBool` + `watch`），含 ANSI 剥离、游标重置、跨分包匹配与超时单测。
- **公开接口**：`CancelSignal` / `EchoMatch` / `AnsiStripState` / `EchoBuffer`（`push_bytes` / `mark` / `wait_for`）/ `strip_ansi_into`

## `src/lua_runner.rs`（219 行）
- **职责**：无头 `mlua`（Lua 5.4 vendored + async + send）执行器，挂载 `set_hook` 指令计数急停钩子（200 指令步进，毫秒级强杀 `while true do end` 死循环），管理 `LuaUiState`、`PendingConfirm` 与 `Drop` 自动急停，含死循环强杀单测。
- **公开接口**：`CancelSignal` / `LuaUiState` / `PendingConfirm` / `ConfirmSlot` / `LuaRunHandle`（`spawn` / `ui_state` / `script_path` / `pending_confirm_message` / `answer_confirm` / `take_history_dirty` / `take_finished` / `stop`）

## `src/lua_api.rs`（433 行）
- **职责**：注册 `SPEC.md` 最小无头宿主 API：`term.{send,send_line,mark,wait_for,sleep}`、`xfer.{rz_file,sz_save}`、`session.{ip,wait_reconnect}`、`config.get`、`record.append_csv`（去重追加 ISO 时间戳并通知刷新历史）、`clipboard.set`、`ui.{status,confirm}`，含 CSV 去重单测。
- **公开接口**：`pub fn append_csv_dedup(path: &Path, dedup_key: &str, cols: &[String]) -> Result<bool, String>`、`pub(crate) struct HostContext` / `register_host_apis`

## `src/zmodem_util.rs`（428 行）& `src/zmodem_bridge.rs`（498 行）
- **职责**：ZModem 帧头探测、文件名清洗、`.tar.gz` 重名时间戳、流式 6 位短 SHA-256、委派调度 `dispatch_zmodem` 及基于 `zmodem2 0.7` 的流式大文件 `rz`/`sz` 引擎（支持批次锁包、Lua 指定路径/文件名、`rfd` 非阻塞多选与 10×CAN 急停恢复）。
- **公开接口**：`ZMODEM_CANCEL_SEQ` / `ZmodemTrigger` / `TransferDirection` / `TransferOutcome` / `TransferProgress` / `detect_zmodem_trigger` / `sanitize_filename` / `resolve_unique_path` / `compute_short_sha256`

## `src/ssh_transport.rs`（442 行）& `src/ssh_session.rs`（486 行）
- **职责**：`russh` 连接与可中断握手、60Hz 重绘节流、`SharedTerm` 网格锁、`EchoBuffer` 旁路喂入、`SessionBridge`、断线自动重连状态机（`connected_epoch` 驱动 Login Hook 与 `wait_reconnect`）及 ZModem 拦截委派。
- **公开接口**：`ConnectParams` / `UiCmd` / `SessionState` / `SessionSnapshot` / `SessionBridge` / `SharedTerm` / `TermEventProxy` / `TermSize` / `lock_term` / `SshSessionHandle`

## `src/ui/`
- `mod.rs`（9 行）：UI 模块导出。
- `app.rs`（486 行）：`TaktApp` 主窗口骨架、多标签与快捷键管理、配置热同步。
- `session_actions.rs`（210 行）：`TabSession`、Login Hook 自动触发、单发/群发命令与 Lua 派发、`poll_all_tabs`、`stop_active`。
- `top_bar.rs`（385 行）& `settings_popover.rs`（481 行）：`34px` 合并栏（矢量下拉箭头与侧栏折叠图标、占位提示、悬停提示与手型光标）、多标签圆点条、`⚙` 投影浮层（`340px` 分区排版、`Show/Hide` 密码切换、自绘矢量 `toggle_checkbox`、点击外部自动收起）与异步 `FirmwareLockWatcher`。
- `status_bar.rs`（383 行）：`24px` 常态 / `20px` Zen Mode / 原地 `ui.confirm`（`[Confirm]` `[Cancel]`）/ `Lua · <脚本名>` + 叠加冷青进度条与暗红 `STOP` 急停按钮。
- `cmd_panel.rs`（433 行）& `cmd_editor.rs`（247 行）：右侧可折叠抽屉（`284px` 宽 + `1px` 分隔线、`30px` 舒适行距、`Ctrl+K` 含空搜索词高亮与清空按钮、分组与工具区防碰撞、稳定悬停编辑、全部按钮悬停提示与手型光标）及带自绘复选框的卡片式内联编辑器。
- `terminal.rs`（500 行）& `term_codec.rs`（207 行）：`alacritty_terminal` 网格渲染（锁焦过滤防 `Tab`/方向键/`Esc` 失焦、聚焦反色实心/失焦空心光标、历史翻页 3px 滚动条）、划选复制、右键粘贴自动聚焦、`Ctrl+V` 去重、`Ctrl+C` 纯发 `SIGINT` 及 ANSI 调色板与单测。

## `scripts/`
- `login_sudo.lua` / `collect_ip.lua` / `batch_flash.lua`：开箱即用产线工序示例脚本。
