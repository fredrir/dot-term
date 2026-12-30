use termwiz::cell::CellAttributes;
use termwiz::surface::Line;

use super::*;

fn wrapped(text: &str, width: usize) -> Vec<String> {
    let line = Line::from_text(text, &CellAttributes::default(), 1, None);
    wrap(&line, width)
        .into_iter()
        .map(|range| line.columns_as_str(range).trim_end().to_string())
        .collect()
}

#[test]
fn short_lines_stay_whole() {
    assert_eq!(wrapped("cargo test   ", 20), ["cargo test"]);
    assert_eq!(wrapped("", 20), [""]);
}

#[test]
fn breaks_after_spaces() {
    assert_eq!(wrapped("alpha beta gamma", 11), ["alpha beta", "gamma"]);
}

#[test]
fn splits_words_longer_than_the_width() {
    assert_eq!(wrapped("abcdefghij", 4), ["abcd", "efgh", "ij"]);
}

#[test]
fn drops_gaps_between_columns() {
    let line = format!("main{}8h 38m", " ".repeat(40));
    assert_eq!(wrapped(&line, 10), ["main", "8h 38m"]);
}

#[test]
fn clips_rules() {
    assert_eq!(wrapped(&"─".repeat(161), 50), ["─".repeat(50)]);
}

#[test]
fn never_exceeds_the_width_with_wide_characters() {
    let line = Line::from_text("漢字漢字漢字", &CellAttributes::default(), 1, None);
    let ranges = wrap(&line, 5);
    assert!(ranges.iter().all(|range| range.len() <= 5));
    assert_eq!(ranges.last().unwrap().end, 12);
}

#[test]
fn clips_painted_padding() {
    let mut painted = CellAttributes::default();
    painted.set_background(ColorAttribute::PaletteIndex(2));
    let line = Line::from_text(&format!("+ added{}", " ".repeat(90)), &painted, 1, None);
    assert_eq!(wrap(&line, 40), [0..40]);
}
