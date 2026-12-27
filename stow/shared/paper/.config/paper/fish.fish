set -g fish_color_normal 203345
set -g fish_color_param 203345
set -g fish_color_end 203345
set -g fish_pager_color_description 203345
set -g fish_color_command 53589a
set -g fish_color_keyword 53589a
set -g fish_pager_color_prefix 53589a
set -g fish_color_quote 2f4941
set -g __fish_git_prompt_color_stagedstate 2f4941
set -g fish_color_operator 944523
set -g fish_color_redirection 944523
set -g fish_color_comment 5e6973
set -g fish_color_autosuggestion 5e6973
set -g fish_pager_color_progress 5e6973
set -g fish_color_escape 057e5a
set -g fish_color_cwd 057e5a
set -g fish_color_match 057e5a
set -g fish_color_ssh 057e5a
set -g __fish_git_prompt_color_branch 057e5a
set -g __fish_git_prompt_color_upstream 057e5a
set -g __fish_git_prompt_color_dirtystate 786022
set -g fish_color_valid_path 057e5a --underline
set -g fish_color_error a33b3a
set -g fish_color_cancel a33b3a
set -g fish_color_selection 122339 --background=fae2bf
set -g fish_pager_color_selected_background 122339 --background=fae2bf
set -g fish_color_search_match 122339 --background=f5ead2 --bold --underline
set -g fish_pager_color_background 203345 --background=f6f1e7
if test -r ~/.config/paper/fzf.opts; and read -l paper_fzf < ~/.config/paper/fzf.opts
    if not string match -q -- "*$paper_fzf" "$FZF_DEFAULT_OPTS"
        set -gx FZF_DEFAULT_OPTS (string trim -- "$FZF_DEFAULT_OPTS $paper_fzf")
    end
end
