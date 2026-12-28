# TD status server

Keeps the latest TD agent status from each host in memory. `td report-agents` sends it, and Board reads it.

| Client | Route | Identity |
| --- | --- | --- |
| Remote hosts | Cloudflare Access → tunnel → `127.0.0.1:18081` | Service token, signed by Cloudflare |
| Fedora | `$XDG_RUNTIME_DIR/td-status.sock` | Socket file permissions |

## Workflow

Live agent status uses HTTPS. `home-fedora` runs the server and is also one of its clients:

```text
+------------------------+                        +-----------------+           +------------------------------+
| CLIENT  home-mac       |                        |                 |           | SERVER  home-fedora          |
|   Sender (background)  |--- PUT state + text -->|                 |           |                              |
|   TD Board (screen)    |------- GET all ------->|                 |           | Status server (background)   |
+------------------------+                        | Cloudflare      |- tunnel ->|   checks signed ID           |
                                                  | Access          |           |   keeps the latest status    |
+------------------------+                        |                 |           |   of all 4 machines          |
| CLIENT  work-mac       |                        | checks service  |           |                              |
|   Sender (background)  |---- PUT state only --->| token, adds     |           +------------------------------+
|   TD Board (screen)    |------- GET all ------->| signed ID       |                ^           ^
+------------------------+                        |                 |                | PUT       | GET all
                                                  |                 |                |           |
+------------------------+                        |                 |           +------------------------------+
| CLIENT  work-fs        |                        |                 |           | CLIENT  home-fedora          |
|   Sender (background)  |---- PUT state only --->|                 |           |   Sender (background)        |
|   TD Board (screen)    |------- GET all ------->|                 |           |   TD Board (screen)          |
+------------------------+                        +-----------------+           +------------------------------+
                                                                                 same machine, so a local socket
```

The sender reports changes at once, plus a heartbeat every 30 seconds. Board reads every 5 seconds while it is open.

Tasks and notes use Git, where every machine is equal:

```text
+--------------------+   +--------------------+   +--------------------+   +--------------------+
| home-mac           |   | work-mac           |   | work-fs            |   | home-fedora        |
| Notes sync (job)   |   | Notes sync (job)   |   | Notes sync (job)   |   | Notes sync (job)   |
+--------------------+   +--------------------+   +--------------------+   +--------------------+
          ^                        ^                        ^                        ^
          |                        |                        |                        |
          v                        v                        v                        v
+-----------------------------------------------------------------------------------------------+
|                          GitHub: ~/notes repository (tasks and notes)                         |
+-----------------------------------------------------------------------------------------------+
```

## API

`PUT /status` replaces the caller's agents. The caller's identity sets the host, so a host cannot update another one:

```json
{ "<session id>": { "state": "RUN", "pin": [] } }
```

`GET /status` reads every host. A host is stale after 90 seconds without an update:

```json
{ "home-mac": { "agents": { "<session id>": { "state": "RUN", "pin": [] } }, "stale": false } }
```

The server stores the agent details without checking them. TD ignores entries it cannot read.

## Cloudflare

In [Zero Trust](https://one.dash.cloudflare.com/) → **Access controls**:

1. Create one service token per remote host, such as `td-home-mac`. Keep each Client Secret on its own host, outside Git.
2. Create a **Self-hosted** application for `td-status.yimin.page`. Add one **Service Auth** policy that includes those tokens.
3. Only then, add a tunnel route from `td-status.yimin.page` to `http://127.0.0.1:18081`.

## Fedora

Save `~/.config/td/status-server.json`. It contains no secrets:

```json
{
  "local_host": "home-fedora",
  "team_url": "https://<team>.cloudflareaccess.com",
  "audience": "<Application Audience (AUD) tag>",
  "clients": { "<Client ID>": "home-mac" }
}
```

```sh
dotfiles sync   # Build td, then start the services now and at boot
curl --unix-socket "$XDG_RUNTIME_DIR/td-status.sock" http://localhost/status
journalctl --user -u td-status-server -u td-report-agents
```

## Other hosts

Save the service token with mode 600 in `~/.config/td/access-headers`. On work-fs, use `~/data/.config/td/access-headers`, which survives a container rebuild:

```text
CF-Access-Client-Id: <Client ID>
CF-Access-Client-Secret: <Client Secret>
```

Then run `dotfiles sync`. It starts the sender now and whenever the machine starts it again:

| Host | Started by |
| --- | --- |
| home-mac, work-mac | launchd at login. Log: `~/.local/state/td-report-agents.log` |
| work-fs | tmux, from `.tmux.conf` |

Hosts named `work-*` send only agent states, not progress text.
