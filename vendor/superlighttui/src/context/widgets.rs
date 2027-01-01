use super::*;

fn has_global_shortcut_modifier(modifiers: KeyModifiers) -> bool {
    modifiers.contains(KeyModifiers::CONTROL)
        || modifiers.contains(KeyModifiers::SUPER)
        || modifiers.contains(KeyModifiers::META)
}

mod collections;
mod commanding;
mod display;
mod events;
mod feedback;
mod layout;
mod media;
mod overlay;
mod rich;
mod selection;
mod text_input;
mod viz;

pub use display::{Badge, Breadcrumb, Help, Stat, Text};
pub use feedback::{Gauge, LineGauge, ProgressBar, Slider};
pub use layout::{GutterOpts, Separator};
#[expect(
    deprecated,
    reason = "re-exports the deprecated ModalOptions alias for one release (#462)"
)]
pub use overlay::ModalOptions;
pub(super) use overlay::wrap_tooltip_text;
pub use overlay::{Anchor, ModalOpts, Placement};
pub use rich::{CodeBlock, DiffView};
pub use selection::Button;
pub use text_input::CodeEditor;
pub use viz::{LineChart, TreemapItem};
