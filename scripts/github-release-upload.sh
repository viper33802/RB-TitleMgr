#!/usr/bin/env bash
# Copy a build's files to the GitHub release for a tag. The release takes its
# title, notes and pre-release flag from the Gitea release, so run this after
# gitea-release-upload.sh. Both build jobs in release.yml use it in parallel.
#
# The tag reaches GitHub through the Gitea push mirror, so this waits for it.
# Re-running replaces files of the same name.
#
# Env: TOKEN, API, TAG (as for gitea-release-upload.sh), GH_REPO (owner/repo),
#      GH_TOKEN (GitHub token with Contents read/write; unset: skip).
# Usage: scripts/github-release-upload.sh FILE...
set -euo pipefail

if [ -z "${GH_TOKEN:-}" ]; then
  echo "::warning::GH_RELEASE_TOKEN secret is not set; nothing copied to GitHub"
  exit 0
fi

GH_API="${GH_API:-https://api.github.com}/repos/$GH_REPO"
GH_UPLOADS="${GH_UPLOADS:-https://uploads.github.com}/repos/$GH_REPO"
auth=(-H "Authorization: Bearer $GH_TOKEN" -H "Accept: application/vnd.github+json")

# 30 minutes by default
tries=${TAG_TRIES:-60}
until curl -fsS "${auth[@]}" "$GH_API/git/ref/tags/$TAG" > /dev/null 2>&1; do
  tries=$((tries - 1))
  if [ "$tries" -le 0 ]; then
    echo "error: tag $TAG is not on GitHub; synchronize the push mirror, then re-run this job" >&2
    exit 1
  fi
  echo "waiting for the mirror to bring $TAG to GitHub..."
  sleep "${TAG_WAIT:-30}"
done

release_id() { curl -fsS "${auth[@]}" "$GH_API/releases/tags/$TAG" 2>/dev/null | jq -r '.id // empty'; }

id=$(release_id || true)
if [ -z "$id" ]; then
  id=$(curl -fsS -H "Authorization: token $TOKEN" "$API/releases/tags/$TAG" |
    jq '{tag_name, name, body, prerelease}' |
    curl -fsS "${auth[@]}" -d @- "$GH_API/releases" |
    jq -r '.id // empty' || true)
  # the other job may have created it first
  [ -n "$id" ] || id=$(release_id || true)
fi
[ -n "$id" ] || { echo "error: could not create the GitHub release for $TAG" >&2; exit 1; }

for f in "$@"; do
  name=$(basename "$f")
  old=$(curl -fsS "${auth[@]}" "$GH_API/releases/$id/assets?per_page=100" |
    jq -r --arg n "$name" '.[] | select(.name == $n) | .id')
  [ -z "$old" ] || curl -fsS "${auth[@]}" -X DELETE "$GH_API/releases/assets/$old"
  curl -fsS "${auth[@]}" -H "Content-Type: application/octet-stream" \
    --data-binary "@$f" "$GH_UPLOADS/releases/$id/assets?name=$name" > /dev/null
  echo "copied $name to GitHub"
done
