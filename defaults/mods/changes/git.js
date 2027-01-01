// What Changes does with git, as small shell scripts that git itself runs (`git -c alias.…='!…'`): that
// works the same here, on another machine and on Windows, where git brings its own shell.
//
// A snapshot is a git tree of everything in the working folder. What is on screen, what is compared,
// committed and taken back is always named by snapshots and content ids, never read again from files an
// agent may be writing. What changes something holds git's own lock on the index meanwhile, so nobody
// stages, commits or switches branches halfway.
import { exec } from "apollo";

const START = `
export LC_ALL=C GIT_OPTIONAL_LOCKS=0
here() { git rev-parse --git-path "$1"; }
out=
# Names, one a line, the odd ones quoted as git does it, which is never the same for two; and an odd one as it is on disk, with "./" before it and "/" after it.
lines() { sed 's,/$,,; s,/"$,",' "$1" | sort -u; }
plain() { printf "./$(printf '%s' "$1" | sed 's/^"//; s/"$//; s/%/%%/g; s/\\\\"/\\\\042/g')/"; }
fail() { printf 'apollo:%s\\n' "$1" >&2; exit 1; }
head() { git rev-parse -q --verify HEAD || :; }
branch() { git symbolic-ref -q HEAD || echo HEAD; }
# Steps through files, not pipes: a pipe hides that its first part failed.
staged() { git diff-index --cached --raw --no-abbrev --no-renames "$F" > "$1.raw" || exit 1; sort < "$1.raw" > "$1"; }
between() { git --literal-pathspecs diff-tree -r --raw --no-abbrev --no-renames "$@" > "$T.raw" || exit 1; entries < "$T.raw"; }
names() { cut -f 2 "$1" | sort -u; }
entries() { awk -F '\\t' '{ split($1, a, " "); print a[2] " " a[4] "\\t" $2 }'; }
lock() {
  I=$(here index) n=0
  case $I in /*|?:*) ;; *) I=$TOP/$I;; esac
  until (set -C; : > "$I.lock") 2>/dev/null; do n=$((n + 1)); [ $n -lt 25 ] || fail locked; sleep 0.1; done
  L=$I.lock
}
TOP=$(pwd -P) L= I=
# Never inside the working folder, where they would be taken for the person's files.
dir=$(cd "\${TMPDIR:-/tmp}" 2>/dev/null && pwd -P) || dir=
case "$dir/" in /|"$TOP"/*) dir=$(cd "$(git rev-parse --git-dir)" && pwd -P);; esac
T=$(mktemp "$dir/apollo-index.XXXXXX") || exit 1
undone() { :; }
trap 'undone; rm -f "$T" "$T".*; [ -z "$L" ] || rm -f "$L"' EXIT
trap 'exit 1' HUP INT TERM
E=$(git hash-object -t tree --stdin </dev/null)
`;

