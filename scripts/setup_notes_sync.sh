#!/usr/bin/env bash
# Full bootstrap only. Restrict unattended activation to known hosts and notes remotes.
set -eu
config=$HOME/.config/dotfiles
repo=$HOME/dotfiles
notes=$HOME/notes
host=${DOTFILES_HOST:-}
if [[ -f $config/host ]]; then
    saved=$(<"$config/host")
    [[ -z $host || $host == "$saved" ]] || exit 0
    host=$saved
fi
case "$(uname -s):$host" in
    Linux:home-fedora|Linux:work-fs|Darwin:home-mac|Darwin:work-mac) ;;
    *) exit 0 ;;
esac
if [[ -f $config/notes-sync && $(<"$config/notes-sync") != "$host" ]]; then
    exit 0
fi

github_user() {
    gh api user --jq .login 2>/dev/null || true
}

export GIT_TERMINAL_PROMPT=0
if [[ ${1:-} == --prepare && ! -e $notes && ! -L $notes ]]; then
    # Keep work tokens and Git credential helpers out of the personal clone.
    unset GH_TOKEN GITHUB_TOKEN GH_HOST
    helper='!unset GH_TOKEN GITHUB_TOKEN GH_HOST;'
    gh_config=${GH_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/gh}
    account=$(github_user)
    if [[ $account != yiminllin && ( -n $account || -f $gh_config/hosts.yml ) ]]; then
        export GH_CONFIG_DIR=$HOME/.config/gh-notes
        helper+=' GH_CONFIG_DIR="$HOME/.config/gh-notes"'
        account=$(github_user)
    fi
    if [[ $account != yiminllin ]]; then
        if [[ ! -t 0 || ! -t 1 ]]; then
            echo 'Private notes need a personal GitHub login. Rerun bootstrap in a terminal.' >&2
            exit 1
        fi
        echo 'Sign in to GitHub as yiminllin for private notes.'
        mkdir -p "$config"
        GIT_CONFIG_GLOBAL="$config/gh-gitconfig" gh auth login --hostname github.com --web --git-protocol https
        if [[ $(github_user) != yiminllin ]]; then
            echo 'Expected yiminllin. Notes were not cloned.' >&2
            exit 1
        fi
    fi
    exec git clone --branch main -c credential.https://github.com.helper= \
        -c "credential.https://github.com.helper=$helper gh auth git-credential" \
        https://github.com/yiminllin/notes.git "$notes"
fi

if [[ ! -f $repo/scripts/notes_sync.py || ! -d $notes/.git ]] ||
    [[ $(git -C "$notes" branch --show-current) != main ]]; then
    echo 'Expected ~/dotfiles and a ~/notes checkout on main. Nothing moved.' >&2
    exit 1
fi

origin='^(git@github\.com:|git@github-personal:|ssh://git@github\.com/|https://github\.com/)yiminllin/notes(\.git)?$'
if ! [[ $(git -C "$notes" remote get-url --all origin) =~ $origin &&
        $(git -C "$notes" remote get-url --push --all origin) =~ $origin ]]; then
    echo 'Expected yiminllin/notes as the only origin destination.' >&2
    exit 1
fi

if [[ ${1:-} == --prepare ]]; then
    changes=$(git -C "$notes" status --porcelain)
    if [[ -n $changes ]]; then
        echo 'Keeping local changes in ~/notes. Skipping the bootstrap pull.'
        exit 0
    fi
    GIT_SSH_COMMAND='ssh -o BatchMode=yes' git -C "$notes" fetch --no-tags origin refs/heads/main
    exec git -C "$notes" merge --ff-only --no-overwrite-ignore FETCH_HEAD
fi

echo "Enabling automatic notes commits and pushes on $host."
mkdir -p "$config"
[[ -f $config/host ]] || printf '%s\n' "$host" > "$config/host"
[[ -f $config/notes-sync ]] || printf '%s\n' "$host" > "$config/notes-sync"

case $host in
    home-fedora)
        systemctl --user link "$repo"/systemd/notes-sync.{service,timer}
        systemctl --user daemon-reload
        systemctl --user enable --now notes-sync.timer
        linger=$(loginctl show-user "$(id -u)" -p Linger --value)
        if [[ $linger == no ]]; then
            echo 'Enabling lingering so all your user services can run without login.'
            loginctl enable-linger "$(id -un)"
        fi
        ;;
    work-fs)
        # Future servers start the watcher from .tmux.conf.
        if tmux has-session 2>/dev/null; then
            tmux run-shell -b 'python3 -B ~/dotfiles/scripts/notes_sync.py --watch'
        fi
        ;;
    *-mac)
        agent=local.notes-sync
        domain=gui/$(id -u)
        plist=$HOME/Library/LaunchAgents/$agent.plist
        mkdir -p "$HOME/Library/LaunchAgents"
        [[ $plist -ef $repo/launchd/$agent.plist ]] || ln -s "$repo/launchd/$agent.plist" "$plist"
        launchctl print "$domain/$agent" >/dev/null 2>&1 || launchctl bootstrap "$domain" "$plist"
        ;;
esac
