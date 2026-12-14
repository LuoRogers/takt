# Takt Module Map (Stage 4: Silent ZModem & Batch Firmware Lock)

一页纸索引：记录每个 `.rs` 文件的职责与公开接口签名（开工前先读此图）。

## `src/main.rs`（200 行）
- **职责**：程序入口、创建 `tokio` 多线程运行时、加载/生成 `config.toml` 与 `commands.toml`、应用 Win11 暗色标题栏（`DWMWA_USE_IMMERSIVE_DARK_MODE`）、配置等宽与中文回退字体、初始化三阶炭灰去边框 `egui::Visuals`。
- **公开接口**：无（二进制入口 `fn main() -> eframe::Result`）。

## `src/config.rs`（348 行）
- **职责**：`config.toml`（`[connection]` + `[transfer]`）自动初始化、向后兼容加载与热保存；网段短码 / 完整 IP / `[user@]host[:port]` 解析、标签短显 `.25`、`workspace/ip_list.csv` 历史读取去重与单测。
- **公开接口**：
  - `pub const CONFIG_FILE_NAME` / `IP_HISTORY_CSV_PATH`
  - `pub struct AppConfig` / `ConnectionConfig` / `TransferConfig` / `FirmwareLockInfo` / `ResolvedTarget`
  - `pub fn load_or_init` / `save` / `is_short_code_input` / `resolve_target` / `format_tab_label` / `load_ip_history_csv` / `parse_ip_history_csv`

## `src/commands.rs`（255 行）
- **职责**：统一动作模型 `Action::Send` / `Action::Lua`、`commands.toml` 默认初始化与热保存、动态分组提取、不区分大小写多词过滤与标星置顶稳定排序及单测。
- **公开接口**：
  - `pub const COMMANDS_FILE_NAME` / `pub enum Action` / `pub struct CommandItem`
  - `pub fn load_or_init` / `save` / `collect_groups` / `filter_commands` / `next_command_id`

## `src/zmodem_util.rs`（268 行）
- **职责**：ZModem 纯函数与传输数据结构：跨包帧头嗅探（`ZRQINIT` / `ZRINIT`）、标准取消序列 `ZMODEM_CANCEL_SEQ`、UTF-8 容错文件名清洗与防路径穿越、重名 `_YYYYMMDD_HHMMSS`（支持 `.tar.gz` 复合扩展名）、64 KiB 流式 6 位短 SHA-256、进度节流器 `SpeedTracker` 及边界单测。
- **公开接口**：
  - `pub const ZMODEM_CANCEL_SEQ` / `pub enum ZmodemTrigger` / `TransferDirection` / `TransferOutcome` / `pub struct TransferProgress`
  - `pub fn detect_zmodem_trigger` / `sanitize_filename` / `split_stem_and_ext` / `resolve_unique_path` / `compute_short_sha256`

## `src/zmodem_bridge.rs`（493 行）
- **职责**：基于 `zmodem2 0.7` 无 I/O 状态机的流式大文件收发引擎：`run_zmodem_receive`（`sz` 静默平铺直写硬盘）与 `run_zmodem_send`（批次锁包 / 预留路径直传，否则 `spawn_blocking` 调 `rfd` 非阻塞多选）；监听 `Ctrl+C` / `UiCmd::CancelTransfer` 立即中止并发送 `ZMODEM_CANCEL_SEQ` 复位终端。
- **公开接口**：
  - `pub use crate::zmodem_util::{TransferDirection, TransferOutcome, TransferProgress}`
  - `pub(crate) async fn run_zmodem_receive(...) -> TransferOutcome`
  - `pub(crate) async fn run_zmodem_send(...) -> TransferOutcome`

## `src/ssh_transport.rs`（373 行）
- **职责**：底层 `russh` 连接建立、可中断握手 `connect_interruptible`、连接关闭、`SharedTerm` / `TermEventProxy` / `TermSize` 网格锁、60Hz 重绘节流器 `RepaintThrottle`、ZModem 滑窗嗅探 `sniff_and_feed` 与快照发布辅助函数。
- **公开接口**：
  - `pub struct TermEventProxy` / `pub type SharedTerm` / `pub fn lock_term` / `pub struct TermSize`（同时由 `ssh_session` 重导出）
  - `pub(crate) struct ActiveConnection` / `WorkerCtx` / `ReconnectWait` / `RepaintThrottle` / `enum ConnectOutcome`

