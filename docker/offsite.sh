#!/bin/sh
# Copies what an installation of docker/compose.yaml needs to come back somewhere else,
# with rclone (the service offsite): the files of fvoci's bucket, and the folders that
# backup.sh makes. Nothing that is there is ever removed or replaced. compose.yaml's
# header says more.
#
#   docker/offsite.sh [-p project] [-f compose.yaml]... [--env-file .env]
#                     [--profile name]... [--config rclone.conf] <what>
#
#   files                       fvoci's bucket into offsite:files, adding what it lacks
#   backup <folder> [--with-env]
#                               a folder backup.sh made into offsite:backups/<its name>,
#                               all but its env; --with-env: that too, through the crypt
#                               remote offsite-env
#   fetch <name> [--dir folder] offsite:backups/<name> back into a folder of --dir, as
#                               backup.sh makes them, for restore.sh
#   restore-files               offsite:files into fvoci's bucket, adding what it lacks
#
# The config (--config, else FVOCI_OFFSITE_CONFIG, else ~/.config/fvoci/offsite.conf;
# offsite.conf.example beside this file) is rclone's, and names the remotes `source`
# (the store of fvoci's bucket), `offsite` (where the copies go) and `offsite-env`. It
# holds their keys: only its owner may read it, and it is handed to rclone on a pipe.
# rclone says how many objects it copied, not which.
set -eu
script=offsite
here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
# shellcheck source=docker/ops.sh
. "$here/ops.sh"

config=${FVOCI_OFFSITE_CONFIG:-${HOME:-.}/.config/fvoci/offsite.conf}
what=""
argument=""
with_env=no
while [ $# -gt 0 ]; do
    shared_option "$@"
    if [ "$shift_by" -gt 0 ]; then
        shift "$shift_by"
        continue
    fi
    case $1 in
    --config)
        config=${2:?$1 needs a value}
        shift 2
        ;;
    --with-env)
        with_env=yes
        shift
        ;;
    -*) fail "unknown option $1" ;;
    *)
        if [ -z "$what" ]; then
            what=$1
        elif [ -z "$argument" ]; then
            argument=$1
        else
            fail "one $what, not two"
        fi
        shift
        ;;
    esac
done
case $what in
files | restore-files) [ -z "$argument" ] || fail "$what takes no folder" ;;
backup) [ -n "$argument" ] || fail "which backup folder? (one that backup.sh made)" ;;
fetch) [ -n "$argument" ] || fail "which backup? (its name, as offsite:backups lists it)" ;;
'') fail "what to copy? files, backup <folder>, fetch <name> or restore-files" ;;
*) fail "$what is none of files, backup, fetch and restore-files" ;;
esac
[ "$with_env" = no ] || [ "$what" = backup ] || fail "--with-env is for backup"
check_shared_options
check_offsite_config "$config"

started=$(now_ms)
# Each run is handed the config, then the line that ends it (made anew, so that no line
# of the config is it), then what is on this function's standard input.
run_rclone() {
    end="end of the config $(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')"
    {
        cat -- "$config"
        printf '\n%s\n' "$end"
        cat
    } | compose run --rm --no-deps -T offsite "$end" --s3-no-check-bucket "$@"
}

# Lists, uploads and downloads say only what fails; a copy says, at its end and each
# hour, how many objects it checked and copied (--stats=1h --stats-log-level=NOTICE).
quiet=--log-level=ERROR

# The remotes the config must name for what is asked.
needs_remote() {
    for remote; do
        has_remote "$config" "$remote" ||
            fail "$config names no remote [$remote] (offsite.conf.example says what it is)"
    done
}

# The remote of the env, which must be rclone's crypt: of any other type (an alias, a
# bucket) it would take the env, which holds every secret, as it is.
needs_crypt_env() {
    needs_remote offsite-env
    [ "$(remote_type "$config" offsite-env)" = crypt ] ||
        fail "$config's remote [offsite-env] is not of type crypt: the env, which holds every secret, would leave as it is (offsite.conf.example says what it is)"
}

