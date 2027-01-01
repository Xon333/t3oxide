use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StateKey {
    Indexed(usize),
    Named(&'static str),
    Keyed(String),
}

#[doc = " Handle to state created by `use_state()`. Access via `.get(ui)` / `.get_mut(ui)`."]
pub struct State<T> {
    key: StateKey,
    _marker: std::marker::PhantomData<T>,
}

impl<T> Clone for State<T> {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            _marker: std::marker::PhantomData,
        }
    }
}

impl<T> std::fmt::Debug for State<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl<T> PartialEq for State<T> {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl<T> Eq for State<T> {}

fn downcast_or_panic<'a, T: 'static>(
    boxed: &'a dyn std::any::Any,
    ctx: std::fmt::Arguments<'_>,
) -> &'a T {
    boxed
        .downcast_ref::<T>()
        .unwrap_or_else(|| panic!("{ctx} — expected {}", std::any::type_name::<T>()))
}

fn downcast_or_panic_mut<'a, T: 'static>(
    boxed: &'a mut dyn std::any::Any,
    ctx: std::fmt::Arguments<'_>,
) -> &'a mut T {
    boxed
        .downcast_mut::<T>()
        .unwrap_or_else(|| panic!("{ctx} — expected {}", std::any::type_name::<T>()))
}

impl<T: 'static> State<T> {
    pub(crate) fn from_idx(idx: usize) -> Self {
        Self {
            key: StateKey::Indexed(idx),
            _marker: std::marker::PhantomData,
        }
    }

    pub(crate) fn from_named(id: &'static str) -> Self {
        Self {
            key: StateKey::Named(id),
            _marker: std::marker::PhantomData,
        }
    }

    pub(crate) fn from_keyed(id: String) -> Self {
        Self {
            key: StateKey::Keyed(id),
            _marker: std::marker::PhantomData,
        }
    }

    #[doc = " Read the current value."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics if this handle's slot or id contains a different concrete type,"]
    #[doc = " which means positional hooks changed order or the same named/keyed id"]
    #[doc = " was reused with another `T`. Named and keyed handles also panic if their"]
    #[doc = " backing entry was removed before access. The message identifies the"]
    #[doc = " hook index or id and the expected type."]
    pub fn get<'a>(&self, ui: &'a Context) -> &'a T {
        match &self.key {
            StateKey::Indexed(idx) => downcast_or_panic::<T>(
                ui.hook_states[*idx].as_ref(),
                format_args!("use_state type mismatch at hook index {idx}"),
            ),
            StateKey::Named(id) => {
                let boxed = ui.keyed_states.get(*id).unwrap_or_else(|| {
                    panic!("use_state_named: no entry for id {id:?} — was use_state_named called?")
                });
                downcast_or_panic::<T>(
                    boxed.as_ref(),
                    format_args!("use_state_named type mismatch for id {id:?}"),
                )
            }
            StateKey::Keyed(id) => {
                let boxed = ui.keyed_states.get(id).unwrap_or_else(|| {
                    panic!("use_state_keyed: no entry for id {id:?} — was use_state_keyed called?")
                });
                downcast_or_panic::<T>(
                    boxed.as_ref(),
                    format_args!("use_state_keyed type mismatch for id {id:?}"),
                )
            }
        }
    }

    #[doc = " Mutably access the current value."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics under the same slot, id, and type-mismatch conditions as"]
    #[doc = " [`get`](Self::get)."]
    pub fn get_mut<'a>(&self, ui: &'a mut Context) -> &'a mut T {
        match &self.key {
            StateKey::Indexed(idx) => downcast_or_panic_mut::<T>(
                ui.hook_states[*idx].as_mut(),
                format_args!("use_state type mismatch at hook index {idx}"),
            ),
            StateKey::Named(id) => {
                let boxed = ui.keyed_states.get_mut(*id).unwrap_or_else(|| {
                    panic!("use_state_named: no entry for id {id:?} — was use_state_named called?")
                });
                downcast_or_panic_mut::<T>(
                    boxed.as_mut(),
                    format_args!("use_state_named type mismatch for id {id:?}"),
                )
            }
            StateKey::Keyed(id) => {
                let boxed = ui.keyed_states.get_mut(id).unwrap_or_else(|| {
                    panic!("use_state_keyed: no entry for id {id:?} — was use_state_keyed called?")
                });
                downcast_or_panic_mut::<T>(
                    boxed.as_mut(),
                    format_args!("use_state_keyed type mismatch for id {id:?}"),
                )
            }
        }
    }
}

pub(crate) struct MemoSlot<T> {
    pub(crate) deps: Box<dyn std::any::Any>,
    pub(crate) value: T,
}

#[doc = " Handle to a memoized value created by [`Context::use_memo`]."]
pub struct Memo<T> {
    idx: usize,
    _marker: std::marker::PhantomData<T>,
}

impl<T> Clone for Memo<T> {
    fn clone(&self) -> Self {
        Self {
            idx: self.idx,
            _marker: std::marker::PhantomData,
        }
    }
}

impl<T> std::fmt::Debug for Memo<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Memo")
            .field("idx", &self.idx)
            .finish_non_exhaustive()
    }
}

