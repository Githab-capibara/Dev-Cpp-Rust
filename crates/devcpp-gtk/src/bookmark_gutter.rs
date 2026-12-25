//! Numbered bookmark gutter — the Dev-C++ bookmarks 0–9.
//!
//! Dev-C++ numbers every bookmark and paints the digit in the leftmost
//! gutter column. The slot number travels in the name of the buffer mark of
//! `BOOKMARK_CATEGORY`, so the renderer
//! stays stateless: for every line it reads the mark and draws its digit.
//! The mark lives in the buffer, which is what keeps undo, reload and the
//! gutter in agreement without a second copy of the truth.

use glib::subclass::types::ObjectSubclassExt;
use gtk::prelude::*;
use gtk::subclass::widget::WidgetImplExt;
use sourceview::prelude::MarkExt;
use sourceview::subclass::gutter_renderer::GutterRendererImpl;

use crate::editor::BOOKMARK_CATEGORY;

gtk::glib::wrapper! {
    /// One gutter column of bookmark digits.
    pub struct BookmarkGutterRenderer(ObjectSubclass<BookmarkGutterRendererImpl>)
        @extends sourceview::GutterRenderer, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

#[derive(Default)]
pub struct BookmarkGutterRendererImpl;

impl BookmarkGutterRenderer {
    /// Creates the renderer; the subclass instance is default-constructed.
    #[must_use]
    pub fn new() -> Self {
        glib::Object::new()
    }
}

impl Default for BookmarkGutterRenderer {
    fn default() -> Self {
        Self::new()
    }
}

#[glib::object_subclass]
impl glib::subclass::types::ObjectSubclass for BookmarkGutterRendererImpl {
    const NAME: &'static str = "DevCppBookmarkGutterRenderer";
    type Type = BookmarkGutterRenderer;
    type ParentType = sourceview::GutterRenderer;
}

impl gtk::subclass::prelude::ObjectImpl for BookmarkGutterRendererImpl {}

impl gtk::subclass::prelude::WidgetImpl for BookmarkGutterRendererImpl {
    /// The gutter takes its column widths from the renderers' measurements,
    /// and the base widget measures nothing, so the digit column would
    /// collapse to zero; the widest bookmark digit gives the column its room.
    fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
        if orientation == gtk::Orientation::Horizontal {
            let widest = (0..=9)
                .map(|slot| {
                    self.obj()
                        .create_pango_layout(Some(&slot.to_string()))
                        .pixel_size()
                        .0
                })
                .max()
                .unwrap_or(0);
            let width = widest + 6;
            (width, width, -1, -1)
        } else {
            self.parent_measure(orientation, for_size)
        }
    }
}

impl BookmarkGutterRendererImpl {
    /// The bookmark slot of `line`, when the line carries one.
    fn slot_of(&self, lines: &sourceview::GutterLines, line: u32) -> Option<u8> {
        let iter = lines.iter_at_line(line);
        iter.marks()
            .into_iter()
            .filter_map(|mark| mark.downcast::<sourceview::Mark>().ok())
            .find(|mark| mark.category() == glib::GString::from(BOOKMARK_CATEGORY).as_str())
            .and_then(|mark| mark.name())
            .and_then(|name| name.as_str().parse().ok())
    }
}

impl GutterRendererImpl for BookmarkGutterRendererImpl {
    fn snapshot_line(&self, snapshot: &gtk::Snapshot, lines: &sourceview::GutterLines, line: u32) {
        let Some(slot) = self.slot_of(lines, line) else {
            return;
        };
        let text = slot.to_string();
        let layout = self.obj().create_pango_layout(Some(text.as_str()));
        let (_, glyph) = layout.pixel_size();
        let (top, bottom) = lines.line_yrange(line, sourceview::GutterRendererAlignmentMode::Cell);
        let height = f64::from(bottom - top);
        let dy = ((height - f64::from(glyph)) / 2.0).max(0.0);
        snapshot.save();
        snapshot.translate(&gtk::graphene::Point::new(4.0, dy as f32));
        snapshot.append_layout(&layout, &self.obj().color());
        snapshot.restore();
    }
}