// The working folder as a tree, made in a copy of the index: the person's own one is not touched. Files that
// aren't tracked are left out when they are huge (20 MB) or a repository of their own, and so is what git
// can't read. Arguments: the tree of the last look, and the files with comments. Prints, each after a line
// "=": the facts, the changes since HEAD, the last look and the branch's base; then the files with a conflict,
// the ones git could not take in (tracked, then not), those with something staged, and a 1 or 0 for each file
// that is there though the tree lacks it: those of the last look, in the order of its changes, and those with
// comments. Names have a mark before them, because a file can be called "=".
const SNAP = `
S=$1 n=0; shift
while :; do
  n=$((n + 1)); [ $n -lt 9 ] || fail moved
  H=$(head) R=$(branch) I=$(here index) F=\${H:-$E} w=0
  # Someone who commits moves HEAD first and the index after it.
  while [ -e "$I.lock" ]; do w=$((w + 1)); [ $w -lt 20 ] || fail locked; sleep 0.1; done
  if [ -f "$I" ]; then cp -p "$I" "$T" && cp -p "$T" "$T.index" || exit 1; else rm -f "$T"; : > "$T.index"; fi # Its time says which files git must look into.
  [ "$(head) $(branch)" = "$H $R" ] && [ ! -e "$I.lock" ] || continue
  (
    export GIT_INDEX_FILE="$T"
    git ls-files -u > "$T.raw" || exit 1; names "$T.raw" > "$T.unmerged"
    staged "$T.staged"
    printf ':/\\0' > "$T.paths"
    git ls-files -z -o --exclude-standard > "$T.others" || exit 1
    xargs -0 sh -c 'for f do case $f in */) printf ":(exclude,top,literal)%s\\0" "\${f%/}" >> "$0";; *) printf "./%s\\0" "$f";; esac; done' "$T.paths" < "$T.others" > "$T.new"
    xargs -0 sh -c '[ $# -eq 0 ] || find "$@" -prune -type f -size +20480k -exec sh -c '\\''for f do printf ":(exclude,top,literal)%s\\0" "\${f#./}" >> "$0"; done'\\'' "$0" {} +' "$T.paths" < "$T.new"
    : > "$T.unread"; : > "$T.left"; bad=
    if ! git add -A --ignore-errors --pathspec-from-file="$T.paths" --pathspec-file-nul 2> "$T.err"; then
      bad=1 # One bad file can stop them all: the others one by one.
      { git diff-files -z --name-only --ignore-submodules=dirty; git ls-files -z -o --exclude-standard; } | xargs -0 sh -c 'for f do case $f in */) ;; *) [ -n "$(find "./$f" -prune -type f -size +20480k 2>/dev/null)" ] || git --literal-pathspecs add -A -- "$f";; esac; done' _ 2>> "$T.err"
    fi
    git diff-files --raw --no-abbrev > "$T.raw" || exit 1
    if [ -n "$bad" ]; then cat "$T.raw"; else grep '^:160000 160000 ' "$T.raw"; fi > "$T.unread"
    # What the copy lacks or has otherwise by now: written, taken away, new, and there again ("back").
    grep -v '^:160000 160000 ' "$T.raw" > "$T.late"
    git ls-files -o --exclude-standard > "$T.raw" || exit 1; lines "$T.raw" > "$T.now"
    tr '\\0' '\\n' < "$T.paths" | sed 's/^:(exclude,top,literal)//' | sort | comm -13 - "$T.now" | sed 's/^/new /' >> "$T.late"
    git ls-files > "$T.raw" || exit 1; lines "$T.raw" > "$T.now"
    if [ -s "$T.index" ]; then GIT_INDEX_FILE="$T.index" git ls-files > "$T.raw" || exit 1; else : > "$T.raw"; fi
    lines "$T.raw" | comm -23 - "$T.now" | while IFS= read -r f; do case $f in \\"*) p=$(plain "$f"); p=\${p%/};; *) p=./$f;; esac; if [ -f "$p" ] || [ -L "$p" ]; then printf 'back %s\n' "$f"; fi; done >> "$T.late"
    if [ -n "$bad" ] || [ $(($(wc -c < "$T.paths"))) -gt 3 ]; then git ls-files -o --exclude-standard > "$T.left" || exit 1; fi
    # What can't be read must not pass for what was staged before.
    awk -F '\\t' '$1 !~ /^:160000 160000/ { print $2 }' "$T.unread" > "$T.failed"
    if [ -s "$T.failed" ]; then
      awk -F '\\t' 'FILENAME == ARGV[1] { these[$0] = 1; next } $2 in these { split($1, a, " "); print substr(a[1], 2) " " a[3] "\\t" $2 }' "$T.failed" "$T.staged" | git update-index --add --replace --index-info
    fi
    git write-tree > "$T.tree" 2>> "$T.err" || { cat "$T.err" >&2; exit 1; }
  ) || exit 1
  # Whoever stashed, merged or staged meanwhile, even if it is over again, wrote the index: then files of two moments are mixed.
  if [ -f "$I" ]; then cmp -s "$I" "$T.index"; else [ ! -s "$T.index" ]; fi && [ "$(head) $(branch)" = "$H $R" ] && [ ! -e "$I.lock" ] || continue
  # So did whoever took files away, put them back or wrote them after they were read. One that is written all the time is taken as it was,
  # and what is the same twice is not about the moment: a folder with files of ours became another repository.
  [ -s "$T.late" ] || break
  if [ -f "$T.early" ] && cmp -s "$T.late" "$T.early"; then break; fi
  cp "$T.late" "$T.early" || exit 1
  if [ $n -ge 4 ] && ! grep -q -e '^:[^\t]* D\t' -e '^back ' "$T.late"; then break; fi
done
W=$(cat "$T.tree")
B= N=
if [ -n "$H" ]; then
  # Where none of these is, the main checkout, or a bare repository, has the main branch, whatever its name.
  P=$(git worktree list --porcelain | sed -n '1s/^worktree //p') P=$(unset GIT_DIR GIT_WORK_TREE; git -C "$P" symbolic-ref -q HEAD)
  for n in refs/remotes/origin/HEAD refs/remotes/origin/main refs/remotes/origin/master refs/heads/main refs/heads/master $P; do
    b=$(git merge-base "$H" "$n" 2>/dev/null) || continue
    if [ "$b" != "$H" ]; then B=$b; N=$(git rev-parse --abbrev-ref "$n"); fi
    break
  done
fi
if [ -n "$S" ]; then git cat-file -e "$S^{tree}" 2>/dev/null || S=; fi
J=$(git hash-object --stdin < "$T.staged")
printf '%s\\n' "$H" "$W" "$B" "$N" "$E" "$S" "$R" "$J"
for from in "$F" "$S" "$B"; do
  echo =
  [ -z "$from" ] || git diff-tree -r --raw --no-abbrev --no-renames "$from" "$W" || exit 1
done
echo =; sed 's/^/~/' "$T.unmerged"
echo =; cat "$T.unread"; sed 's/^/~/' "$T.left"
echo =; cut -f 2 "$T.staged" | sed 's/^/~/'
there='for f do if [ -f "./$f" ] || [ -L "./$f" ]; then echo 1; else echo 0; fi; done'
echo =; [ -z "$S" ] || git diff-tree -r -z --name-only --no-renames --diff-filter=D "$S" "$W" | xargs -0 sh -c "$there" _
echo =; for f do sh -c "$there" _ "$f"; done
echo =
echo .
`;

