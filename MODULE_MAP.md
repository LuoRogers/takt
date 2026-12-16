# Takt Module Map

一页纸索引：记录每个 `.rs` 文件的职责与公开接口签名。

## `src/main.rs`
- **职责**：程序入口、便携工作目录统一（`ensure_portable_cwd`）、创建 `tokio` 多线程运行时、加载/生成 `config.toml` 与 `commands.toml`、无边框窗口与 Win11 圆角/暗色属性、字体回退、三阶炭灰去边框主题初始化及全局禁用 `selectable_labels`。

## `src/config.rs`
- **职责**：`config.toml`（`[connection]` + `[terminal]` 字号/行高/光标样式/复制粘贴 + `[grid]` 间距/字号缩减/刷新率/空槽 + `[transfer]`）向后兼容加载与热保存；短码/完整 IP/`[user@]host[:port]` 解析（拒绝 `0` 端口）、标签短显 `.25`、`workspace/ip_list.csv` 读取去重与单测。
- **公开接口**：`AppConfig` / `ConnectionConfig` / `TerminalConfig` / `CursorStyle` / `GridConfig` / `TransferConfig` / `FirmwareLockInfo` / `ResolvedTarget` / `load_or_init` / `save` / `is_short_code_input` / `resolve_target` / `format_tab_label` / `load_ip_history_csv` / `parse_ip_history_csv`

## `src/commands.rs`
- **职责**：统一动作模型 `Action::Send` / `Action::Lua`、`commands.toml` 初始化与热保存、动态分组、关键字过滤与标星置顶稳定排序及单测。
- **公开接口**：`COMMANDS_FILE_NAME` / `Action` / `CommandItem` / `load_or_init` / `save` / `collect_groups` / `filter_commands` / `next_command_id`

## `src/echo_buffer.rs`
- **职责**：有界 128 KiB 环形 ANSI 清洗回显缓冲（跨包 UTF-8 保持）、可选实时会话日志落盘（`set_log_file` / `is_logging`，零额外解析开销）、事件驱动单/多正则流式匹配（`wait_for` / `wait_for_any` / `read_since_mark`）与双触发 `CancelSignal` 及单测。
- **公开接口**：`CancelSignal` / `EchoMatch` / `AnsiStripState` / `EchoBuffer`（`push_bytes` / `mark` / `read_since_mark` / `wait_for` / `wait_for_any` / `set_log_file` / `is_logging`）/ `strip_ansi_into`

## `src/lua_runner.rs` & `src/lua_api.rs`
- **职责**：无头 `mlua`（Lua 5.4 vendored + async + send）执行器（200 指令步进急停钩子）与有界结构化日志缓冲（`LuaLogBuffer` / `LuaLogEntry`，同时捕获 `ui.status`、`print` 与结束态）；注册正交宿主 API：`term`（含基于 SSH 原生独立 `exec` 通道且支持原生 `stdin` 管道的零改写 `exec` / 多分支 `expect` / `read` / `ctrl_c`）/ `fs`（`write`、`append`、`append_unique` 通过进程内短锁串行；`append_unique(path, key, line)` 按简单 CSV 第 2 列精确去重）/ `re`（Rust 正则）/ `xfer`（含 `rz_files` 多文件与 RAII 取消保护）/ `session` / `config`（`all()` 包含明文密码）/ `clipboard`（双向读写）/ `time` / `ui` 与单测。

## `src/zmodem_util.rs` & `src/zmodem_bridge.rs`
- **职责**：ZModem 帧头探测与跨包前缀暂存长度（`trailing_zmodem_prefix_len`）、文件名清洗、`.tar.gz` 重名时间戳、流式 6 位短 SHA-256、委派调度 `dispatch_zmodem` 及基于 `zmodem2 0.7` 的流式大文件 `rz`/`sz` 引擎。`TransferOutcome { status, trailing, notice }` 统一承载状态、未消费输入字节和清理提示。接收端取消或中止时删除半成品，传输等待期透传连接切换命令 `DeferredCmd`，文件选择由 `std::thread::spawn` 避免阻塞 Tokio，取消序列为 10×CAN。

## `src/ssh_transport.rs` & `src/ssh_session.rs`
- **职责**：`russh` 连接（10s 握手超时、2s 关闭超时、`15s×3` Keepalive 保活、可选 `identity_file` 公钥认证自动回退密码）、SSH 原生独立 `exec` 通道（`ExecResult` / `spawn_exec_command`，零命令改写、支持超时与 `CancelSignal` 急停）、无锁动态重绘节流（`set_repaint_interval_ms`：单标签 60Hz / 平铺 25Hz）、`SharedTerm` 网格锁、`EchoBuffer` 旁路喂入与实时日志开关、断线自动重连状态机与 ZModem 拦截委派。