impl<T> PartialEq for Memo<T> {
    fn eq(&self, other: &Self) -> bool {
        self.idx == other.idx
    }
}

impl<T> Eq for Memo<T> {}

impl<T: 'static> Memo<T> {
    pub(crate) fn from_idx(idx: usize) -> Self {
        Self {
            idx,
            _marker: std::marker::PhantomData,
        }
    }

    #[doc = " Read the memoized value."]
    #[doc = ""]
    #[doc = " # Panics"]
    #[doc = ""]
    #[doc = " Panics with the slot index and expected type name if the hook at this"]
    #[doc = " index does not hold a `MemoSlot<T>` — i.e. the rules-of-hooks contract"]
    #[doc = " was broken (hooks called in a different order than the frame that created"]
    #[doc = " the slot). The message matches [`Context::use_memo`]'s own mismatch"]
    #[doc = " panic."]
    pub fn get<'a>(&self, ui: &'a Context) -> &'a T {
        match ui.hook_states[self.idx].downcast_ref::<MemoSlot<T>>() {
            Some(slot) => &slot.value,
            None => panic!(
                "Hook type mismatch at index {}: expected {}. Hooks must be called in the same order every frame.",
                self.idx,
                std::any::type_name::<MemoSlot<T>>()
            ),
        }
    }

    #[doc = " Read a `Copy` of the memoized value."]
    pub fn copied(&self, ui: &Context) -> T
    where
        T: Copy,
    {
        *self.get(ui)
    }
}

#[doc = " Interaction response returned by all widgets."]
#[derive(Debug, Clone, Copy, Default)]
pub struct Response {
    #[doc = " Whether the widget was left-clicked (or activated) this frame."]
    pub clicked: bool,
    #[doc = " Whether a left press landed anywhere inside the widget's rect this"]
    #[doc = " frame, even when a nested or overlaying slot won the click."]
    pub clicked_any: bool,
    #[doc = " Whether the widget was right-clicked this frame."]
    pub right_clicked: bool,
    #[doc = " Whether the pointer is over the widget's rect."]
    pub hovered: bool,
    #[doc = " Whether the widget is the topmost, innermost slot under the pointer:"]
    #[doc = " the one a press at the current position would activate."]
    pub hovered_top: bool,
    #[doc = " Whether a left press landed on this widget (as the topmost, innermost"]
    #[doc = " target) this frame. Unlike `clicked`, this never waits for the release"]
    #[doc = " and never comes from the keyboard. The press also *captures* the"]
    #[doc = " pointer for this widget until the release. Capture follows the"]
    #[doc = " widget's stable identity when it has one (a keyed or named focusable,"]
    #[doc = " a `text_input` / `textarea`, or a [`group`](crate::Context::group)"]
    #[doc = " container), so UI that appears before it mid-drag does not move the"]
    #[doc = " capture; an anonymous container is captured by its slot position. For a custom drag, mark the"]
    #[doc = " container [`draggable`](crate::ContainerBuilder::draggable) so the"]
    #[doc = " gesture does not also start the built-in text selection. Available"]
    #[doc = " since v0.26.0."]
    pub pressed: bool,
    #[doc = " Whether the button that pressed this widget was released this frame,"]
    #[doc = " wherever the pointer is. Fires once per gesture; not set when the"]
    #[doc = " gesture is cancelled by terminal focus loss or a resize. Available"]
    #[doc = " since v0.26.0."]
    pub released: bool,
    #[doc = " Whether the pointer started moving with the button held after"]
    #[doc = " pressing this widget, on this frame. Available since v0.26.0."]
    pub drag_started: bool,
    #[doc = " Whether this widget holds the pointer capture and the pointer has moved"]
    #[doc = " since the press (a drag in progress at the end of this frame). Cleared"]
    #[doc = " on release, terminal focus loss, resize, and when motion arrives"]
    #[doc = " without a held button (only reported in"]
    #[doc = " [`MouseMode::Hover`](crate::MouseMode::Hover)). Available since v0.26.0."]
    pub dragging: bool,
    #[doc = " Pointer motion in cells `(dx, dy)` this frame while this widget holds"]
    #[doc = " the capture. Sum the deltas across frames for the total drag distance."]
    #[doc = " Drag motion needs [`MouseMode::Drag`](crate::MouseMode::Drag) (the"]
    #[doc = " local default) or [`MouseMode::Hover`](crate::MouseMode::Hover)."]
    #[doc = " Available since v0.26.0."]
    pub drag_delta: (i32, i32),
    #[doc = " Whether the middle button was pressed on this widget this frame"]
    #[doc = " (topmost, innermost target). Available since v0.26.0."]
    pub middle_clicked: bool,
    #[doc = " Modifier keys held during the press that targeted this widget this"]
    #[doc = " frame; [`KeyModifiers::NONE`] otherwise. Available since v0.26.0."]
    pub modifiers: KeyModifiers,
    #[doc = " Whether the widget's value changed this frame."]
    pub changed: bool,
    #[doc = " Whether the widget currently has keyboard focus."]
    pub focused: bool,
    #[doc = " Whether the widget *just* received keyboard focus this frame."]
    pub gained_focus: bool,
    #[doc = " Whether the widget *just* lost keyboard focus this frame."]
    pub lost_focus: bool,
    #[doc = " Whether the widget was double-clicked this frame."]
    pub double_clicked: bool,
    #[doc = " Whether the widget submitted its value this frame."]
    pub submitted: bool,
    #[doc = " Net vertical scroll-wheel delta over this widget this frame."]
    pub scroll_delta: i32,
    #[doc = " The rectangle the widget occupies after layout."]
    pub rect: Rect,
    #[doc = " Whether the widget rendered inside [`Context::disabled`]`(true, ..)`."]
    #[doc = " A disabled widget reports no clicks, hover, focus or changes; only"]
    #[doc = " `rect` is filled in. Available since v0.26.0."]
    pub disabled: bool,
}

