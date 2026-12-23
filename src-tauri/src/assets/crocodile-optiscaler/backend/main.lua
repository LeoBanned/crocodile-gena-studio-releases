local millennium = require("millennium")
local utils = require("utils")
local fs = require("fs")

-- Only Steam's numeric AppID crosses the frontend boundary.
function crocodile_opti(payload)
    local action, id = tostring(payload or ""):match("^(%a+):(%d+)$")
    if not id then return "invalid" end
    if not id:match("^[1-9]%d*$") or #id > 10 or tonumber(id) > 4294967295 then return "invalid" end
    local path = millennium.steam_path() .. "/millennium/plugins/crocodile-optiscaler/studio.txt"
    if not fs.is_file(path) then return "missing" end
    local exe = utils.read_file(path)
    if not exe or not exe:match("^%a:[/\\].+%.exe$") or exe:find('["%%!\r\n]') or not fs.is_file(exe) then
        return "missing"
    end
    if action == "open" then
        local _, code = utils.exec('start "" "' .. exe .. '" --smart-menu steam-app:' .. id .. ' >nul 2>&1')
        return code == 0 and "ok" or "error"
    end
    if action == "status" then
        local out = utils.exec('""' .. exe .. '" --steam-opti-status ' .. id .. '"')
        return utils.trim(out or "")
    end
    return "invalid"
end

return { on_load = function() millennium.ready() end, on_unload = function() end }
