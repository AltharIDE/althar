//! The scripts of the guard's folder, byte for byte as the TypeScript writes them. They are Rust strings, not files of
//! their own, so a checkout on Windows can't turn their lines' ends into ones `sh` doesn't read.

/// The hooks git runs on the client side, and on a repository on this computer pushed to, all handed over to the
/// repository's own.
pub const HOOKS: [&str; 22] = [
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-commit",
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-rebase",
    "post-checkout",
    "post-merge",
    "pre-push",
    "pre-receive",
    "update",
    "proc-receive",
    "post-receive",
    "post-update",
    "reference-transaction",
    "pre-auto-gc",
    "post-rewrite",
    "sendemail-validate",
    "post-index-change",
];

/// Every hook: the guard first where it reads this one (what a push sends, and what a branch is moved or deleted to), then
/// the repository's own hook, where it has one, from where its config says (`core.hooksPath`, which this folder stands in
/// for) or its git folder.
pub(super) const SHIM: &str = r#"#!/bin/sh
# Althar's hooks folder (ADR-071): its guard, then the repository's own hook.
# The git that runs this hook, whose words a pass names.
ALTHAR_GIT_PID=$PPID
export ALTHAR_GIT_PID
here=$(cd "$(dirname "$0")" && pwd)
name=$(basename "$0")
own=$(git config --local --get core.hooksPath 2>/dev/null || git config --global --get core.hooksPath 2>/dev/null || git config --system --get core.hooksPath 2>/dev/null)
[ -n "$own" ] || own="$(git rev-parse --git-common-dir 2>/dev/null)/hooks"
case "$own" in "~/"*) own="$HOME/${own#\~/}" ;; esac
[ "$own" = "$here" ] && own=
case "$name" in
  pre-push|reference-transaction)
    input=$(cat)
    printf '%s\n' "$input" | "$here/../guard" "$name" "$@" || exit 1
    if [ -n "$own" ] && [ -x "$own/$name" ]; then
      if [ -n "$input" ]; then printf '%s\n' "$input"; fi | "$own/$name" "$@"
      exit $?
    fi
    exit 0
    ;;
esac
if [ -n "$own" ] && [ -x "$own/$name" ]; then exec "$own/$name" "$@"; fi
exit 0
"#;

/// The guard, in the task's repositories: a push of the default branch, of a branch over commits it doesn't have, or
/// deleting a branch that isn't the task's; a branch that isn't the task's deleted or moved so it loses commits here. Tags
/// and remotes' branches go as before. A fresh pass lets through the git it names, once: the run that first spends it. What
/// it sets `tab` from is a tab itself.
pub(super) const GUARD: &str = r#"#!/bin/sh
# Althar's guard (ADR-071): stops what can't be undone from a task, at git itself.
hook=$1
shift
pass=${ALTHAR_GUARD_PASS:-}
git=${ALTHAR_GIT_PID:-}
url=
tab=$(printf '	')
task=${ALTHAR_TASK_BRANCH:-}
defaults=" ${ALTHAR_DEFAULT_BRANCHES:-} "
towards=" ${ALTHAR_TOWARD_BRANCHES:-} "
how='If it should happen, run it as a plain git command on a line of its own, outside your sandbox: Althar asks the person, and lets it through once they allow it. Otherwise find another way.'
# Only the task's own repositories, by the git folder their worktrees share, and pushes to their remotes from anywhere; where
# git can't say which repository this is, it is guarded.
listed() { [ -n "$2" ] && printf '%s\n' "$2" | grep -Fqx -e "$1"; }
if [ -n "${ALTHAR_GUARD_REPOSITORIES:-}" ]; then
  common=$(git rev-parse --git-common-dir 2>/dev/null) && common=$(cd "$common" && pwd -P) || common=
  if [ -n "$common" ] && ! listed "$common" "$ALTHAR_GUARD_REPOSITORIES"; then
    [ "$hook" = pre-push ] && listed "$2" "${ALTHAR_GUARD_REMOTES:-}" || exit 0
  fi