# The bucket fvoci's files are in, and the prefix of their keys in it, as rclone's path.
fvoci_bucket() {
    [ "$storage" = s3 ] ||
        fail "fvoci keeps its files in its volume, and each backup has them (files.tar): offsite.sh backup copies them"
    bucket=$(fvoci_setting FVOCI_FILE_STORAGE_S3_BUCKET)
    prefix=$(fvoci_setting FVOCI_FILE_STORAGE_S3_KEY_PREFIX)
    case $bucket in
    '' | *[!a-z0-9.-]*) fail "FVOCI_FILE_STORAGE_S3_BUCKET is not a bucket's name" ;;
    esac
    case $prefix in
    *[!A-Za-z0-9/._-]*) fail "FVOCI_FILE_STORAGE_S3_KEY_PREFIX holds what this script does not pass on" ;;
    esac
    prefix=$(printf '%s' "$prefix" | sed 's|^/*||; s|/*$||')
    printf '%s\n' "$bucket${prefix:+/$prefix}"
}

# What may be in a backup's folder besides env, and so in offsite:backups: a name that
# is none of them is neither copied there nor back.
backup_file() {
    case $1 in
    db.dump | made | files.tar) ;;
    compose-[0-9]*-*) case $1 in *[!A-Za-z0-9._-]*) return 1 ;; esac ;;
    *) return 1 ;;
    esac
}

# A backup's name as backup.sh makes it (<project>-<UTC time>), which is also a path of
# rclone's.
check_name() {
    case $1 in
    [a-z0-9]*-[0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9]T[0-9][0-9][0-9][0-9][0-9][0-9]Z)
        case $1 in *[!a-z0-9_TZ-]*) ;; *) return 0 ;; esac
        ;;
    esac
    fail "\"$1\" is not the name of a backup that backup.sh made (<project>-<UTC time>)"
}

storage=$(file_storage)
case $what in
files)
    needs_remote source offsite
    from=$(fvoci_bucket)
    # copy: nothing at offsite:files is removed. --immutable: an object there is never
    # replaced, and one that differs from the bucket's is said (fvoci writes each key
    # once). The readiness check's object comes and goes every few seconds.
    run_rclone copy --stats=1h --stats-log-level=NOTICE --immutable --exclude .fvoci-ready "source:$from" offsite:files </dev/null ||
        fail "the files were not all copied (rclone said why above); what was copied stays"
    say "copied into offsite:files what it lacked of the bucket $from, removing and replacing nothing, in $(seconds $(($(now_ms) - started)))"
    ;;
restore-files)
    needs_remote source offsite
    to=$(fvoci_bucket)
    run_rclone copy --stats=1h --stats-log-level=NOTICE --ignore-existing --exclude .fvoci-ready offsite:files "source:$to" </dev/null ||
        fail "the files were not all copied back (rclone said why above)"
    say "copied into the bucket $to what it lacked of offsite:files, replacing nothing, in $(seconds $(($(now_ms) - started))); compare the files with the records: POST /api/v1/admin/files/reconcile on the admin socket"
    ;;
