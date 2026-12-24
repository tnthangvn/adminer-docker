#!/usr/bin/env bash
set -euo pipefail

image="${MYSQL_IMAGE:-mysql:8.4}"
name="ig-test-mysql-$$"
MYSQL_ROOT_PASSWORD="$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')"
export MYSQL_ROOT_PASSWORD

options=(--skip-log-bin --innodb-buffer-pool-size=64M --secure-file-priv=)
if [[ "$image" == *mariadb* ]]; then
  client=mariadb
  probe=(--skip-ssl)
  options+=(--innodb-log-file-size=32M)
  [[ "${MYSQL_TLS:-on}" == on ]] || options+=(--skip-ssl)
else
  client=mysql
  probe=(--get-server-public-key)
  options+=(--innodb-redo-log-capacity=32M)
  [[ "${MYSQL_TLS:-on}" == on ]] || options+=(--tls-version=)
fi

[[ -z "${MYSQL_SQL_MODE:-}" ]] || options+=(--sql-mode="$MYSQL_SQL_MODE")

trap 'docker rm --force --volumes "$name" > /dev/null 2>&1 || true' EXIT
trap 'exit 130' INT TERM

docker run --detach --name "$name" --env MYSQL_ROOT_PASSWORD \
  --tmpfs /var/lib/mysql:size=1g --memory 2g \
  --publish 127.0.0.1::3306 "$image" "${options[@]}" > /dev/null

for _ in {1..180}; do
  if MYSQL_PWD="$MYSQL_ROOT_PASSWORD" docker exec --env MYSQL_PWD "$name" \
    "$client" "${probe[@]}" --host 127.0.0.1 --user root --execute 'DO 1' > /dev/null 2>&1; then ready=1; break; fi
  sleep 0.5
done
if [[ -z "${ready:-}" ]]; then
  docker logs "$name" >&2
  exit 1
fi

TEST_MYSQL_ADDRESS="$(docker port "$name" 3306/tcp | head -n 1)"
export TEST_MYSQL_ADDRESS TEST_MYSQL_PASSWORD="$MYSQL_ROOT_PASSWORD"
export TEST_MYSQL_CONTAINER="$name" TEST_MYSQL_CLIENT="$client" TEST_MYSQL_TLS="${MYSQL_TLS:-on}"
"$@"