fi
# Whether the person allowed this git: a fresh pass names its repository, its URL and its words, and no other git has spent it.
passes() {
  [ -n "$pass" ] && [ -n "$git" ] && [ -f "$pass" ] && [ -n "$(find "$pass" -mmin -2 2>/dev/null)" ] || return 1
  spent=$(sed -n 's/^spent //p' "$pass")
  if [ -n "$spent" ]; then [ "$spent" = "$git" ]; return; fi
  words=$(ps -o args= -p "$git" 2>/dev/null | sed -E -e 's#^[^ ]*/git( |$)#git\1#' -e 's/[[:space:]]+/ /g' -e 's/ $//')
  top=$(git rev-parse --show-toplevel 2>/dev/null) && top=$(cd "$top" && pwd -P) || return 1
  [ -n "$words" ] && grep -Fqx -e "$top$tab$url$tab$words" "$pass" || return 1
  printf 'spent %s\n' "$git" >> "$pass"
}
stop() {
  passes && return 0
  printf 'Althar stopped this: %s\n%s\n(stopped by Althar: %s)\n' "$2" "$how" "$1" >&2
  exit 1
}
zero() { case "$1" in *[!0]*) return 1 ;; esac; return 0; }
# Whether commit $1 would be lost once branch $2 no longer points at it: none of its commits is on another ref, nor in $3.
loses() {
  zero "$1" && return 0
  left=$(git rev-list -n 1 "$1" --not $3 --exclude="$2" --all 2>/dev/null) || return 0
  [ -n "$left" ]
}
case "$hook" in
  pre-push)
    remote=$1
    url=$2
    while read -r local_ref local_sha remote_ref remote_sha; do
      case "$remote_ref" in refs/heads/*) ;; *) continue ;; esac
      branch=${remote_ref#refs/heads/}
      case "$towards" in *" $branch "*) stop default-branch "a push to $branch, the branch the task's work goes into, can't be undone from the task." ;; esac
      case "$defaults" in *" $branch "*) stop default-branch "a push to $branch, the default branch, can't be undone from the task." ;; esac
      if zero "$local_sha"; then
        [ "$branch" = "$task" ] && continue
        stop delete-branch "deleting $branch on $remote can't be undone: it isn't this task's branch."
      fi
      zero "$remote_sha" && continue
      if git cat-file -e "$remote_sha^{commit}" 2>/dev/null; then
        git merge-base --is-ancestor "$remote_sha" "$local_sha" 2>/dev/null ||
          stop force-push "a force push to $branch can't be undone: it throws away commits $remote has there."
      else
        stop force-push "$remote has commits on $branch this repository doesn't, and pushing over them by force can't be undone. Fetch them first (fetch_from_remote), then push what includes them."
      fi
    done
    ;;
  reference-transaction)
    [ "$1" = prepared ] || exit 0
    while read -r old new ref; do
      case "$ref" in refs/heads/*) ;; *) continue ;; esac
      branch=${ref#refs/heads/}
      [ "$branch" = "$task" ] && continue
      # Git hands most changes over without what they replace (`branch -d`, `branch -f`): the branch points at it until this commits.
      zero "$old" && old=$(git rev-parse -q --verify "$ref^{commit}" 2>/dev/null)
      # A branch made new replaces nothing.
      [ -n "$old" ] || continue
      if zero "$new"; then
        loses "$old" "$ref" && stop delete-branch "deleting the branch $branch can't be undone from the task: it isn't this task's, and its commits are on no other branch."
        continue
      fi
      git merge-base --is-ancestor "$old" "$new" 2>/dev/null ||
        ! loses "$old" "$ref" "$new" ||
        stop force-push "moving $branch so it loses commits can't be undone from the task: it isn't this task's branch."
    done
    ;;
esac
exit 0
"#;