backup)
    needs_remote offsite
    [ "$with_env" = no ] || needs_crypt_env
    folder=${argument%/}
    [ -f "$folder/db.dump" ] && [ -f "$folder/made" ] ||
        fail "$folder has no db.dump or no made: not a folder backup.sh made"
    name=$(basename -- "$folder")
    check_name "$name"
    [ "$with_env" = no ] || [ -f "$folder/env" ] || fail "$folder has no env to copy"
    # rclone ends with 3 when the folder is not there; a backup is never copied twice.
    status=0
    there=$(run_rclone lsf "$quiet" "offsite:backups/$name" </dev/null) || status=$?
    case $status in
    0 | 3) ;;
    *) fail "rclone cannot list offsite:backups (it said why above): nothing was copied" ;;
    esac
    if printf '%s\n' "$there" | grep -qx made; then
        fail "offsite:backups/$name is there already: nothing was copied"
    elif [ -n "$there" ]; then
        fail "offsite:backups/$name is a copy that ended halfway (it has no made): remove it from the store (and offsite-env:$name, if it is there), then copy again; nothing was copied"
    fi
    # The env's remote opened before anything is copied: a crypt without its password, or
    # a store it cannot reach, leaves no copy halfway. Its env is never replaced.
    if [ "$with_env" = yes ]; then
        status=0
        envs=$(run_rclone lsf "$quiet" "offsite-env:$name" </dev/null) || status=$?
        case $status in
        0 | 3) ;;
        *) fail "offsite-env does not open (rclone said why above): nothing was copied" ;;
        esac
        ! printf '%s\n' "$envs" | grep -qx env ||
            fail "offsite-env:$name has an env already, of a copy that ended halfway: remove it from the store, then copy again; nothing was copied"
    fi
    copied=0
    for file in "$folder"/*; do
        base=$(basename -- "$file")
        # made last: a folder there without it is one whose copy ended halfway.
        if [ "$base" != made ] && backup_file "$base"; then
            run_rclone rcat "$quiet" "offsite:backups/$name/$base" <"$file" ||
                fail "$base was not copied (rclone said why above): offsite:backups/$name has no made, and is no backup"
            copied=$((copied + 1))
        fi
    done
    if [ "$with_env" = yes ]; then
        run_rclone rcat "$quiet" "offsite-env:$name/env" <"$folder/env" ||
            fail "env was not copied (rclone said why above): offsite:backups/$name has no made, and is no backup"
        env_said="its env encrypted in offsite-env:$name"
    else
        env_said="not its env, which holds every secret: keep the .env apart (FVOCI_SECRET_KEY above all), or give --with-env (backup.sh: --offsite-env)"
    fi
    run_rclone rcat "$quiet" "offsite:backups/$name/made" <"$folder/made" ||
        fail "made was not copied (rclone said why above): offsite:backups/$name is no backup"
    copied=$((copied + 1))
    size=$(du -sk -- "$folder" | cut -f1)
    say "copied $folder into offsite:backups/$name ($copied files of a ${size} KiB folder; $env_said) in $(seconds $(($(now_ms) - started)))"
    ;;
fetch)
    needs_remote offsite
    name=$argument
    check_name "$name"
    listed=$(run_rclone lsf "$quiet" "offsite:backups/$name" </dev/null) ||
        fail "offsite:backups/$name cannot be listed (rclone said why above)"
    printf '%s\n' "$listed" | grep -qx made ||
        fail "offsite:backups/$name has no made: it is not there, or its copy ended halfway"
    case $backup_dir in
    /* | ./*) ;;
    *) backup_dir=./$backup_dir ;;
    esac
    umask 077
    [ -d "$backup_dir" ] || { mkdir -p -- "$backup_dir" && chmod 700 -- "$backup_dir"; }
    [ ! -e "$backup_dir/$name" ] || fail "$backup_dir/$name is there already"
    work=$(mktemp -d "$backup_dir/.$name.XXXXXX")
    trap 'rm -rf -- "$work"' EXIT
    trap 'exit 129' HUP
    trap 'exit 130' INT
    trap 'exit 143' TERM
    while IFS= read -r base; do
        if backup_file "$base"; then
            run_rclone cat "$quiet" "offsite:backups/$name/$base" </dev/null >"$work/$base" ||
                fail "offsite:backups/$name/$base was not fetched (rclone said why above)"
        elif [ -n "$base" ]; then
            say "warning: offsite:backups/$name/$base is not a file of a backup: left there"
        fi
    done <<END
$listed
END
    env_said="no env: restore.sh needs the .env it was made with (or --key-not-checked)"
    if has_remote "$config" offsite-env; then
        needs_crypt_env
        status=0
        envs=$(run_rclone lsf "$quiet" "offsite-env:$name" </dev/null) || status=$?
        case $status in
        0 | 3) ;;
        *) fail "rclone cannot list offsite-env:$name (it said why above)" ;;
        esac
        if printf '%s\n' "$envs" | grep -qx env; then
            run_rclone cat "$quiet" "offsite-env:$name/env" </dev/null >"$work/env" ||
                fail "offsite-env:$name/env was not fetched or does not open (rclone said why above)"
            env_said="its env, decrypted"
        fi
    fi
    chmod 600 -- "$work"/*
    chmod 700 -- "$work"
    mv -T -- "$work" "$backup_dir/$name" || fail "$backup_dir/$name is there already"
    trap - EXIT
    say "fetched offsite:backups/$name into $backup_dir/$name ($env_said) in $(seconds $(($(now_ms) - started)))"
    ;;
esac
