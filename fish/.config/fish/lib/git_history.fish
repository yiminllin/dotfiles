function __git_history_file
    set -l session fish
    set -q fish_history; and set session "$fish_history"
    test -z "$fish_private_mode"; and test -n "$session"; or return 1
    printf '%s\n' "$__fish_user_data_dir/$session.git-context"
end

function __git_history_capture --on-event fish_preexec
    set -e __git_history_pending
    __git_history_file >/dev/null; or return
    string match -qr '^\s' -- "$argv[1]"; and return
    set -l context (command git rev-parse --path-format=absolute --git-common-dir --abbrev-ref HEAD 2>/dev/null)
    if test (count $context) -eq 2
        set -l repo (path basename (path dirname -- "$context[1]"))
        set -g __git_history_pending "$argv[1]" "$repo" "$context[2]"
    else
        set -g __git_history_pending "$argv[1]" "$PWD" ""
    end
end

function __git_history_save --on-event fish_prompt
    set -q __git_history_pending[1]; or return
    set -l pending $__git_history_pending
    set -e __git_history_pending
    set -l file (__git_history_file); or return
    # Fish makes the new history entry visible at the next prompt.
    set -l entry (builtin history search --exact --case-sensitive --max=1 --show-time='%s%t' -z -- "$pending[1]" | string split0)
    set -q entry[1]; or return
    # This runs at every prompt. Skip Python site packages for this stdlib-only helper.
    printf '%s' "$entry" | command python3 -IS "$__fish_config_dir/lib/git_history.py" "$file" "$pending[2]" "$pending[3]"
end

function __git_history_widget
    set -l file (__git_history_file)
    if test -z "$file"
        fzf-history-widget
        return
    end

    builtin history merge
    set -l query (commandline | string collect)
    set -lx FZF_DEFAULT_OPTS (__fzf_defaults '')
    set -lx FZF_DEFAULT_OPTS_FILE
    set -l selection (builtin history search --show-time='%s%t' -z \
        | FISH_GIT_HISTORY_COLUMNS=right command python3 -IS "$__fish_config_dir/lib/git_history.py" "$file" \
        | command fzf --read0 --print0 --ansi --no-multi --no-multi-line \
            --delimiter='\t' --with-nth=3,1 --freeze-right=1 --ellipsis=' ' --scheme=history --query="$query" \
            --preview='printf "%s\n" {2} {4..}' --preview-window=up:2:hidden \
            --bind=ctrl-r:toggle-sort,alt-t:toggle-preview \
        | string split0)
    if set -q selection[1]
        set -l fields (string split -m 3 \t -- "$selection[1]")
        commandline -r -- "$fields[4]"
    else
        # Erase the picker with the terminal's default background.
        printf '\e[0m\e[J'
    end
    commandline -f repaint
end

bind \cr __git_history_widget
bind -M insert \cr __git_history_widget
