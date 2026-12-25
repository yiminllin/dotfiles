if status is-interactive
    # Commands to run in interactive sessions can go here
end

fish_add_path --prepend --move --path "$HOME/.local/bin"

################################################################################
# Theme
################################################################################
if test -r ~/.config/paper/fish.fish
    source ~/.config/paper/fish.fish
end

################################################################################
# Scrollback pager
################################################################################
function tmux_scrollback_pager
    tmux capture-pane -S - -p > /tmp/tmux_full_scrollback.txt && nvim -c "normal G" /tmp/tmux_full_scrollback.txt
end

################################################################################
# Abbreviations
################################################################################
# Better defaults
abbr -a cp cp -ir
abbr -a mv mv -i
abbr -a rm rm -ir

# Better CLI tools
abbr -a v nvim
abbr -a ls eza -lah --git
if command -q bat
    abbr -a cat bat
else if command -q batcat
    abbr -a cat batcat
end
abbr -a du dust
abbr -a top btop
abbr -a gs git-spice

# Convenience
abbr -a qr review --quick
abbr -a ... cd ../..
abbr -a .... cd ../../..
abbr -a vdesk ssh -L 8888:localhost:8888 yilin@yilin.vdesk.cloud.aurora.tech
abbr -a sb tmux_scrollback_pager

function to_devbox
    set -l devbox_host devbox_yimin_lin.int.flyzipline.com
    set -l ssh_options
    set -l ip_file ~/.config/devbox/ssh-ip

    # Some Wi-Fi DNS resolvers strip private IP answers via DNS rebinding protection.
    # A local IP override bypasses DNS while preserving the hostname's SSH host key check.
    if test -r "$ip_file"
        if read -l devbox_ip < "$ip_file"; and test -n "$devbox_ip"
            set ssh_options -o HostName=$devbox_ip -o HostKeyAlias=$devbox_host
        end
    end

    TERM=xterm-256color command kitten ssh $ssh_options \
        -L 3030:localhost:3030 -i ~/.ssh/id_ed25519_zipline ubuntu@$devbox_host $argv
end
abbr -a devbox to_devbox

abbr -a fs_notes_sync 'mkdir -p ~/Desktop/notes && rsync -az --delete -e "ssh -i ~/.ssh/id_ed25519_zipline" ubuntu@devbox_yimin_lin.int.flyzipline.com:/home/ubuntu/github/FlightSystems/notes/ ~/Desktop/notes/'
abbr -a syncfs "mutagen sync create --name flightsystems --ignore-vcs -i '/bazel-*' -i '/.aspect/rules/**' -i '/build/' -i '/fc_build/' -i '/target/' -i '/FlightCode/perception/target/' -i '/local_artifacts/' -i '/outputs/' -i '/plan_configs/' -i '/peregrine_out/' -i '/.starling/' -i '/.zip_sim/' -i '/harness_out/' -i '/gnc_lasca_outputs/' -i '/doc_cpp/' -i '/doc_python/' -i '/.phoenix/' -i '/ci_workdir/' -i '/compile_commands.json' -i '/rust-project.json' -i '/execution_log.binpb.zst' -i '.cache/' -i '.mypy_cache/' -i '.pytest_cache*/' -i '.ruff_cache/' -i '.hypothesis/' -i '__pycache__/' -i '*.pyc' -i '*.pyo' -i '.DS_Store' -i '.coverage' -i 'coverage.xml' -i 'htmlcov/' -i '.venv/' -i 'venv/' -i 'pyenv/' -i '.pyenv/' -i '.hil-env/' -i 'flight_systems_venv/' -i 'python*-env/' -i '.python*-env/' -i 'node_modules/' -i '/firmware2/out/' -i '/firmware2/tools/build/' -i '/firmware2/.presubmit/' -i '/firmware2/src/fw2_rpc/' -i '/firmware2/src/rpc/fw2_rpc/' -i '/DetectAndAvoid/build/' -i '/DetectAndAvoid/.metaflow/' -i '/DetectAndAvoid/cached_flight_logs/' -i '/DetectAndAvoid/cached_encounter_data/' -i '/DetectAndAvoid/daa_env/' -i '/DetectAndAvoid/local_scratchpad/' -i '/DetectAndAvoid/scratch_pads/' -i '/gnc/droid/build/' -i '/gnc/winch/build/' -i '/gnc/zip/build/' ~/FlightSystems ubuntu@devbox_yimin_lin.int.flyzipline.com:/home/ubuntu/github/FlightSystems"

