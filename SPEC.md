# Takt — 通用 SSH 终端规格（v1.0）

## 1. 产品定位与交付形态
- 目标平台：Windows 11（64-bit）
- 交付形态：单文件绿色原生 `takt.exe`（无 WebView / JS / 外部 DLL 依赖），自包含单目录运行，不写注册表：
  ```text
  takt/
  ├── takt.exe          # 主程序
  ├── config.toml       # 基础连接、登录提权、批次锁定文件与下载目录配置
  ├── commands.toml     # 百条快捷命令与分组定义
  ├── scripts/          # 自动化 Lua 脚本（热读取，改完即生效）
  └── workspace/        # sz 静默下载文件与每日 ip_list.csv 台账
  ```

## 2. 技术栈选型（按阶段逐步引入，禁止提前塞依赖）
- GUI：`eframe` / `egui` + Win32 `DWMWA_USE_IMMERSIVE_DARK_MODE`（深色系统标题栏）
- 终端内核：`alacritty_terminal`
- 异步 SSH：`russh` + `tokio`
- ZModem：`zmodem2`（无 I/O 状态机，直接拦截字节流）
- 自动化脚本：`mlua`（开启 `lua54` + `vendored` + `async`，静态编进 exe）
- 系统与工具：`rfd`（原生文件框）、`arboard`（剪贴板）、`serde` / `toml` / `serde_json`、`chrono`、`sha2`、`regex`

## 3. 核心功能规格

### 3.1 连接、提权与重连
- **网段短码秒连**：预设固定前缀（如 `192.168.10.`），输入框前缀灰字常驻；敲末段数字（如 `25`）回车直接连 `192.168.10.25`，输入完整 IP 则按完整 IP 直连。下拉可读取本地 `ip_list.csv` 历史记录一键重连。
- **已保存连接（调试连接簿）**：`connections.toml` 保存命名连接；`name`、`host`、`port`、`username`、`password`、`identity_file`、`login_script` 构成完整连接快照。打开新建页时把 `config.toml` 当前的端口、用户名、密码、私钥、登录脚本拷贝预填；保存后修改全局配置不影响已保存连接（手工 TOML 省略字段时兼容回退全局）。名称唯一；地址保存为解析后的完整主机。新建入口包括空闲主页的“+ 新建连接”、已连接标签右键“保存连接”（预填当前主机、实际端口与用户名；来自已保存连接的标签编辑原条目）、地址栏下拉 `+` 与“保存当前地址为连接”。空闲主页已保存卡片和地址栏下拉行的右键“删除连接”直接写盘并移除，不打开编辑表单；编辑页内的删除仍需二次确认。连接编辑页支持密码显示、私钥/登录脚本文件选择、校验错误随字段更新、有未保存改动时关闭二次确认，各字段右边缘统一对齐；保存/删除先写盘成功再更新内存，失败保留编辑页和旧列表。已打开会话保存连接快照，编辑或删除不影响当前会话；新连接与重连按快照继续。该会话的生效配置（含独立保存的字段）用于连接参数、登录脚本与 Lua `config.get/all`。
- **零弹窗免打扰**：全局自定义默认端口（非 22）、统一账号密码明文存 `config.toml`；SSH 握手强制放行主机密钥，永不弹指纹确认框。
- **登录后自动执行（Login Hook）**：连接成功后自动运行配置的登录动作/脚本（用于 `sudo su` 自动填密码或免密提权、自动采集 IP）。
- **断线重连**：远端重启导致断线时状态栏明确提示，支持自动重试或一键重连，重连成功后自动重新执行 Login Hook。

### 3.2 窗口、视觉与操作手感
- **配色体系（去边框三阶炭灰）**：
  - 终端纯底画布：`#111317`
  - 顶栏 / 右侧命令抽屉 / 底部状态栏：`#181B20`
  - 悬停与选中态：`#232830`
  - 语义状态色：在线柔绿 `#4EC994`、重连琥珀 `#E5B567`、急停/错误暗红 `#E06C75`、批次锁定与传输冷青 `#61AFEF`