impl Response {
    #[doc = " Create a Response with all fields false/default."]
    pub fn none() -> Self {
        Self::default()
    }

    #[doc = " Attach a tooltip to this widget. Renders only when the widget is"]
    #[doc = " currently hovered and the pointer has rested for"]
    #[doc = " [`RunConfig::tooltip_delay`](crate::RunConfig::tooltip_delay)."]
    #[expect(
        clippy::return_self_not_must_use,
        reason = "runs the callback now; the returned Response only enables chaining"
    )]
    pub fn on_hover(self, ctx: &mut Context, text: impl Into<String>) -> Self {
        if !self.hovered || self.rect.width == 0 || self.rect.height == 0 || !ctx.tooltip_ready() {
            return self;
        }
        let tooltip_text = text.into();
        if tooltip_text.is_empty() {
            return self;
        }
        let lines = super::widgets::wrap_tooltip_text(&tooltip_text, 38);
        ctx.pending_tooltips.push(PendingTooltip {
            anchor_rect: self.rect,
            lines,
        });
        self
    }

    #[doc = " Run a closure to render arbitrary tooltip content when the widget is"]
    #[doc = " hovered."]
    #[expect(
        clippy::return_self_not_must_use,
        reason = "runs the callback now; the returned Response only enables chaining"
    )]
    pub fn on_hover_ui(self, ctx: &mut Context, f: impl FnOnce(&mut Context)) -> Self {
        if self.hovered && self.rect.width > 0 && self.rect.height > 0 {
            f(ctx);
        }
        self
    }

    #[doc = " Run `f` if the widget was clicked this frame, then return the Response"]
    #[doc = " for further chaining."]
    #[expect(
        clippy::return_self_not_must_use,
        reason = "runs the callback now; the returned Response only enables chaining"
    )]
    pub fn on_click(self, ctx: &mut Context, f: impl FnOnce(&mut Context)) -> Self {
        if self.clicked {
            f(ctx);
        }
        self
    }

    #[doc = " Run `f` if the widget's value changed this frame, then return the"]
    #[doc = " Response for chaining. See [`on_click`](Self::on_click) for the closure"]
    #[doc = " argument convention. Available since v0.21.1."]
    #[expect(
        clippy::return_self_not_must_use,
        reason = "runs the callback now; the returned Response only enables chaining"
    )]
    pub fn on_changed(self, ctx: &mut Context, f: impl FnOnce(&mut Context)) -> Self {
        if self.changed {
            f(ctx);
        }
        self
    }

    #[doc = " Run `f` on the frame the widget *gained* keyboard focus, then return the"]
    #[doc = " Response for chaining. Fires once per focus acquisition (mirrors"]
    #[doc = " [`gained_focus`](Self::gained_focus)). Available since v0.21.1."]
    #[expect(
        clippy::return_self_not_must_use,
        reason = "runs the callback now; the returned Response only enables chaining"
    )]
    pub fn on_focus(self, ctx: &mut Context, f: impl FnOnce(&mut Context)) -> Self {
        if self.gained_focus {
            f(ctx);
        }
        self
    }

    #[doc = " Run `f` if the widget submitted this frame (e.g. `Enter` in a focused"]
    #[doc = " single-line text input), then return the Response for chaining. Mirrors"]
    #[doc = " [`submitted`](Self::submitted). Available since v0.21.1."]
    #[expect(
        clippy::return_self_not_must_use,
        reason = "runs the callback now; the returned Response only enables chaining"
    )]
    pub fn on_submit(self, ctx: &mut Context, f: impl FnOnce(&mut Context)) -> Self {
        if self.submitted {
            f(ctx);
        }
        self
    }

    #[doc = " Run `f` if the widget was double-clicked this frame, then return the"]
    #[doc = " Response for chaining. Mirrors [`double_clicked`](Self::double_clicked)."]
    #[doc = " Available since v0.21.1."]
    #[expect(
        clippy::return_self_not_must_use,
        reason = "runs the callback now; the returned Response only enables chaining"
    )]
    pub fn on_double_click(self, ctx: &mut Context, f: impl FnOnce(&mut Context)) -> Self {
        if self.double_clicked {
            f(ctx);
        }
        self
    }
}
