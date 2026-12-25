//! The design-probe card. The editor, Design mode, and the Canvas window draw this
//! same card.

use cpui_render::{Color, Font, Frame, Rect};

use crate::app::design_probe::{Probe, card_rect};

/// Colors and the font size for the probe card.
pub(crate) struct Ink {
    pub bg: Color,
    pub text: Color,
    pub muted: Color,
    pub border: Color,
    pub ui: f32,
}

/// Paint the probe card near `(x, y)`.
pub(crate) fn draw_card(
    frame: &mut Frame<'_>,
    probe: Probe,
    (x, y): (f32, f32),
    window: Rect,
    ink: Ink,
) {
    let Ink {
        bg,
        text,
        muted,
        border,
        ui,
    } = ink;
    let card = card_rect(x, y, window);
    frame.rect(card, bg);
    frame.rect(Rect::new(card.x, card.y, card.w, 1.0), border);
    frame.rect(Rect::new(card.x, card.bottom() - 1.0, card.w, 1.0), border);
    frame.rect(Rect::new(card.x, card.y, 1.0, card.h), border);
    frame.rect(Rect::new(card.right() - 1.0, card.y, 1.0, card.h), border);
    let font = Font::ui(ui);
    frame.text(font, (card.x + 8.0, card.y + 16.0), probe.name, text, card);
    frame.text(
        font,
        (card.x + 8.0, card.y + 34.0),
        probe.file,
        muted,
        card,
    );
    frame.text(
        font,
        (card.x + 8.0, card.y + 52.0),
        &format!("{} · {}", probe.tokens, probe.font),
        muted,
        card,
    );
}
