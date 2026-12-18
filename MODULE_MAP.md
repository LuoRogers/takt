# Takt Module Map (v2.0.0 GPUI Kit)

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
    ├── mod.rs · app.rs · session_actions.rs · theme.rs
    ├── window/   mod.rs · top_bar.rs · address_popup.rs · status_bar.rs
    ├── commands/ mod.rs · panel.rs · editor.rs
    ├── terminal/ mod.rs · view.rs · element.rs · codec.rs · render.rs · search.rs
    └── views/    mod.rs · welcome.rs · grid.rs · settings.rs · lua_log.rs · connections.rs
```

## 共享核心

### `main.rs`
- **职责**：程序入口、便携工作目录统一（`ensure_portable_cwd`）、创建独立 `tokio` 多线程运行时、加载/生成 `config.toml` / `commands.toml` / `connections.toml`、通过 `gpui_kit::application().with_assets(Assets)` 启动 GPUI 应用、应用三阶炭灰主题、绑定全局快捷键并用 `TitleBar::window_options()` 打开主窗口。

### `config.rs`
- **职责**：`config.toml`（`[connection]` / `[terminal]` / `[grid]` / `[transfer]`）向后兼容加载与热保存；短码/完整 IP/`[user@]host[:port]` 解析、标签短显、`workspace/ip_list.csv` 读取去重与单测。

### `commands.rs`
- **职责**：统一动作模型 `Action::Send` / `Action::Lua`、`commands.toml` 初始化与热保存、动态分组、关键字过滤与标星置顶稳定排序及单测。

### `connections.rs`
- **职责**：`connections.toml` 已保存连接加载/保存与过滤；`SavedConnection::effective_config(&AppConfig)` 覆盖合并逻辑与单测。

### `echo_buffer.rs`
- **职责**：128 KiB 环形 ANSI 清洗回显缓冲、实时会话日志落盘、事件驱动单/多正则流式匹配与 `CancelSignal`。

## SSH / Lua / ZModem（与 UI 框架解耦）

### `ssh/session.rs` & `ssh/transport.rs`
- **职责**：`russh` 会话连接、SSH 原生独立 `exec` 通道、无锁动态刷新间隔（`set_repaint_interval_ms` / `current_repaint_interval`）、`RepaintSignal`（基于 `tokio::sync::Notify` 的无框架重绘唤醒）、`SharedTerm` 网格锁、`EchoBuffer` 旁路喂入、断线重连状态机与 ZModem 拦截委派。

### `lua/runner.rs` & `lua/api.rs`
- **职责**：无头 `mlua`（Lua 5.4）异步执行器、200 指令步进急停钩子、结构化日志缓冲（`LuaLogBuffer`）与正交宿主 API；通过 `RepaintSignal` 唤醒 UI。

### `zmodem/util.rs` & `zmodem/bridge.rs`
- **职责**：ZModem 帧头嗅探、文件名清洗、重名时间戳、流式 6 位短 SHA-256 与基于 `zmodem2 0.7` 的大文件 `rz`/`sz` 传输引擎；通过 `RepaintSignal` 唤醒 UI。

## UI（GPUI Kit 1.0）

### `ui/`
- `theme.rs`：三阶炭灰去边框色板（`Hsla`）与 `apply_takt_theme(cx)`（覆盖 `Theme` 颜色/按钮/语义状态色）。
- `session_actions.rs`：`TabSession`（持有 `Arc<SshSessionHandle>`、`RepaintSignal`、`Option<Entity<TerminalView>>`、`saved_connection` 与 Lua 状态）、Login Hook 自动触发、`poll_all_tabs`、`dispatch_command`、`stop_active`。
- `app.rs`：`TaktApp`（GPUI Root Entity）、全局 `actions!` / `KeyBinding`、多标签/平铺/Zen 切换、`h_resizable` 右侧命令抽屉、`v_resizable` 底部 Lua 日志、`GlobalConfigState` 热同步、地址栏建议弹层与 GPUI 原生 `prompt_for_paths` 文件选择。

### `ui/terminal/`
- `element.rs`：`TerminalElement`（自研 GPUI `Element`，MIT 独立实现）：等宽单元测量、尺寸变更自动 `UiCmd::Resize`、合批背景 quad、`ShapedLine` 文本绘制、宽字符按单元格坐标对齐、光标样式、IME 组字串预览、滚动条与 `ElementInputHandler` 注册。
- `view.rs`：`TerminalView`（GPUI `Entity` + `EntityInputHandler` + `Focusable`）：键盘/xterm 编码、微软拼音 IME、左键划选与自动复制、`Ctrl+Shift+C/V/K`、右键粘贴（`BRACKETED_PASTE`）、滚屏、`Ctrl+F` 搜索浮层、回到底部按钮与 `RepaintSignal` 60Hz/25Hz 节流唤醒任务。
- `render.rs` / `codec.rs` / `search.rs`：网格快照捕获与合批纯函数、GPUI `Keystroke`/`Modifiers` xterm 编解码与 ANSI 256 色表（含单测）、搜索命中计算与跳转。

### `ui/window/`
- `top_bar.rs`：基于 GPUI Kit 标准 `TitleBar`（34 px，原生 Windows 窗口三键与拖拽/Snap）的合并顶栏：品牌、短码地址栏、多标签与右侧工具按钮。
- `address_popup.rs`：统一建议弹层（已保存连接编辑/删除 + 最近连接 + 新建/保存当前地址）与过滤/键盘选择纯函数。
- `status_bar.rs`：基于 GPUI Kit `StatusBar` 的 `24px` 双态状态栏（常态：连接态/错误/批次锁定/录制/Lua/静默反馈；传输或 Lua 运行态：`Progress` 进度条与红色 `STOP` 急停）。

### `ui/commands/`
- `panel.rs` & `editor.rs`：`CommandPanel`（GPUI `Entity`）可调宽命令抽屉、搜索过滤与上下键导航、分组胶囊、高密度单行列表与独占内联编辑器（多行 `Textarea`、`rz` 多文件与 Lua 脚本走 GPUI 原生 `prompt_for_paths`）。

### `ui/views/`
- `welcome.rs`：空闲欢迎页（已保存连接卡片、最近连接、新建连接/默认配置入口与快捷键速览）。
- `connections.rs`：连接编辑页（`ConnectionEditorState`、名称/地址/端口/用户/密码 mask/私钥/脚本、校验、删除内联二次确认）。
- `settings.rs`：基于 GPUI Kit `Settings` 组件的 5 分类即时生效设置页（`GlobalConfigState` 实时校验落盘 + 原生路径选择）。
- `lua_log.rs`：Lua 日志面板（状态徽标、待确认继续/取消、日志滚动区、复制全部/清空/关闭）。
- `grid.rs`：自动平铺网格视图（每页上限 9 格、`compute_grid_layout` / `paginate_grid` 与单测、焦点冷青框与群发琥珀框）。
