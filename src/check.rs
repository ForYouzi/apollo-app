//! `apollo-app check-settings`: reads the files a person edits as the window does, and says what does
//! not count. It needs no window, and changes nothing. A mod is checked by `apollo-app check <folder>`.

use crate::{layout::Node, mods, settings};
use serde::de::{Deserialize, Deserializer, Error, Visitor};

#[derive(Default)]
pub struct Checked {
    /// How many files are there.
    pub files: usize,
    /// A file, and why it, or a part of it, does not count.
    pub wrong: Vec<(String, String)>,
    /// What may be a mistake, but not for sure.
    pub notes: Vec<(String, String)>,
}

pub fn run(args: &[String]) -> i32 {
    if !args.is_empty() {
        eprintln!("usage: apollo-app check-settings");
        return 2;
    }
    let checked = look();
    for (file, why) in &checked.wrong {
        println!("{file}: {why}");
    }
    for (file, note) in &checked.notes {
        println!("{file}: note: {note}");
    }
    let count = |n: usize| if n == 1 { "1 file".to_owned() } else { format!("{n} files") };
    let wrong: std::collections::BTreeSet<_> = checked.wrong.iter().map(|(file, _)| file).collect();
    match (checked.files, wrong.len()) {
        (0, _) => println!("There are no settings yet. {} writes them when it opens.", crate::brand::NAME),
        (files, 0) => println!("{} checked, all right.", count(files)),
        (files, wrong) => println!("{} checked, {wrong} with errors.", count(files)),
    }
    i32::from(!wrong.is_empty())
}

/// Everything there is: a file that is missing has its defaults.
pub fn look() -> Checked {
    let mut out = Checked::default();
    out.file("settings.json", settings::check);
    if let Ok(raw) = std::fs::read_to_string(settings::path()) {
        out.notes.extend(unknown(&raw).into_iter().map(|key| ("settings.json".to_owned(), format!("the app has no setting {key:?}"))));
    }
    out.file("keys.json", crate::keys::check);
    out.file("programs.json", |_| crate::programs::load().map(|()| Vec::new()));
    for name in names("themes") {
        out.file(&format!("themes/{name}.json"), |_| Ok(settings::theme_problem(&name).into_iter().collect()));
    }
    for name in names("layouts") {
        out.file(&format!("layouts/{name}.json"), |text| {
            let layout: Node = serde_json::from_str(text).map_err(|e| e.to_string())?;
            let mut wrong: Vec<String> = layout.skipped_options().collect();
            wrong.extend(settings::Settings::compose(&Default::default(), &layout.look, true).problems());
            let gone = crate::window::missing_mods(&name);
            if !gone.is_empty() {
                wrong.push(format!("needs mods that aren't here: {}", gone.join(", ")));
            }
            Ok(wrong)
        });
    }
    out
}

impl Checked {
    fn file(&mut self, file: &str, check: impl FnOnce(&str) -> Result<Vec<String>, String>) {
        let wrong = match std::fs::read_to_string(mods::app_dir().join(file)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => vec![e.to_string()],
            Ok(text) => check(&text).unwrap_or_else(|e| vec![e]),
        };
        self.files += 1;
        let named = format!("{file}: ");
        self.wrong.extend(wrong.into_iter().map(|why| (file.to_owned(), why.strip_prefix(&named).unwrap_or(&why).to_owned())));
    }
}

/// The JSON files of a folder in the app's home, without their ending.
fn names(folder: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(mods::app_dir().join(folder)).into_iter().flatten().flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".json").map(str::to_owned)).collect();
    names.sort();
    names
}

/// What nothing in the app reads: most often a name that is spelled wrong. `worktrees` is the shipped mod's.
fn unknown(text: &str) -> Vec<String> {
    let raw: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let of = |raw: &serde_json::Value, known: &[&str], before: &str| -> Vec<String> {
        raw.as_object().into_iter().flatten().map(|(key, _)| key).filter(|key| !known.contains(&key.as_str())).map(|key| format!("{before}{key}")).collect()
    };
    let mut out = of(&raw, fields::<settings::Person>(), "");
    out.retain(|key| key != "worktrees");
    out.extend(of(&raw["sounds"], fields::<settings::Sounds>(), "sounds."));
    out
}

/// The names a struct has in a file, from serde itself: a new one is known without a list to keep.
fn fields<T: for<'de> Deserialize<'de>>() -> &'static [&'static str] {
    struct Ask<'a>(&'a mut &'static [&'static str]);
    impl<'de> Deserializer<'de> for Ask<'_> {
        type Error = serde::de::value::Error;
        fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
            Err(Self::Error::custom("only asked for its names"))
        }
        fn deserialize_struct<V: Visitor<'de>>(self, _: &'static str, fields: &'static [&'static str], visitor: V) -> Result<V::Value, Self::Error> {
            *self.0 = fields;
            self.deserialize_any(visitor)
        }
        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 char str string bytes byte_buf option unit
            unit_struct newtype_struct seq tuple tuple_struct map enum identifier ignored_any
        }
    }
    let mut fields: &'static [&'static str] = &[];
    let _ = T::deserialize(Ask(&mut fields));
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_nothing_reads_are_told() {
        assert!(fields::<settings::Person>().contains(&"history_mb") && fields::<settings::Sounds>().contains(&"off_for"));
        assert_eq!(unknown(r#"{"zoom":1,"fontsize":14,"worktrees":{"directory":"~/w"},"sounds":{"enabled":true,"finish":"a.mp3"},"layouts":{"main":{"x":1}}}"#), ["fontsize", "sounds.finish"]);
        assert!(unknown("{broken").is_empty() && unknown("{}").is_empty());
    }
}
