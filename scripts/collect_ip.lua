-- Collect eth0 IPv4 & MAC, append deduplicated row to workspace/ip_list.csv, copy IP.
ui.status("Reading eth0 IP...")
term.mark()
term.send_line("ip -4 -o addr show eth0")
local _, ip = term.wait_for("inet (\\d+\\.\\d+\\.\\d+\\.\\d+)/", 5000)
if not ip then
    error("failed to read eth0 IPv4")
end

ui.status("Reading eth0 MAC...")
term.mark()
term.send_line("cat /sys/class/net/eth0/address")
local mac = term.wait_for("([0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}", 5000) or ""

local added = record.append_csv("workspace/ip_list.csv", ip, { ip, mac })
clipboard.set(ip)

if added then
    ui.status("Recorded " .. ip)
else
    ui.status("Exists " .. ip .. " (copied)")
end
