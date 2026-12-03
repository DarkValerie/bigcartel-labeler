#!/usr/bin/env bash

set -eu

if [ -z "${BIGCARTEL_SUBDOMAIN:-}" ] || [ -z "${BIGCARTEL_PASSWORD:-}" ]; then
	echo "Error: BIGCARTEL_SUBDOMAIN and BIGCARTEL_PASSWORD are not set, check POSTINSTALL.md."
fi

exec /usr/local/bin/gosu cloudron:cloudron /app/code/bigcartel-labeler