// A tree with one file set to what it was on screen (mode 000000: removed): tree path mode id. Only that one: a
// file can't stand beside a folder of its name.
const SET = `
export GIT_INDEX_FILE="$T"; rm -f "$T"
git read-tree "$1" || exit 1
if [ "$3" = 000000 ]; then git update-index --force-remove -- "$2"; else git update-index --add --replace --cacheinfo "$3,$4,$2"; fi || exit 1
X=$(git write-tree) || exit 1
git diff-tree -r --name-only --no-renames "$1" "$X" > "$T.raw" || exit 1
[ $(($(wc -l < "$T.raw"))) -le 1 ] || fail together
printf '%s\\n' "$X"
`;

// Commits what is in a snapshot: head branch tree staged all|some message paths…. The files on disk are not
// read, so what an agent wrote since stays uncommitted. Prints "hook" when a hook changed what was committed,
// "branch NAME" when that one was checked out meanwhile, and "index" when the person's index could not follow.
const COMMIT = `
H=$1 R=$2 W=$3 J=$4 HOW=$5 M=$6; shift 6
F=\${H:-$E}
lock
[ "$(head) $(branch)" = "$H $R" ] || fail moved
for f in MERGE_HEAD CHERRY_PICK_HEAD REVERT_HEAD rebase-merge rebase-apply; do [ ! -e "$(here $f)" ] || fail busy; done
[ -z "$(git ls-files -u)" ] || fail conflict
between "$F" "$W" -- "$@" > "$T.info"
[ -s "$T.info" ] || fail nothing
# A path also names what is in a folder of that name.
[ "$HOW" = all ] || [ $(($(wc -l < "$T.info"))) -eq $# ] || fail together
names "$T.info" > "$T.these"
staged "$T.before"
names "$T.before" > "$T.staged"
# A staged version nobody sees on screen. Taking everything replaces it, as \`git add -A\` does, unless it is newer than the screen.
git diff-index --cached --name-only --no-renames "$W" > "$T.raw" || exit 1
sort "$T.raw" | comm -12 - "$T.staged" | comm -12 - "$T.these" > "$T.partly"
if [ -s "$T.partly" ] && { [ "$HOW" = some ] || [ "$(git hash-object --stdin < "$T.before")" != "$J" ]; }; then fail "partly $(sed -n 1p "$T.partly")"; fi
X=$(
  export GIT_INDEX_FILE="$T"; rm -f "$T"
  git read-tree "$F" && git update-index --add --replace --index-info < "$T.info" && git write-tree
) || exit 1
# A file can't go in without the folder it replaces going out, and the other way round.
between "$F" "$X" > "$T.made"
cmp -s "$T.made" "$T.info" || fail together
# The person's own index with some entries, in $T.next. Fails when that would take away anything else that is staged.
git ls-files -s > "$T.raw" || exit 1; sort "$T.raw" > "$T.was"
next() {
  rm -f "$T.next" "$T.lost"
  if [ -f "$I" ]; then cp -p "$I" "$T.next" || return 1; fi
  GIT_INDEX_FILE="$T.next" git update-index --add --replace --index-info < "$1" || return 1
  GIT_INDEX_FILE="$T.next" git ls-files -s > "$T.raw" || return 1
  sort "$T.raw" | comm -23 "$T.was" - > "$T.gone"
  names "$1" > "$T.named"; names "$T.gone" | comm -23 - "$T.named" > "$T.lost"
  [ ! -s "$T.lost" ]
}
next "$T.info" || { [ -s "$T.lost" ] && comm -12 "$T.lost" "$T.staged" | grep . > "$T.partly" && fail "partly $(sed -n 1p "$T.partly")"; [ -s "$T.lost" ] || exit 1; }
said=$(GIT_INDEX_FILE="$T" git commit -m "$M") || exit 1
# "[branch id] message"; a branch has no spaces in its name, but may have brackets.
C=$(printf '%s\\n' "$said" | sed -n 's/^\\[[^ ]* \\([^] ]* \\)\\{0,2\\}\\([0-9a-f]\\{40,\\}\\)\\].*/\\2/p' | sed -n 1p)
if [ -n "$C" ]; then
  P=$(git rev-parse -q --verify "$C^" || :)
  if [ "$P" != "$H" ]; then # Someone who takes no lock.
    if git update-ref HEAD "$P" "$C" 2>/dev/null; then fail moved; else fail crossed; fi
  fi
else C=$(git rev-parse HEAD); fi
[ "$(git rev-parse "$C^{tree}")" = "$X" ] || echo hook
now=$(branch); [ "$now" = "$R" ] || echo "branch \${now#refs/heads/}"
# What a hook took along keeps the version that is staged.
comm -23 "$T.staged" "$T.these" > "$T.keep"
between "$F" "$C" > "$T.made"
awk -F '\\t' 'FILENAME == ARGV[1] { skip[$0] = 1; next } !($2 in skip)' "$T.keep" "$T.made" > "$T.all"
if { next "$T.all" || next "$T.info" || [ -s "$T.lost" ]; } && [ -s "$T.next" ] && cp -p "$T.next" "$L" && mv -f "$L" "$I"; then L=; else echo index; fi
`;

