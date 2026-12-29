// APOLLO: built-in pure-Rust syntax highlighting for script editors, adapted from Base's showcase.
use std::{
    collections::HashMap,
    num::NonZeroUsize,
    ops::Range,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui::{Context, HighlightStyle, SharedString, Window};
use gpui_base::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, Rope,
};
use syntect::{
    parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet},
    util::LinesWithEndings,
};

/// The syntax definitions, shared by every highlighter. Each language used compiles its patterns
/// into them, some 10 MB apiece that syntect never frees, so a set nothing used for `KEPT` is let
/// go. The next use loads it again: a few tens of milliseconds, less than colouring a file takes.
struct Syntaxes {
    set: Option<Arc<SyntaxSet>>,
    used: Instant,
}

static SYNTAXES: Mutex<Option<Syntaxes>> = Mutex::new(None);
const KEPT: Duration = Duration::from_secs(20);

fn syntaxes() -> Arc<SyntaxSet> {
    let mut held = SYNTAXES.lock().unwrap_or_else(|e| e.into_inner());
    let watched = held.as_ref().is_some_and(|held| held.set.is_some());
    let syntaxes = held.get_or_insert_with(|| Syntaxes { set: None, used: Instant::now() });
    syntaxes.used = Instant::now();
    let set = syntaxes
        .set
        .get_or_insert_with(|| Arc::new(SyntaxSet::load_defaults_newlines()))
        .clone();
    if !watched {
        std::thread::spawn(|| {
            while let Some(left) = release_syntaxes(KEPT) {
                std::thread::sleep(left);
            }
        });
    }
    set
}

/// Lets the set go when nothing used it for `idle`; otherwise, how long until then.
fn release_syntaxes(idle: Duration) -> Option<Duration> {
    let mut held = SYNTAXES.lock().unwrap_or_else(|e| e.into_inner());
    let syntaxes = held.as_mut()?;
    if let Some(left) = idle.checked_sub(syntaxes.used.elapsed()).filter(|left| !left.is_zero()) {
        return Some(left);
    }
    let set = syntaxes.set.take();
    drop(held);
    drop(set);
    // The allocator keeps freed pages for later; hand these back.
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
        }
        // SAFETY: A null zone means every zone, and a zero goal as much as possible.
        unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
    }
    None
}

/// A small, WASM-compatible example adapter for Base's parser-independent
/// highlighting API. Syntect identifies scopes; the application-owned resolver
/// supplies all colors and font styles.
pub(crate) struct SyntectHighlighter {
    language: SharedString,
    /// The syntax's name in the set, which may be loaded again between two uses.
    syntax: String,
    /// Non-overlapping highlights, ordered by start offset.
    highlights: Vec<(Range<usize>, &'static str)>,
    fold_ranges: Vec<FoldRange>,
    /// Scope ids are cheap to compare but expensive to stringify, so remember
    /// the semantic name each one maps to.
    semantic_names: HashMap<Scope, Option<&'static str>>,
}

const MAX_TOKENS_PER_LINE: usize = 8192;

impl SyntectHighlighter {
    pub(crate) fn new(language: &str) -> Option<Self> {
        let syntax = find_syntax(&syntaxes(), language)?.name.clone();

        Some(Self {
            language: language.to_owned().into(),
            syntax,
            highlights: Vec::new(),
            fold_ranges: Vec::new(),
            semantic_names: HashMap::new(),
        })
    }

    fn push_highlight(&mut self, range: Range<usize>, scopes: &ScopeStack) {
        if range.is_empty() {
            return;
        }

        let markdown = self.syntax == "Markdown";
        let mut names = scopes.scopes.iter().rev().filter_map(|scope| {
            *self
                .semantic_names
                .entry(*scope)
                .or_insert_with(|| semantic_name(*scope, markdown))
        });
        let mut name = names.next();
        // URL escapes and separators have their own nested scopes.
        if markdown && name != Some("link") && names.any(|outer| outer == "link") {
            name = Some("link");
        }
        if let Some(name) = name {
            // Syntect splits a Markdown URL at each path separator.
            if name == "link"
                && let Some((previous, "link")) = self.highlights.last_mut()
                && previous.end == range.start
            {
                previous.end = range.end;
            } else {
                self.highlights.push((range, name));
            }
        }
    }

