# Takt

通用的纯原生 Rust SSH 终端。单文件绿色 `takt.exe`，无运行时依赖（无 WebView / JS / 外部 DLL），启动即用、不写注册表。

![Takt](docs/demo.jpeg)

## 为什么需要 Takt

连着一网段的几十台机器敲同样几步命令，是很多场景的日常：集群巡检、设备调试、值班排障、批量部署。烦的不是命令难，是重复：输末段数字连机器、`sudo su` 提权、敲仓库里那几条命令、`rz` / `sz` 传文件、记下 IP 台账。

Takt 把这些重复动作固化成配置与 Lua 脚本，界面只保留终端本身：不弹模态框、不出现引导文案，也不绑定任何行业或协议场景。任何「一台台连着敲同样几步」的活都能用。

## 核心能力

- **网段短码秒连**：配置固定前缀（默认 `192.168.10.`）后，只输末段数字 `25` 即直连 `192.168.10.25`；输入完整 IP 或 `[user@]host[:port]` 也照常解析。历史 `workspace/ip_list.csv` 可一键重连。
- **已保存连接**：空闲主页直接点“+ 新建连接”，已连接的标签右键选“保存连接”，或输入地址后在地址栏下拉选择“保存当前地址为连接”；可给 CBOX、EBOX 这类设备分别保存名称与连接配置。新建时把 `config.toml` 当前的端口、用户名、密码、私钥、登录脚本拷贝预填进来，保存后每条连接拥有完整的独立配置；之后的全局修改不会改动已保存连接。地址栏支持按名称/地址/端口/用户过滤并用上下键、回车连接；标签显示保存名称，欢迎页优先列出已保存连接（右键可编辑/直接删除）。编辑/删除只影响之后的连接，不打断当前会话；保存到带明文密码的 `connections.toml`（已加入 `.gitignore`）。
- 顶部 38px 合并栏管理多标签（`.25` / `.26` / `+`），右键菜单可复制/重连/清屏/关闭其他。非默认端口显示在标签上；已保存连接显示其名称，悬停显示完整 `user@host:port`；历史支持过滤与上下键选择，复制标签保留账号、端口与连接覆盖配置，活动标签按需滚入可见，连接全流程无指纹确认弹窗。
- **登录后自动执行（Login Hook）**：`login_script` 在连接与重连成功后自动运行，用于免密/自动提权、采集 IP。
- **断线自动重连**：状态机提示 + 自动重试，重连后自动重跑 Login Hook。
- 快捷命令抽屉按分组展示 `commands.toml` 中的命令，`Ctrl+K` 搜索（名称与内容）并用上下键选择，星标置顶，支持单行直发、仅填不回车、运行 Lua 脚本、群发到所有已连接标签。显示当前/群发范围，未连接时点击/回车在状态栏原地提示；编辑为抽屉内独占可滚动视图，保存失败保留草稿、不污染内存列表，右键删除先在编辑器中二次确认。
- **静默 ZModem 传输**：嗅探终端流自动接管 `rz` / `sz`；`sz` 直落下载目录，重名自动追加 `_YYYYMMDD_HHMMSS`；`rz` 常规走原生文件框，开启批次锁定（预置一个固定文件）或由脚本调用时绕过弹窗直传；`Ctrl+C` / 状态栏 `STOP` 可干净退出传输。
- **无头 Lua 自动化引擎**：`mlua`（Lua 5.4，vendored，静态编进 exe）执行自动化流程，回显旁路镜像做正则等待，指令计数钩子保证死循环与阻塞等待都能毫秒级急停。
- **终端体验**：`alacritty_terminal` 网格内核，合批渲染、`Ctrl+Shift+F` 回滚搜索（新输出、缩放或重开搜索后自动重算命中）、双击选词/三击选行、`Ctrl+Shift+C` 复制选区、`Ctrl+=/−/0` 缩放、Windows 中文 IME、右键粘贴、`Ctrl+C` 纯发 `SIGINT`。
- 设置保留未保存草稿并支持撤销，窄窗口可滚动操作；划选自动复制与右键粘贴可独立设置。状态栏支持悬停全文、右键复制，可恢复错误旁可一键关闭。Lua 日志可选择复制、恢复跟随，并区分等待确认、失败和手动停止；等待确认首次出现时自动展开，仍可收起后从状态栏重新打开。

## 安装

### 直接使用

从 [Releases](/rakustudio/takt/-/releases) 下载 `takt.exe`，与生成的 `config.toml`、`commands.toml`、`scripts/` 放在同一目录运行：

```text
takt/
├── takt.exe
├── config.toml     # 首次启动自动生成
├── commands.toml   # 首次启动自动生成
├── connections.toml # 已保存连接（明文字段，请勿提交）
├── scripts/        # Lua 脚本（热读取）
└── workspace/      # sz 下载文件与 ip_list.csv 台账
```

### 从源码构建

需要 Rust 1.88+（edition 2024 + let-chains，CI 使用 1.94 镜像）。

```bash
cargo run --release
```

交叉编译 Windows 单文件（与 CI 一致）：

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
# 产物：target/x86_64-pc-windows-gnu/release/takt.exe
```

## 使用

### 配置 `config.toml`

```toml
[connection]
ip_prefix = "192.168.10."
default_port = 2222
username = "dev"
password = "your_password"
identity_file = ""          # 可选：私钥路径，失败自动回退密码
auto_reconnect = true
reconnect_interval_secs = 3
login_script = "scripts/login_sudo.lua"