// For what follows: a file of the working folder, at $path. Its folder is where we stand, so that a renamed
// folder keeps its file, and a link on the way there is not followed.
const FILE = `
g() { git -C "$TOP" --literal-pathspecs "$@"; }
there() { [ -e "$b" ] || [ -L "$b" ]; }
# Puts a file in place, never over another one, and as the same file, so that a program that has it open still writes to it.
tie() { link "$1" "$2" 2>/dev/null || ln -T "$1" "$2" 2>/dev/null; }
put() { tie "$1" "$b" && rm -f "$1"; }
lost() { if there; then fail "kept $N"; else fail "saved $N"; fi; }
enter() {
  case $path in *"
") fail kind;; */*) d=\${path%/*};; *) d=.;; esac
  b=./\${path##*/} a=$d
  while :; do [ ! -L "./$a" ] || fail kind; case $a in */*) a=\${a%/*};; *) break;; esac; done
  [ -z "$1" ] || mkdir -p "./$d" 2>/dev/null
  cd "./$d" 2>/dev/null || fail changed
  if [ "$d" = . ]; then [ "$(pwd -P)" = "$TOP" ]; else [ "$(pwd -P)" = "$TOP/$d" ]; fi || fail changed
}
# How we left it: its permissions, and what git has of it.
mark() { if there; then ls -ld "$b" | cut -c 1-10; else echo none; fi; branch; g ls-files -s -- "$path"; g rev-parse -q --verify "HEAD:$path" || :; }
`;

