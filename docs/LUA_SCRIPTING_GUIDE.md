# Takt Lua 自动化脚本开发指南

Takt 内置无头 **Lua 5.4** 引擎（基于 `mlua` 异步运行时），面向高频设备调试、批量升级、参数备份与设备信息采集等场景。脚本只负责**流程编排与协议交互**，不绘制任何 GUI 窗口，所有状态提示、进度条与人工确认均在 Takt 底部状态栏原地呈现。

---

## 1. 运行机制与三种触发方式

### 1.1 执行模型
- **独立会话隔离**：每个标签页拥有独立的 Lua 运行实例与回显缓冲（128 KiB 环形缓冲，已自动剥离 ANSI 颜色/光标转义码，支持跨 TCP 分包与中文 UTF-8 匹配）。
- **透明异步**：`term.wait_for`、`term.sleep`、`xfer.rz_file`、`xfer.sz_save`、`session.wait_reconnect`、`ui.confirm` 在底层均为 Tokio 异步操作，脚本里按普通顺序写法直接调用即可，绝不会卡死界面。
- **毫秒级急停（STOP）**：
  - 点击底部状态栏红色「**急停**」按钮、切换/关闭标签页或启动新脚本时，当前脚本会立即中止。
  - 所有异步等待都会同时监听取消信号；Lua 虚拟机挂载了指令计数钩子（每 200 条指令检查一次），即使脚本写出 `while true do end` 死循环也能毫秒级强杀，并自动向远端发送 ZModem 取消序列清理残留传输。
- **错误处理**：调用 `error("失败原因")` 会立即终止脚本，并在底部状态栏以红色高亮显示该错误信息。

### 1.2 三种触发入口
1. **右侧命令面板单发**：新建命令 → 类型选 `Lua` → 填脚本路径（如 `scripts/collect_ip.lua`，相对路径基于 `takt.exe` 所在目录），点击即可在当前标签执行。
2. **群发并发**：打开命令面板右上角 `((•))` 群发开关后点击 Lua 命令，Takt 会对**所有已连接标签页**并发启动独立脚本实例，互不干扰。
3. **登录自动执行（Login Hook）**：在右上角 `⚙ 设置 → 连接配置 → 登录脚本` 填入脚本路径（如 `scripts/login_sudo.lua`），每次 SSH 首次连接成功或断线自动重连成功后自动执行（若该标签页已有脚本正在运行，例如正等待 `session.wait_reconnect()`，不会打断正在运行的脚本）。

---

## 2. 宿主 API 完整参考

Takt 向 Lua 全局环境注入 7 个只读模块：`term`、`xfer`、`session`、`config`、`record`、`clipboard`、`ui`。同时保留标准 Lua 5.4 基础库（`string`、`table`、`math`、`os`、`io` 等）。

---

### 2.1 `term` —— 终端收发与回显匹配

| 函数签名 | 说明 | 返回值 |
| :--- | :--- | :--- |
| `term.send(text)` | 原样向远端发送字符串（不附加回车），适合发送控制字符如 `"\x03"`（Ctrl+C） | 无 |
| `term.send_line(text)` | 发送字符串并自动在末尾附加 `\r`（回车） | 无 |
| `term.mark()` | 将回显匹配游标推进到**当前最新输出末尾**，防止匹配到历史旧日志 | 无 |
| `term.wait_for(regex, timeout_ms)` | 等待远端新输出匹配指定 **Rust 正则表达式**，命中后自动推进游标 | 命中：`full, cap1, cap2, ...`<br>超时：`nil` |
| `term.sleep(ms)` | 可被急停打断的异步等待（毫秒） | 无 |

#### `term.wait_for` 重点说明
- 使用 **Rust `regex` 语法**（非 Lua 的 `%d` 语法！数字用 `\\d` 或 `[0-9]`，字符类用 `\\s`、`\\w`，分组用 `(...)`，或分支用 `a|b`）。
- **在 Lua 字符串中反斜杠需要双写**，或使用长字符串 `[[...]]` 避免转义地狱：
  ```lua
  -- 推荐：使用 [[...]] 写正则，无需双写反斜杠
  local full, ip = term.wait_for([[inet\s+(192\.168\.\d+\.\d+)]], 5000)
  if not full then
      error("未检测到 192.168 网段 IP")
  end
  ```
