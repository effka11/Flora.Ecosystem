#!/bin/bash
set -euo pipefail
umask 077
ENV=/etc/flora-ecosystem/flora-api.env
TOKEN=$(openssl rand -hex 32)
NEW=$(mktemp "${ENV}.XXXXXX")
trap 'rm -f "$NEW"' EXIT
grep -v '^Flora__AdminBroadcastToken=' "$ENV" \
  | grep -v '^n#$' \
  | grep -v 'App-update broadcast' \
  > "$NEW"
printf 'Flora__AdminBroadcastToken=%s\n' "$TOKEN" >> "$NEW"
mv "$NEW" "$ENV"
trap - EXIT
chmod 600 "$ENV"
printf '%s' "$TOKEN" >/root/flora-broadcast-token-once.txt
chmod 600 /root/flora-broadcast-token-once.txt
# Phase 0+: token consumed by .NET upstream; restart both units if present.
systemctl restart flora-api-dotnet 2>/dev/null || systemctl restart flora-api
systemctl try-restart flora-api 2>/dev/null || true
sleep 3
/tmp/probe_broadcast_api.sh
