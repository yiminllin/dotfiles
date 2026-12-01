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

function __review_place_pi --argument-names agent caller
    set -l caller_window (command tmux display-message -p -t "$caller" '#{window_id}')
    or return 1
    set -l agent_window (command tmux display-message -p -t "$agent" '#{window_id}')
    or return 1
    if test "$caller_window" != "$agent_window"
        command tmux move-pane -d -v -l 40% -s "$agent" -t "$caller"
        or return 1
    end
    return 0
end

function __review_zoom_diff --argument-names caller
    set -l zoom (command tmux display-message -p -t "$caller" '#{window_zoomed_flag}:#{pane_active}')
    or return 1
    if test "$zoom" = '1:1'
        return
    end
    command tmux select-pane -t "$caller"
    and command tmux resize-pane -Z -t "$caller"
end

function __review_start_pi --argument-names repo_root title bootstrap_path boundary refresh
    command -q pi; or return 1
    set -l caller (__review_caller)
    or return 1
    set -l existing (__review_find_pi "$repo_root" "$title" "$caller")
    set -l found $status
    if test $found -gt 1
        return 1
    end
    set -l guide_path (path dirname "$bootstrap_path")/guide.json
    set -l prompt "/skill:pr-human-review-guide The user explicitly authorizes creating and updating $guide_path and $guide_path.tmp, including outside $repo_root, for this review session. This is prior permission for those two files only; do not request it again. The requested guide also authorizes read-only GitHub queries and needed PR/base-ref fetches for this review in its repository using existing authentication, without another approval prompt. It does not authorize other writes, login, credential inspection, unrelated network access, or source/GitHub changes. Read and execute this review bootstrap, then stay in review assistant mode: $bootstrap_path"
    if test $found = 0
        __review_place_pi "$existing" "$caller"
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
        __review_zoom_diff "$caller"
        echo "review: reusing Pi session $title"
        return 0
    end
    set -l title_arg (__review_shell_string "$title")
    set -l prompt_arg (__review_shell_string "$prompt")
    set -l directory_arg (__review_shell_string (path dirname "$bootstrap_path"))
    set -l session_arg
    if set -q TD_PI_SESSION_ID; and test -n "$TD_PI_SESSION_ID"
        set session_arg "--session-id "(__review_shell_string "$TD_PI_SESSION_ID")
    else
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
    set -l launch "tmux set-option -pt \"\$TMUX_PANE\" allow-passthrough off; tmux set-option -pt \"\$TMUX_PANE\" @pi_agent_name $title_arg; tmux select-pane -t \"\$TMUX_PANE\" -T $title_arg; exec pi --review-dir $directory_arg --name $title_arg $session_arg $prompt_arg"
    set -l pane_id (command tmux split-window -d -v -l 40% -t "$caller" -P -F '#{pane_id}' -c "$repo_root" "$launch")
    or return 1
    command tmux set-option -pt "$pane_id" @pi_review_repo "$repo_root"
    command tmux set-option -pt "$pane_id" @pi_review_boundary "$boundary"
    __review_zoom_diff "$caller"
    echo "review: started Pi in this window (prefix + z to show)"
end

