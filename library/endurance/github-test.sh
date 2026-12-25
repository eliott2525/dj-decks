#!/bin/sh
# Runs the endurance tests on GitHub's machines, for the last commit of this checkout:
#   library/endurance/github-test.sh         the tests
#   library/endurance/github-test.sh disk    only the disk that gives errors
#   library/endurance/github-test.sh real    only the 15 minutes on the real clock
#   library/endurance/github-test.sh long    all of it, with hours of sound on a pretend clock, and 15 minutes on the real one
#
# The commit goes on a branch library-endurance/... that is deleted afterwards, but it stays public for good, with all
# commits before it.
cd "$(dirname "$0")/../.." || exit 1
[ -z "$(git status --porcelain -- .)" ] || echo "Only what is committed is tested, and not all of this checkout is."
# This looks at all the commits that would go along: the repo is public.
if git log --format='%ae%n%ce' HEAD | grep -qv '[@.]noreply\.github\.com$\|^noreply@github\.com$'; then
  echo "A commit has an address that isn't GitHub's noreply one, and this repo is public. Set user.email in this clone."
  exit 1
fi
commit=$(git rev-parse HEAD)
branch=library-endurance/${1:-quick}/$(git rev-parse --short HEAD)-$$
run= over=
clean() {
  [ -z "$run" ] || [ -n "$over" ] || gh run cancel "$run"
  [ -z "$(git ls-remote --heads origin "$branch")" ] || git push --quiet origin --delete "$branch"
}
trap clean EXIT
trap 'exit 1' HUP INT TERM
git push --quiet origin "$commit:refs/heads/$branch" || exit 1

tries=0
until run=$(gh run list --workflow library-endurance.yml --branch "$branch" --limit 1 --json databaseId --jq '.[0].databaseId') && [ -n "$run" ]; do
  tries=$((tries + 1))
  [ "$tries" -lt 24 ] || { echo "GitHub didn't start the tests."; exit 1; }
  sleep 5
done
echo "Running: $(gh run view "$run" --json url --jq .url)"
gh run watch "$run" --exit-status --interval 15 >/dev/null
code=$?
[ "$(gh run view "$run" --json status --jq .status)" != completed ] || over=yes
# Each line without its step and its time.
gh run view "$run" --log | cut -f1,3- | sed 's/\t[^ ]* /: /' |
  grep -aE '^[^:]*: (  +([0-9.]+ [A-Za-z]|at most|the )|Night|Disk|On the real|too |the |error|.*panicked|test )' | cut -c1-200 | head -400
[ "$code" = 0 ] && echo "Everything passes on GitHub for $commit." || echo "Something fails on GitHub for $commit."
exit $code