- **字体与留白**：终端用 `JetBrains Mono` / `Cascadia Mono`，中文与 UI 回退 `Microsoft YaHei UI`；终端行高 `1.25~1.3x`，画布内边距 `10~12px`。
- **三区域克制布局**：
  - **顶部合并栏高 `38px`**，包含品牌图标、IP 短码输入框、状态圆点多标签（`.25` / `.26` / `.31` + `+`）、网格切换/分页、命令抽屉/设置入口及窗口控制。按工具实际宽度分配空间，窄窗口隐藏品牌文字，长标签限宽截断，非默认端口追加在标签末尾，悬停显示完整 `user@host:port`。
  - **右侧命令抽屉可折叠**，默认宽 `288px`，可调范围 `228..=440px`。包含顶部搜索框（`Ctrl+K` 直达焦点，回车发送并归还焦点给终端）、分组胶囊、当前/群发范围和高密度单行列表（星标 + 类型微点 + 命令名，悬停在底部状态栏静默预览实际命令）。行尾工具预留固定空间，编辑行完整扣除控件和间距，不因内容或悬停自动撑宽。未连接时点击或回车命令在状态栏原地反馈；进入编辑后抽屉只显示可滚动的编辑表单，保存/删除先落盘成功再更新内存列表，失败保留草稿；右键删除先进入编辑器二次确认；有未保存改动时关闭需要再次确认。
  - **底部动态状态栏（`24px`）**：
    - 常态：左 `连接态与 IP · root` | 中 `2px 冷青左竖线 + Locked: <文件名> | <短SHA256>` | 右静默 1.5s 微反馈（`Copied` / `Recorded <IP>`）。非连接态错误旁有关闭按钮，可恢复的错误不长期遮挡会话状态。
    - 传输或跑 Lua 时原地变形：左 `脚本/传输名` | 中 `冷青微细进度条 + 进度与速率` | 右红色 `STOP` 急停按钮，结束后自动恢复安静。
- **极简模式（Zen Mode）** 通过 `F11` 一键隐藏顶栏与右侧抽屉，保留终端画布与 `24px` 状态栏，运行时保留急停和 Lua 日志入口。
- **终端交互手感**：左键划选松手自动复制（可关闭）；`Ctrl+Shift+C` 随时复制当前选区；右键单击直接粘贴（`\r\n` 转 `\r`，遵循 `BRACKETED_PASTE`，可关闭为右键菜单，空/非文本剪贴板不报错）；`Ctrl+C` 纯粹发远端 `SIGINT`，`Ctrl+X` 仍向远端发送 `0x18`；宽字符正确跳过 `WIDE_CHAR_SPACER`；滚轮翻页正确扣减 `display_offset`。
- 启动、新建和切换到空闲标签时聚焦地址栏，连接后归还终端。地址栏下拉先列已保存连接（名称 + 实际生效的地址/端口/用户）再列最近连接：可按名称/地址/端口/用户名过滤，`↑` / `↓` 在统一建议列表中选择，`Enter` 连接所选连接或当前输入，`Esc` 收起并保留输入；输入匹配已保存连接时自动高亮首个匹配项。下拉提供新建连接、行尾编辑入口（含右键编辑/直接删除）以及“保存当前地址为连接”。选中已保存连接时标签显示保存名称，悬停显示 `name · user@host:port`；欢迎页固定显示“+ 新建连接”按钮，优先显示已保存连接（右键编辑/直接删除），再显示最近连接。标签页右键菜单对已指定目标的标签提供“保存连接”。历史保留显式账号；复制已保存连接的标签沿用其连接快照。切换或新建后将活动标签滚入可见，用户手动横向浏览时不持续拉回。
- 网格窗格标题工具固定占位，非默认端口显示在标题上，长目标悬停查看 `user@host:port` 全文。搜索输入、浮层与回到底部按钮按会话隔离，窄窗格切换双行搜索；命中结果随终端新输出、尺寸变化与重新打开搜索自动重算。搜索/重命名已处理的导航和确认按键不继续发给远端。
- 设置通过 `Ctrl+,` 打开/关闭，`Ctrl+Enter` 保存。关闭设置保留当前进程内草稿，未修改时禁用保存，可撤销回到已保存配置。写盘成功后应用并关闭，失败保留草稿和设置页并在状态栏报告。导航与各分类内容独立滚动，页脚固定，窄窗口字段上下排列；草稿恢复合法后清除旧的校验错误；`Ctrl+Shift+L`、`Ctrl+Shift+C` 等快捷键说明与实现一致。
- 长状态悬停查看全文，右键复制全文。Lua 日志每会话独立滚动，支持文本选择、复制全部、恢复跟随，区分运行、等待确认、完成、失败和手动停止；新的等待确认首次出现时自动展开日志面板，之后可收起并由状态栏入口重新打开。日志文本选择时不向终端发送按键，点击终端恢复输入。

### 3.3 百条快捷命令
- 分组标签切换 + 顶部实时关键字过滤（匹配名称与内容）+ 高频命令置顶/标星。
- 支持四种触发：单行直发（补 `\r`）、仅填进终端不回车、运行 Lua 脚本、一键群发给当前所有已连接标签页。
- 界面内支持轻量增删改查并实时回写 `commands.toml`。
- 搜索支持上下键选择并滚动定位，预览所选命令，`Esc` 清空搜索并归还终端焦点。当前目标或群发范围没有已连接会话时禁用执行，保留编辑和排序操作。
- 当前模式悬停显示目标，群发模式显示已连接标签数量并可悬停查看列表，继续复用原有动作执行流程。

