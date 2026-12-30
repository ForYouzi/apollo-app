# What on-app and on-wsl do with the real app, sourced by them. They define `app` and `apc`: the
# commands, each in the folders of the test; and `program`, which opens the window.
# shellcheck shell=bash disable=SC2154,SC2119,SC2120
pid=''

until_so() { # what, command
  local what=$1 _
  shift
  for _ in $(seq 120); do "$@" >/dev/null 2>&1 && return 0; sleep 0.5; done
  echo "never: $what" >&2
  exit 1
}

runs() { [[ -n $pid ]] && kill -0 "$pid" 2>/dev/null; }
gone() { ! runs; }

# Another start only brings the window of the first to the front, and ends.
start() {
  "${own[@]}" "$program" >>"$log" 2>&1 </dev/null &
  local new=$!
  if runs; then wait "$new"; else pid=$new; fi
  until_so "the window answers" app status
}

# What a person sees: spaces, tabs and their programs. $1: the answer of `apollo-app ls`, default now.
shown() {
  { if [[ -n ${1:-} ]]; then cat "$1"; else app ls; fi; } |
    jq -S '[.spaces[] | {id, name, folder, active, tabs: [.tabs[] | {id, name, active, terminals: [.terminals[] | {terminal, pane}]}]}]'
}
same() { [[ $(shown) == "$before" ]]; }

# Keys go through the window, as typed there: once its view is on the terminal.
types() {
  local key
  for key in "$@"; do until_so "$key typed" app "do" terminal.send_key --keys "$key"; done
}
says() { apc read "$1" | tr -d '\r' | grep -x "$2" >/dev/null; } # Not -q: that would end apc.
shell_of() { apc get "$1" --json | jq .pid | tr -d '\r'; }
