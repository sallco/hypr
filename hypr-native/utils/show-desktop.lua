local previews = {}

local function nearest_empty(origin, monitor)
    local unavailable = {}
    for _, workspace in ipairs(hl.get_workspaces()) do
        if workspace.id and (workspace.monitor ~= monitor or not workspace.is_empty) then
            unavailable[workspace.id] = true
        end
    end

    -- Named workspaces have no numeric position. Search from 1 in that case.
    local start = origin.id or 0
    local distance = 1
    while true do
        local right = start + distance
        local left = start - distance
        if not unavailable[right] then
            return right
        end
        if left > 0 and not unavailable[left] then
            return left
        end
        distance = distance + 1
    end
end

hl.on("workspace.active", function(workspace)
    local monitor = workspace.monitor
    local preview = monitor and previews[monitor.name]
    if preview and not workspace.special and workspace.addressable_name ~= preview.target then
        previews[monitor.name] = nil
    end
end)

local function toggle_special(workspace)
    local name = workspace.addressable_name:gsub("^special:", "")
    hl.dispatch(hl.dsp.workspace.toggle_special(name))
end

return function()
    local monitor = hl.get_active_monitor()
    local current = monitor and monitor.active_workspace
    if not current then return end

    local special = monitor.active_special_workspace
    local preview = previews[monitor.name]
    previews[monitor.name] = nil
    if preview and preview.monitor == monitor and current.addressable_name == preview.target then
        if preview.origin.monitor == monitor and current ~= preview.origin then
            hl.dispatch(hl.dsp.focus({ workspace = preview.origin.addressable_name }))
        end
        if preview.special and preview.special.addressable_name and not special and not preview.special.active then
            toggle_special(preview.special)
        end
        return
    end

    if current.is_empty and not special then return end

    local target = current.is_empty and current.addressable_name or tostring(nearest_empty(current, monitor))
    previews[monitor.name] = { monitor = monitor, origin = current, target = target, special = special }
    if special then
        toggle_special(special)
    end
    if target ~= current.addressable_name then
        hl.dispatch(hl.dsp.focus({ workspace = target }))
    end
end
