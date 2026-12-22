//! The host picker.
//!
//! It draws a query line, column titles, the matching hosts and a match count below the shell prompt,
//! or on the terminal's alternate screen when it is full screen.
//! When it closes it erases itself or leaves the alternate screen, so the terminal scrollback is left as it was.

use std::io::{self, Stdout, Write};
use std::time::{Duration, Instant};

use crossterm::cursor::{self, Hide, MoveTo, MoveUp, Show};
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseButton, MouseEventKind,
};
use crossterm::style::{Color, PrintStyledContent, StyledContent, Stylize};
use crossterm::terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{execute, queue};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::fuzzy::{FuzzyFilter, Match};
use crate::ssh_config::Host;

/// Enough hosts to choose from at a glance without taking over a small terminal.
const MAX_VISIBLE_ROWS: usize = 10;
/// The query line and the column titles.
const LINES_ABOVE_ROWS: usize = 2;
/// The lines above the rows, and the match count below them.
const CHROME_LINES: usize = LINES_ABOVE_ROWS + 1;
/// Two clicks on the same row this close together run ssh. It is Windows' default double-click time.
const DOUBLE_CLICK_TIME: Duration = Duration::from_millis(500);
const PROMPT: &str = "> ";
const SELECTED_MARKER: &str = "▸ ";
/// Marks a host with `#sss Pinned yes`. On the selected row, the selected marker takes its place.
const PINNED_MARKER: &str = "• ";
const UNSELECTED_MARKER: &str = "  ";
const COLUMN_GAP: &str = "  ";
/// fzf's colors for the selected line in its default theme: light text on dark gray.
/// The text color is set too, so the row stays readable in a terminal with a light background.
const SELECTED_BACKGROUND: Color = Color::AnsiValue(236);
const SELECTED_FOREGROUND: Color = Color::AnsiValue(254);
const JUMP_SEPARATOR: &str = " → ";
const TAG_SEPARATOR: &str = ", ";
const COLUMN_TITLES: [&str; COLUMN_COUNT] = ["Name", "Host", "Destination", "Via", "Tags"];
const COLUMN_COUNT: usize = 5;
/// Name and Host label the host, so they stand out more than the other columns.
const LABEL_COLUMNS: usize = 2;

/// Shows the picker with `query` already typed, and returns the chosen host, or `None` if the user quit.
/// `hidden_count` is how many hosts `#sss Hidden` leaves out, for the count line.
/// `fullscreen` uses the whole terminal instead of a few lines below the prompt.
pub fn pick<'a>(
    hosts: &'a [Host],
    query: &str,
    hidden_count: usize,
    fullscreen: bool,
) -> io::Result<Option<&'a Host>> {
    let mut table = Table::new(hosts);
    table.hidden_count = hidden_count;
    let mut state = PickerState::new(
        table.rows.iter().map(Row::search_text).collect(),
        query.to_string(),
    );
    let mut screen = if fullscreen {
        Screen::open_fullscreen()?
    } else {
        Screen::open(hosts.len().min(MAX_VISIBLE_ROWS) + CHROME_LINES)?
    };
    loop {
        let visible_rows = screen.height.saturating_sub(CHROME_LINES);
        state.scroll_to_selection(visible_rows);
        let lines = table.render(&state, visible_rows);
        screen.draw(&lines, PROMPT.width() + state.query[..state.cursor].width())?;
        match read_event()? {
            // Windows reports key releases too. Act only on presses and repeats.
            Event::Key(key) if key.kind != KeyEventKind::Release => match state.handle_key(key) {
                Outcome::Quit => return Ok(None),
                // In a terminal too short to show any host, Enter would run ssh for a host the user cannot see.
                Outcome::Connect(row_index) if visible_rows > 0 => {
                    return Ok(Some(&hosts[row_index]));
                }
                Outcome::Continue | Outcome::Connect(_) => {}
            },
            // The mouse wheel moves the selection.
            Event::Mouse(mouse) if mouse.kind == MouseEventKind::ScrollUp => {
                state.select_previous();
            }
            Event::Mouse(mouse) if mouse.kind == MouseEventKind::ScrollDown => state.select_next(),
            Event::Mouse(mouse) if mouse.kind == MouseEventKind::Down(MouseButton::Left) => {
                let first_row = usize::from(screen.top) + LINES_ABOVE_ROWS;
                let clicked_match = usize::from(mouse.row)
                    .checked_sub(first_row)
                    .filter(|&row| row < visible_rows)
                    .map(|row| state.scroll_offset + row);
                if let Outcome::Connect(row_index) = state.click(clicked_match, Instant::now()) {
                    return Ok(Some(&hosts[row_index]));
                }
            }
            Event::Resize(..) => screen.refit()?,
            _ => {}
        }
    }
}

/// Waits for the next event, skipping mouse events other than the wheel and left clicks.
/// The terminal reports every mouse movement, and redrawing the picker for each would be wasted work.
fn read_event() -> io::Result<Event> {
    loop {
        match event::read()? {
            Event::Mouse(mouse)
                if !matches!(
                    mouse.kind,
                    MouseEventKind::ScrollUp
                        | MouseEventKind::ScrollDown
                        | MouseEventKind::Down(MouseButton::Left)
                ) => {}
            event => return Ok(event),
        }
    }
}

