use std::collections::BTreeMap;
use std::ops::Range;

use codec::GetPaneRenderChangesResponse;
use mux::renderable::{RenderableDimensions, StableCursorPosition};
use rangeset::RangeSet;
use termwiz::surface::line::DoubleClickRange;
use termwiz::surface::{CursorVisibility, Line};
use wezterm_term::StableRowIndex;
use wezterm_term::color::ColorPalette;

use crate::layout;
use crate::style::{self, Row};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, uniffi::Record)]
pub struct Position {
    pub line: i64,
    pub column: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Selection {
    pub from: Position,
    /// Inclusive.
    pub to: Position,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Cursor {
    /// Index into the wrapped rows of the whole scrollback.
    pub row: u64,
    pub column: u32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Snapshot {
    pub total_rows: u64,
    pub first_row: u64,
    pub rows: Vec<Row>,
    pub cursor: Option<Cursor>,
    pub columns: u32,
    pub viewport_rows: u32,
    pub alternate_screen: bool,
    pub mouse_grabbed: bool,
    pub foreground: u32,
    pub background: u32,
    pub cursor_color: u32,
}

fn is_word(text: &str) -> bool {
    !text
        .chars()
        .all(|c| c.is_whitespace() || "\"'`()[]{}<>|,;".contains(c))
}

/// Private use characters, which only a patched font can show.
fn is_icon(c: char) -> bool {
    matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..)
}

#[derive(Default)]
pub struct Screen {
    dimensions: RenderableDimensions,
    cursor: StableCursorPosition,
    alternate_screen: bool,
    mouse_grabbed: bool,
    palette: ColorPalette,
    lines: BTreeMap<StableRowIndex, Line>,
    requested: RangeSet<StableRowIndex>,
    width: Option<usize>,
    /// Rows a line takes beyond its first; absent when it fits.
    extra_rows: BTreeMap<StableRowIndex, usize>,
}

impl Screen {
    pub fn apply(&mut self, delta: GetPaneRenderChangesResponse) {
        if delta.dimensions.cols != self.dimensions.cols
            || delta.alt_screen_active != self.alternate_screen
        {
            self.lines.clear();
            self.extra_rows.clear();
            self.requested = RangeSet::new();
        }
        self.dimensions = delta.dimensions;
        self.cursor = delta.cursor_position;
        self.alternate_screen = delta.alt_screen_active;
        self.mouse_grabbed = delta.mouse_grabbed;

        self.lines = self.lines.split_off(&self.dimensions.scrollback_top);
        self.extra_rows = self.extra_rows.split_off(&self.dimensions.scrollback_top);
        for range in delta.dirty_lines {
            self.requested.remove_range(range.clone());
            for row in range {
                self.lines.remove(&row);
                self.extra_rows.remove(&row);
            }
        }
        self.insert(delta.bonus_lines.extract_data().0);
    }

    pub fn insert(&mut self, lines: Vec<(StableRowIndex, Line)>) {
        for (row, line) in lines {
            self.measure(row, &line);
            self.requested.remove(row);
            self.lines.insert(row, line);
        }
    }

    pub fn set_palette(&mut self, palette: ColorPalette) {
        self.palette = palette;
    }

    pub fn forget_request(&mut self, range: Range<StableRowIndex>) {
        self.requested.remove_range(range);
    }

    pub fn set_width(&mut self, width: Option<usize>) {
        if self.width == width {
            return;
        }
        self.width = width;
        self.extra_rows.clear();
        for (row, line) in std::mem::take(&mut self.lines) {
            self.measure(row, &line);
            self.lines.insert(row, line);
        }
    }

    fn measure(&mut self, row: StableRowIndex, line: &Line) {
        let extra = self
            .width
            .map_or(0, |width| layout::wrap(line, width).len() - 1);
        if extra == 0 {
            self.extra_rows.remove(&row);
        } else {
            self.extra_rows.insert(row, extra);
        }
    }

    /// Past the last line with content; blank lines below the cursor are left out.
    fn end(&self) -> StableRowIndex {
        let mut end =
            self.dimensions.physical_top + self.dimensions.viewport_rows as StableRowIndex;
        while end > self.cursor.y + 1
            && self
                .lines
                .get(&(end - 1))
                .is_some_and(|line| layout::content_width(line) == 0)
        {
            end -= 1;
        }
        end
    }

    fn total_rows(&self) -> usize {
        let lines = (self.end() - self.dimensions.scrollback_top).max(0) as usize;
        lines + self.extra_rows.values().sum::<usize>()
    }

    fn first_row_of(&self, line: StableRowIndex) -> usize {
        let line = line.clamp(self.dimensions.scrollback_top, self.end());
        let extra: usize = self.extra_rows.range(..line).map(|(_, extra)| extra).sum();
        (line - self.dimensions.scrollback_top) as usize + extra
    }

    fn line_at(&self, row: usize) -> (StableRowIndex, usize) {
        let mut skipped = 0;
        for (&line, &extra) in &self.extra_rows {
            let first = (line - self.dimensions.scrollback_top) as usize + skipped;
            if row < first {
                break;
            }
            if row <= first + extra {
                return (line, row - first);
            }
            skipped += extra;
        }
        (
            self.dimensions.scrollback_top + (row - skipped) as StableRowIndex,
            0,
        )
    }

    fn ranges(&self, line: &Line) -> Vec<Range<usize>> {
        match self.width {
            Some(width) => layout::wrap(line, width),
            None => vec![0..layout::content_width(line)],
        }
    }

    pub fn row_of(&self, position: Position) -> u64 {
        let line = position.line as StableRowIndex;
        let part = self.lines.get(&line).map_or(0, |content| {
            self.ranges(content)
                .iter()
                .rposition(|range| range.start <= position.column as usize)
                .unwrap_or(0)
        });
        (self.first_row_of(line) + part) as u64
    }

    fn visible_cursor(&self) -> Option<Cursor> {
        if self.cursor.visibility != CursorVisibility::Visible {
            return None;
        }
        let row = self.row_of(Position {
            line: self.cursor.y as i64,
            column: self.cursor.x as u32,
        });
        let part = row as usize - self.first_row_of(self.cursor.y);
        let start = self
            .lines
            .get(&self.cursor.y)
            .and_then(|line| self.ranges(line).get(part).map(|range| range.start))
            .unwrap_or(0);
        Some(Cursor {
            row,
            column: (self.cursor.x - start) as u32,
        })
    }

    pub fn snapshot(&self, first_row: u64, count: u32) -> Snapshot {
        let total = self.total_rows();
        let first = (first_row as usize).min(total);
        let last = (first + count as usize).min(total);
        let mut rows = Vec::with_capacity(last - first);
        let (mut line, mut part) = self.line_at(first);
        while rows.len() < last - first {
            let Some(content) = self.lines.get(&line) else {
                rows.push(Row {
                    line: line as i64,
                    first_column: 0,
                    loaded: false,
                    runs: Vec::new(),
                });
                line += 1;
                continue;
            };
            for range in self.ranges(content).into_iter().skip(part) {
                if rows.len() == last - first {
                    break;
                }
                rows.push(Row {
                    line: line as i64,
                    first_column: range.start as u32,
                    loaded: true,
                    runs: style::runs(content, range, &self.palette),
                });
            }
            part = 0;
            line += 1;
        }
        Snapshot {
            total_rows: total as u64,
            first_row: first as u64,
            rows,
            cursor: self.visible_cursor(),
            columns: self.dimensions.cols as u32,
            viewport_rows: self.dimensions.viewport_rows as u32,
            alternate_screen: self.alternate_screen,
            mouse_grabbed: self.mouse_grabbed,
            foreground: style::rgb(self.palette.foreground),
            background: style::rgb(self.palette.background),
            cursor_color: style::rgb(self.palette.cursor_bg),
        }
    }

    /// Marks the missing lines behind these rows as requested and returns them.
    pub fn request_missing(&mut self, first_row: u64, count: u32) -> Vec<Range<StableRowIndex>> {
        let total = self.total_rows();
        if total == 0 {
            return Vec::new();
        }
        let first = self.line_at((first_row as usize).min(total - 1)).0;
        let last_row = (first_row as usize + count as usize).min(total) - 1;
        let last = self
            .line_at(last_row.max(first_row as usize).min(total - 1))
            .0;
        let mut missing = RangeSet::new();
        for row in first..=last {
            if !self.lines.contains_key(&row) && !self.requested.contains(row) {
                missing.add(row);
            }
        }
        let missing: Vec<_> = missing.iter().cloned().collect();
        for range in &missing {
            self.requested.add_range(range.clone());
        }
        missing
    }

    pub fn word_at(&self, position: Position) -> Option<Selection> {
        let line = self.lines.get(&(position.line as StableRowIndex))?;
        let range = match line.compute_double_click_range(position.column as usize, is_word) {
            DoubleClickRange::Range(range) | DoubleClickRange::RangeWithWrap(range) => range,
        };
        let last = range.end.max(range.start + 1) - 1;
        Some(Selection {
            from: Position {
                column: range.start as u32,
                ..position
            },
            to: Position {
                column: last as u32,
                ..position
            },
        })
    }

    pub fn text(&self, from: Position, to: Position) -> String {
        let (from, to) = if from <= to { (from, to) } else { (to, from) };
        let mut text = String::new();
        for (&row, line) in self
            .lines
            .range(from.line as StableRowIndex..=to.line as StableRowIndex)
        {
            let start = if row as i64 == from.line {
                from.column as usize
            } else {
                0
            };
            let end = if row as i64 == to.line {
                to.column as usize + 1
            } else {
                usize::MAX
            };
            let part = line.columns_as_str(start..end);
            if line.last_cell_was_wrapped() && (row as i64) < to.line {
                text.push_str(&part);
            } else {
                text.push_str(part.trim_end());
                if (row as i64) < to.line {
                    text.push('\n');
                }
            }
        }
        text
    }

    /// The last line written above any prompt box, for the tab list.
    pub fn preview(&self) -> Option<String> {
        let visible = || self.lines.range(self.dimensions.physical_top..).rev();
        let mut rules = visible().filter(|(_, line)| layout::is_rule(line));
        let end = match (rules.next(), rules.next()) {
            (Some(_), Some((&top, _))) => top,
            _ => StableRowIndex::MAX,
        };
        visible()
            .filter(|(row, _)| **row < end)
            .map(|(_, line)| line.as_str().replace(is_icon, "").trim().to_string())
            .find(|line| line.chars().any(char::is_alphanumeric))
    }
}

#[cfg(test)]
#[path = "../tests/screen.rs"]
mod tests;
