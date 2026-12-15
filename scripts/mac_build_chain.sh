#!/usr/bin/env bash
# Build Mac bergantian antara mesin GitHub dan MacBook sendiri (runner self-hosted).
# Tiap percobaan menjalankan workflow "Build Mac" (mac-build.yml). Kalau dalam batas
# waktunya build belum diambil mesin, run itu dibatalkan dan percobaan berikutnya dimulai.
# Kalau build sudah mulai lalu gagal, percobaan berikutnya juga dimulai.
# Pemakaian: mac_build_chain.sh <tag> <commit>   (butuh GH_TOKEN dengan izin actions: write)
set -uo pipefail

TAG="$1"
REF="$2"
REPO="${GITHUB_REPOSITORY:?}"
DISPATCH_REF="${GITHUB_REF_NAME:-main}"
GITHUB_MAC='"macos-latest"'
MACBOOK='["self-hosted","macOS","ARM64"]'

# nama | label mesin | batas tunggu sampai mulai (detik)
ATTEMPTS=(
  "GitHub|$GITHUB_MAC|30"
  "MacBook|$MACBOOK|30"
  "GitHub|$GITHUB_MAC|60"
  "MacBook|$MACBOOK|60"
  "GitHub|$GITHUB_MAC|300"
  "MacBook|$MACBOOK|300"
)

api() { gh api "$@"; }

find_run() { # $1 = penanda percobaan
  api "repos/$REPO/actions/workflows/mac-build.yml/runs?event=workflow_dispatch&per_page=30" \
    --jq ".workflow_runs[] | select(.display_title | endswith(\" $1\")) | .id" | head -1
}

# mulai = job sudah diambil mesin (sedang jalan, atau sudah selesai berhasil/gagal)
job_started() { # $1 = run id
  api "repos/$REPO/actions/runs/$1/jobs" \
    --jq '[.jobs[] | select(.status == "in_progress" or (.status == "completed" and (.conclusion == "success" or .conclusion == "failure")))] | length'
}

run_state() { # $1 = run id -> "status conclusion"
  api "repos/$REPO/actions/runs/$1" --jq '.status + " " + (.conclusion // "")'
}

cancel_and_wait() { # $1 = run id
  api -X POST "repos/$REPO/actions/runs/$1/cancel" >/dev/null 2>&1 || true
  for _ in $(seq 1 60); do
    [ "$(run_state "$1" | cut -d' ' -f1)" = completed ] && return
    sleep 5
  done
}

n=0
for a in "${ATTEMPTS[@]}"; do
  n=$((n + 1))
  IFS='|' read -r NAME RUNNER LIMIT <<<"$a"
  # Pakai nomor percobaan run juga, supaya "Re-run" tidak tertukar dengan run lama.
  MARK="#${GITHUB_RUN_ID:-0}-${GITHUB_RUN_ATTEMPT:-1}-$n"
  echo "::group::Percobaan $n: $NAME (batas tunggu ${LIMIT} detik)"
  START=$(date +%s)
  if ! api -X POST "repos/$REPO/actions/workflows/mac-build.yml/dispatches" \
      -f ref="$DISPATCH_REF" -f "inputs[tag]=$TAG" -f "inputs[ref]=$REF" \
      -f "inputs[runner]=$RUNNER" -f "inputs[attempt]=$MARK" >/dev/null; then
    echo "Gagal memulai percobaan $n"; echo "::endgroup::"; continue
  fi

  RUN=""; STARTED=0
  while :; do
    NOW=$(date +%s)
    [ -z "$RUN" ] && RUN=$(find_run "$MARK")
    if [ -n "$RUN" ] && [ "$(job_started "$RUN")" -gt 0 ]; then STARTED=1; break; fi
    if [ -n "$RUN" ] && [ "$(run_state "$RUN" | cut -d' ' -f1)" = completed ]; then break; fi
    if [ $((NOW - START)) -ge "$LIMIT" ]; then
      # beri sedikit waktu untuk menemukan run yang baru dibuat supaya bisa dibatalkan
      if [ -z "$RUN" ] && [ $((NOW - START)) -lt $((LIMIT + 60)) ]; then sleep 3; continue; fi
      break
    fi
    sleep 3
  done

  if [ "$STARTED" = 0 ]; then
    echo "$NAME tidak mulai dalam ${LIMIT} detik, dibatalkan"
    [ -n "$RUN" ] && cancel_and_wait "$RUN"
    echo "::endgroup::"; continue
  fi

  echo "$NAME mulai membangun (run $RUN), menunggu selesai"
  while [ "$(run_state "$RUN" | cut -d' ' -f1)" != completed ]; do sleep 20; done
  RESULT=$(run_state "$RUN" | cut -d' ' -f2)
  echo "Hasil: $RESULT"
  echo "::endgroup::"
  if [ "$RESULT" = success ]; then
    echo "Build Mac berhasil di $NAME (percobaan $n)"
    exit 0
  fi
done

echo "::error::Build Mac gagal di semua percobaan"
exit 1
