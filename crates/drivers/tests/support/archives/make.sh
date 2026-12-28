#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
name="ig-test-archives-$$"
trap 'docker rm --force --volumes "$name" > /dev/null 2>&1 || true' EXIT
trap 'exit 130' INT TERM

make_archives() {
  local tag="$1" source="$2"
  shift 2
  docker run --detach --name "$name" --env POSTGRES_HOST_AUTH_METHOD=trust --network none --memory 1g \
    "postgres:$tag" > /dev/null
  for _ in {1..120}; do
    if docker logs "$name" 2>&1 | grep --quiet 'init process complete' \
      && docker exec "$name" pg_isready --quiet; then break; fi
    sleep 0.5
  done
  docker exec --interactive "$name" psql --quiet --username postgres --set ON_ERROR_STOP=1 \
    --command "CREATE DATABASE \"Cửa hàng\" ${database_options:-}" > /dev/null
  docker exec --interactive "$name" psql --quiet --username postgres --set ON_ERROR_STOP=1 \
    "Cửa hàng" < "$source" > /dev/null
  local option
  for option in "$@"; do
    docker exec "$name" sh -c "pg_dump --username postgres --format custom ${option#*=} 'Cửa hàng'" \
      > "${tag%%-*}-${option%%=*}.dump"
  done
  docker rm --force --volumes "$name" > /dev/null
}

make_archives 9.6.7-alpine old-source.sql gzip=
make_archives 10.2-alpine old-source.sql none=-Z0
make_archives 11-alpine old-source.sql gzip=
make_archives 12-alpine source.sql gzip= none=-Z0
make_archives 14-alpine source.sql gzip=-Z9 inserts=--inserts
make_archives 16-alpine source.sql gzip= lz4=-Zlz4 zstd=-Zzstd
make_archives 17-alpine source.sql gzip= lz4=-Zlz4 zstd=-Zzstd:22
make_archives 18-alpine source.sql none=-Z0 lz4=-Zlz4 zstd=-Zzstd:long statistics=--statistics
database_options="TEMPLATE template0 ENCODING 'LATIN1' LC_COLLATE 'C' LC_CTYPE 'C'" \
  make_archives 17-alpine latin1-source.sql latin1=
