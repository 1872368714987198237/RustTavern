//! Native widget cards and D&D / COC dice-chip rendering helpers.

use gpui_kit::component::{Sizable, button::*, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, FontWeight, Hsla, div, px};

use super::super::AppView;
use crate::api::{DiceResult, WidgetStateCard};
use crate::model::{Die, dice_groups};
use crate::theme::Palette;

/// Badge / row / action tone colour of a native widget card.
pub fn tone_color(tone: &str, p: &Palette) -> Hsla {
    match tone {
        "success" => p.ok,
        "warning" => p.gold,
        "danger" => p.error,
        "accent" => p.accent,
        _ => p.muted,
    }
}

/// One opaque dark structured widget card: title, coloured badges, stat
/// rows and clickable actions that post to `/api/v1/interactive/events`.
pub(super) fn widget_card(
    card: &WidgetStateCard,
    p: &Palette,
    cx: &mut Context<AppView>,
) -> gpui_kit::AnyElement {
    let mut body = v_flex()
        .gap_2()
        .p_2()
        .rounded(px(8.))
        .bg(p.bg)
        .border_1()
        .border_color(p.border);

    let mut header = v_flex().w_full().gap_1().child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(card.title.clone()),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(p.muted)
                    .child(format!("v{}", card.version)),
            ),
    );
    if let Some(subtitle) = card.subtitle.clone().filter(|text| !text.is_empty()) {
        header = header.child(
            div()
                .w_full()
                .min_w_0()
                .text_size(px(11.))
                .text_color(p.muted)
                .child(subtitle),
        );
    }
    body = body.child(header);

    if !card.badges.is_empty() {
        let badges: Vec<_> = card
            .badges
            .iter()
            .map(|badge| {
                let color = tone_color(&badge.tone, p);
                h_flex()
                    .gap_1()
                    .items_center()
                    .px_2()
                    .py_1()
                    .rounded(px(6.))
                    .bg(p.panel)
                    .border_1()
                    .border_color(color)
                    .child(div().text_size(px(10.5)).text_color(p.muted).child(badge.label.clone()))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color)
                            .child(badge.value.clone()),
                    )
            })
            .collect();
        body = body.child(h_flex().flex_wrap().gap_1().children(badges));
    }

    if !card.rows.is_empty() {
        let rows: Vec<_> = card
            .rows
            .iter()
            .map(|row| {
                let color = row
                    .tone
                    .as_deref()
                    .map_or(p.text, |tone| tone_color(tone, p));
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_start()
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.muted)
                            .child(row.key.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .font_family("monospace")
                            .text_color(color)
                            .child(row.value.clone()),
                    )
            })
            .collect();
        body = body.child(v_flex().gap_1().children(rows));
    }

    if !card.actions.is_empty() {
        let actions: Vec<_> = card
            .actions
            .iter()
            .map(|action| {
                let action = action.clone();
                let label = action.label.clone();
                let tooltip = action.summary.clone();
                Button::new(format!("card-action-{}-{}", card.id, action.id))
                    .outline()
                    .xsmall()
                    .label(label)
                    .tooltip(tooltip)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.app.trigger_card_action(&action);
                        cx.notify();
                    }))
            })
            .collect();
        body = body.child(h_flex().flex_wrap().gap_1().children(actions));
    }

    body.into_any_element()
}

/// Colours of one die chip: `(fill, text)`. A natural 20 on a d20 and every
/// die of a critical success are gold; a natural 1 and every die of a fumble
/// crimson; a dropped die fades to its outline.
pub fn die_colors(die: Die, result: &DiceResult, p: &Palette) -> (Hsla, Hsla) {
    let hot = if result.is_critical_success || (die.sides == 20 && die.value == 20) {
        Some(p.gold)
    } else if result.is_critical_failure || (die.sides == 20 && die.value == 1) {
        Some(p.crimson)
    } else {
        None
    };
    match (die.kept, hot) {
        (true, Some(color)) => (color, p.bg),
        (true, None) => (p.hover, p.text),
        (false, Some(color)) => (p.panel, color),
        (false, None) => (p.panel, p.muted),
    }
}

/// One row per dice term, one chip per die.
pub fn dice_chips(result: &DiceResult, p: &Palette) -> impl gpui_kit::IntoElement {
    let groups: Vec<_> = dice_groups(result)
        .into_iter()
        .map(|group| {
            let chips: Vec<_> = group
                .into_iter()
                .map(|die| {
                    let (fill, text) = die_colors(die, result, p);
                    div()
                        .px_2()
                        .py_1()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(p.border)
                        .bg(fill)
                        .text_color(text)
                        .child(die.value.to_string())
                })
                .collect();
            h_flex().gap_1().flex_wrap().children(chips)
        })
        .collect();
    v_flex().gap_1().children(groups)
}
