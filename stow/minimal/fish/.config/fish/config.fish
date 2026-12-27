# So Go-installed tools, fzf, and (on Debian) tarball nvim are in PATH after minimal install
fish_add_path -m $HOME/go/bin
fish_add_path $HOME/.fzf/bin $HOME/.local/bin

if not set -q DOTFILES_HOST; and test -r ~/.config/dotfiles/host
    set -l host (string collect < ~/.config/dotfiles/host)
    if string match -qr '^[a-z0-9]+(-[a-z0-9]+)*$' -- "$host"
        set -gx DOTFILES_HOST "$host"
    end
end

################################################################################
# Theme (optional: comment out if you prefer default)
################################################################################
if test -r ~/.config/paper/fish.fish
    source ~/.config/paper/fish.fish
end

################################################################################
# Abbreviations
################################################################################
abbr -a v nvim
abbr -a ... cd ../..
abbr -a .... cd ../../..

# Basic git
abbr -a gst git status
abbr -a gd git diff
abbr -a ga git add
abbr -a gc "git commit -m"
abbr -a gp git push
abbr -a gl "git log --oneline -n 10"

# Safer defaults (optional)
abbr -a cp cp -i
abbr -a mv mv -i
abbr -a rm rm -i

# Better CLI tools (if installed)
type -q eza && abbr -a ls eza -lah --git
type -q bat && abbr -a cat bat

################################################################################
# FZF built-in key bindings
################################################################################
if status is-interactive; and type -q fzf
    fzf --fish | source
end

################################################################################
# Completion
################################################################################
if not set -q fish_complete_hidden
    set -U fish_complete_hidden 1
end
