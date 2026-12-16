# Takt Module Map

一页纸索引：记录每个 `.rs` 文件的职责与公开接口签名。所有路径均相对于 `src/`。

## 目录结构

```text
src/
├── main.rs
├── config.rs
├── commands.rs
├── connections.rs
├── echo_buffer.rs
├── ssh/        mod.rs · session.rs · transport.rs
├── lua/        mod.rs · api.rs · runner.rs
├── zmodem/     mod.rs · bridge.rs · util.rs
└── ui/
    ├── mod.rs · app.rs · session_actions.rs · icons.rs · widgets.rs · theme.rs · file_picker.rs
    ├── window/   mod.rs · top_bar.rs · address_popup.rs · status_bar.rs · frame.rs
    ├── commands/ mod.rs · panel.rs · editor.rs
    ├── terminal/ mod.rs · view.rs · codec.rs · render.rs · search.rs
    └── views/    mod.rs · welcome.rs · grid.rs · settings.rs · lua_log.rs · connections.rs
```

`ssh/mod.rs`、`lua/mod.rs`、`zmodem/mod.rs` 只声明领域子模块；`ui/terminal/mod.rs` 重导出 `TerminalView` / `TerminalRenderOpts`，`ui/commands/mod.rs` 重导出 `show_cmd_panel` / `CmdPanelAction` / `CmdPanelState`，`ui/window/mod.rs` 与 `ui/views/mod.rs` 只声明子模块。共享色板独立在 `ui/theme.rs`，基础控件在 `ui/widgets.rs`，文件选择在 `ui/file_picker.rs`。

## 共享核心

### `main.rs`
- **职责**：程序入口、便携工作目录统一（`ensure_portable_cwd`）、创建 `tokio` 多线程运行时、加载/生成 `config.toml` / `commands.toml` / `connections.toml`、无边框窗口与 Win11 圆角/暗色属性、字体回退、三阶炭灰去边框主题初始化及全局禁用 `selectable_labels`。

### `config.rs`
- **职责**：`config.toml`（`[connection]` + `[terminal]` 字号/行高/光标样式/复制粘贴 + `[grid]` 间距/字号缩减/刷新率/空槽 + `[transfer]`）向后兼容加载与热保存；短码/完整 IP/`[user@]host[:port]` 解析（拒绝 `0` 端口）、标签短显 `.25`、`workspace/ip_list.csv` 读取去重与单测。
- **公开接口**：`AppConfig` / `ConnectionConfig` / `TerminalConfig` / `CursorStyle` / `GridConfig` / `TransferConfig` / `FirmwareLockInfo` / `ResolvedTarget` / `load_or_init` / `save` / `is_short_code_input` / `resolve_target` / `format_tab_label` / `load_ip_history_csv` / `parse_ip_history_csv`

### `commands.rs`
- **职责**：统一动作模型 `Action::Send` / `Action::Lua`、`commands.toml` 初始化与热保存、动态分组、关键字过滤与标星置顶稳定排序及单测。
- **公开接口**：`COMMANDS_FILE_NAME` / `Action` / `CommandItem` / `load_or_init` / `save` / `collect_groups` / `filter_commands` / `next_command_id`

### `connections.rs`
- **职责**：`connections.toml` 已保存连接（调试连接簿）的加载/初始化/保存与过滤；`SavedConnection` 保存名称、主机和端口/用户名/密码/私钥/登录脚本；界面新建时把 `config.toml` 的全局默认值拷贝成完整快照，字段均为显式值（空字符串也是显式值）。`Option` 仅用于兼容手工条目省略字段，`effective_config` 对 `Some` 直接生效、对 `None` 回退全局，供连接参数和该会话 Lua 脚本共同使用。文件包含明文密码，已加入 `.gitignore`。
- **公开接口**：`CONNECTIONS_FILE_NAME` / `SavedConnection`（`effective_config(&AppConfig) -> AppConfig`）/ `load_or_init` / `save` / `filter_saved_connections`

### `echo_buffer.rs`
- **职责**：有界 128 KiB 环形 ANSI 清洗回显缓冲（跨包 UTF-8 保持）、可选实时会话日志落盘（`set_log_file` / `is_logging`，零额外解析开销）、事件驱动单/多正则流式匹配（`wait_for` / `wait_for_any` / `read_since_mark`）与双触发 `CancelSignal` 及单测。
- **公开接口**：`CancelSignal` / `EchoMatch` / `AnsiStripState` / `EchoBuffer`（`push_bytes` / `mark` / `read_since_mark` / `wait_for` / `wait_for_any` / `set_log_file` / `is_logging`）/ `strip_ansi_into`

## SSH