function jira_list_fzf
    set q '(assignee = currentUser() OR reporter = currentUser()) AND status NOT IN ("Done", "Canceled") ORDER BY duedate ASC, parent, created ASC'
    set u (string trim --right --chars=/ "$JIRA_API_BASE_URL")

    curl -sS -u "$JIRA_API_USERNAME:$JIRA_API_TOKEN" -G "$u/rest/api/3/search/jql" \
        --data-urlencode "jql=$q" \
        --data-urlencode 'maxResults=50' \
        --data-urlencode 'fields=summary,parent,status,duedate' |
        jq -r '
          def p(n): tostring | if length > n then .[0:n-1] + "…" else . + (" " * (n - length)) end;
          def status_color:
            . as $s
            | ($s | gsub("^\\s+|\\s+$"; "") | ascii_downcase) as $n
            | if $n == "done" then "\u001b[32m\($s)\u001b[0m"
              elif $n == "in review" then "\u001b[35m\($s)\u001b[0m"
              elif $n == "in progress" then "\u001b[33m\($s)\u001b[0m"
              elif $n == "select for development" then "\u001b[95m\($s)\u001b[0m"
              else $s end;
          .issues[]
          | [.key, (.fields.summary // ""), (.fields.parent.fields.summary // "-"), (.fields.status.name // "-"), (.fields.duedate // "-")] as $x
          | "\($x[1]|p(100))  \($x[2]|p(100))  \($x[3]|p(24)|status_color)  \($x[4])\t\($x[0])"
        ' |
        fzf \
            --ansi \
            --no-sort \
            --layout=default \
            --height=100% \
            --delimiter='\t' \
            --with-nth=1 \
            --header='SUMMARY                                                                                              PARENT SUMMARY                                                                                       STATUS                    DUE' \
            --preview='jira issue view {2} --comments 5' \
            --preview-window=up:60%:wrap \
            --bind='enter:become(jira issue view {2} --comments 10)'
end
abbr -a jl jira_list_fzf

function jira_create_phoenix
    set summary (string join ' ' $argv)
    test -n "$summary"; or return 1
    jira issue create -t Task -s "[Phoenix] $summary" -C Phoenix --custom team=Simulation -a "Yimin Lin" --no-input
end

abbr -a jm --set-cursor 'jira issue move %'
abbr -a jms --set-cursor 'jira issue move % "Select for Development"'
abbr -a jmp --set-cursor 'jira issue move % "In Progress"'
abbr -a jmr --set-cursor 'jira issue move % "In Review"'
abbr -a jmd --set-cursor 'jira issue move % Done'
abbr -a je --set-cursor 'set f (mktemp); nvim $f; and jira issue edit % -b (string collect < $f) --no-input; rm -f $f'
abbr -a jc --set-cursor 'set f (mktemp); nvim $f; and jira issue comment add % --template $f --no-input; rm -f $f'
abbr -a jn --set-cursor 'jira_create_phoenix %'

function to_dev_container_flight_software
    set -l secrets_file "$HOME/.config/dev-secrets/flightsystems.fish"
    if not test -f "$secrets_file"
        echo "Missing $secrets_file" >&2
        return 1
    end
    source "$secrets_file"
    cd ~/github/FlightSystems && direnv exec . devcontainer-fs --flightsystems -- env JIRA_API_TOKEN="$JIRA_API_TOKEN" BUILDKITE_API_TOKEN="$BUILDKITE_API_TOKEN" JIRA_API_USERNAME='yimin.lin@flyzipline.com' JIRA_API_BASE_URL='https://flyzipline.atlassian.net/' bash -il
end
abbr -a fs to_dev_container_flight_software 

function find_all_local_zipline_logs
    set log_paths_joined (find ~/github/FlightSystems/.phoenix/logs/latest/**/*.{zml,zml.zst} | sed 's|^|fs://|g' | paste -sd ',')
    echo $log_paths_joined
    set encoded_log_paths (python3 -c "import urllib.parse; import sys; print(urllib.parse.quote(sys.argv[1], safe=''))" "$log_paths_joined")
    echo "https://baraza2.platform.flyzipline.com/log_plots?id=$encoded_log_paths"
end
abbr -a ldb_url find_all_local_zipline_logs
abbr -a ldb "log_data_bridge -i '/home/ubuntu/github/FlightSystems/.starling/**/*.{zml,zst}" -i "/home/ubuntu/github/FlightSystems/.phoenix/logs/latest/**/*.{zml,zst}'"
abbr -a awslogin aws sso login --no-browser

# Git
abbr -a gst git status
abbr -a gd git diff
abbr -a ga git add
abbr -a gc --set-cursor 'git commit -m "%"'
abbr -a gca --set-cursor 'git commit --amend'
abbr -a gp git push
abbr -a gl git log --oneline -n 10

# Git Spice
abbr -a gsl git-spice log long
abbr -a gsbc --set-cursor 'git-spice branch create yiminlin/%'
abbr -a gsbd --set-cursor 'git-spice branch delete yiminlin/%'
abbr -a gsu git-spice up
abbr -a gsd git-spice down
abbr -a gsm git-spice trunk
abbr -a gsur git-spice upstack restack
abbr -a gsus git-spice upstack submit
abbr -a gsrc git-spice rebase continue 
abbr -a gsra git-spice rebase abort
abbr -a gsrs git-spice repo sync

# Note
abbr -a note --set-cursor 'echo "- %" >> ~/notes/docs/reference/quick_notes.md'

# Git Worktree Helper
function git_worktree_add --description "Interactive Adding Git Worktree"
    set location $argv[1]
    switch $location
        case "local"
            set branch (git branch --format='%(refname:short)' | fzf --prompt="Select Branch > " | string trim)
        case "remote"
            set branch (git branch -r | fzf --prompt="Select Branch > " | string trim | string replace 'origin/' '')
    end
    if test -n "$branch"
        set repo (basename (git rev-parse --show-toplevel))
        set repo_name (string replace -a '.' '-' $repo)
        set branch_name (string replace -a '/' '-' $branch)
        set folder_name "$repo_name-$branch_name"
        set worktree_path "$HOME/$folder_name"
        echo "Creating worktree for $branch in $worktree_path"
        if git worktree add "$worktree_path" "$branch"
            set exclude_file (git -C "$worktree_path" rev-parse --git-path info/exclude)
            grep -Fxq -- "notes/" "$exclude_file"; or echo "notes/" >> "$exclude_file"
            fsw_init_worktree "$worktree_path"
            ~/.tmux/tmux-sessionizer "$worktree_path"
        end
    end
end

function git_worktree_remove --description "Interactive Removing Git Worktree"
    set worktree_out (git worktree list | fzf --prompt="Select Worktree to Remove > ")
    if test -n "$worktree_out"
        set worktree_path (echo "$worktree_out" | awk '{print $1}')
        set bazel_output_base ""

        if command -q bazel; and test -d "$worktree_path"
            if pushd "$worktree_path" >/dev/null
                set bazel_output_base (command bazel info output_base 2>/dev/null | string trim)
                command bazel shutdown >/dev/null 2>/dev/null
                popd >/dev/null
            end
        end

        if git worktree remove "$worktree_path"
            if test -n "$bazel_output_base"; and test -e "$bazel_output_base"; and string match -q -- "$HOME/.cache/bazel/_bazel_*/*" "$bazel_output_base"
                echo "Removing Bazel output_base: $bazel_output_base"
                command chmod -R u+w -- "$bazel_output_base"
                command rm -rf -- "$bazel_output_base"
            else if test -n "$bazel_output_base"; and test -e "$bazel_output_base"
                echo "Skipping Bazel output_base outside expected cache: $bazel_output_base"
            end
        end
    end
end

function git_worktree --description "Interactive Git Worktree"
    set action $argv[1]
    switch $action
        case "add"
            git_worktree_add $argv[2]
        case "remove"
            git_worktree_remove
    end
end
abbr -a gw git_worktree
abbr -a gwa git_worktree add
abbr -a gwal git_worktree add local
abbr -a gwar git_worktree add remote
abbr -a gwr git_worktree remove

function nvim_help --description "View command help in vim"
    $argv --help 2>&1 | nvim -R -c 'set ft=man' -
end
abbr -a h nvim_help

# Man pager
set -x MANPAGER 'nvim +Man!'

function rexi_string --description "Test regex on the input string"
    echo $argv | rexi
end
abbr -a rexi rexi_string

# Show hidden files in completion
set -U fish_complete_hidden 1

# Force true color support for Node.js apps (like cursor-agent) in tmux            
set -gx FORCE_COLOR 3                                                              
# Tell apps we have a light background (fixes cursor-agent theme detection in tmux)
set -gx COLORFGBG "0;15"                                                           
set -gx PHOENIX_LOG_UPLOAD_S3_PREFIX "s3://developers-local-sim-logs/yimin.lin"

################################################################################
# FZF
################################################################################
fish_add_path -p $HOME/.fzf/bin
if type -q fzf
    fzf --fish | source
    if status is-interactive; and functions -q fzf-history-widget; and command -q python3
        and test -r "$__fish_config_dir/lib/git_history.fish"
        source "$__fish_config_dir/lib/git_history.fish"
    end
end

################################################################################
# Vi-Mode System Clipboard
################################################################################
# Cursor shape always block - For kitty cursor tail
set -g fish_cursor_insert block
set -g fish_cursor_visual block

function fish_clipboard_copy --description "Copy selection to system clipboard"
    if command -v pbcopy &> /dev/null
        # macOS
        commandline -b | pbcopy
    else if command -v wl-copy &> /dev/null
        # Linux Wayland (Fedora)
        commandline -b | wl-copy
    else if command -v xclip &> /dev/null
        # Linux X11 (Fedora, Ubuntu)
        commandline -b | xclip -selection clipboard
    else
        echo "No clipboard utility found"
    end
end

# git spice
fish_add_path -m $HOME/go/bin

# Pi
abbr -a piu 'command pi update --all'
function pi --description "Run Pi and name its tmux session for TD"
    if status is-interactive; and set -q TMUX_PANE; and test -n "$TMUX_PANE"; and command -q tmux
        # Clear a stale pane name before starting a new Pi session.
        command tmux set-option -pt "$TMUX_PANE" -u @pi_agent_name >/dev/null 2>/dev/null
        set -l current_name (command tmux show-option -pv -t "$TMUX_PANE" @pi_agent_name 2>/dev/null | string trim)

        if test -z "$current_name"
            set -l agent_name
            read -P "Pi agent name: " agent_name
            set agent_name (string trim -- "$agent_name")

            if test -z "$agent_name"
                set agent_name (path basename "$PWD")
            end

            if test -n "$agent_name"
                command tmux set-option -pt "$TMUX_PANE" @pi_agent_name "$agent_name" >/dev/null 2>/dev/null
            end
        end
    end

    set -l status_reader "$HOME/.tmux/pi-agent-status"
    set -l status_token
    if set -q TMUX_PANE; and test -n "$TMUX_PANE"; and command -q tmux; and command -q python3; and test -f "$status_reader"
        set status_token (command python3 "$status_reader" start "$TMUX_PANE" 2>/dev/null)
    end

    set -l scratch_root (command git rev-parse --show-toplevel 2>/dev/null)
    if not set -q scratch_root[1]
        set scratch_root "$PWD"
    end
    set -lx PI_SCRATCH_DIR "$HOME/.pi/scratch/"(path resolve -- "$scratch_root" | string replace -r '^/' '')
    if not set -q QUIET_TOOLS_ARTIFACT_DIR
        set -fx QUIET_TOOLS_ARTIFACT_DIR "$PI_SCRATCH_DIR/quiet-tools/outputs"
    end
    if not set -q QUIET_TOOLS_INDEX
        set -fx QUIET_TOOLS_INDEX "$PI_SCRATCH_DIR/quiet-tools/index.jsonl"
    end

    set -lx PI_FFF_MODE tools-only
    if test -n "$status_token"
        set -lx PI_PROGRAM_STATUS 1
        command pi $argv
    else
        command pi $argv
    end
    set -l pi_status $status

    if test -n "$status_token"
        command python3 "$status_reader" stop "$TMUX_PANE" "$status_token" 2>/dev/null
    end

    if status is-interactive; and set -q TMUX_PANE; and test -n "$TMUX_PANE"; and command -q tmux
        command tmux set-option -pt "$TMUX_PANE" -u @pi_agent_name >/dev/null 2>/dev/null
    end

    return $pi_status
end

# direnv hook
direnv hook fish | source
