//! Desktop project directories and shortcuts. Drops copy, never move.
//! Includes compact title-only stow bars, macOS Genie stow/expand curves,
//! deterministic title marquee scrolling, and per-zone sorting.
use crate::{
    app::{App, Tick},
    jobs::Msg,
    state::*,
    ui::*,
};
use smooth_compose::painter::Align;
use smooth_core::{
    color::{rgb, Color},
    config::{Config, DesktopFenceZone as Zone, FenceMonitorStack, FenceSort, FenceStackSide, FencesCfg, MaterialTheme},
    rect, Rect,
};
use smooth_platform::util;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::UNIX_EPOCH,
};

pub const HEADER: f32 = 44.0;
pub const STOW_HEIGHT: f32 = 38.0;
pub const MIN_W: f32 = 264.0;
pub const MIN_H: f32 = 156.0;

pub const STOW_DURATION_MS: u64 = 300;
#[cfg(test)]
pub const WAVE_STAGGER_MS: u64 = 35;
pub const MAX_BOTTOM_PINCH_RATIO: f32 = 0.12;

pub const MARQUEE_SPEED_DIP_S: f32 = 36.0;
pub const MARQUEE_PAUSE_S: f32 = 1.2;

pub const STACK_MARGIN_X_DIP: f32 = 28.0;
pub const STACK_DEFAULT_TOP_DIP: f32 = 32.0;
pub const STACK_MIN_TOP_DIP: f32 = 16.0;
pub const STACK_MIN_BOTTOM_DIP: f32 = 16.0;
pub const STACK_GAP_DIP: f32 = 10.0;
pub const STACK_MIN_W_DIP: f32 = 320.0;
pub const STACK_MAX_W_DIP: f32 = 460.0;
pub const STACK_DETACH_THRESHOLD_DIP: f32 = 64.0;
pub const STACK_ANIM_DURATION_MS: u64 = 320;

/// Portable, snapshot-safe per-monitor stack key (never starts with `/` or `\`).
pub fn monitor_stack_key(m: &smooth_platform::util::Monitor) -> String {
    if m.primary {
        return "primary".to_string();
    }
    let cleaned: String = m
        .name
        .trim_start_matches(['\\', '.'])
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '_' })
        .collect();
    if cleaned.is_empty() {
        format!("mon_{}_{}_{}x{}", m.x, m.y, m.w, m.h)
    } else {
        cleaned
    }
}

/// Smooth Apple-style cubic-bezier / damped-spring ease in `[0.0, 1.0]` for accordion and stack flight.
pub fn ease_accordion(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    if u <= 0.0 {
        return 0.0;
    }
    if u >= 1.0 {
        return 1.0;
    }
    let smooth = u * u * (3.0 - 2.0 * u);
    let ease_out = 1.0 - (1.0 - u).powi(3);
    let spring = (-6.0 * u).exp() * (u * std::f32::consts::PI * 2.0).sin() * (1.0 - u) * 0.02;
    (smooth * 0.45 + ease_out * 0.55 + spring).clamp(0.0, 1.0)
}

