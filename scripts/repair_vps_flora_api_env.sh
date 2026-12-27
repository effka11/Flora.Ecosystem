#!/bin/bash
set -euo pipefail
umask 077
ENV=/etc/flora-ecosystem/flora-api.env
TOKEN=$(openssl rand -hex 32)
NEW=$(mktemp "${ENV}.XXXXXX")
trap 'rm -f "$NEW"' EXIT
{
  grep '^ConnectionStrings__' "$ENV" | head -1 || true
  grep '^Jwt__' "$ENV" || true
  grep '^Smtp__' "$ENV" || true
  grep '^Push__' "$ENV" || true
  printf 'Flora__AdminBroadcastToken=%s\n' "$TOKEN"
} > "$NEW"
mv "$NEW" "$ENV"
trap - EXIT
chmod 600 "$ENV"
printf '%s' "$TOKEN" >/root/flora-broadcast-token-once.txt
chmod 600 /root/flora-broadcast-token-once.txt
systemctl daemon-reload
systemctl restart flora-api-dotnet 2>/dev/null || systemctl restart flora-api
systemctl try-restart flora-api 2>/dev/null || true
sleep 4
PID=$(pgrep -xo Flora.API)
PROC=$(tr '\0' '\n' </proc/"$PID"/environ | grep -a '^Flora__AdminBroadcastToken=' | cut -d= -f2- || true)
echo "proc_len=${#PROC}"
FILE=$(grep '^Flora__AdminBroadcastToken=' "$ENV" | cut -d= -f2-)
echo "file_len=${#FILE}"
if [ "$FILE" = "$PROC" ]; then echo TOKEN_IN_PROC_OK; else echo TOKEN_IN_PROC_FAIL; fi
/tmp/probe_broadcast_api.sh