- **多返回值**：第 1 个返回值永远是完整匹配文本 `full`，第 2 个起依次对应正则中的捕获组 `(...)`。
- **防误匹配铁律**：每次发命令前**务必先调 `term.mark()`**，否则旧屏幕里残留的 `#` 或 `OK` 会立刻被命中导致时序错乱。

---

### 2.2 `xfer` —— 静默 ZModem 文件收发

| 函数签名 | 说明 | 返回值 |
| :--- | :--- | :--- |
| `xfer.rz_file(local_path)` | 预装填本地文件路径并**异步等待**本次 `rz` 上传完成（绕过系统弹窗与全局锁包） | `boolean`（`true` 成功 / `false` 失败或取消） |
| `xfer.sz_save(save_name)` | 为下一次 `sz` 静默下载指定单次保存文件名（传 `nil` 则使用远端原文件名）并**异步等待**下载完成 | `boolean`（`true` 成功 / `false` 失败或取消） |

#### 典型用法
```lua
-- 静默上传指定升级包
term.send_line("cd /tmp/upgrade && rz -y")
local ok = xfer.rz_file("D:/firmware/release.tar.gz")
if not ok then
    error("升级包上传失败")
end

-- 静默下载并按主机 IP 重命名（保存到设置的 sz 下载目录，同名自动加时间戳防覆盖）
local ip = session.ip()
term.send_line("sz /etc/app/config.json")
local saved = xfer.sz_save(ip .. "_config.json")
if not saved then
    error("配置下载失败")
end
```

> **提示**：调用 `xfer.sz_save(name)` 时，若目标目录下已存在同名文件，Takt 仍会自动在扩展名前追加 `_YYYYMMDD_HHMMSS`（支持 `.tar.gz` 复合扩展名），绝不覆盖旧文件。

---

### 2.3 `session` —— 会话状态与重连

| 函数签名 | 说明 | 返回值 |
| :--- | :--- | :--- |
| `session.ip()` | 获取当前标签页连接的目标主机 IP / 域名（不含端口） | `string` |
| `session.wait_reconnect(timeout_ms)` | 等待当前会话经历断开并**重新连接成功**（用于车机 `reboot` 后继续执行后续校验） | `boolean`（`true` 已重连 / `false` 超时） |

#### 典型用法
```lua
ui.status("正在重启车机...")
term.send_line("sync && reboot")
if not session.wait_reconnect(60000) then
    error("等待重启重连超时 (60s)")
end
ui.status("重连成功，继续校验...")
```

> **前提**：使用 `session.wait_reconnect` 时，请确保 `⚙ 设置 → 断线后自动重连` 已勾选开启。

---

### 2.4 `config` —— 只读配置读取

| 函数签名 | 说明 | 返回值 |
| :--- | :--- | :--- |
| `config.get(key)` | 读取 `config.toml` 中的指定配置项 | `string` 或 `nil` |

#### 支持的 `key` 列表
| Key | 对应配置项 | 示例值 |
| :--- | :--- | :--- |
| `"ip_prefix"` | 网段前缀 | `"192.168.10."` |
| `"default_port"` | 默认端口（字符串） | `"22"` |
| `"username"` | 默认用户名 | `"root"` |
| `"password"` | 默认密码 | `"your_password"` |
| `"login_script"` | 登录自动脚本路径 | `"scripts/login_sudo.lua"` |
| `"sz_download_dir"` | `sz` 静默下载目录 | `"workspace/downloads"` |
| `"batch_firmware"` | 全局批次锁包固件路径 | `"D:/fw/ecu.bin"` |

---

### 2.5 `record` —— 去重追加 CSV 台账

| 函数签名 | 说明 | 返回值 |
| :--- | :--- | :--- |
| `record.append_csv(path, dedup_key, cols)` | 自动建目录，按 `dedup_key` 去重并在文件末尾追加一行 `ISO时间戳, col1, col2, ...` | `boolean`（`true` 新增写入 / `false` 已存在跳过） |

#### 特点与说明
- **线程安全**：内置全局互斥锁，群发 10 台车并发写入同一个 CSV 不会写花。
- **RFC 4180 引号安全**：字段含逗号或引号时自动转义。
- **联动顶栏历史**：当写入 `workspace/ip_list.csv` 并成功新增行时，会自动通知 Takt 刷新顶栏历史连接下拉列表。

