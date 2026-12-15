-- 采集 eth0 IPv4 与 MAC，使用通用 fs + time + re 原语去重追加至 workspace/ip_list.csv 并复制 IP
local CSV_PATH = "workspace/ip_list.csv"

ui.status("采集 eth0 IP 与 MAC...")
local ip_out, code = term.exec("ip -4 -o addr show eth0", 5000)
if code ~= 0 or not ip_out then
    error("读取 eth0 IP 失败")
end
local _, ip = re.match([[inet\s+(\d+\.\d+\.\d+\.\d+)/]], ip_out)
if not ip then
    error("未解析到 eth0 IPv4")
end

local mac_out = term.exec("cat /sys/class/net/eth0/address", 5000) or ""
local mac = re.match([[([0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}]], mac_out) or ""

local added = fs.append_unique(
    CSV_PATH,
    ip,
    string.format("%s,%s,%s\n", time.now(), ip, mac)
)

clipboard.set(ip)
if added then
    ui.status("已入库并复制: " .. ip)
else
    ui.status("已存在，已复制: " .. ip)
end
