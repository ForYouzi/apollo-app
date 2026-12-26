// What Changes does with git, as small shell scripts that git itself runs (`git -c alias.…='!…'`): that
// works the same here, on another machine and on Windows, where git brings its own shell.
//
// A snapshot is a git tree of everything in the working folder. What is on screen, what is compared,
// committed and taken back is always named by snapshots and content ids, never read again from files an
// agent may be writing. What changes something holds git's own lock on the index meanwhile, so nobody
// stages, commits or switches branches halfway.
import { exec } from "herdr";

const START = `
export LC_ALL=C GIT_OPTIONAL_LOCKS=0
here() { git rev-parse --git-path "$1"; }
fail() { printf 'apollo:%s\\n' "$1" >&2; exit 1; }
head() { git rev-parse -q --verify HEAD || :; }
branch() { git symbolic-ref -q HEAD || echo HEAD; }
staged() { git diff-index --cached --raw --no-abbrev --no-renames "$F" | sort; }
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
trap 'rm -f "$T" "$T".*; [ -z "$L" ] || rm -f "$L"' EXIT
trap 'exit 1' HUP INT TERM
E=$(git hash-object -t tree --stdin </dev/null)
`;

// The working folder as a tree, made in a copy of the index: the person's own one is not touched. Files that
// aren't tracked are left out when they are huge (20 MB) or a repository of their own, and so is what git
// can't read. Prints what there is to compare with, the changes to each, the files with a conflict, and
// those of the last look that are left out now but still there.
const SNAP = `
S=$1 n=0
while :; do
  H=$(head) R=$(branch) I=$(here index)
  if [ -f "$I" ]; then cp -p "$I" "$T"; else rm -f "$T"; fi # Its time says which files git must look into.
  [ "$(head) $(branch)" != "$H $R" ] || break # An agent committed in between: its index and HEAD belong together.
  n=$((n + 1)); [ $n -lt 20 ] || fail moved
done
F=\${H:-$E}
(
  export GIT_INDEX_FILE="$T"
  git ls-files -u | cut -f 2 | sort -u > "$T.unmerged"
  staged | git hash-object --stdin > "$T.staged"
  printf ':/\\0' > "$T.paths"
  git ls-files -z -o --exclude-standard | xargs -0 sh -c 'for f do case $f in */) printf ":(exclude,top,literal)%s\\0" "\${f%/}" >> "$0";; *) printf "./%s\\0" "$f";; esac; done' "$T.paths" > "$T.new"
  xargs -0 sh -c '[ $# -eq 0 ] || find "$@" -prune -type f -size +20480k -exec sh -c '\\''for f do printf ":(exclude,top,literal)%s\\0" "\${f#./}" >> "$0"; done'\\'' "$0" {} +' "$T.paths" < "$T.new"
  if ! git add -A --ignore-errors --pathspec-from-file="$T.paths" --pathspec-file-nul 2> "$T.err"; then
    # One bad file can stop them all: the others one by one. What can't be read must not pass for what was staged before.
    { git diff-files -z --name-only --ignore-submodules=dirty; git ls-files -z -o --exclude-standard; } | xargs -0 sh -c 'for f do case $f in */) ;; *) [ -n "$(find "./$f" -prune -type f -size +20480k 2>/dev/null)" ] || git --literal-pathspecs add -A -- "$f";; esac; done' _ 2>> "$T.err"
    git diff-files --name-only --ignore-submodules=dirty > "$T.failed"
    if [ -s "$T.failed" ]; then
      git diff-index --cached --raw --no-abbrev --no-renames "$F" | awk -F '\\t' 'FILENAME == ARGV[1] { these[$0] = 1; next } $2 in these { split($1, a, " "); print substr(a[1], 2) " " a[3] "\\t" $2 }' "$T.failed" - | git update-index --add --replace --index-info
    fi
  fi
  git write-tree > "$T.tree" 2>> "$T.err" || { cat "$T.err" >&2; exit 1; }
) || exit 1
W=$(cat "$T.tree")
B= N=
if [ -n "$H" ]; then
  for n in refs/remotes/origin/HEAD refs/remotes/origin/main refs/remotes/origin/master refs/heads/main refs/heads/master; do
    b=$(git merge-base "$H" "$n" 2>/dev/null) || continue
    if [ "$b" != "$H" ]; then B=$b; N=$(git rev-parse --abbrev-ref "$n"); fi
    break
  done
fi
if [ -n "$S" ]; then git cat-file -e "$S^{tree}" 2>/dev/null || S=; fi
printf '%s\\n' "$H" "$W" "$B" "$N" "$E" "$S" "$R" "$(cat "$T.staged")"
for from in "$F" "$S" "$B"; do
  echo =
  [ -z "$from" ] || git diff-tree -r --raw --no-abbrev --no-renames "$from" "$W"
done
echo =
cat "$T.unmerged"
echo =
[ -z "$S" ] || git diff-tree -r -z --name-only --no-renames --diff-filter=D "$S" "$W" | xargs -0 sh -c 'for f do case $f in *"
"*) ;; *) if [ -f "./$f" ] || [ -L "./$f" ]; then printf "%s\\n" "$f"; fi;; esac; done' _
echo =
echo .
`;