[transfer]
sz_download_dir = "workspace/downloads"
batch_firmware = ""         # 批次锁定文件路径（rz 静默直传目标）
batch_lock_enabled = false
```

### 配置 `commands.toml`

```toml
[[commands]]
id = "cmd_001"
group = "Log"
name = "Tail Syslog"
pinned = true
action = { type = "send", text = "tail -f /var/log/syslog", enter = true }

[[commands]]
id = "cmd_002"
group = "Transfer"
name = "Upload & Restart"
pinned = true
action = { type = "lua", script = "scripts/batch_flash.lua" }
```

### 快捷键

| 快捷键 | 作用 |
| --- | --- |
| `Alt+G` / `Ctrl+Shift+G` | 切换单标签 / 自动网格平铺视图 |
| `Ctrl+,` | 打开 / 关闭独立分栏设置界面 |
| `Ctrl+Shift+L` | 聚焦地址栏（短码 / IP） |
| `Ctrl+T` / `Ctrl+W` | 新建 / 关闭标签 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` / `Ctrl+1..9` | 切换标签 / 网格窗格 |
| `Ctrl+K` | 聚焦命令抽屉搜索框，上下键选择，回车发送 |
| `Ctrl+Shift+F` | 回滚缓冲区搜索 |
| `Ctrl+Shift+C` | 复制终端当前选区 |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | 字体缩放 / 重置 |
| `F11` | 极简全屏模式（兼容多机监控墙） |

> **安全说明**：为适配局域网频繁重装/刷机设备免确认直连，Takt 默认跳过 SSH 服务器主机密钥校验，且 `config.toml` 与 `connections.toml` 中保存的密码为本地明文。请在受控局域网环境中使用，并妥善保管本地配置文件（不要提交到公共仓库）。

## Lua 脚本

脚本放在 `scripts/`，由 `login_script` 或命令条目触发。完整开发手册见 [docs/LUA_SCRIPTING_GUIDE.md](docs/LUA_SCRIPTING_GUIDE.md)。宿主 API：

| API | 说明 |
| --- | --- |
| `term.exec(cmd, [timeout_ms \| { timeout, stdin }])` | 通过 SSH 独立 `exec` 通道原样执行命令（零改写、支持原生 `stdin` 管道），返回 `stdout, exit_code, stderr` |
| `term.expect(patterns, timeout_ms)` | 多分支 Rust 正则同时等待，返回 `idx, full, caps...` |
| `term.send(str)` / `term.send_line(str)` / `term.ctrl_c()` | 发送内容 / 补 `\r` / 发送 `SIGINT` |
| `term.mark()` / `term.read()` / `term.wait_for(regex, timeout_ms)` / `term.sleep(ms)` | 回显游标、读取清洗输出、单正则等待与可急停延时 |
| `fs.read` / `fs.write` / `fs.append` / `fs.append_unique` / `fs.exists` / `fs.list` / `fs.mkdir` / `fs.remove` | 本地文件操作；写入 API 在进程内串行执行，`append_unique` 按 CSV 第 2 列精确去重 |
| `re.match` / `re.find_all` / `re.replace` | Rust 正则匹配、全量提取与替换 |
| `xfer.rz_file(path)` / `xfer.rz_files(paths)` / `xfer.sz_save([name])` | 静默单/多文件上传与预置接收保存名 |
| `session.ip()` / `port()` / `user()` / `target()` / `is_connected()` / `wait_reconnect(ms)` | 会话元信息与重启重连等待 |
| `config.get(key)` / `config.all()` | 读取配置项或完整只读配置表，包含明文密码 |
| `clipboard.set(str)` / `clipboard.get()` | 读写系统剪贴板 |
| `time.now([fmt])` / `time.unix()` | 格式化本地时间 / 秒级时间戳 |
| `ui.status(msg)` / `ui.confirm(msg)` | 状态栏原地提示 / 状态栏原地确认 |

`fs.append_unique` 的查重与追加只在同一 Takt 进程内串行，CSV 字段需为简单逗号分隔值。避免将 `config.all()` 结果写入日志或对外发送。

示例（上传文件、重启并等待重连）：

```lua
local file = config.get("batch_firmware") or ""
term.mark()
term.send_line("rz -y")
if not xfer.rz_file(file) then
    error("upload failed")
end
term.send_line("sync && reboot")
session.wait_reconnect(60000)
```

仓库自带三个示例脚本：`login_sudo.lua`（登录自动提权）、`collect_ip.lua`（采集 eth0 IP/MAC 入台账）、`batch_flash.lua`（`rz` 上传 + 重启并等待重连），脚本名与内容都可按自己的场景随意改。

## 开发

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

- 模块职责与公共接口见 `MODULE_MAP.md`
- 源码目录：`src/ssh`、`src/lua`、`src/zmodem` 为领域模块，`src/ui` 下分 `window`、`commands`、`terminal`、`views` 四个界面子目录
- 产品规格与配色/布局约定见 `SPEC.md`
- 工程纪律见 `AGENTS.md`
- 上一轮界面改进与验证范围见 [docs/UI_UX_2026-12-16.md](docs/UI_UX_2026-12-16.md)
- 本轮（第二轮）UI/UX 修复与验证范围见 [docs/UI_UX_ROUND2_2026-12-16.md](docs/UI_UX_ROUND2_2026-12-16.md)
- 已保存连接的文件格式与继承规则见 [docs/SAVED_CONNECTIONS.md](docs/SAVED_CONNECTIONS.md)

## License

[MIT](LICENSE)
