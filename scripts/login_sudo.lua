-- 登录后自动 sudo su 提权至 root（配合「设置 -> 连接配置 -> 登录脚本」使用）
ui.status("检查 root 权限...")
term.mark()
term.send_line("sudo su")

local idx = term.expect({ "[Pp]assword", "#" }, 5000)
if not idx then
    ui.status("未检测到 sudo 提示")
    return
end

if idx == 1 then
    local pw = config.get("password") or ""
    term.mark()
    term.send_line(pw)
    local ok = term.wait_for("#", 5000)
    if not ok then
        error("sudo su 密码校验失败")
    end
end

ui.status("Root 就绪")
