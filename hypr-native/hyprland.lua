local hypr = debug.getinfo(1, "S").source:sub(2):match("^(.*)/[^/]+$")
package.path = hypr .. "/?.lua;" .. package.path

-- Copy src to dst, but only if dst doesn't already exist
local function maybe_copy(src, dst)
    local out = io.open(dst)
    if out then
        out:close()
        return
    end

    local input = io.open(src, "r")
    if not input then return end

    out = io.open(dst, "w")
    if out then
        out:write(input:read("*a"))
        out:close()
    end
    input:close()
end

-- Maybe set current colours to defaults
maybe_copy(hypr .. "/scheme/default.lua", hypr .. "/scheme/current.lua")

-- User variables
local overrides = require("hypr-vars")
if type(overrides) == "table" then
    local vars = require("variables")
    for k, v in pairs(overrides) do
        vars[k] = v
    end
end

-- Default monitor conf
hl.monitor({
    output   = "",
    mode     = "preferred",
    position = "auto",
    scale    = 1,
})

-- Configs
require("hyprland.env")
require("hyprland.general")
require("hyprland.input")
require("hyprland.misc")
require("hyprland.animations")
require("hyprland.decoration")
require("hyprland.group")
require("hyprland.execs")
require("hyprland.rules")
require("hyprland.gestures")
require("hyprland.keybinds")

-- Optional per-machine settings
local local_config = hypr .. "/hyprland-local.lua"
local local_file = io.open(local_config)
if local_file then
    local_file:close()
    dofile(local_config)
end

-- User configs (loaded last so personal overrides take precedence over HyprMod)
require("hypr-user")

-- Dictado de voz con Voxtype.
hl.bind("SUPER + SHIFT + Space", hl.dsp.exec_cmd("voxtype record start"))
hl.bind("SUPER + SHIFT + Space", hl.dsp.exec_cmd("voxtype record stop"), { release = true })
