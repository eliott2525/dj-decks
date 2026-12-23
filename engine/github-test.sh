#!/bin/sh
# Runs every test on GitHub's machines, for the last commit of this checkout:
#   engine/github-test.sh
#
# It takes about 7 minutes and costs this machine nothing, so several agents can do it at the same time. It checks the
# format, clippy, all tests and the report on Linux and Linux ARM. Times from there mean nothing: the machines are shared.
# The commit is public while it runs, on a branch check/... that is deleted afterwards.
cd "$(dirname "$0")/.." || exit 1
[ -z "$(git status --porcelain)" ] || { echo "Commit your changes first: only a commit can be tested."; exit 1; }
# A new clone takes the author from this computer's own settings, and that can be a private address. This looks at all the
# commits that would go along, because git may remember a deleted branch and take its commits for public.
people=$(git log --format='%ae%n%ce' HEAD) && [ -n "$people" ] || { echo "The authors of the commits can't be read."; exit 1; }
if echo "$people" | grep -qv '[@.]noreply\.github\.com$\|^noreply@github\.com$'; then
  echo "A commit has an address that isn't GitHub's noreply one, and this repo is public. Set user.email in this clone, and"
  echo "give each such commit its new author, for example with git commit --amend --reset-author."
  exit 1
fi
commit=$(git rev-parse HEAD)
branch=check/$(git rev-parse --short HEAD)-$$
git push --quiet origin "$commit:refs/heads/$branch" || exit 1
trap 'git push --quiet origin --delete "$branch"' EXIT
trap 'exit 1' HUP INT TERM

tries=0
until run=$(gh run list --workflow engine.yml --branch "$branch" --limit 1 --json databaseId --jq '.[0].databaseId') && [ -n "$run" ]; do
  tries=$((tries + 1))
  [ "$tries" -lt 24 ] || { echo "GitHub didn't start the tests."; exit 1; }
  sleep 5
done
echo "Running: $(gh run view "$run" --json url --jq .url)"
if gh run watch "$run" --exit-status --interval 30 >/dev/null; then
  echo "Every test passes on GitHub for $commit."
else
  gh run view "$run" --log-failed | cut -f1,3- | grep -aE "error|panicked|FAILED|test result: F|^.*Diff in" | head -60
  echo "The tests fail on GitHub for $commit."
  exit 1
fi
