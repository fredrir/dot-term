use std::ops::Range;

use termwiz::cell::CellAttributes;
use termwiz::color::ColorAttribute;
use termwiz::surface::Line;

fn paints_background(attrs: &CellAttributes) -> bool {
    attrs.background() != ColorAttribute::Default || attrs.reverse()
}

pub fn content_width(line: &Line) -> usize {
    line.visible_cells()
        .filter(|cell| cell.str() != " " || paints_background(cell.attrs()))
        .last()
        .map_or(0, |cell| cell.cell_index() + cell.width())
}

pub fn is_rule(line: &Line) -> bool {
    let mut cells = line.visible_cells().filter(|cell| cell.str() != " ");
    let Some(first) = cells.next() else {
        return false;
    };
    let is_box_drawing = first
        .str()
        .chars()
        .all(|c| ('\u{2500}'..='\u{259f}').contains(&c));
    is_box_drawing && cells.all(|cell| cell.str() == first.str())
}

/// Column ranges that show `line` within `width` columns, broken after spaces where possible.
pub fn wrap(line: &Line, width: usize) -> Vec<Range<usize>> {
    // Padding that only paints a background is clipped rather than wrapped.
    let text = line
        .visible_cells()
        .filter(|cell| cell.str() != " ")
        .last()
        .map_or(0, |cell| cell.cell_index() + cell.width());
    let content = content_width(line).min(text.max(width));
    if content <= width {
        return vec![0..content];
    }
    if is_rule(line) {
        return vec![0..width];
    }

    let mut ranges = Vec::new();
    let mut start = 0;
    let mut after_space = 0;
    let mut skipping = false;
    for cell in line.visible_cells() {
        let column = cell.cell_index();
        if column >= content {
            break;
        }
        let is_blank = cell.str() == " " && !paints_background(cell.attrs());
        if skipping && is_blank {
            start = column + 1;
            continue;
        }
        skipping = false;
        if column + cell.width() - start > width && column > start {
            let end = if after_space > start {
                after_space
            } else {
                column
            };
            ranges.push(start..end);
            start = end;
            if is_blank && end == column {
                start = column + 1;
                skipping = true;
                continue;
            }
        }
        if cell.str() == " " {
            after_space = column + 1;
        }
    }
    ranges.push(start..content);
    ranges
}

#[cfg(test)]
#[path = "../tests/layout.rs"]
mod tests;
