use std::ops::Range;

use termwiz::cell::{CellAttributes, Intensity, Underline};
use termwiz::color::{ColorAttribute, SrgbaTuple};
use termwiz::surface::Line;
use wezterm_term::color::ColorPalette;

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Run {
    /// Relative to the first column of the row.
    pub column: u32,
    pub width: u32,
    pub text: String,
    pub foreground: u32,
    pub background: Option<u32>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Row {
    pub line: i64,
    pub first_column: u32,
    pub loaded: bool,
    pub runs: Vec<Run>,
}

pub fn rgb(color: SrgbaTuple) -> u32 {
    let (red, green, blue, _) = color.to_srgb_u8();
    u32::from_be_bytes([0, red, green, blue])
}

fn mix(color: SrgbaTuple, other: SrgbaTuple) -> SrgbaTuple {
    SrgbaTuple(
        (color.0 + other.0) / 2.0,
        (color.1 + other.1) / 2.0,
        (color.2 + other.2) / 2.0,
        1.0,
    )
}

fn colors(attrs: &CellAttributes, palette: &ColorPalette) -> (u32, Option<u32>) {
    let foreground = match attrs.foreground() {
        ColorAttribute::PaletteIndex(index)
            if index < 8 && attrs.intensity() == Intensity::Bold =>
        {
            ColorAttribute::PaletteIndex(index + 8)
        }
        color => color,
    };
    let mut fg = palette.resolve_fg(foreground);
    let mut bg = palette.resolve_bg(attrs.background());
    let mut painted = attrs.background() != ColorAttribute::Default;
    if attrs.reverse() {
        std::mem::swap(&mut fg, &mut bg);
        painted = true;
    }
    if attrs.intensity() == Intensity::Half {
        fg = mix(fg, bg);
    }
    if attrs.invisible() {
        fg = bg;
    }
    (rgb(fg), painted.then(|| rgb(bg)))
}

fn style(attrs: &CellAttributes, palette: &ColorPalette) -> Run {
    let (foreground, background) = colors(attrs, palette);
    Run {
        column: 0,
        width: 0,
        text: String::new(),
        foreground,
        background,
        bold: attrs.intensity() == Intensity::Bold,
        italic: attrs.italic(),
        underline: attrs.underline() != Underline::None,
        strikethrough: attrs.strikethrough(),
        link: attrs.hyperlink().map(|link| link.uri().to_string()),
    }
}

fn same_style(a: &Run, b: &Run) -> bool {
    a.foreground == b.foreground
        && a.background == b.background
        && a.bold == b.bold
        && a.italic == b.italic
        && a.underline == b.underline
        && a.strikethrough == b.strikethrough
        && a.link == b.link
}

/// Text outside ASCII gets a run of its own, so the grid position never depends on a fallback font.
pub fn runs(line: &Line, columns: Range<usize>, palette: &ColorPalette) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut last_is_ascii = false;
    for cell in line.visible_cells() {
        let column = cell.cell_index();
        if column < columns.start {
            continue;
        }
        if column >= columns.end {
            break;
        }
        let mut run = style(cell.attrs(), palette);
        let is_ascii = cell.str().is_ascii();
        if let Some(last) = runs.last_mut()
            && is_ascii
            && last_is_ascii
            && same_style(last, &run)
        {
            last.text.push_str(cell.str());
            last.width += cell.width() as u32;
            continue;
        }
        run.column = (column - columns.start) as u32;
        run.width = cell.width() as u32;
        run.text = cell.str().to_string();
        last_is_ascii = is_ascii;
        runs.push(run);
    }
    runs
}
