-- Auto-elevate to root after SSH login/reconnect.
ui.status("Waiting shell prompt...")
term.mark()
term.send_line("sudo su")

local hit = term.wait_for("[Pp]assword|#", 5000)
if not hit then
    ui.status("No sudo prompt")
    return
end

if not string.find(hit, "#") then
    local pw = config.get("password") or ""
    term.send_line(pw)
    local root_prompt = term.wait_for("#", 5000)
    if not root_prompt then
        error("sudo su failed")
    end
end

ui.status("Root ready")
