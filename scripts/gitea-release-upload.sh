#!/usr/bin/env bash
# Attach files to the Gitea release for a tag, creating the release (as a
# pre-release) if it does not exist yet. Used by every job in
# .gitea/workflows/release.yml; the jobs run in parallel, so a failed create
# (the other job won) falls back to reading the release again.
#
# Env: TOKEN (job token), API (<server>/api/v1/repos/<owner>/<repo>), TAG.
# Usage: scripts/gitea-release-upload.sh FILE...
set -euo pipefail

auth=(-H "Authorization: token $TOKEN")

release_id() { curl -fsS "${auth[@]}" "$API/releases/tags/$TAG" 2>/dev/null | jq -r '.id // empty'; }

id=$(release_id || true)
if [ -z "$id" ]; then
  id=$(jq -n --arg t "$TAG" '{tag_name: $t, name: $t, prerelease: true}' |
    curl -fsS "${auth[@]}" -H "Content-Type: application/json" -d @- "$API/releases" 2>/dev/null |
    jq -r '.id // empty' || true)
  [ -n "$id" ] || id=$(release_id)
fi
[ -n "$id" ] || { echo "error: no release for $TAG" >&2; exit 1; }

for f in "$@"; do
  name=$(basename "$f")
  curl -fsS "${auth[@]}" -F "attachment=@$f" "$API/releases/$id/assets?name=$name" > /dev/null
  echo "attached $name"
done
