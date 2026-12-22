# notivago-relay

Passes sealed messages between a laptop running Notivago and its phone. It cannot read them: the key only travels in the pairing QR code. Messages stay in memory for up to 12 hours; nothing is written to disk or logged.

```sh
cargo build --release
NOTIVAGO_TOKEN=$(openssl rand -hex 24) ./target/release/notivago-relay
```

Each person runs their own: without the token (32 characters or more) every request is refused, and the server does not even start without one unless `NOTIVAGO_OPEN=1`. The service reads it from `/etc/notivago-relay.env`.

Put it behind HTTPS with [Caddy](deploy/Caddyfile) or [nginx](deploy/nginx.conf), and set `NOTIVAGO_BEHIND_PROXY=1` only then, so that each visitor has their own limit. A hardened [systemd service](deploy/notivago-relay.service) is included. `GET /health` tells whether it is up.

On the laptop, `NOTIVAGO_RELAY=https://relay.example.com#TOKEN,https://ntfy.sh` uses yours first and the other as a backup.