## `src/ui/`
- `mod.rs`：UI 模块导出。
- `icons.rs`：统一抗锯齿矢量图标库（加号/关闭/上下箭头/三点/搜索/群发/滑块/电源/刷新/录制/急停/侧边栏/五角星/眼睛/文件夹/连接箭头/回底箭头/终端徽标/时钟）及 `icon_btn`。
- `widgets.rs`：商业级 UI 设计原语与色彩令牌（聚焦冷青高亮输入框 `input_frame`、发丝分隔线 `hairline_h`/`hairline_v`、品牌冷青主按钮 `primary_btn`、幽灵按钮 `ghost_btn`、现代滑动开关 `toggle_switch`、分段控制器 `segmented_two`、投影浮层 `popover_frame`、统一右键菜单项 `menu_item`、键帽 `kbd_chip`、微胶囊 `badge_pill` 与呼吸脉冲 `pulse_alpha`）。
- `welcome.rs`：空闲标签商业级欢迎页（矢量终端徽标、当前连接配置直达入口、居中快速连接输入条、2 列最近连接卡片与键帽快捷键速查）。
- `window_frame.rs`：无边框窗口框架控制（8 方向边缘/角落缩放与光标切换、非最大化 1px 外描边、标题栏拖拽与双击最大化、Windows 风格最小化/最大化还原/关闭矢量三键）。
- `grid_view.rs`：自动网格平铺视图（`ViewMode`、`compute_grid_layout`、`paginate_grid` 与边界单测；`2px` 炭灰间隙、`18px` 微顶条双击深挖、冷青焦点框、群发态已连接窗格琥珀防呆框、每页上限 9 格）。
- `app.rs`：`TaktApp` 主窗口骨架、多标签与平铺切换（`Ctrl+Shift+G`、`Alt+G`、`Ctrl+Shift+F` 搜索、`Ctrl+Shift+L` 地址栏、`Ctrl+K` 命令、`Ctrl+T` 新建、`Ctrl+W` 关闭、`Ctrl+Tab`/`Ctrl+1..9` 切换、`F11` Zen 全屏/监控墙）与配置热同步；`consume_alt_g_shortcuts(events)` 仅移除 Alt+G 及其紧邻文本事件。
- `session_actions.rs`：`TabSession`（含单标签 `last_error` 与实时尺寸）、Login Hook 自动触发保护、单发/群发命令与 Lua 派发、`poll_all_tabs`、`stop_active`。
- `top_bar.rs` & `settings_view.rs`：`38px` 无边框一体合并栏（矢量品牌徽标、聚焦高亮短码地址栏与一键连接箭头、带投影的历史连接浮层、水平滚动标签条、激活底边指示条、网格切换与超页翻页微控件、独立矢量 `×` 与窗口三键）；全主画布无边框分栏设置页（左侧 5 分类导航：连接配置/外观与终端/网格平铺/ZModem 传输/快捷键速查，支持 `Ctrl+,` 切换、`Ctrl+Enter` 保存、恢复默认与异步 `FirmwareLockWatcher`）。
- `lua_log_panel.rs`：独立可调高度 Lua 执行日志面板（停靠于状态栏正上方、三阶炭灰去边框、时间戳分级着色日志、原地 `ui.confirm` 确认条、停止/复制/清空/收起）。
- `status_bar.rs`：`26px` 常态 / `22px` Zen Mode / ZModem 进度条与急停按钮，通过 `Sides::shrink_left` 隔离左右区，右侧集成 `cols×rows`、缩放重置、`Lua` 日志面板切换胶囊、`REC` 录制胶囊、重连与断开矢量按钮。
- `cmd_panel.rs` & `cmd_editor.rs`：右侧可折叠抽屉（聚焦搜索框、固定尺寸防抖分组胶囊、矢量五角星、`RUN`/`LUA`/`↑N` 微胶囊、悬停独立 `↑`/`↓`/`···` 工具条与层级感知悬停）及带分段控制器、滑动开关、多行命令与多文件 `rz` 绑定的内联编辑器。
- `terminal.rs`、`term_render.rs`、`term_search.rs` & `term_codec.rs`：合批终端渲染器（短锁快照、连续背景与 ASCII run 合批、Bold-as-Bright、删除线、3px 滚动条、搜索匹配高亮）、`Ctrl+Shift+F` 回滚缓冲区搜索浮层、历史回看右下角「回到底部」悬浮胶囊、终端画布 `CursorIcon::Text` 光标、双击选词 / 三击选行、`Ctrl+=/−/0` 缩放、Windows 中文 IME、全套 xterm 修饰键编码、全局快捷键过滤（`is_global_shortcut_key` 与 `app.rs` 逻辑修饰键规则一致）、与「左键划选复制 + 右键粘贴」互斥的终端右键菜单（复制/粘贴/查找/清空缓冲/发送中断）与 `Ctrl+C` 纯发 `SIGINT`。

## `scripts/`
- `login_sudo.lua` / `collect_ip.lua` / `batch_flash.lua`：开箱即用的自动化示例脚本。
