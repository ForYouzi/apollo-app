// What Changes does with git, as small shell scripts that git itself runs (`git -c alias.…='!…'`): that
// works the same here, on another machine and on Windows, where git brings its own shell.
//
// A snapshot is a git tree of everything in the working folder. What is on screen, what is compared,
// committed and taken back is always named by snapshots and content ids, never read again from files an
// agent may be writing.
import { exec } from "herdr";

const START = `
export LC_ALL=C GIT_OPTIONAL_LOCKS=0
here() { git rev-parse --git-path "$1"; }
fail() { printf 'apollo:%s\\n' "$1" >&2; exit 1; }
T=$(mktemp "\${TMPDIR:-/tmp}/apollo-index.XXXXXX") || exit 1
trap 'rm -f "$T" "$T".*' EXIT
E=$(git hash-object -t tree --stdin </dev/null)
`;

// The working folder as a tree, made in a copy of the index: the person's own one is not touched. Files that
// aren't tracked are left out when they are huge (20 MB) or a repository of their own.
const SNAP = `
S=$1
I=$(here index); if [ -f "$I" ]; then cp -p "$I" "$T"; else rm -f "$T"; fi # Its time says which files git must look into.
H=$(git rev-parse -q --verify HEAD) || H=
(
  export GIT_INDEX_FILE="$T"
  printf ':/\\0' > "$T.paths"
  git ls-files -z -o --exclude-standard | xargs -0 sh -c 'for f do case $f in */) printf ":(exclude,top,literal)%s\\0" "\${f%/}" >> "$0";; *) printf "./%s\\0" "$f";; esac; done' "$T.paths" |
    xargs -0 sh -c '[ $# -eq 0 ] || find "$@" -prune -type f -size +20480k' _ | while IFS= read -r f; do printf ':(exclude,top,literal)%s\\0' "\${f#./}"; done > "$T.big"
  cat "$T.big" >> "$T.paths"
  git add -A --ignore-errors --pathspec-from-file="$T.paths" --pathspec-file-nul 2> "$T.err"
  git write-tree > "$T.tree" 2>> "$T.err" || { cat "$T.err" >&2; exit 1; }
) || exit 1
W=$(cat "$T.tree")
B= N=
if [ -n "$H" ]; then
  for n in refs/remotes/origin/HEAD refs/remotes/origin/main refs/remotes/origin/master refs/heads/main refs/heads/master; do
    b=$(git merge-base HEAD "$n" 2>/dev/null) || continue
    if [ "$b" != "$H" ]; then B=$b; N=$(git rev-parse --abbrev-ref "$n"); fi
    break
  done
fi
if [ -n "$S" ]; then git cat-file -e "$S^{tree}" 2>/dev/null || S=; fi
printf '%s\\n' "$H" "$W" "$B" "$N" "$E" "$S"
for from in "\${H:-$E}" "$S" "$B"; do
  echo =
  [ -z "$from" ] || git diff-tree -r --raw --no-abbrev --no-renames "$from" "$W"
done
echo .
`;

// A tree with one file set to what it was on screen (mode 000000: removed): tree path mode id.
const SET = `
export GIT_INDEX_FILE="$T"; rm -f "$T"
git read-tree "$1" || exit 1
if [ "$3" = 000000 ]; then git update-index --force-remove -- "$2"; else git update-index --add --replace --cacheinfo "$3,$4,$2"; fi || exit 1
git write-tree
`;

// Commits what is in a snapshot: head tree all|some message paths…. The files on disk are not read, so what an
// agent wrote since stays uncommitted. Prints a line when a hook changed what was committed.
const COMMIT = `
H=$1 W=$2 HOW=$3 M=$4; shift 4
F=\${H:-$E}
[ "$(git rev-parse -q --verify HEAD || :)" = "$H" ] || fail moved
for f in MERGE_HEAD CHERRY_PICK_HEAD REVERT_HEAD rebase-merge rebase-apply; do [ ! -e "$(here $f)" ] || fail busy; done
[ -z "$(git ls-files -u)" ] || fail conflict
entries() { awk -F '\\t' '{ split($1, a, " "); print a[2] " " a[4] "\\t" $2 }'; }
staged() { git diff-index --cached --raw --no-abbrev --no-renames "$F" | sort; }
git --literal-pathspecs diff-tree -r --raw --no-abbrev --no-renames "$F" "$W" -- "$@" | entries > "$T.info"
[ -s "$T.info" ] || fail nothing
staged > "$T.before"
if [ "$HOW" = some ]; then
  cut -f 2 "$T.info" | sort > "$T.these"
  cut -f 2 "$T.before" | sort > "$T.staged"
  git diff-index --cached --name-only --no-renames "$W" | sort | comm -12 - "$T.staged" | comm -12 - "$T.these" > "$T.partly"
  [ ! -s "$T.partly" ] || fail "partly $(head -n 1 "$T.partly")"
fi
X=$(
  export GIT_INDEX_FILE="$T"; rm -f "$T"
  git read-tree "$F" && git update-index --add --replace --index-info < "$T.info" && git write-tree
) || exit 1
GIT_INDEX_FILE="$T" git commit -q -m "$M" >&2 || exit 1
C=$(git rev-parse HEAD) P=$(git rev-parse -q --verify HEAD^ || :)
if [ "$P" != "$H" ]; then git update-ref HEAD "$P" "$C"; fail moved; fi
[ "$(git rev-parse 'HEAD^{tree}')" = "$X" ] || echo hook
# The person's own index gets what was committed, except where someone staged something meanwhile.
for try in 1 2 3 4 5; do
  staged > "$T.after"
  comm -13 "$T.before" "$T.after" | cut -f 2 | sort -u > "$T.new"
  git diff-tree -r --raw --no-abbrev --no-renames "$F" HEAD | entries | awk -F '\\t' 'FILENAME == ARGV[1] { skip[$0] = 1; next } !($2 in skip)' "$T.new" - | git update-index --add --replace --index-info && break
  sleep 0.2
done
`;