/// The text shown for one host, one cell per column in `COLUMN_TITLES` order.
/// Its search text is the cells joined by spaces, so a row matches only on text it shows.
struct Row {
    cells: [String; COLUMN_COUNT],
    is_pinned: bool,
}

impl Row {
    fn new(host: &Host) -> Self {
        Self {
            cells: [
                host.name.clone().unwrap_or_default(),
                host.alias.clone(),
                host.destination(),
                host.jumps.join(JUMP_SEPARATOR),
                host.tags.join(TAG_SEPARATOR),
            ],
            is_pinned: host.pinned,
        }
    }

    fn search_text(&self) -> String {
        self.cells.join(" ")
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Continue,
    Quit,
    Connect(usize),
}

struct PickerState {
    row_texts: Vec<String>,
    filter: FuzzyFilter,
    query: String,
    /// Where typing goes in `query`, as a byte index on a character boundary.
    cursor: usize,
    matches: Vec<Match>,
    /// Index into `matches`.
    selected: usize,
    /// Index into `matches` of the first visible row.
    scroll_offset: usize,
    /// The match last clicked, and when, to tell a double-click.
    last_click: Option<(usize, Instant)>,
}

impl PickerState {
    fn new(row_texts: Vec<String>, query: String) -> Self {
        let mut state = Self {
            row_texts,
            filter: FuzzyFilter::new(),
            cursor: query.len(),
            query,
            matches: Vec::new(),
            selected: 0,
            scroll_offset: 0,
            last_click: None,
        };
        state.refilter();
        state
    }

    /// Selects the clicked match. A second click on it within `DOUBLE_CLICK_TIME` runs ssh, as Enter does.
    /// `match_index` is `None` for a click outside the host rows, which, as in Windows, cancels a double-click.
    fn click(&mut self, match_index: Option<usize>, now: Instant) -> Outcome {
        let Some((match_index, found)) =
            match_index.and_then(|index| Some((index, self.matches.get(index)?)))
        else {
            self.last_click = None;
            return Outcome::Continue;
        };
        let is_double_click = self.last_click.is_some_and(|(index, time)| {
            index == match_index && now.duration_since(time) <= DOUBLE_CLICK_TIME
        });
        self.selected = match_index;
        if is_double_click {
            self.last_click = None;
            return Outcome::Connect(found.row_index);
        }
        self.last_click = Some((match_index, now));
        Outcome::Continue
    }

    fn handle_key(&mut self, key: KeyEvent) -> Outcome {
        // AltGr arrives as Ctrl+Alt on Windows, and it types characters such as `@`.
        let is_control = key.modifiers.contains(KeyModifiers::CONTROL)
            && !key.modifiers.contains(KeyModifiers::ALT);
        // Ctrl is the word key on Windows and Linux, and Alt (Option) on macOS and in shells.
        let is_word_key = key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let is_alt_only = key.modifiers == KeyModifiers::ALT;
        match (key.code, is_control) {
            (KeyCode::Esc, _) | (KeyCode::Char('c'), true) => return Outcome::Quit,
            (KeyCode::Enter, _) => {
                return self
                    .selected_row()
                    .map_or(Outcome::Continue, Outcome::Connect);
            }
            (KeyCode::Up, _) | (KeyCode::Char('k' | 'p'), true) => self.select_previous(),
            (KeyCode::Down, _) | (KeyCode::Char('j' | 'n'), true) => self.select_next(),
            // Most Linux and macOS terminals send Ctrl+Backspace as Ctrl+H.
            (KeyCode::Char('w' | 'h'), true) => self.delete_word_before_cursor(),
            (KeyCode::Backspace, _) if is_word_key => self.delete_word_before_cursor(),
            (KeyCode::Backspace, _) => self.delete(self.previous_boundary(), self.cursor),
            (KeyCode::Delete, _) => self.delete(self.cursor, self.next_boundary()),
            (KeyCode::Char('u'), true) => self.delete(0, self.query.len()),
            (KeyCode::Left, _) if is_word_key => self.move_to_previous_word(),
            (KeyCode::Right, _) if is_word_key => self.move_to_next_word(),
            // Shells use Alt+B and Alt+F, and macOS Terminal sends Option+Left and Option+Right as these.
            (KeyCode::Char('b'), _) if is_alt_only => self.move_to_previous_word(),
            (KeyCode::Char('f'), _) if is_alt_only => self.move_to_next_word(),
            (KeyCode::Left, _) => self.cursor = self.previous_boundary(),
            (KeyCode::Right, _) => self.cursor = self.next_boundary(),
            (KeyCode::Home, _) => self.cursor = 0,
            (KeyCode::End, _) => self.cursor = self.query.len(),
            (KeyCode::Char(character), false) => {
                self.query.insert(self.cursor, character);
                self.cursor += character.len_utf8();
                self.refilter();
            }
            _ => {}
        }
        Outcome::Continue
    }

    fn selected_row(&self) -> Option<usize> {
        self.matches.get(self.selected).map(|found| found.row_index)
    }