## `src/ssh_session.rs`（488 行）
- **职责**：异步 SSH 会话生命周期、断线自动重连状态机（`tokio::select!`）、ZModem 帧头接管委派、`Drop` 自动发送 `UiCmd::Shutdown` 防止关标签泄漏。
- **公开接口**：
  - `pub use crate::ssh_transport::{SharedTerm, TermEventProxy, TermSize, lock_term}`
  - `pub struct ConnectParams` / `pub enum UiCmd`（含 `UpdateTransferConfig` / `SendZmodemFile` / `CancelTransfer`）/ `pub enum SessionState` / `pub struct SessionSnapshot`（含 `transfer` / `transfer_notice`）
  - `pub struct SshSessionHandle`：`spawn` / `term` / `snapshot` / `connect` / `reconnect_now` / `disconnect` / `send_bytes` / `resize` / `update_transfer_config` / `cancel_transfer` / `shutdown`

## `src/ui/mod.rs`（8 行）
- **职责**：UI 子模块导出（`app`、`cmd_editor`、`cmd_panel`、`settings_popover`、`status_bar`、`term_codec`、`terminal`、`top_bar`）。

## `src/ui/settings_popover.rs`（328 行）
- **职责**：`⚙` 无边框设置轻浮层（编辑 `[connection]` 与 `[transfer]`，后台线程调 `rfd` 选择 `sz` 下载目录与固件包）以及异步一次性固件哈希监听器 `FirmwareLockWatcher`（绝不在渲染帧内读盘哈希）。
- **公开接口**：
  - `pub struct ConfigDraft` / `pub struct FirmwareLockWatcher` / `pub fn show_settings_popover`

## `src/ui/top_bar.rs`（315 行）
- **职责**：顶部 `34px` 合并栏：左起 `Takt` + 短码输入框与 `▾` 历史下拉 + 状态圆点多标签（`.25` 短显、中键/`×` 关闭、`+` 新建）+ 右侧 `◫` 抽屉折叠按钮与 `⚙` 设置浮层入口。
- **公开接口**：
  - 主题与语义色常量 / `pub use settings_popover::ConfigDraft` / `pub struct TabVisual` / `pub enum TopBarAction` / `pub fn show_top_bar`

## `src/ui/status_bar.rs`（290 行）
- **职责**：通栏底部状态栏：常态 `24px`（含 `2px` 冷青竖线 + `Locked: <文件名> | <短SHA256>`、`Broadcast` 琥珀标、悬停预览、微反馈与微按钮）、Zen Mode `20px`、以及传输态原地变形（顶边 `2px` 冷青进度条 + MB/百分比/速率 + 右侧暗红 `STOP` 急停按钮）。
- **公开接口**：
  - `pub enum StatusBarAction { None, Reconnect, Disconnect, StopTransfer }`
  - `pub fn show_status_bar(...) -> StatusBarAction`

## `src/ui/cmd_panel.rs`（368 行）& `src/ui/cmd_editor.rs`（202 行）
- **职责**：右侧可折叠命令抽屉（`Ctrl+K` 搜索、上下键/回车/Esc、分组胶囊、`((•))` 群发开关、高密度单行列表）与无边框内联增删改表单。
- **公开接口**：`CmdPanelState` / `CmdPanelAction` / `CmdPanelOutput` / `show_cmd_panel` / `CmdEditorDraft` / `EditorOutcome` / `show_inline_editor`

## `src/ui/app.rs`（500 行）
- **职责**：`TaktApp` 主骨架：多标签会话管理、全局快捷键、命令单发/群发、配置热同步、固件哈希异步监听与 ZModem 传输结果静默反馈。
- **公开接口**：`pub use top_bar::{BG_BAR, BG_HOVER}` / `pub struct TaktApp`（`new` + `eframe::App`）

## `src/ui/terminal.rs`（437 行）& `src/ui/term_codec.rs`（207 行）
- **职责**：`alacritty_terminal` 网格绘制、滚轮翻页、划选自动复制、右键粘贴、`Ctrl+C` 纯发 `SIGINT`、ANSI 调色板与按键/粘贴编码单测。
- **公开接口**：`TerminalOutcome` / `TerminalView` / `BG_CANVAS` / `format_paste_bytes` / `encode_key` / `resolve_color` / `dim_color`
