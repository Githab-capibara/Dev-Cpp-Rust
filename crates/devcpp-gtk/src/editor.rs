//! The source editor widget: a GtkSourceView with Dev-C++ style behaviour.
//!
//! Code completion is implemented with a plain GTK4 popover (list box) driven
//! by the headless completion engine in `devcpp-core`, because
//! `GtkSourceCompletionWords` only accepts a fixed word list at construction
//! time while the IDE needs the live project symbol index.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::gdk;
use gtk::prelude::*;
use sourceview::prelude::*;
use sourceview::LanguageManager;

use devcpp_core::completion;
use devcpp_core::symbols::{CompletionCandidate, SymbolIndex};

/// The gutter-mark category this editor's bookmarks are registered under.
pub const BOOKMARK_CATEGORY: &str = "devcpp-bookmark";

/// A caret observer, called with `(line, column)` after every move.
type CursorHook = Box<dyn Fn(u32, u32)>;

/// The registered caret observers of an editor.
type CursorHooks = RefCell<Vec<CursorHook>>;

/// Completion behaviour knobs applied from Editor Options → Completion.
///
/// They gate the automatic popups; `Ctrl+Space` stays a manual request that
/// always shows whatever the index has.
#[derive(Debug, Clone)]
pub struct CompletionPrefs {
    /// Automatic popups are enabled at all.
    pub enabled: bool,
    /// The popup follows a `.` member access.
    pub trigger_dot: bool,
    /// The popup follows a `->` member access.
    pub trigger_arrow: bool,
    /// The popup only appears once the typed prefix reaches this length.
    pub min_chars: u16,
    /// Candidates come from the project symbol index.
    pub symbol_index: bool,
    /// Prefix matching against the index is case sensitive.
    pub case_sensitive: bool,
}

impl Default for CompletionPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            trigger_dot: true,
            trigger_arrow: true,
            min_chars: 2,
            symbol_index: true,
            case_sensitive: false,
        }
    }
}

/// A single open source file.
pub struct Editor {
    /// The notebook page widget.
    pub widget: gtk::Box,
    /// The source view.
    pub view: sourceview::View,
    /// The buffer.
    pub buffer: sourceview::Buffer,
    /// Path of the file on disk.
    pub path: RefCell<PathBuf>,
    /// Whether the buffer has unsaved changes.
    pub modified: RefCell<bool>,
    /// Encoding recorded for the document on load: `true` is UTF-8, `false`
    /// is the ANSI (Latin-1) fallback the `utf8` editor option selects.
    pub doc_utf8: RefCell<bool>,
    /// Line-ending style recorded on load: `"LF"` or `"CRLF"`.
    pub doc_eol: RefCell<String>,
    /// Text last written to disk; undo back to this state is clean.
    saved_text: RefCell<String>,
    /// The completion popup.
    completion: gtk::Popover,
    completion_list: gtk::ListBox,
    candidates: Rc<RefCell<Vec<CompletionCandidate>>>,
    index: Rc<RefCell<SymbolIndex>>,
    /// Completion behaviour knobs, refreshed by `apply_editor_config`.
    prefs: Rc<RefCell<CompletionPrefs>>,
    /// The find/replace bar shown above the view.
    find_bar: gtk::Box,
    find_entry: gtk::Entry,
    find_info: gtk::Label,
    replace_row: gtk::Box,
    replace_entry: gtk::Entry,
    /// Live search context of the buffer (rebuilt when the bar shows).
    search: RefCell<Option<sourceview::SearchContext>>,
    /// Search mode checkboxes, kept so `ensure_search` can read them.
    opt_case: gtk::CheckButton,
    opt_regex: gtk::CheckButton,
    opt_word: gtk::CheckButton,
    /// Text snapshots for undo, oldest first.
    undo_history: RefCell<Vec<String>>,
    /// Text snapshots for redo, newest first.
    redo_history: RefCell<Vec<String>>,
    /// Baseline text of the last settled edit batch.
    last_sample: Rc<RefCell<String>>,
    /// Whether an edit batch is still accumulating changes.
    batch_open: Rc<Cell<bool>>,
    /// True while undo/redo replace the buffer. Their buffer-change signal
    /// must not feed the history again.
    restoring: Cell<bool>,
    /// Remove trailing whitespace when saving.
    trim_trailing_whitespace: Cell<bool>,
    /// Keep rotated backups when saving.
    backup_enabled: Cell<bool>,
    /// Number of backups to rotate.
    backup_count: Cell<u8>,
    /// Fired after every caret move with `(line, column)`, 1-based.
    cursor_hooks: CursorHooks,
    /// Bookmark `(slot, line)` pairs in line order; each line also carries a
    /// gutter mark in the category `BOOKMARK_CATEGORY`, named by its slot.
    slots: RefCell<Vec<(u8, u32)>>,
}

impl Editor {
    /// Creates an editor for `path`, loading the file when it exists.
    pub fn new(path: &Path, index: Rc<RefCell<SymbolIndex>>) -> Rc<Self> {
        let buffer = sourceview::Buffer::new(None);
        let view = sourceview::View::with_buffer(&buffer);
        view.set_show_line_numbers(true);
        view.set_highlight_current_line(true);
        view.set_auto_indent(true);
        view.set_insert_spaces_instead_of_tabs(true);
        view.set_tab_width(4);
        view.set_monospace(true);

        let scroller = gtk::ScrolledWindow::builder()
            .hexpand(true)
            .vexpand(true)
            .child(&view)
            .build();

        // Find and replace bar, hidden until Find/Replace is invoked.
        let find_entry = gtk::Entry::builder()
            .placeholder_text("Find")
            .hexpand(true)
            .build();
        let replace_entry = gtk::Entry::builder()
            .placeholder_text("Replace with")
            .hexpand(true)
            .build();
        let find_info = gtk::Label::new(None);
        let prev_button = gtk::Button::with_label("Previous");
        let next_button = gtk::Button::with_label("Next");
        let replace_button = gtk::Button::with_label("Replace");
        let replace_all_button = gtk::Button::with_label("Replace All");
        let close_button = gtk::Button::with_label("×");
        // Search-mode toggles, like the find bars of Dev-C++ / SciTE.
        let opt_case = gtk::CheckButton::builder()
            .label("Match case")
            .halign(gtk::Align::Center)
            .build();
        let opt_regex = gtk::CheckButton::builder()
            .label("Regex")
            .halign(gtk::Align::Center)
            .build();
        let opt_word = gtk::CheckButton::builder()
            .label("Word")
            .halign(gtk::Align::Center)
            .build();

        let find_row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .margin_top(4)
            .margin_bottom(4)
            .margin_start(6)
            .margin_end(6)
            .build();
        find_row.append(&find_entry);
        find_row.append(&prev_button);
        find_row.append(&next_button);
        find_row.append(&opt_case);
        find_row.append(&opt_regex);
        find_row.append(&opt_word);
        find_row.append(&find_info);
        find_row.append(&close_button);
        let replace_row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .margin_bottom(4)
            .margin_start(6)
            .margin_end(6)
            .build();
        replace_row.append(&replace_entry);
        replace_row.append(&replace_button);
        replace_row.append(&replace_all_button);

        let find_bar = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .build();
        find_bar.append(&find_row);
        find_bar.append(&replace_row);
        find_bar.set_visible(false);

        let widget = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .build();
        widget.append(&find_bar);
        widget.append(&scroller);

        // Completion popup: a popover with a list of candidates.
        let completion_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .build();
        let completion_scroll = gtk::ScrolledWindow::builder()
            .max_content_height(240)
            .propagate_natural_width(true)
            .child(&completion_list)
            .build();
        let completion = gtk::Popover::builder()
            .child(&completion_scroll)
            .has_arrow(false)
            .build();

        let editor = Rc::new(Self {
            widget,
            view,
            buffer,
            path: RefCell::new(path.to_path_buf()),
            modified: RefCell::new(false),
            doc_utf8: RefCell::new(true),
            doc_eol: RefCell::new("LF".to_string()),
            saved_text: RefCell::new(String::new()),
            completion,
            completion_list,
            candidates: Rc::new(RefCell::new(Vec::new())),
            index,
            prefs: Rc::new(RefCell::new(CompletionPrefs::default())),
            find_bar,
            find_entry,
            find_info,
            replace_row,
            replace_entry,
            search: RefCell::new(None),
            opt_case,
            opt_regex,
            opt_word,
            undo_history: RefCell::new(Vec::new()),
            redo_history: RefCell::new(Vec::new()),
            last_sample: Rc::new(RefCell::new(String::new())),
            batch_open: Rc::new(Cell::new(false)),
            restoring: Cell::new(false),
            trim_trailing_whitespace: Cell::new(false),
            backup_enabled: Cell::new(false),
            backup_count: Cell::new(1),
            cursor_hooks: RefCell::new(Vec::new()),
            slots: RefCell::new(Vec::new()),
        });
        editor.install_bookmark_gutter();
        editor.load();
        editor.last_sample.replace(editor.text());
        editor.install_completion();
        // Caret moves must reach the status bar's `Line: X Col: Y` field;
        // `notify::cursor-position` is the only signal that fires for every
        // move, including mouse clicks and arrow keys.
        let weak = Rc::downgrade(&editor);
        editor
            .buffer
            .connect_notify_local(Some("cursor-position"), move |_, _| {
                if let Some(editor) = weak.upgrade() {
                    editor.fire_cursor_hooks();
                }
            });
        Self::install_find_bar(
            &editor,
            &prev_button,
            &next_button,
            &replace_button,
            &replace_all_button,
            &close_button,
        );
        Self::install_undo(&editor);
        Self::install_change_hub(&editor);
        editor
    }