    fn select_previous(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    fn select_next(&mut self) {
        if self.selected + 1 < self.matches.len() {
            self.selected += 1;
        }
    }

    /// Deletes `query[start..end]` and leaves the cursor at `start`.
    fn delete(&mut self, start: usize, end: usize) {
        if start == end {
            return;
        }
        self.query.replace_range(start..end, "");
        self.cursor = start;
        self.refilter();
    }

    fn move_to_previous_word(&mut self) {
        self.cursor = word_start_before(&self.query, self.cursor);
    }

    fn move_to_next_word(&mut self) {
        self.cursor = word_end_after(&self.query, self.cursor);
    }

    fn delete_word_before_cursor(&mut self) {
        self.delete(word_start_before(&self.query, self.cursor), self.cursor);
    }

    /// The cursor position one character to the left, or the cursor itself at the start.
    fn previous_boundary(&self) -> usize {
        self.query[..self.cursor]
            .chars()
            .next_back()
            .map_or(self.cursor, |character| self.cursor - character.len_utf8())
    }

    /// The cursor position one character to the right, or the cursor itself at the end.
    fn next_boundary(&self) -> usize {
        self.query[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |character| self.cursor + character.len_utf8())
    }

    fn refilter(&mut self) {
        self.matches = self.filter.filter(&self.row_texts, &self.query);
        self.selected = 0;
        self.scroll_offset = 0;
        // The same match index may now be a different host.
        self.last_click = None;
    }

    /// Scrolls the least distance that keeps the selected row in view.
    fn scroll_to_selection(&mut self, visible_rows: usize) {
        if self.selected < self.scroll_offset {
            self.scroll_offset = self.selected;
        } else if visible_rows > 0 && self.selected >= self.scroll_offset + visible_rows {
            self.scroll_offset = self.selected + 1 - visible_rows;
        }
    }
}

/// Where the word before `cursor` starts, skipping any spaces just before the cursor.
fn word_start_before(text: &str, cursor: usize) -> usize {
    let before = text[..cursor].trim_end_matches(' ');
    before.rfind(' ').map_or(0, |space| space + 1)
}

/// Where the word after `cursor` ends, skipping any spaces just after the cursor.
fn word_end_after(text: &str, cursor: usize) -> usize {
    let after = &text[cursor..];
    let word = after.trim_start_matches(' ');
    let word_start = cursor + after.len() - word.len();
    word.find(' ')
        .map_or(text.len(), |space| word_start + space)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    Plain,
    Dim,
    Strong,
    Accent,
    /// A character that matched the query.
    Highlight,
    /// A column title. Nothing else is underlined, so titles do not look like row text.
    Title,
}

impl Style {
    fn apply(self, text: String, is_selected: bool) -> StyledContent<String> {
        let styled = match self {
            Style::Plain => text.stylize(),
            Style::Dim => text.dim(),
            Style::Strong => text.bold(),
            Style::Accent => text.cyan(),
            Style::Highlight => text.cyan().bold(),
            Style::Title => text.underlined(),
        };
        if !is_selected {
            return styled;
        }
        match self {
            Style::Plain | Style::Strong => styled.with(SELECTED_FOREGROUND),
            _ => styled,
        }
        .on(SELECTED_BACKGROUND)
    }
}

#[derive(Clone, Default)]
struct Line {
    characters: Vec<(char, Style)>,
    /// The selected host's line, which has a background across the whole terminal width.
    is_selected: bool,
}

#[derive(Clone, Copy)]
enum Emphasis {
    Selected,
    Unselected,
}

/// Column widths fitted to every host, not only the matching ones, so columns stay put while typing.
struct Columns {
    widths: [usize; COLUMN_COUNT],
    /// A column no host uses is left out. Host and Destination always have text, so they are always shown.
    is_shown: [bool; COLUMN_COUNT],
}

impl Columns {
    fn fit(rows: &[Row]) -> Self {
        let widest_cell = |column: usize| {
            rows.iter()
                .map(|row| row.cells[column].width())
                .max()
                .unwrap_or(0)
        };
        Self {
            widths: std::array::from_fn(|column| {
                widest_cell(column).max(COLUMN_TITLES[column].width())
            }),
            is_shown: std::array::from_fn(|column| widest_cell(column) > 0),
        }
    }

    fn render_titles(&self) -> Line {
        let segments = COLUMN_TITLES.map(|title| Segment {
            text: title,
            search_start: 0,
            style: Style::Title,
        });
        self.lay_out(UNSELECTED_MARKER, &segments, &[])
    }

    fn render_row(&self, row: &Row, found: &Match, emphasis: Emphasis) -> Line {
        let (marker, label_style, detail_style) = match emphasis {
            Emphasis::Selected => (SELECTED_MARKER, Style::Strong, Style::Plain),
            Emphasis::Unselected if row.is_pinned => (PINNED_MARKER, Style::Plain, Style::Dim),
            Emphasis::Unselected => (UNSELECTED_MARKER, Style::Plain, Style::Dim),
        };
        // Each cell's start in the search text, which is the cells joined by single spaces.
        let mut search_start = 0;
        let segments: [Segment; COLUMN_COUNT] = std::array::from_fn(|column| {
            let text = row.cells[column].as_str();
            let segment = Segment {
                text,
                search_start,
                style: if column < LABEL_COLUMNS {
                    label_style
                } else {
                    detail_style
                },
            };
            search_start += text.chars().count() + 1;
            segment
        });
        let mut line = self.lay_out(marker, &segments, &found.positions);
        line.is_selected = matches!(emphasis, Emphasis::Selected);
        line
    }

