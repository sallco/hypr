local function contains(layer, cursor)
    return cursor.x >= layer.x and cursor.x < layer.x + layer.w
       and cursor.y >= layer.y and cursor.y < layer.y + layer.h
end

local function dismiss_command(layer)
    local pilot = layer.namespace:match("^native%-rust%-popup%-(%a+)$")
    if pilot then
        return "gapplication action local.hyprnative.panels dismiss \"'" .. pilot .. "'\""
    end
    local panel = layer.namespace:match("^native%-popup%-(%a+)$")
    if panel then
        return "gapplication action local.hyprnative." .. panel .. " dismiss"
    elseif layer.namespace == "swaync-control-center" then
        return "swaync-client -cp"
    end
end

-- A click can dismiss only a popup that existed when the button was pressed.
-- Checking both ends keeps a drag that started inside the popup from closing it.
local pressed_outside = {}

local function record_press(button)
    local candidates = {}
    pressed_outside[button] = candidates
    local cursor = hl.get_cursor_pos()
    if not cursor then return end

    for _, layer in ipairs(hl.get_layers()) do
        if layer.mapped and dismiss_command(layer) and not contains(layer, cursor) then
            candidates[layer.address] = layer.namespace
        end
    end
end

local function release_click(button)
    local candidates = pressed_outside[button]
    pressed_outside[button] = nil
    if not candidates or not next(candidates) then return end

    local cursor = hl.get_cursor_pos()
    if not cursor then return end
    for _, layer in ipairs(hl.get_layers()) do
        if layer.mapped and candidates[layer.address] == layer.namespace and not contains(layer, cursor) then
            local command = dismiss_command(layer)
            if command then hl.exec_cmd(command) end
        end
    end
end

for _, button in ipairs({ "mouse:272", "mouse:273", "mouse:274" }) do
    hl.bind(button, function() record_press(button) end, {
        non_consuming = true,
        transparent = true,
        ignore_mods = true,
    })
    hl.bind(button, function() release_click(button) end, {
        non_consuming = true,
        transparent = true,
        ignore_mods = true,
        release = true,
    })
end
