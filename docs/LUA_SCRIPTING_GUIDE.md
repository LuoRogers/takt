# Takt Lua 自动化脚本开发指南

Takt 内置无头 **Lua 5.4** 引擎（基于 `mlua` 异步运行时），面向高频设备调试、批量升级、参数备份与信息采集等场景。脚本只负责**流程编排与协议交互**，不绘制任何 GUI 窗口，所有状态提示、进度条与人工确认均在 Takt 底部状态栏原地呈现。

---

## 1. 运行机制与三种触发方式

### 1.1 执行模型
- **独立会话隔离**：每个标签页拥有独立的 Lua 运行实例与回显缓冲（128 KiB 环形缓冲，已自动剥离 ANSI 转义码，支持跨 TCP 分包与中文 UTF-8 匹配）。
- **透明异步**：`term.exec`、`term.expect`、`term.wait_for`、`term.sleep`、`xfer.*`、`session.wait_reconnect`、`ui.confirm` 在底层均为 Tokio 异步操作，脚本里按普通顺序写法直接调用即可，绝不卡顿界面。
- **毫秒级急停（STOP）**：点击底部状态栏红色「**急停**」按钮或关闭标签页时，立即取消异步等待并通过 200 指令步进钩子强杀死循环，同时自动清理残留 ZModem 传输。
- **错误处理**：调用 `error("失败原因")` 立即终止脚本，并在底部状态栏红色高亮显示。

### 1.2 三种触发入口
1. **右侧命令面板单发**：新建命令 → 类型选 `Lua` → 填脚本路径（如 `scripts/collect_ip.lua`），点击执行。
2. **群发并发**：打开命令面板群发开关后点击 Lua 命令，对**所有已连接标签页**并发运行独立脚本实例。
3. **登录自动执行（Login Hook）**：在「设置 → 连接配置 → 登录脚本」填入脚本路径（如 `scripts/login_sudo.lua`），每次 SSH 登录或断线重连成功后自动执行。

---

## 2. 宿主 API 完整参考

Takt 向 Lua 全局环境注入 9 个正交宿主 API 模块：`term`、`fs`、`re`、`xfer`、`session`、`config`、`clipboard`、`time`、`ui`。

---

### 2.1 `term` —— 终端交互与命令执行

| 函数签名 | 说明 | 返回值 |
| :--- | :--- | :--- |
| `term.exec(cmd, opts?)` | 通过 **SSH 协议原生独立 `exec` 通道**原样执行远端命令（零改写、不污染终端与历史）。第 2 参数可传毫秒超时（默认 `15000`）或配置表 `{ timeout = ms, stdin = "..." }`（写入后自动发 EOF） | 结束：`stdout, exit_code, stderr`<br>超时：`nil, nil, "timeout"` |
| `term.expect(patterns, timeout_ms)` | 同时等待多个 Rust 正则分支，命中其一即返回分支序号（1-based）、完整匹配与捕获组 | 命中：`idx, full, cap1, ...`<br>超时：`nil` |
| `term.wait_for(regex, timeout_ms)` | 等待远端新输出匹配指定 Rust 正则表达式，命中后自动推进游标 | 命中：`full, cap1, ...`<br>超时：`nil` |
| `term.send(text)` | 原样发送字节（不附加回车） | 无 |
| `term.send_line(text)` | 发送字符串并在末尾附加 `\r` | 无 |
| `term.ctrl_c()` | 向远端发送 `Ctrl+C`（`0x03` / `SIGINT`） | 无 |
| `term.mark()` | 将匹配游标推进至当前最新输出末尾，防止误匹配历史日志 | 无 |
| `term.read()` | 读取上次 `mark()` 以来全部已清洗的回显文本并推进游标 | `string` |
| `term.sleep(ms)` | 可被急停打断的异步等待（毫秒） | 无 |

