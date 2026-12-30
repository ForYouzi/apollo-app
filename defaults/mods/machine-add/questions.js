// What a sign-in terminal asks, and what an SSH failure means. Text in, facts out.

export const shellArg = (text) => /^[a-z0-9_@%+=:,./-]+$/i.test(text) ? text : "'" + text.replace(/'/g, "'\\''") + "'";

// For sh on another machine: $p is the apollo-core there, looked for in the places and the order
// apollo-core itself does when it connects. Empty when there is none: other programs are called apc too.
export const FIND_CORE = `d="$HOME/.local/bin"
for p in "$(command -v apollo-core)" "$d/apollo-core" "$(command -v apc)" "$d/apc" ""; do
  case "$p" in /*) ;; *) continue ;; esac
  v=$([ -x "$p" ] && "$p" --version 2>/dev/null </dev/null) || continue
  case "$v" in *"
"*) continue ;; esac
  printf '%s\\n' "$v" | grep -Eqx 'apollo-core [0-9]+[.][0-9]+[.][0-9]+(-[0-9A-Za-z.-]+)?' && break
done`;

// Text from another machine, safe to show: no control or direction-changing
// characters, no blank lines, a bounded size.
export function shown(text, lines = 6) {
  return String(text ?? "").replace(/[^\P{C}\n]/gu, "").split("\n").map((l) => l.trim()).filter(Boolean)
    .slice(-lines).join("\n").slice(0, 600);
}

// The machine's name in an address, without user and port.
export const hostOf = (target) => target.replace(/^ssh:\/\//, "").replace(/^.*@/, "").replace(/:\d+$/, "");
export const shortened = (name) => name.length <= 30 ? name : `${name.slice(0, 15)}…${name.slice(-12)}`;

const portOf = (target) => target.match(/^[^:[\]]+:(\d+)$/)?.[1];
// apollo-core keeps an address with a port as ssh://; both mean the same machine.
export const sameTarget = (a, b) => a.replace(/^ssh:\/\//, "") === b.replace(/^ssh:\/\//, "");
// The command a person types for an address: ssh knows ssh://host:port, but not host:port.
export function sshCommand(target) {
  const port = portOf(target);
  return port ? `ssh -p ${port} ${shellArg(target.slice(0, -port.length - 1))}` : `ssh ${shellArg(target)}`;
}

// How ssh reaches a machine, from what people paste: `ssh -p 2222 sam@lisbon` too.
export function address(text) {
  const words = text.trim().split(/\s+/);
  if (words[0] !== "ssh" || words.length === 1) return text.trim();
  let host = null, port = null, user = null;
  for (let i = 1; i < words.length; i++) {
    const option = words[i].match(/^-([pl])(.*)$/);
    if (option) {
      const value = option[2] || words[++i];
      if (option[1] === "p") port = value; else user = value;
    } else if (words[i].startsWith("-") || host) return null; // Another option, or a command to run there.
    else host = words[i];
  }
  if (!host) return null;
  if (user && !host.includes("@")) host = `${user}@${host}`;
  return port ? `${host}:${port}` : host;
}

// Lines ssh and apollo-core print themselves around a question.
const OURS = [
  /^The authenticity of host .+ can't be established\.$/, /^\S+ key fingerprint is:? .+$/, /^This key is not known by any other names\.?$/,
  /^This host key is known by the following other names\/addresses:$/, /^\S+known_hosts\d?:\d+: .+$/, /^(No m|M)atching host key fingerprint found in DNS\.$/,
  /^Are you sure you want to continue connecting /, /^Warning: Permanently added .+ to the list of known hosts\.$/,
  /^Enter passphrase for /, /^Enter PIN for /, /^Confirm user presence for key /, /^\*\* (WARNING: connection is not using a post-quantum|This session may be vulnerable|The server may need to be upgraded)/,
];

// The question a screen ends with, or null. Only forms OpenSSH and apollo-core are known to use:
// anything else is the person's to read. `text` is their own wording; `from` is the first line
// since the last answer.
export function question(screen, { from = 0, marked = true } = {}) {
  const lines = screen.split("\n").slice(from).map((l) => l.trim()).filter(Boolean);
  const text = shown(lines.at(-1), 1);
  const offer = text.match(/^.+ has (no apc|an apc too old to talk to)\. Copy this apc \(.+\) there\? \[Y\/n\]$/);
  if (offer) return { kind: "offer", text, outdated: offer[1] !== "no apc" };
  // These are about this computer, so a server must not be able to pose them: nothing it wrote may
  // be around, and ssh must mark a server's own questions with (user@host), as OpenSSH 9 does.
  const ours = lines.every((l) => OURS.some((known) => known.test(l)) && !/\([^\s()]+@[^\s()]+\)/.test(l));
  if (/^Are you sure you want to continue connecting \(yes\/no(\/\[fingerprint\])?\)\?$/.test(text)) {
    const key = lines.map((l) => l.match(/^(\S+) key fingerprint is:? ((?:SHA256|MD5):\S+?)\.?$/)).findLast(Boolean);
    return ours && key ? { kind: "trust", text, algorithm: key[1], fingerprint: key[2] } : null;
  }
  const passphrase = text.match(/^Enter passphrase for (?:key )?['"]?(.+?)['"]?:$/);
  if (passphrase) return ours && marked ? { kind: "passphrase", text, key: passphrase[1] } : null;
  if (/^Enter PIN for .+:$/.test(text)) return ours && marked ? { kind: "pin", text } : null;
  if (/^Confirm user presence for key /.test(text)) return ours && marked ? { kind: "touch", text } : null;
  if (/\bpassword(?: for [^:]+)?:$/i.test(text)) return { kind: "password", text };
  // A menu ("Passcode or option (1-3):") needs what is above it, so it is for the terminal.
  if (/\b(code|passcode|otp|token)\b[^:]*:$/i.test(text) && !/\boption\b/i.test(text)) return { kind: "code", text };
  return null;
}

// What went wrong, in plain words, and what to do about it. `command` is one to run in a terminal.
export function explain(error, target) {
  const has = (...texts) => texts.some((t) => error.includes(t));
  const name = hostOf(target), host = shortened(name);
  if (has("REMOTE HOST IDENTIFICATION HAS CHANGED")) {
    const named = error.match(/ssh-keygen .*-R ['"]?([^\s'"]+)/)?.[1] ?? (portOf(target) ? `[${name}]:${portOf(target)}` : name);
    return {
      changed: true, title: `The identity of ${host} has changed`,
      hint: "It was reinstalled, or someone is in between. Apollo did not connect. If you know why it changed, run this in a terminal, then try again:",
      command: `ssh-keygen -R ${shellArg(named)}`,
    };
  }
  if (has("Host key verification failed")) return { title: `${host} is not trusted yet`, hint: "Nothing was sent to it." };
  if (has("Too many authentication failures")) return { title: `${host} refused the sign-in`, hint: "Your SSH agent offered too many keys. Choose one with IdentityFile and IdentitiesOnly in ~/.ssh/config." };
  if (has("Permission denied", "wants a login", "authentication to", "logging in to")) return { title: `${host} did not accept the sign-in`, hint: "Check the user name, and the password or key." };
  if (has("Could not resolve hostname")) return { title: `Can't find ${host}`, hint: "Check the name. If it needs a VPN, check that it is on." };
  if (has("Connection refused")) return { title: `${host} does not accept SSH`, hint: "The machine answers, but its SSH server is off or on another port." };
  if (has("timed out", "No route to host", "unreachable", "Network is down", "no answer within")) return { title: `${host} does not answer`, hint: "Check that it is on and that you can reach its network." };
  const last = shown(error, 3).replace(/^error: /gm, "");
  return { title: `Couldn't connect to ${host}`, hint: last || "It closed the connection without saying why." };
}