    fn reparse(&mut self, text: &str) {
        let set = syntaxes();
        let Some(syntax) = set.find_syntax_by_name(&self.syntax) else { return };
        let mut parser = ParseState::new(syntax);
        let mut lines = Vec::new();
        let mut base = 0;
        self.highlights.clear();

        let limit = NonZeroUsize::new(MAX_TOKENS_PER_LINE);
        for line in LinesWithEndings::from(text) {
            if let Ok(parsed) = parser.parse_line_with_limit(line, &set, limit) {
                // Corrections are one-based since the last reset. Later replays win.
                for (number, ops) in parsed.replayed {
                    if let Some(index) = number.checked_sub(1)
                        && let Some((_, previous)) = lines.get_mut(base + index)
                    {
                        *previous = Some(ops);
                    }
                }
                lines.push((line.len(), Some(parsed.ops)));
            } else {
                lines.push((line.len(), None));
                parser = ParseState::new(syntax);
                base = lines.len();
            }
        }

        let mut scopes = ScopeStack::new();
        let mut offset = 0;
        for (len, ops) in lines {
            if let Some(ops) = ops {
                let mut cursor = 0;
                for (index, operation) in ops {
                    self.push_highlight(offset + cursor..offset + index, &scopes);
                    let _ = scopes.apply(&operation);
                    cursor = index;
                }
                self.push_highlight(offset + cursor..offset + len, &scopes);
            } else {
                scopes = ScopeStack::new();
            }
            offset += len;
        }
    }
}

/// APOLLO: how one part of a `SelectableText` is drawn.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RunStyle {
    color: Option<String>,
    background: Option<String>,
    underline: Option<String>,
}

/// APOLLO: a script's `[start, end, style]` runs, in UTF-16 offsets, as GPUI wants them.
pub(crate) fn text_runs(text: &str, runs: &str) -> Result<Vec<(Range<usize>, HighlightStyle)>, String> {
    let runs: Vec<(usize, usize, RunStyle)> = serde_json::from_str(runs).map_err(|e| format!("SelectableText runs are [start, end, {{ color?, background?, underline? }}]: {e}"))?;
    let color = |c: Option<String>| c.map(|c| crate::value::Bridged::Str(c).as_color().map_err(|e| e.to_string())).transpose();
    let (mut out, mut chars, mut units) = (Vec::with_capacity(runs.len()), text.char_indices().peekable(), 0);
    // An offset inside a character moves to its end, and one past the text stops there.
    let mut byte = |unit: usize| {
        while units < unit && let Some((_, ch)) = chars.next() { units += ch.len_utf16(); }
        chars.peek().map_or(text.len(), |(at, _)| *at)
    };
    let mut last = 0;
    for (start, end, style) in runs {
        if start < last || end < start { return Err(format!("SelectableText runs must be in order and apart, but [{start}, {end}] follows {last}")); }
        last = end;
        let range = byte(start)..byte(end);
        if range.is_empty() { continue; }
        let underline = color(style.underline)?.map(|color| gpui::UnderlineStyle { color: Some(color), thickness: gpui::px(1.), wavy: false });
        out.push((range, HighlightStyle { color: color(style.color)?, background_color: color(style.background)?, underline, ..Default::default() }));
    }
    Ok(out)
}

/// APOLLO: longer lines are data, not code, and would keep the highlighter busy for seconds.
const LONGEST_LINE: usize = 5_000;