    /// Reads the file into the buffer.
    pub fn load(&self) {
        let path = self.path.borrow().clone();
        if let Ok(bytes) = std::fs::read(&path) {
            let text = decode_doc(&bytes, *self.doc_utf8.borrow());
            let eol = if bytes.windows(2).any(|pair| pair == b"\r\n") {
                "CRLF"
            } else {
                "LF"
            };
            self.doc_eol.replace(eol.to_string());
            self.buffer.set_text(&text);
            self.modified.replace(false);
            self.saved_text.replace(text.clone());
            self.last_sample.replace(text);
        }
    }

    /// Writes the buffer to disk.
    ///
    /// # Errors
    /// Returns an error when the file cannot be written.
    pub fn save(&self) -> std::io::Result<()> {
        let path = self.path.borrow().clone();
        let mut text = self.text();
        if self.trim_trailing_whitespace.get() {
            text = trim_trailing_whitespace(&text);
        }
        self.write_backup(&path)?;
        std::fs::write(&path, encode_doc(&text, *self.doc_utf8.borrow()))?;
        self.modified.replace(false);
        self.saved_text.replace(text.clone());
        self.last_sample.replace(text);
        Ok(())
    }

    /// Writes the buffer to `path` and makes it the editor's new location.
    ///
    /// # Errors
    /// Returns an error when the file cannot be written.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        let mut text = self.text();
        if self.trim_trailing_whitespace.get() {
            text = trim_trailing_whitespace(&text);
        }
        self.write_backup(path)?;
        std::fs::write(path, encode_doc(&text, *self.doc_utf8.borrow()))?;
        self.modified.replace(false);
        self.saved_text.replace(text.clone());
        self.last_sample.replace(text);
        self.path.replace(path.to_path_buf());
        Ok(())
    }

    /// The current text of the buffer.
    #[must_use]
    pub fn text(&self) -> String {
        self.buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), false)
            .to_string()
    }

    /// Replaces the whole buffer with `text`, keeping it in the undo history.
    ///
    /// Dev-C++ applies AStyle to a scratch file and reloads it; here the
    /// formatter text is applied to the live buffer so Ctrl+Z still works.
    pub fn set_text(&self, text: &str) {
        self.snapshot_undo();
        // A fresh edit invalidates any state that can be redone.
        self.redo_history.borrow_mut().clear();
        self.restoring.set(true);
        let mut start = self.buffer.start_iter();
        let mut end = self.buffer.end_iter();
        self.buffer.delete(&mut start, &mut end);
        self.buffer.insert(&mut start, text);
        self.restoring.set(false);
        self.refresh_modified();
    }

    /// The cursor line, 1-based.
    #[must_use]
    pub fn cursor_line(&self) -> u32 {
        let iter = self.buffer.iter_at_mark(&self.buffer.get_insert());
        (iter.line() + 1) as u32
    }

    /// Registers a callback fired after every caret move with `(line, column)`,
    /// both 1-based.
    ///
    /// The status bar keeps Dev-C++'s position field this way, instead of
    /// the editor owning the widget.
    pub fn on_cursor_moved(&self, callback: impl Fn(u32, u32) + 'static) {
        self.cursor_hooks.borrow_mut().push(Box::new(callback));
    }

    /// Runs every registered caret callback once.
    fn fire_cursor_hooks(&self) {
        let line = self.cursor_line();
        let column = self.cursor_column();
        for hook in self.cursor_hooks.borrow().iter() {
            hook(line, column);
        }
    }

    /// The cursor column, 1-based and counted in characters.
    #[must_use]
    pub fn cursor_column(&self) -> u32 {
        let iter = self.buffer.iter_at_mark(&self.buffer.get_insert());
        (iter.line_offset() + 1) as u32
    }

    // --- Bookmark gutter (Dev-C++ F2 / Shift+F2) ----------------------------

    /// A bookmark mark on `line`, if one already exists.
    pub fn bookmark_mark(&self, line: u32) -> Option<sourceview::Mark> {
        let target = line.saturating_sub(1) as i32;
        self.buffer
            .iter_at_line(target)?
            .marks()
            .into_iter()
            .map(|mark| mark.downcast::<sourceview::Mark>())
            .find_map(|mark| mark.ok())
            .filter(|mark| mark.category() == glib::GString::from(BOOKMARK_CATEGORY).as_str())
    }

    /// Creates the gutter mark of a bookmark on `line`, named by its slot.
    ///
    /// The slot number rides in the mark name so the gutter renderer can
    /// paint the digit without a second copy of the truth in the editor.
    fn create_bookmark_mark(&self, line: u32, slot: u8) -> Option<sourceview::Mark> {
        let iter = self.buffer.iter_at_line(line.saturating_sub(1) as i32)?;
        Some(
            self.buffer
                .create_source_mark(Some(&slot.to_string()), BOOKMARK_CATEGORY, &iter),
        )
    }

    /// Registers the numbered bookmark column, once per editor.
    ///
    /// Dev-C++ paints the bookmark digit in the leftmost gutter column,
    /// left of the line numbers; the renderer reads the slot from the mark
    /// of each line, so nothing extra is kept here.
    fn install_bookmark_gutter(&self) {
        let renderer = crate::bookmark_gutter::BookmarkGutterRenderer::new();
        let gutter = sourceview::prelude::ViewExt::gutter(&self.view, gtk::TextWindowType::Left);
        // The gutter sorts renderers left to right by position and files the
        // line numbers at -30 (GTK_SOURCE_VIEW_GUTTER_POSITION_LINES); one
        // step further left keeps the bookmark column leftmost, as Dev-C++
        // paints it.
        gutter.insert(&renderer, -40);
    }

    /// The `(slot, line)` pairs of this file's bookmarks, in line order.
    ///
    /// The gutter paints the digit from the mark itself; this list is what
    /// the goto and the free-slot search answer from, mirroring the mark
    /// whenever one is created or removed.
    fn slot_pairs(&self) -> Vec<(u8, u32)> {
        self.slots.borrow().clone()
    }

    /// The line of a bookmark slot, when the slot holds one.
    fn bookmark_line(&self, slot: u8) -> Option<u32> {
        self.slot_pairs()
            .into_iter()
            .find(|(s, _)| *s == slot)
            .map(|(_, line)| line)
    }

    /// Toggles a bookmark on `line` in the first free slot and reports what
    /// happened.
    ///
    /// Returns the message the status bar shows; the gutter updates itself
    /// because the mark lives in the buffer, so an undo or a reload either
    /// keeps or removes it with the text.
    pub fn toggle_bookmark(&self, line: u32) -> String {
        match self.bookmark_mark(line) {
            Some(mark) => {
                let slot = mark.name().and_then(|n| n.as_str().parse::<u8>().ok());
                self.buffer.delete_mark(&mark);
                self.slots.borrow_mut().retain(|(_, l)| *l != line);
                match slot {
                    Some(slot) => format!("Removed bookmark {slot} on line {line}"),
                    None => format!("Removed bookmark on line {line}"),
                }
            }
            None => {
                let used: Vec<u8> = self.slot_pairs().into_iter().map(|(s, _)| s).collect();
                match (0..=9).find(|slot| !used.contains(slot)) {
                    Some(slot) => {
                        if self.create_bookmark_mark(line, slot).is_some() {
                            let mut slots = self.slots.borrow_mut();
                            slots.push((slot, line));
                            slots.sort_unstable_by_key(|(_, line)| *line);
                            drop(slots);
                            format!("Set bookmark {slot} on line {line}")
                        } else {
                            format!("Line {line} is past the end of the file")
                        }
                    }
                    None => "All 10 bookmark slots are in use".to_string(),
                }
            }
        }
    }

    /// Toggles the numbered bookmark slot on `line`, Dev-C++ style.
    ///
    /// The slot holds one line: toggling it on the current line takes the
    /// slot from whoever holds it, and toggling it on a line that already
    /// carries the slot removes it.
    pub fn toggle_bookmark_slot(&self, line: u32, slot: u8) -> String {
        let existing = self.bookmark_mark(line);
        if let Some(mark) = &existing {
            if mark.name().and_then(|n| n.as_str().parse::<u8>().ok()) == Some(slot) {
                self.buffer.delete_mark(mark);
                self.slots.borrow_mut().retain(|(_, l)| *l != line);
                return format!("Removed bookmark {slot} on line {line}");
            }
        }
        // A line carries at most one slot, and a slot at most one line.
        if existing.is_some() {
            self.slots.borrow_mut().retain(|(_, l)| *l != line);
        }
        if let Some(occupant) = self.bookmark_line(slot) {
            if occupant != line {
                self.slots.borrow_mut().retain(|(_, l)| *l != occupant);
                if let Some(mark) = self.bookmark_mark(occupant) {
                    self.buffer.delete_mark(&mark);
                }
            }
        }
        if self.create_bookmark_mark(line, slot).is_some() {
            let mut slots = self.slots.borrow_mut();
            slots.push((slot, line));
            slots.sort_unstable_by_key(|(_, line)| *line);
            drop(slots);
            format!("Set bookmark {slot} on line {line}")
        } else {
            format!("Line {line} is past the end of the file")
        }
    }

    /// Jumps to the line of a numbered slot, when the slot holds one.
    #[must_use]
    pub fn goto_bookmark_slot(&self, slot: u8) -> Option<u32> {
        self.bookmark_line(slot)
    }

    /// Bookmarks of this file, in line order.
    #[must_use]
    pub fn bookmarks(&self) -> Vec<u32> {
        self.slot_pairs()
            .into_iter()
            .map(|(_, line)| line)
            .collect()
    }

    /// The next bookmark at or after the caret, `None` when there is none.
    ///
    /// Dev-C++'s Shift+F2 goes forward only; a file with one bookmark on an
    /// earlier line therefore reports "no bookmark", which is honest about
    /// what the key does.
    #[must_use]
    pub fn next_bookmark(&self) -> Option<u32> {
        let here = self.cursor_line();
        self.bookmarks()
            .into_iter()
            .find(|line| *line > here)
            .or_else(|| self.bookmarks().into_iter().next())
    }

    /// Moves the cursor to `line` (1-based) and scrolls there.
    pub fn goto_line(&self, line: u32) {
        let target = line.saturating_sub(1);
        let Some(mut iter) = self.buffer.iter_at_line(target as i32) else {
            return;
        };
        self.buffer.place_cursor(&iter);
        self.view.scroll_to_iter(&mut iter, 0.25, false, 0.0, 0.0);
    }

    /// Moves the cursor to `line` and `column` (both 1-based), clamping a
    /// column past the line's end. Kept as part of the editor API (Dev-C++
    /// editors position to a match's line and column); used by integration
    /// tests.
    #[allow(dead_code)]
    pub fn goto_column(&self, line: u32, column: u32) {
        let Some(start) = self.buffer.iter_at_line(line.saturating_sub(1) as i32) else {
            self.goto_line(line);
            return;
        };
        // Clamp to the line's own end so a hit column from another buffer
        // cannot throw the caret onto the next line.
        let limit = self.buffer.iter_at_line(start.line()).map_or_else(
            || self.buffer.end_iter(),
            |mut line| {
                if line.forward_to_line_end() {
                    line
                } else {
                    self.buffer.end_iter()
                }
            },
        );
        let mut iter = start;
        iter.forward_chars((limit.offset() - start.offset()).min(column.saturating_sub(1) as i32));
        self.buffer.place_cursor(&iter);
        self.view.scroll_to_iter(&mut iter, 0.25, false, 0.0, 0.0);
    }

    // --- Dev-C++ Edit menu line operations --------------------------------
    //
    // The original exposes them as `actDuplicateLine`, `actDeleteLine`,
    // `actMoveSelUp`, `actMoveSelDown`, `actComment`, `actUncomment`,
    // `actToggleComment`, `actIndent`, `actUnindent`, `actCollapse` and
    // `actUnCollapse`. Every one of them records an undo snapshot first, so
    // Ctrl+Z restores the previous text.

    /// The line the cursor is on, as a `TextIter` at its start.
    fn line_start_iter(&self) -> gtk::TextIter {
        let cursor = self.buffer.iter_at_mark(&self.buffer.get_insert());
        self.buffer
            .iter_at_line(cursor.line())
            .unwrap_or_else(|| self.buffer.start_iter())
    }

    /// An iter past the newline ending the cursor's line (end of buffer if
    /// this is the last line).
    fn line_end_iter(&self) -> gtk::TextIter {
        let mut iter = self.line_start_iter();
        if !iter.ends_line() {
            iter.forward_to_line_end();
        }
        // Keep the newline: `forward_line` on a non-final line lands at the
        // start of the *next* line.
        if iter.line() + 1 == self.buffer.line_count() {
            self.buffer.end_iter()
        } else {
            let mut after = iter;
            after.forward_chars(1);
            after
        }
    }

    /// The text of the cursor's line, excluding its newline.
    fn current_line_text(&self) -> String {
        let start = self.line_start_iter();
        let end = self.line_end_iter();
        self.buffer
            .text(&start, &end, false)
            .trim_end_matches(['\n', '\r'])
            .to_string()
    }

    /// The selection bounds, normalised, or a collapsed selection at the
    /// cursor when nothing is selected.
    #[must_use]
    pub fn selection_bounds(&self) -> (gtk::TextIter, gtk::TextIter) {
        let insert = self.buffer.iter_at_mark(&self.buffer.get_insert());
        let bound = self.buffer.iter_at_mark(&self.buffer.selection_bound());
        if insert.offset() <= bound.offset() {
            (insert, bound)
        } else {
            (bound, insert)
        }
    }

    /// Toggles a `//` comment on the current line only, leaving the rest of
    /// the line intact. Dev-C++ calls this "Toggle Inline Comment".
    pub fn toggle_inline_comment(&self) {
        self.snapshot_undo();
        // Read the whole caret line including its trailing newline so the
        // newline survives the rewrite; the final line may be unterminated.
        let first = self.cursor_line().saturating_sub(1) as i32;
        let mut start = self.buffer.iter_at_line(first).expect("line");
        let mut end = self.line_end_iter();
        let raw = self.buffer.text(&start, &end, true);
        let nl = if raw.ends_with('\n') { "\n" } else { "" };
        let body = raw.trim_end_matches('\n');
        let indent = leading_indent(body);
        let inner = body.trim_start();
        let rewritten = if let Some(stripped) = inner.strip_prefix("//") {
            let stripped = stripped.strip_prefix(' ').unwrap_or(stripped);
            format!("{indent}{stripped}{nl}")
        } else if inner.is_empty() {
            format!("{body}{nl}")
        } else {
            format!("{indent}// {inner}{nl}")
        };
        // `line_end_iter` points just past the newline (or at end iter), so
        // deleting [start, end) removes the line and its newline together.
        self.buffer.delete(&mut start, &mut end);
        let mut cursor = self.buffer.iter_at_line(first).expect("line");
        self.buffer.insert(&mut cursor, &rewritten);
    }

    /// Duplicates the line the cursor is on (`actDuplicateLine`).
    pub fn duplicate_line(&self) {
        self.snapshot_undo();
        let line = self.current_line_text();
        let start = self.line_start_iter();
        let mut end = self.line_end_iter();
        let text = if line.is_empty() {
            "\n".to_string()
        } else {
            format!("{line}\n")
        };
        self.buffer.insert(&mut end, &text);
        // Leave the cursor where it was, so repeated duplication appends.
        self.buffer.place_cursor(&start);
    }

    /// Deletes the line the cursor is on (`actDeleteLine`).
    pub fn delete_line(&self) {
        self.snapshot_undo();
        let mut start = self.line_start_iter();
        let mut end = self.line_end_iter();
        if start == end {
            return;
        }
        self.buffer.delete(&mut start, &mut end);
    }

    /// Swaps the cursor's line with the line above (`actMoveSelUp`).
    pub fn move_line_up(&self) {
        self.move_lines(-1);
    }

    /// Swaps the cursor's line with the line below (`actMoveSelDown`).
    pub fn move_line_down(&self) {
        self.move_lines(1);
    }

    /// Moves the cursor's line by `delta` lines (already clamped in range).
    fn move_lines(&self, delta: i32) {
        let cursor = self.buffer.iter_at_mark(&self.buffer.get_insert());
        let target = cursor.line() + delta;
        if target < 0 || target + 1 >= self.buffer.line_count() {
            return;
        }
        self.snapshot_undo();
        let line = self.current_line_text();
        let mut start = self.line_start_iter();
        let mut end = self.line_end_iter();
        self.buffer.delete(&mut start, &mut end);
        // After the delete, iterators on the moved line are invalid; recompute.
        let target_iter = self
            .buffer
            .iter_at_line(target)
            .expect("target line exists");
        let mut insert_at = target_iter;
        self.buffer.insert(&mut insert_at, &format!("{line}\n"));
        self.buffer.place_cursor(&start);
    }

    /// Rewrites every line in the selection through `transform`.
    ///
    /// The newline structure is preserved exactly: a line that carried a
    /// newline keeps one, the final line without one is also kept without one.
    /// All three of comment/uncomment/indent/unindent are this one function
    /// with a different transform (Dev-C++ implements each one separately,
    /// but they all edit "the selected lines").
    fn rewrite_selected_lines(&self, transform: &dyn Fn(&str) -> String) {
        let (start, end) = self.selection_bounds();
        let first_line = start.line();
        let mut last_line = end.line();
        if end.starts_line() && first_line < last_line {
            // A selection ending at a line start must not touch that line.
            last_line -= 1;
        }
        if last_line < first_line {
            return;
        }
        // Read every line in full, including its trailing newline.
        let whole: Vec<String> = (first_line..=last_line)
            .map(|n| {
                let s = self.buffer.iter_at_line(n).expect("line");
                let mut e = s;
                if !e.ends_line() {
                    e.forward_to_line_end();
                }
                let mut with_nl = e;
                // The last buffer line has no newline of its own.
                if n + 1 < self.buffer.line_count() {
                    with_nl.forward_chars(1);
                }
                self.buffer.text(&s, &with_nl, false).to_string()
            })
            .collect();
        // Delete the range as one span and replace it with the rewrite.
        let mut from = self.buffer.iter_at_line(first_line).expect("line");
        let mut to = self.buffer.iter_at_line(last_line).expect("line");
        if !to.ends_line() {
            to.forward_to_line_end();
        }
        if last_line + 1 < self.buffer.line_count() {
            let mut after = to;
            after.forward_chars(1);
            to = after;
        } else {
            to = self.buffer.end_iter();
        }
        self.snapshot_undo();
        self.buffer.delete(&mut from, &mut to);
        let mut cursor = self.buffer.iter_at_line(first_line).expect("line");
        let rewrite: String = whole.iter().map(|l| transform(l)).collect();
        self.buffer.insert(&mut cursor, &rewrite);
    }

    /// Comments out the selection with `//` (`actComment`).
    pub fn comment_selection(&self) {
        let wrap = |line: &str| -> String {
            let (body, nl) = split_newline(line);
            // Keep the indentation outside the comment marker.
            let indent = leading_indent(&body);
            let inner = body.trim_start();
            if inner.is_empty() {
                return format!("{body}{nl}");
            }
            format!("{indent}// {inner}{nl}")
        };
        self.rewrite_selected_lines(&wrap);
    }

    /// Removes a `//` marker from each selected line (`actUncomment`).
    pub fn uncomment_selection(&self) {
        let wrap = |line: &str| -> String {
            let (body, nl) = split_newline(line);
            let indent = leading_indent(&body);
            let inner = body.trim_start();
            let rest = inner
                .strip_prefix("//")
                .unwrap_or(inner)
                .strip_prefix(' ')
                .unwrap_or_else(|| inner.strip_prefix("//").unwrap_or(inner));
            if rest.is_empty() {
                return format!("{body}{nl}");
            }
            format!("{indent}{rest}{nl}")
        };
        self.rewrite_selected_lines(&wrap);
    }

    /// Comments or uncomments, depending on the first selected line
    /// (`actToggleComment`).
    pub fn toggle_comment_selection(&self) {
        // Dev-C++ toggles per line, not per selection: a block holding both
        // commented and plain lines keeps the commented ones and comments
        // the rest. Checking only the first line turned a mixed block into
        // a wrongly uncommented one.
        let wrap = |line: &str| -> String {
            let (body, nl) = split_newline(line);
            let inner = body.trim_start();
            if inner.is_empty() {
                return format!("{body}{nl}");
            }
            let indent = leading_indent(&body);
            if let Some(stripped) = inner.strip_prefix("//") {
                let stripped = stripped.strip_prefix(' ').unwrap_or(stripped);
                format!("{indent}{stripped}{nl}")
            } else {
                format!("{indent}// {inner}{nl}")
            }
        };
        self.rewrite_selected_lines(&wrap);
    }

    /// Indents the selection by one tab width (`actIndent`).
    pub fn indent_selection(&self) {
        let width = self.tab_width() as usize;
        let pad = " ".repeat(width);
        let wrap = move |line: &str| -> String {
            let (body, nl) = split_newline(line);
            // Blank lines stay blank: the pad would never be seen.
            if body.trim().is_empty() {
                return format!("{body}{nl}");
            }
            format!("{pad}{body}{nl}")
        };
        self.rewrite_selected_lines(&wrap);
    }

    /// Removes one level of indentation from the selection (`actUnindent`).
    pub fn unindent_selection(&self) {
        let width = self.tab_width() as usize;
        let wrap = move |line: &str| -> String {
            let (body, nl) = split_newline(line);
            // A tab counts as a whole level, so mixed indentation drops by
            // exactly one visual stop, matching Dev-C++'s block unindent.
            let removed = body
                .chars()
                .take(width)
                .take_while(|c| *c == ' ' || *c == '\t')
                .count();
            format!("{}{nl}", &body[removed..])
        };
        self.rewrite_selected_lines(&wrap);
    }

    /// The editor's tab width in columns.
    fn tab_width(&self) -> u16 {
        // The GtkSourceView owns the setting; fall back to the project
        // default when it is unavailable.
        u16::try_from(self.view.tab_width()).unwrap_or(4)
    }

    /// Inserts text at the cursor, recording an undo snapshot.
    pub fn insert_at_cursor(&self, text: &str) {
        self.snapshot_undo();
        let mut cursor = self.buffer.iter_at_mark(&self.buffer.get_insert());
        self.buffer.insert(&mut cursor, text);
    }

    /// Inserts a comment header at the cursor. Dev-C++ asks for the header
    /// text; an empty text inserts a neutral banner so the action is useful
    /// from the keyboard.
    pub fn insert_comment_header(&self, header: &str) {
        let text = if header.trim().is_empty() {
            "/***************************************************************************\n *\n * TODO: describe this file\n *\n ***************************************************************************/\n"
                .to_string()
        } else {
            format!("{}\n", header.trim_end())
        };
        self.insert_at_cursor(&text);
    }

    /// Inserts the current date at the cursor (`actInsertDate`).
    pub fn insert_date(&self) {
        let out = std::process::Command::new("date")
            .arg("+%Y-%m-%d")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .unwrap_or_default();
        self.insert_at_cursor(out.trim_end());
    }

    /// Inserts a snippet's code at the cursor (Edit → Insert Snippet).
    pub fn insert_snippet(&self, code: &str) {
        self.insert_at_cursor(code);
    }

    /// Selects the whole lines `first..=last` (1-based), spanning their newlines.
    ///
    /// Dev-C++'s block operations act on the selection, so a test has to be
    /// able to build the same selection the key bindings produce.
    #[allow(dead_code, reason = "used by the editing integration test")]
    pub fn select_lines(&self, first: u32, last: u32) {
        let Some(mut start) = self.buffer.iter_at_line(first.saturating_sub(1) as i32) else {
            return;
        };
        let end = self
            .buffer
            .iter_at_line(last.saturating_sub(1) as i32 + 1)
            .unwrap_or_else(|| self.buffer.end_iter());
        self.buffer.select_range(&start, &end);
        let _ = &mut start;
    }

    /// Selects the whole line the cursor is on.
    pub fn select_line(&self) {
        let start = self.line_start_iter();
        let end = self.line_end_iter();
        self.buffer.select_range(&start, &end);
    }

    /// The text of `line` (1-based), without its newline.
    #[must_use]
    #[allow(dead_code, reason = "used by the editing integration test")]
    pub fn line_text(&self, line: u32) -> String {
        let index = line.saturating_sub(1) as i32;
        let Some(start) = self.buffer.iter_at_line(index) else {
            return String::new();
        };
        let end = self
            .buffer
            .iter_at_line(index + 1)
            .unwrap_or_else(|| self.buffer.end_iter());
        self.buffer
            .text(&start, &end, false)
            .trim_end_matches('\n')
            .to_string()
    }

    /// Selects the whole buffer.
    pub fn select_all(&self) {
        let start = self.buffer.start_iter();
        let end = self.buffer.end_iter();
        self.buffer.select_range(&start, &end);
    }

    /// Sets the language of the buffer from the file extension.
    pub fn apply_language(&self) {
        let manager = LanguageManager::default();
        let ext = self
            .path
            .borrow()
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let language = match ext.as_str() {
            "c" | "h" => manager.language("c"),
            "cpp" | "cxx" | "cc" | "hpp" | "hh" => manager.language("cpp"),
            _ => None,
        };
        if let Some(language) = language {
            self.buffer.set_language(Some(&language));
        }
    }

    /// Computes the candidates for the current cursor position.
    #[must_use]
    pub fn current_candidates(&self) -> Vec<CompletionCandidate> {
        completion_candidates(&self.buffer, &self.index, &self.prefs.borrow())
    }

    /// Shows the completion popup at the cursor.
    pub fn show_completion(&self) {
        let candidates = self.current_candidates();
        if candidates.is_empty() {
            self.completion.popdown();
            return;
        }
        self.update_candidates(&candidates);
        popup_completion(&self.view, &self.completion);
    }

    /// Replaces the candidate list shown in the popup.
    pub fn update_candidates(&self, candidates: &[CompletionCandidate]) {
        self.candidates.replace(candidates.to_vec());
        refill_completion_list(&self.completion_list, candidates);
    }

    /// Pushes `text` onto the undo stack unless it duplicates the newest
    /// snapshot. Capped so a long session cannot grow without bound.
    fn push_undo_snapshot(&self, text: &str) {
        let mut history = self.undo_history.borrow_mut();
        if history.last().is_some_and(|last| last == text) {
            return;
        }
        history.push(text.to_string());
        if history.len() > UNDO_LIMIT {
            history.remove(0);
        }
    }

    /// Records the current text as a snapshot for later undo. Called by
    /// clipboard actions that bypass the ordinary keystroke path.
    pub fn snapshot_undo(&self) {
        let text = self.text();
        let mut history = self.undo_history.borrow_mut();
        if history.last().is_none_or(|last| *last != text) {
            history.push(text);
            if history.len() > UNDO_LIMIT {
                history.remove(0);
            }
        }
    }

    /// Rotates a backup of `path` before it is overwritten.
    ///
    /// Dev-C++ keeps `<name>.bak` and older numbered copies. The newest
    /// backup is `<name>.bak`; older ones are shifted to `.bak.1`, `.bak.2`
    /// and so on.
    fn write_backup(&self, path: &Path) -> std::io::Result<()> {
        if !self.backup_enabled.get() || self.backup_count.get() == 0 {
            return Ok(());
        }
        if !path.exists() {
            return Ok(());
        }
        let count = usize::from(self.backup_count.get());
        let backup = path.with_extension(format!(
            "{}bak",
            path.extension()
                .map(|ext| format!("{}.", ext.to_string_lossy()))
                .unwrap_or_default()
        ));
        for index in (1..count).rev() {
            let from = backup.with_extension(format!("bak.{index}"));
            let to = backup.with_extension(format!("bak.{}", index + 1));
            if from.exists() {
                std::fs::rename(from, to)?;
            }
        }
        if count > 1 {
            std::fs::rename(&backup, backup.with_extension("bak.1"))?;
        }
        std::fs::copy(path, &backup)?;
        Ok(())
    }

    /// Updates the modified flag by comparing the buffer with the last saved
    /// text. Undo can therefore return an editor to a clean state.
    fn refresh_modified(&self) {
        self.modified
            .replace(self.text() != *self.saved_text.borrow());
    }

    /// Restores the state before the last edit batch, if any.
    pub fn undo(&self) {
        let Some(previous) = self.undo_history.borrow_mut().pop() else {
            return;
        };
        let current = self.text();
        if current == previous {
            return;
        }
        self.batch_open.set(false);
        let mut redo = self.redo_history.borrow_mut();
        redo.push(current);
        if redo.len() > UNDO_LIMIT {
            redo.remove(0);
        }
        drop(redo);
        self.restoring.set(true);
        self.replace_text(&previous);
        self.restoring.set(false);
        self.last_sample.replace(previous);
        self.refresh_modified();
    }

    /// Re-applies the state undone by [`Self::undo`].
    pub fn redo(&self) {
        let Some(next) = self.redo_history.borrow_mut().pop() else {
            return;
        };
        let current = self.text();
        if current == next {
            return;
        }
        self.batch_open.set(false);
        let mut history = self.undo_history.borrow_mut();
        history.push(current);
        if history.len() > UNDO_LIMIT {
            history.remove(0);
        }
        drop(history);
        self.restoring.set(true);
        self.replace_text(&next);
        self.restoring.set(false);
        self.last_sample.replace(next);
        self.refresh_modified();
    }

    /// Replaces the whole buffer content with `text`.
    fn replace_text(&self, text: &str) {
        let mut start = self.buffer.start_iter();
        let mut end = self.buffer.end_iter();
        self.buffer.delete(&mut start, &mut end);
        let mut cursor = self.buffer.start_iter();
        self.buffer.insert(&mut cursor, text);
        self.refresh_modified();
    }

    /// Ctrl+Z / Ctrl+Y (and Shift+Ctrl+Z): undo/redo dispatch.
    ///
    /// Snapshots come from the change hub installed in `install_change_hub`
    /// on real buffer
    /// changes, because on Wayland typed characters often arrive as text
    /// commits, and a key controller alone would miss every insertion.
    pub fn install_undo(me: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        let editor = Rc::clone(me);
        keys.connect_key_pressed(move |_, keyval, _, modifiers| {
            if !modifiers.contains(gdk::ModifierType::CONTROL_MASK) {
                return glib::Propagation::Proceed;
            }
            if keyval == gdk::Key::z && !modifiers.contains(gdk::ModifierType::SHIFT_MASK) {
                editor.undo();
                glib::Propagation::Stop
            } else if keyval == gdk::Key::y
                || (keyval == gdk::Key::z && modifiers.contains(gdk::ModifierType::SHIFT_MASK))
            {
                editor.redo();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        me.view.add_controller(keys);
    }

    /// One observer for every buffer mutation.
    ///
    /// It does two jobs: feeds auto-completion after `.`/`->` and drives the
    /// undo batch sampler. Buffer changes are the ground truth for text
    /// edits, unlike keystrokes, which some input stacks deliver as commits.
    fn install_change_hub(me: &Rc<Self>) {
        // --- completion auto-popup --------------------------------------
        let view = me.view.clone();
        let popover = me.completion.clone();
        let list = me.completion_list.clone();
        let candidates = Rc::clone(&me.candidates);
        let index = Rc::clone(&me.index);
        let prefs = Rc::clone(&me.prefs);
        me.buffer.connect_changed(move |_| {
            let view = view.clone();
            let popover = popover.clone();
            let list = list.clone();
            let candidates = Rc::clone(&candidates);
            let index = Rc::clone(&index);
            let prefs = Rc::clone(&prefs);
            glib::idle_add_local_once(move || {
                if !completion_trigger(&view, &prefs.borrow()) {
                    return;
                }
                let Some(buffer) = view.buffer().downcast::<sourceview::Buffer>().ok() else {
                    return;
                };
                let found = completion_candidates(&buffer, &index, &prefs.borrow());
                if found.is_empty() {
                    popover.popdown();
                    return;
                }
                refill_completion_list(&list, &found);
                candidates.replace(found);
                popup_completion(&view, &popover);
            });
        });

        // --- undo batching ----------------------------------------------
        // A batch starts at the first change after the previous one settled
        // (500 ms of quiet) and stores the state from before the batch.
        let last_sample = Rc::clone(&me.last_sample);
        let batch_open = Rc::clone(&me.batch_open);
        let editor_for_batch = Rc::clone(me);
        let buffer_for_batch = me.buffer.clone();
        me.buffer.connect_changed(move |_| {
            editor_for_batch.refresh_modified();
            if editor_for_batch.restoring.get() {
                return;
            }
            // A new edit invalidates redo. Undo/redo restore their own
            // snapshots, so their buffer-change signal must not feed the
            // history again.
            if !batch_open.get() {
                editor_for_batch.redo_history.borrow_mut().clear();
                let previous = last_sample.borrow().clone();
                editor_for_batch.push_undo_snapshot(&previous);
                batch_open.set(true);
                let sample = Rc::clone(&last_sample);
                let open = Rc::clone(&batch_open);
                let buffer = buffer_for_batch.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
                    sample.replace(buffer_text(&buffer));
                    open.set(false);
                });
            }
        });
    }

    fn install_completion(&self) {
        let list = self.completion_list.clone();
        let candidates = Rc::clone(&self.candidates);
        let editor_view = self.view.clone();
        let popover = self.completion.clone();

        list.connect_row_activated(move |_, row| {
            let index = row.index();
            let name = {
                let list = candidates.borrow();
                let Some(candidate) = list.get(index as usize) else {
                    return;
                };
                candidate.name.clone()
            };
            if let Ok(buffer) = editor_view.buffer().downcast::<sourceview::Buffer>() {
                insert_completion_in_buffer(&buffer, &name);
            }
            popover.popdown();
        });

        // Tab / Return accept the selected candidate, Escape closes.
        let key_list = list.clone();
        let key_popover = self.completion.clone();
        let key = gtk::EventControllerKey::new();
        key.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                key_popover.popdown();
                glib::Propagation::Stop
            } else if keyval == gdk::Key::Tab || keyval == gdk::Key::Return {
                if let Some(row) = key_list.selected_row() {
                    row.activate();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            } else {
                glib::Propagation::Proceed
            }
        });
        self.completion.add_controller(key);
    }

    /// Shows the find bar; `with_replace` also reveals the replace row.
    pub fn show_find(&self, with_replace: bool) {
        self.find_bar.set_visible(true);
        self.replace_row.set_visible(with_replace);
        *self.search.borrow_mut() = None;
        self.find_entry.grab_focus();
    }

    /// Hides the find bar and drops the live search context.
    pub fn hide_find(&self) {
        self.find_bar.set_visible(false);
        self.take_search();
    }

    /// Whether the find bar is currently shown.
    #[must_use]
    pub fn find_bar_visible(&self) -> bool {
        self.find_bar.is_visible()
    }

    /// The text to look for, or `None` while the entry is empty.
    fn find_text(&self) -> Option<String> {
        let text = self.find_entry.text().to_string();
        (!text.is_empty()).then_some(text)
    }

    /// Selects the next match after the cursor.
    pub fn find_next(&self) {
        if self.find_text().is_none() {
            self.find_info.set_text("Find: empty");
            return;
        }
        let search = self.ensure_search();
        let Some((start, end, _)) = search
            .as_ref()
            .and_then(|s| s.forward(&self.buffer.iter_at_mark(&self.buffer.get_insert())))
        else {
            self.find_info.set_text("No matches");
            return;
        };
        self.select_match(&start, &end);
    }

    /// Selects the previous match before the cursor.
    pub fn find_prev(&self) {
        if self.find_text().is_none() {
            self.find_info.set_text("Find: empty");
            return;
        }
        let search = self.ensure_search();
        let Some((start, end, _)) = search
            .as_ref()
            .and_then(|s| s.backward(&self.buffer.iter_at_mark(&self.buffer.get_insert())))
        else {
            self.find_info.set_text("No matches");
            return;
        };
        self.select_match(&start, &end);
    }

    /// Replaces the selected match, if the selection is a match.
    pub fn replace_current(&self) {
        let search = self.ensure_search();
        let Some(search) = search.as_ref() else {
            return;
        };
        let Some((mut start, mut end)) = self.buffer.selection_bounds() else {
            return;
        };
        if start == end {
            return;
        }
        let replacement = self.replace_entry.text().to_string();
        if search.replace(&mut start, &mut end, &replacement).is_err() {
            self.find_info.set_text("Replace failed");
            return;
        }
        self.find_next();
    }

    /// Replaces every match in the buffer, reporting the count.
    pub fn replace_all(&self) {
        if self.find_text().is_none() {
            self.find_info.set_text("Find: empty");
            return;
        }
        let search = self.ensure_search();
        let Some(search) = search.as_ref() else {
            return;
        };
        let replacement = self.replace_entry.text().to_string();
        let mut count = 0usize;
        let mut cursor = self.buffer.start_iter();
        while let Some((mut start, mut end, _)) = search.forward(&cursor) {
            if search.replace(&mut start, &mut end, &replacement).is_err() {
                self.find_info.set_text("Replace failed");
                return;
            }
            count += 1;
            cursor = self
                .buffer
                .iter_at_offset(start.offset() + replacement.chars().count() as i32);
        }
        self.find_info
            .set_text(&format!("Replaced {count} match(es)"));
    }

    /// Selects and scrolls to a match.
    fn select_match(&self, start: &gtk::TextIter, end: &gtk::TextIter) {
        self.buffer.select_range(start, end);
        let mut scroll_target = *start;
        self.view
            .scroll_to_iter(&mut scroll_target, 0.25, false, 0.0, 0.0);
        let line = start.line() + 1;
        self.find_info.set_text(&format!("Line {line}"));
    }

    /// The source buffer, for tests and tooling.
    #[must_use]
    #[allow(dead_code, reason = "used by the find_replace integration test")]
    pub fn buffer(&self) -> sourceview::Buffer {
        self.buffer.clone()
    }

    /// Types text into the find entry.
    #[allow(dead_code, reason = "used by the find_replace integration test")]
    pub fn set_find_text(&self, text: &str) {
        self.find_entry.set_text(text);
    }

    /// Types text into the replace entry.
    #[allow(dead_code, reason = "used by the find_replace integration test")]
    pub fn set_replace_text(&self, text: &str) {
        self.replace_entry.set_text(text);
    }

    /// Flips the regex mode checkbox and rebuilds the search context.
    #[allow(dead_code, reason = "used by the find_replace integration test")]
    pub fn set_regex(&self, enabled: bool) {
        self.opt_regex.set_active(enabled);
    }

    /// Flips the match-case checkbox.
    #[allow(dead_code, reason = "used by the find_replace integration test")]
    pub fn set_case(&self, enabled: bool) {
        self.opt_case.set_active(enabled);
    }

    /// Reads the info label, which reports the match line or a failure.
    #[must_use]
    #[allow(dead_code, reason = "used by the find_replace integration test")]
    pub fn find_status(&self) -> String {
        self.find_info.text().to_string()
    }

    /// Creates (once) the search context mirroring the find entry text.
    ///
    /// The mode checkboxes are read on every (re)build, so toggling regex or
    /// case immediately applies — the context is dropped whenever any of them
    /// changes (`ensure_search` then recreates it with the new flags).
    fn ensure_search(&self) -> std::cell::RefMut<'_, Option<sourceview::SearchContext>> {
        if self.search.borrow().is_none() {
            let settings = sourceview::SearchSettings::builder()
                .search_text(self.find_entry.text().to_string())
                .case_sensitive(self.opt_case.is_active())
                .wrap_around(true)
                .regex_enabled(self.opt_regex.is_active())
                .at_word_boundaries(self.opt_word.is_active())
                .build();
            let context = sourceview::SearchContext::new(&self.buffer, Some(&settings));
            context.set_highlight(true);
            *self.search.borrow_mut() = Some(context);
        }
        self.search.borrow_mut()
    }

    /// Drops the live search context (highlight disappears).
    fn take_search(&self) {
        *self.search.borrow_mut() = None;
    }

    /// Drops the search context so the next search re-creates it from the
    /// current entry text and mode checkboxes.
    fn drop_search(&self) {
        if self.find_bar_visible() {
            self.take_search();
        }
    }

    /// Wires the find bar buttons and its keyboard behaviour. Called with the
    /// editor's own `Rc`, so the callbacks can call editor methods.
    pub fn install_find_bar(
        me: &Rc<Self>,
        prev: &gtk::Button,
        next: &gtk::Button,
        replace: &gtk::Button,
        replace_all: &gtk::Button,
        close: &gtk::Button,
    ) {
        // Escape in either entry closes the bar. Each entry needs its own
        // controller: a glib clone shares the underlying object and GTK
        // rejects adding one controller to two widgets.
        let escape_editor = Rc::clone(me);
        let escape = gtk::EventControllerKey::new();
        escape.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                escape_editor.hide_find();
                gtk::glib::Propagation::Stop
            } else {
                gtk::glib::Propagation::Proceed
            }
        });
        me.find_entry.add_controller(escape);
        let escape_editor = Rc::clone(me);
        let escape = gtk::EventControllerKey::new();
        escape.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == gdk::Key::Escape {
                escape_editor.hide_find();
                gtk::glib::Propagation::Stop
            } else {
                gtk::glib::Propagation::Proceed
            }
        });
        me.replace_entry.add_controller(escape);

        // Buttons stay out of the tab chain so Tab moves entry -> entry.
        prev.set_focusable(false);
        next.set_focusable(false);
        close.set_focusable(false);
        replace.set_focusable(false);
        replace_all.set_focusable(false);

        // Search-as-you-type (Dev-C++ Search → Incremental): every keystroke in the
        // find entry must move to the next match, not wait for the button. The
        // search context is dropped first so it is rebuilt from the new text
        // and the current checkboxes.
        let weak_entry = me.find_entry.downgrade();
        let search_as_you_type = Rc::clone(me);
        me.find_entry.connect_changed(move |_| {
            if !search_as_you_type.find_bar_visible() {
                return;
            }
            let Some(entry) = weak_entry.upgrade() else {
                return;
            };
            if entry.text().is_empty() {
                search_as_you_type.find_info.set_text("");
                search_as_you_type.take_search();
                return;
            }
            search_as_you_type.take_search();
            search_as_you_type.find_next();
        });

        // Shift+Enter in the find entry jumps to the previous match.
        let shift_prev = Rc::clone(me);
        let shift_keys = gtk::EventControllerKey::new();
        shift_keys.connect_key_pressed(move |_, keyval, _, modifiers| {
            if keyval == gdk::Key::Return && modifiers.contains(gdk::ModifierType::SHIFT_MASK) {
                shift_prev.find_prev();
                gtk::glib::Propagation::Stop
            } else {
                gtk::glib::Propagation::Proceed
            }
        });
        me.find_entry.add_controller(shift_keys);

        // Enter in the find entry jumps to the next match; in the replace
        // entry it replaces the current one, like Dev-C++.
        let enter_next = Rc::clone(me);
        me.find_entry
            .connect_activate(move |_| enter_next.find_next());
        let enter_replace = Rc::clone(me);
        me.replace_entry
            .connect_activate(move |_| enter_replace.replace_current());

        // Toggling a search mode must rebuild the context with new flags.
        for opt in [&me.opt_case, &me.opt_regex, &me.opt_word] {
            let invalidate = Rc::clone(me);
            let opt = opt.clone();
            opt.connect_toggled(move |_| invalidate.drop_search());
        }

        let prev_editor = Rc::clone(me);
        prev.connect_clicked(move |_| prev_editor.find_prev());
        let next_editor = Rc::clone(me);
        next.connect_clicked(move |_| next_editor.find_next());
        let replace_editor = Rc::clone(me);
        replace.connect_clicked(move |_| replace_editor.replace_current());
        let all_editor = Rc::clone(me);
        replace_all.connect_clicked(move |_| all_editor.replace_all());
        let close_editor = Rc::clone(me);
        close.connect_clicked(move |_| close_editor.hide_find());
    }

    /// Applies the configured font.
    /// Applies the user's editor appearance settings.
    ///
    /// Dev-C++ keeps these in the registry (`Source/CompilerOptions.pas`
    /// plus `SynEdit` defaults); the clone reads them from its TOML config.
    /// Every field of `EditorConfig` is mapped to a GtkSourceView property,
    /// so the settings dialog changes what the editor shows on next launch.
    pub fn apply_editor_config(&self, cfg: &devcpp_core::config::EditorConfig) {
        let view = &self.view;
        let buffer = &self.buffer;
        view.set_show_line_numbers(cfg.show_line_numbers);
        view.set_monospace(true);
        view.set_highlight_current_line(cfg.highlight_current_line);
        view.set_auto_indent(cfg.auto_indent);
        view.set_insert_spaces_instead_of_tabs(cfg.insert_spaces);
        view.set_tab_width(cfg.tab_width as u32);
        // Dev-C++ keeps the indentation width separate from the visual tab
        // width. GtkSourceView exposes it as a distinct property.
        view.set_indent_width(i32::from(cfg.indent_width));
        self.trim_trailing_whitespace.set(cfg.trailing_ws_trim);
        self.backup_enabled.set(cfg.backup_enabled);
        self.backup_count.set(cfg.backup_count);
        // BUG found while wiring Editor Options: the flag checked here was
        // `show_minimap`, so the right-margin column of the options dialog
        // never appeared. `set_right_margin_position` also has to be fed the
        // config value, or the margin stays at GTK's default.
        view.set_show_right_margin(cfg.right_margin_visible);
        view.set_right_margin_position(cfg.right_margin_position as u32);
        view.set_background_pattern(if cfg.show_whitespace {
            sourceview::BackgroundPatternType::Grid
        } else {
            sourceview::BackgroundPatternType::None
        });
        buffer.set_highlight_matching_brackets(cfg.brace_matching);
        *self.prefs.borrow_mut() = CompletionPrefs {
            enabled: cfg.completion_enabled,
            trigger_dot: cfg.completion_trigger_dot,
            trigger_arrow: cfg.completion_trigger_arrow,
            min_chars: cfg.completion_min_chars,
            symbol_index: cfg.symbol_completion,
            case_sensitive: cfg.completion_case_sensitive,
        };
        // The bundled `devcpp-dark` scheme is the parity default; a config
        // with an explicit scheme name overrides it.
        let scheme_id = if cfg.style_scheme.is_empty() {
            "devcpp-dark"
        } else {
            cfg.style_scheme.as_str()
        };
        if let Some(scheme) = sourceview::StyleSchemeManager::default().scheme(scheme_id) {
            buffer.set_style_scheme(Some(&scheme));
        }
        // Word wrap is a view property, not CSS; the font stays in CSS.
        view.set_wrap_mode(if cfg.word_wrap {
            gtk::WrapMode::Word
        } else {
            gtk::WrapMode::None
        });
        let css = format!(
            "textview {{ font-family: \"{}\"; font-size: {}pt; }}",
            cfg.font_family.replace('"', ""),
            cfg.font_size
        );
        let provider = gtk::CssProvider::new();
        provider.load_from_data(&css);
        view.style_context()
            .add_provider(&provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }

    /// Enables or disables the right margin (used as a minimap placeholder).
    #[allow(dead_code)]
    pub fn set_minimap(&self, enabled: bool) {
        self.view.set_show_right_margin(enabled);
    }
}