    /// The marker, then each shown column padded to its width.
    fn lay_out(&self, marker: &str, segments: &[Segment], matched_positions: &[u32]) -> Line {
        let mut line = Line::default();
        push_text(&mut line, marker, Style::Accent);
        let shown_segments = segments
            .iter()
            .enumerate()
            .filter(|&(column, _)| self.is_shown[column]);
        for (shown_index, (column, segment)) in shown_segments.enumerate() {
            if shown_index > 0 {
                push_text(&mut line, COLUMN_GAP, Style::Plain);
            }
            push_segment(&mut line, segment, self.widths[column], matched_positions);
        }
        // Padding at the end of a line shows nothing, so it is removed.
        while line.characters.last() == Some(&(' ', Style::Plain)) {
            line.characters.pop();
        }
        line
    }
}

struct Segment<'a> {
    text: &'a str,
    search_start: usize,
    style: Style,
}

/// Adds the segment's text, highlighting matched characters, then pads it to `width` terminal cells.
fn push_segment(line: &mut Line, segment: &Segment, width: usize, matched_positions: &[u32]) {
    for (offset, character) in segment.text.chars().enumerate() {
        let search_position = u32::try_from(segment.search_start + offset).unwrap_or(u32::MAX);
        let style = if matched_positions.binary_search(&search_position).is_ok() {
            Style::Highlight
        } else {
            segment.style
        };
        line.characters.push((character, style));
    }
    let padding = width.saturating_sub(segment.text.width());
    line.characters
        .extend(std::iter::repeat_n((' ', Style::Plain), padding));
}

fn push_text(line: &mut Line, text: &str, style: Style) {
    line.characters
        .extend(text.chars().map(|character| (character, style)));
}

/// The host rows and their column widths, which do not change while the picker is open.
struct Table {
    rows: Vec<Row>,
    columns: Columns,
    /// Hosts left out by `#sss Hidden`. The count line mentions them, so they are not forgotten.
    hidden_count: usize,
}

impl Table {
    fn new(hosts: &[Host]) -> Self {
        let rows: Vec<Row> = hosts.iter().map(Row::new).collect();
        let columns = Columns::fit(&rows);
        Self {
            rows,
            columns,
            hidden_count: 0,
        }
    }

    /// Builds every line of the picker: the query, the column titles, `visible_rows` rows, then the match count.
    fn render(&self, state: &PickerState, visible_rows: usize) -> Vec<Line> {
        let mut lines = Vec::with_capacity(visible_rows + CHROME_LINES);
        let mut query_line = Line::default();
        push_text(&mut query_line, PROMPT, Style::Accent);
        push_text(&mut query_line, &state.query, Style::Plain);
        lines.push(query_line);
        lines.push(self.columns.render_titles());

        let mut row_lines: Vec<Line> = state
            .matches
            .iter()
            .enumerate()
            .skip(state.scroll_offset)
            .take(visible_rows)
            .map(|(match_index, found)| {
                let emphasis = if match_index == state.selected {
                    Emphasis::Selected
                } else {
                    Emphasis::Unselected
                };
                self.columns
                    .render_row(&self.rows[found.row_index], found, emphasis)
            })
            .collect();
        // Keep the height fixed while filtering, so the screen does not jump.
        row_lines.resize(visible_rows, Line::default());
        lines.extend(row_lines);

        let hidden = if self.hidden_count > 0 {
            // The plus shows these are on top of the count, not some of the hosts in it.
            format!(" (+{} hidden)", self.hidden_count)
        } else {
            String::new()
        };
        let count = format!(
            "{UNSELECTED_MARKER}{}/{}{hidden}",
            state.matches.len(),
            self.rows.len()
        );
        let mut count_line = Line::default();
        push_text(&mut count_line, &count, Style::Dim);
        lines.push(count_line);
        lines
    }
}

/// An area of the terminal that starts at the line the cursor was on when it opened,
/// or the whole terminal when it is full screen.
struct Screen {
    out: Stdout,
    top: u16,
    height: usize,
    /// The height asked for, which a small terminal can reduce.
    wanted_height: usize,
    /// Whether it uses the terminal's alternate screen and fills it.
    is_fullscreen: bool,
}

impl Screen {
    fn open(wanted_height: usize) -> io::Result<Self> {
        let (_, terminal_rows) = terminal::size()?;
        let height = wanted_height.min(usize::from(terminal_rows)).max(1);
        let mut out = io::stdout();
        // Print blank lines to make room. At the bottom of the terminal this scrolls it up.
        let room_lines = u16::try_from(height - 1).unwrap_or(0);
        for _ in 0..room_lines {
            write!(out, "\r\n")?;
        }
        if room_lines > 0 {
            execute!(out, MoveUp(room_lines))?;
        }
        let (_, top) = cursor::position()?;
        // Raw mode is turned on just before `Self` exists: once it is on, `Drop` must run to turn it off.
        terminal::enable_raw_mode()?;
        let mut screen = Self {
            out,
            top,
            height,
            wanted_height,
            is_fullscreen: false,
        };
        // While the picker is open, mouse events go to sss rather than the terminal, so the wheel can move the selection.
        execute!(screen.out, EnableMouseCapture)?;
        Ok(screen)
    }