pub fn lerp_rect(from: Rect, to: Rect, t: f32) -> Rect {
    let e = ease_accordion(t);
    rect(
        from.x + (to.x - from.x) * e,
        from.y + (to.y - from.y) * e,
        from.w + (to.w - from.w) * e,
        from.h + (to.h - from.h) * e,
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct StackZoneInput {
    pub index: usize,
    pub id: String,
    pub home_x: f32,
    pub home_y: f32,
    pub home_w_dip: f32,
    pub home_h_dip: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StackSlotLayout {
    pub index: usize,
    pub id: String,
    pub rect: Rect,
    pub expanded: bool,
}

/// Deterministic reading order for stacking zones on a monitor:
/// honors `saved_order` for existing members, then appends newcomers ordered by
/// logical column (left-to-right) and vertical position (top-to-bottom).
pub fn stack_reading_order(zones: &[StackZoneInput], work: Rect, saved_order: &[String]) -> Vec<usize> {
    let mut order: Vec<usize> = Vec::with_capacity(zones.len());
    for id in saved_order {
        if let Some(pos) = zones.iter().position(|z| z.id == *id) {
            if !order.contains(&pos) {
                order.push(pos);
            }
        }
    }
    let col_w = (work.w / 3.0).max(200.0);
    let mut newcomers: Vec<usize> = (0..zones.len()).filter(|i| !order.contains(i)).collect();
    newcomers.sort_by(|&a, &b| {
        let za = &zones[a];
        let zb = &zones[b];
        let ca = ((za.home_x - work.x) / col_w).floor() as i32;
        let cb = ((zb.home_x - work.x) / col_w).floor() as i32;
        let ya = (za.home_y / 32.0).round() as i32;
        let yb = (zb.home_y / 32.0).round() as i32;
        ca.cmp(&cb).then_with(|| ya.cmp(&yb)).then_with(|| za.home_x.total_cmp(&zb.home_x)).then_with(|| za.id.cmp(&zb.id))
    });
    order.extend(newcomers);
    order
}

/// Uniform stack column width in DIPs clamped to `320..=460` and the safe work width.
pub fn compute_stack_width_dip(zones: &[StackZoneInput], work_w_dip: f32, margin_x_dip: f32) -> f32 {
    let avg = if zones.is_empty() {
        380.0
    } else {
        zones.iter().map(|z| z.home_w_dip.max(MIN_W)).sum::<f32>() / zones.len() as f32
    };
    let max_fit = (work_w_dip - 2.0 * margin_x_dip).max(MIN_W);
    avg.round().clamp(STACK_MIN_W_DIP, STACK_MAX_W_DIP).min(max_fit)
}

/// Compute exact physical-pixel rectangles for a docked accordion stack inside `work`.
/// Guarantees zero overlap, strict adherence to `[work.x, work.right()]` and `[work.y, work.bottom()]`,
/// automatic upward push when expanding near the bottom, and safe expanded-height clamping on short displays.
pub fn compute_accordion_stack_layout(
    zones: &[StackZoneInput],
    work: Rect,
    scale: f32,
    side: FenceStackSide,
    expanded_id: Option<&str>,
    saved_order: &[String],
) -> Vec<StackSlotLayout> {
    if zones.is_empty() {
        return vec![];
    }
    let scale = scale.max(0.5);
    let ordered_positions = stack_reading_order(zones, work, saved_order);
    let work_w_dip = (work.w / scale).max(MIN_W);
    let work_h_dip = (work.h / scale).max(STOW_HEIGHT);
    let margin_x_dip = STACK_MARGIN_X_DIP.min((work_w_dip * 0.08).max(8.0));
    let min_top_dip = STACK_MIN_TOP_DIP.min((work_h_dip * 0.06).max(4.0));
    let min_bot_dip = STACK_MIN_BOTTOM_DIP.min((work_h_dip * 0.06).max(4.0));
    let default_top_dip = STACK_DEFAULT_TOP_DIP.min((work_h_dip * 0.08).max(min_top_dip));

    let stack_w_dip = compute_stack_width_dip(zones, work_w_dip, margin_x_dip);
    let stack_w_px = (stack_w_dip * scale).ceil().min(work.w);
    let margin_x_px = (margin_x_dip * scale).round();
    let raw_x = match side {
        FenceStackSide::Left => work.x + margin_x_px,
        FenceStackSide::Right => work.right() - margin_x_px - stack_w_px,
    };
    let stack_x = raw_x.clamp(work.x, (work.right() - stack_w_px).max(work.x)).round();

    let bar_h_px = (STOW_HEIGHT * scale).ceil().min(work.h);
    let mut gap_px = (STACK_GAP_DIP * scale).round().max(1.0);
    let min_top_y = (work.y + (min_top_dip * scale).round()).min(work.bottom() - bar_h_px);
    let max_bottom_y = (work.bottom() - (min_bot_dip * scale).round()).max(min_top_y + bar_h_px);
    let default_top_y = (work.y + (default_top_dip * scale).round()).clamp(min_top_y, max_bottom_y);

    let n = ordered_positions.len();
    let expanded_rank = expanded_id.and_then(|eid| ordered_positions.iter().position(|&pos| zones[pos].id == eid));
    let desired_exp_h_px = expanded_rank.map(|rank| {
        let z = &zones[ordered_positions[rank]];
        (z.home_h_dip.max(MIN_H) * scale).ceil()
    });

    let max_avail_h = (max_bottom_y - min_top_y).max(bar_h_px);
    let min_exp_h_px = (MIN_H * scale).ceil();
    let collapsed_count = if expanded_rank.is_some() { n.saturating_sub(1) } else { n };
    let gaps_count = n.saturating_sub(1) as f32;

    // If many bars crowd a short screen, softly tighten inter-bar gap before sacrificing expanded usability.
    if gaps_count > 0.0 {
        let need_min = collapsed_count as f32 * bar_h_px + if expanded_rank.is_some() { min_exp_h_px } else { 0.0 } + gaps_count * gap_px;
        if need_min > max_avail_h {
            let min_gap = (4.0 * scale).round().max(1.0);
            let target_gap = ((max_avail_h - collapsed_count as f32 * bar_h_px - if expanded_rank.is_some() { min_exp_h_px } else { 0.0 }) / gaps_count).floor();
            gap_px = target_gap.clamp(min_gap, gap_px);
            // Extreme fallback when even all collapsed bars exceed max_avail_h: allow zero-overlap tight packing.
            if collapsed_count as f32 * bar_h_px + gaps_count * gap_px > max_avail_h {
                gap_px = ((max_avail_h - collapsed_count as f32 * bar_h_px) / gaps_count).floor().clamp(0.0, gap_px);
            }
        }
    }

    let others_h_px = collapsed_count as f32 * bar_h_px + gaps_count * gap_px;
    let total_desired_h = others_h_px + desired_exp_h_px.unwrap_or(0.0);

    // Step 1: Try default top; if bottom would collide with Dock/work_bottom, push stack upward (clamped at min_top_y).
    let start_y = if default_top_y + total_desired_h <= max_bottom_y {
        default_top_y
    } else {
        (max_bottom_y - total_desired_h).max(min_top_y)
    }
    .round();

    // Step 2: If total height still exceeds available work height, safely clamp the expanded zone's height.
    let avail_from_start = (max_bottom_y - start_y).max(bar_h_px);
    let clamped_exp_h_px = desired_exp_h_px.map(|desired| {
        let budget = (avail_from_start - others_h_px).max(bar_h_px);
        desired.min(budget).floor().max(bar_h_px)
    });

    let mut out = Vec::with_capacity(n);
    let mut y = start_y;
    for (rank, &pos) in ordered_positions.iter().enumerate() {
        let z = &zones[pos];
        let expanded = expanded_rank == Some(rank);
        let h = if expanded { clamped_exp_h_px.unwrap_or(bar_h_px) } else { bar_h_px };
        let clamped_h = h.min((work.bottom() - y).max(1.0));
        out.push(StackSlotLayout {
            index: z.index,
            id: z.id.clone(),
            rect: rect(stack_x, y, stack_w_px, clamped_h),
            expanded,
        });
        y = (y + clamped_h + gap_px).round();
    }
    out
}

fn stack_input_for(index: usize, z: &Zone) -> StackZoneInput {
    let (home_x, home_y, home_w_dip, home_h_dip) = if let Some([hx, hy, hw, hh]) = z.stack_home {
        (hx as f32, hy as f32, (hw as f32).max(MIN_W), (hh as f32).max(MIN_H))
    } else {
        (z.x, z.y, z.width.max(MIN_W), z.height.max(MIN_H))
    };
    StackZoneInput { index, id: z.id.clone(), home_x, home_y, home_w_dip, home_h_dip }
}

fn apply_stack_slots(cfg: &mut FencesCfg, slots: &[StackSlotLayout], scale: f32) {
    let scale = scale.max(0.5);
    for slot in slots {
        if let Some(z) = cfg.zones.get_mut(slot.index) {
            z.x = slot.rect.x;
            z.y = slot.rect.y;
            z.width = (slot.rect.w / scale).round().max(MIN_W);
            if slot.expanded {
                z.height = (slot.rect.h / scale).floor().max(STOW_HEIGHT);
            }
            z.placed = true;
            z.collapsed = !slot.expanded;
        }
    }
}

/// Gather all `zone_indices` on monitor `mon_key` into a neat docked bar stack, saving `stack_home` losslessly.
pub fn enter_monitor_stack(cfg: &mut FencesCfg, mon_key: &str, zone_indices: &[usize], work: Rect, scale: f32) -> Vec<StackSlotLayout> {
    if zone_indices.is_empty() {
        return vec![];
    }
    let existing = cfg.monitor_stacks.get(mon_key).cloned().unwrap_or_else(|| FenceMonitorStack {
        active: false,
        side: cfg.stack_side,
        expanded_id: None,
        order: vec![],
    });
    for &i in zone_indices {
        if let Some(z) = cfg.zones.get_mut(i) {
            if z.stack_home.is_none() {
                z.stack_home = Some([z.x.round() as i32, z.y.round() as i32, z.width.max(MIN_W).round() as i32, z.height.max(MIN_H).round() as i32]);
            }
            z.collapsed = true;
        }
    }
    let inputs: Vec<StackZoneInput> = zone_indices.iter().filter_map(|&i| cfg.zones.get(i).map(|z| stack_input_for(i, z))).collect();
    let slots = compute_accordion_stack_layout(&inputs, work, scale, existing.side, None, &existing.order);
    let order: Vec<String> = slots.iter().map(|s| s.id.clone()).collect();
    apply_stack_slots(cfg, &slots, scale);
    cfg.monitor_stacks.insert(
        mon_key.to_string(),
        FenceMonitorStack { active: true, side: existing.side, expanded_id: None, order },
    );
    slots
}

/// Click a stacked fence bar/button in stack mode: accordion push-apart expand, exclusive switch, or collapse.
pub fn toggle_accordion_item(cfg: &mut FencesCfg, mon_key: &str, zone_idx: usize, work: Rect, scale: f32) -> Option<Vec<StackSlotLayout>> {
    let target_id = cfg.zones.get(zone_idx)?.id.clone();
    let mut stack = cfg.monitor_stacks.get(mon_key)?.clone();
    if !stack.active || !stack.order.iter().any(|id| id == &target_id) {
        return None;
    }
    let next_expanded = if stack.expanded_id.as_deref() == Some(target_id.as_str()) {
        None
    } else {
        Some(target_id)
    };
    stack.expanded_id = next_expanded;
    let inputs: Vec<StackZoneInput> = stack
        .order
        .iter()
        .filter_map(|id| cfg.zones.iter().position(|z| z.id == *id).map(|i| stack_input_for(i, &cfg.zones[i])))
        .collect();
    let slots = compute_accordion_stack_layout(&inputs, work, scale, stack.side, stack.expanded_id.as_deref(), &stack.order);
    stack.order = slots.iter().map(|s| s.id.clone()).collect();
    apply_stack_slots(cfg, &slots, scale);
    cfg.monitor_stacks.insert(mon_key.to_string(), stack);
    Some(slots)
}

/// Switch a monitor's active stack between Left and Right edge.
pub fn switch_monitor_stack_side(cfg: &mut FencesCfg, mon_key: &str, side: FenceStackSide, work: Rect, scale: f32) -> Option<Vec<StackSlotLayout>> {
    let mut stack = cfg.monitor_stacks.get(mon_key)?.clone();
    if !stack.active {
        return None;
    }
    stack.side = side;
    cfg.stack_side = side;
    let inputs: Vec<StackZoneInput> = stack
        .order
        .iter()
        .filter_map(|id| cfg.zones.iter().position(|z| z.id == *id).map(|i| stack_input_for(i, &cfg.zones[i])))
        .collect();
    let slots = compute_accordion_stack_layout(&inputs, work, scale, stack.side, stack.expanded_id.as_deref(), &stack.order);
    apply_stack_slots(cfg, &slots, scale);
    cfg.monitor_stacks.insert(mon_key.to_string(), stack);
    Some(slots)
}

/// Detach a dragged zone from its monitor's stack and smoothly close the gap for remaining bars.
pub fn detach_zone_from_stack(cfg: &mut FencesCfg, mon_key: &str, zone_idx: usize, new_x: f32, new_y: f32, work: Rect, scale: f32) -> Option<Vec<StackSlotLayout>> {
    let detached_id = cfg.zones.get(zone_idx)?.id.clone();
    let mut stack = cfg.monitor_stacks.get(mon_key)?.clone();
    if !stack.active || !stack.order.iter().any(|id| id == &detached_id) {
        return None;
    }
    stack.order.retain(|id| id != &detached_id);
    if stack.expanded_id.as_deref() == Some(detached_id.as_str()) {
        stack.expanded_id = None;
    }
    if let Some(z) = cfg.zones.get_mut(zone_idx) {
        if let Some([_, _, hw, hh]) = z.stack_home.take() {
            z.width = (hw as f32).max(MIN_W);
            z.height = (hh as f32).max(MIN_H);
        }
        z.x = new_x;
        z.y = new_y;
        z.placed = true;
    }
    if stack.order.is_empty() {
        stack.active = false;
        cfg.monitor_stacks.insert(mon_key.to_string(), stack);
        return Some(vec![]);
    }
    let inputs: Vec<StackZoneInput> = stack
        .order
        .iter()
        .filter_map(|id| cfg.zones.iter().position(|z| z.id == *id).map(|i| stack_input_for(i, &cfg.zones[i])))
        .collect();
    let slots = compute_accordion_stack_layout(&inputs, work, scale, stack.side, stack.expanded_id.as_deref(), &stack.order);
    stack.order = slots.iter().map(|s| s.id.clone()).collect();
    apply_stack_slots(cfg, &slots, scale);
    cfg.monitor_stacks.insert(mon_key.to_string(), stack);
    Some(slots)
}

/// Exit stack mode on monitor `mon_key` and restore all stacked zones back to their saved `stack_home`.
pub fn exit_monitor_stack(cfg: &mut FencesCfg, mon_key: &str, zone_indices: &[usize]) -> Vec<usize> {
    let mut restored = Vec::new();
    let stack_ids: Vec<String> = cfg.monitor_stacks.get(mon_key).map(|s| s.order.clone()).unwrap_or_default();
    if let Some(stack) = cfg.monitor_stacks.get_mut(mon_key) {
        stack.active = false;
        stack.expanded_id = None;
        stack.order.clear();
    }
    for &i in zone_indices {
        if let Some(z) = cfg.zones.get_mut(i) {
            let in_stack = z.stack_home.is_some() || stack_ids.iter().any(|id| id == &z.id);
            if let Some([hx, hy, hw, hh]) = z.stack_home.take() {
                z.x = hx as f32;
                z.y = hy as f32;
                z.width = (hw as f32).max(MIN_W);
                z.height = (hh as f32).max(MIN_H);
                z.placed = true;
            }
            if in_stack || z.collapsed {
                z.collapsed = false;
                restored.push(i);
            }
        }
    }
    restored
}

// ── Theme-Matched Tactile / Smoked-Glass Fence Header & Bar Buttons ─────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FenceBtnKind {
    Stow { stowed: bool },
    Settings,
    AddFolder,
    LockPin { locked: bool },
    Convert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FenceBtnState {
    Normal,
    Hovered,
    Active,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FenceBtnPalette {
    pub bg_top: Color,
    pub bg_mid: Color,
    pub bg_bot: Color,
    pub border: Color,
    pub top_highlight: Color,
    pub shadow: Color,
    pub glyph_primary: Color,
    pub glyph_accent: Color,
    pub glow: Color,
}

/// Cohesive, theme-native micro-relief / smoked-glass color tokens for every fence header & bar button.
/// Guaranteed zero blue cast on `TranslucentFrost`.
pub fn fence_btn_palette(theme: MaterialTheme, state: FenceBtnState) -> FenceBtnPalette {
    match (theme, state) {
        // ── MatteObsidian (哑光黑曜石 · 黑金) ──
        (MaterialTheme::MatteObsidian, FenceBtnState::Normal) => FenceBtnPalette {
            bg_top: rgb(0x2f3440),
            bg_mid: rgb(0x232731),
            bg_bot: rgb(0x191c24),
            border: rgb(0x635d52).alpha(0.68),
            top_highlight: rgb(0xf3cf97).alpha(0.42),
            shadow: Color::BLACK.alpha(0.36),
            glyph_primary: rgb(0xedeae3),
            glyph_accent: rgb(0xf3cf97),
            glow: Color::BLACK.alpha(0.0),
        },
        (MaterialTheme::MatteObsidian, FenceBtnState::Hovered) => FenceBtnPalette {
            bg_top: rgb(0x3c404b),
            bg_mid: rgb(0x2c303a),
            bg_bot: rgb(0x1f222b),
            border: rgb(0xf3cf97).alpha(0.76),
            top_highlight: rgb(0xf8dfb2).alpha(0.68),
            shadow: Color::BLACK.alpha(0.42),
            glyph_primary: rgb(0xfbf8f1),
            glyph_accent: rgb(0xf7d8a3),
            glow: rgb(0xf3cf97).alpha(0.14),
        },
        (MaterialTheme::MatteObsidian, FenceBtnState::Active) => FenceBtnPalette {
            bg_top: rgb(0x413624),
            bg_mid: rgb(0x2f281c),
            bg_bot: rgb(0x201c15),
            border: rgb(0xf3cf97).alpha(0.88),
            top_highlight: rgb(0xfbe6be).alpha(0.72),
            shadow: Color::BLACK.alpha(0.40),
            glyph_primary: rgb(0xf3cf97),
            glyph_accent: rgb(0xfff1d2),
            glow: rgb(0xf3cf97).alpha(0.20),
        },

        // ── PorcelainWhite (陶瓷白 · 白金) ──
        (MaterialTheme::PorcelainWhite, FenceBtnState::Normal) => FenceBtnPalette {
            bg_top: rgb(0xffffff),
            bg_mid: rgb(0xf6f7fa),
            bg_bot: rgb(0xe7ebf2),
            border: rgb(0xc8d0dc).alpha(0.92),
            top_highlight: Color::WHITE.alpha(0.96),
            shadow: Color::BLACK.alpha(0.11),
            glyph_primary: rgb(0x252c3a),
            glyph_accent: rgb(0xb8893b),
            glow: Color::BLACK.alpha(0.0),
        },
        (MaterialTheme::PorcelainWhite, FenceBtnState::Hovered) => FenceBtnPalette {
            bg_top: rgb(0xffffff),
            bg_mid: rgb(0xfaf6ec),
            bg_bot: rgb(0xefe6d4),
            border: rgb(0xc99c4e).alpha(0.84),
            top_highlight: Color::WHITE,
            shadow: Color::BLACK.alpha(0.14),
            glyph_primary: rgb(0x1b212d),
            glyph_accent: rgb(0xa9792c),
            glow: rgb(0xdfb368).alpha(0.16),
        },
        (MaterialTheme::PorcelainWhite, FenceBtnState::Active) => FenceBtnPalette {
            bg_top: rgb(0xfdf7e9),
            bg_mid: rgb(0xf5e8cc),
            bg_bot: rgb(0xe8d5ae),
            border: rgb(0xc29342).alpha(0.90),
            top_highlight: rgb(0xfffdf6).alpha(0.95),
            shadow: Color::BLACK.alpha(0.13),
            glyph_primary: rgb(0x8a5f1c),
            glyph_accent: rgb(0xc4923a),
            glow: rgb(0xdfb368).alpha(0.22),
        },

        // ── TranslucentFrost (烟熏黑曜透玻璃 · 零蓝偏 #1C1B1A / #F4EEE2 / #DFB368) ──
        (MaterialTheme::TranslucentFrost, FenceBtnState::Normal) => FenceBtnPalette {
            bg_top: rgb(0x3b3937).alpha(0.62),
            bg_mid: rgb(0x282625).alpha(0.68),
            bg_bot: rgb(0x1c1b1a).alpha(0.76),
            border: rgb(0xf4eee2).alpha(0.36),
            top_highlight: rgb(0xf4eee2).alpha(0.54),
            shadow: rgb(0x0b0a0a).alpha(0.32),
            glyph_primary: rgb(0xf4eee2).alpha(0.95),
            glyph_accent: rgb(0xdfb368),
            glow: Color::BLACK.alpha(0.0),
        },
        (MaterialTheme::TranslucentFrost, FenceBtnState::Hovered) => FenceBtnPalette {
            bg_top: rgb(0x4b443b).alpha(0.76),
            bg_mid: rgb(0x342f29).alpha(0.80),
            bg_bot: rgb(0x221f1c).alpha(0.86),
            border: rgb(0xdfb368).alpha(0.78),
            top_highlight: rgb(0xf4eee2).alpha(0.68),
            shadow: rgb(0x0a0908).alpha(0.38),
            glyph_primary: rgb(0xfbf8f2),
            glyph_accent: rgb(0xebc47b),
            glow: rgb(0xdfb368).alpha(0.16),
        },
        (MaterialTheme::TranslucentFrost, FenceBtnState::Active) => FenceBtnPalette {
            bg_top: rgb(0x4a3d29).alpha(0.80),
            bg_mid: rgb(0x352c1e).alpha(0.84),
            bg_bot: rgb(0x221c14).alpha(0.88),
            border: rgb(0xdfb368).alpha(0.88),
            top_highlight: rgb(0xf4eee2).alpha(0.65),
            shadow: rgb(0x0a0908).alpha(0.36),
            glyph_primary: rgb(0xdfb368),
            glyph_accent: rgb(0xf4eee2),
            glow: rgb(0xdfb368).alpha(0.22),
        },
    }
}

/// Draw a complete theme-matched micro-relief / glass squircle button with custom round-capped vector icon.
pub fn draw_fence_button(p: &smooth_compose::Painter, r: Rect, theme: MaterialTheme, kind: FenceBtnKind, state: FenceBtnState, alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.02 || r.w <= 4.0 || r.h <= 4.0 {
        return;
    }
    let scale_a = |c: Color| c.alpha(c.a * a);
    let pal = fence_btn_palette(theme, state);
    let radius = (r.h.min(r.w) * 0.32).clamp(6.0, 10.0);

    // 1. Soft micro-relief contact shadow beneath badge.
    p.fill(r.offset(0.0, 1.2).inset(-0.4, -0.2), radius + 0.6, scale_a(pal.shadow));
    // 2. Sculpted vertical gradient pill surface.
    p.fill_gradient(
        r,
        radius,
        &[(0.0, scale_a(pal.bg_top)), (0.55, scale_a(pal.bg_mid)), (1.0, scale_a(pal.bg_bot))],
        false,
    );
    // 3. Subtle hover/active warm golden inner glow wash.
    if pal.glow.a > 0.005 {
        p.fill(r.inset(1.0, 1.0), (radius - 1.0).max(1.0), scale_a(pal.glow));
    }
    // 4. Outer hairline theme border + delicate inner bevel + top specular edge highlight.
    p.stroke(r, radius, 0.9, scale_a(pal.border));
    p.stroke(
        r.inset(0.95, 0.95),
        (radius - 0.95).max(1.0),
        0.65,
        scale_a(pal.top_highlight.alpha(pal.top_highlight.a * 0.28)),
    );
    let hi_inset = (radius * 0.68).min(r.w * 0.35);
    p.round_line((r.x + hi_inset, r.y + 1.1), (r.right() - hi_inset, r.y + 1.1), 0.95, scale_a(pal.top_highlight));

    // 5. Optically centered, pixel-snapped, DPI-crisp vector icon with round caps & joins.
    let snap = |v: f32| (v * p.scale).round() / p.scale;
    let cx = snap(r.cx());
    let cy = snap(r.cy());
    let k = (r.w.min(r.h) / 28.0).clamp(0.78, 1.35);
    let pri = scale_a(pal.glyph_primary);
    let acc = scale_a(pal.glyph_accent);

    match kind {
        FenceBtnKind::Stow { stowed } => {
            if stowed {
                // Sleek floating bar at top + crisp downward expand chevron in gold.
                let bar = rect(cx - 6.6 * k, cy - 5.4 * k, 13.2 * k, 4.2 * k);
                p.fill(bar, 2.1 * k, acc.alpha(acc.a * 0.32));
                p.stroke(bar, 2.1 * k, 1.35 * k, pri);
                p.polyline(
                    &[(cx - 3.9 * k, cy + 1.3 * k), (cx, cy + 5.1 * k), (cx + 3.9 * k, cy + 1.3 * k)],
                    false,
                    1.65 * k,
                    acc,
                );
            } else {
                // Sculpted window frame + gold-tinted top bar + upward tuck chevron.
                let frame = rect(cx - 6.4 * k, cy - 5.6 * k, 12.8 * k, 11.2 * k);
                p.fill(rect(frame.x + 1.0 * k, frame.y + 1.0 * k, frame.w - 2.0 * k, 3.1 * k), 1.4 * k, acc.alpha(acc.a * 0.34));
                p.stroke(frame, 2.8 * k, 1.35 * k, pri);
                p.round_line((frame.x + 1.2 * k, frame.y + 4.2 * k), (frame.right() - 1.2 * k, frame.y + 4.2 * k), 1.15 * k, pri.alpha(pri.a * 0.85));
                p.polyline(
                    &[(cx - 3.1 * k, cy + 3.1 * k), (cx, cy + 0.1 * k), (cx + 3.1 * k, cy + 3.1 * k)],
                    false,
                    1.55 * k,
                    acc,
                );
            }
        }
        FenceBtnKind::Settings => {
            // Precision 6-tooth mechanical gear + champagne-gold center jewel.
            let ring_r = 3.9 * k;
            p.arc(cx, cy, ring_r, 1.4 * k, 0.0, 1.0, pri);
            for step in 0..6 {
                let ang = step as f32 * (std::f32::consts::TAU / 6.0) + std::f32::consts::FRAC_PI_6;
                let (s, c) = ang.sin_cos();
                let p0 = (cx + c * (ring_r + 0.5 * k), cy + s * (ring_r + 0.5 * k));
                let p1 = (cx + c * (ring_r + 2.15 * k), cy + s * (ring_r + 2.15 * k));
                p.round_line(p0, p1, 1.85 * k, pri);
            }
            p.circle(cx, cy, 1.85 * k, acc);
        }
        FenceBtnKind::AddFolder => {
            // Sculpted miniature folder contour + bold warm-gold '+' action mark.
            let pts = [
                (cx - 6.4 * k, cy - 3.8 * k),
                (cx - 6.4 * k, cy - 5.2 * k),
                (cx - 1.6 * k, cy - 5.2 * k),
                (cx - 0.1 * k, cy - 3.4 * k),
                (cx + 6.4 * k, cy - 3.4 * k),
                (cx + 6.4 * k, cy + 5.1 * k),
                (cx - 6.4 * k, cy + 5.1 * k),
            ];
            p.fill_poly(&pts, pri.alpha(pri.a * 0.11));
            p.polyline(&pts, true, 1.35 * k, pri);
            // Gold '+' nestled inside the folder body.
            let py = cy + 0.9 * k;
            p.round_line((cx - 2.6 * k, py), (cx + 2.6 * k, py), 1.6 * k, acc);
            p.round_line((cx, py - 2.6 * k), (cx, py + 2.6 * k), 1.6 * k, acc);
        }
        FenceBtnKind::LockPin { locked } => {
            let body = rect(cx - 5.2 * k, cy - 0.6 * k, 10.4 * k, 6.8 * k);
            if locked {
                // Closed golden-accent padlock.
                p.arc(cx, cy - 2.4 * k, 3.1 * k, 1.45 * k, 0.75, 1.0, pri);
                p.arc(cx, cy - 2.4 * k, 3.1 * k, 1.45 * k, 0.0, 0.25, pri);
                p.round_line((cx - 3.1 * k, cy - 2.4 * k), (cx - 3.1 * k, cy - 0.6 * k), 1.45 * k, pri);
                p.round_line((cx + 3.1 * k, cy - 2.4 * k), (cx + 3.1 * k, cy - 0.6 * k), 1.45 * k, pri);
                p.fill(body, 2.2 * k, pri.alpha(pri.a * 0.26));
                p.stroke(body, 2.2 * k, 1.4 * k, pri);
                p.circle(cx, cy + 2.7 * k, 1.35 * k, acc);
            } else {
                // Open-shackle unlocked padlock (clear affordance for "锁定位置").
                p.arc(cx, cy - 2.6 * k, 3.1 * k, 1.4 * k, 0.75, 1.0, pri);
                p.arc(cx, cy - 2.6 * k, 3.1 * k, 1.4 * k, 0.0, 0.20, pri);
                p.round_line((cx - 3.1 * k, cy - 2.6 * k), (cx - 3.1 * k, cy - 0.6 * k), 1.4 * k, pri);
                p.fill(body, 2.2 * k, pri.alpha(pri.a * 0.10));
                p.stroke(body, 2.2 * k, 1.35 * k, pri);
                p.circle(cx, cy + 2.7 * k, 1.25 * k, acc);
            }
        }
        FenceBtnKind::Convert => {
            // Precision picture frame + mountain ridge + warm champagne-gold sun.
            let frame = rect(cx - 6.4 * k, cy - 5.1 * k, 12.8 * k, 10.2 * k);
            p.fill(frame, 2.4 * k, pri.alpha(pri.a * 0.09));
            p.stroke(frame, 2.4 * k, 1.35 * k, pri);
            p.polyline(
                &[
                    (frame.x + 1.8 * k, frame.bottom() - 2.0 * k),
                    (cx - 1.6 * k, cy + 0.1 * k),
                    (cx + 0.8 * k, cy + 2.2 * k),
                    (cx + 2.8 * k, cy + 0.8 * k),
                    (frame.right() - 1.8 * k, frame.bottom() - 2.0 * k),
                ],
                false,
                1.35 * k,
                pri,
            );
            p.circle(frame.right() - 3.6 * k, frame.y + 3.2 * k, 1.35 * k, acc);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StowDirection {
    Stow,
    Expand,
}

/// Deterministic snapshot of a single frame along the macOS Genie stow/expand curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GenieFrame {
    /// 0.0 = fully expanded, 1.0 = fully stowed bar.
    pub progress: f32,
    /// Rendered height in DIPs.
    pub height: f32,
    /// Total horizontal bottom-edge inward pinch as a ratio of width (0.0..=0.14).
    pub bottom_inset_ratio: f32,
    /// Opacity of the body grid and footer (0.0..=1.0).
    pub content_opacity: f32,
    /// Vertical squash factor for the body content (0.0..=1.0).
    pub content_scale_y: f32,
    /// Horizontal taper factor for the body content (0.86..=1.0).
    pub content_scale_x: f32,
    /// Crossfade blend toward compact stowed-bar chrome (0.0 = expanded chrome, 1.0 = stowed bar).
    pub bar_blend: f32,
    /// Corner radius in DIPs.
    pub radius: f32,
    /// True once the transition has reached its resting endpoint.
    pub settled: bool,
}

/// Sample the deterministic macOS Genie + damped-spring stow/expand animation curve at `t in [0.0, 1.0]`.
pub fn sample_genie(direction: StowDirection, t: f32, expanded_h: f32, stowed_h: f32, reduced_motion: bool) -> GenieFrame {
    let expanded_h = expanded_h.max(MIN_H);
    let stowed_h = stowed_h.clamp(28.0, HEADER);
    let u = if reduced_motion { 1.0 } else { t.clamp(0.0, 1.0) };
    let settled = u >= 1.0;

    // Raw stow progress: 0.0 = expanded, 1.0 = stowed.
    let raw_stow = match direction {
        StowDirection::Stow => u,
        StowDirection::Expand => 1.0 - u,
    };

    if u <= 0.0 {
        return if direction == StowDirection::Stow {
            GenieFrame {
                progress: 0.0,
                height: expanded_h,
                bottom_inset_ratio: 0.0,
                content_opacity: 1.0,
                content_scale_y: 1.0,
                content_scale_x: 1.0,
                bar_blend: 0.0,
                radius: 22.0,
                settled: false,
            }
        } else {
            GenieFrame {
                progress: 1.0,
                height: stowed_h,
                bottom_inset_ratio: 0.0,
                content_opacity: 0.0,
                content_scale_y: 0.0,
                content_scale_x: 1.0,
                bar_blend: 1.0,
                radius: stowed_h * 0.5,
                settled: false,
            }
        };
    }
    if u >= 1.0 {
        return if direction == StowDirection::Stow {
            GenieFrame {
                progress: 1.0,
                height: stowed_h,
                bottom_inset_ratio: 0.0,
                content_opacity: 0.0,
                content_scale_y: 0.0,
                content_scale_x: 1.0,
                bar_blend: 1.0,
                radius: stowed_h * 0.5,
                settled: true,
            }
        } else {
            GenieFrame {
                progress: 0.0,
                height: expanded_h,
                bottom_inset_ratio: 0.0,
                content_opacity: 1.0,
                content_scale_y: 1.0,
                content_scale_x: 1.0,
                bar_blend: 0.0,
                radius: 22.0,
                settled: true,
            }
        };
    }

    // Smooth macOS-like acceleration/deceleration plus a subtle damped spring tail that vanishes at u=0 and u=1.
    let smooth = u * u * (3.0 - 2.0 * u);
    let ease_out = 1.0 - (1.0 - u).powi(3);
    let blend_ease = smooth * 0.68 + ease_out * 0.32;
    let spring_tail = (-5.2 * u).exp() * (u * std::f32::consts::PI * 2.5).sin() * (1.0 - u) * 0.035;
    let travel = (blend_ease + spring_tail).clamp(0.0, 1.018);

    let stow_t = match direction {
        StowDirection::Stow => travel,
        StowDirection::Expand => (1.0 - travel).clamp(0.0, 1.018),
    };

    let height = (expanded_h + (stowed_h - expanded_h) * stow_t).clamp(stowed_h - 2.0, expanded_h + 4.0);
    // Bell-shaped bottom-edge suction pinch peaking around mid-flight (~11.9% at t=0.45, right inside 8%-14%).
    let pinch_env = (raw_stow * std::f32::consts::PI).sin().max(0.0).powf(0.85);
    let bottom_inset_ratio = pinch_env * MAX_BOTTOM_PINCH_RATIO;

    // Content fades and compresses vertically as it pulls into the header bar.
    let content_opacity = (1.0 - raw_stow * 1.12).clamp(0.0, 1.0);
    let content_scale_y = ((height - stowed_h) / (expanded_h - stowed_h).max(1.0)).clamp(0.0, 1.0);
    let content_scale_x = (1.0 - bottom_inset_ratio * 0.65).clamp(0.86, 1.0);
    let bar_blend = stow_t.clamp(0.0, 1.0);
    let radius = 22.0 + (stowed_h * 0.5 - 22.0) * bar_blend;

    GenieFrame {
        progress: raw_stow.clamp(0.0, 1.0),
        height,
        bottom_inset_ratio,
        content_opacity,
        content_scale_y,
        content_scale_x,
        bar_blend,
        radius,
        settled,
    }
}

/// Order zones top-to-bottom, then left-to-right, with ~35ms stagger per zone for wave stow/expand.
#[cfg(test)]
pub fn wave_stagger_order(rects: &[(usize, Rect)]) -> Vec<(usize, u64)> {
    let mut ordered = rects.to_vec();
    ordered.sort_by(|(_, a), (_, b)| {
        let ay = (a.y / 32.0).round() as i32;
        let by = (b.y / 32.0).round() as i32;
        ay.cmp(&by).then_with(|| a.x.total_cmp(&b.x))
    });
    ordered.into_iter().enumerate().map(|(rank, (idx, _))| (idx, rank as u64 * WAVE_STAGGER_MS)).collect()
}

/// Deterministic marquee sampling for overflowing minimized bar titles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarqueeFrame {
    pub offset: f32,
    pub overflow: f32,
    pub active: bool,
}

pub fn sample_marquee(text_width: f32, viewport_width: f32, elapsed_s: f32, hovered: bool, enabled: bool) -> MarqueeFrame {
    let overflow = (text_width - viewport_width).max(0.0);
    if !enabled || overflow <= 1.0 {
        return MarqueeFrame { offset: 0.0, overflow: 0.0, active: false };
    }
    let travel_s = (overflow / MARQUEE_SPEED_DIP_S).max(0.1);
    let cycle_s = MARQUEE_PAUSE_S * 2.0 + travel_s * 2.0;
    let t = elapsed_s.max(0.0).rem_euclid(cycle_s);
    let offset = if t <= MARQUEE_PAUSE_S {
        0.0
    } else if t <= MARQUEE_PAUSE_S + travel_s {
        ((t - MARQUEE_PAUSE_S) * MARQUEE_SPEED_DIP_S).min(overflow)
    } else if t <= MARQUEE_PAUSE_S * 2.0 + travel_s {
        overflow
    } else {
        (overflow - (t - MARQUEE_PAUSE_S * 2.0 - travel_s) * MARQUEE_SPEED_DIP_S).max(0.0)
    };
    MarqueeFrame { offset, overflow, active: !hovered }
}

/// Available title viewport width inside a stowed bar of width `bar_w` (clear of left padding and right expand button).
pub fn stowed_title_rect(bar_w: f32, bar_h: f32) -> Rect {
    let left_pad = 14.0;
    let right_reserved = 44.0;
    rect(left_pad, 0.0, (bar_w - left_pad - right_reserved).max(1.0), bar_h)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FenceEntryMeta {
    pub is_dir: bool,
    pub modified: u64,
}

pub fn new_zone(title: &str) -> Zone {
    let stamp = std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    Zone { id: format!("{title}-{stamp}"), title: title.into(), ..Default::default() }
}

pub fn toggle(c: &mut Config) {
    c.fences.enabled ^= true;
    if c.fences.enabled && c.fences.zones.is_empty() {
        use windows::Win32::UI::Shell::*;
        let mut first = new_zone("常用工作区");
        first.folder_path = unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok().map(util::take) };
        c.fences.zones = vec![first, new_zone("快捷收纳")];
    }
}

pub fn change(i: usize, f: impl Fn(&mut Zone) + 'static) -> Act {
    Act::Set(Rc::new(move |c| {
        if let Some(z) = c.fences.zones.get_mut(i) {
            f(z)
        }
    }))
}
pub fn remove(i: usize) -> Act {
    Act::Set(Rc::new(move |c| {
        if i < c.fences.zones.len() {
            c.fences.zones.remove(i);
        }
    }))
}
pub fn rename(ui: &mut Ui) {
    let mut r = ui.p.area().inset(18.0, 12.0);
    let mut head = r.cut_top(32.0);
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::CLOSE, "关闭", Act::Close);
    ui.text("重命名主题", head, 15.0, 600, ui.c.text);
    ui.field(r.cut_top(38.0), Field::FenceName, "收纳区主题名称", None, 14.0);
    let mut row = r.cut_bottom(34.0);
    ui.button(row.cut_right(90.0), None, "保存", Kind::Primary, Act::Submit(Field::FenceName));
    ui.button(row.cut_right(90.0), None, "取消", Kind::Quiet, Act::Close);
}
pub fn trigger(width: f32) -> Rect {
    rect(width - 168.0, 6.0, 32.0, 32.0)
}

pub fn open_target(zone: &Zone, desktop: Option<&Path>) -> Option<PathBuf> {
    if let Some(root) = zone.root() {
        let p = PathBuf::from(root);
        if p.is_dir() {
            return Some(p);
        }
    }
    for candidate in zone.folder_paths.iter().chain(&zone.entries) {
        let p = Path::new(candidate);
        if let Some(parent) = p.parent().filter(|parent| parent.is_dir()) {
            return Some(parent.to_path_buf());
        }
        if p.is_dir() {
            return Some(p.to_path_buf());
        }
    }
    desktop.filter(|d| d.is_dir()).map(Path::to_path_buf)
}

#[derive(Debug, PartialEq)]
enum Badge {
    Folder,
    File,
    Extension(String),
}

fn badge_for(path: &Path, directory: Option<bool>) -> Badge {
    if directory.unwrap_or_else(|| path.is_dir()) {
        return Badge::Folder;
    }
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_uppercase();
    if ext.is_empty() || ext.len() > 4 {
        Badge::File
    } else {
        Badge::Extension(ext)
    }
}

const LABEL_SIZE: f32 = 12.;
const LABEL_HEIGHT: f32 = 36.;

fn grid(area: Rect, icon: f32) -> (usize, usize) {
    let cols = (area.w / 124.).floor().max(1.) as usize;
    let rows = (area.h / (icon + LABEL_HEIGHT + 12.)).floor().max(1.) as usize;
    (cols, rows)
}

// Prefer a complete project suffix on line two. DirectWrite handles arbitrary
// filenames, including CJK and unbroken runs, and trims only the last line.
fn label(name: &str, width: f32, measure: impl Fn(&str) -> f32) -> std::borrow::Cow<'_, str> {
    let dated = matches!(name.as_bytes(), [b'0'..=b'9', b'0'..=b'9', b'-', b'0'..=b'9', b'0'..=b'9', b'-', ..]);
    if dated {
        if let Some((i, _)) = name.match_indices('-').nth(2) {
            let (prefix, project) = name.split_at(i + 1);
            if !project.is_empty() && measure(prefix) <= width && measure(project) <= width {
                return format!("{prefix}\n{project}").into();
            }
        }
    }
    if measure(name) > width {
        // Keep extensions intact and balance both lines around a separator.
        let mut best = None;
        let mut difference = f32::INFINITY;
        for (i, _) in name.match_indices(['-', '_', ' ']) {
            let (first, last) = name.split_at(i + 1);
            let (a, b) = (measure(first), measure(last));
            if !last.is_empty() && a.max(b) <= width && (a - b).abs() < difference {
                best = Some((first, last));
                difference = (a - b).abs();
            }
        }
        if let Some((first, last)) = best {
            return format!("{first}\n{last}").into();
        }
    }
    name.into()
}

/// Draw a crisp native wireframe Stow / Expand icon inside `r`.
pub fn draw_stow_icon(p: &smooth_compose::Painter, r: Rect, stowed: bool, col: Color, accent: Color) {
    let box_r = r.center(15.0, 14.0);
    if stowed {
        // Compact title bar strip + downward chevron indicating expand.
        let top_bar = rect(box_r.x, box_r.y + 1.0, box_r.w, 4.0);
        p.fill(top_bar, 2.0, accent.alpha(0.32));
        p.stroke(top_bar, 2.0, 1.35, col);
        let cx = box_r.cx();
        let cy = box_r.y + 9.2;
        p.line((cx - 3.6, cy - 1.4), (cx, cy + 2.2), 1.5, col);
        p.line((cx, cy + 2.2), (cx + 3.6, cy - 1.4), 1.5, col);
    } else {
        // Rounded window frame + emphasized top bar + upward chevron into top bar.
        p.stroke(box_r, 3.2, 1.3, col);
        let bar_y = box_r.y + 4.4;
        p.fill(rect(box_r.x + 1.2, box_r.y + 1.2, box_r.w - 2.4, 3.0), 1.4, accent.alpha(0.28));
        p.line((box_r.x + 0.8, bar_y), (box_r.right() - 0.8, bar_y), 1.2, col);
        let cx = box_r.cx();
        let cy = box_r.y + 9.8;
        p.line((cx - 3.2, cy + 1.2), (cx, cy - 2.0), 1.45, col);
        p.line((cx, cy - 2.0), (cx + 3.2, cy + 1.2), 1.45, col);
    }
}

pub fn sort_entries(entries: &mut [String], zone: &Zone, meta: &HashMap<String, FenceEntryMeta>, dirs: &HashMap<String, bool>) {
    let display = |p: &str| -> String {
        zone.display_names
            .get(p)
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| Path::new(p).file_name().unwrap_or_default().to_string_lossy().into_owned())
            .to_ascii_lowercase()
    };
    let is_dir = |p: &str| meta.get(p).map(|m| m.is_dir).or_else(|| dirs.get(p).copied()).unwrap_or_else(|| Path::new(p).is_dir());
    let modified = |p: &str| meta.get(p).map(|m| m.modified).unwrap_or(0);
    let ext = |p: &str| {
        if is_dir(p) {
            String::new()
        } else {
            Path::new(p).extension().and_then(|e| e.to_str()).unwrap_or("~").to_ascii_lowercase()
        }
    };
    match zone.sort {
        FenceSort::Name => entries.sort_by(|a, b| is_dir(b).cmp(&is_dir(a)).then_with(|| display(a).cmp(&display(b)))),
        FenceSort::Modified => entries.sort_by(|a, b| modified(b).cmp(&modified(a)).then_with(|| display(a).cmp(&display(b)))),
        FenceSort::Kind => entries.sort_by(|a, b| is_dir(b).cmp(&is_dir(a)).then_with(|| ext(a).cmp(&ext(b))).then_with(|| display(a).cmp(&display(b)))),
    }
}

fn collect_entries(st: &State, zone: &Zone) -> Vec<String> {
    let mut entries = match zone.root() {
        None => zone.entries.clone(),
        Some(path) => st.folders.get(path).cloned().unwrap_or_default(),
    };
    entries.retain(|p| !zone.excluded.iter().any(|q| p.eq_ignore_ascii_case(q)));
    if st.cfg.fences.dedup_desktop && zone.storage_root.is_none() {
        entries.retain(|p| !st.cfg.fences.zones.iter().any(|z| z.storage_root.as_deref() == Some(Path::new(p)) || z.desktop_link.as_deref() == Some(Path::new(p))));
    }
    for path in &zone.folder_paths {
        if !entries.iter().any(|p| p.eq_ignore_ascii_case(path)) {
            entries.push(path.clone());
        }
    }
    sort_entries(&mut entries, zone, &st.fence_meta, &st.fence_dirs);
    entries
}

pub fn draw(ui: &mut Ui, i: usize) {
    draw_with_hover(ui, i, None, 0.0, false, None);
}

/// Draw a fence zone with optional mid-flight Genie animation state and marquee offset.
/// When `draw_surface_glass` is true (used during mid-flight Genie frames or offscreen previews),
/// this function paints the curved Genie glass body itself.
pub fn draw_with_state(ui: &mut Ui, i: usize, genie: Option<GenieFrame>, marquee_offset: f32, draw_surface_glass: bool) {
    draw_with_hover(ui, i, genie, marquee_offset, draw_surface_glass, None);
}

/// Draw a fence zone with optional mid-flight Genie animation state, marquee offset, and hovered spot index.
pub fn draw_with_hover(ui: &mut Ui, i: usize, genie: Option<GenieFrame>, marquee_offset: f32, draw_surface_glass: bool, hovered_spot: Option<usize>) {
    let theme = ui.st.material();
    let (st, c) = (ui.st, crate::tactile3d::palette(theme));
    ui.c = c;
    let Some(zone) = st.cfg.fences.zones.get(i) else { return };
    let full_area = ui.p.area();

    // Mid-flight Genie animation path (0.0 < progress < 1.0)
    if let Some(frame) = genie.filter(|f| !f.settled && f.progress > 0.0 && f.progress < 1.0) {
        let cur_h = frame.height.min(full_area.h).max(STOW_HEIGHT);
        let cur_rect = rect(full_area.x, full_area.y, full_area.w, cur_h);
        if draw_surface_glass {
            ui.p.genie_glass(cur_rect, HEADER.min(cur_h), frame.radius, frame.bottom_inset_ratio, c.tint.0, c.tint.1, c.rim, c.dark);
        }
        // Header bar blends smoothly between expanded height and compact bar height.
        let hdr_h = HEADER + (STOW_HEIGHT - HEADER) * frame.bar_blend;
        let mut head = rect(full_area.x, full_area.y, full_area.w, hdr_h).inset(8.0, 0.0);
        let stow_btn = head.cut_right(32.0).center(28.0, 28.0);
        let stow_stowed = frame.bar_blend >= 0.5;
        draw_fence_button(
            ui.p,
            stow_btn,
            theme,
            FenceBtnKind::Stow { stowed: stow_stowed },
            if stow_stowed { FenceBtnState::Active } else { FenceBtnState::Normal },
            1.0,
        );
        let aux_alpha = (1.0 - frame.bar_blend * 1.6).clamp(0.0, 1.0);
        if aux_alpha > 0.05 {
            let set_btn = head.cut_right(32.0).center(28.0, 28.0);
            draw_fence_button(ui.p, set_btn, theme, FenceBtnKind::Settings, FenceBtnState::Normal, aux_alpha);
            let add_btn = head.cut_right(32.0).center(28.0, 28.0);
            draw_fence_button(ui.p, add_btn, theme, FenceBtnKind::AddFolder, FenceBtnState::Normal, aux_alpha);
            let lock_btn = head.cut_right(32.0).center(28.0, 28.0);
            draw_fence_button(
                ui.p,
                lock_btn,
                theme,
                FenceBtnKind::LockPin { locked: zone.locked },
                if zone.locked { FenceBtnState::Active } else { FenceBtnState::Normal },
                aux_alpha,
            );
            if st.cfg.converter.ring_enabled {
                let pic_btn = head.cut_right(32.0).center(28.0, 28.0);
                draw_fence_button(ui.p, pic_btn, theme, FenceBtnKind::Convert, FenceBtnState::Normal, aux_alpha);
            }
        }
        head.cut_left(6.0);
        ui.text(&zone.title, head, 14.0, 600, c.text);

        // Compressed, tapered, softly fading body drawn inside transformed inner painter.
        if frame.content_opacity > 0.02 && cur_h > hdr_h + 4.0 {
            let body_src = rect(full_area.x, full_area.y + hdr_h, full_area.w, (full_area.h - hdr_h).max(1.0));
            let clip_box = rect(
                full_area.x + full_area.w * frame.bottom_inset_ratio * 0.22,
                full_area.y + hdr_h,
                full_area.w * (1.0 - frame.bottom_inset_ratio * 0.44),
                (cur_h - hdr_h - 3.0).max(1.0),
            );
            ui.p.clip(clip_box);
            let st_ref = ui.st;
            let ctx = ui.ctx;
            let pal = ui.c;
            ui.p.inner_transformed(body_src, frame.content_scale_x, frame.content_scale_y.max(0.08), frame.content_opacity, |p| {
                let inner_area = p.area();
                let mut inner_ui = Ui::new(p, st_ref, ctx);
                inner_ui.c = pal;
                draw_body(&mut inner_ui, i, zone, inner_area, false);
            });
            ui.p.unclip();
        }
        return;
    }

    // Compact title-only minimized glass bar
    if zone.collapsed {
        let bar = rect(full_area.x, full_area.y, full_area.w, full_area.h.min(STOW_HEIGHT));
        let expand_r = rect(bar.right() - 35.0, bar.cy() - 13.5, 27.0, 27.0);
        let btn_state = if hovered_spot == Some(0) { FenceBtnState::Hovered } else { FenceBtnState::Normal };
        draw_fence_button(ui.p, expand_r, theme, FenceBtnKind::Stow { stowed: true }, btn_state, 1.0);
        let expand_spot = ui.spot(expand_r, "展开收纳区", 8.5, Act::FenceStow(i));
        expand_spot.role = Role::Toggle(true);
        expand_spot.detail = zone.title.clone();
        expand_spot.tip = Some("展开收纳区".into());

        let title_r = stowed_title_rect(bar.w, bar.h).offset(bar.x, bar.y);
        let text_w = ui.p.measure(&zone.title, 13.5, 600);
        let style = Ui::style(13.5, 600, c.text, Align::Left);
        if text_w > title_r.w + 1.0 {
            ui.p.clip(title_r);
            ui.p.text(&zone.title, rect(title_r.x - marquee_offset, title_r.y, text_w + 12.0, title_r.h), style);
            ui.p.unclip();
        } else {
            ui.p.text(&zone.title, title_r, style);
        }
        return;
    }

    // Expanded state with cohesive theme-matched tactile/glass header action buttons.
    let mut a = full_area;
    let mut head = a.cut_top(HEADER).inset(8.0, 0.0);

    let btn_state = |spot_idx: usize, active: bool| -> FenceBtnState {
        if hovered_spot == Some(spot_idx) {
            FenceBtnState::Hovered
        } else if active {
            FenceBtnState::Active
        } else {
            FenceBtnState::Normal
        }
    };

    let stow_slot = ui.out.spots.len();
    let stow_r = head.cut_right(32.0).center(28.0, 28.0);
    draw_fence_button(ui.p, stow_r, theme, FenceBtnKind::Stow { stowed: false }, btn_state(stow_slot, false), 1.0);
    let stow_spot = ui.spot(stow_r, "收纳为横条", 8.5, Act::FenceStow(i));
    stow_spot.role = Role::Toggle(false);
    stow_spot.detail = zone.title.clone();
    stow_spot.tip = Some("收纳为横条".into());

    let settings_slot = ui.out.spots.len();
    let menu_r = head.cut_right(32.0).center(28.0, 28.0);
    draw_fence_button(ui.p, menu_r, theme, FenceBtnKind::Settings, btn_state(settings_slot, false), 1.0);
    ui.spot(menu_r, "分区设置", 8.5, Act::Open(What::Project(crate::project::Panel::Settings(i)))).tip = Some("分区设置".into());

    let add_slot = ui.out.spots.len();
    let add_r = head.cut_right(32.0).center(28.0, 28.0);
    draw_fence_button(ui.p, add_r, theme, FenceBtnKind::AddFolder, btn_state(add_slot, false), 1.0);
    ui.spot(add_r, "新建子文件夹", 8.5, Act::Open(What::Project(crate::project::Panel::Child(i)))).tip = Some("新建子文件夹".into());

    let lock_slot = ui.out.spots.len();
    let lock_r = head.cut_right(32.0).center(28.0, 28.0);
    let lock_label = if zone.locked { "解锁位置" } else { "锁定位置" };
    draw_fence_button(ui.p, lock_r, theme, FenceBtnKind::LockPin { locked: zone.locked }, btn_state(lock_slot, zone.locked), 1.0);
    let lock_spot = ui.spot(lock_r, lock_label, 8.5, change(i, |z| z.locked ^= true));
    lock_spot.role = Role::Toggle(zone.locked);
    lock_spot.tip = Some(lock_label.into());

    if st.cfg.converter.ring_enabled {
        let conv_slot = ui.out.spots.len();
        head.cut_right(32.0);
        let conv_r = trigger(a.w).center(28.0, 28.0);
        draw_fence_button(ui.p, conv_r, theme, FenceBtnKind::Convert, btn_state(conv_slot, false), 1.0);
        ui.spot(conv_r, "拖入图片转换", 8.5, Act::Open(What::Convert)).tip = Some("拖入图片转换".into());
    }
    head.cut_left(6.0);
    ui.text(&zone.title, head, 14.0, 600, c.text);

    draw_body(ui, i, zone, a, true);
}

fn draw_body(ui: &mut Ui, i: usize, zone: &Zone, mut a: Rect, interactive: bool) {
    let (st, c) = (ui.st, ui.c);
    ui.p.line((a.x + 14.0, a.y), (a.right() - 14.0, a.y), 1.0, c.track);
    let entries = collect_entries(st, zone);
    let mut foot = a.cut_bottom(26.0).inset(14.0, 0.0);
    foot.cut_right(12.0);
    a = a.inset(8.0, 2.0);
    let icon = (zone.icon_size as f32).clamp(22.0, 44.0);
    let (cols, rows) = grid(a, icon);
    let rows = rows.min(entries.len().div_ceil(cols).max(1));
    let per = rows * cols;
    let pages = entries.len().div_ceil(per).max(1);
    let page = st.fence_pages.get(&i).copied().unwrap_or(0).min(pages - 1);
    if pages > 1 {
        if page + 1 < pages {
            if interactive {
                ui.icon_button(foot.cut_right(26.0), g::RIGHT, "下一页", Act::FencePage(i, true));
            } else {
                ui.p.icon(g::RIGHT, foot.cut_right(26.0), 15.0, c.dim);
            }
        } else {
            foot.cut_right(26.0);
        }
        ui.center(&format!("{}/{}", page + 1, pages), foot.cut_right(52.0), 11.0, 400, c.dim);
        if page > 0 {
            if interactive {
                ui.icon_button(foot.cut_right(26.0), g::LEFT, "上一页", Act::FencePage(i, false));
            } else {
                ui.p.icon(g::LEFT, foot.cut_right(26.0), 15.0, c.dim);
            }
        }
    }
    let location = zone.root().and_then(|s| Path::new(s).file_name()?.to_str()).unwrap_or(if zone.root().is_some() { "目录" } else { "快捷方式" });
    ui.text(&format!("{} 项  ·  {}", entries.len(), location), foot, 11., 400, c.dim);
    if !zone.locked {
        for d in [11.0, 16.0] {
            ui.p.line((a.right() + 1.0 - d, foot.bottom() - 6.0), (a.right() + 1.0, foot.bottom() - 6.0 - d), 1.1, c.dim);
        }
    }
    if entries.is_empty() {
        ui.center(if zone.root().is_some() { "拖入文件以复制到目录" } else { "拖入文件或文件夹以添加快捷方式" }, a, 12.0, 400, c.dim);
    }
    let (w, h) = (a.w / cols as f32, a.h / rows as f32);
    for (j, path) in entries.iter().skip(page * per).take(per).enumerate() {
        let cell = rect(a.x + (j % cols) as f32 * w, a.y + (j / cols) as f32 * h, w, h);
        let p = Path::new(path);
        let real = p.file_name().unwrap_or_default().to_string_lossy();
        let alias = zone.display_names.get(path).filter(|s| !s.trim().is_empty());
        let name = alias.map_or(real.as_ref(), String::as_str);
        let size = icon.min(cell.h - LABEL_HEIGHT - 8.);
        let badge = rect(cell.cx() - size / 2., cell.cy() - (size + LABEL_HEIGHT + 4.) / 2., size, size);
        ui.p.fill(badge, 8., c.track);
        match badge_for(p, st.fence_meta.get(path).map(|m| m.is_dir).or_else(|| st.fence_dirs.get(path).copied())) {
            Badge::Folder => ui.p.icon(g::FOLDER, badge, 19., c.accent),
            Badge::File => ui.p.icon(g::FILE, badge, 17., c.accent),
            Badge::Extension(ext) => ui.center(&ext, badge, if ext.len() > 3 { 9. } else { 10.5 }, 650, c.text),
        }
        let r = rect(cell.x + 4., badge.bottom() + 4., w - 8., LABEL_HEIGHT);
        let text = label(name, r.w, |s| ui.p.measure(s, LABEL_SIZE, 500));
        let mut lines = ui.p.shared().filename_lines(&text, LABEL_SIZE, 500, r.w);
        let mut row = r;
        if lines.len() > 1 {
            ui.center(&lines.remove(0), row.cut_top(LABEL_HEIGHT / 2.), LABEL_SIZE, 500, c.text);
        }
        ui.center(&lines.concat(), row.cut_top(LABEL_HEIGHT / 2.), LABEL_SIZE, 500, c.text);
        if interactive {
            let tip = if alias.is_some() { format!("{name}\n{real}") } else { name.to_string() };
            ui.spot(cell, name, 8., Act::Url(path.clone())).tip = Some(tip);
        }
    }
}

// create_new is atomic, including when source and destination refer to the same file.
fn copy_into(src: &Path, folder: &Path) -> std::io::Result<()> {
    let name = src.file_name().ok_or(std::io::ErrorKind::InvalidInput)?;
    if src.is_dir() {
        crate::migration::prepare(src.to_owned(), folder.join(name)).map_err(std::io::Error::other)?;
        Ok(())
    } else {
        crate::migration::copy_file(src, &folder.join(name))
    }
}

impl App {
    pub fn scan_folders(&mut self) {
        if !self.st.cfg.fences.enabled {
            self.st.folders.clear();
            self.st.fence_dirs.clear();
            self.st.fence_meta.clear();
            return;
        }
        self.after(Tick::Folders, 5000);
        if self.folder_scan {
            return;
        }
        let paths: std::collections::HashSet<_> = self.st.cfg.fences.zones.iter().filter_map(|z| z.root().map(str::to_owned)).collect();
        let refs: Vec<_> = self.st.cfg.fences.zones.iter().flat_map(|z| z.folder_paths.iter().chain(&z.entries)).cloned().collect();
        if paths.is_empty() && refs.is_empty() {
            self.st.folders.clear();
            self.st.fence_dirs.clear();
            self.st.fence_meta.clear();
            return;
        }
        self.folder_scan = true;
        let link = self.link.clone();
        util::thread("fence-folders", move || {
            let mut folders = std::collections::HashMap::new();
            for path in paths {
                let mut entries: Vec<_> =
                    std::fs::read_dir(&path).into_iter().flatten().flatten().filter(|e| !e.file_name().eq_ignore_ascii_case("desktop.ini")).map(|e| e.path().to_string_lossy().into_owned()).collect();
                entries.sort();
                folders.insert(path, entries);
            }
            let mut dirs = HashMap::new();
            let mut meta = HashMap::new();
            for p in refs.into_iter().chain(folders.values().flatten().cloned()) {
                let md = std::fs::metadata(&p).ok();
                let is_dir = md.as_ref().map_or_else(|| Path::new(&p).is_dir(), |m| m.is_dir());
                let modified = md.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                dirs.insert(p.clone(), is_dir);
                meta.insert(p, FenceEntryMeta { is_dir, modified });
            }
            link.send(Msg::Folders(folders, dirs, meta));
        });
    }
    pub fn fence_drop(&mut self, h: isize, files: &[String]) -> bool {
        let Some(i) = self.widgets.fence(h) else { return false };
        let Some(zone) = self.st.cfg.fences.zones.get(i) else { return true };
        if files.is_empty() {
            return true;
        }
        if let Some(path) = zone.root().map(str::to_owned) {
            let files = files.to_vec();
            let link = self.link.clone();
            util::thread("fence-copy", move || {
                let count = files.iter().filter(|p| copy_into(Path::new(p), Path::new(&path)).is_ok()).count();
                link.send(Msg::CopiedIntoFence(count, files.len() - count));
            });
        } else {
            self.set(|c| {
                let refs = &mut c.fences.zones[i].entries;
                for file in files {
                    if !refs.iter().any(|p| p.eq_ignore_ascii_case(file)) {
                        refs.push(file.clone());
                    }
                }
            });
        }
        true
    }
    pub fn add_fence(&mut self) {
        self.open(What::Project(crate::project::Panel::New(None)), None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dotted_directory_wins_over_file_extension() {
        let dir = std::env::temp_dir().join(new_zone("folder").id + ".01");
        std::fs::create_dir(&dir).unwrap();
        assert_eq!(badge_for(&dir, None), Badge::Folder);
        assert_eq!(badge_for(&dir, Some(true)), Badge::Folder);
        std::fs::remove_dir(&dir).unwrap();
        assert_eq!(badge_for(Path::new("image.jpg"), Some(false)), Badge::Extension("JPG".into()));
        assert_eq!(badge_for(Path::new("LICENSE"), Some(false)), Badge::File);
    }

    #[test]
    fn genie_animation_samples_pinch_height_opacity_and_wave_stagger() {
        let expanded = 380.0;
        let f0 = sample_genie(StowDirection::Stow, 0.0, expanded, STOW_HEIGHT, false);
        let fmid = sample_genie(StowDirection::Stow, 0.45, expanded, STOW_HEIGHT, false);
        let f1 = sample_genie(StowDirection::Stow, 1.0, expanded, STOW_HEIGHT, false);
        assert_eq!(f0.height, expanded);
        assert_eq!(f0.bottom_inset_ratio, 0.0);
        assert_eq!(f0.content_opacity, 1.0);
        assert!(!f0.settled);

        assert!(fmid.height < expanded && fmid.height > STOW_HEIGHT);
        assert!(fmid.bottom_inset_ratio >= 0.08 && fmid.bottom_inset_ratio <= 0.14, "pinch={}", fmid.bottom_inset_ratio);
        assert!(fmid.content_opacity > 0.1 && fmid.content_opacity < 0.8);
        assert!(fmid.content_scale_y > 0.15 && fmid.content_scale_y < 0.85);
        assert!(!fmid.settled);

        assert_eq!(f1.height, STOW_HEIGHT);
        assert_eq!(f1.bottom_inset_ratio, 0.0);
        assert_eq!(f1.content_opacity, 0.0);
        assert!(f1.settled);

        // Expand runs along the reverse curve cleanly back to expanded_h.
        let e0 = sample_genie(StowDirection::Expand, 0.0, expanded, STOW_HEIGHT, false);
        let emid = sample_genie(StowDirection::Expand, 0.45, expanded, STOW_HEIGHT, false);
        let e1 = sample_genie(StowDirection::Expand, 1.0, expanded, STOW_HEIGHT, false);
        assert_eq!(e0.height, STOW_HEIGHT);
        assert!(emid.height > STOW_HEIGHT && emid.height < expanded);
        assert!(emid.bottom_inset_ratio >= 0.08 && emid.bottom_inset_ratio <= 0.14);
        assert_eq!(e1.height, expanded);
        assert_eq!(e1.content_opacity, 1.0);
        assert!(e1.settled);

        // Reduced motion jumps immediately to settled target.
        let red = sample_genie(StowDirection::Stow, 0.1, expanded, STOW_HEIGHT, true);
        assert!(red.settled);
        assert_eq!(red.height, STOW_HEIGHT);

        // Wave stagger orders top-to-bottom, left-to-right at 35ms intervals.
        let rects = vec![
            (0, rect(2840.0, 808.0, 480.0, 270.0)),
            (1, rect(2840.0, 48.0, 480.0, 360.0)),
            (2, rect(40.0, 48.0, 480.0, 410.0)),
            (3, rect(40.0, 908.0, 480.0, 520.0)),
        ];
        assert_eq!(wave_stagger_order(&rects), vec![(2, 0), (1, 35), (0, 70), (3, 105)]);
    }

    #[test]
    fn marquee_overflow_progression_zero_when_fitting_and_hover_pause() {
        // Non-overflowing title always stays at 0 and inactive.
        let fit = sample_marquee(140.0, 220.0, 2.5, false, true);
        assert_eq!(fit.offset, 0.0);
        assert!(!fit.active);

        // Overflowing title pauses at start (t=0.0..1.2s), scrolls at 36 DIP/s, pauses at end, and reverses.
        let m0 = sample_marquee(400.0, 220.0, 0.0, false, true);
        assert_eq!(m0.offset, 0.0);
        assert!(m0.active);
        let m1 = sample_marquee(400.0, 220.0, 1.0, false, true);
        assert_eq!(m1.offset, 0.0);
        let m2 = sample_marquee(400.0, 220.0, 2.5, false, true);
        assert!((m2.offset - (1.3 * MARQUEE_SPEED_DIP_S)).abs() < 0.05);
        assert!(m2.offset > 40.0 && m2.offset < 180.0);

        // Hover pauses active advancement.
        let paused = sample_marquee(400.0, 220.0, 2.5, true, true);
        assert!(!paused.active);
        assert_eq!(paused.offset, m2.offset);
    }

    #[test]
    fn sort_entries_respects_name_modified_and_kind() {
        let mut z = new_zone("Sort");
        let mut list = vec!["C:\\b.zip".into(), "C:\\folder_a".into(), "C:\\a.docx".into()];
        let mut meta = HashMap::new();
        meta.insert("C:\\b.zip".into(), FenceEntryMeta { is_dir: false, modified: 300 });
        meta.insert("C:\\folder_a".into(), FenceEntryMeta { is_dir: true, modified: 100 });
        meta.insert("C:\\a.docx".into(), FenceEntryMeta { is_dir: false, modified: 200 });
        let dirs = HashMap::new();

        z.sort = FenceSort::Name;
        sort_entries(&mut list, &z, &meta, &dirs);
        assert_eq!(list, ["C:\\folder_a", "C:\\a.docx", "C:\\b.zip"]);

        z.sort = FenceSort::Modified;
        sort_entries(&mut list, &z, &meta, &dirs);
        assert_eq!(list, ["C:\\b.zip", "C:\\a.docx", "C:\\folder_a"]);

        z.sort = FenceSort::Kind;
        sort_entries(&mut list, &z, &meta, &dirs);
        assert_eq!(list, ["C:\\folder_a", "C:\\a.docx", "C:\\b.zip"]);
    }

    #[test]
    fn centered_labels_fit_two_lines_at_fractional_dpi() {
        let measure = |s: &str| s.chars().count() as f32 * 10.;
        assert_eq!(label("short", 100., measure), "short");
        assert_eq!(label("Demo_v1.2_Setup.exe", 150., measure), "Demo_v1.2_\nSetup.exe");
        assert_eq!(label("App_Build_Source.zip", 190., measure), "App_Build_\nSource.zip");
        assert_eq!(label("26-12-示例-测试项目", 100., measure), "26-12-示例-\n测试项目");
        for dpi in (96..=288).step_by(12) {
            let k = dpi as f32 / 96.;
            for (width, height, icon) in [(MIN_W, MIN_H, 44.), (480., 346., 32.), (480., 480., 32.)] {
                let area = rect(0., 0., (width * k).ceil() / k - 16., (height * k).ceil() / k - HEADER - 30.);
                let (cols, rows) = grid(area, icon);
                let h = area.h / rows as f32;
                assert!(area.w / cols as f32 >= 124.);
                assert!(h >= icon.min(h - LABEL_HEIGHT - 8.) + LABEL_HEIGHT + 8.);
            }
        }
    }

    #[test]
    fn native_labels_and_wrapped_tips_on_all_materials() -> windows::core::Result<()> {
        use smooth_core::config::{MaterialMode, MaterialTheme};
        use windows::Win32::System::WinRT::*;
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        let _queue =
            unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
        let gfx = smooth_compose::Gfx::new()?;
        let mut st = crate::render::demo(true, None, None);
        let ctx = Ctx { monitor: 1, apps: 0, w: 1200., h: 900. };
        let mut zone = new_zone("Demo");
        let path = "LongDirectory".repeat(12) + ".01";
        let alias = "26-12-示例-项目名称";
        zone.folder_paths.push(path.clone());
        zone.display_names.insert(path.clone(), alias.into());
        st.fence_dirs.insert(path.clone(), true);
        st.cfg.fences.zones = vec![zone];
        for &material in MaterialTheme::ALL {
            st.cfg.bar.material_mode = MaterialMode::Manual(material);
            for step in 0..=8 {
                let scale = 1. + step as f32 * 0.25;
                let stride = (320. * scale) as u32;
                let pixels = gfx.offscreen(stride, (160. * scale) as u32, scale, |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    draw(&mut ui, 0);
                    let stow_spot = ui.out.spots.iter().find(|s| s.label == "收纳为横条").unwrap();
                    assert_eq!(stow_spot.tip.as_deref(), Some("收纳为横条"));
                    let spot = ui.out.spots.iter().find(|s| s.label == alias).unwrap();
                    assert_eq!(spot.tip.as_deref(), Some(format!("{alias}\n{path}").as_str()));
                })?;
                // Header + inset = 46, row height = 86, label starts at y=89.
                for y in [89., 107.] {
                    let ink = ((y * scale) as u32..((y + 18.) * scale) as u32).any(|row| ((12. * scale) as u32..(156. * scale) as u32).any(|x| pixels[((row * stride + x) * 4 + 3) as usize] > 64));
                    assert!(ink, "no label ink at {y}, {scale}x, {material:?}");
                }
                let tip = What::FenceTip(format!("{alias}\n{path}"));
                let (w, h) = crate::views::size(&st, &gfx.shared, ctx, &tip);
                assert!(w <= 466. && h > 54., "tooltip {w} x {h}");
                let lines = gfx.shared.filename_lines(&path, 12.5, 400, w - 24.);
                assert!(lines.len() >= 3);
                assert_eq!(lines.concat(), path);
                gfx.offscreen((w * scale).ceil() as u32, (h * scale).ceil() as u32, scale, |p| crate::views::draw(&mut Ui::new(p, &st, ctx), &tip))?;
            }
        }
        Ok(())
    }

    #[test]
    fn dragging_never_moves_or_overwrites() {
        let root = std::env::temp_dir().join(new_zone("careydesk-copy").id);
        let dest = root.join("dest");
        std::fs::create_dir_all(&dest).unwrap();
        let src = root.join("file.txt");
        std::fs::write(&src, "original").unwrap();
        copy_into(&src, &dest).unwrap();
        assert_eq!(std::fs::read_to_string(&src).unwrap(), "original");
        std::fs::write(&src, "edited").unwrap();
        assert!(copy_into(&src, &dest).is_err());
        assert!(copy_into(&src, &root).is_err());
        assert_eq!(std::fs::read_to_string(dest.join("file.txt")).unwrap(), "original");
        assert_eq!(std::fs::read_to_string(&src).unwrap(), "edited");
        std::fs::remove_file(src).unwrap();
        std::fs::remove_file(dest.join("file.txt")).unwrap();
        std::fs::remove_dir(dest).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn accordion_stack_order_expand_switch_collapse_short_screen_sides_multimonitor_detach_and_restore() {
        let mut cfg = FencesCfg { enabled: true, ..Default::default() };
        let specs = [
            ("z-right-top", 1420.0, 90.0, 420.0, 320.0),
            ("z-left-bot", 60.0, 520.0, 400.0, 360.0),
            ("z-left-top", 56.0, 88.0, 380.0, 300.0),
            ("z-right-bot", 1410.0, 510.0, 440.0, 340.0),
        ];
        for (id, x, y, w, h) in specs {
            let mut z = new_zone(id);
            z.id = id.into();
            z.x = x;
            z.y = y;
            z.width = w;
            z.height = h;
            z.placed = true;
            cfg.zones.push(z);
        }
        // Extra zone on a secondary monitor to verify strict multi-monitor isolation.
        let mut m2 = new_zone("mon2-zone");
        m2.id = "mon2-zone".into();
        m2.x = 2000.0;
        m2.y = 120.0;
        m2.width = 410.0;
        m2.height = 310.0;
        m2.placed = true;
        cfg.zones.push(m2);

        let work_m1 = rect(0.0, 36.0, 1920.0, 960.0); // Avoids TopBar (36px) and Dock (84px)
        let work_m2 = rect(1920.0, 0.0, 1920.0, 1040.0);
        let scale = 1.0;

        // 1. Enter stack on primary monitor only; verify reading order, uniform width, left margin, zero overlap, stack_home saved.
        let slots = enter_monitor_stack(&mut cfg, "primary", &[0, 1, 2, 3], work_m1, scale);
        assert_eq!(slots.len(), 4);
        assert_eq!(slots.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["z-left-top", "z-left-bot", "z-right-top", "z-right-bot"]);
        assert!(cfg.monitor_stacks["primary"].active);
        assert_eq!(cfg.monitor_stacks["primary"].side, FenceStackSide::Left);
        for pair in slots.windows(2) {
            assert_eq!(pair[0].rect.x, pair[1].rect.x);
            assert_eq!(pair[0].rect.w, pair[1].rect.w);
            assert!(pair[0].rect.w >= STACK_MIN_W_DIP && pair[0].rect.w <= STACK_MAX_W_DIP);
            assert!((pair[1].rect.y - pair[0].rect.bottom() - STACK_GAP_DIP).abs() <= 1.0);
            assert!(pair[0].rect.bottom() <= pair[1].rect.y);
        }
        // Secondary monitor zone untouched!
        assert!(!cfg.zones[4].collapsed);
        assert!(cfg.zones[4].stack_home.is_none());
        assert_eq!(cfg.zones[4].x, 2000.0);

        // Enter stack independently on monitor 2.
        let slots_m2 = enter_monitor_stack(&mut cfg, "display2", &[4], work_m2, scale);
        assert_eq!(slots_m2.len(), 1);
        assert!(slots_m2[0].rect.x >= work_m2.x && slots_m2[0].rect.right() <= work_m2.right());

        // 2. Accordion expand first (rank 0 = idx 2), middle (rank 1 = idx 1), last (rank 3 = idx 3):
        for target_idx in [2usize, 1, 3] {
            let s = toggle_accordion_item(&mut cfg, "primary", target_idx, work_m1, scale).unwrap();
            let exp_pos = s.iter().position(|x| x.index == target_idx).unwrap();
            assert!(s[exp_pos].expanded);
            assert!(!cfg.zones[target_idx].collapsed);
            for (rank, slot) in s.iter().enumerate() {
                assert!(slot.rect.x >= work_m1.x && slot.rect.right() <= work_m1.right());
                assert!(slot.rect.y >= work_m1.y && slot.rect.bottom() <= work_m1.bottom());
                if rank != exp_pos {
                    assert!(!slot.expanded);
                    assert!(cfg.zones[slot.index].collapsed);
                }
            }
            for pair in s.windows(2) {
                assert!(pair[0].rect.bottom() < pair[1].rect.y, "overlap between {} and {}", pair[0].id, pair[1].id);
            }
        }

        // 3. Clicking the already-expanded last item (idx 3) collapses it back and pulls stack compactly together.
        let collapsed = toggle_accordion_item(&mut cfg, "primary", 3, work_m1, scale).unwrap();
        assert!(collapsed.iter().all(|s| !s.expanded));
        assert!(cfg.monitor_stacks["primary"].expanded_id.is_none());
        assert_eq!(collapsed[3].rect.bottom() - collapsed[0].rect.y, 4.0 * STOW_HEIGHT + 3.0 * STACK_GAP_DIP);

        // 4. Short-display bottom-dock safety: pushes start_y upward first, then clamps expanded height cleanly inside work area.
        let short_work = rect(0.0, 36.0, 1280.0, 420.0);
        let short_slots = toggle_accordion_item(&mut cfg, "primary", 3, short_work, scale).unwrap();
        assert!(short_slots[0].rect.y >= short_work.y + STACK_MIN_TOP_DIP - 1.0);
        assert!(short_slots[3].rect.bottom() <= short_work.bottom() - STACK_MIN_BOTTOM_DIP + 1.0);
        for pair in short_slots.windows(2) {
            assert!(pair[0].rect.bottom() <= pair[1].rect.y);
        }

        // 5. Switch dock side Left -> Right -> Left.
        let right_slots = switch_monitor_stack_side(&mut cfg, "primary", FenceStackSide::Right, work_m1, scale).unwrap();
        assert_eq!(cfg.monitor_stacks["primary"].side, FenceStackSide::Right);
        assert!((right_slots[0].rect.right() - (work_m1.right() - STACK_MARGIN_X_DIP)).abs() <= 1.0);
        // Monitor 2 stays on Left (multi-monitor isolation).
        assert_eq!(cfg.monitor_stacks["display2"].side, FenceStackSide::Left);

        // 6. Manual drag-away detaches zone 1, releases stack_home, and closes gap among remaining 3 bars.
        let after_detach = detach_zone_from_stack(&mut cfg, "primary", 1, 760.0, 260.0, work_m1, scale).unwrap();
        assert_eq!(after_detach.len(), 3);
        assert!(cfg.zones[1].stack_home.is_none());
        assert_eq!((cfg.zones[1].x, cfg.zones[1].y), (760.0, 260.0));
        assert_eq!((cfg.zones[1].width, cfg.zones[1].height), (400.0, 360.0));
        for pair in after_detach.windows(2) {
            assert!(pair[0].rect.bottom() < pair[1].rect.y);
        }

        // 7. Exit stack restores remaining primary zones back to exact original stack_home & clears stack_home.
        let restored = exit_monitor_stack(&mut cfg, "primary", &[0, 2, 3]);
        assert_eq!(restored.len(), 3);
        assert!(!cfg.monitor_stacks["primary"].active);
        for &(idx, (_, x, y, w, h)) in &[(0usize, specs[0]), (2, specs[2]), (3, specs[3])] {
            let z = &cfg.zones[idx];
            assert!(!z.collapsed);
            assert!(z.stack_home.is_none());
            assert_eq!((z.x, z.y, z.width, z.height), (x, y, w, h));
        }
        // Monitor 2 stack remained untouched throughout primary exit!
        assert!(cfg.monitor_stacks["display2"].active);
    }

    #[test]
    fn legacy_config_toml_loads_cleanly_and_new_stack_fields_roundtrip() {
        let legacy_toml = r#"
[fences]
enabled = true
[[fences.zones]]
id = "legacy-1"
title = "旧版收纳区"
x = 120.0
y = 90.0
width = 400.0
height = 300.0
collapsed = false
"#;
        let parsed = Config::parse(legacy_toml);
        assert!(parsed.fences.enabled);
        assert_eq!(parsed.fences.stack_side, FenceStackSide::Left);
        assert!(parsed.fences.monitor_stacks.is_empty());
        assert_eq!(parsed.fences.zones.len(), 1);
        assert_eq!(parsed.fences.zones[0].stack_home, None);

        let mut modern = parsed;
        modern.fences.stack_side = FenceStackSide::Right;
        modern.fences.zones[0].stack_home = Some([120, 90, 400, 300]);
        modern.fences.monitor_stacks.insert(
            "primary".into(),
            FenceMonitorStack { active: true, side: FenceStackSide::Right, expanded_id: Some("legacy-1".into()), order: vec!["legacy-1".into()] },
        );
        let path = std::env::temp_dir().join(format!("careydesk-stack-cfg-{}.toml", std::process::id()));
        modern.save(&path).unwrap();
        let reloaded = Config::load(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(reloaded.fences, modern.fences);
    }

    #[test]
    fn fence_buttons_match_three_themes_with_zero_blue_cast_on_smoked_glass_and_crisp_dpi_rendering() -> windows::core::Result<()> {
        use windows::Win32::System::WinRT::*;
        let ch = |c: Color| -> (u8, u8, u8) {
            ((c.r.clamp(0., 1.) * 255.).round() as u8, (c.g.clamp(0., 1.) * 255.).round() as u8, (c.b.clamp(0., 1.) * 255.).round() as u8)
        };
        // Strict zero blue cast on TranslucentFrost across all 3 states.
        for state in [FenceBtnState::Normal, FenceBtnState::Hovered, FenceBtnState::Active] {
            let pal = fence_btn_palette(MaterialTheme::TranslucentFrost, state);
            for (name, col) in [
                ("bg_top", pal.bg_top),
                ("bg_mid", pal.bg_mid),
                ("bg_bot", pal.bg_bot),
                ("border", pal.border),
                ("top_highlight", pal.top_highlight),
                ("shadow", pal.shadow),
                ("glyph_primary", pal.glyph_primary),
                ("glyph_accent", pal.glyph_accent),
                ("glow", pal.glow),
            ] {
                let (r, g, b) = ch(col);
                assert!(b <= r.saturating_add(4) && b <= g.saturating_add(4), "TranslucentFrost {state:?} {name} blue cast: rgb({r},{g},{b})");
            }
            let (ar, ag, ab) = ch(pal.glyph_accent);
            assert!(ar >= ag && ag >= ab, "TranslucentFrost {state:?} accent must stay warm gold/platinum: rgb({ar},{ag},{ab})");
        }
        // Distinct theme palettes for MatteObsidian, PorcelainWhite, TranslucentFrost.
        assert_ne!(fence_btn_palette(MaterialTheme::MatteObsidian, FenceBtnState::Normal).bg_mid, fence_btn_palette(MaterialTheme::PorcelainWhite, FenceBtnState::Normal).bg_mid);
        assert_ne!(fence_btn_palette(MaterialTheme::MatteObsidian, FenceBtnState::Normal).bg_mid, fence_btn_palette(MaterialTheme::TranslucentFrost, FenceBtnState::Normal).bg_mid);

        // Offscreen render all 6 icon kinds × 3 themes × 3 DPI scales (100%, 150%, 200%).
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        let _queue =
            unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
        let gfx = smooth_compose::Gfx::new()?;
        let kinds = [
            FenceBtnKind::Stow { stowed: false },
            FenceBtnKind::Stow { stowed: true },
            FenceBtnKind::Settings,
            FenceBtnKind::AddFolder,
            FenceBtnKind::LockPin { locked: false },
            FenceBtnKind::LockPin { locked: true },
            FenceBtnKind::Convert,
        ];
        for &theme in MaterialTheme::ALL {
            for scale in [1.0f32, 1.5, 2.0] {
                let w = (240.0 * scale) as u32;
                let h = (44.0 * scale) as u32;
                let px = gfx.offscreen(w, h, scale, |p| {
                    for (idx, &kind) in kinds.iter().enumerate() {
                        let r = rect(6.0 + idx as f32 * 32.0, 8.0, 28.0, 28.0);
                        let state = match idx % 3 {
                            0 => FenceBtnState::Normal,
                            1 => FenceBtnState::Hovered,
                            _ => FenceBtnState::Active,
                        };
                        draw_fence_button(p, r, theme, kind, state, 1.0);
                    }
                })?;
                let opaque = px.chunks_exact(4).filter(|c| c[3] > 80).count();
                assert!(opaque > ((w * h) as usize) / 4, "buttons rendered empty for {theme:?} @ {scale}x");
            }
        }
        Ok(())
    }
}