#### `term.exec` 使用边界说明
- **零改写与独立隔离**：`term.exec` 直接在当前已认证 SSH 连接上新开独立 `exec` 子通道，原样将 `cmd` 交给远端 `sshd` 执行，原样返回 `stdout`、`stderr` 与 SSH 协议级 `exit_code`（非 0 退出码完全正常，不影响后续命令或主终端）。
- **不继承 PTY 上下文**：独立 `exec` 通道以 SSH 登录用户身份在默认目录执行，**不继承交互式 PTY 中的 `cd` 目录、环境变量或 `sudo su` 提权状态**。需要提权请使用 `sudo -n ...`，或改用 `term.send_line` + `term.expect` / `term.wait_for` 操作交互式终端。
- **非交互与超时**：不要对交互式问答、清屏或常驻命令使用 `term.exec`；超时后返回 `nil, nil, "timeout"` 并关闭独立子通道，对 `cp`、`sed -i`、`reboot` 等非幂等命令切勿在超时后盲目重试。

#### 示例：`term.exec`（含 `stdin` 免交互提权）与 `term.expect`
```lua
-- 1. 普通非交互命令：原样获取 stdout、退出码与 stderr
local out, code, err = term.exec("uname -r", 5000)
if not out then
    error("命令超时: " .. tostring(err))
end
if code ~= 0 then
    error("获取内核版本失败(" .. tostring(code) .. "): " .. err)
end
ui.status("内核: " .. out:gsub("%s+$", ""))

-- 2. 通过原生 stdin 管道免交互 sudo（密码不进命令行、ps 与 bash 历史）
local function sudo_exec(cmd, timeout)
    local pwd = config.get("password") or ""
    return term.exec("sudo -S -p '' " .. cmd, {
        timeout = timeout or 15000,
        stdin = pwd .. "\n",
    })
end

-- 3. 多步操作一次提权并共享 cd / 环境变量
local out2, code2, err2 = sudo_exec([[sh -c '
    set -e
    cd /etc/udev/rules.d
    cp -a 70-persistent-net.rules 70-persistent-net.rules.bak
']], 10000)
if code2 ~= 0 then
    error("执行失败: " .. tostring(err2))
end

-- 多分支交互等待
term.mark()
term.send_line("sudo su")
local idx = term.expect({ "[Pp]assword", "#" }, 5000)
if idx == 1 then
    term.send_line(config.get("password") or "")
    assert(term.wait_for("#", 5000), "提权失败")
end
```

---

### 2.2 `fs` —— 本地文件操作

所有相对路径均基于程序所在工作目录解析。`fs.write`、`fs.append` 和 `fs.append_unique` 自动创建父目录，并通过进程内互斥锁串行执行写操作。该锁只协调同一 Takt 进程内通过这些 API 执行的写入，不协调其他进程或外部程序。其他文件 API 不受该锁保护。写入 `workspace/ip_list.csv` 时会自动刷新顶栏历史下拉。

| 函数签名 | 说明 | 返回值 |
| :--- | :--- | :--- |
| `fs.read(path)` | 读取 UTF-8 文本文件（文件不存在返回 `nil`） | `string \| nil` |
| `fs.write(path, content)` | 覆盖写入文件（自动建父目录） | 无 |
| `fs.append(path, content)` | 追加内容，单次写入在同一进程内串行（自动建父目录） | 无 |
| `fs.append_unique(path, key, line)` | 若 CSV 每行的第 2 列不存在与 `key` 完全相同的值，则追加 `line`；返回是否已追加 | `boolean` |
| `fs.exists(path)` | 判断路径是否存在 | `boolean` |
| `fs.list(dir)` | 列出目录下文件名（按字典序排序） | `table` |
| `fs.mkdir(dir)` | 递归创建目录 | 无 |
| `fs.remove(path)` | 删除文件（不存在返回 `false`） | `boolean` |

```lua
-- 按 IP 台账的第 2 列精确去重，并追加一行
local path = "workspace/devices.csv"
local ip = session.ip()
local added = fs.append_unique(path, ip, string.format("%s,%s,ok\n", time.now(), ip))
```

