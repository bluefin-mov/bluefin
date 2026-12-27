//! A real platform text input path, including UTF-16 IME ranges and paste.
use super::Bluefin;
use gpui::{Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window};
use std::ops::Range;

pub(super) fn touch_first() -> bool {
    #[cfg(target_family = "wasm")]
    {
        // Keep in step with the GPUI host's virtual keyboard policy.
        web_sys::window()
            .and_then(|w| w.match_media("(pointer: coarse)").ok().flatten())
            .is_some_and(|query| query.matches())
    }
    #[cfg(not(target_family = "wasm"))]
    false
}

pub fn byte_offset(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units + ch.len_utf16() > utf16 {
            return byte;
        }
        units += ch.len_utf16();
    }
    text.len()
}
fn bytes(text: &str, range: Range<usize>) -> Range<usize> {
    byte_offset(text, range.start)..byte_offset(text, range.end)
}
impl EntityInputHandler for Bluefin {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = bytes(&self.query, range);
        *actual = Some(
            self.query[..r.start].encode_utf16().count()
                ..self.query[..r.end].encode_utf16().count(),
        );
        if matches!(self.shelf, super::Shelf::Settings | super::Shelf::Remote) && self.settings.secret() {
            Some("•".repeat(self.query[r].encode_utf16().count()))
        } else {
            Some(self.query[r].into())
        }
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.text_selection.clone(),
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone()
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.searching {
            return;
        }
        let range = range
            .or(self.marked.take())
            .unwrap_or_else(|| self.text_selection.clone());
        let r = bytes(&self.query, range.clone());
        let limit = if matches!(self.shelf, super::Shelf::Settings | super::Shelf::Remote) && self.settings.entering_code() {
            3072
        } else if self.shelf == super::Shelf::Guide {
            256
        } else {
            1024
        };
        let text: String = text
            .chars()
            .filter(|c| !c.is_control())
            .take(limit + 1)
            .collect();
        if self.query.len() - r.len() + text.len() > limit {
            return;
        }
        self.query.replace_range(r, &text);
        let cursor = range.start + text.encode_utf16().count();
        self.text_selection = cursor..cursor;
        if !matches!(self.shelf, super::Shelf::Settings | super::Shelf::Remote) {
            self.selected = 0;
            if self.shelf == super::Shelf::Guide {
                self.guide.scroll = gpui::ScrollHandle::new();
            }
            self.reset_scroll();
        }
        self.changed(cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = range
            .as_ref()
            .or(self.marked.as_ref())
            .unwrap_or(&self.text_selection)
            .start;
        self.replace_text_in_range(range, text, w, cx);
        let end = start + text.encode_utf16().count();
        self.marked = (!text.is_empty()).then_some(start..end);
        if let Some(r) = selection {
            self.text_selection = start + r.start..start + r.end;
        }
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.query.encode_utf16().count())
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.query.encode_utf16().count())
    }
    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        let len = self.query.encode_utf16().count();
        self.text_selection = range.start.min(len)..range.end.min(len);
    }
    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.searching
    }
}
#[test]
fn utf16_offsets_do_not_split_unicode() {
    let text = "a🌊é日";
    assert_eq!(
        (0..=6).map(|n| byte_offset(text, n)).collect::<Vec<_>>(),
        vec![0, 1, 1, 5, 7, 10, 10]
    );
}
