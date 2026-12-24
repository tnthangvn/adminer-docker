#!/usr/bin/env bash
set -euo pipefail

name="${TEST_NAME:-ig-test-redis}-$$"
certificate="$(mktemp -d)"
TEST_REDIS_PASSWORD="$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')"
export TEST_REDIS_PASSWORD

cleanup() {
  docker rm --force --volumes "$name" > /dev/null 2>&1 || true
  rm -rf "$certificate"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=ig-test \
  -keyout "$certificate/server.pem" -out "$certificate/server.crt" 2> /dev/null

server="$(cat <<'SERVER'
  common="--save \"\" --appendonly no --daemonize no --protected-mode no"
  server="$(command -v valkey-server || command -v redis-server)"
  eval "$server $common --port 6379 --enable-debug-command yes \
    --tls-port 6380 --tls-auth-clients no \
    --tls-cert-file /tls/server.crt --tls-key-file /tls/server.pem &"
  eval "$server $common --port 6382 --cluster-enabled yes &"
  eval "exec $server $common --port 6381 --requirepass $TEST_REDIS_PASSWORD \
    --user limited on \">$TEST_REDIS_PASSWORD\" \"~app:*\" \"&*\" +@all -@dangerous -select"
SERVER
)"

for image in ${REDIS_IMAGES:-redis:7-alpine valkey/valkey:8-alpine}; do
  docker run --detach --name "$name" --env TEST_REDIS_PASSWORD \
    --volume "$certificate:/tls:ro" --tmpfs /data --memory 1g --entrypoint sh \
    --publish 127.0.0.1::6379 --publish 127.0.0.1::6380 --publish 127.0.0.1::6381 \
    --publish 127.0.0.1::6382 "$image" -c "$server" > /dev/null
  ready=
  for _ in {1..60}; do
    if docker exec "$name" sh -c 'nc -z 127.0.0.1 6380 && nc -z 127.0.0.1 6381 &&
      { redis-cli -p 6382 cluster info | grep -q cluster_state:ok ||
        { redis-cli -p 6382 cluster addslotsrange 0 16383; false; }; }' > /dev/null 2>&1; then
      ready=1
      break
    fi
    sleep 0.5
  done
  if [[ -z "$ready" ]]; then
    docker logs "$name" >&2
    exit 1
  fi
  address() { docker port "$name" "$1/tcp" | head -n 1; }
  TEST_REDIS="$(address 6379)" TEST_REDIS_TLS="rediss://$(address 6380)" \
    TEST_REDIS_LOCKED="$(address 6381)" TEST_REDIS_CLUSTER="$(address 6382)" "$@"
  docker rm --force --volumes "$name" > /dev/null
done