// Takes a file back to another content: head tree path oldmode oldid newmode newid patch name. With a patch, only that
// change. The file is moved away first and looked at there, so nothing written meanwhile can be lost.
// Prints the folder that keeps what it was.
const UNDO = `
H=$1 W=$2 path=$3 om=$4 oid=$5 nm=$6 nid=$7 patch=$8 F=\${1:-$E}
p="./$path"
[ "$(git rev-parse -q --verify HEAD || :)" = "$H" ] || fail moved
[ -z "$(git --literal-pathspecs ls-files -u -- "$path")" ] || fail conflict
git --literal-pathspecs diff-index --cached --quiet "$F" -- "$path" || fail staged
case "$om/$nm" in 100???/100???|000000/100???|100???/000000) ;; *) fail kind;; esac
D=$(here apollo-undo)/$9
mkdir -p "$D" || exit 1
there() { [ -e "$p" ] || [ -L "$p" ]; }
put() { if ln "$1" "$p" 2>/dev/null; then rm -f "$1"; elif there; then return 1; else mv -- "$1" "$p"; fi; }
give() { there && fail "kept $D"; mv -- "$D/now" "$p"; rm -rf "$D"; fail "$1"; }
as=plain
if [ "$nm" = 000000 ]; then
  if there; then rm -rf "$D"; fail changed; fi
else
  if [ -L "$p" ] || [ ! -f "$p" ]; then rm -rf "$D"; fail changed; fi
  mv -- "$p" "$D/now" || { rm -rf "$D"; fail changed; }
  [ "$(git hash-object --path="$path" "$D/now")" = "$nid" ] || give changed
  if [ "$(git config --bool core.filemode)" != false ]; then if [ -x "$D/now" ]; then x=100755; else x=100644; fi; [ "$x" = "$nm" ] || give changed; fi
  if [ "$(git hash-object --no-filters "$D/now")" != "$nid" ]; then
    if git cat-file --filters --path="$path" "$nid" | cmp -s - "$D/now"; then as=filters; else as=mixed; fi
  fi
fi
if [ -n "$patch" ]; then
  [ "$as" != mixed ] || give endings
  oid=$(export GIT_INDEX_FILE="$T"; rm -f "$T"; git read-tree "$W" && printf '%s' "$patch" | git apply --cached -R --whitespace=nowarn - 2>/dev/null && git --literal-pathspecs ls-files -s -- "$path" | cut -d ' ' -f 2)
  [ -n "$oid" ] || give changed
  om=$nm
fi
if [ "$om" != 000000 ]; then
  if [ "$as" = plain ] && [ "$nm" != 000000 ]; then git cat-file blob "$oid" > "$D/old"; else git cat-file --filters --path="$path" "$oid" > "$D/old"; fi || give changed
  # It keeps the file's own permissions, but for the one git knows.
  if [ -f "$D/now" ]; then cp -p "$D/now" "$D/put"; cat "$D/old" > "$D/put"; else cp "$D/old" "$D/put"; fi
  if [ "$om" = 100755 ]; then chmod +x "$D/put"; else chmod -x "$D/put"; fi
  mkdir -p "$(dirname "$p")"
  put "$D/put" || fail "kept $D"
fi
printf '%s\\n' "$D"
`;

// Puts back what UNDO took: folder path. Only over what it left there.
const REDO = `
D=$1 p="./$2"
there() { [ -e "$p" ] || [ -L "$p" ]; }
put() { if ln "$1" "$p" 2>/dev/null; then rm -f "$1"; elif there; then return 1; else mv -- "$1" "$p"; fi; }
if [ -f "$D/old" ]; then
  [ ! -L "$p" ] && cmp -s "$D/old" "$p" || fail changed
  mv -- "$p" "$D/was" || fail changed
  cmp -s "$D/old" "$D/was" || { put "$D/was"; fail changed; }
else
  there && fail changed
fi
if [ -f "$D/now" ]; then
  mkdir -p "$(dirname "$p")"; cp -p "$D/now" "$D/put"
  put "$D/put" || fail changed
fi
rm -f "$D/was"
`;

const SCRIPTS = { snap: SNAP, set: SET, commit: COMMIT, undo: UNDO, redo: REDO };
const QUIET = ["-c", "core.fsmonitor=false", "-c", "core.safecrlf=false", "-c", "core.quotePath=true", "-c", "advice.addEmbeddedRepo=false"];

// Runs one of them at `root`. `code`: what it says went wrong ("changed", "staged"…), or null.
export async function script(name, args, { root, on, timeout = 120000 }) {
  const r = await exec("git", [...QUIET, "-c", `alias.apollo-${name}=!f() {${START}${SCRIPTS[name]}\n}; f`, `apollo-${name}`, ...args], { cwd: root, on, timeout });
  return { ok: r.code === 0, out: r.stdout, code: /^apollo:(.*)$/m.exec(r.stderr)?.[1] ?? null, error: r.stderr.trim() };
}
