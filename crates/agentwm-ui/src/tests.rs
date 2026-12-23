use super::*;
use crate::state::{
    MENU_MIN_W, OVERLAY_TONE_BIT, REVEAL_DURATION, dialog_button_rects, dialog_pane_rect,
    reveal_ease,
};
use crate::widgets::action_button::{ActionButtonSpec, action_metrics};
use agentwm_gfx::liquid::Pointer;

mod action_button;
mod controls;
mod fields;
mod layout;
mod menus;
mod overlays;
mod reels;
mod slide_to_confirm;

fn ui() -> Ui {
    Ui::new(Fonts::from_env_dirs())
}

fn text(t: &str) -> Node {
    Node::Text {
        text: t.into(),
        style: text_style(ts::BODY, 500),
        colour: Colour::TEXT,
    }
}
