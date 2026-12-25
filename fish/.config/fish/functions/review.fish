function __review_lua_string --argument-names value
    set value (string replace -a '\\' '\\\\' -- "$value")
    set value (string replace -a "'" "\\'" -- "$value")
    printf "'%s'\n" "$value"
end

function __review_shell_string --argument-names value
    set value (string replace -a "'" "'\\''" -- "$value")
    printf "'%s'\n" "$value"
end

function __review_caller
    if not set -q TMUX; or test -z "$TMUX"; or not command -q tmux
        echo 'review: the main Pi session requires tmux' >&2
        return 1
    end
    set -l caller "$TMUX_PANE"
    if test -z "$caller"
        set caller (command tmux display-message -p '#{pane_id}')
        or return 1
    end
    test -n "$caller"; or return 1
    echo "$caller"
end

function __review_find_pi --argument-names repo_root title caller
    set -l panes (command tmux list-panes -s -t "$caller" -F '#{pane_id}|#{@pi_agent_name}|#{@pi_review_repo}|#{pane_current_command}|#{pane_start_command}|#{pane_current_path}|#{@pi_session_id}')
    or return 2
    for pane in $panes
        set -l fields (string split '|' -- "$pane")
        if test "$fields[2]" = "$title"; and begin
                test "$fields[3]" = "$repo_root"; or begin
                    test -z "$fields[3]"; and test "$fields[6]" = "$repo_root"
                end
            end
            if set -q TD_PI_SESSION_ID; and test -n "$TD_PI_SESSION_ID"
                if test "$fields[7]" != "$TD_PI_SESSION_ID"
                    continue
                end
                if not contains -- "$fields[4]" fish bash zsh sh
                    echo "$fields[1]"
                    return 0
                end
            end
            if test "$fields[4]" = pi; or begin
                    string match -q '*exec pi*' -- "$fields[5]"
                    and not contains -- "$fields[4]" fish bash zsh sh
                end
                echo "$fields[1]"
                return 0
            end
        end
    end
    return 1
end

function __review_link_pi --argument-names agent caller
    command tmux set-option -pt "$caller" @review_pi "$agent"
    and command tmux set-option -pt "$agent" @review_editor "$caller"
end

function __review_open_pi --argument-names repo_root title caller boundary pi_args
    set -l title_arg (__review_shell_string "$title")
    set -l launch "tmux set-option -pt \"\$TMUX_PANE\" allow-passthrough off; tmux set-option -pt \"\$TMUX_PANE\" @pi_agent_name $title_arg; tmux select-pane -t \"\$TMUX_PANE\" -T $title_arg; exec pi --name $title_arg $pi_args"
    set -l window (command tmux display-message -pt "$caller" '#{window_id}')
    or return 1
    set -l pane_id (command tmux new-window -d -a -t "$window" -n "Pi: $title" -P -F '#{pane_id}' -c "$repo_root" "$launch")
    or return 1
    command tmux set-option -pt "$pane_id" @pi_review_repo "$repo_root"
    command tmux set-option -pt "$pane_id" @pi_review_boundary "$boundary"
    if test -n "$TD_PI_SESSION_ID"; and test "$(command tmux show-option -wqv -t "$caller" @td_agent_session)" = "$TD_PI_SESSION_ID"
        command tmux set-option -wt "$pane_id" @td_agent_session "$TD_PI_SESSION_ID"
    end
    __review_link_pi "$pane_id" "$caller"
    or return 1
    echo "review: started Pi in a separate window (Ctrl-j to focus)"
end