// Takes a file back to another content: head branch tree path oldmode oldid newmode newid patch name. With a patch, only that
// change. The file is moved away first and looked at there, so nothing written meanwhile can be lost.
// Prints the folder that keeps what it was.
const UNDO = `${FILE}
H=$1 R=$2 W=$3 path=$4 om=$5 oid=$6 nm=$7 nid=$8 patch=$9 F=\${1:-$E}; shift 9; name=$1
lock
[ "$(head) $(branch)" = "$H $R" ] || fail moved
[ -z "$(g ls-files -u -- "$path")" ] || fail conflict
g diff-index --cached --quiet "$F" -- "$path" || fail staged
case "$om/$nm" in 100???/100???|000000/100???|100???/000000) ;; *) fail kind;; esac
modes=$(git config --bool core.filemode || :)
N=$(here apollo-undo); mkdir -p "$N" || exit 1
D=$(cd "$N" && pwd -P)/$name N=$N/$name
if [ "$nm" = 000000 ]; then enter make; else enter; fi
mkdir "$D" || exit 1
give() { put "$D/now" || lost; rm -rf "$D"; fail "$1"; }
# Stopped halfway: the file goes back to where it was.
undone() { if [ -n "$out" ] && [ -f "$D/now" ] && ! there; then put "$D/now"; fi; }
away() { rm -rf "$D"; fail changed; }
as=plain
if [ "$nm" = 000000 ]; then
  if there; then away; fi
else
  if [ -L "$b" ] || [ ! -f "$b" ]; then away; fi
  # Where files can't be linked (another disk, some network ones), it could not be put back without a risk.
  if tie "$b" "$D/try"; then rm -f "$D/try"; else rm -rf "$D"; fail links; fi
  out=1; mv -- "$b" "$D/now" || away
  # An editor that has the file open can still write into the one that was moved. This copy, which is what gets checked, stays what it was.
  cp -p "$D/now" "$D/mine" || give failed
  [ "$(g hash-object --path="$path" "$D/mine")" = "$nid" ] || give changed
  if [ "$modes" != false ]; then if [ -x "$D/mine" ]; then x=100755; else x=100644; fi; [ "$x" = "$nm" ] || give changed; fi
  if [ "$(g hash-object --no-filters "$D/mine")" != "$nid" ]; then
    # A filter may have hidden something that was written later.
    if g cat-file --filters --path="$path" "$nid" | cmp -s - "$D/mine"; then as=filters; else give hidden; fi
  fi
  cmp -s "$D/now" "$D/mine" || give changed
fi
if [ -n "$patch" ]; then
  oid=$(export GIT_INDEX_FILE="$T"; rm -f "$T"; g read-tree "$W" && printf '%s' "$patch" | git -C "$TOP" apply --cached -R --whitespace=nowarn - 2>/dev/null && g ls-files -s -- "$path" | cut -d ' ' -f 2)
  [ -n "$oid" ] || give changed
  om=$nm
fi
stop() { if [ -f "$D/now" ]; then give failed; else rm -rf "$D"; fail failed; fi; }
if [ "$om" != 000000 ]; then
  if [ "$as" = plain ] && [ "$nm" != 000000 ]; then g cat-file blob "$oid" > "$D/old"; else g cat-file --filters --path="$path" "$oid" > "$D/old"; fi || stop
  # It keeps the file's own permissions, but for the one git knows.
  if [ -f "$D/now" ]; then
    cp -p "$D/now" "$D/put" && chmod u+w "$D/put" && cat "$D/old" > "$D/put" || stop
    [ -w "$D/now" ] || chmod u-w "$D/put"
  else cp "$D/old" "$D/put" || stop; fi
  if [ "$modes" != false ] || [ "$nm" = 000000 ]; then if [ "$om" = 100755 ]; then chmod +x "$D/put"; else chmod -x "$D/put"; fi || stop; fi
  put "$D/put" || lost
fi
out=
mark > "$D/mark"
printf '%s\\n' "$N"
`;

// Puts back what UNDO took: folder path had left. Only over what it left there; "1" says which copies it keeps.
const REDO = `${FILE}
N=$1 D=$(cd "$1" 2>/dev/null && pwd -P) path=$2 had=$3 left=$4
[ -n "$D" ] || fail gone
lock
[ -f "$D/mark" ] && { [ -z "$had" ] || [ -f "$D/mine" ]; } && { [ -z "$left" ] || [ -f "$D/old" ]; } || fail gone
enter "$had"
mark | cmp -s - "$D/mark" || fail changed
if [ -n "$left" ]; then
  [ -f "$b" ] && cmp -s "$D/old" "$b" || fail changed
  mv -- "$b" "$D/was" || fail changed
  cmp -s "$D/old" "$D/was" && [ "$(ls -ld "$D/was" | cut -c 1-10)" = "$(sed -n 1p "$D/mark")" ] || { put "$D/was" || lost; fail changed; }
fi
if [ -n "$had" ]; then
  cp -p "$D/mine" "$D/back" && put "$D/back" || { [ -z "$left" ] || put "$D/was" || lost; fail changed; }
fi
`;

const SCRIPTS = { snap: SNAP, set: SET, commit: COMMIT, undo: UNDO, redo: REDO };
const QUIET = ["-c", "core.fsmonitor=false", "-c", "core.safecrlf=false", "-c", "core.quotePath=true", "-c", "core.splitIndex=false", "-c", "core.abbrev=40", "-c", "advice.addEmbeddedRepo=false"];

// Runs one of them at `root`. `code`: what it says went wrong ("changed", "staged"…), or null.
export async function script(name, args, { root, on, timeout = 120000 }) {
  const r = await exec("git", [...QUIET, "-c", `alias.apollo-${name}=!f() {${START}${SCRIPTS[name]}\n}; f`, `apollo-${name}`, ...args], { cwd: root, on, timeout });
  return { ok: r.code === 0, out: r.stdout, code: /^apollo:(.*)$/m.exec(r.stderr)?.[1] ?? null, error: r.stderr.trim() };
}
