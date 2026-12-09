//! ORB-C17's visible-text read: the active screen's live area as lossy plain
//! text, which libghostty's plain-text formatter extracts row by row. It
//! reads the terminal only: no terminal, viewport, selection or presentation
//! state changes, and nothing reaches the PTY.

use crate::{
    frame::{plain_text, title_and_directory},
    history::fit,
};
use libghostty_vt::{
    Terminal,
    point::{Coordinate, Point},
    screen::Screen as GhosttyScreen,
};
use orbit_protocol::{
    management::{MAX_VISIBLE_TEXT_BYTES, Screen, VisibleText},
    session::MAX_METADATA_BYTES,
};

/// The live area of the active screen at `revision`: one line per display
/// row, top to bottom, joined by line feeds, each with its trailing blanks
/// trimmed and wide-cell spacers omitted, so a soft-wrapped row ends like a
/// hard one. A control character other than the line feeds becomes U+FFFD.
/// When the text passes 1 MiB, leading whole rows are left out and counted,
/// or, when that would leave only blank rows or none, the newest row that
/// does not fit keeps its tail and is counted too. None when extraction
/// fails, which the reply refuses, never partial text.
pub(crate) fn read(terminal: &Terminal<'static, '_>, revision: u64) -> Option<VisibleText> {
    let rows = terminal.rows().ok()?;
    let columns = terminal.cols().ok()?;
    let screen = match terminal.active_screen().ok()? {
        GhosttyScreen::Alternate => Screen::Alternate,
        _ => Screen::Primary,
    };
    let lines = (0..rows)
        .map(|y| row_text(terminal, y, columns))
        .collect::<Option<Vec<_>>>()?;
    // Only the newest row that does not fit whole and the rows after it can
    // reach the text, so no earlier row is joined.
    let mut size = 0;
    let first = lines
        .iter()
        .rposition(|line| {
            size += line.len() + 1;
            size > MAX_VISIBLE_TEXT_BYTES + 1
        })
        .unwrap_or(0);
    let joined = lines[first..].join("\n");
    let (omitted, cut, text) = fit(&joined, MAX_VISIBLE_TEXT_BYTES);
    let title = title_and_directory(terminal).0.to_owned();
    let directory = terminal.pwd().ok()?.to_vec();
    if title.len() + directory.len() > MAX_METADATA_BYTES {
        return None;
    }
    Some(VisibleText {
        revision,
        screen,
        rows,
        columns,
        title,
        directory,
        omitted_rows: u32::try_from(first).ok()? + omitted + u32::from(cut > 0),
        lossy: true,
        text: text.to_owned(),
    })
}

/// One row of the active area as plain trimmed text.
fn row_text(terminal: &Terminal<'static, '_>, y: u16, columns: u16) -> Option<String> {
    if columns == 0 {
        return Some(String::new());
    }
    let at = |x: u16| {
        terminal
            .grid_ref(Point::Active(Coordinate { x, y: y.into() }))
            .ok()
    };
    let selection = terminal.select(at(0)?, at(columns - 1)?, false);
    plain_text(terminal, Some(selection), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(terminal: &Terminal<'static, 'static>) -> VisibleText {
        read(terminal, 7).unwrap()
    }

    /// The live area reads as one trimmed line per row, soft wraps as line
    /// breaks, wide characters without spacers and combining marks kept.
    #[test]
    fn the_live_area_reads_as_one_line_per_row() {
        let mut terminal = Terminal::new(6, 4).unwrap();
        terminal.vt_write("ab  \r\nabcdefgh\r\n漢字e\u{301}".as_bytes());
        let visible = text(&terminal);
        assert_eq!(visible.text, "ab\nabcdef\ngh\n漢字e\u{301}");
        assert_eq!((visible.rows, visible.columns), (4, 6));
        assert_eq!(visible.screen, Screen::Primary);
        assert_eq!((visible.revision, visible.omitted_rows), (7, 0));
        assert!(visible.lossy);
    }

    /// A combining mark on a space is grapheme content, kept inside a row
    /// and at its end, while real trailing spaces still go.
    #[test]
    fn space_backed_combining_marks_are_kept() {
        let mut terminal = Terminal::new(10, 3).unwrap();
        terminal.vt_write("A \u{301}B\r\nC \u{301}\r\nD \u{301}  ".as_bytes());
        assert_eq!(text(&terminal).text, "A \u{301}B\nC \u{301}\nD \u{301}");
    }

    /// The live area ignores the viewport: a terminal scrolled into history
    /// still reads its bottom rows, and reading moves nothing.
    #[test]
    fn reading_ignores_and_keeps_the_viewport() {
        let mut terminal = Terminal::new(8, 2).unwrap();
        terminal.set_scrollback_max_bytes(Some(4096)).unwrap();
        terminal.vt_write(b"one\r\ntwo\r\nthree\r\nfour");
        terminal
            .scroll_viewport(libghostty_vt::terminal::ScrollViewport::Top)
            .unwrap();
        let before = terminal.scrollbar().unwrap();
        assert_eq!(text(&terminal).text, "three\nfour");
        let after = terminal.scrollbar().unwrap();
        assert_eq!(before.offset, after.offset);
    }

    /// The alternate screen reads as such.
    #[test]
    fn the_alternate_screen_reads_its_own_rows() {
        let mut terminal = Terminal::new(8, 2).unwrap();
        terminal.vt_write(b"primary\x1b[?1049h\x1b[Hfull");
        let visible = text(&terminal);
        assert_eq!(visible.screen, Screen::Alternate);
        assert_eq!(visible.text, "full\n");
    }

    /// When the last whole rows that fit would leave the text empty, or hold
    /// only blank bottom rows, the newest row that does not fit keeps its
    /// tail from a character boundary, with the blank rows after it, and
    /// counts among the omitted rows (ORB-C17).
    #[test]
    fn an_over_bound_bottom_row_keeps_its_tail() {
        // A distinct last cell pins where the kept tail ends.
        let row = format!("a{}", "\u{20D0}".repeat(64)).repeat(5999) + "z";
        assert!(row.len() > MAX_VISIBLE_TEXT_BYTES);
        for (rows, blank, short) in [(2, "", 0), (3, "\n", 2), (4, "\n\n", 1)] {
            let mut terminal = Terminal::new(6000, rows).unwrap();
            terminal.vt_write(format!("top\r\n{row}").as_bytes());
            let visible = text(&terminal);
            assert_eq!(visible.omitted_rows, 2, "{rows} rows");
            let kept = visible.text.strip_suffix(blank).unwrap();
            assert!(row.ends_with(kept));
            assert_eq!(visible.text.len(), MAX_VISIBLE_TEXT_BYTES - short);
        }
    }
}