/// APOLLO: the named parts of a text, `(start, end, name)` in UTF-16 offsets, in order.
/// Nothing for a language it does not know. Slow for a long text: call it off the UI thread.
pub fn highlight(language: &str, text: &str) -> Vec<(usize, usize, &'static str)> {
    let Some(mut highlighter) = SyntectHighlighter::new(language) else { return Vec::new() };
    if text.lines().any(|line| line.len() > LONGEST_LINE) {
        // Blank lines of the same size, so that the others keep their colors and places.
        highlighter.reparse(&LinesWithEndings::from(text).map(|line| {
            if line.len() <= LONGEST_LINE { return line.to_owned(); }
            let code = line.trim_end_matches('\n').len();
            format!("{}{}", " ".repeat(code), &line[code..])
        }).collect::<String>());
    } else {
        highlighter.reparse(text);
    }
    let (mut out, mut at, mut units) = (Vec::<(usize, usize, &'static str)>::new(), 0, 0);
    for (range, name) in &highlighter.highlights {
        units += text[at..range.start].encode_utf16().count();
        let start = units;
        units += text[range.clone()].encode_utf16().count();
        at = range.end;
        match out.last_mut() {
            Some(last) if last.1 == start && last.2 == *name => last.1 = units,
            _ => out.push((start, units, name)),
        }
    }
    out
}

fn find_syntax<'a>(set: &'a SyntaxSet, language: &str) -> Option<&'a SyntaxReference> {
    set.find_syntax_by_token(language)
        .or_else(|| set.find_syntax_by_extension(language))
}

impl InputHighlighter for SyntectHighlighter {
    fn language(&self) -> SharedString {
        self.language.clone()
    }

    fn update(
        &mut self,
        _edit: Option<InputEdit>,
        text: &Rope,
        folding: bool,
        _window: &mut Window,
        _cx: &mut Context<EditorState>,
    ) {
        // `syntect` has no incremental mode, so the whole document is reparsed.
        // Read the rope once and reuse that string for folding too.
        let text = text.to_string();
        self.reparse(&text);
        self.fold_ranges = if folding {
            brace_fold_ranges(&text)
        } else {
            Vec::new()
        };
    }

    fn styles(
        &self,
        range: &Range<usize>,
        resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        resolve_styles(&self.highlights, range, resolver)
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        self.fold_ranges.clone()
    }

    fn fold_ranges_for_edit(&self, _: Range<usize>, _: &Rope) -> Vec<FoldRange> {
        self.fold_ranges.clone()
    }
}

/// Turn the highlights overlapping `range` into gap-free style runs.
///
/// `highlights` is ordered and non-overlapping, so the first candidate is found
/// by binary search instead of scanning the whole document on every frame.
fn resolve_styles(
    highlights: &[(Range<usize>, &'static str)],
    range: &Range<usize>,
    resolver: &dyn HighlightStyleResolver,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let first = highlights.partition_point(|(highlight, _)| highlight.end <= range.start);
    let mut runs = Vec::new();
    let mut cursor = range.start;

    for (highlight_range, name) in &highlights[first..] {
        if highlight_range.start >= range.end {
            break;
        }

        let start = highlight_range.start.max(range.start);
        let end = highlight_range.end.min(range.end);
        if start >= end || end <= cursor {
            continue;
        }
        if cursor < start {
            runs.push((cursor..start, HighlightStyle::default()));
        }
        runs.push((start..end, resolver.style(name).unwrap_or_default()));
        cursor = end;
    }

    if cursor < range.end {
        runs.push((cursor..range.end, HighlightStyle::default()));
    }
    runs
}

fn semantic_name(scope: Scope, markdown: bool) -> Option<&'static str> {
    let scope = scope.build_string();
    // Other grammars, including reStructuredText, use the same markup prefixes.
    if markdown && let Some(name) = markup_name(&scope) {
        return Some(name);
    }
    let name = if scope.starts_with("comment") || scope.starts_with("punctuation.definition.comment") {
        "comment"
    } else if scope.starts_with("constant.character.escape") {
        "string.escape"
    } else if scope.starts_with("string") || scope.starts_with("punctuation.definition.string") {
        "string"
    } else if scope.starts_with("constant.numeric") {
        "number"
    } else if scope.starts_with("constant.language.boolean") {
        "boolean"
    } else if scope.starts_with("keyword.operator") {
        "operator"
    } else if scope.starts_with("keyword") || scope.starts_with("storage") {
        "keyword"
    } else if scope.starts_with("entity.name.function") || scope.starts_with("support.function") {
        "function"
    } else if scope.starts_with("entity.name.type")
        || scope.starts_with("entity.name.class")
        || scope.starts_with("support.type")
    {
        "type"
    } else if scope.starts_with("variable") {
        "variable"
    } else if scope.starts_with("constant") {
        "constant"
    } else if scope.starts_with("punctuation") {
        "punctuation"
    } else {
        return None;
    };
    Some(name)
}

/// APOLLO: Markdown's scopes, so a Markdown editor shows its structure. A marker
/// (`#`, `**`, a list bullet) takes its construct's name rather than
/// `punctuation`, the way VS Code colors it. Lists and links name only their
/// marker and URL: the list item's own text stays plain.
fn markup_name(scope: &str) -> Option<&'static str> {
    const NAMES: &[(&[&str], &str)] = &[
        (
            &["markup.heading", "punctuation.definition.heading"],
            "heading",
        ),
        (&["markup.bold", "punctuation.definition.bold"], "strong"),
        (
            &["markup.italic", "punctuation.definition.italic"],
            "emphasis",
        ),
        (&["markup.raw", "punctuation.definition.raw"], "code"),
        (
            &["markup.quote", "punctuation.definition.blockquote"],
            "quote",
        ),
        (
            &[
                "markup.list.numbered.bullet",
                "markup.list.unnumbered.bullet",
                "punctuation.definition.list_item",
            ],
            "list",
        ),
        (
            &[
                "markup.underline.link",
                "punctuation.separator.path.markdown",
            ],
            "link",
        ),
    ];
    NAMES
        .iter()
        .find(|(prefixes, _)| prefixes.iter().any(|prefix| scope.starts_with(prefix)))
        .map(|(_, name)| *name)
}