`fs.append_unique` 面向简单逗号分隔记录，比较每行第 2 列并忽略首尾空白及可选双引号，不支持字段内嵌逗号的完整 CSV 转义规则。多个脚本在同一 Takt 进程中调用时，查重与追加会作为一个短同步操作串行完成。

---

### 2.3 `re` —— Rust 正则引擎

与 `term.wait_for` / `term.expect` 共享同一套 Rust `regex` 语法（推荐用 `[[...]]` 原始字符串避免双反斜杠）：

| 函数签名 | 说明 | 返回值 |
| :--- | :--- | :--- |
| `re.match(pattern, text)` | 正则匹配并返回完整文本与各捕获组 | 命中：`full, cap1, ...` / 未命中：`nil` |
| `re.find_all(pattern, text)` | 提取所有匹配项（有捕获组时返回第 1 组） | `table` |
| `re.replace(pattern, text, rep)` | 全部替换匹配文本 | `string` |

---

### 2.4 `xfer` —— 静默 ZModem 文件收发

| 函数签名 | 说明 | 返回值 |
| :--- | :--- | :--- |
| `xfer.rz_file(local_path)` | 预装填单个本地文件并异步等待本次 `rz` 上传完成 | `boolean` |
| `xfer.rz_files(paths_table)` | 预装填多个本地文件，在一次 `rz` 中按序静默上传 | `boolean` |
| `xfer.sz_save(save_name?)` | 指定下一次 `sz` 的保存文件名（传 `nil` 用远端原名）并等待完成 | `boolean` |

```lua
term.send_line("cd /tmp/upgrade && rz -y")
if not xfer.rz_files({ "D:/fw/app.bin", "D:/fw/config.json" }) then
    error("多文件上传失败")
end
```

---

### 2.5 `session` —— 会话元信息与重连

| 函数签名 | 说明 | 返回值 |
| :--- | :--- | :--- |
| `session.ip()` | 目标主机 IP / 域名（不含端口） | `string` |
| `session.port()` | 目标端口 | `integer` |
| `session.user()` | 当前登录用户名 | `string` |
| `session.target()` | 完整目标地址（`host:port`） | `string` |
| `session.is_connected()` | 当前是否处于在线状态 | `boolean` |
| `session.wait_reconnect(timeout_ms)` | 等待断线并重新连接成功（常用于 `reboot` 后继续校验） | `boolean` |

---

### 2.6 `config`、`clipboard`、`time`、`ui`

- **`config.get(key)`**：读取 `ip_prefix` / `default_port` / `username` / `password` / `identity_file` / `login_script` / `sz_download_dir` / `batch_firmware`。
- **`config.all()`**：返回包含上述配置项的只读 Lua 表，其中包括明文密码。避免把完整配置表写入日志或对外发送。
- **`clipboard.set(text)` / `clipboard.get()`**：读写 Windows 系统剪贴板。
- **`time.now(fmt?)` / `time.unix()`**：获取格式化本地时间（默认 `%Y-%m-%dT%H:%M:%S`）或秒级 Unix 时间戳。
- **`ui.status(msg)` / `ui.confirm(msg)`**：实时更新底部状态栏进度，或在底栏原地渲染「确认 / 取消」微按钮并异步返回布尔值。

---

## 3. 内置示例脚本

| 脚本路径 | 用途说明 |
| :--- | :--- |
| `scripts/login_sudo.lua` | 演示 `term.expect` 多分支等待：登录后自动 `sudo su` 提权 |
| `scripts/collect_ip.lua` | 演示 `term.exec` + `re.match` + `fs.append_unique` 按第 2 列去重记录 IP 与 MAC |
| `scripts/batch_flash.lua` | 演示 `ui.confirm` + `xfer.rz_file` + `session.wait_reconnect` 锁包升级并等待重连 |
