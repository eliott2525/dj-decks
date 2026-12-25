#!/bin/sh
# Runs the tests of the music library on GitHub's machines, for the last commit of this checkout:
#   library/github-test.sh              everything
#   library/github-test.sh home store   only these parts
#   library/github-test.sh long         home and store with other random numbers, and 100 times as many killed programs
#
# The commit is public while it runs, on a branch library-build/... that is deleted afterwards. Times from there mean
# nothing: the machines are shared.
cd "$(dirname "$0")/.." || exit 1
[ -z "$(git status --porcelain -- .)" ] || echo "Only what is committed is tested, and not all of this checkout is."
# This looks at all the commits that would go along: the repo is public.
if git log --format='%ae%n%ce' HEAD | grep -qv '[@.]noreply\.github\.com$\|^noreply@github\.com$'; then
  echo "A commit has an address that isn't GitHub's noreply one, and this repo is public. Set user.email in this clone."
  exit 1
fi
parts=${*:-all}
commit=$(git rev-parse HEAD)
branch=library-build/$(echo "$parts" | tr ' ' '+')/$(git rev-parse --short HEAD)-$$
git push --quiet origin "$commit:refs/heads/$branch" || exit 1
trap 'git push --quiet origin --delete "$branch"' EXIT
trap 'exit 1' HUP INT TERM

tries=0
until run=$(gh run list --workflow library-build.yml --branch "$branch" --limit 1 --json databaseId --jq '.[0].databaseId') && [ -n "$run" ]; do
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