### `ssh/session.rs` & `ssh/transport.rs`
- **职责**：`russh` 连接（10s 握手超时、2s 关闭超时、`15s×3` Keepalive 保活、可选 `identity_file` 公钥认证自动回退密码）、SSH 原生独立 `exec` 通道（`ExecResult` / `spawn_exec_command`，零命令改写、支持超时与 `CancelSignal` 急停）、无锁动态重绘节流（`set_repaint_interval_ms`：单标签 60Hz / 平铺 25Hz）、`SharedTerm` 网格锁、`EchoBuffer` 旁路喂入与实时日志开关、断线自动重连状态机与 ZModem 拦截委派。终端内容代次 `term_generation()` 在收到字节和本地清屏/尺寸变更时递增，供搜索高亮等缓存失效；`ssh/session.rs` 负责连接与 UI 会话句柄，`ssh/transport.rs` 负责底层传输、重绘节流与接收字节处理。

## Lua

### `lua/runner.rs` & `lua/api.rs`
- **职责**：无头 `mlua`（Lua 5.4 vendored + async + send）执行器（200 指令步进急停钩子）与有界结构化日志缓冲（`LuaLogBuffer` / `LuaLogEntry`，同时捕获 `ui.status`、`print` 与结束态）；注册正交宿主 API：`term`（含基于 SSH 原生独立 `exec` 通道且支持原生 `stdin` 管道的零改写 `exec` / 多分支 `expect` / `read` / `ctrl_c`）/ `fs`（`write`、`append`、`append_unique` 通过进程内短锁串行；`append_unique(path, key, line)` 按简单 CSV 第 2 列精确去重）/ `re`（Rust 正则）/ `xfer`（含 `rz_files` 多文件与 RAII 取消保护）/ `session` / `config`（`all()` 包含明文密码）/ `clipboard`（双向读写）/ `time` / `ui` 与单测。`lua/runner.rs` 是执行器与日志模型，`lua/api.rs` 是宿主 API 注册。

## ZModem

### `zmodem/util.rs` & `zmodem/bridge.rs`
- **职责**：ZModem 帧头探测与跨包前缀暂存长度（`trailing_zmodem_prefix_len`）、文件名清洗、`.tar.gz` 重名时间戳、流式 6 位短 SHA-256、委派调度 `dispatch_zmodem` 及基于 `zmodem2 0.7` 的流式大文件 `rz`/`sz` 引擎。`TransferOutcome { status, trailing, notice }` 统一承载状态、未消费输入字节和清理提示。接收端取消或中止时删除半成品，传输等待期透传连接切换命令 `DeferredCmd`，文件选择由 `std::thread::spawn` 避免阻塞 Tokio，取消序列为 10×CAN。`zmodem/util.rs` 放路径/校验与委派，`zmodem/bridge.rs` 放流式传输状态机。

## UI

