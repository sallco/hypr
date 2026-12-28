hl.bind("SUPER + Return", hl.dsp.exec_cmd("kitty"))

hl.config({
    input = {
        kb_layout  = "us,latam",
        kb_variant = ",",
        kb_options = "grp:alt_space_toggle,numpad:numlock_only",
    },
    binds = {
        window_direction_monitor_fallback = false,
    },
})

hl.bind("SUPER + F1", hl.dsp.exec_cmd("~/.config/hypr-native/scripts/desktop wallpaper random"))
hl.bind("SUPER + SHIFT + F1", hl.dsp.exec_cmd("~/.config/hypr-native/scripts/desktop wallpaper choose"))

-- Step through local or unallocated workspace numbers on the focused monitor.
hl.unbind("SUPER + Tab")
hl.bind("SUPER + Tab", hl.dsp.focus({ workspace = "r-1" }), { repeating = true })
hl.unbind("ALT + Tab")
hl.bind("ALT + Tab", hl.dsp.focus({ workspace = "r+1" }), { repeating = true })
hl.bind("SUPER + SHIFT + D", require("utils.show-desktop"))

-- Move windows between workspaces on the focused monitor only.
hl.unbind("CTRL + SUPER + SHIFT + Left")
hl.bind("CTRL + SUPER + SHIFT + Left", hl.dsp.window.move({ workspace = "r-1" }), { repeating = true })
hl.unbind("CTRL + SUPER + SHIFT + Right")
hl.bind("CTRL + SUPER + SHIFT + Right", hl.dsp.window.move({ workspace = "r+1" }), { repeating = true })

-- Keep the communication workspace independent from Discord.
-- SUPER+D shows/hides it; SUPER+ALT+D moves a window there or back to the desktop.
local vars = require("variables")
local function move_special(name)
    return function()
        local win = hl.get_active_window()
        if not win or not win.workspace then
            return
        end

        local target = "special:" .. name
        if win.workspace.name == target then
            local monitor = win.monitor
            if not monitor or not monitor.active_workspace then
                return
            end
            target = monitor.active_workspace.id
        end

        hl.dispatch(hl.dsp.window.move({ workspace = target, window = win }))
    end
end
hl.bind("SUPER + ALT + D", move_special("C"))
hl.bind("SUPER + ALT + M", move_special("M"))

hl.bind("SUPER + SHIFT + K", hl.dsp.exec_cmd("swaync-client -t"))

-- Give tiled windows a sensible size when toggling them to floating.
-- Change these percentages to adjust the default floating size.
local fn = require("utils.functions")
local floating_width_percent = 55
local floating_height_percent = 70

hl.unbind(vars.kbToggleWindowFloating)
hl.bind(vars.kbToggleWindowFloating, function()
    local win = hl.get_active_window()
    if not win then
        return hl.dispatch(hl.dsp.no_op())
    end

    if win.floating then
        return hl.dispatch(hl.dsp.window.float({ action = "off", window = win }))
    end

    hl.dispatch(hl.dsp.window.float({ action = "on", window = win }))

    local size = fn.resize_by_screen(floating_width_percent, floating_height_percent)
    if size then
        size.window = win
        hl.dispatch(hl.dsp.window.resize(size))
    end

    hl.dispatch(hl.dsp.window.center({ window = win }))
end)

-- Native popups animate their placement relative to Waybar.
hl.layer_rule({ match = { namespace = "native-popup-.*" }, no_anim = true })
hl.layer_rule({ match = { namespace = "native-rust-popup-.*" }, animation = "slide top" })
hl.layer_rule({ match = { namespace = "swaync-control-center" }, animation = "slide top" })
hl.layer_rule({ match = { namespace = "native-osd" }, animation = "fade" })
hl.layer_rule({ match = { namespace = "native-doors" }, no_anim = true })
hl.layer_rule({
    match = { namespace = "native-popup-.*|native-rust-popup-.*|native-osd|swaync-control-center|swaync-notification-window" },
    blur = true,
    ignore_alpha = 0,
})

require("utils.popup-dismiss")