// A tree with one file set to what it was on screen (mode 000000: removed): tree path mode id.
const SET = `
export GIT_INDEX_FILE="$T"; rm -f "$T"
git read-tree "$1" || exit 1
if [ "$3" = 000000 ]; then git update-index --force-remove -- "$2"; else git update-index --add --replace --cacheinfo "$3,$4,$2"; fi || exit 1
git write-tree
`;

// Commits what is in a snapshot: head branch tree staged all|some message paths…. The files on disk are not
// read, so what an agent wrote since stays uncommitted. Prints "hook" when a hook changed what was committed,
// and "index" when the person's index could not follow.
const COMMIT = `
H=$1 R=$2 W=$3 J=$4 HOW=$5 M=$6; shift 6
F=\${H:-$E}
lock
[ "$(head) $(branch)" = "$H $R" ] || fail moved
for f in MERGE_HEAD CHERRY_PICK_HEAD REVERT_HEAD rebase-merge rebase-apply; do [ ! -e "$(here $f)" ] || fail busy; done
[ -z "$(git ls-files -u)" ] || fail conflict
git --literal-pathspecs diff-tree -r --raw --no-abbrev --no-renames "$F" "$W" -- "$@" | entries > "$T.info"
[ -s "$T.info" ] || fail nothing
# A path also names what is in a folder of that name.
[ "$HOW" = all ] || [ $(($(wc -l < "$T.info"))) -eq $# ] || fail together
cut -f 2 "$T.info" | sort > "$T.these"
staged > "$T.before"
cut -f 2 "$T.before" | sort > "$T.staged"
# A staged version nobody sees on screen. Taking everything replaces it, as \`git add -A\` does, unless it is newer than the screen.
git diff-index --cached --name-only --no-renames "$W" | sort | comm -12 - "$T.staged" | comm -12 - "$T.these" > "$T.partly"
if [ -s "$T.partly" ] && { [ "$HOW" = some ] || [ "$(git hash-object --stdin < "$T.before")" != "$J" ]; }; then fail "partly $(sed -n 1p "$T.partly")"; fi
X=$(
  export GIT_INDEX_FILE="$T"; rm -f "$T"
  git read-tree "$F" && git update-index --add --replace --index-info < "$T.info" && git write-tree
) || exit 1
# A file can't go in without the folder it replaces going out, and the other way round.
git diff-tree -r --raw --no-abbrev --no-renames "$F" "$X" | entries | cmp -s - "$T.info" || fail together
said=$(GIT_INDEX_FILE="$T" git commit -m "$M") || exit 1
C=$(printf '%s\\n' "$said" | sed -n 's/^\\[[^]]* \\([0-9a-f]\\{40,\\}\\)\\].*/\\1/p' | sed -n 1p)
C=$(git rev-parse -q --verify "\${C:-HEAD}^{commit}") P=$(git rev-parse -q --verify "$C^" || :)
if [ "$P" != "$H" ]; then # Someone who takes no lock.
  if git update-ref HEAD "$P" "$C" 2>/dev/null; then fail moved; else fail crossed; fi
fi
[ "$(git rev-parse "$C^{tree}")" = "$X" ] || echo hook
# The person's own index gets what was committed. What a hook took along keeps its staged version.
if [ -f "$I" ]; then cp -p "$I" "$T.next"; fi
comm -23 "$T.staged" "$T.these" > "$T.keep"
if git diff-tree -r --raw --no-abbrev --no-renames "$F" "$C" | entries | awk -F '\\t' 'FILENAME == ARGV[1] { skip[$0] = 1; next } !($2 in skip)' "$T.keep" - | GIT_INDEX_FILE="$T.next" git update-index --add --replace --index-info \\
  && cp -p "$T.next" "$L" && mv -f "$L" "$I"; then L=; else echo index; fi
`;