function __review_start_pi --argument-names repo_root title bootstrap_path boundary refresh kind linked_quick
    command -q pi; or return 1
    set -l caller (__review_caller)
    or return 1
    set -l session_arg
    if test -n "$TD_PI_SESSION_ID"; and begin
            test -n "$bootstrap_path"; or test "$linked_quick" = 1
        end
        set session_arg "--session-id "(__review_shell_string "$TD_PI_SESSION_ID")
    end
    if test -z "$bootstrap_path"
        set -l pr_permission ''
        if test "$kind" = pr
            set pr_permission ' Read-only GitHub queries for this PR in its repository are also authorized using existing authentication.'
        end
        set -l context_arg (__review_shell_string "This is a quick Diffview review. The user authorizes read-only inspection of the pinned Git range $boundary and this repository without asking again.$pr_permission This permission does not authorize source edits, GitHub writes, login, credential inspection, unrelated network access, or changing the pinned range. Do not generate a review guide automatically.")
        __review_open_pi "$repo_root" "$title" "$caller" "$boundary" "--append-system-prompt $context_arg $session_arg"
        return $status
    end
    set -l existing (__review_find_pi "$repo_root" "$title" "$caller")
    set -l found $status
    if test $found -gt 1
        return 1
    end
    set -l guide_path (path dirname "$bootstrap_path")/guide.json
    set -l prompt "/skill:pr-human-review-guide The user explicitly authorizes creating and updating $guide_path and $guide_path.tmp, including outside $repo_root, for this review session. This is prior permission for those two files only; do not request it again. The requested guide also authorizes read-only GitHub queries and needed PR/base-ref fetches for this review in its repository using existing authentication, without another approval prompt. It does not authorize other writes, login, credential inspection, unrelated network access, or source/GitHub changes. Read and execute this review bootstrap, then stay in review assistant mode: $bootstrap_path"
    if test $found = 0
        __review_link_pi "$existing" "$caller"
        or return 1
        set -l previous (command tmux show-option -pqv -t "$existing" @pi_review_boundary)
        if test "$previous" != "$boundary"; or test "$refresh" = 1
            command tmux send-keys -t "$existing" -l "$prompt"
            and command tmux send-keys -t "$existing" M-Enter
            or return 1
            command tmux set-option -pt "$existing" @pi_review_boundary "$boundary"
        end
        set -l service_command "/review-service "(path dirname "$bootstrap_path")
        command tmux send-keys -t "$existing" -l "$service_command"
        and command tmux send-keys -t "$existing" Enter
        or return 1
        command tmux set-option -pt "$existing" @pi_review_repo "$repo_root"
        echo "review: reusing Pi session $title"
        return 0
    end
    set -l prompt_arg (__review_shell_string "$prompt")
    set -l directory_arg (__review_shell_string (path dirname "$bootstrap_path"))
    if not set -q session_arg[1]
        set -l service_file (path dirname "$bootstrap_path")/review-service.json
        if test -r "$service_file"
            set -l saved (command python3 -c 'import json, os, sys, time
try:
    with open(sys.argv[1]) as f:
        owner = json.load(f)
    if not isinstance(owner, dict) or owner.get("cwd") != sys.argv[2]:
        sys.exit(0)
    pid, updated = owner.get("pid"), owner.get("updated_at")
    if type(pid) is int and pid > 1 and isinstance(updated, (int, float)) and time.time() * 1000 - updated < 10000:
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            pass
        except PermissionError:
            sys.exit(2)
        else:
            sys.exit(2)
    session = owner.get("session")
    if isinstance(session, str) and os.path.isabs(session) and session.endswith(".jsonl") and os.path.isfile(session):
        print(session)
except (OSError, ValueError):
    pass' "$service_file" "$repo_root")
            if test $status -eq 2
                echo 'review: this review already has a running Pi session' >&2
                return 1
            end
            if test -n "$saved"
                set session_arg "--session "(__review_shell_string "$saved")
                if test "$refresh" != 1
                    command python3 -c 'import json, sys
try:
    with open(sys.argv[1]) as f:
        ctx = json.load(f)["context"]
    sys.exit(0 if [ctx["base_oid"], ctx["head_oid"]] == sys.argv[2].split("..") else 1)
except (OSError, ValueError, TypeError, KeyError):
    sys.exit(1)' "$guide_path" "$boundary"
                    and set prompt_arg ""
                end
            end
        end
    end
    __review_open_pi "$repo_root" "$title" "$caller" "$boundary" "--review-dir $directory_arg $session_arg $prompt_arg"
end

function __review_prepare_rust --argument-names root base head forced_target helper
    set -l targets
    if test -z "$forced_target"; and not test -f "$root/tools/ide/rust_analyzer_json.py"
        return 0
    end

    set -l checkout (command git -C "$root" rev-parse --verify HEAD)
    if test "$checkout" != "$head"; or not command git -C "$root" diff --quiet HEAD --
        if test -n "$forced_target"
            echo 'review: --rust-target requires a clean checkout of the reviewed head' >&2
            return 1
        end
        return 0
    end
    if test -n "$forced_target"
        set targets "$forced_target"
    else
        set targets (command python3 "$helper" "$root" "$base" "$head" $argv[6..-1])
        or return 0 # The metadata check must not block opening a review.
        if not set -q targets[1]
            return 0
        end
    end
    if command -q rust_analyzer_json
        echo "review: preparing rust-project.json for $(string join ' ' -- $targets)"
        command env BUILD_WORKSPACE_DIRECTORY="$root" rust_analyzer_json $targets
        and return 0
        echo 'review: could not prepare rust-project.json' >&2
    else
        echo 'review: rust_analyzer_json is not on PATH; load the Bazel IDE tools first' >&2
    end
    test -z "$forced_target"
end

function review --description "Open Diffview with a Pi review assistant"
    argparse h/help quick no-agent refresh-guide rust-target= prepare-pr= prepared-pr= td-task= -- $argv
    or return 2
    if set -q _flag_help
        echo 'usage: review [--no-agent] [--refresh-guide] [--rust-target //package:target] [pr-number-or-url]'
        echo '       review --quick [--rust-target //package:target] [pr-number-or-url]'
        return 0
    end
    if test (count $argv) -gt 1
        echo 'review: expected at most one PR number or URL' >&2
        return 2
    end
    if set -q _flag_quick; and begin
            set -q _flag_no_agent; or set -q _flag_refresh_guide
        end
        echo 'review: --quick opens Pi without a guide; omit --no-agent and --refresh-guide' >&2
        return 2
    end
    if set -q _flag_rust_target; and not string match -rq '^//[^:[:space:]]*:[^:[:space:]]+$' -- "$_flag_rust_target"
        echo 'review: --rust-target expects a Bazel label such as //package:target' >&2
        return 2
    end
    set -l selector $argv
    set -l refresh 0
    set -l no_agent 0
    if set -q _flag_refresh_guide
        set refresh 1
    end
    if set -q _flag_no_agent
        set no_agent 1
    end
    if test $refresh = 1 -a $no_agent = 1
        echo 'review: --refresh-guide requires the agent; omit --no-agent' >&2
        return 2
    end

    if test $no_agent = 0; and begin
            not set -q TMUX; or test -z "$TMUX"; or not command -q tmux; or not command -q pi
        end
        if set -q _flag_quick
            echo 'review: --quick requires tmux and pi' >&2
            return 1
        end
        echo "review: opening without the Pi agent; it requires tmux and pi" >&2
        set no_agent 1
    end

    set -l root (command git rev-parse --show-toplevel 2>/dev/null)
    or begin
        echo 'review: not inside a git repository' >&2
        return 1
    end
    set -l source_path (path resolve (status filename))
    set -l lib (path dirname "$source_path")/../lib
    if set -q _flag_prepare_pr
        command python3 "$lib/review_pr.py" prepare "$root" "$_flag_prepare_pr" $_flag_td_task
        return $status
    end
    set -l remote (command git -C "$root" remote get-url origin 2>/dev/null)
    set -l repo_key (string replace -r '\.git/?$' '' -- "$remote")
    set repo_key (string replace -r '/+$' '' -- "$repo_key")
    set repo_key (string replace -r '^.*[:/]' '' -- "$repo_key")
    test -n "$repo_key"; or set repo_key (basename "$root")

    set -l kind branch
    set -l metadata '{}'
    set -l label (command git -C "$root" branch --show-current)
    test -n "$label"; or set label HEAD
    set -l base
    set -l head
    if set -q selector[1]; or set -q _flag_prepared_pr
        set kind pr
        set -l plan "$_flag_prepared_pr"
        if set -q selector[1]
            set plan (command python3 "$lib/review_pr.py" prepare "$root" "$selector")
            or return 1
            set root (command python3 -c 'import json,sys; print(json.loads(sys.argv[1])["worktree"])' "$plan")
            or return 1
        end
        set -l fields (command python3 "$lib/review_pr.py" unpack "$root" "$plan")
        or return 1
        set base "$fields[1]"
        set head "$fields[2]"
        set label "$fields[3]"
        set metadata "$fields[4]"
    else
        set -l base_ref
        set -l candidates
        if command -q git-spice
            set -l spice_lines (command git-spice --no-prompt down --dry-run 2>/dev/null)
            if test $status = 0
                for line in $spice_lines
                    set -l trimmed (string trim -- "$line")
                    set -l token (string match -r -g '^(\S+)' -- "$trimmed")
                    if not contains -- "$token" WRN INF ERR FTL; and test -n "$trimmed"
                        set -a candidates "$trimmed"
                        break
                    end
                end
            end
        end
        if string match -q '*FlightSystems*' -- "$remote"
            set -a candidates origin/develop develop
        else
            set -a candidates origin/main main
        end
        for candidate in $candidates
            if command git -C "$root" rev-parse --verify --quiet "$candidate^{commit}" >/dev/null
                set base_ref "$candidate"
                break
            end
        end
        if test -z "$base_ref"
            echo 'review: no usable local base; fetch/update the base ref, then retry' >&2
            return 1
        end
        set head (command git -C "$root" rev-parse 'HEAD^{commit}')
        or return 1
        set base (command git -C "$root" merge-base "$base_ref" "$head")
        or return 1
    end
    set -l boundary "$base..$head"
    set -l safe_label (string replace -ra '[^A-Za-z0-9._-]+' '-' -- "$label")
    set -l guide_dir "$HOME/notes/projects/$repo_key/branch-reviews/$safe_label"
    if test "$kind" = pr
        set guide_dir "$HOME/notes/projects/$repo_key/pr-reviews/$label"
    end
    set -l title "review-$label"
    set -l guide "$guide_dir/guide.json"
    set -l bootstrap "$guide_dir/assistant-bootstrap.md"
    set -l linked_quick 0
    if set -q _flag_quick
        if set -q _flag_prepared_pr; and test -n "$TD_PI_SESSION_ID"
            set linked_quick 1
        end
        if test "$kind" = pr
            set title "quick_review:$repo_key#$label"
        else if test "$label" = HEAD
            set -l short_head (command git -C "$root" rev-parse --short "$head")
            set title "quick_review:$repo_key@$short_head"
        else
            set title "quick_review:$repo_key/$label"
        end
        set guide ''
        set bootstrap ''
    end
    if test -n "$TD_PI_AGENT_NAME"; and begin
            not set -q _flag_quick; or test $linked_quick = 1
        end
        set title "$TD_PI_AGENT_NAME"
    end
    set -l context (command python3 -c 'import json,sys
root,key,kind,label,base,head,guide,title,metadata,no_agent=sys.argv[1:]
p=json.loads(metadata)
url=p.get("url", "")
parts=url.split("/")
print(json.dumps(dict(repo=root,repo_key=key,context_kind=kind,pr_number=p.get("number"),pr_title=p.get("title"),pr_body=p.get("body"),pr_url=url,owner=parts[3] if len(parts)>4 else None,repo_name=parts[4] if len(parts)>4 else None,base_oid=base,head_oid=head,diffview_rev_arg=base+".."+head,path=guide or None,review_label=label,assistant_name=title if guide and no_agent=="0" else None)))' "$root" "$repo_key" "$kind" "$label" "$base" "$head" "$guide" "$title" "$metadata" "$no_agent")
    or return 1

    set -l paths
    if string match -q '*FlightSystems*' -- "$remote"
        set paths . ':!notes' ':!.pi/skills'
    end
    if not set -q _flag_quick; or set -q _flag_rust_target
        __review_prepare_rust "$root" "$base" "$head" "$_flag_rust_target" "$lib/review_rust_project.py" $paths
        or return 1
    end
    set -l diff_args "$boundary"
    if set -q paths[1]
        set -a diff_args -- $paths
    end
    set -l diff_json (command python3 -c 'import json,sys; print(json.dumps(sys.argv[1:]))' $diff_args)
    if test $no_agent = 0; and test -n "$bootstrap"
        command mkdir -p "$guide_dir"
        or return 1
        printf '%s\n' "# Persistent Diffview review assistant

Review context (use these exact immutable revisions, not the checked-out branch):
$context

Refresh requested: $refresh
Guide: $guide
Local comments: $guide_dir/diffview-review.json
Hunk inventory (read-only, published by Neovim): $guide_dir/review-hunks.json

Read the pr-human-review-guide skill and its output templates. Review only git diff $boundary with the same path exclusions as Diffview: $diff_json. Use the supplied PR body as claims to verify against code. Keep source inspection within $root. Read-only GitHub queries and needed PR/base-ref fetches for this review in its repository are authorized using existing authentication; do not ask again. Preserve the exact review boundary above; report remote drift rather than switching revisions. Do not initiate login, inspect credentials, use unrelated network access, or mutate GitHub or source files.

Artifact write permission: the user invoked review and explicitly authorizes creating and updating $guide and $guide.tmp throughout this review session, even though their directory may be outside $root. This is the approved exception to the source-directory boundary, not permission for arbitrary external writes. Use $guide.tmp for atomic replacement of $guide. Do not ask for this permission again. Never edit $guide_dir/diffview-review.json.

Follow the Overview → Section → Hunk contract in references/output-templates.md. Use code-explainer for the numbered Review flow and anchored core code. Reuse the flow in each section with that section highlighted. Explain Why and What without a checks block. Explain Why, Core code change, and the actual source lines for each substantive hunk. Use short, plain sentences and carry one concrete example through the guide when it helps. Read review-hunks.json and assign every exact hunk ID once, including file-level entries. Preserve accurate content and stable IDs when updating. Include context.base_oid=$base and context.head_oid=$head. Stay available for direct conversation and guide refinements.

The review-service extension runs each Diffview thread in a separate Pi session. Workers can edit tracked local files only when the reviewer asks. It records all questions and replies in your context without interrupting you. You own the shared guide; child sessions must not edit it. Use the shared review state and thread updates when answering follow-ups or updating the guide. Never edit diffview-review.json; Neovim owns it. Do not post or resolve anything on GitHub." >"$bootstrap"
    end

    set -l context_lua (__review_lua_string "$context")
    set -l diff_lua (__review_lua_string "$diff_json")
    set -l startup "require('utils.diffview_review').set_active_guide_context(vim.json.decode($context_lua)); local args = vim.json.decode($diff_lua); table.insert(args, 1, '--imply-local=false'); vim.api.nvim_cmd({cmd='DiffviewOpen',args=args}, {})"
    set -l agent_command "lua vim.defer_fn(function() require('utils.diffview_review').jump_to_initial_guide_file() end, 200)"
    if test $no_agent = 0
        set -l command_json (command python3 -c 'import json,sys; print(json.dumps(["fish","-c","source \"$argv[1]\"; __review_start_pi $argv[2..-1]","--"]+sys.argv[1:]))' "$source_path" "$root" "$title" "$bootstrap" "$boundary" "$refresh" "$kind" "$linked_quick")
        set -l command_lua (__review_lua_string "$command_json")
        set agent_command "lua vim.defer_fn(function() vim.system(vim.json.decode($command_lua), {text=true}, function(result) vim.schedule(function() vim.notify(vim.trim(result.stdout .. result.stderr), result.code == 0 and vim.log.levels.INFO or vim.log.levels.WARN, {title='Review agent'}) end) end) end, 200)"
    end
    # Bazel's Cargo wrapper can lack runfiles outside its launch environment.
    set -l nvim_path $PATH
    set -l cargo (command -s cargo)
    if string match -q '*/bazel/tools/bazel_env/bin/cargo' -- "$cargo"; and test -x "$HOME/.cargo/bin/cargo"
        set -p nvim_path "$HOME/.cargo/bin"
    end
    if not set -q _flag_quick
        set startup "vim.api.nvim_create_autocmd('User', {pattern='DiffviewViewPostLayout', once=true, callback=function() local view = require('diffview.lib').get_current_view(); view.emitter:on('files_updated', function() vim.schedule(function() if require('diffview.lib').get_current_view() == view then require('utils.diffview_review').open_review_tui('scrollview') end end); return true end) end}); $startup"
    end
    # Keep existing splits intact. A single-pane caller already has the full window.
    if test "$no_agent" = 0
        set -l window (command tmux display-message -pt "$TMUX_PANE" -F '#{?#{>:#{window_panes},1},#{window_id},}')
        if test -n "$window"
            command tmux new-window -a -t "$window" -n "$title" -c "$root" env PATH=(string join : $nvim_path) nvim "+lua $startup" "+$agent_command"
            return $status
        end
    end
    PATH=$nvim_path command sh -c 'cd "$1" && shift && exec "$@"' -- "$root" nvim "+lua $startup" "+$agent_command"
    set -l result $status
    if test $no_agent = 0; and test -n "$TMUX_PANE"
        command tmux set-option -put "$TMUX_PANE" @review_pi
    end
    return $result
end