    /// Opens on the terminal's alternate screen and fills it.
    /// Leaving the alternate screen puts back what the terminal showed before, so the scrollback stays as it was.
    fn open_fullscreen() -> io::Result<Self> {
        let (_, terminal_rows) = terminal::size()?;
        let mut out = io::stdout();
        execute!(out, EnterAlternateScreen)?;
        if let Err(error) = terminal::enable_raw_mode() {
            let _ = execute!(out, LeaveAlternateScreen);
            return Err(error);
        }
        // A panic message printed on the alternate screen would vanish when `Drop` leaves it,
        // so the terminal is put back before the message is printed.
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let _ = terminal::disable_raw_mode();
            let _ = execute!(
                io::stdout(),
                DisableMouseCapture,
                Show,
                LeaveAlternateScreen
            );
            default_hook(info);
        }));
        // From here `Drop` undoes all of the above: raw mode, the alternate screen and the panic hook.
        let mut screen = Self {
            out,
            top: 0,
            height: usize::from(terminal_rows).max(1),
            wanted_height: usize::MAX,
            is_fullscreen: true,
        };
        execute!(screen.out, EnableMouseCapture)?;
        Ok(screen)
    }

    /// Finds the picker again after the terminal is resized.
    /// Full screen just takes the new height. Inline, this assumes the cursor is still on the query line
    /// after the resize, where `draw` left it.
    fn refit(&mut self) -> io::Result<()> {
        let (_, terminal_rows) = terminal::size()?;
        if self.is_fullscreen {
            self.height = usize::from(terminal_rows).max(1);
            return Ok(());
        }
        let (_, top) = cursor::position()?;
        let rows_below_top = usize::from(terminal_rows.saturating_sub(top));
        self.top = top;
        self.height = self.wanted_height.min(rows_below_top).max(1);
        Ok(())
    }

    /// Redraws the picker without flicker.
    /// The whole frame is built first and written at once, because standard output would otherwise
    /// send it to the terminal in pieces of about 1 KB, and the terminal could show half a frame.
    /// Each line is written over the old one rather than blanked first, and the cursor is hidden while drawing.
    fn draw(&mut self, lines: &[Line], cursor_column: usize) -> io::Result<()> {
        let (terminal_columns, _) = terminal::size()?;
        let width = usize::from(terminal_columns);
        let mut frame = Vec::new();
        queue!(frame, Hide)?;
        for (line_offset, line) in (0u16..).zip(lines.iter().take(self.height)) {
            queue!(frame, MoveTo(0, self.top + line_offset))?;
            let used_width = queue_line(&mut frame, line, width)?;
            // A full line is left alone: at the last column, clearing would erase its last character.
            if used_width < width {
                queue!(frame, Clear(ClearType::UntilNewLine))?;
            }
        }
        let cursor_column = u16::try_from(cursor_column).unwrap_or(u16::MAX);
        queue!(
            frame,
            MoveTo(
                cursor_column.min(terminal_columns.saturating_sub(1)),
                self.top
            ),
            Show
        )?;
        self.out.write_all(&frame)?;
        self.out.flush()
    }
}

/// Writes `line` cut to `width` terminal cells, grouping characters with the same style, and returns the cells used.
/// The selected line is filled to `width` with its background.
fn queue_line(out: &mut impl Write, line: &Line, width: usize) -> io::Result<usize> {
    let visible = &line.characters[..fitting_length(&line.characters, width)];
    for run in visible.chunk_by(|(_, left_style), (_, right_style)| left_style == right_style) {
        let text: String = run.iter().map(|(character, _)| *character).collect();
        queue!(
            out,
            PrintStyledContent(run[0].1.apply(text, line.is_selected))
        )?;
    }
    let used_width: usize = visible
        .iter()
        .map(|(character, _)| character.width().unwrap_or(0))
        .sum();
    if line.is_selected {
        let fill = " ".repeat(width.saturating_sub(used_width));
        queue!(out, PrintStyledContent(Style::Plain.apply(fill, true)))?;
        return Ok(width);
    }
    Ok(used_width)
}

/// How many characters of `line` fit in `width` terminal cells. Wide characters such as CJK and emoji take two.
fn fitting_length(line: &[(char, Style)], width: usize) -> usize {
    let mut used_width = 0;
    line.iter()
        .take_while(|(character, _)| {
            used_width += character.width().unwrap_or(0);
            used_width <= width
        })
        .count()
}

