//! Links to files on another machine. Its core says which of the spellings under the pointer
//! are there; nothing on this computer is looked at.

use super::{Candidate, Resolution, Target, handler_file_uri, has_scheme, percent_decode, without_place, without_suffix};
use std::collections::HashMap;
use std::path::Path;

/// Prints a line for each path given after the terminal's folder: `d` or `f` and where it is, or `n`.
/// The paths are arguments, never part of the script: a program chose them.
pub const PROBE: &str = r#"unset CDPATH; here=$1; shift
for p do
  case $p in
    '~'|'$HOME') f=$HOME ;;
    '~/'*) f=$HOME/${p#??} ;;
    '$HOME/'*) f=$HOME/${p#??????} ;;
    '$PWD') f=$here ;;
    '$PWD/'*) f=$here/${p#?????} ;;
    '$'*) f= ;;
    /*) f=$p ;;
    *) f=${here:+$here/$p} ;;
  esac
  # After a symlink, `..` is its target's parent, as for every program that opens the path.
  case $f in *..*) as=-P ;; *) as=-L ;; esac
  if [ -z "$f" ]; then echo n
  elif [ -d "$f" ]; then d=$(cd $as -- "$f" 2>/dev/null && pwd $as) || d=$f; printf 'd %s\n' "$d"
  elif [ -e "$f" ]; then d=${f%/*}; d=$(cd $as -- "${d:-/}" 2>/dev/null && pwd $as) || d=${f%/*}; printf 'f %s/%s\n' "${d%/}" "${f##*/}"
  else echo n
  fi
done"#;

/// What to look for on the machine: the text itself, then without the place or period at its end.
fn spellings(candidate: &Candidate) -> Vec<String> {
    let both = |text: &str, bare: &str| {
        let mut all = vec![text.to_owned()];
        if bare != text { all.push(bare.to_owned()); }
        all
    };
    match candidate {
        // `ls --hyperlink` and others there write their own host's name.
        Candidate::Link(raw, _) if has_scheme(raw) => handler_file_uri(raw).map_or_else(Vec::new, |(_, path)| {
            both(path, without_place(path)).iter().filter_map(|path| String::from_utf8(percent_decode(path)?).ok()).filter(|path| path.starts_with('/')).collect()
        }),
        Candidate::Link(raw, _) | Candidate::Path(raw) | Candidate::Fallback(raw, _) => both(raw, without_suffix(raw)),
        Candidate::Missing(_) => Vec::new(),
    }
}

/// Resolves what is under the pointer on `machine`. `ask` runs a program there and returns what it
/// printed; `None` (no such shell, no answer) means no path is there.
pub fn resolve(candidates: &[Candidate], cwd: Option<&Path>, machine: &str, ask: impl FnOnce(Vec<String>) -> Option<String>) -> HashMap<Candidate, Resolution> {
    let mut asked: Vec<String> = Vec::new();
    for text in candidates.iter().flat_map(spellings) {
        if !text.contains(['\n', '\0']) && !asked.contains(&text) { asked.push(text); }
    }
    let mut found = HashMap::new();
    if !asked.is_empty() {
        let here = cwd.map(|cwd| cwd.to_string_lossy().into_owned()).unwrap_or_default();
        let argv = ["sh", "-c", PROBE, "sh", &here].into_iter().map(str::to_owned).chain(asked.iter().cloned()).collect();
        let said = ask(argv).unwrap_or_default();
        for (text, line) in asked.iter().zip(said.lines()) {
            if let Some((kind @ ("d" | "f"), path)) = line.split_once(' ') {
                found.insert(text.clone(), Target::Remote { machine: machine.to_owned(), path: path.to_owned(), folder: kind == "d" });
            }
        }
    }
    candidates.iter().map(|candidate| {
        let native = match candidate {
            Candidate::Link(raw, _) if has_scheme(raw) && handler_file_uri(raw).is_none() => Some(Target::Url(raw.clone())),
            _ => spellings(candidate).iter().find_map(|text| found.get(text).cloned()),
        };
        // Checked there, like a WSL file: this computer has no say in it.
        (candidate.clone(), Resolution { native, guest: true, guest_file: None })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn paths_are_found_where_the_terminal_is() {
        let root = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("apollo-remote-links-{}", std::process::id()));
        for dir in ["home/proj/src", "home/with space"] { std::fs::create_dir_all(root.join(dir)).unwrap(); }
        for file in ["home/proj/src/main.rs", "home/$(touch pwned)", "home/it's"] { std::fs::write(root.join(file), "").unwrap(); }
        std::fs::create_dir_all(root.join("far/deep")).unwrap();
        std::os::unix::fs::symlink(root.join("far/deep"), root.join("home/link")).unwrap();
        let (home, cwd) = (root.join("home"), root.join("home/proj"));
        let at = |rest: &str| home.join(rest).to_str().unwrap().to_owned();
        let look = |candidates: &[Candidate]| resolve(candidates, Some(&cwd), "devbox", |argv| {
            let out = std::process::Command::new(&argv[0]).args(&argv[1..]).env("HOME", &home).current_dir(&root).output().unwrap();
            assert!(out.stderr.is_empty(), "{out:?}");
            Some(String::from_utf8(out.stdout).unwrap())
        });
        let there = |path: String, folder: bool| Some(Target::Remote { machine: "devbox".into(), path, folder });
        for (text, expected) in [
            ("~/proj", there(at("proj"), true)),
            ("~", there(home.to_str().unwrap().into(), true)),
            ("$HOME/proj/src/", there(at("proj/src"), true)),
            ("src/main.rs", there(at("proj/src/main.rs"), false)),
            ("./src/../src/main.rs:12:3", there(at("proj/src/main.rs"), false)),
            ("$PWD/src/main.rs.", there(at("proj/src/main.rs"), false)),
            ("../with space", there(at("with space"), true)),
            ("~/it's", there(at("it's"), false)),
            ("~/$(touch pwned)", there(at("$(touch pwned)"), false)),
            ("~/link", there(at("link"), true)),
            ("~/link/..", there(root.join("far").to_str().unwrap().into(), true)),
            ("src/gone.rs", None),
            ("$SECRET/x", None),
            ("; touch pwned", None),
        ] {
            let candidate = Candidate::Path(text.into());
            assert_eq!(look(std::slice::from_ref(&candidate))[&candidate].native, expected, "{text}");
        }
        assert!(!root.join("pwned").exists() && !cwd.join("pwned").exists());
        // Several at once, and links with an address. `file:` names a file on that machine.
        let all = [
            Candidate::Path("src/gone.rs".into()), Candidate::Path("src".into()),
            Candidate::Link("https://example.com/a".into(), false),
            Candidate::Link(format!("file://hawk{}", at("with%20space")), false),
            Candidate::Missing("src".into()),
        ];
        let found = look(&all);
        let natives: Vec<_> = all.iter().map(|c| found[c].native.clone()).collect();
        assert_eq!(natives, [None, there(at("proj/src"), true), Some(Target::Url("https://example.com/a".into())), there(at("with space"), true), None]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_machine_that_does_not_answer_has_no_paths_but_web_links_work() {
        let (path, url) = (Candidate::Path("~/proj".into()), Candidate::Link("https://example.com".into(), false));
        let found = resolve(&[path.clone(), url.clone()], None, "devbox", |_| None);
        assert_eq!(found[&path].native, None);
        assert_eq!(found[&url].native, Some(Target::Url("https://example.com".into())));
        // Only a web link: the machine is not asked.
        resolve(&[url], None, "devbox", |_| panic!("asked"));
    }
}