function review --description "Open Diffview with a Pi review assistant in the same window"
    set -l refresh 0
    set -l no_agent 0
    set -l selector
    for arg in $argv
        switch $arg
            case --refresh-guide
                set refresh 1
            case --no-agent
                set no_agent 1
            case -h --help
                echo 'usage: review [--no-agent] [--refresh-guide] [pr-number-or-url]'
                return 0
            case '-*'
                echo "review: unknown option: $arg" >&2
                return 2
            case '*'
                if set -q selector[1]
                    echo 'review: expected at most one PR number or URL' >&2
                    return 2
                end
                set selector "$arg"
        end
    end
    if test $refresh = 1 -a $no_agent = 1
        echo 'review: --refresh-guide requires the agent; omit --no-agent' >&2
        return 2
    end

    if test $no_agent = 0; and begin
            not set -q TMUX; or test -z "$TMUX"; or not command -q tmux; or not command -q pi
        end
        echo "review: opening without the Pi agent; it requires tmux and pi" >&2
        set no_agent 1
    end

    set -l root (command git rev-parse --show-toplevel 2>/dev/null)
    or begin
        echo 'review: not inside a git repository' >&2
        return 1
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
    set -l base_ref
    set -l head_ref HEAD
    if set -q selector[1]
        set kind pr
        echo "review: looking up PR $selector..."
        set metadata (command gh pr view "$selector" --json number,title,url,body,baseRefName,headRefName)
        or return 1
        set -l fields (printf '%s' "$metadata" | command python3 -c 'import json,sys; p=json.load(sys.stdin); print(p["number"]); print(p["baseRefName"])')
        or return 1
        set label "$fields[1]"
        set base_ref "refs/remotes/origin/$fields[2]"
        set head_ref "refs/remotes/origin/pr/$label"
        echo "review: fetching PR $label and its base..."
        command git -C "$root" fetch origin "+refs/heads/$fields[2]:$base_ref" "+refs/pull/$label/head:$head_ref"
        or return 1
    else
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
    end

    set -l head (command git -C "$root" rev-parse "$head_ref^{commit}")
    or return 1
    set -l base (command git -C "$root" merge-base "$base_ref" "$head")
    or return 1
    set -l boundary "$base..$head"
    set -l safe_label (string replace -ra '[^A-Za-z0-9._-]+' '-' -- "$label")
    set -l guide_dir "$HOME/notes/projects/$repo_key/branch-reviews/$safe_label"
    if test "$kind" = pr
        set guide_dir "$HOME/notes/projects/$repo_key/pr-reviews/$label"
    end
    set -l title "review-$label"
    if set -q TD_PI_AGENT_NAME; and test -n "$TD_PI_AGENT_NAME"
        set title "$TD_PI_AGENT_NAME"
    end
    set -l guide "$guide_dir/guide.json"
    set -l bootstrap "$guide_dir/assistant-bootstrap.md"
    set -l source_path (path resolve (status filename))
    set -l context (command python3 -c 'import json,sys
root,key,kind,label,base,head,guide,title,metadata,no_agent=sys.argv[1:]
p=json.loads(metadata)
url=p.get("url", "")
parts=url.split("/")
print(json.dumps(dict(repo=root,repo_key=key,context_kind=kind,pr_number=p.get("number"),pr_title=p.get("title"),pr_body=p.get("body"),pr_url=url,owner=parts[3] if len(parts)>4 else None,repo_name=parts[4] if len(parts)>4 else None,base_oid=base,head_oid=head,diffview_rev_arg=base+".."+head,path=guide,review_label=label,assistant_name=title if no_agent=="0" else None)))' "$root" "$repo_key" "$kind" "$label" "$base" "$head" "$guide" "$title" "$metadata" "$no_agent")
    or return 1

    set -l diff_args "$boundary"
    if string match -q '*FlightSystems*' -- "$remote"
        set -a diff_args -- . ':!notes' ':!.pi/skills'
    end
    set -l diff_json (command python3 -c 'import json,sys; print(json.dumps(sys.argv[1:]))' $diff_args)
    if test $no_agent = 0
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

Follow the persistent code-centered Diffview contract in references/output-templates.md. Use code-explainer to coordinate source-backed code-diagram and core-code-extractor views of the same changed mechanism. Start with the highest-level entry point and explain the goal, before/after behavior, and end-to-end flow. Order the chunks by verified call flow: put the highest-level entry point first (link to it as context if unchanged). For each call in that flow, trace its changed implementation from caller to callee before returning to the next call. Explain a shared helper once and link back to it on later paths. Do not group all helpers into a separate low-level pass. Within each group, explain the role and key decisions before implementation details. Use one full-PR diagram and keep overview code excerpts short and anchored. Include review focus and validation gaps. Include context.base_oid=$base and context.head_oid=$head. Stay available for direct conversation and explicit Diffview guide refinements; iterate on this same guide as understanding changes. Neovim owns local comments, hunk/file read progress, and ownership scope. Read review-hunks.json and partition every exact inventory hunk ID into one ordered semantic chunk in guide.json chunks. Chunks can span files; separate hunks from one file can belong to different chunks. Give each chunk a stable id/title, one concise summary, checks, and hunks. Add a local diagram only if it adds context the overview does not cover. Use related groups for hunks that implement one behavior. Explain each group once: motivation, compact before/after code, and line-by-line explanation in code order. Use short code labels in the viewer and keep exact hunk IDs and line anchors in JSON. Use hunk_notes to explain standalone hunks or add details specific to a grouped hunk. Include file-level changes. Never invent hunk IDs, edit the inventory, or treat the chunks as independent commits. If a guide already exists, update it in place. Preserve accurate content and stable IDs. In each section, describe the role, schema, and flow before implementation details. Illustrate an important struct with a concrete example instance and use examples in suggestions when useful. A legacy guide without chunks needs this explicit upgrade; preserve its source-backed overview and discussions.

The review-service extension runs each Diffview thread in a separate Pi session. Workers can edit tracked local files only when the reviewer asks. It records all questions and replies in your context without interrupting you. You own the shared guide; child sessions must not edit it. Use the shared review state and thread updates when answering follow-ups or updating the guide. Never edit diffview-review.json; Neovim owns it. Do not post or resolve anything on GitHub." >"$bootstrap"
    end

    set -l context_lua (__review_lua_string "$context")
    set -l diff_lua (__review_lua_string "$diff_json")
    set -l startup "require('utils.diffview_review').set_active_guide_context(vim.json.decode($context_lua)); local args = vim.json.decode($diff_lua); table.insert(args, 1, '--imply-local=false'); vim.api.nvim_cmd({cmd='DiffviewOpen',args=args}, {})"
    set -l agent_command "lua vim.defer_fn(function() require('utils.diffview_review').jump_to_initial_guide_file() end, 200)"
    if test $no_agent = 0
        set -l command_json (command python3 -c 'import json,sys; print(json.dumps(["fish","-c","source \"$argv[1]\"; __review_start_pi $argv[2..-1]","--"]+sys.argv[1:]))' "$source_path" "$root" "$title" "$bootstrap" "$boundary" "$refresh")
        set -l command_lua (__review_lua_string "$command_json")
        set agent_command "lua vim.defer_fn(function() vim.system(vim.json.decode($command_lua), {text=true}, function(result) vim.schedule(function() vim.notify(vim.trim(result.stdout .. result.stderr), result.code == 0 and vim.log.levels.INFO or vim.log.levels.WARN, {title='Review agent'}) end) end) end, 200)"
    end
    # Bazel's Cargo wrapper can lack runfiles outside its launch environment.
    set -l nvim_path $PATH
    set -l cargo (command -s cargo)
    if string match -q '*/bazel/tools/bazel_env/bin/cargo' -- "$cargo"; and test -x "$HOME/.cargo/bin/cargo"
        set -p nvim_path "$HOME/.cargo/bin"
    end
    set startup "vim.api.nvim_create_autocmd('User', {pattern='DiffviewViewPostLayout', once=true, callback=function() local view = require('diffview.lib').get_current_view(); view.emitter:on('files_updated', function() vim.schedule(function() if require('diffview.lib').get_current_view() == view then require('utils.diffview_review').open_review_tui('scrollview') end end); return true end) end}); $startup"
    PATH=$nvim_path command nvim "+lua $startup" "+$agent_command"
end