/// APOLLO: a Markdown name a mod gave no color takes the color of a code name,
/// so a mod that themes `keyword`, `string` and `comment` themes Markdown too.
fn markup_fallback(root: &str) -> Option<&'static str> {
    Some(match root {
        "heading" | "strong" | "list" => "keyword",
        "code" => "string",
        "quote" => "comment",
        "link" => "function",
        _ => return None,
    })
}

fn brace_fold_ranges(text: &str) -> Vec<FoldRange> {
    let mut starts = Vec::new();
    let mut ranges = Vec::new();

    for (line_number, line) in text.lines().enumerate() {
        let mut chars = line.chars().peekable();
        let mut quoted = false;
        let mut escaped = false;
        while let Some(character) = chars.next() {
            if !quoted && character == '/' && chars.peek() == Some(&'/') {
                break;
            }
            if character == '"' && !escaped {
                quoted = !quoted;
            } else if !quoted && character == '{' {
                starts.push(line_number);
            } else if !quoted && character == '}' {
                if let Some(start_line) = starts.pop() {
                    if start_line < line_number {
                        ranges.push(FoldRange::new(start_line, line_number));
                    }
                }
            }
            escaped = quoted && character == '\\' && !escaped;
            if character != '\\' {
                escaped = false;
            }
        }
    }
    ranges
}

/// APOLLO: semantic overrides fall back to readable, dark-editor defaults.
#[derive(Default)]
pub(crate) struct SyntaxStyles(pub std::collections::HashMap<String, gpui::Hsla>);

