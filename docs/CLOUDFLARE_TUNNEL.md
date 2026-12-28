# Publish yimin.page

1. Serve the built site with Nginx at `http://127.0.0.1:18080`.
2. In [Cloudflare Tunnels](https://dash.cloudflare.com/?to=/:account/tunnels), create a tunnel. Use **Red Hat (64-bit)** to register `cloudflared` on Fedora once. Keep the token out of Git.
3. Add a **Published application** route from `yimin.page` (no subdomain) to `http://127.0.0.1:18080`.
4. Test `https://yimin.page` from another device.

The site is public by default. For it to survive a reboot, enable both services at boot.
