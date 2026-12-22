#!/bin/sh
# Installs the Notivago relay on your own server.
#
#   sh install.sh check   relay.example.com   looks, changes nothing
#   sh install.sh install relay.example.com   installs or updates
#   sh install.sh remove                      removes only what it installed
#
# Answers in "name=value" lines, which the Notivago app reads.
set -eu
export LC_ALL=C PATH="/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"

DO=${1:-check}
HOST=${2:-}
PORT=8787
BIN=/usr/local/bin/notivago-relay
ENV=/etc/notivago-relay.env
UNIT=/etc/systemd/system/notivago-relay.service
CADDY=/etc/caddy/Caddyfile
MARK="# Managed by Notivago"
BACKUP=/var/backups/notivago
CADDY_KEY=/usr/share/keyrings/notivago-caddy.gpg
CADDY_LIST=/etc/apt/sources.list.d/notivago-caddy.list

say() { printf '%s=%s\n' "$1" "$2"; }
stop() { say error "$1"; exit 1; }

# Name of the program listening on a port, or nothing.
on_port() { ss -ltnpH "sport = :$1" 2>/dev/null | sed -n 's/.*users:(("\([^"]*\)".*/\1/p' | head -1; }
caddy_is_ours() { grep -qs -e "$MARK" -e '^# Notivago relay' "$CADDY"; }

# Older systems do not carry Caddy: then it comes from its own makers.
get_caddy() {
    export DEBIAN_FRONTEND=noninteractive NEEDRESTART_MODE=l NEEDRESTART_SUSPEND=1
    apt-get update -qq || true
    if ! apt-cache show caddy >/dev/null 2>&1; then
        apt-get install -y -qq --no-install-recommends ca-certificates curl gnupg
        curl -fsSL https://dl.cloudsmith.io/public/caddy/stable/gpg.key | gpg --batch --yes --dearmor -o "$CADDY_KEY"
        echo "deb [signed-by=$CADDY_KEY] https://dl.cloudsmith.io/public/caddy/stable/deb/debian any-version main" >"$CADDY_LIST"
        chmod 644 "$CADDY_KEY" "$CADDY_LIST"
        apt-get update -qq
    fi
    apt-get install -y -qq --no-install-recommends caddy
}

look() {
    [ "$(id -u)" = 0 ] || stop not_root
    [ -d /run/systemd/system ] && command -v apt-get >/dev/null && command -v ss >/dev/null || stop system_not_supported
    . /etc/os-release
    case "$ID" in ubuntu | debian) ;; *) stop system_not_supported ;; esac
    say system "$PRETTY_NAME"
    ARCH=$(uname -m)
    say arch "$ARCH"
    [ "$ARCH" = x86_64 ] || stop arch_not_supported
    INSTALLED=no
    if [ -f "$ENV" ]; then INSTALLED=$(timeout 3 "$BIN" --version 2>/dev/null | awk '{print $2}' || true); fi
    say installed "${INSTALLED:-old}"
    say disk_mb "$(df -Pm / | awk 'NR == 2 { print $4 }')"
    say port_80 "$(on_port 80)"
    say port_443 "$(on_port 443)"

    case "$HOST" in
        *.* ) ;;
        *) stop bad_address ;;
    esac
    case "$HOST" in *[!A-Za-z0-9.-]* | -* | .*) stop bad_address ;; esac
    THERE=$(getent ahosts "$HOST" | awk '{print $1}' | sort -u)
    HERE=$(ip -o addr show scope global | awk '{sub("/.*", "", $4); print $4}')
    MATCH=no
    for a in $THERE; do for b in $HERE; do [ "$a" = "$b" ] && MATCH=yes; done; done
    # A server knows its own name by a loopback address.
    case "$THERE" in 127.* | ::1*) MATCH=yes ;; esac
    [ -n "$THERE" ] || MATCH=missing
    say address_points_here "$MATCH"
    [ "$MATCH" = missing ] && stop address_not_found

    if [ -n "$(on_port 443)" ] && ! caddy_is_ours; then stop port_443_in_use; fi
    if [ -s "$CADDY" ] && ! caddy_is_ours; then stop caddy_in_use; fi
    if [ -n "$(on_port $PORT)" ] && [ ! -f "$ENV" ]; then stop port_8787_in_use; fi
    [ "$(df -Pm / | awk 'NR == 2 { print $4 }')" -ge 300 ] || stop disk_full
    say ready yes
}

