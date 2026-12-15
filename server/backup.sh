#!/bin/sh
# Backups of toolkit-server's database. Runs in the compose file's `backup`
# service, which uses the same Postgres image as the database, so pg_dump is
# always the right version for it.
#
#   sh /scripts/backup.sh schedule        what the service runs: backs up when one is due
#   sh /scripts/backup.sh now             backs up right away
#   sh /scripts/backup.sh list            lists the backups
#   sh /scripts/backup.sh restore FILE    puts a backup back (stop the server first)
#
# Each backup is one file, toolkit-YYYY-MM-DD-HHMMSS.dump, in pg_dump's own
# compressed format. Settings come from the environment:
#   PGHOST, PGUSER, PGPASSWORD, PGDATABASE   the database
#   BACKUP_EVERY_HOURS   how old the newest backup may get before another is made (24)
#   BACKUP_KEEP_DAYS     backups older than this are deleted; 0 keeps them all (30)

set -eu

DIR=/backups
EVERY_HOURS=${BACKUP_EVERY_HOURS:-24}
KEEP_DAYS=${BACKUP_KEEP_DAYS:-30}
COMPOSE="docker compose -f server/docker-compose.yml"

log() { echo "$(date -u '+%Y-%m-%d %H:%M:%S UTC') $*"; }

newest() { ls -1t "$DIR"/toolkit-*.dump 2>/dev/null | head -n 1 || true; }

back_up() {
  mkdir -p "$DIR"
  name="toolkit-$(date -u '+%Y-%m-%d-%H%M%S').dump"
  # Written under another name first, so a half-written file is never taken for a backup.
  partial="$DIR/.$name.partial"
  if pg_dump --format=custom --compress=6 --no-owner --file="$partial"; then
    mv "$partial" "$DIR/$name"
    log "Backed up to $name ($(du -h "$DIR/$name" | cut -f1))."
    prune
  else
    rm -f "$partial"
    log "The backup didn't work. pg_dump's message is above."
    return 1
  fi
}

# Deletes backups older than KEEP_DAYS, but never the newest one, so a run of
# failed backups can't leave none at all.
prune() {
  [ "$KEEP_DAYS" -gt 0 ] || return 0
  keep=$(newest)
  find "$DIR" -maxdepth 1 -name 'toolkit-*.dump' -mtime +"$KEEP_DAYS" | while read -r old; do
    [ "$old" = "$keep" ] && continue
    rm -f "$old"
    log "Deleted $(basename "$old"), which was more than $KEEP_DAYS days old."
  done
}

# A backup is due when there's none yet, or the newest is EVERY_HOURS old.
# Checking the age (rather than a time of day) means a computer that was
# switched off at the usual time still gets its backup when it's back on.
due() {
  last=$(newest)
  [ -z "$last" ] && return 0
  age=$(( $(date +%s) - $(stat -c %Y "$last") ))
  [ "$age" -ge $(( EVERY_HOURS * 3600 )) ]
}

schedule() {
  # Stop straight away when Docker asks, instead of after its 10-second wait.
  trap 'log "Stopping."; exit 0' TERM INT
  if [ "$KEEP_DAYS" -gt 0 ]; then kept="kept for $KEEP_DAYS days"; else kept="all kept"; fi
  log "Backing up the database every $EVERY_HOURS hours ($kept). Checking once an hour."
  # Remove what a backup cut off by a crash or a stop left behind.
  rm -f "$DIR"/.toolkit-*.partial
  while :; do
    if due; then back_up || true; fi
    sleep 3600 &
    wait $!
  done
}

list() {
  if [ -z "$(newest)" ]; then
    echo "No backups yet in the backups folder."
  else
    ls -1lht "$DIR"/toolkit-*.dump | awk '{ print $5 "\t" $NF }' | sed "s|$DIR/||"
  fi
}

restore() {
  file=${1:-}
  if [ -z "$file" ]; then
    echo "Name the backup to put back, such as: restore toolkit-2026-12-15-030000.dump"
    list
    exit 2
  fi
  case "$file" in
    /*) ;;
    *) file="$DIR/$file" ;;
  esac
  if [ ! -f "$file" ]; then
    echo "There's no backup called $(basename "$file"). These are the backups:"
    list
    exit 1
  fi

  # The server writes to the database, and a restore under its feet would mix old and new.
  others=$(psql -tAc "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND pid <> pg_backend_pid()")
  if [ "$others" != "0" ]; then
    echo "The server is still using the database. Stop it first, then try again:"
    echo "  $COMPOSE stop server"
    exit 1
  fi

  # So that the restore can be undone.
  log "Backing up the database as it is now, before putting the old one back."
  back_up

  log "Putting back $(basename "$file")."
  pg_restore --clean --if-exists --no-owner --single-transaction --exit-on-error --dbname="$PGDATABASE" "$file"
  log "Done. Start the server again with: $COMPOSE start server"
}

case "${1:-}" in
  schedule) schedule ;;
  now) back_up ;;
  list) list ;;
  restore) shift; restore "${1:-}" ;;
  *)
    echo "Use one of: schedule, now, list, restore FILE"
    exit 2
    ;;
esac
