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
- `app.rs`：`TaktApp` 主窗口骨架、多标签与快捷键（`Ctrl+Shift+F` 搜索、`Ctrl+Shift+L` 地址栏、`Ctrl+K` 命令、`Ctrl+T` 新建、`Ctrl+W` 关闭、`Ctrl+Tab`/`Ctrl+1..9` 切换、`F11` Zen）、空闲标签快捷连接视图与配置热同步。
- `session_actions.rs`：`TabSession`（含单标签 `last_error` 与实时尺寸）、Login Hook 自动触发保护、单发/群发命令与 Lua 派发、`poll_all_tabs`、`stop_active`。
- `top_bar.rs` & `settings_popover.rs`：`34px` 合并栏（水平滚动标签条、独立无遮挡矢量 `×` 关闭按钮、标签右键菜单「复制/重连/清屏/关闭其他/关闭」、地址栏前缀 `Text` 光标与悬停提示）、`⚙` 投影浮层（含 `SSH Key` 路径选择、密码显隐、自绘矢量 `toggle_checkbox`、`Esc` 消费与异步 `FirmwareLockWatcher`）。
- `status_bar.rs`：`24px` 常态 / `20px` Zen Mode / 原地 `ui.confirm` / `Lua · <脚本名>` + 叠加冷青进度条与暗红 `STOP` 急停按钮，右侧集成终端行列尺寸（`cols×rows`）、可点击重置的缩放比例与一键 `Log` 会话录制开关。
- `cmd_panel.rs` & `cmd_editor.rs`：右侧可折叠抽屉（层级感知悬停防跨弹层光标穿透、`Ctrl+K` 键盘流自动滚动可见、星标同步编辑器草稿、群发保护）及卡片式内联编辑器。
- `terminal.rs`、`term_render.rs`、`term_search.rs` & `term_codec.rs`：合批终端渲染器（短锁快照、连续背景与 ASCII run 合批、Bold-as-Bright、删除线、3px 滚动条、搜索匹配高亮）、`Ctrl+Shift+F` 回滚缓冲区搜索浮层、终端画布 `CursorIcon::Text` 光标、双击选词 / 三击选行、`Ctrl+=/−/0` 缩放、Windows 中文 IME、全套 xterm 修饰键编码、右键粘贴与 `Ctrl+C` 纯发 `SIGINT`。

## `scripts/`
- `login_sudo.lua` / `collect_ip.lua` / `batch_flash.lua`：开箱即用的自动化示例脚本。