/// Computes completion candidates for the current cursor position of `buffer`.
///
/// `min_chars` suppresses popups on a one-letter prefix; `case_sensitive`
/// tightens the engine's case-insensitive prefix match to a literal prefix.
fn completion_candidates(
    buffer: &sourceview::Buffer,
    index: &Rc<RefCell<SymbolIndex>>,
    prefs: &CompletionPrefs,
) -> Vec<CompletionCandidate> {
    let iter = buffer.iter_at_mark(&buffer.get_insert());
    let offset = iter.offset().max(0) as usize;
    let text = buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), false)
        .to_string();
    let ctx = completion::context_at(&text, offset, true);
    let mut found = completion::candidates(&index.borrow(), &ctx);
    if u16::try_from(ctx.prefix.chars().count()).unwrap_or(u16::MAX) < prefs.min_chars {
        found.clear();
    }
    if prefs.case_sensitive {
        found.retain(|candidate| candidate.name.starts_with(&ctx.prefix));
    }
    found
}

/// Rebuilds the completion list rows.
fn refill_completion_list(list: &gtk::ListBox, candidates: &[CompletionCandidate]) {
    while let Some(row) = list.first_child() {
        list.remove(&row);
    }
    for candidate in candidates {
        let label = match &candidate.signature {
            Some(sig) => format!("{}  {}", candidate.name, sig),
            None => candidate.name.clone(),
        };
        let row = gtk::ListBoxRow::builder()
            .activatable(true)
            .child(&gtk::Label::new(Some(&label)))
            .build();
        list.append(&row);
    }
    if let Some(first) = list.first_child() {
        if let Some(row) = first.downcast_ref::<gtk::ListBoxRow>() {
            list.select_row(Some(row));
        }
    }
}

