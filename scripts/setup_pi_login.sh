#!/usr/bin/env bash
set -eu

provider=$(python3 -c 'import json; print(json.load(open("pi/.pi/agent/settings.json"))["defaultProvider"])')
check=(pi auth check --provider "$provider" --no-refresh --json)
# A missing provider also returns 1. Only missing credentials require login.
if result=$("${check[@]}"); then
    exit 0
elif [[ $? != 1 ]] || ! python3 -c 'import json, sys; sys.exit(json.load(sys.stdin).get("reason") != "credentials_not_configured")' <<<"$result"; then
    echo "Pi auth check failed. Leaving credentials unchanged." >&2
    exit 1
fi

if [[ ! -t 0 || ! -t 1 ]]; then
    echo "Pi login deferred. Run: pi auth login $provider --no-browser" >&2
    exit 0
fi
echo "Sign in to Pi ($provider). Credentials stay on this machine."
pi auth login "$provider" --no-browser
"${check[@]}" >/dev/null