### `ui/`
- `mod.rs`：UI 子模块声明（`app`、`window`、`commands`、`icons`、`session_actions`、`terminal`、`theme`、`file_picker`、`views`、`widgets`）。
- `app.rs` 负责 `TaktApp` 主窗口、多标签/平铺/Zen 切换、快捷键与焦点协调、活动标签按需滚动、配置草稿及保存后热同步。顶栏与状态栏调用分别通过 `TopBarState` / `StatusBarState` 数据 struct 传参，减少位置参数和布尔值串位。连接历史保留显式账号，复制标签保留账号和端口。命令增删改排序与已保存连接的新建/编辑/删除都先写盘成功再提交内存，写失败保留编辑页；编辑器关闭/保存/删除成功后经 `focus_main_input` 把焦点还给终端或空闲页地址栏。地址栏选择、欢迎页点击或标签页右键“保存连接”复用 `start_connect`/连接草稿现有流程，不新增执行器；`draft_for_tab_connection` 对未保存标签预填主机、实际端口、用户名，其余字段拷贝全局默认，对来自已保存连接的标签优先打开原条目编辑；`delete_saved_connection` 处理右键/主页直接删除（不经过表单）；`finish_connection_editor` 在保存名称匹配多个建议时选中该名称对应项。`connection_draft` 打开时整块显示连接编辑页并屏蔽全局快捷键。`consume_alt_g_shortcuts(events)` 仅移除 Alt+G 及其紧邻文本事件。
- `session_actions.rs` 负责 `TabSession`（含单标签错误、实时尺寸、`saved_connection: Option<SavedConnection>` 与 `lua_last_failed` / `lua_last_stopped` / `lua_confirm_seen`）、Login Hook 自动触发保护、单发/群发命令与 Lua 派发、`poll_all_tabs`、`stop_active`。`TabSession::effective_config(&AppConfig)` 用会话快照中的显式字段覆盖全局配置（手工条目缺省字段才回退）；`tab.launch_lua` 与自动登录脚本、命令抽屉触发的 Lua 都使用该生效配置。`label(ip_prefix, default_port)` 优先显示保存名称，非默认端口追加 `:port`；`tooltip()` 显示 `name · user@host:port`。新的待确认首次出现时自动展开 Lua 日志，之后尊重用户收起。
- `icons.rs`：统一抗锯齿矢量图标库（加号/关闭/上下箭头/三点/搜索/群发/滑块/电源/刷新/录制/急停/侧边栏/五角星/眼睛/文件夹/连接箭头/回底箭头/终端徽标/时钟）及 `icon_btn`。
- `theme.rs`：共享炭灰色板全部常量（`BG_*` / `SURFACE_ELEVATED` / `BORDER_*` / `DANGER_BG` / `TEXT_*` / `COLOR_*`）；控件、窗口与视图只从这里取色，不再依赖具体功能模块。
- `widgets.rs` 提供共享绘制函数（聚焦输入框 `input_frame`、分隔线 `hairline_h`/`hairline_v`、中性炭灰按钮 `primary_btn` / `flat_button`、文字按钮 `ghost_btn`、限宽开关 `toggle_switch`、分段选择 `segmented_two`、浮层 `popover_frame`、菜单项 `menu_item`、键帽 `kbd_chip`、状态胶囊 `badge_pill` 与呼吸脉冲 `pulse_alpha`），以及共享表单组件：`FormRow`（统一标签列宽、右对齐、窄宽度下堆叠）、`TextField`（外框+聚焦边框+提示+密码+字体/边距的可配置单行输入，`width` 为含边框外宽）、`field_width(ui)` 与 `FIELD_TRAILING_WIDTH`（为行尾图标保留统一列宽）。附带离屏几何单测验证有无尾部附件时输入框左右边缘一致。
- `file_picker.rs`：`FilePicker` 异步原生文件/多文件/目录/Lua 脚本选择器；线程内运行 `rfd::FileDialog`，经 mpsc 返回 `PickResult::{Picked(Vec<PathBuf>), Cancelled}`，`is_pending()` 防重入，`poll()` 不阻塞并在完成时 `request_repaint`。

### `ui/window/`
- `top_bar.rs` 提供 `38px` 合并栏，按实际工具宽度分配地址与标签空间；地址输入与导航键在此处理，建议列表绘制由 `address_popup.rs` 承担。长标签截断，后台 Lua 待确认/失败标记；标签页右键菜单对已指定目标的标签提供“保存连接”。`TabVisual` 含 `lua_waiting` / `lua_failed` 与 `tooltip` 字段，后者由 `TabSession::tooltip()` 构造；`show_top_bar(ui, TopBarState)` 接收 `config`、`target_input`、`history`、`saved_connections`、`tabs`、视图开关与 `history_open/history_selected` 引用；`TopBarAction` 包含 `ConnectSaved` / `NewSavedConnection` / `EditSavedConnection` / `DeleteSavedConnection` / `SaveAddressAsConnection` / `SaveTabConnection`。
- `address_popup.rs`：从 `top_bar.rs` 拆出的地址栏统一建议弹层：`filtered_history`、`selected_suggestion_action` 与 `show_suggestions_popup`；负责已保存连接/最近连接过滤、名称/地址/端口/用户行、行尾编辑/右键菜单、上下键高亮滚动、新建连接与“保存当前地址为连接”入口、点击外部收起。
- `status_bar.rs` 常态与 Zen 均为 `24px`，按宽度收起次要信息，保留错误、Lua 入口、传输与急停，状态文本支持悬停全文与右键复制；可恢复错误旁有关闭按钮（`StatusBarAction::DismissError`）。`show_status_bar(ui, StatusBarState)` 以 struct 传入会话快照、Lua 状态、传输与错误/toast；`StatusBarAction::CopyStatus(String)` 交由主界面写剪贴板并反馈错误。
- `frame.rs`：无边框窗口框架控制（8 方向边缘/角落缩放与光标切换、非最大化 1px 外描边、标题栏拖拽与双击最大化、Windows 风格最小化/最大化还原/关闭矢量三键）。