impl HighlightStyleResolver for SyntaxStyles {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        let root = name.split('.').next()?;
        let fallback = markup_fallback(root);
        let color = self
            .0
            .get(name)
            .or_else(|| self.0.get(root))
            .or_else(|| fallback.and_then(|fallback| self.0.get(fallback)))
            .copied()
            .or_else(|| {
                let rgb = match fallback.unwrap_or(root) {
                    "comment" => 0x7f848e,
                    "string" => 0x98c379,
                    "number" => 0xd19a66,
                    "keyword" => 0xc678dd,
                    "boolean" | "constant" => 0xe5c07b,
                    "function" => 0x61afef,
                    "type" => 0xe5c07b,
                    "operator" => 0x56b6c2,
                    // Unclassified identifiers and punctuation follow the theme foreground.
                    _ => return None,
                };
                Some(gpui::rgb(rgb).into())
            });
        let font_weight = matches!(root, "heading" | "strong").then_some(gpui::FontWeight::BOLD);
        let font_style = (root == "emphasis").then_some(gpui::FontStyle::Italic);
        (color.is_some() || font_weight.is_some() || font_style.is_some()).then(|| HighlightStyle {
            color,
            font_weight,
            font_style,
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolved_styles_cover_the_requested_range_without_gaps() {
        let runs = resolve_styles(
            &[(2..4, "keyword"), (6..8, "string")],
            &(0..10),
            &SyntaxStyles::default(),
        );
        let ranges: Vec<_> = runs.into_iter().map(|(range, _)| range).collect();
        assert_eq!(ranges, vec![0..2, 2..4, 4..6, 6..8, 8..10]);
    }

    #[test]
    fn semantic_overrides_and_nested_names_resolve() {
        let color = gpui::rgb(0xc678dd).into();
        let styles = SyntaxStyles(HashMap::from([("string".into(), color)]));
        assert_eq!(styles.style("string.escape").unwrap().color, Some(color));
        assert!(styles.style("keyword").is_some());
        assert!(find_syntax(&syntaxes(), "rust").is_some());
        assert!(find_syntax(&syntaxes(), "rs").is_some());
        assert!(find_syntax(&syntaxes(), "unknown-language").is_none());
    }

    // APOLLO
    #[test]
    fn runs_count_as_a_script_does_and_must_be_in_order() {
        let text = "价格 👩‍👧 ok";
        let runs = text_runs(text, r##"[[0, 2, {"color": "#ff0000"}], [3, 8, {}], [9, 11, {"background": "#00ff0033", "underline": "#00ff00"}], [40, 50, {}]]"##).unwrap();
        assert_eq!(runs.iter().map(|(range, _)| &text[range.clone()]).collect::<Vec<_>>(), ["价格", "👩‍👧", "ok"]);
        assert!(runs[0].1.color.is_some() && runs[0].1.background_color.is_none());
        assert!(runs[2].1.background_color.is_some() && runs[2].1.underline.is_some());
        for bad in ["[[3, 5, {}], [0, 2, {}]]", "[[0, 4, {}], [3, 5, {}]]", "[[5, 3, {}]]", r#"[[0, 1, {"color": "red"}]]"#, r#"[[0, 1, {"weight": 3}]]"#, "[[0, 1]]"] {
            assert!(text_runs(text, bad).is_err(), "{bad}");
        }
    }

    // APOLLO
    #[test]
    fn code_is_named_in_script_offsets() {
        let text = "// 价格 👍\nlet x = \"é\"; // end";
        let units = text.encode_utf16().collect::<Vec<_>>();
        let parts: Vec<_> = highlight("rs", text).into_iter().map(|(start, end, name)| (String::from_utf16(&units[start..end]).unwrap(), name)).collect();
        for expected in [("// 价格 👍\n", "comment"), ("let", "keyword"), ("\"é\"", "string"), ("// end", "comment")] {
            assert!(parts.iter().any(|(text, name)| text.trim_end() == expected.0.trim_end() && *name == expected.1), "{expected:?} in {parts:?}");
        }
        assert!(highlight("no-such-language", text).is_empty());
        let minified = format!("{}\nlet y = 1;\n", "x=1;".repeat(2_000));
        assert_eq!(highlight("js", &minified).first().map(|part| (part.0, part.2)), Some((8_001, "keyword")), "a minified line is left alone, not the one after it");
    }

    fn highlight_names<'a>(language: &str, text: &'a str) -> Vec<(&'a str, &'static str)> {
        let mut highlighter = SyntectHighlighter::new(language).unwrap();
        highlighter.reparse(text);
        highlighter
            .highlights
            .into_iter()
            .map(|(range, name)| (text[range].trim(), name))
            .filter(|(text, _)| !text.is_empty())
            .collect()
    }

    #[test]
    fn js_highlighter_does_not_hang_on_arrow_function_near_stack_limit() {
        let text = format!("{}\n() => 1;\n{}", "{".repeat(94), "}".repeat(94));
        let mut highlighter = SyntectHighlighter::new("js").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            highlighter.reparse(&text);
            highlighter.reparse("const answer = 42;");
            tx.send(highlighter.highlights).unwrap();
        });
        let highlights = rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        assert!(highlights.contains(&(15..17, "number")));
    }

    #[test]
    fn over_budget_line_is_plain_and_next_line_starts_fresh() {
        let text = format!(
            "/*\n*/{}\nconst answer = 42;",
            ";".repeat(MAX_TOKENS_PER_LINE)
        );
        let mut expected = highlight_names("js", "/*\n");
        expected.extend(highlight_names("js", "const answer = 42;"));
        assert_eq!(highlight_names("js", &text), expected);
    }