/// Whether the caret sits behind a completion trigger the user enabled.
///
/// `.` and `->` are the two member-access suffixes Dev-C++ pops up after;
/// the Completion tab of Editor Options decides which of them fires, and the
/// master switch plus the symbol-index toggle disable popups entirely.
fn completion_trigger(view: &sourceview::View, prefs: &CompletionPrefs) -> bool {
    if !prefs.enabled || !prefs.symbol_index {
        return false;
    }
    let Some(buffer) = view.buffer().downcast::<sourceview::Buffer>().ok() else {
        return false;
    };
    let iter = buffer.iter_at_mark(&buffer.get_insert());
    let Some(line_start) = buffer.iter_at_line(iter.line()) else {
        return false;
    };
    let before = buffer.text(&line_start, &iter, false).to_string();
    if before.ends_with('.') {
        prefs.trigger_dot
    } else if before.ends_with("->") {
        prefs.trigger_arrow
    } else {
        false
    }
}

/// Shows the completion popup under the cursor.
fn popup_completion(view: &sourceview::View, popover: &gtk::Popover) {
    let (rect, _) = view.cursor_locations(None);
    popover.set_pointing_to(Some(&rect));
    popover.popup();
}

/// Inserts `name` at the cursor, replacing the word being typed.
fn insert_completion_in_buffer(buffer: &sourceview::Buffer, name: &str) {
    let iter = buffer.iter_at_mark(&buffer.get_insert());
    let Some(line_start) = buffer.iter_at_line(iter.line()) else {
        return;
    };
    let prefix_text = buffer.text(&line_start, &iter, false).to_string();
    let prefix_len = prefix_text
        .chars()
        .rev()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .count();
    let mut start = buffer.iter_at_offset(iter.offset() - prefix_len as i32);
    let mut end = iter;
    buffer.delete(&mut start, &mut end);
    let mut cursor = buffer.iter_at_mark(&buffer.get_insert());
    buffer.insert(&mut cursor, name);
}