### `ui/commands/`
- `panel.rs` & `editor.rs` 提供默认 `288px`、可调 `228..=440px` 命令抽屉，精确预算重命名宽度，固定行尾工具占位，搜索上下键选择并滚动，显示当前/群发目标范围，无已连接目标时禁用执行并在点击/回车时返回 `CmdPanelAction::NoConnection`。编辑命令时为抽屉内独占的可滚动视图，不渲染列表；右键删除先进入编辑器二次确认；编辑器 Id 按命令隔离，新建/复制自动聚焦名称，校验错误在输入合法后清除，有改动时关闭需再次确认；草稿在应用确认落盘前保持打开。顶部卡片的文本按钮改用共享 `flat_button`；编辑表单的标签/输入行使用共享 `FormRow`/`TextField`，Rz 多文件与 Lua 文件选择使用共享 `FilePicker`。`show_cmd_panel(...) -> CmdPanelOutput` 包含 `return_focus_terminal`；`show_inline_editor(ui: &mut Ui, draft: &mut CmdEditorDraft, groups: &[String]) -> EditorOutcome`。`panel.rs` 是抽屉与列表，`editor.rs` 是内联编辑器与草稿状态。

### `ui/terminal/`
- `view.rs`、`render.rs`、`search.rs` & `codec.rs` 负责合批终端绘制、选区/鼠标/IME/xterm 输入与全局快捷键过滤，保留 `Ctrl+C` 发送中断语义，新增 `Ctrl+Shift+C` 复制选区；空/非文本剪贴板粘贴视为无需操作。日志文本选择期间阻断终端键盘发送，点击终端恢复。搜索浮层与回底按钮按会话隔离，窄窗格搜索双行布局，Esc 由搜索层消费；搜索命中缓存按终端代次/网格尺寸变化及重新打开时重算，避免新输出、缩放、滚屏后高亮错位。`view.rs` 是 `TerminalView` 与输入/滚动/缩放，`render.rs` 是网格快照与合批绘制，`search.rs` 是命中计算与搜索浮层，`codec.rs` 是配色/键位与鼠标编码。

### `ui/views/`
- `welcome.rs` 提供可滚动空闲页，固定显示“+ 新建连接”按钮，保留默认连接配置入口，优先显示已保存连接（名称 + 地址，右键编辑/直接删除）再显示最近连接；随宽度切换单/双列与快捷键，长地址截断并悬停显示完整内容。`show_welcome_view(ui, config, history, saved_connections) -> WelcomeAction`（`ConnectSaved` / `NewConnection` / `EditConnection` / `DeleteConnection` 等）。
- `connections.rs` 提供连接编辑页与草稿：`ConnectionDraft`（新建时从全局默认拷贝端口/用户名/密码/私钥/登录脚本；从已保存读取完整值、旧手工缺省字段回退全局；从地址栏输入预填）、字段名称/地址/端口/用户名/密码/私钥/登录脚本，密码可见切换与私钥/脚本文件选择，端口与重名/地址格式校验，未保存二次确认；标题栏使用全宽 `Sides` 布局（关闭按钮固定最右），表单使用共享 `FormRow`/`TextField`/`field_width`（标签右对齐到 72px 列、36px 尾部工具列、输入外宽统一），输入与提示统一比例字体，私钥/脚本选择走共享 `FilePicker`；`show_connection_view(ui, draft, defaults, connections) -> ConnectionViewOutcome`（`None` / `Save` / `Delete` / `Cancel`）。
- `grid.rs` 提供自动网格平铺视图（`ViewMode`、`compute_grid_layout`、`paginate_grid` 与边界单测），每页上限 9 格，标题工具占位固定，长标题限宽，非默认端口显示在标题上，悬停显示完整 `user@host:port`，双击放大，冷青焦点框与群发态琥珀框。`show_grid_view` 接收 `default_port`。
- `settings.rs` 提供 5 分类设置页，独立滚动导航与内容、固定保存区、未保存状态、草稿撤销、端口/重连间隔校验与异步 `FirmwareLockWatcher`；`copy_on_select` 与 `right_click_paste` 是两个独立开关，草稿恢复合法后清除旧校验错误。输入/密码/路径行使用共享 `FormRow`/`TextField`/`field_width`（所有字段含尾部图标统一右边缘），文件与目录选择走共享 `FilePicker`；`show_settings_view(ui: &mut Ui, draft: &mut ConfigDraft, saved_config: &AppConfig, firmware_lock: Option<&FirmwareLockInfo>) -> SettingsOutcome`。
- `lua_log.rs` 提供可调高度 Lua 日志面板，日志可选复制，每会话独立滚动与恢复跟随，区分运行/确认/完成/失败/停止，确认内容限高；待确认时也可收起，由状态栏入口重新打开。`show_lua_log_panel(ui: &mut Ui, log_id: Id, script_name: Option<&str>, lua_state: Option<&LuaUiState>, last_failed: bool, last_stopped: bool, pending_confirm: Option<&str>, entries: &[LuaLogEntry]) -> LuaLogAction`。

## `scripts/`
- `login_sudo.lua` / `collect_ip.lua` / `batch_flash.lua`：开箱即用的自动化示例脚本。
