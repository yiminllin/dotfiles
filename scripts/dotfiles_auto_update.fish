#!/usr/bin/env fish

# Dotfiles auto-update and config reload script
if test -d ~/dotfiles
    cd ~/dotfiles
    set run_onchange ./scripts/run_onchange.sh

    # Try to pull. --ff-only ensures it aborts if there is a merge conflict.
    if git pull --ff-only >/dev/null 2>&1
        # Restore pinned revisions for the active Neovim profile.
        set -l config_home ~/.config
        if test -n "$XDG_CONFIG_HOME"
            set config_home "$XDG_CONFIG_HOME"
        end
        set -l app nvim
        if test -n "$NVIM_APPNAME"
            set app "$NVIM_APPNAME"
        end
        set -l config "$config_home/$app"
        set -l lock "$config/nvim-pack-lock.json"
        if test -f "$lock"
            set -l sync nvim --headless -i NONE -u "$config/init.lua" -l scripts/sync_nvim_packages.lua
            if test -x $run_onchange
                $run_onchange nvim-pack (path resolve -- "$lock") scripts/sync_nvim_packages.lua -- $sync
            else
                $sync
            end
            or echo "Neovim package sync failed" >&2
        end

        # Update Tmux plugins
        if test -f ~/.tmux/plugins/tpm/bin/update_plugins
            if test -x $run_onchange
                $run_onchange tmux-plugins tmux/.tmux.conf -- bash -c '~/.tmux/plugins/tpm/bin/update_plugins all >/dev/null 2>&1'
            else
                ~/.tmux/plugins/tpm/bin/update_plugins all >/dev/null 2>&1
            end
        end

        # Reload configs
        source ~/.config/fish/config.fish >/dev/null 2>&1
        if type -q tmux
            tmux source-file ~/.tmux.conf >/dev/null 2>&1
        end
        
        echo "Dotfiles updated"
    else
        echo "Merge conflict - manual resolution required"
    end

    cd -
end