impl Drop for Screen {
    /// Gives the mouse back to the terminal, turns raw mode off, and erases the picker or leaves the alternate screen.
    /// After a panic an inline picker is left in place, because the panic message has been printed over it.
    fn drop(&mut self) {
        // `draw` shows the cursor again at its end, but a failed write could leave it hidden.
        let _ = execute!(self.out, DisableMouseCapture, Show);
        let _ = terminal::disable_raw_mode();
        if self.is_fullscreen {
            // After a panic, the panic hook has already left the alternate screen.
            // `take_hook` cannot be called while panicking, so the hook stays in place as the program ends.
            if !std::thread::panicking() {
                // Puts back the default panic hook that `open_fullscreen` replaced.
                drop(std::panic::take_hook());
                let _ = execute!(self.out, LeaveAlternateScreen);
            }
            return;
        }
        if std::thread::panicking() {
            let below_picker = usize::from(self.top) + self.height;
            let _ = execute!(
                self.out,
                MoveTo(0, u16::try_from(below_picker).unwrap_or(u16::MAX))
            );
            return;
        }
        let _ = execute!(
            self.out,
            MoveTo(0, self.top),
            Clear(ClearType::FromCursorDown)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(alias: &str, jumps: &[&str]) -> Host {
        Host {
            alias: alias.to_string(),
            host_name: Some(format!("{alias}.example.com")),
            user: Some("admin".to_string()),
            port: None,
            jumps: jumps.iter().map(ToString::to_string).collect(),
            name: None,
            tags: Vec::new(),
            pinned: false,
        }
    }

    fn highlighted_text(line: &Line) -> String {
        line.characters
            .iter()
            .filter(|(_, style)| *style == Style::Highlight)
            .map(|(character, _)| *character)
            .collect()
    }

    fn state_for(hosts: &[Host]) -> PickerState {
        PickerState::new(
            hosts
                .iter()
                .map(|host| Row::new(host).search_text())
                .collect(),
            String::new(),
        )
    }

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn press_control(character: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(character), KeyModifiers::CONTROL)
    }

    fn type_text(state: &mut PickerState, text: &str) {
        for character in text.chars() {
            state.handle_key(press(KeyCode::Char(character)));
        }
    }

    fn line_text(line: &Line) -> String {
        line.characters
            .iter()
            .map(|(character, _)| *character)
            .collect()
    }

    fn sample_hosts() -> Vec<Host> {
        vec![
            host("web", &[]),
            host("db", &["bastion"]),
            host("deep", &["gw", "bastion"]),
        ]
    }

    #[test]
    fn enter_connects_to_selected_host() {
        let mut state = state_for(&sample_hosts());
        state.handle_key(press(KeyCode::Down));
        assert_eq!(state.handle_key(press(KeyCode::Enter)), Outcome::Connect(1));
    }

    #[test]
    fn starts_with_the_given_query() {
        let hosts = sample_hosts();
        let texts = hosts
            .iter()
            .map(|host| Row::new(host).search_text())
            .collect();
        let state = PickerState::new(texts, "gw".to_string());
        assert_eq!(state.query, "gw");
        assert_eq!(state.selected_row(), Some(2));
        assert_eq!(state.matches.len(), 1);
    }

    #[test]
    fn click_selects_and_double_click_connects() {
        let mut state = state_for(&sample_hosts());
        let start = Instant::now();
        assert_eq!(state.click(Some(1), start), Outcome::Continue);
        assert_eq!(state.selected, 1);
        let soon = start + Duration::from_millis(300);
        assert_eq!(state.click(Some(1), soon), Outcome::Connect(1));
    }

    #[test]
    fn slow_or_different_second_click_only_selects() {
        let mut state = state_for(&sample_hosts());
        let start = Instant::now();
        state.click(Some(1), start);
        assert_eq!(
            state.click(Some(1), start + Duration::from_secs(1)),
            Outcome::Continue
        );
        assert_eq!(
            state.click(Some(2), start + Duration::from_millis(1100)),
            Outcome::Continue
        );
        assert_eq!(state.selected, 2);
        assert_eq!(state.click(Some(9), start), Outcome::Continue);
        assert_eq!(state.selected, 2);
    }

    #[test]
    fn a_click_elsewhere_cancels_a_double_click() {
        let mut state = state_for(&sample_hosts());
        let start = Instant::now();
        state.click(Some(1), start);
        state.click(None, start + Duration::from_millis(100));
        assert_eq!(
            state.click(Some(1), start + Duration::from_millis(200)),
            Outcome::Continue
        );
    }

    #[test]
    fn selection_stops_at_the_ends() {
        let mut state = state_for(&sample_hosts());
        state.handle_key(press(KeyCode::Up));
        assert_eq!(state.selected, 0);
        for _ in 0..5 {
            state.handle_key(press_control('j'));
        }
        assert_eq!(state.selected, 2);
    }

    #[test]
    fn typing_filters_and_resets_selection() {
        let mut state = state_for(&sample_hosts());
        state.handle_key(press(KeyCode::Down));
        type_text(&mut state, "bastion");
        assert_eq!(state.selected, 0);
        assert_eq!(state.selected_row(), Some(1));
        assert_eq!(state.matches.len(), 2);
    }

    #[test]
    fn enter_with_no_matches_does_nothing() {
        let mut state = state_for(&sample_hosts());
        type_text(&mut state, "zzz");
        assert_eq!(state.handle_key(press(KeyCode::Enter)), Outcome::Continue);
    }

    #[test]
    fn escape_and_control_c_quit() {
        let mut state = state_for(&sample_hosts());
        assert_eq!(state.handle_key(press(KeyCode::Esc)), Outcome::Quit);
        assert_eq!(state.handle_key(press_control('c')), Outcome::Quit);
    }

    #[test]
    fn control_w_deletes_last_word_and_control_u_clears() {
        let mut state = state_for(&sample_hosts());
        type_text(&mut state, "db via ");
        state.handle_key(press_control('w'));
        assert_eq!(state.query, "db ");
        state.handle_key(press_control('u'));
        assert_eq!(state.query, "");
    }

    #[test]
    fn control_and_alt_backspace_and_control_h_delete_a_word() {
        let mut state = state_for(&sample_hosts());
        type_text(&mut state, "a bb cc dd");
        state.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::CONTROL));
        assert_eq!(state.query, "a bb cc ");
        state.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT));
        assert_eq!(state.query, "a bb ");
        state.handle_key(press_control('h'));
        assert_eq!(state.query, "a ");
        state.handle_key(press(KeyCode::Backspace));
        assert_eq!(state.query, "a");
    }

    #[test]
    fn edits_at_the_cursor() {
        let mut state = state_for(&sample_hosts());
        type_text(&mut state, "prdé");
        state.handle_key(press(KeyCode::Left));
        state.handle_key(press(KeyCode::Left));
        type_text(&mut state, "o");
        assert_eq!(state.query, "prodé");
        state.handle_key(press(KeyCode::Delete));
        assert_eq!(state.query, "proé");
        state.handle_key(press(KeyCode::End));
        state.handle_key(press(KeyCode::Backspace));
        assert_eq!(state.query, "pro");
        state.handle_key(press(KeyCode::Home));
        state.handle_key(press(KeyCode::Backspace));
        type_text(&mut state, "^");
        assert_eq!(state.query, "^pro");
        assert_eq!(state.cursor, 1);
    }

    #[test]
    fn moving_the_cursor_keeps_the_selection() {
        let mut state = state_for(&sample_hosts());
        state.handle_key(press(KeyCode::Down));
        state.handle_key(press(KeyCode::Left));
        state.handle_key(press(KeyCode::Home));
        assert_eq!(state.selected, 1);
    }

    #[test]
    fn control_arrows_move_by_word() {
        let mut state = state_for(&sample_hosts());
        type_text(&mut state, "aa  bb cc");
        let control = |code| KeyEvent::new(code, KeyModifiers::CONTROL);
        state.handle_key(control(KeyCode::Left));
        assert_eq!(state.cursor, 7);
        state.handle_key(control(KeyCode::Left));
        assert_eq!(state.cursor, 4);
        state.handle_key(control(KeyCode::Left));
        assert_eq!(state.cursor, 0);
        state.handle_key(control(KeyCode::Left));
        assert_eq!(state.cursor, 0);
        state.handle_key(control(KeyCode::Right));
        assert_eq!(state.cursor, 2);
        state.handle_key(control(KeyCode::Right));
        assert_eq!(state.cursor, 6);
        state.handle_key(control(KeyCode::Right));
        assert_eq!(state.cursor, 9);
        state.handle_key(control(KeyCode::Right));
        assert_eq!(state.cursor, 9);
    }

    #[test]
    fn alt_arrows_and_alt_b_f_move_by_word() {
        let mut state = state_for(&sample_hosts());
        type_text(&mut state, "aa bb");
        let alt = |code| KeyEvent::new(code, KeyModifiers::ALT);
        state.handle_key(alt(KeyCode::Left));
        assert_eq!(state.cursor, 3);
        state.handle_key(alt(KeyCode::Char('b')));
        assert_eq!(state.cursor, 0);
        state.handle_key(alt(KeyCode::Right));
        assert_eq!(state.cursor, 2);
        state.handle_key(alt(KeyCode::Char('f')));
        assert_eq!(state.cursor, 5);
        assert_eq!(state.query, "aa bb");
    }

    #[test]
    fn control_w_deletes_only_the_word_before_the_cursor() {
        let mut state = state_for(&sample_hosts());
        type_text(&mut state, "aa bb cc");
        state.handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL));
        state.handle_key(press_control('w'));
        assert_eq!(state.query, "aa cc");
        assert_eq!(state.cursor, 3);
    }

    #[test]
    fn altgr_characters_are_typed() {
        let mut state = state_for(&sample_hosts());
        let altgr = KeyModifiers::CONTROL | KeyModifiers::ALT;
        state.handle_key(KeyEvent::new(KeyCode::Char('@'), altgr));
        assert_eq!(state.query, "@");
    }

    #[test]
    fn scrolls_to_keep_selection_visible() {
        let mut state = state_for(&sample_hosts());
        state.selected = 2;
        state.scroll_to_selection(2);
        assert_eq!(state.scroll_offset, 1);
        state.selected = 0;
        state.scroll_to_selection(2);
        assert_eq!(state.scroll_offset, 0);
    }

    #[test]
    fn renders_aligned_columns_with_jump_hosts() {
        let hosts = sample_hosts();
        let state = state_for(&hosts);
        let lines = Table::new(&hosts).render(&state, 3);
        let texts: Vec<String> = lines.iter().map(line_text).collect();
        assert_eq!(
            texts,
            [
                "> ",
                "  Host  Destination             Via",
                "▸ web   admin@web.example.com",
                "  db    admin@db.example.com    bastion",
                "  deep  admin@deep.example.com  gw → bastion",
                "  3/3",
            ]
        );
    }

    #[test]
    fn render_keeps_height_when_few_matches() {
        let hosts = sample_hosts();
        let mut state = state_for(&hosts);
        type_text(&mut state, "gw");
        let lines = Table::new(&hosts).render(&state, 3);
        assert_eq!(lines.len(), 6);
        assert_eq!(line_text(&lines[5]), "  1/3");
    }

    #[test]
    fn count_line_mentions_hidden_hosts() {
        let hosts = sample_hosts();
        let state = state_for(&hosts);
        let mut table = Table::new(&hosts);
        assert_eq!(line_text(&table.render(&state, 3)[5]), "  3/3");
        table.hidden_count = 5;
        assert_eq!(line_text(&table.render(&state, 3)[5]), "  3/3 (+5 hidden)");
    }

    #[test]
    fn wide_characters_count_as_two_cells() {
        let line: Vec<(char, Style)> = "a漢b"
            .chars()
            .map(|character| (character, Style::Plain))
            .collect();
        assert_eq!(fitting_length(&line, 3), 2);
        assert_eq!(fitting_length(&line, 4), 3);
    }

    #[test]
    fn columns_are_padded_by_display_width() {
        let hosts = vec![host("漢字", &[]), host("abcd", &[])];
        let state = state_for(&hosts);
        let lines = Table::new(&hosts).render(&state, 2);
        let destination_start = |line: &Line| {
            let text = line_text(line);
            text[..text.find("admin").unwrap()].width()
        };
        assert_eq!(destination_start(&lines[2]), destination_start(&lines[3]));
    }

    #[test]
    fn highlights_the_right_character_after_combining_accents() {
        // "e" followed by a combining acute accent is two characters but one grapheme cluster.
        let hosts = vec![host("ce\u{301}x", &[])];
        let mut state = state_for(&hosts);
        type_text(&mut state, "x");
        let lines = Table::new(&hosts).render(&state, 1);
        assert_eq!(highlighted_text(&lines[2]), "x");
    }

    #[test]
    fn highlights_matched_characters() {
        let hosts = sample_hosts();
        let mut state = state_for(&hosts);
        type_text(&mut state, "web");
        let lines = Table::new(&hosts).render(&state, 1);
        assert_eq!(highlighted_text(&lines[2]), "web");
    }

    fn tagged_hosts() -> Vec<Host> {
        let mut database = host("db", &[]);
        database.name = Some("Production database".to_string());
        database.tags = vec!["server".to_string(), "prod".to_string()];
        vec![database, host("web", &[])]
    }

    #[test]
    fn only_the_selected_row_is_marked_selected() {
        let hosts = sample_hosts();
        let mut state = state_for(&hosts);
        state.handle_key(press(KeyCode::Down));
        let lines = Table::new(&hosts).render(&state, 3);
        let selected: Vec<bool> = lines.iter().map(|line| line.is_selected).collect();
        assert_eq!(selected, [false, false, false, true, false, false]);
    }

    #[test]
    fn renders_name_and_comma_separated_tags() {
        let hosts = tagged_hosts();
        let state = state_for(&hosts);
        let lines = Table::new(&hosts).render(&state, 2);
        let texts: Vec<String> = lines.iter().map(line_text).collect();
        assert_eq!(
            texts,
            [
                "> ",
                "  Name                 Host  Destination            Tags",
                "▸ Production database  db    admin@db.example.com   server, prod",
                "                       web   admin@web.example.com",
                "  2/2",
            ]
        );
    }

    #[test]
    fn pinned_rows_are_marked_unless_selected() {
        let mut hosts = sample_hosts();
        hosts[0].pinned = true;
        hosts[1].pinned = true;
        let state = state_for(&hosts);
        let lines = Table::new(&hosts).render(&state, 3);
        let markers: Vec<String> = lines[2..5]
            .iter()
            .map(|line| line_text(line).chars().take(2).collect())
            .collect();
        assert_eq!(markers, ["▸ ", "• ", "  "]);
    }

    #[test]
    fn highlights_matches_in_name_and_tags() {
        let hosts = tagged_hosts();
        let mut state = state_for(&hosts);
        type_text(&mut state, "prod");
        let lines = Table::new(&hosts).render(&state, 1);
        assert_eq!(highlighted_text(&lines[2]), "prod");
        state.handle_key(press_control('u'));
        type_text(&mut state, "server");
        let lines = Table::new(&hosts).render(&state, 1);
        assert_eq!(highlighted_text(&lines[2]), "server");
    }
}
