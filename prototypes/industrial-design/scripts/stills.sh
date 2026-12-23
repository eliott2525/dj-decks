#!/bin/sh
# Renders the final stills on GitHub, brings them back as renders/<design>-<view>.webp and removes the temporary branch.
#   sh scripts/stills.sh plate/grey/setup/2000x1125/128 plate/grey/wheel/1600x1200/96 ...
# Only this folder goes into the branch, from the last commit. The code is public while the branch exists.
set -e
cd "$(git rev-parse --show-toplevel)"
folder=prototypes/industrial-design branch=design-check/stills-$(date +%H%M%S)
list=$(printf '"%s", ' "$@" | sed 's/, $//')
export GIT_INDEX_FILE=$(git rev-parse --absolute-git-dir)/index-stills
rm -f "$GIT_INDEX_FILE"
git read-tree --empty
git ls-tree -r HEAD -- $folder | git update-index --index-info
file=$(sed "s|STILLS|[$list]|" $folder/stills.workflow.yml | git hash-object -w --stdin)
git update-index --add --cacheinfo 100644,"$file",.github/workflows/design-stills.yml
commit=$(git commit-tree "$(git write-tree)" -m "Temporary: render design stills")
rm -f "$GIT_INDEX_FILE"; unset GIT_INDEX_FILE
git push -q origin "$commit:refs/heads/$branch"
echo "Pushed $branch"
trap 'git push -q origin --delete "$branch" && echo "Deleted $branch"' EXIT # also when something below fails
for i in $(seq 30); do run=$(gh run list --branch "$branch" --json databaseId --jq '.[0].databaseId'); [ -n "$run" ] && break; sleep 4; done
echo "Run $run"
gh run watch "$run" --interval 20 --exit-status > /dev/null || echo "Some stills failed: gh run view $run --log-failed"
out=$folder/renders/png; mkdir -p "$out"
for f in $(gh api "repos/{owner}/{repo}/actions/runs/$run/artifacts" --paginate --jq '.artifacts[].name'); do rm -rf "${out:?}/$f"; gh run download "$run" -n "$f" -D "$out/$f"; done # an older picture would stop the download
gh run view "$run" --json jobs --jq '.jobs[] | "\(.name) \(.conclusion) \(((.completedAt|fromdate) - (.startedAt|fromdate))) s"'
cd $folder && bun scripts/webp.js
