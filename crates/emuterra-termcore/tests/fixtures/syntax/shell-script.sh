#!/bin/sh
# Deploy the front end on web-1 and restart it.
set -eu

APP_DIR=/srv/web-1
LOG_FILE=/var/log/web-1.log
MAX_RETRIES=3

if [ ! -d "$APP_DIR" ]; then
    echo "error: $APP_DIR does not exist" >&2
    exit 1
fi

for host in web-1 db-1; do
    if ping -c 1 "$host" >/dev/null 2>&1; then
        echo "ok: $host is up"
    else
        echo "warning: $host is unreachable" >&2
    fi
done

tar -czf /tmp/web-1.tgz -C "$APP_DIR" .
systemctl restart web-1.service
printf 'deploy finished\n'