/// Maximum undo snapshots kept per editor.
const UNDO_LIMIT: usize = 512;

/// The full text of `buffer`.
fn buffer_text(buffer: &sourceview::Buffer) -> String {
    buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), false)
        .to_string()
}

/// Decodes file bytes for the buffer: UTF-8 (lossy) or, with the `utf8`
/// editor option off, the Latin-1 ANSI fallback the original Dev-C++ picks
/// from the system code page.
fn decode_doc(bytes: &[u8], utf8: bool) -> String {
    if utf8 {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        bytes.iter().map(|&byte| char::from(byte)).collect()
    }
}

/// Encodes buffer text for disk, mirroring [`decode_doc`]; characters the
/// Latin-1 fallback cannot map become `?`, like the original's code-page
/// conversion of unmappable glyphs.
fn encode_doc(text: &str, utf8: bool) -> Vec<u8> {
    if utf8 {
        text.as_bytes().to_vec()
    } else {
        text.chars()
            .map(|c| if u32::from(c) <= 0xFF { c as u8 } else { b'?' })
            .collect()
    }
}

/// Splits a line into its body and its trailing newline, if any.
/// Removes trailing spaces and tabs from every line.
fn trim_trailing_whitespace(text: &str) -> String {
    text.lines()
        .map(|line| line.trim_end_matches([' ', '\t']))
        .collect::<Vec<_>>()
        .join("\n")
        + if text.ends_with('\n') { "\n" } else { "" }
}

/// Returns the leading whitespace of a line, including tabs.
fn leading_indent(body: &str) -> String {
    body.chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn split_newline(line: &str) -> (String, String) {
    match line.find('\n') {
        Some(idx) => (line[..idx].to_string(), line[idx..].to_string()),
        None => (line.to_string(), String::new()),
    }
}
