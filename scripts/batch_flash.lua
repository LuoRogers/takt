-- Batch flash ECU firmware via silent ZModem rz and wait for reboot/reconnect.
local fw = config.get("batch_firmware") or ""
if fw == "" then
    error("batch_firmware is not configured")
end

local ok = ui.confirm("Flash " .. fw .. " to " .. session.ip() .. "?")
if not ok then
    ui.status("Canceled by user")
    return
end

ui.status("Checking version...")
term.mark()
term.send_line("cat /etc/version")
term.wait_for("#|\\$", 3000)

ui.status("Uploading firmware...")
term.send_line("rz -y")
local sent = xfer.rz_file(fw)
if not sent then
    error("firmware upload failed")
end

ui.status("Rebooting ECU...")
term.send_line("sync && reboot")
local back = session.wait_reconnect(60000)
if not back then
    error("ECU reconnect timeout")
end

ui.status("Flash complete")
