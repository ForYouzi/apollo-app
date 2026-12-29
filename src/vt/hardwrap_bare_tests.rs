//! URLs and paths that start their row and that a program broke at the edge, and
//! links on the full-screen view: SonicTerm's rules (d714c7f2) on Apollo's grid.

use super::super::{LinkScan, Vt};
use super::hardwrap_tests::{at, hard, spans};

const URL: &str = "https://example.com/aaaaaaaaaa/bbbbbbbbbb/cccccccccc/d?q=1&r=2";
const ALT: &str = "\x1b[?1049h\x1b[H";

/// `text` cut to fill `cols` columns after `head`, each lower row under the first one's text.
fn broken(cols: usize, head: &str, text: &str) -> Vec<String> {
    let column = head.chars().count();
    let mut lines = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let (part, next) = rest.split_at(rest.len().min(cols - column));
        lines.push(format!("{}{part}", if lines.is_empty() { head.to_owned() } else { " ".repeat(column) }));
        rest = next;
    }
    lines
}

#[test]
fn a_bare_url_opens_whole_from_every_row() {
    for head in ["", "  ", "- ", "  * ", "12. "] {
        let lines = broken(30, head, URL);
        assert!(lines.len() > 2);
        let vt = hard(30, 10, &lines);
        for row in 0..lines.len() as u16 {
            assert_eq!(at(&vt, row, head.len() as u16).as_deref(), Some(URL), "head {head:?} row {row}");
            assert_eq!(spans(&vt, row, head.len() as u16).len(), lines.len());
        }
        if !head.is_empty() {
            assert_eq!(at(&vt, 1, 0), None);
        }
    }
    // The sentence's period stays out.
    let vt = hard(30, 10, &broken(30, "", &format!("{URL}.")));
    assert_eq!(at(&vt, 0, 4).as_deref(), Some(URL));
}

#[test]
fn a_bare_url_without_a_proven_end_opens_nothing() {
    // Text after the last part: the row may be a sentence, not the URL's end.
    let mut lines = broken(30, "", URL);
    lines.last_mut().unwrap().push_str(" and more");
    let vt = hard(30, 10, &lines);
    assert_eq!(at(&vt, 0, 4), None);
    // Another URL below is its own link; a row that starts elsewhere isn't this one's.
    let one = "https://example.com/aaaaaaaaaa";
    let vt = hard(30, 10, &[one.into(), "https://example.com/b".into()]);
    assert_eq!(at(&vt, 0, 4).as_deref(), Some(one));
    assert_eq!(at(&vt, 1, 4).as_deref(), Some("https://example.com/b"));
    let vt = hard(30, 10, &[one.into(), "  next".into()]);
    assert_eq!(at(&vt, 0, 4).as_deref(), Some(one));
    // One blank cell at the edge: the program didn't break it.
    let vt = hard(31, 10, &[one.into(), "next".into()]);
    assert_eq!(at(&vt, 0, 4).as_deref(), Some(one));
    // A host cut in two could be anyone's, and so could its first half.
    let vt = hard(14, 10, &["https://exampl".into(), "e.com/a".into()]);
    assert_eq!([at(&vt, 0, 4), at(&vt, 1, 2)], [None, None]);
    // A whole host before another link, or before nothing, stays one.
    for next in ["https://b.com", ""] {
        let vt = hard(14, 10, &["https://ab.com".into(), next.into()]);
        assert_eq!(at(&vt, 0, 4).as_deref(), Some("https://ab.com"), "before {next:?}");
    }
}

#[test]
fn a_long_path_joins_past_four_rows() {
    let path = format!("/tmp/{}/x.rs", "abcdefghij".repeat(12));
    let lines = broken(20, "  ", &path);
    assert!(lines.len() > 6);
    let vt = hard(20, 12, &lines);
    let find = |exists: bool| {
        let path = path.clone();
        move |text: &str, _: usize, scan: LinkScan| (exists && scan == LinkScan::Joined && text == path).then_some(0..text.len())
    };
    for row in 0..lines.len() as u16 {
        assert_eq!(vt.link_at(4, row, find(true)).unwrap().target, path, "row {row}");
    }
    assert_eq!(vt.link_at(4, 0, find(false)), None);
}

