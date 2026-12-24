#!/bin/sh
# Runs the tests of the library prototypes on GitHub's machines, for the last commit of this checkout:
#   research/library/github-test.sh            everything
#   research/library/github-test.sh key wave   only these parts
#
# The commit is public while it runs, on a branch library-check/... that is deleted afterwards. Times from there mean
# nothing: the machines are shared.
cd "$(dirname "$0")/../.." || exit 1
parts=${*:-all}
commit=$(git rev-parse HEAD)
branch=library-check/$(echo "$parts" | tr ' ' '+')/$(git rev-parse --short HEAD)-$$
git push --quiet origin "$commit:refs/heads/$branch" || exit 1
trap 'git push --quiet origin --delete "$branch"' EXIT
trap 'exit 1' HUP INT TERM

tries=0
until run=$(gh run list --workflow library.yml --branch "$branch" --limit 1 --json databaseId --jq '.[0].databaseId') && [ -n "$run" ]; do
  tries=$((tries + 1))
  [ "$tries" -lt 24 ] || { echo "GitHub didn't start the tests."; exit 1; }
  sleep 5
done
echo "Running: $(gh run view "$run" --json url --jq .url)"
if gh run watch "$run" --exit-status --interval 15 >/dev/null; then
  echo "Every test passes on GitHub for $commit ($parts)."
else
  gh run view "$run" --log-failed | cut -f1,3- | grep -aE "error|panicked|FAILED|test result: F|^.*Diff in" | head -60
  echo "The tests fail on GitHub for $commit ($parts)."
  exit 1
fi
