#!/bin/bash
# Uses the app on a simulated iPhone, with the real server and a pretend
# laptop. Leaves screenshots in shots/.
#   bash .github/try-iphone.sh Notivago.app
set -euo pipefail
app=$1
id=io.github.salientekill.notivago.phone
mkdir -p shots
work=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null || true; cat "$work"/*.log' EXIT

wait_for() { # seconds, what, command...
  local left=$1 what=$2; shift 2
  until "$@"; do
    left=$((left - 1))
    [ $left -gt 0 ] || { echo "FAILED: $what"; xcrun simctl io "$phone" screenshot shots/failed.png; exit 1; }
    sleep 1
  done
  echo "ok: $what"
}

phone=$(xcrun simctl list devices available -j | jq -r '[.devices | to_entries[] | select(.key | contains("iOS")) | .value[] | select(.name | startswith("iPhone"))] | last | .udid')
xcrun simctl boot "$phone"
xcrun simctl bootstatus "$phone" -b > /dev/null
xcrun simctl spawn "$phone" defaults write -g AppleLanguages -array pt-BR
xcrun simctl install "$phone" "$app"
start() { xcrun simctl launch "$phone" $id -AppleLanguages '(pt-BR)' -AppleLocale pt_BR; }

start
sleep 12
xcrun simctl io "$phone" screenshot shots/1-welcome.png
xcrun simctl ui "$phone" appearance dark
sleep 2
xcrun simctl io "$phone" screenshot shots/1-welcome-dark.png
xcrun simctl ui "$phone" appearance light
xcrun simctl terminate "$phone" $id

token=only-for-this-simulator-0123456789
NOTIVAGO_TOKEN=$token relay/target/debug/notivago-relay > "$work/relay.log" 2>&1 &
sleep 2
shared/target/debug/examples/laptop "http://127.0.0.1:8787#$token" "$work/laptop.json" > "$work/laptop.log" 2>&1 &
wait_for 20 "the pretend laptop is up" grep -q ready "$work/laptop.log"

folder="$(xcrun simctl get_app_container "$phone" $id data)/Library/Application Support/$id"
[ -d "$folder" ] || { echo "FAILED: the app did not make its folder"; exit 1; }
xattr -l "$folder" | grep -i backup || echo "WARNING: no mark that keeps it out of backups"
cp "$work/laptop.json" "$folder/laptop.json"
memory() { jq -e "$1" "$folder/laptop.json" > /dev/null; }

start
wait_for 30 "the app heard the laptop" memory '.confirmed and .state.computer == "Notebook de teste"'
sleep 4
xcrun simctl io "$phone" screenshot shots/2-home.png

touch "$work/laptop.json.alert"
wait_for 20 "the alert arrived" memory '.history[-1].kind == "on_battery"'
sleep 2
xcrun simctl io "$phone" screenshot shots/3-alert.png

xcrun simctl launch "$phone" com.apple.mobilesafari
sleep 15
asked=$(grep -c "asked Status" "$work/laptop.log" || true)
before=$(jq .state_at "$folder/laptop.json")
start
wait_for 20 "back on screen, the app asked again" eval '[ "$(grep -c "asked Status" "$work/laptop.log")" -gt '"$asked"' ]'
wait_for 20 "and got the answer" memory ".state_at > $before"
memory '[.history[].kind] | index("lost") == null' && echo "ok: no false loss of contact"
sleep 2
xcrun simctl io "$phone" screenshot shots/4-back.png
xcrun simctl ui "$phone" appearance dark
sleep 2
xcrun simctl io "$phone" screenshot shots/5-dark.png
