return function(selector)
    local window = hl.get_window(selector)
    local workspace = window and window.workspace
    local monitor = workspace and workspace.monitor
    if not workspace or not monitor then return end

    if workspace.special then
        -- Hyprland opens a special workspace on the focused monitor.
        if hl.get_active_monitor() ~= monitor then
            hl.dispatch(hl.dsp.focus({ monitor = monitor.name }))
        end
        if monitor.active_special_workspace ~= workspace then
            monitor:set_special_workspace(workspace)
        end
    elseif monitor.active_special_workspace then
        monitor:set_special_workspace(nil)
    end

    if hl.get_active_window() ~= window then
        hl.dispatch(hl.dsp.focus({ window = window }))
    end
end
