#!/usr/bin/env bash
set -euo pipefail

name="ig-test-postgres-$$"
data=/pgdata
POSTGRES_PASSWORD="$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')"
export POSTGRES_PASSWORD

trap 'docker rm --force --volumes "$name" > /dev/null 2>&1 || true' EXIT
trap 'exit 130' INT TERM

docker run --detach --name "$name" --env POSTGRES_PASSWORD \
  --env "PGDATA=$data" --tmpfs "$data:size=1g" --memory 2g \
  --publish 127.0.0.1::5432 "${POSTGRES_IMAGE:-postgres:17-alpine}" \
  -c temp_file_limit=512MB > /dev/null

for _ in {1..60}; do
  if docker exec "$name" pg_isready --quiet --host 127.0.0.1; then ready=1; break; fi
  sleep 0.5
done
if [[ -z "${ready:-}" ]]; then
  docker logs "$name" >&2
  exit 1
fi

openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=ig-test \
  -keyout /dev/stdout -out /dev/stdout 2> /dev/null \
  | docker exec --interactive --user postgres "$name" sh -c "umask 077; cat > $data/server.pem"
docker exec --user postgres "$name" psql --quiet \
  --command "ALTER SYSTEM SET ssl_cert_file = 'server.pem'" \
  --command "ALTER SYSTEM SET ssl_key_file = 'server.pem'"

address="$(docker port "$name" 5432/tcp | head -n 1)"
export TEST_POSTGRES_CONTAINER="$name"
export TEST_POSTGRES_URL="postgres://postgres:$POSTGRES_PASSWORD@$address/postgres"
"$@"