### 3.4 静默大文件传输（`rz` / `sz`）与批次锁定
- 接收循环中嗅探 ZModem 起始帧头，触发后暂停写入终端网格，将通道流转交 `zmodem/bridge.rs`；支持数十 MB 以上大文件直写硬盘不占内存。
- **`sz` 静默平铺下载**：不弹保存框，直接平铺存入 `sz_download_dir`；重名时自动在扩展名前追加 `_YYYYMMDD_HHMMSS` 后缀绝不覆盖；UTF-8 文件名容错并清洗 Windows 非法路径字符。
- **`rz` 双模式上传**：
  - 常规模式：唤起 `rfd` 原生文件选择框（支持多选）。
  - **批次锁定直传 / Lua 指定**：开启批次锁定或由 `xfer.rz_file(path)` 触发时，绕过弹窗直接将预置文件喂给 `zmodem2` 发送。
- **干净取消**：传输中途按 `Ctrl+C` 或点状态栏 `STOP` 能立即发回退字节退出 ZModem 状态并恢复正常终端交互。

### 3.5 无头 Lua 自动化引擎（`mlua`）
- 终端回显流做旁路镜像，剥离 ANSI 转义码后进入环形文本缓冲区，专供 `wait_for` 尾部正则匹配。
- 宿主 API（正交原子集合，绝不开放 GUI 绘制）：
  - `term.exec(cmd, timeout_ms?)` / `term.expect(patterns, timeout_ms)` / `term.send(str)` / `term.send_line(str)` / `term.ctrl_c()` / `term.wait_for(regex, timeout_ms)` / `term.mark()` / `term.read()` / `term.sleep(ms)`
  - `fs.read` / `fs.write` / `fs.append` / `fs.append_unique` / `fs.exists` / `fs.list` / `fs.mkdir` / `fs.remove`（本地文件操作；写入 API 在进程内串行执行，`fs.append_unique` 按简单 CSV 第 2 列精确去重）
  - `re.match` / `re.find_all` / `re.replace`（Rust 正则引擎）
  - `xfer.rz_file(local_path)` / `xfer.rz_files(paths)` / `xfer.sz_save(save_name?)`
  - `session.ip()` / `session.port()` / `session.user()` / `session.target()` / `session.is_connected()` / `session.wait_reconnect(timeout_ms)`
  - `config.get(key)` / `config.all()`（完整配置含明文密码）、`clipboard.set(str)` / `clipboard.get()`、`time.now(fmt?)` / `time.unix()`
  - `ui.status(msg)` / `ui.confirm(msg)`
- **Lua 脚本取消**：所有异步宿主函数统一监听项目内的 `CancelSignal`，同时对 Lua VM 挂载 `set_hook` 指令计数钩子，以便终止死循环和阻塞等待。

## 4. 模块与配置结构
```text
src/
├── main.rs              # 入口、字体回退、Win11 暗色标题栏、主题初始化
├── config.rs            # config.toml 读写与热保存
├── commands.rs          # commands.toml 读写、分组与过滤排序
├── connections.rs       # connections.toml 已保存连接、继承/覆盖解析与过滤
├── echo_buffer.rs       # ANSI 清洗回显缓冲、流式匹配与取消信号
├── ssh/
│   ├── session.rs       # 连接、读写循环、重连、会话句柄
│   └── transport.rs     # russh 传输、独立 exec、重绘节流、终端代次
├── lua/
│   ├── runner.rs        # mlua 异步执行器、日志模型、急停钩子
│   └── api.rs           # 宿主 API 注册
├── zmodem/
│   ├── bridge.rs        # zmodem2 流式 rz/sz 引擎
│   └── util.rs          # 帧头嗅探、文件名/时间戳/短校验、委派调度
└── ui/
    ├── app.rs           # 主骨架、多标签、快捷键与焦点协调
    ├── session_actions.rs # TabSession、命令/Lua 派发、状态轮询
    ├── icons.rs / widgets.rs # 共享矢量图标与绘制控件
    ├── window/          # top_bar、status_bar、frame
    ├── commands/        # panel（抽屉与列表）、editor（内联编辑器）
    ├── terminal/        # view、render、search、codec
    └── views/           # welcome、grid、settings、lua_log、connections
```

`config.toml` 示例：
```toml
[connection]
ip_prefix = "192.168.10."
default_port = 2222
username = "dev"
password = "your_password"
auto_reconnect = true
reconnect_interval_secs = 3
login_script = "scripts/login_sudo.lua"

[transfer]
sz_download_dir = "workspace/downloads"
batch_firmware = ""
batch_lock_enabled = false
```

`commands.toml` 示例：
```toml
[[commands]]
id = "cmd_001"
group = "Diag"
name = "Tail Syslog"
pinned = true
action = { type = "send", text = "tail -f /var/log/syslog", enter = true }

[[commands]]
id = "cmd_002"
group = "Net"
name = "tcpdump eth0 port ..."
pinned = false
action = { type = "send", text = "tcpdump -i eth0 port ", enter = false }

[[commands]]
id = "cmd_003"
group = "Transfer"
name = "Upload & Restart"
pinned = true
action = { type = "lua", script = "scripts/batch_flash.lua" }
```