// For what follows: a file of the working folder, at $path. Its folder is where we stand, so that a renamed
// folder keeps its file, and a link on the way there is not followed.
const FILE = `
g() { git -C "$TOP" --literal-pathspecs "$@"; }
there() { [ -e "$b" ] || [ -L "$b" ]; }
# Puts a file in place, never over another one.
put() {
  if link "$1" "$b" 2>/dev/null; then rm -f "$1"; return 0; fi
  if there; then return 1; fi
  (set -C; cat "$1" > "$b") 2>/dev/null && cmp -s "$1" "$b" || return 1
  if [ -x "$1" ]; then chmod +x "$b"; else chmod -x "$b"; fi
  rm -f "$1"
}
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
mark() { if there; then ls -ld "$b" | cut -c 1-10; else echo none; fi; g ls-files -s -- "$path"; g rev-parse -q --verify "HEAD:$path" || :; }
`;

// Takes a file back to another content: head tree path oldmode oldid newmode newid patch name. With a patch, only that
// change. The file is moved away first and looked at there, so nothing written meanwhile can be lost.
// Prints the folder that keeps what it was.
const UNDO = `${FILE}
H=$1 W=$2 path=$3 om=$4 oid=$5 nm=$6 nid=$7 patch=$8 name=$9 F=\${1:-$E}
lock
[ "$(head)" = "$H" ] || fail moved
[ -z "$(g ls-files -u -- "$path")" ] || fail conflict
g diff-index --cached --quiet "$F" -- "$path" || fail staged
case "$om/$nm" in 100???/100???|000000/100???|100???/000000) ;; *) fail kind;; esac
modes=$(git config --bool core.filemode || :)
N=$(here apollo-undo); mkdir -p "$N" || exit 1
D=$(cd "$N" && pwd -P)/$name N=$N/$name
if [ "$nm" = 000000 ]; then enter make; else enter; fi
mkdir "$D" || exit 1
give() { put "$D/now" || fail "kept $N"; rm -rf "$D"; fail "$1"; }
away() { rm -rf "$D"; fail changed; }
as=plain
if [ "$nm" = 000000 ]; then
  if there; then away; fi
else
  if [ -L "$b" ] || [ ! -f "$b" ]; then away; fi
  mv -- "$b" "$D/now" || away
  [ "$(g hash-object --path="$path" "$D/now")" = "$nid" ] || give changed
  if [ "$modes" != false ]; then if [ -x "$D/now" ]; then x=100755; else x=100644; fi; [ "$x" = "$nm" ] || give changed; fi
  if [ "$(g hash-object --no-filters "$D/now")" != "$nid" ]; then
    # A filter may have hidden something that was written later.
    if g cat-file --filters --path="$path" "$nid" | cmp -s - "$D/now"; then as=filters; else give hidden; fi
  fi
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
  put "$D/put" || fail "kept $N"
fi
mark > "$D/mark"
printf '%s\\n' "$N"
`;

// Puts back what UNDO took: folder path had left. Only over what it left there; "1" says which copies it keeps.
const REDO = `${FILE}
D=$(cd "$1" 2>/dev/null && pwd -P) path=$2 had=$3 left=$4
[ -n "$D" ] || fail gone
lock
[ -f "$D/mark" ] && { [ -z "$had" ] || [ -f "$D/now" ]; } && { [ -z "$left" ] || [ -f "$D/old" ]; } || fail gone
enter "$had"
mark | cmp -s - "$D/mark" || fail changed
if [ -n "$left" ]; then
  [ -f "$b" ] && cmp -s "$D/old" "$b" || fail changed
  mv -- "$b" "$D/was" || fail changed
  cmp -s "$D/old" "$D/was" || { put "$D/was"; fail changed; }
fi
if [ -n "$had" ]; then
  cp -p "$D/now" "$D/back" && put "$D/back" || { [ -z "$left" ] || put "$D/was"; fail changed; }
fi
`;

const SCRIPTS = { snap: SNAP, set: SET, commit: COMMIT, undo: UNDO, redo: REDO };
const QUIET = ["-c", "core.fsmonitor=false", "-c", "core.safecrlf=false", "-c", "core.quotePath=true", "-c", "core.splitIndex=false", "-c", "core.abbrev=40", "-c", "advice.addEmbeddedRepo=false"];

// Runs one of them at `root`. `code`: what it says went wrong ("changed", "staged"…), or null.
export async function script(name, args, { root, on, timeout = 120000 }) {
  const r = await exec("git", [...QUIET, "-c", `alias.apollo-${name}=!f() {${START}${SCRIPTS[name]}\n}; f`, `apollo-${name}`, ...args], { cwd: root, on, timeout });
  return { ok: r.code === 0, out: r.stdout, code: /^apollo:(.*)$/m.exec(r.stderr)?.[1] ?? null, error: r.stderr.trim() };
}
