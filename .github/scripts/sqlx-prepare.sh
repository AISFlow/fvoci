#!/usr/bin/env bash
# Makes `.sqlx/` anew: what the store's checked reads (`checked_select!`,
# crates/store/src/db/checked.rs) are compiled from where no database is (`SQLX_OFFLINE`,
# .cargo/config.toml), the Docker image's build and every other. With `--check` it
# writes nothing and fails where the committed `.sqlx/` is not what the schema makes.
#
#   sqlx-prepare.sh [--check]
#
# It asks sqlx-cli 0.9.1 (`cargo install sqlx-cli --version 0.9.1 --locked
# --no-default-features --features postgres,rustls`) of the PostgreSQL that
# FVOCI_STORE_TEST_SUPERUSER_CONN_STRING names, as test-services.sh writes it or a
# developer's machine has it for xtask: in a database of its own run,
# `fvoci_sqlx_<process>`, made with the migrations of the store before and dropped after,
# so that two runs on one server take nothing of each other's. `.sqlx/` is made on 18,
# what xtask runs; ci.yml checks it on 17 and 19, which describe the reads alike.
set -euo pipefail

check=()
case ${1-} in
  '') ;;
  --check) check=(--check) ;;
  *)
    echo "usage: $0 [--check]" >&2
    exit 2
    ;;
esac

superuser=${FVOCI_STORE_TEST_SUPERUSER_CONN_STRING:?the address of a PostgreSQL as its superuser, as test-services.sh writes it}
# The address up to its database, and its parameters. The database this run makes and
# drops is named by the path alone: a `dbname` among the parameters would name another.
# The address holds the password, so it is never said.
base=${superuser%%\?*}
parameters=${superuser:${#base}}
if [[ $base != */fvoci || ${parameters,,} == *dbname=* ]]; then
  echo "FVOCI_STORE_TEST_SUPERUSER_CONN_STRING is to name the database fvoci by its path, and no other" >&2
  exit 2
fi
url=${base%/fvoci}/fvoci_sqlx_$$$parameters

cargo sqlx database drop -y --database-url "$url"
cargo sqlx database create --database-url "$url"
trap 'cargo sqlx database drop -y --database-url "$url"' EXIT
cargo sqlx migrate run --source crates/store/schema/postgres --database-url "$url"
cargo sqlx prepare --workspace "${check[@]}" --database-url "$url" -- --locked