    #[test]
    fn an_unused_syntax_set_is_let_go_and_comes_back() {
        // Alone: every highlighter shares the set.
        let mut highlighter = SyntectHighlighter::new("rust").unwrap();
        let old = Arc::downgrade(&syntaxes());
        assert!(release_syntaxes(KEPT).is_some_and(|left| left <= KEPT), "used just now");
        // Another test may use it in between, so try until nobody did.
        while old.upgrade().is_some() {
            assert!(release_syntaxes(Duration::ZERO).is_none());
        }
        highlighter.reparse("fn main() {}");
        assert!(!highlighter.highlights.is_empty(), "an editor that was open keeps working");
        assert!(!highlight("js", "const a = 1;").is_empty());
    }

    #[test]
    fn normal_code_keeps_its_highlights() {
        for (language, text, keyword) in [
            ("js", "const answer = 42;", "const"),
            ("rs", "let answer = 42;", "let"),
        ] {
            let names = highlight_names(language, text);
            assert!(names.contains(&(keyword, "keyword")), "{names:?}");
            assert!(names.contains(&("42", "number")), "{names:?}");
        }
    }

    #[test]
    fn markdown_quote_ends_after_unmatched_backtick() {
        let text = "> a stray ` backtick\n\nplain text\n";
        let mut highlighter = SyntectHighlighter::new("md").unwrap();
        highlighter.reparse(text);
        let plain = text.find("plain text").unwrap();
        assert!(
            highlighter
                .highlights
                .iter()
                .all(|(range, _)| range.end <= plain),
            "{:?}",
            highlighter.highlights
        );
    }

    #[test]
    fn markdown_links_include_url_escapes() {
        for url in [
            "https://example.org/a%20b",
            "https://example.org/a/b?q=a%20b",
        ] {
            let text = format!("[x]({url})");
            let names = highlight_names("md", &text);
            assert!(names.contains(&(url, "link")), "{names:?}");
        }
    }

    #[test]
    fn markdown_shows_its_structure() {
        let text =
            "# Title\n\n- item with `code` and **bold** and *it*\n\n> quote\n\n[x](http://x)\n";
        let names = highlight_names("markdown", text);
        assert_eq!(highlight_names("md", text), names);
        for expected in [
            ("#", "heading"),
            ("Title", "heading"),
            ("-", "list"),
            ("`", "code"),
            ("code", "code"),
            ("**", "strong"),
            ("bold", "strong"),
            ("it", "emphasis"),
            ("quote", "quote"),
            ("http://x", "link"),
        ] {
            assert!(names.contains(&expected), "{expected:?} not in {names:?}");
        }
        assert!(!names.iter().any(|(text, _)| text.contains("item with")));
    }

    #[test]
    fn restructuredtext_keeps_its_existing_syntax() {
        let names = highlight_names("rst", "**strong** and *emphasis* and ``literal``.\n");
        assert!(names.contains(&("**", "punctuation")), "{names:?}");
        assert!(
            !names
                .iter()
                .any(|(text, _)| matches!(*text, "strong" | "emphasis" | "literal")),
            "{names:?}"
        );
    }

    #[test]
    fn markdown_names_follow_code_colors_and_set_weight() {
        let keyword = gpui::rgb(0x112233).into();
        let heading = gpui::rgb(0x445566).into();
        let styles = SyntaxStyles(HashMap::from([("keyword".into(), keyword)]));
        let style = styles.style("heading").unwrap();
        assert_eq!(style.color, Some(keyword));
        assert_eq!(style.font_weight, Some(gpui::FontWeight::BOLD));
        assert_eq!(
            styles.style("emphasis").unwrap().font_style,
            Some(gpui::FontStyle::Italic)
        );
        assert!(styles.style("code").unwrap().color.is_some());

        let styles = SyntaxStyles(HashMap::from([
            ("keyword".into(), keyword),
            ("heading".into(), heading),
        ]));
        assert_eq!(styles.style("heading").unwrap().color, Some(heading));
    }
}
