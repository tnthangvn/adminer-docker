#!/usr/bin/env bash
set -euo pipefail

name="${TEST_NAME:-ig-test-tunnel}-$$"
image="${name,,}"
random() { od -An -N16 -tx1 /dev/urandom | tr -d ' \n'; }
TEST_SSH_DIR="$(mktemp -d)"
TEST_SSH_PASSWORD="$(random)"
TEST_SSH_PASSPHRASE="$(random)"
POSTGRES_PASSWORD="$(random)"
REDIS_PASSWORD="$(random)"
export TEST_SSH_DIR TEST_SSH_PASSWORD TEST_SSH_PASSPHRASE POSTGRES_PASSWORD REDIS_PASSWORD
export TEST_SSH_CONTAINER="$name-bastion"
export SSH_AUTH_SOCK="$TEST_SSH_DIR/agent.sock"

cleanup() {
  docker rm --force --volumes "$name-bastion" "$name-inner" "$name-db" "$name-cache" > /dev/null 2>&1 || true
  docker network rm "$name" > /dev/null 2>&1 || true
  docker image rm --force "$image" > /dev/null 2>&1 || true
  [[ -z "${SSH_AGENT_PID:-}" ]] || kill "$SSH_AGENT_PID" || true
  rm -rf "$TEST_SSH_DIR"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

key() { ssh-keygen -q -a 1 -C test -f "$TEST_SSH_DIR/$1" "${@:2}"; }
key ed25519 -t ed25519 -N ""
key ecdsa -t ecdsa -N ""
key rsa -t rsa -N ""
key agent -t rsa -N ""
key stranger -t ed25519 -N ""
key locked -t ed25519 -N "$TEST_SSH_PASSPHRASE"
key locked-ecdsa -t ecdsa -N "$TEST_SSH_PASSPHRASE"
key locked-pem -t rsa -m PEM -N "$TEST_SSH_PASSPHRASE"
key locked-pkcs8 -t rsa -m PKCS8 -N "$TEST_SSH_PASSPHRASE"
eval "$(ssh-agent -s -a "$SSH_AUTH_SOCK")" > /dev/null
ssh-add -q "$TEST_SSH_DIR/agent"
rm "$TEST_SSH_DIR/agent"
AUTHORIZED_KEYS="$(cat "$TEST_SSH_DIR"/{ed25519,ecdsa,rsa,agent,locked,locked-ecdsa,locked-pem,locked-pkcs8}.pub)"
export AUTHORIZED_KEYS

docker build --quiet --tag "$image" - > /dev/null <<'IMAGE'
FROM alpine:3.23
RUN apk add --no-cache openssh-server-pam openssh-keygen \
  && adduser -D app && adduser -D cut && adduser -D snip
CMD ["sh", "-c", "ssh-keygen -A > /dev/null \
  && echo \"$AUTHORIZED_KEYS\" > /etc/ssh/authorized_keys \
  && printf 'app:%s\\ncut:%s\\nsnip:%s\\n' \"$PASSWORD\" \"$PASSWORD\" \"$PASSWORD\" | chpasswd 2> /dev/null \
  && exec $(command -v sshd.pam || command -v sshd) -D -e -f /dev/null \
    -o AuthorizedKeysFile=/etc/ssh/authorized_keys -o AllowTcpForwarding=yes \
    -o PermitRootLogin=no -o UsePAM=yes -o MaxStartups=100 -o PerSourcePenalties=no $SSHD_OPTIONS"]
IMAGE

docker network create "$name" > /dev/null
docker run --detach --name "$name-db" --network "$name" --network-alias db \
  --env POSTGRES_PASSWORD --env PGDATA=/pgdata --tmpfs /pgdata \
  "${POSTGRES_IMAGE:-postgres:17-alpine}" > /dev/null
docker run --detach --name "$name-cache" --network "$name" --network-alias cache \
  --env REDIS_PASSWORD --tmpfs /data "${REDIS_IMAGE:-redis:7-alpine}" \
  sh -c "exec redis-server --save '' --requirepass \"\$REDIS_PASSWORD\"" > /dev/null
PASSWORD="$TEST_SSH_PASSWORD" docker run --detach --name "$name-bastion" --network "$name" \
  --env PASSWORD --env AUTHORIZED_KEYS --publish 127.0.0.1::22 \
  --env "SSHD_OPTIONS=-o PasswordAuthentication=yes -o KbdInteractiveAuthentication=no" \
  "$image" > /dev/null
PASSWORD="$TEST_SSH_PASSWORD" docker run --detach --name "$name-inner" --network "$name" \
  --network-alias inner --env PASSWORD --env AUTHORIZED_KEYS \
  --env "SSHD_OPTIONS=-o PasswordAuthentication=no -o KbdInteractiveAuthentication=yes" \
  "$image" > /dev/null

ready() {
  docker exec "$name-db" pg_isready --quiet --host 127.0.0.1 \
    && docker exec "$name-cache" nc -z 127.0.0.1 6379 \
    && docker exec "$name-bastion" nc -z 127.0.0.1 22 \
    && docker exec "$name-inner" nc -z 127.0.0.1 22
}
for _ in {1..60}; do
  if ready 2> /dev/null; then up=1; break; fi
  sleep 0.5
done
if [[ -z "${up:-}" ]]; then
  for part in db cache bastion inner; do docker logs "$name-$part" >&2; done
  exit 1
fi

address="$(docker port "$name-bastion" 22/tcp | head -n 1)"
export TEST_SSH_PORT="${address##*:}"
"$@"
