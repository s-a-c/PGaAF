#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -lt 1 ] || [ "$#" -gt 2 ]; then
    echo "usage: $0 <job_id> [owner/repo]" >&2
    exit 2
fi

JOB_ID="$1"
REPO="${2:-$(gh repo view --json nameWithOwner -q .nameWithOwner)}"

if grep -q -- --allow-escape-sequences <<< "$(gh api --help 2>&1 || true)"; then
    gh api --allow-escape-sequences "repos/${REPO}/actions/jobs/${JOB_ID}/logs"
else
    gh api "repos/${REPO}/actions/jobs/${JOB_ID}/logs"
fi | sed -E $'s/\x1b\\[[0-9;]*[[:alpha:]]//g'
