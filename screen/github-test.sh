#!/bin/sh
# Runs every test of the screen on GitHub's machines, for the last commit of this checkout:
#   screen/github-test.sh          Linux, Linux ARM with the bench, and the app on a Mac
#
# The commit is public while it runs, on a branch screen-check/... that is deleted afterwards. Times from there are rough:
# the machines are shared.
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
branch=screen-check/$(git rev-parse --short HEAD)-$$
git push --quiet origin "$commit:refs/heads/$branch" || exit 1
trap 'git push --quiet origin --delete "$branch"' EXIT
trap 'exit 1' HUP INT TERM

tries=0
until run=$(gh run list --workflow screen.yml --branch "$branch" --limit 1 --json databaseId --jq '.[0].databaseId') && [ -n "$run" ]; do
  tries=$((tries + 1))
  [ "$tries" -lt 24 ] || { echo "GitHub didn't start the tests."; exit 1; }
  sleep 5
done
echo "Running: $(gh run view "$run" --json url --jq .url)"
if gh run watch "$run" --exit-status --interval 30 >/dev/null; then
  gh run view "$run" --log | cut -f1,3- | grep -aE "slowest picture|Slowest|songs, sorted" | head -10
  echo "Every test passes on GitHub for $commit. The app for a Mac is there too:"
  echo "  gh run download $run --name Deck-Screen-Mac"
else
  gh run view "$run" --log-failed | cut -f1,3- | grep -aE "error|panicked|FAILED|test result: F|slowest|^.*Diff in" | head -60
  echo "The tests fail on GitHub for $commit."
  exit 1
fi
