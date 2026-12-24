#!/bin/sh
# Runs the mixer's tests on GitHub's machines, for the last commit of this checkout:
#   mixer/github-test.sh          the tests, on Linux and Linux ARM
#   mixer/github-test.sh random   thousands of random scripts, on four machines
#   mixer/github-test.sh all      both, on six machines
#
# The commit is public while it runs, on a branch mixer-check/... that is deleted afterwards.
cd "$(dirname "$0")/.." || exit 1
part=${1:-tests}
[ -z "$(git status --porcelain)" ] || { echo "Commit your changes first: only a commit can be tested."; exit 1; }
# As in engine/github-test.sh: no commit may carry a private address.
people=$(git log --format='%ae%n%ce' HEAD) && [ -n "$people" ] || { echo "The authors of the commits can't be read."; exit 1; }
if echo "$people" | grep -qv '[@.]noreply\.github\.com$\|^noreply@github\.com$'; then
  echo "A commit has an address that isn't GitHub's noreply one, and this repo is public."
  exit 1
fi
commit=$(git rev-parse HEAD)
branch=mixer-check/$part/$(git rev-parse --short HEAD)-$$
git push --quiet origin "$commit:refs/heads/$branch" || exit 1
trap 'git push --quiet origin --delete "$branch"' EXIT
trap 'exit 1' HUP INT TERM

tries=0
until run=$(gh run list --workflow mixer.yml --branch "$branch" --limit 1 --json databaseId --jq '.[0].databaseId') && [ -n "$run" ]; do
  tries=$((tries + 1))
  [ "$tries" -lt 24 ] || { echo "GitHub didn't start the tests."; exit 1; }
  sleep 5
done
echo "Running: $(gh run view "$run" --json url --jq .url)"
if gh run watch "$run" --exit-status --interval 30 >/dev/null; then
  echo "Every test passes on GitHub for $commit."
else
  gh run view "$run" --log-failed | cut -f1,3- | grep -aE "error|panicked|FAILED|test result: F|^.*Diff in|seed" | head -60
  echo "The tests fail on GitHub for $commit."
  exit 1
fi
