//! Independent one-line native input for the server address and library query.
//! Tokens have no text input handler at all. Paste goes directly to a
//! zeroizing buffer and the application search field is never used.
use super::*;
use gpui::{Entity, EntityInputHandler, Pixels, Point, UTF16Selection};
use search_input::byte_offset;

#[derive(Default)]
pub(super) struct Input {
    pub value: String,
    selected: Range<usize>,
    pub marked: Option<Range<usize>>,
}

impl Input {
    pub fn new(cx: &mut Context<Bluefin>) -> Entity<Self> {
        let input = cx.new(|_| Self::default());
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        input
    }

    fn len(&self) -> usize {
        self.value.encode_utf16().count()
    }

    fn range(&self, r: Range<usize>) -> Range<usize> {
        byte_offset(&self.value, r.start)..byte_offset(&self.value, r.end.max(r.start))
    }

    fn replace(&mut self, range: Option<Range<usize>>, text: &str) -> Option<Range<usize>> {
        let range = range
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selected.clone());
        let bytes = self.range(range);
        if self.value.len() - bytes.len() + text.len() > 1024 || text.chars().any(char::is_control)
        {
            return None;
        }
        let start = self.value[..bytes.start].encode_utf16().count();
        let end = start + text.encode_utf16().count();
        self.value.replace_range(bytes, text);
        self.selected = end..end;
        self.marked = None;
        Some(start..end)
    }

    pub fn set(&mut self, value: &str) {
        self.replace(Some(0..self.len()), value);
    }

    pub fn edit(&mut self, key: &str) {
        let before = &self.value[..byte_offset(&self.value, self.selected.start)];
        let after = &self.value[byte_offset(&self.value, self.selected.end)..];
        let left =
            before.encode_utf16().count() - before.chars().next_back().map_or(0, char::len_utf16);
        let right = self.len() - after.encode_utf16().count()
            + after.chars().next().map_or(0, char::len_utf16);
        self.marked = None;
        match key {
            "a" => self.selected = 0..self.len(),
            "backspace" | "delete" => {
                if self.selected.is_empty() {
                    if key == "backspace" {
                        self.selected.start = left;
                    } else {
                        self.selected.end = right;
                    }
                }
                self.replace(None, "");
            }
            "left" => self.selected = left..left,
            "right" => self.selected = right..right,
            _ => {}
        }
    }

    pub fn field(
        entity: &Entity<Self>,
        focus: &FocusHandle,
        prompt: &'static str,
        ink: u32,
        cx: &App,
    ) -> gpui::Div {
        let editor = entity.read(cx);
        let mut shown = editor.value.clone();
        if shown.is_empty() {
            shown = prompt.to_owned();
        } else if editor.selected.is_empty() {
            shown.insert(byte_offset(&shown, editor.selected.start), '│');
        }
        let entity = entity.clone();
        let focus = focus.clone();
        div()
            .relative()
            .min_w_0()
            .flex_1()
            .h(px(44.))
            .px_3()
            .flex()
            .items_center()
            .border_1()
            .border_color(rgba((ink << 8) | 75))
            .rounded_lg()
            .when(!editor.selected.is_empty(), |d| {
                d.bg(rgba((PERIWINKLE << 8) | 100))
            })
            .child(
                div()
                    .truncate()
                    .when(editor.value.is_empty(), |d| d.opacity(0.65))
                    .child(shown),
            )
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        w.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
    }
}

impl EntityInputHandler for Input {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let bytes = self.range(r);
        *actual = Some(
            self.value[..bytes.start].encode_utf16().count()
                ..self.value[..bytes.end].encode_utf16().count(),
        );
        Some(self.value[bytes].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.selected.clone(),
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
        r: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace(r, text);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(mark) = self.replace(r, text) {
            self.marked = (!mark.is_empty()).then_some(mark.clone());
            if let Some(s) = selection {
                self.selected = mark.start + s.start.min(mark.len())
                    ..mark.start + s.end.max(s.start).min(mark.len());
            }
            cx.notify();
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
        Some(self.len())
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.len())
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = r.start.min(self.len())..r.end.max(r.start).min(self.len());
        cx.notify();
    }
}

#[test]
fn unicode_edits_never_split_a_surrogate_pair() {
    let mut input = Input::default();
    input.set("a🌊水");
    input.edit("left");
    input.edit("backspace");
    assert_eq!(input.value, "a水");
    input.edit("a");
    input.replace(None, "Æ");
    assert_eq!(input.value, "Æ");
    assert!(input.replace(None, "x\ny").is_none());
    assert!(input.replace(None, &"a".repeat(1024)).is_none());
}