put() {
    look
    [ -s "${NOTIVAGO_BIN:-}" ] || stop program_missing
    mkdir -p "$BACKUP" && chmod 700 "$BACKUP"
    for f in "$BIN" "$UNIT" "$CADDY"; do [ -f "$f" ] && cp -p "$f" "$BACKUP/$(basename "$f").before"; done

    [ -f "$ENV" ] || (umask 077 && printf 'NOTIVAGO_TOKEN=%s\n' "$(od -An -N24 -tx1 /dev/urandom | tr -d ' \n')" >"$ENV")
    install -m 755 "$NOTIVAGO_BIN" "$BIN.new" && mv "$BIN.new" "$BIN"
    cat >"$UNIT" <<UNIT
[Unit]
Description=Notivago relay
After=network-online.target
Wants=network-online.target

[Service]
ExecStart=/usr/local/bin/notivago-relay
# NOTIVAGO_TOKEN=... readable by root only
EnvironmentFile=/etc/notivago-relay.env
Environment=NOTIVAGO_LISTEN=127.0.0.1:8787
Environment=NOTIVAGO_BEHIND_PROXY=1
Restart=always
RestartSec=2
# No user, files or privileges of its own, and little memory.
DynamicUser=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
NoNewPrivileges=yes
CapabilityBoundingSet=
RestrictAddressFamilies=AF_INET AF_INET6
SystemCallFilter=@system-service
MemoryMax=256M
LimitNOFILE=16384

[Install]
WantedBy=multi-user.target
UNIT
    systemctl daemon-reload
    systemctl enable notivago-relay >/dev/null 2>&1
    systemctl restart notivago-relay
    say step relay_running

    if ! command -v caddy >/dev/null; then
        # Masked, so that it cannot start with its default page on port 80.
        systemctl mask caddy >/dev/null 2>&1
        if ! (get_caddy) >"$BACKUP/apt.log" 2>&1; then
            systemctl unmask caddy >/dev/null 2>&1
            say detail "$(grep -E '^(E|W):|curl:|gpg:' "$BACKUP/apt.log" | tail -1)"
            stop caddy_not_installed
        fi
        command -v curl >/dev/null || apt-get install -y -qq --no-install-recommends curl >/dev/null 2>&1
        : >"$BACKUP/caddy-installed-by-notivago"
    fi
    TLS='issuer acme {
			disable_http_challenge
		}'
    [ "${NOTIVAGO_TEST:-}" = 1 ] && TLS='issuer internal'
    cat >"$CADDY" <<CADDY
$MARK. Port 80 is never used.
{
	auto_https disable_redirects
	# Their messages carry the addresses of visitors.
	log default {
		exclude http.handlers.reverse_proxy http.log.error http.stdlib tls.handshake
	}
}

$HOST {
	tls {
		$TLS
	}
	reverse_proxy 127.0.0.1:$PORT {
		flush_interval -1
	}
}
CADDY
    systemctl unmask caddy >/dev/null 2>&1
    systemctl enable caddy >/dev/null 2>&1
    systemctl restart caddy
    say step https_starting

    INSECURE=$([ "${NOTIVAGO_TEST:-}" = 1 ] && echo -k || true)
    for _ in $(seq 1 30); do
        if curl -fsS $INSECURE --max-time 5 --resolve "$HOST:443:127.0.0.1" "https://$HOST/health" >/dev/null 2>&1; then
            . "$ENV"
            say connect "https://$HOST#$NOTIVAGO_TOKEN"
            return
        fi
        sleep 2
    done
    stop https_failed
}

take_out() {
    [ "$(id -u)" = 0 ] || stop not_root
    systemctl disable --now notivago-relay >/dev/null 2>&1 || true
    if [ -f "$BACKUP/caddy-installed-by-notivago" ] && caddy_is_ours; then
        systemctl disable --now caddy >/dev/null 2>&1 || true
        rm -f "$CADDY"
        DEBIAN_FRONTEND=noninteractive NEEDRESTART_SUSPEND=1 apt-get purge -y -qq caddy >/dev/null 2>&1 || true
    fi
    rm -rf "$BIN" "$ENV" "$UNIT" "$BACKUP" "$CADDY_KEY" "$CADDY_LIST"
    systemctl daemon-reload
    say removed yes
}

case "$DO" in
    check) look ;;
    install) put ;;
    remove) take_out ;;
    *) stop unknown_action ;;
esac