#[test]
fn a_url_through_the_edge_joins_on_the_full_screen_view_only() {
    let text = format!("run curl {URL} now");
    let rows: Vec<String> = text.as_bytes().chunks(30).map(|c| String::from_utf8(c.to_vec()).unwrap()).collect();
    let mut vt = Vt::new(30, 8);
    vt.write(format!("{ALT}{}", rows.join("\r\n")).as_bytes());
    for (row, col) in [(0, 12), (1, 0), (2, 5)] {
        assert_eq!(at(&vt, row, col).as_deref(), Some(URL), "row {row}");
    }
    assert_eq!(spans(&vt, 1, 0), vec![(0, 9, 29), (1, 0, 29), (2, 0, 10)]);
    let vt = hard(30, 8, &rows);
    assert_ne!(at(&vt, 0, 12).as_deref(), Some(URL));
    // Longer than a link may be: nothing opens, least of all its first row.
    for start in ["https://example.com/", "mailto:a@example.org?body="] {
        let long = format!("curl {start}{}", "a".repeat(4200));
        let rows: Vec<String> = long.as_bytes().chunks(160).map(|c| String::from_utf8(c.to_vec()).unwrap()).collect();
        let mut vt = Vt::new(160, 30);
        vt.write(format!("{ALT}{}", rows.join("\r\n")).as_bytes());
        assert_eq!([at(&vt, 0, 12), at(&vt, 3, 12)], [None, None], "{start}");
    }
    // A host cut in two opens from neither row, at the start of a row or not.
    for rows in [["https://exampl", "e.com/a"], ["HTTPS://exampl", "e.com/a"], ["go https://exa", "mple.com/a"]] {
        let mut vt = Vt::new(14, 8);
        vt.write(format!("{ALT}{}", rows.join("\r\n")).as_bytes());
        assert_eq!([at(&vt, 0, 6), at(&vt, 1, 2)], [None, None], "{rows:?}");
    }
    // The terminal wrapped it itself: that is known, wherever it fell.
    let mut vt = Vt::new(14, 8);
    vt.write(format!("{ALT}https://example.com/a").as_bytes());
    assert_eq!([at(&vt, 0, 6), at(&vt, 1, 2)], [Some("https://example.com/a".into()), Some("https://example.com/a".into())]);
}

#[test]
fn a_marked_link_is_underlined_on_every_row_a_full_screen_program_broke() {
    let mark = |text: &str| format!("\x1b]8;;{URL}\x1b\\{text}\x1b]8;;\x1b\\");
    let mut vt = Vt::new(20, 6);
    // Two blank cells at the edge, and an indent.
    vt.write(format!("{ALT}see {}\r\n  {}\r\n  {} ok", mark("aaaaaaaaaaaaaa"), mark("bbbbbbbbbbbbbbbb"), mark("ccc")).as_bytes());
    for (row, col) in [(0, 6), (1, 3), (2, 3)] {
        assert_eq!(at(&vt, row, col).as_deref(), Some(URL));
        assert_eq!(spans(&vt, row, col), vec![(0, 4, 17), (1, 2, 17), (2, 2, 4)], "row {row}");
    }
    // Short links below each other stay apart.
    let mut vt = Vt::new(20, 6);
    vt.write(format!("{ALT}{}\r\n{}", mark("one"), mark("two")).as_bytes());
    assert_eq!(spans(&vt, 0, 1), vec![(0, 0, 2)]);
    // Not on the normal screen.
    let vt = hard(20, 6, &[format!("see {}", mark("aaaaaaaaaaaaaa")), format!("  {}", mark("bbb"))]);
    assert_eq!(spans(&vt, 0, 6), vec![(0, 4, 17)]);
}
