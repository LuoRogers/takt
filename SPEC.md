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
  - **顶部合并栏（`34px`）**：图标 + `Takt` + IP 短码输入框 + 状态圆点多标签（`.25` / `.26` / `.31` + `+`）+ 右侧仅留「折叠命令抽屉」「极简设置」两个小图标。
  - **右侧命令抽屉（可折叠）**：顶部搜索框（`Ctrl+K` 直达焦点，回车发送并归还焦点给终端）+ 分组胶囊 + 一键群发图标 + 高密度单行列表（星标 + 类型微点 + 命令名，悬停在底部状态栏静默预览实际命令）。
  - **底部动态状态栏（`24px`）**：
    - 常态：左 `连接态与 IP · root` | 中 `2px 冷青左竖线 + Locked: <文件名> | <短SHA256>` | 右静默 1.5s 微反馈（`Copied` / `Recorded <IP>`）。
    - 传输或跑 Lua 时原地变形：左 `脚本/传输名` | 中 `冷青微细进度条 + 进度与速率` | 右红色 `STOP` 急停按钮，结束后自动恢复安静。
- **极简模式（Zen Mode）**：按 `F11` 一键隐藏顶栏与右侧抽屉，只留纯黑终端画布与极细底部状态条。
- **终端交互手感**：左键划选松手自动复制；右键单击直接粘贴（`\r\n` 转 `\r`，遵循 `BRACKETED_PASTE`）；`Ctrl+C` 纯粹发远端 `SIGINT`；宽字符正确跳过 `WIDE_CHAR_SPACER`；滚轮翻页正确扣减 `display_offset`。

### 3.3 百条快捷命令
- 分组标签切换 + 顶部实时关键字过滤（匹配名称与内容）+ 高频命令置顶/标星。
- 支持四种触发：单行直发（补 `\r`）、仅填进终端不回车、运行 Lua 脚本、一键群发给当前所有已连接标签页。
- 界面内支持轻量增删改查并实时回写 `commands.toml`。

### 3.4 静默大文件传输（`rz` / `sz`）与批次锁定
- 接收循环中嗅探 ZModem 起始帧头，触发后暂停写入终端网格，将通道流转交 `zmodem_bridge.rs`；支持数十 MB 以上大文件直写硬盘不占内存。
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
├── main.rs            # 入口、字体回退、Win11 暗色标题栏、主题初始化
├── config.rs          # config.toml 读写与热保存
├── commands.rs        # commands.toml 读写、分组与过滤排序
├── ssh_session.rs     # russh 连接、重连、读写循环、旁路镜像、60Hz 刷新节流
├── zmodem_bridge.rs   # 帧头嗅探、zmodem2 接管、批次锁定喂流、重名时间戳、进度上报
├── lua_runner.rs      # mlua 异步执行器、宿主 API 注册、急停钩子
└── ui/
    ├── app.rs         # 主骨架、顶栏、多标签、极简模式、底部动态状态栏
    ├── terminal.rs    # alacritty_terminal 网格绘制、选区复制、右键粘贴、输入映射
    └── cmd_panel.rs   # 右侧抽屉：分组、置顶、Ctrl+K 搜索、群发与轻量编辑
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
