set -g fish_color_normal 293d52
set -g fish_color_param 293d52
set -g fish_color_end 293d52
set -g fish_pager_color_description 293d52
set -g fish_color_command 314e9e
set -g fish_color_keyword 314e9e
set -g fish_pager_color_prefix 314e9e
set -g fish_color_quote 507615
set -g __fish_git_prompt_color_stagedstate 507615
set -g fish_color_operator b05226
set -g fish_color_redirection b05226
set -g fish_color_comment 6b7785
set -g fish_color_autosuggestion 6b7785
set -g fish_pager_color_progress 6b7785
set -g fish_color_escape 087a77
set -g fish_color_cwd 087a77
set -g fish_color_match 087a77
set -g fish_color_ssh 087a77
set -g __fish_git_prompt_color_branch 087a77
set -g __fish_git_prompt_color_upstream 087a77
set -g __fish_git_prompt_color_dirtystate 7b651f
set -g fish_color_valid_path 087a77 --underline
set -g fish_color_error b13e35
set -g fish_color_cancel b13e35
set -g fish_color_selection 1f3042 --background=e1e9cc
set -g fish_pager_color_selected_background 1f3042 --background=e1e9cc
set -g fish_color_search_match 1f3042 --background=f6eed6 --bold --underline
set -g fish_pager_color_background 293d52 --background=f4f1e6
if test -r ~/.config/paper/fzf.opts; and read -l paper_fzf < ~/.config/paper/fzf.opts
    if not string match -q -- "*$paper_fzf" "$FZF_DEFAULT_OPTS"
        set -gx FZF_DEFAULT_OPTS (string trim -- "$FZF_DEFAULT_OPTS $paper_fzf")
    end
end
