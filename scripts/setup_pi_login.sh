#!/usr/bin/env bash
set -eu

provider=$(python3 -c 'import json; print(json.load(open("pi/.pi/agent/settings.json"))["defaultProvider"])')
check=(pi auth check --provider "$provider" --no-refresh)
# Only status 1 means a login is needed.
if "${check[@]}" >/dev/null; then
    exit 0
elif [[ $? != 1 ]]; then
    echo "Pi auth check failed. Leaving credentials unchanged." >&2
    exit 1
fi

if [[ ! -t 0 || ! -t 1 ]]; then
    echo "Pi login deferred. Run: pi auth login $provider" >&2
    exit 0
fi
echo "Sign in to Pi ($provider). Credentials stay on this machine."
pi auth login "$provider"
"${check[@]}"
