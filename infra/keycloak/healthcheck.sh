#!/bin/bash
set -euo pipefail

# The local Keycloak image does not include curl or wget. Bash provides /dev/tcp.
exec 3<>/dev/tcp/127.0.0.1/9000
printf 'GET /health/ready HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n' >&3
grep -q '200 OK' <&3
