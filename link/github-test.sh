#!/bin/sh
# Runs every test of the shared stick on GitHub's machines, for the last commit of this checkout:
#   link/github-test.sh          Linux and Linux ARM
#   link/github-test.sh linux    only Linux
#
# The commit is public while it runs, on a branch link-check/... that is deleted afterwards, with all commits below it.
cd "$(dirname "$0")/.." || exit 1
[ -z "$(git status --porcelain)" ] || { echo "Commit your changes first: only a commit can be tested."; exit 1; }
# This repo is public, and a new clone takes the author from this computer's own settings. That can be a private address.
people=$(git log --format='%ae%n%ce' HEAD) && [ -n "$people" ] || { echo "The authors of the commits can't be read."; exit 1; }
if echo "$people" | grep -qv '[@.]noreply\.github\.com$\|^noreply@github\.com$'; then
  echo "A commit has an address that isn't GitHub's noreply one, and this repo is public. Set user.email in this clone, and"
  echo "give each such commit its new author, for example with git commit --amend --reset-author."
  exit 1
fi
commit=$(git rev-parse HEAD)
branch=link-check/${1:-all}/$(git rev-parse --short HEAD)-$$
git push --quiet origin "$commit:refs/heads/$branch" || exit 1
trap 'git push --quiet origin --delete "$branch"' EXIT
trap 'exit 1' HUP INT TERM

tries=0
until run=$(gh run list --workflow link.yml --branch "$branch" --limit 1 --json databaseId --jq '.[0].databaseId') && [ -n "$run" ]; do
  tries=$((tries + 1))
  [ "$tries" -lt 24 ] || { echo "GitHub didn't start the tests."; exit 1; }
  sleep 5
done
echo "Running: $(gh run view "$run" --json url --jq .url)"
if gh run watch "$run" --exit-status --interval 30 >/dev/null; then
  gh run view "$run" --log | cut -f1,3- | grep -aE "megabits|can play after" | head -10
  echo "Every test passes on GitHub for $commit. What each test saw, with pictures:"
  echo "  gh run download $run"
else
  gh run view "$run" --log-failed | cut -f1,3- | grep -aE "error|panicked|FAILED|test result: F|^.*Diff in" | head -60
  echo "The tests fail on GitHub for $commit."
  exit 1
fi