```lua
-- 以 MAC 作为去重键，写入时间 + 主机IP + 网卡MAC + 系统版本
local added = record.append_csv(
    "workspace/device_list.csv",
    mac,
    { session.ip(), mac, version }
)
```

---

### 2.6 `clipboard` —— 系统剪贴板

| 函数签名 | 说明 | 返回值 |
| :--- | :--- | :--- |
| `clipboard.set(text)` | 将文本写入 Windows 系统剪贴板 | 无 |

---

### 2.7 `ui` —— 底部状态栏反馈与原地确认

| 函数签名 | 说明 | 返回值 |
| :--- | :--- | :--- |
| `ui.status(msg)` | 实时更新底部 `24px` 状态栏左侧的脚本进度文案 | 无 |
| `ui.confirm(msg)` | 在底部状态栏原地渲染 `[msg] [确认] [取消]` 微按钮并异步等待人工点击（绝不弹模态框遮挡终端） | `boolean`（`true` 确认 / `false` 取消） |

---

## 3. 编写高质量脚本的 6 条最佳实践

1. **先 `term.mark()` 再 `term.send_line()`**：避免 `wait_for` 误匹配旧屏幕里的 `#`、`$`、`OK`。
2. **用 `[[...]]` 写正则**：`[[inet\s+([0-9.]+)]]` 比 `"inet\\s+([0-9.]+)"` 更直观、不易少写反斜杠。
3. **高危操作前加 `ui.confirm()`**：涉及 `rm -rf`、刷写底层、重写 MAC/SN、`reboot` 前务必原地确认。
4. **所有 `wait_for` 都要判空**：超时返回 `nil`，及时 `error("明确原因")` 让状态栏告诉你卡在哪一步。
5. **用 `ui.status()` 汇报阶段**：每进入一个步骤更新一次状态，一眼看出当前在「提权」「上传」「解压」还是「等待重连」。
6. **禁止用长 `term.sleep()` 赌命令完成**：优先用 `term.wait_for("#|\\$", 10000)` 或 `term.send_line("cmd && echo __DONE__")` + `term.wait_for("__DONE__", 30000)` 精准同步！

---

## 4. 进阶技巧：可靠等待任意 Shell 命令执行完毕

对于耗时不确定的命令（如 `unzip`、`bash install.sh`、`ntpdate`），推荐用**哨兵标记法**替代盲目 `sleep`：

```lua
local function run_checked(cmd, timeout_ms)
    term.mark()
    term.send_line(cmd .. " && echo __TAKT_OK__ || echo __TAKT_FAIL__")
    local hit = term.wait_for([[__TAKT_(OK|FAIL)__]], timeout_ms or 30000)
    if not hit then
        error("命令超时: " .. cmd)
    end
    if hit == "__TAKT_FAIL__" then
        error("命令执行失败: " .. cmd)
    end
end

run_checked("cd /tmp/upgrade && tar -xzf release.tar.gz", 20000)
run_checked("bash install.sh", 60000)
```

---

## 5. 仓库内置开箱示例脚本

| 脚本路径 | 用途说明 |
| :--- | :--- |
| `scripts/login_sudo.lua` | 登录后自动 `sudo su` 提权至 `#`（配合 `⚙ 设置 → 登录脚本` 使用） |
| `scripts/collect_ip.lua` | 采集 `eth0` IPv4 与 MAC，去重入库 `workspace/ip_list.csv` 并复制 |
| `scripts/batch_flash.lua` | 校验版本 → 静默 `rz` 全局锁包固件 → 重启并等待重连 |

---

## 6. 常见问题排查

- **正则报错 `invalid regex`**：检查是否误用了 Lua 模式的 `%d`/`%s`，应改为 Rust 正则 `\\d`/`\\s`（或 `[[...]]` 内的 `\d`/`\s`）。
- **`xfer.rz_file` 一直等待**：确认远端已安装了 `lrzsz` 且确实输出了 ZModem 帧头（`rz -y`）；若远端命令拼错未进入 `rz`，点底部红色「急停」即可瞬间退出。
- **脚本提示 `aborted`**：属于正常急停反馈（用户点击了「急停」或关闭了标签页）。
- **如何调试正则**：先在终端手工跑一遍命令，观察纯文本输出（忽略颜色），再写最小锚点正则；可在脚本中用 `ui.status("命中: " .. tostring(val))` 快速确认捕获组内容。
