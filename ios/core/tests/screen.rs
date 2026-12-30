use termwiz::cell::CellAttributes;

use super::*;

fn screen(lines: &[&str], width: Option<usize>) -> Screen {
    let mut screen = Screen {
        dimensions: RenderableDimensions {
            cols: 80,
            viewport_rows: lines.len(),
            scrollback_rows: lines.len() + 5,
            physical_top: 15,
            scrollback_top: 10,
            ..RenderableDimensions::default()
        },
        ..Screen::default()
    };
    screen.set_width(width);
    let lines = lines.iter().enumerate().map(|(index, text)| {
        let line = Line::from_text(text, &CellAttributes::default(), 1, None);
        (15 + index as StableRowIndex, line)
    });
    screen.insert(lines.collect());
    screen
}

fn at(line: i64, column: u32) -> Position {
    Position { line, column }
}

#[test]
fn wrapped_rows_map_back_to_their_line() {
    let screen = screen(&["one", "alpha beta gamma", "end"], Some(6));
    let snapshot = screen.snapshot(5, 10);
    let rows: Vec<_> = snapshot
        .rows
        .iter()
        .map(|row| (row.line, row.first_column))
        .collect();
    assert_eq!(rows, [(15, 0), (16, 0), (16, 6), (16, 11), (17, 0)]);
    assert_eq!(screen.row_of(at(16, 12)), 8);
    assert_eq!(screen.row_of(at(17, 0)), 9);
}

#[test]
fn a_snapshot_can_start_inside_a_wrapped_line() {
    let screen = screen(&["alpha beta gamma", "end"], Some(6));
    let rows = screen.snapshot(6, 2).rows;
    assert_eq!(rows[0].runs[0].text, "beta ");
    assert_eq!(rows[1].runs[0].text, "gamma");
}

#[test]
fn missing_lines_are_requested_once() {
    let mut screen = screen(&["end"], None);
    assert_eq!(screen.request_missing(0, 6), [10..15]);
    assert!(screen.request_missing(0, 6).is_empty());
    screen.forget_request(10..12);
    assert_eq!(screen.request_missing(0, 6), [10..12]);
}

#[test]
fn selected_text_ignores_wrapping_and_direction() {
    let screen = screen(&["alpha beta gamma", "end"], Some(6));
    assert_eq!(screen.text(at(15, 6), at(16, 2)), "beta gamma\nend");
    assert_eq!(screen.text(at(16, 2), at(15, 6)), "beta gamma\nend");
}

#[test]
fn an_empty_screen_has_no_rows() {
    let mut screen = Screen::default();
    assert!(screen.snapshot(0, 10).rows.is_empty());
    assert!(screen.request_missing(0, 10).is_empty());
}

#[test]
fn a_word_ends_at_brackets_and_spaces() {
    let screen = screen(&["see (src/main.rs) now"], Some(6));
    let word = screen.word_at(at(15, 9)).unwrap();
    assert_eq!(screen.text(word.from, word.to), "src/main.rs");
}

#[test]
fn blank_lines_below_the_cursor_are_left_out() {
    let mut screen = screen(&["$ ls", "", ""], None);
    screen.cursor.y = 16;
    assert_eq!(screen.snapshot(0, 20).total_rows, 7);
}

#[test]
fn previews_skip_icons() {
    let screen = screen(&["\u{e0a0} main", "> "], None);
    assert_eq!(screen.preview().unwrap(), "main");
}

#[test]
fn previews_show_the_line_above_a_prompt_box() {
    let rule = "─".repeat(80);
    let screen = screen(&["Done.", "", &rule, "> draft", &rule, "status"], None);
    assert_eq!(screen.preview().unwrap(), "Done.");
}
