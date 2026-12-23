#!/bin/sh
# Runs the exam of the beat finder with the AI model on GitHub's machines, for the last commit of this checkout:
#   engine/beat-exam.sh FOLDER "hard tuning" 0 40
#   engine/beat-exam.sh FOLDER random 1600 1800
#
# FOLDER gets what the model heard, and two tables with the answers, without and with the model. With
# `--keep FOLDER/heard`, an exam here then needs only seconds, also after a change of beat-finder. After a change of
# bar-finder, the model has to listen again.
# The commit is public while it runs, on a branch exam/... that is deleted afterwards.
[ $# -eq 4 ] || { sed -n '2,11s/^# \{0,1\}//p' "$0"; exit 1; }
mkdir -p "$1" && folder=$(cd "$1" && pwd) || exit 1
cd "$(dirname "$0")/.." || exit 1
[ -z "$(git status --porcelain)" ] || { echo "Commit your changes first: only a commit can be tested."; exit 1; }
branch="exam/$(echo "$2" | tr ' ' '+')/$3-$4/$(git rev-parse --short HEAD)-$$"
git push --quiet origin "HEAD:refs/heads/$branch" || exit 1
trap 'git push --quiet origin --delete "$branch"' EXIT
trap 'exit 1' HUP INT TERM

tries=0
until run=$(gh run list --workflow beat-exam.yml --branch "$branch" --limit 1 --json databaseId --jq '.[0].databaseId') && [ -n "$run" ]; do
  tries=$((tries + 1))
  [ "$tries" -lt 24 ] || { echo "GitHub didn't start the exam."; exit 1; }
  sleep 5
done
echo "Running: $(gh run view "$run" --json url --jq .url)"
gh run watch "$run" --exit-status --interval 30 >/dev/null || { echo "The exam failed on GitHub."; exit 1; }
new=$(mktemp -d)
gh run download "$run" --pattern 'heard-*' --dir "$new" || exit 1
mkdir -p "$folder/heard"
cp "$new"/*/heard/* "$folder/heard/"
for way in alone model; do
  cat "$new"/*/"$way"-*.tsv | sort > "$folder/$(echo "$2" | tr ' ' '-')-$3-$4-$way.tsv"
done
rm -r "$new"
echo "Done: $(ls "$folder/heard" | wc -l) tracks in $folder/heard."
