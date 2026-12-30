use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use lkmini_core::config::ButtonAction;
use lkmini_core::device::DeviceModel;
use lkmini_core::ipc::GuiToDaemon;
use lkmini_core::palette::contrasting_text_rgb;
use lkmini_core::protocol::{ButtonLedKind, ButtonMap, ControlButton, LedMode};
use std::f32::consts::PI;
use std::time::Duration;

use crate::client::IpcClient;
use crate::state::{GuiState, SelectedControl};

/// Draw the interactive Novation Launchkey hardware top-panel mockup for the active model.
pub fn show_hardware_mockup(ui: &mut egui::Ui, state: &mut GuiState, client: &IpcClient) {
    let model = state.effective_device_model();
    let chassis_fill = Color32::from_rgb(24, 26, 31);
    let chassis_stroke = Stroke::new(1.5_f32, Color32::from_rgb(56, 60, 70));

    let avail = ui.available_size();
    let width = avail.x.max(660.0);
    let height = if model.has_faders() {
        if state.hud_mode {
            avail.y.clamp(370.0, 470.0)
        } else {
            avail.y.clamp(400.0, 520.0)
        }
    } else if state.hud_mode {
        avail.y.clamp(250.0, 340.0)
    } else {
        avail.y.clamp(280.0, 370.0)
    };

    let (outer_rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter_at(outer_rect);

    // Outer hardware chassis
    painter.rect(
        outer_rect,
        CornerRadius::same(12),
        chassis_fill,
        chassis_stroke,
        egui::StrokeKind::Inside,
    );

    let inner = outer_rect.shrink2(Vec2::new(14.0, 12.0));
    let button_map = state.draft_config.build_button_map_for_model(model);

    match model {
        DeviceModel::MiniMk3 => draw_mk3_chassis(ui, &painter, inner, state, client, &button_map),
        DeviceModel::Mk3Compact => {
            draw_mk3_compact_chassis(ui, &painter, inner, state, client, &button_map);
        }
        DeviceModel::Mk3Full | DeviceModel::Mk3Full88 => {
            draw_mk3_full_chassis(ui, &painter, inner, state, client, &button_map);
        }
        DeviceModel::MiniMk4 => {
            draw_mini_mk4_chassis(ui, &painter, inner, state, client, &button_map);
        }
        DeviceModel::Mk4Compact => {
            draw_mk4_compact_chassis(ui, &painter, inner, state, client, &button_map);
        }
        DeviceModel::Mk4Full => {
            draw_mk4_full_chassis(ui, &painter, inner, state, client, &button_map);
        }
    }
}

fn draw_mk3_chassis(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    inner: Rect,
    state: &mut GuiState,
    client: &IpcClient,
    button_map: &ButtonMap,
) {
    let left_w = (inner.width() * 0.13).clamp(84.0, 118.0);
    let right_w = (inner.width() * 0.15).clamp(98.0, 134.0);
    let gap = 12.0;

    let left_rect = Rect::from_min_size(inner.min, Vec2::new(left_w, inner.height()));
    let center_rect = Rect::from_min_size(
        Pos2::new(left_rect.max.x + gap, inner.min.y),
        Vec2::new(
            (inner.width() - left_w - right_w - 2.0 * gap).max(320.0),
            inner.height(),
        ),
    );
    let right_rect = Rect::from_min_size(
        Pos2::new(center_rect.max.x + gap, inner.min.y),
        Vec2::new(right_w, inner.height()),
    );

    draw_left_strip_mk3(ui, painter, left_rect, state);
    draw_center_pots_and_pads(ui, painter, center_rect, state, client, button_map, false);
    draw_right_cluster_mk3(ui, painter, right_rect, state, client, button_map);
}

fn draw_mini_mk4_chassis(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    inner: Rect,
    state: &mut GuiState,
    client: &IpcClient,
    button_map: &ButtonMap,
) {
    let left_w = (inner.width() * 0.18).clamp(116.0, 152.0);
    let right_w = (inner.width() * 0.14).clamp(92.0, 128.0);
    let gap = 10.0;

    let left_rect = Rect::from_min_size(inner.min, Vec2::new(left_w, inner.height()));
    let center_rect = Rect::from_min_size(
        Pos2::new(left_rect.max.x + gap, inner.min.y),
        Vec2::new(
            (inner.width() - left_w - right_w - 2.0 * gap).max(340.0),
            inner.height(),
        ),
    );
    let right_rect = Rect::from_min_size(
        Pos2::new(center_rect.max.x + gap, inner.min.y),
        Vec2::new(right_w, inner.height()),
    );

    // Left: OLED + Shift + Play/Rec + Oct + Pitch/Mod strips
    let oled_h = 56.0;
    let oled_rect = Rect::from_min_size(left_rect.min, Vec2::new(left_w, oled_h));
    draw_oled_widget(painter, oled_rect, state);

    let shift_y = oled_rect.max.y + 7.0;
    let half_w = (left_w - 6.0) * 0.5;
    let btn_h = 24.0;
    draw_shift_button(
        ui,
        painter,
        Rect::from_min_size(
            Pos2::new(left_rect.min.x, shift_y),
            Vec2::new(half_w, btn_h),
        ),
        state,
    );
    // Settings / Oct badge placeholder
    let oct_rect = Rect::from_min_size(
        Pos2::new(left_rect.min.x + half_w + 6.0, shift_y),
        Vec2::new(half_w, btn_h),
    );
    draw_static_badge(painter, oct_rect, "Oct -/+");

    let trans_y = shift_y + btn_h + 6.0;
    draw_control_button(
        ui,
        painter,
        Rect::from_min_size(
            Pos2::new(left_rect.min.x, trans_y),
            Vec2::new(half_w, btn_h),
        ),
        ControlButton::Play,
        "Play",
        state,
        client,
        button_map,
    );
    draw_control_button(
        ui,
        painter,
        Rect::from_min_size(
            Pos2::new(left_rect.min.x + half_w + 6.0, trans_y),
            Vec2::new(half_w, btn_h),
        ),
        ControlButton::Record,
        "Rec",
        state,
        client,
        button_map,
    );

    let strip_top = trans_y + btn_h + 10.0;
    let strip_h = (left_rect.max.y - strip_top - 14.0).max(50.0);
    draw_touch_strips(painter, left_rect.min.x, strip_top, left_w, strip_h, true);

    // Center: 8 Encoders + Pad Up/Down beside 2x8 Pads
    draw_center_pots_and_pads(ui, painter, center_rect, state, client, button_map, true);

    // Right: Enc Up/Down + Scene Launch + Func (Stop/Solo/Mute)
    let row_gap = 8.0;
    let r_btn_h = (right_rect.height() - row_gap * 2.0) / 3.0;
    let enc_row = Rect::from_min_size(right_rect.min, Vec2::new(right_w, r_btn_h));
    let rw_half = (right_w - 6.0) * 0.5;
    draw_control_button(
        ui,
        painter,
        Rect::from_min_size(enc_row.min, Vec2::new(rw_half, r_btn_h)),
        ControlButton::EncoderUp,
        "Enc ^",
        state,
        client,
        button_map,
    );
    draw_control_button(
        ui,
        painter,
        Rect::from_min_size(
            Pos2::new(enc_row.min.x + rw_half + 6.0, enc_row.min.y),
            Vec2::new(rw_half, r_btn_h),
        ),
        ControlButton::EncoderDown,
        "Enc v",
        state,
        client,
        button_map,
    );

    let scene_rect = Rect::from_min_size(
        Pos2::new(right_rect.min.x, enc_row.max.y + row_gap),
        Vec2::new(right_w, r_btn_h),
    );
    draw_control_button(
        ui,
        painter,
        scene_rect,
        ControlButton::SceneLaunch,
        "Scene >",
        state,
        client,
        button_map,
    );

    let func_rect = Rect::from_min_size(
        Pos2::new(right_rect.min.x, scene_rect.max.y + row_gap),
        Vec2::new(right_w, r_btn_h),
    );
    draw_control_button(
        ui,
        painter,
        func_rect,
        ControlButton::StopSoloMute,
        "Func",
        state,
        client,
        button_map,
    );
}

fn draw_mk4_compact_chassis(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    inner: Rect,
    state: &mut GuiState,
    client: &IpcClient,
    button_map: &ButtonMap,
) {
    draw_mk4_upper_section(ui, painter, inner, state, client, button_map);
}

fn draw_mk4_full_chassis(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    inner: Rect,
    state: &mut GuiState,
    client: &IpcClient,
    button_map: &ButtonMap,
) {
    let split_gap = 12.0;
    let upper_h = (inner.height() * 0.56).clamp(195.0, 270.0);
    let upper_rect = Rect::from_min_size(inner.min, Vec2::new(inner.width(), upper_h));
    let lower_rect = Rect::from_min_size(
        Pos2::new(inner.min.x, upper_rect.max.y + split_gap),
        Vec2::new(
            inner.width(),
            (inner.max.y - (upper_rect.max.y + split_gap)).max(115.0),
        ),
    );

    draw_mk4_upper_section(ui, painter, upper_rect, state, client, button_map);
    draw_fader_mixer_strip(ui, painter, lower_rect, state, client, button_map);
}

fn draw_mk3_compact_chassis(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    inner: Rect,
    state: &mut GuiState,
    client: &IpcClient,
    button_map: &ButtonMap,
) {
    draw_mk3_upper_section(ui, painter, inner, state, client, button_map);
}

fn draw_mk3_full_chassis(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    inner: Rect,
    state: &mut GuiState,
    client: &IpcClient,
    button_map: &ButtonMap,
) {
    let split_gap = 12.0;
    let upper_h = (inner.height() * 0.56).clamp(195.0, 270.0);
    let upper_rect = Rect::from_min_size(inner.min, Vec2::new(inner.width(), upper_h));
    let lower_rect = Rect::from_min_size(
        Pos2::new(inner.min.x, upper_rect.max.y + split_gap),
        Vec2::new(
            inner.width(),
            (inner.max.y - (upper_rect.max.y + split_gap)).max(115.0),
        ),
    );

    draw_mk3_upper_section(ui, painter, upper_rect, state, client, button_map);
    draw_fader_mixer_strip(ui, painter, lower_rect, state, client, button_map);
}

fn draw_mk3_upper_section(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    state: &mut GuiState,
    client: &IpcClient,
    button_map: &ButtonMap,
) {
    let right_rows: [(ControlButton, &str, ControlButton, &str); 6] = [
        (
            ControlButton::DeviceSelect,
            "Dev Sel",
            ControlButton::DeviceLock,
            "Dev Lck",
        ),
        (
            ControlButton::SceneLaunch,
            "Scene >",
            ControlButton::StopSoloMute,
            "Func",
        ),
        (
            ControlButton::CaptureMidi,
            "Capture",
            ControlButton::Undo,
            "Undo",
        ),
        (
            ControlButton::Quantise,
            "Quant",
            ControlButton::Metronome,
            "Metro",
        ),
        (ControlButton::Stop, "Stop", ControlButton::Loop, "Loop"),
        (ControlButton::Play, "Play", ControlButton::Record, "Rec"),
    ];
    draw_full_upper_section(ui, painter, rect, state, client, button_map, &right_rows);
}

fn draw_mk4_upper_section(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    state: &mut GuiState,
    client: &IpcClient,
    button_map: &ButtonMap,
) {
    let right_rows: [(ControlButton, &str, ControlButton, &str); 6] = [
        (
            ControlButton::EncoderUp,
            "Enc ^",
            ControlButton::EncoderDown,
            "Enc v",
        ),
        (
            ControlButton::SceneLaunch,
            "Scene >",
            ControlButton::StopSoloMute,
            "Func",
        ),
        (
            ControlButton::CaptureMidi,
            "Capture",
            ControlButton::Undo,
            "Undo",
        ),
        (
            ControlButton::Quantise,
            "Quant",
            ControlButton::Metronome,
            "Metro",
        ),
        (ControlButton::Stop, "Stop", ControlButton::Loop, "Loop"),
        (ControlButton::Play, "Play", ControlButton::Record, "Rec"),
    ];
    draw_full_upper_section(ui, painter, rect, state, client, button_map, &right_rows);
}

fn draw_full_upper_section(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    state: &mut GuiState,
    client: &IpcClient,
    button_map: &ButtonMap,
    right_rows: &[(ControlButton, &str, ControlButton, &str); 6],
) {
    let left_w = (rect.width() * 0.16).clamp(112.0, 146.0);
    let right_w = (rect.width() * 0.18).clamp(124.0, 162.0);
    let gap = 10.0;

    let left_rect = Rect::from_min_size(rect.min, Vec2::new(left_w, rect.height()));
    let center_rect = Rect::from_min_size(
        Pos2::new(left_rect.max.x + gap, rect.min.y),
        Vec2::new(
            (rect.width() - left_w - right_w - 2.0 * gap).max(320.0),
            rect.height(),
        ),
    );
    let right_rect = Rect::from_min_size(
        Pos2::new(center_rect.max.x + gap, rect.min.y),
        Vec2::new(right_w, rect.height()),
    );

    // Left: OLED/LCD + Shift + Track </> + Pitch/Mod wheels
    let oled_h = 54.0;
    let oled_rect = Rect::from_min_size(left_rect.min, Vec2::new(left_w, oled_h));
    draw_oled_widget(painter, oled_rect, state);

    let shift_y = oled_rect.max.y + 6.0;
    let half_w = (left_w - 6.0) * 0.5;
    let btn_h = 24.0;
    draw_shift_button(
        ui,
        painter,
        Rect::from_min_size(
            Pos2::new(left_rect.min.x, shift_y),
            Vec2::new(half_w, btn_h),
        ),
        state,
    );
    draw_static_badge(
        painter,
        Rect::from_min_size(
            Pos2::new(left_rect.min.x + half_w + 6.0, shift_y),
            Vec2::new(half_w, btn_h),
        ),
        "Settings",
    );

    let trk_y = shift_y + btn_h + 6.0;
    draw_control_button(
        ui,
        painter,
        Rect::from_min_size(Pos2::new(left_rect.min.x, trk_y), Vec2::new(half_w, btn_h)),
        ControlButton::TrackLeft,
        "Track <",
        state,
        client,
        button_map,
    );
    draw_control_button(
        ui,
        painter,
        Rect::from_min_size(
            Pos2::new(left_rect.min.x + half_w + 6.0, trk_y),
            Vec2::new(half_w, btn_h),
        ),
        ControlButton::TrackRight,
        "Track >",
        state,
        client,
        button_map,
    );

    let wheel_top = trk_y + btn_h + 8.0;
    let wheel_h = (left_rect.max.y - wheel_top - 12.0).max(40.0);
    draw_touch_strips(painter, left_rect.min.x, wheel_top, left_w, wheel_h, false);

    // Center: 8 Pots/Encoders + Pad ^/v on left of 2x8 Pads
    draw_center_pots_and_pads(ui, painter, center_rect, state, client, button_map, true);

    // Right: 6x2 Control Button grid
    let rw_half = (right_w - 6.0) * 0.5;
    let r_gap = 5.0;
    let r_h = (right_rect.height() - r_gap * 5.0) / 6.0;
    for (idx, (b_l, l_lbl, b_r, r_lbl)) in right_rows.iter().enumerate() {
        let y = right_rect.min.y + (idx as f32) * (r_h + r_gap);
        draw_control_button(
            ui,
            painter,
            Rect::from_min_size(Pos2::new(right_rect.min.x, y), Vec2::new(rw_half, r_h)),
            *b_l,
            l_lbl,
            state,
            client,
            button_map,
        );
        draw_control_button(
            ui,
            painter,
            Rect::from_min_size(
                Pos2::new(right_rect.min.x + rw_half + 6.0, y),
                Vec2::new(rw_half, r_h),
            ),
            *b_r,
            r_lbl,
            state,
            client,
            button_map,
        );
    }
}

fn draw_fader_mixer_strip(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    state: &mut GuiState,
    client: &IpcClient,
    button_map: &ButtonMap,
) {
    // Subtle recessed mixer tray
    painter.rect(
        rect,
        CornerRadius::same(8),
        Color32::from_rgb(19, 21, 26),
        Stroke::new(1.0_f32, Color32::from_rgb(46, 50, 60)),
        egui::StrokeKind::Inside,
    );

    let inner = rect.shrink2(Vec2::new(10.0, 8.0));
    let master_gap = 12.0;
    let col_gap = 8.0;
    let col_w = (inner.width() - col_gap * 7.0 - master_gap) / 9.0;
    let btn_h = 24.0;
    let fader_h = (inner.height() - btn_h - 6.0).max(60.0);

    for i in 0..9u8 {
        let extra = if i == 8 { master_gap - col_gap } else { 0.0 };
        let x = inner.min.x + f32::from(i) * (col_w + col_gap) + extra;
        let fader_rect = Rect::from_min_size(Pos2::new(x, inner.min.y), Vec2::new(col_w, fader_h));
        draw_single_fader(ui, painter, fader_rect, i, state, client);

        let btn_rect = Rect::from_min_size(
            Pos2::new(x, fader_rect.max.y + 6.0),
            Vec2::new(col_w, btn_h),
        );
        let (btn, default_cap) = if i < 8 {
            (
                ControlButton::FADER_BUTTONS[usize::from(i)],
                format!("Arm {}", i + 1),
            )
        } else {
            (ControlButton::FaderButtonMode, "Arm/Sel".to_string())
        };
        draw_control_button(
            ui,
            painter,
            btn_rect,
            btn,
            &default_cap,
            state,
            client,
            button_map,
        );
    }
}

fn draw_single_fader(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    cell: Rect,
    fader: u8,
    state: &mut GuiState,
    client: &IpcClient,
) {
    let resp = ui.interact(cell, ui.id().with(("hw_fader", fader)), Sense::click());
    if resp.clicked() {
        state.selected = SelectedControl::Fader(fader);
        state.close_palette_picker(client);
    }

    let selected = state.selected == SelectedControl::Fader(fader);
    if selected {
        painter.rect(
            cell.expand(2.0),
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(64, 156, 255, 24),
            Stroke::new(1.5_f32, Color32::from_rgb(90, 175, 255)),
            egui::StrokeKind::Inside,
        );
    }

    let (title, sub) = state.fader_labels(fader);
    let telemetry = state.faders[usize::from(fader)];

    painter.text(
        Pos2::new(cell.center().x, cell.min.y + 7.0),
        Align2::CENTER_CENTER,
        truncate_str(&title, 9),
        FontId::proportional(9.5),
        Color32::from_rgb(220, 224, 232),
    );

    let slot_top = cell.min.y + 18.0;
    let slot_bottom = (cell.max.y - 16.0).max(slot_top + 24.0);
    let slot_h = slot_bottom - slot_top;
    let slot_rect = Rect::from_center_size(
        Pos2::new(cell.center().x, (slot_top + slot_bottom) * 0.5),
        Vec2::new(8.0, slot_h),
    );
    painter.rect(
        slot_rect,
        CornerRadius::same(3),
        Color32::from_rgb(12, 14, 18),
        Stroke::new(1.0_f32, Color32::from_rgb(56, 60, 72)),
        egui::StrokeKind::Inside,
    );

    let uncaught = telemetry.target_value.is_some() && !telemetry.caught;
    let fill_color = if uncaught {
        Color32::from_rgb(245, 178, 48)
    } else if telemetry.hw_value.is_some() || telemetry.target_value.is_some() {
        Color32::from_rgb(64, 214, 112)
    } else {
        Color32::from_rgb(96, 104, 120)
    };

    if let Some(target) = telemetry.target_value {
        let ty = slot_bottom - target.clamp(0.0, 1.0) * slot_h;
        painter.line_segment(
            [
                Pos2::new(slot_rect.min.x - 5.0, ty),
                Pos2::new(slot_rect.max.x + 5.0, ty),
            ],
            Stroke::new(2.0_f32, Color32::from_rgb(255, 204, 64)),
        );
    }

    let hw_norm = telemetry.hw_value.map_or(0.0_f32, |v| f32::from(v) / 127.0);
    let cap_y = slot_bottom - hw_norm * slot_h;
    if telemetry.hw_value.is_some() {
        let fill_rect = Rect::from_min_max(
            Pos2::new(slot_rect.min.x + 1.5, cap_y),
            Pos2::new(slot_rect.max.x - 1.5, slot_bottom - 1.0),
        );
        painter.rect_filled(fill_rect, CornerRadius::same(2), fill_color);
    }

    // Fader cap
    let cap_rect = Rect::from_center_size(Pos2::new(cell.center().x, cap_y), Vec2::new(22.0, 9.0));
    painter.rect(
        cap_rect,
        CornerRadius::same(2),
        if fader == 8 {
            Color32::from_rgb(76, 86, 104)
        } else {
            Color32::from_rgb(56, 62, 74)
        },
        Stroke::new(1.0_f32, Color32::from_rgb(138, 146, 164)),
        egui::StrokeKind::Inside,
    );

    painter.text(
        Pos2::new(cell.center().x, cell.max.y - 6.0),
        Align2::CENTER_CENTER,
        truncate_str(&sub, 10),
        FontId::proportional(9.0),
        Color32::from_rgb(154, 162, 178),
    );

    if resp.hovered() {
        let hw_str = telemetry
            .hw_value
            .map_or_else(|| "-".to_string(), |v| v.to_string());
        let tgt_str = telemetry
            .target_value
            .map_or_else(|| "-".to_string(), |v| format!("{:.2}", v));
        resp.on_hover_text(format!(
            "{title}\n{sub}\nHW: {hw_str} | Target: {tgt_str} | Caught: {}",
            telemetry.caught
        ));
    }
}

fn draw_oled_widget(painter: &egui::Painter, rect: Rect, state: &GuiState) {
    painter.rect(
        rect,
        CornerRadius::same(5),
        Color32::from_rgb(8, 12, 16),
        Stroke::new(1.2_f32, Color32::from_rgb(66, 82, 102)),
        egui::StrokeKind::Inside,
    );
    let model = state.effective_device_model();
    let is_lcd = model.has_mk3_lcd();
    let visible_lines: &[String] = if is_lcd {
        &state.oled_lines[..2]
    } else {
        &state.oled_lines
    };
    let line_h = rect.height() / visible_lines.len() as f32;
    for (idx, line) in visible_lines.iter().enumerate() {
        let color = if idx == 0 {
            Color32::from_rgb(130, 224, 255)
        } else {
            Color32::from_rgb(232, 240, 248)
        };
        let y = rect.min.y + line_h * (idx as f32 + 0.5);
        painter.text(
            Pos2::new(rect.min.x + 6.0, y),
            Align2::LEFT_CENTER,
            truncate_str(line, 16),
            FontId::monospace(9.5),
            color,
        );
    }
    painter.text(
        Pos2::new(rect.max.x - 4.0, rect.max.y - 3.0),
        Align2::RIGHT_BOTTOM,
        if is_lcd { "2x16 LCD" } else { "OLED" },
        FontId::proportional(7.5),
        Color32::from_rgb(110, 125, 145),
    );
}

fn draw_shift_button(ui: &mut egui::Ui, painter: &egui::Painter, rect: Rect, state: &mut GuiState) {
    let shift_resp = ui.interact(rect, ui.id().with("hw_shift"), Sense::click());
    if shift_resp.clicked() {
        state.shift_inspect = !state.shift_inspect;
    }

    let shift_active = state.effective_shift();
    let shift_bg = if state.shift_held {
        Color32::from_rgb(0, 196, 255)
    } else if state.shift_inspect {
        Color32::from_rgb(235, 175, 48)
    } else {
        Color32::from_rgb(44, 48, 56)
    };
    let shift_fg = if shift_active {
        Color32::from_rgb(16, 18, 22)
    } else {
        Color32::from_rgb(210, 214, 222)
    };
    painter.rect(
        rect,
        CornerRadius::same(5),
        shift_bg,
        Stroke::new(1.0_f32, Color32::from_rgb(86, 92, 106)),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        if state.shift_held {
            "SHIFT (HW)"
        } else {
            "SHIFT"
        },
        FontId::proportional(10.5),
        shift_fg,
    );
    shift_resp.on_hover_text(
        "Click to toggle Shift-layer button view (hardware Shift also highlights live)",
    );
}

fn draw_static_badge(painter: &egui::Painter, rect: Rect, label: &str) {
    painter.rect(
        rect,
        CornerRadius::same(4),
        Color32::from_rgb(35, 38, 45),
        Stroke::new(1.0_f32, Color32::from_rgb(58, 62, 72)),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(9.5),
        Color32::from_rgb(138, 144, 158),
    );
}

fn draw_touch_strips(
    painter: &egui::Painter,
    x_start: f32,
    strip_top: f32,
    total_w: f32,
    strip_h: f32,
    is_touch_strip: bool,
) {
    let strip_w = (total_w - 14.0) * 0.5;
    for (i, label) in ["Pitch", "Mod"].iter().enumerate() {
        let x = x_start + 2.0 + (i as f32) * (strip_w + 10.0);
        let strip_rect = Rect::from_min_size(Pos2::new(x, strip_top), Vec2::new(strip_w, strip_h));
        painter.rect(
            strip_rect,
            CornerRadius::same(if is_touch_strip { 6 } else { 4 }),
            Color32::from_rgb(16, 18, 22),
            Stroke::new(1.0_f32, Color32::from_rgb(60, 64, 74)),
            egui::StrokeKind::Inside,
        );
        let marker_y = if i == 0 {
            strip_rect.center().y
        } else {
            strip_rect.max.y - 10.0
        };
        painter.line_segment(
            [
                Pos2::new(strip_rect.min.x + 5.0, marker_y),
                Pos2::new(strip_rect.max.x - 5.0, marker_y),
            ],
            Stroke::new(
                if is_touch_strip { 2.0_f32 } else { 4.0_f32 },
                Color32::from_rgb(86, 94, 110),
            ),
        );
        painter.text(
            Pos2::new(strip_rect.center().x, strip_rect.max.y + 7.0),
            Align2::CENTER_CENTER,
            *label,
            FontId::proportional(9.0),
            Color32::from_rgb(130, 136, 150),
        );
    }
}

fn draw_left_strip_mk3(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    state: &mut GuiState,
) {
    let shift_h = 30.0;
    let shift_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), shift_h));
    draw_shift_button(ui, painter, shift_rect, state);

    let oct_top = shift_rect.max.y + 8.0;
    let oct_h = 24.0;
    let half_w = (rect.width() - 6.0) * 0.5;
    for (i, label) in ["Oct -", "Oct +"].iter().enumerate() {
        let r = Rect::from_min_size(
            Pos2::new(rect.min.x + (i as f32) * (half_w + 6.0), oct_top),
            Vec2::new(half_w, oct_h),
        );
        draw_static_badge(painter, r, label);
    }

    let strip_top = oct_top + oct_h + 12.0;
    let strip_h = (rect.max.y - strip_top - 16.0).max(60.0);
    draw_touch_strips(painter, rect.min.x, strip_top, rect.width(), strip_h, true);
}

fn draw_center_pots_and_pads(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    state: &mut GuiState,
    client: &IpcClient,
    button_map: &ButtonMap,
    show_mk4_pad_nav: bool,
) {
    let nav_w = if show_mk4_pad_nav { 38.0 } else { 0.0 };
    let nav_gap = if show_mk4_pad_nav { 6.0 } else { 0.0 };
    let grid_x = rect.min.x + nav_w + nav_gap;
    let grid_w = (rect.width() - nav_w - nav_gap).max(260.0);

    let col_gap = 8.0;
    let col_w = (grid_w - col_gap * 7.0) / 8.0;

    // Top row: 8 Rotary Knobs/Encoders aligned over the 8 pad columns
    let knob_row_h = (rect.height() * 0.36).clamp(78.0, 114.0);
    for pot in 0..8u8 {
        let x = grid_x + f32::from(pot) * (col_w + col_gap);
        let cell = Rect::from_min_size(Pos2::new(x, rect.min.y), Vec2::new(col_w, knob_row_h));
        draw_rotary_knob(ui, painter, cell, pot, state, client);
    }

    // Center 2x8 RGB Pad Grid
    let pad_top = rect.min.y + knob_row_h + 8.0;
    let pad_area_h = (rect.max.y - pad_top).max(96.0);
    let row_gap = 8.0;
    let pad_h = (pad_area_h - row_gap) * 0.5;

    if show_mk4_pad_nav {
        let up_rect = Rect::from_min_size(Pos2::new(rect.min.x, pad_top), Vec2::new(nav_w, pad_h));
        let down_rect = Rect::from_min_size(
            Pos2::new(rect.min.x, pad_top + pad_h + row_gap),
            Vec2::new(nav_w, pad_h),
        );
        let mini_shift =
            state.effective_device_model() == DeviceModel::MiniMk4 && state.effective_shift();
        let (up_btn, up_lbl) = if mini_shift {
            (ControlButton::TrackLeft, "Track <")
        } else {
            (ControlButton::PadUp, "Pad ^")
        };
        let (down_btn, down_lbl) = if mini_shift {
            (ControlButton::TrackRight, "Track >")
        } else {
            (ControlButton::PadDown, "Pad v")
        };
        draw_control_button(
            ui, painter, up_rect, up_btn, up_lbl, state, client, button_map,
        );
        draw_control_button(
            ui, painter, down_rect, down_btn, down_lbl, state, client, button_map,
        );
    }

    let time = ui.input(|i| i.time);
    let mut any_animated = false;

    for row in 0..2u8 {
        for col in 0..8u8 {
            let pad = row * 8 + col;
            let x = grid_x + f32::from(col) * (col_w + col_gap);
            let y = pad_top + f32::from(row) * (pad_h + row_gap);
            let pad_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(col_w, pad_h));
            if draw_rgb_pad(ui, painter, pad_rect, pad, time, state, client) {
                any_animated = true;
            }
        }
    }

    if any_animated {
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }
}

fn draw_rotary_knob(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    cell: Rect,
    pot: u8,
    state: &mut GuiState,
    client: &IpcClient,
) {
    let resp = ui.interact(cell, ui.id().with(("hw_pot", pot)), Sense::click());
    if resp.clicked() {
        state.selected = SelectedControl::Pot(pot);
        state.close_palette_picker(client);
    }

    let selected = state.selected == SelectedControl::Pot(pot);
    if selected {
        painter.rect(
            cell.expand(2.0),
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(64, 156, 255, 24),
            Stroke::new(1.5_f32, Color32::from_rgb(90, 175, 255)),
            egui::StrokeKind::Inside,
        );
    }

    let (title, sub) = state.pot_labels(pot);
    let telemetry = state.pots[usize::from(pot)];

    painter.text(
        Pos2::new(cell.center().x, cell.min.y + 7.0),
        Align2::CENTER_CENTER,
        truncate_str(&title, 10),
        FontId::proportional(9.5),
        Color32::from_rgb(220, 224, 232),
    );

    let radius = ((cell.width().min(cell.height() - 32.0)) * 0.42).clamp(14.0, 25.0);
    let center = Pos2::new(cell.center().x, cell.min.y + 17.0 + radius);

    painter.circle_filled(center, radius - 3.0, Color32::from_rgb(38, 42, 50));
    painter.circle_stroke(
        center,
        radius - 3.0,
        Stroke::new(1.0_f32, Color32::from_rgb(76, 82, 96)),
    );

    let start_angle = 0.75 * PI;
    let sweep_total = 1.5 * PI;

    draw_arc(
        painter,
        center,
        radius + 1.5,
        start_angle,
        start_angle + sweep_total,
        Stroke::new(2.5_f32, Color32::from_rgb(52, 56, 66)),
        false,
    );

    let ring_color = if telemetry.target_value.is_some() && !telemetry.caught {
        Color32::from_rgb(245, 178, 48)
    } else if telemetry.hw_value.is_some() || telemetry.target_value.is_some() {
        Color32::from_rgb(64, 214, 112)
    } else {
        Color32::from_rgb(100, 110, 128)
    };
    let uncaught = telemetry.target_value.is_some() && !telemetry.caught;

    if let Some(hw) = telemetry.hw_value {
        let norm = f32::from(hw) / 127.0;
        let end_angle = start_angle + norm * sweep_total;
        draw_arc(
            painter,
            center,
            radius + 1.5,
            start_angle,
            end_angle,
            Stroke::new(3.0_f32, ring_color),
            uncaught,
        );
        let dir = Vec2::new(end_angle.cos(), end_angle.sin());
        painter.line_segment(
            [center + dir * 4.0, center + dir * (radius - 4.0)],
            Stroke::new(2.0_f32, Color32::from_rgb(240, 244, 250)),
        );
    } else {
        let angle = start_angle + 0.5 * sweep_total;
        let dir = Vec2::new(angle.cos(), angle.sin());
        painter.line_segment(
            [center + dir * 5.0, center + dir * (radius - 5.0)],
            Stroke::new(1.5_f32, Color32::from_rgb(110, 116, 130)),
        );
    }

    if let Some(target) = telemetry.target_value {
        let t_angle = start_angle + target.clamp(0.0, 1.0) * sweep_total;
        let dir = Vec2::new(t_angle.cos(), t_angle.sin());
        let tick_color = if uncaught {
            Color32::from_rgb(255, 204, 64)
        } else {
            Color32::from_rgb(120, 240, 160)
        };
        painter.line_segment(
            [center + dir * (radius - 1.0), center + dir * (radius + 6.0)],
            Stroke::new(2.5_f32, tick_color),
        );
    }

    painter.text(
        Pos2::new(cell.center().x, cell.max.y - 6.0),
        Align2::CENTER_CENTER,
        truncate_str(&sub, 12),
        FontId::proportional(9.0),
        Color32::from_rgb(154, 162, 178),
    );

    if resp.hovered() {
        let hw_str = telemetry
            .hw_value
            .map_or_else(|| "-".to_string(), |v| v.to_string());
        let tgt_str = telemetry
            .target_value
            .map_or_else(|| "-".to_string(), |v| format!("{:.2}", v));
        resp.on_hover_text(format!(
            "Pot {} ({title})\n{sub}\nHW: {hw_str} | Target: {tgt_str} | Caught: {}",
            pot + 1,
            telemetry.caught
        ));
    }
}

fn draw_arc(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
    stroke: Stroke,
    dashed: bool,
) {
    if (end_angle - start_angle).abs() < 1e-4 {
        return;
    }
    let steps = 24usize;
    for i in 0..steps {
        if dashed && i % 2 == 1 {
            continue;
        }
        let t0 = i as f32 / steps as f32;
        let t1 = (i + 1) as f32 / steps as f32;
        let a0 = start_angle + t0 * (end_angle - start_angle);
        let a1 = start_angle + t1 * (end_angle - start_angle);
        let p0 = center + Vec2::new(a0.cos(), a0.sin()) * radius;
        let p1 = center + Vec2::new(a1.cos(), a1.sin()) * radius;
        painter.line_segment([p0, p1], stroke);
    }
}

fn draw_rgb_pad(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    pad: u8,
    time: f64,
    state: &mut GuiState,
    client: &IpcClient,
) -> bool {
    let resp = ui.interact(rect, ui.id().with(("hw_pad", pad)), Sense::click_and_drag());

    let shift_mod = ui.input(|i| i.modifiers.shift);
    let primary_down = resp.hovered() && ui.input(|i| i.pointer.primary_pressed());
    let primary_up = ui.input(|i| i.pointer.primary_released());
    let secondary_down = resp.hovered() && ui.input(|i| i.pointer.secondary_pressed());
    let secondary_up = ui.input(|i| i.pointer.secondary_released());
    let any_pointer_down = ui.input(|i| i.pointer.any_down());

    if resp.clicked() && !shift_mod {
        state.selected = SelectedControl::Pad(pad);
        state.close_palette_picker(client);
    }

    if state.daemon_connected {
        if secondary_down || (shift_mod && primary_down) {
            state.simulated_pad_down = Some(pad);
            client.send(GuiToDaemon::SimulatePad {
                index: pad,
                pressed: true,
            });
        } else if state.simulated_pad_down == Some(pad)
            && (!any_pointer_down || secondary_up || primary_up)
        {
            state.simulated_pad_down = None;
            client.send(GuiToDaemon::SimulatePad {
                index: pad,
                pressed: false,
            });
        }
    }

    let (led_mode, _) = state.display_pad_led(pad);
    let (r, g, b) = state.display_pad_rgb(pad);

    let (animated, brightness) = match led_mode {
        LedMode::Solid => (false, 1.0_f32),
        LedMode::Flashing => {
            let phase = (time * 2.5).fract();
            (true, if phase < 0.5 { 1.0 } else { 0.25 })
        }
        LedMode::Pulsing => {
            let wave = ((time * 3.5).sin() * 0.5 + 0.5) as f32;
            (true, 0.30 + 0.70 * wave)
        }
    };

    let pressed = state.pad_pressed[usize::from(pad)];
    let fill_rgb = if r == 0 && g == 0 && b == 0 {
        if pressed {
            (72, 78, 92)
        } else {
            (40, 44, 52)
        }
    } else {
        let boost = if pressed { 1.15 } else { brightness };
        (
            (f32::from(r) * boost).min(255.0) as u8,
            (f32::from(g) * boost).min(255.0) as u8,
            (f32::from(b) * boost).min(255.0) as u8,
        )
    };
    let fill = Color32::from_rgb(fill_rgb.0, fill_rgb.1, fill_rgb.2);

    let selected = state.selected == SelectedControl::Pad(pad);
    let border = if selected {
        Stroke::new(2.5_f32, Color32::from_rgb(255, 255, 255))
    } else if pressed {
        Stroke::new(2.0_f32, Color32::from_rgb(130, 230, 255))
    } else {
        Stroke::new(1.0_f32, Color32::from_rgb(66, 72, 84))
    };

    if pressed {
        painter.rect_filled(
            rect.expand(3.0),
            CornerRadius::same(8),
            Color32::from_rgba_unmultiplied(fill_rgb.0, fill_rgb.1, fill_rgb.2, 80),
        );
    }

    painter.rect(
        rect,
        CornerRadius::same(6),
        fill,
        border,
        egui::StrokeKind::Inside,
    );

    let text_rgb = contrasting_text_rgb(fill_rgb);
    let text_color = Color32::from_rgb(text_rgb.0, text_rgb.1, text_rgb.2);
    let muted_color = Color32::from_rgba_unmultiplied(text_rgb.0, text_rgb.1, text_rgb.2, 185);

    painter.text(
        Pos2::new(rect.min.x + 4.0, rect.min.y + 3.0),
        Align2::LEFT_TOP,
        format!("{}", pad + 1),
        FontId::proportional(8.5),
        muted_color,
    );

    let (primary, secondary) = state.pad_labels(pad);
    if !primary.is_empty() {
        let y_off = if secondary.is_empty() { 2.0 } else { -5.0 };
        painter.text(
            Pos2::new(rect.center().x, rect.center().y + y_off),
            Align2::CENTER_CENTER,
            truncate_str(&primary, 10),
            FontId::proportional(10.5),
            text_color,
        );
        if !secondary.is_empty() {
            painter.text(
                Pos2::new(rect.center().x, rect.center().y + 10.0),
                Align2::CENTER_CENTER,
                truncate_str(&secondary, 11),
                FontId::proportional(8.5),
                muted_color,
            );
        }
    }

    if resp.hovered() {
        let hint = if state.daemon_connected {
            "\nLeft-click: Inspect | Right-click or Shift+Click: Test-fire"
        } else {
            "\nLeft-click: Inspect"
        };
        resp.on_hover_text(format!("Pad {} ({primary}){hint}", pad + 1));
    }

    animated
}

fn draw_right_cluster_mk3(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    state: &mut GuiState,
    client: &IpcClient,
    button_map: &ButtonMap,
) {
    let shift = state.effective_shift();
    let row_gap = 7.0;
    let btn_h = (rect.height() - row_gap * 3.0) / 4.0;
    let half_w = (rect.width() - 6.0) * 0.5;

    let r0_y = rect.min.y;
    let arp_rect = Rect::from_min_size(Pos2::new(rect.min.x, r0_y), Vec2::new(half_w, btn_h));
    let fc_rect = Rect::from_min_size(
        Pos2::new(rect.min.x + half_w + 6.0, r0_y),
        Vec2::new(half_w, btn_h),
    );
    draw_control_button(
        ui,
        painter,
        arp_rect,
        ControlButton::TrackLeft,
        if shift { "Track <" } else { "Arp / <" },
        state,
        client,
        button_map,
    );
    draw_control_button(
        ui,
        painter,
        fc_rect,
        ControlButton::TrackRight,
        if shift { "Track >" } else { "Chord / >" },
        state,
        client,
        button_map,
    );

    let r1_y = r0_y + btn_h + row_gap;
    let scene_btn = if shift {
        ControlButton::ShiftSceneUp
    } else {
        ControlButton::SceneLaunch
    };
    let scene_rect =
        Rect::from_min_size(Pos2::new(rect.min.x, r1_y), Vec2::new(rect.width(), btn_h));
    draw_control_button(
        ui,
        painter,
        scene_rect,
        scene_btn,
        if shift { "Scene Up" } else { "Scene >" },
        state,
        client,
        button_map,
    );

    let r2_y = r1_y + btn_h + row_gap;
    let ssm_btn = if shift {
        ControlButton::ShiftSceneDown
    } else {
        ControlButton::StopSoloMute
    };
    let ssm_rect = Rect::from_min_size(Pos2::new(rect.min.x, r2_y), Vec2::new(rect.width(), btn_h));
    draw_control_button(
        ui,
        painter,
        ssm_rect,
        ssm_btn,
        if shift {
            "Scene Down"
        } else {
            "Stop/Solo/Mute"
        },
        state,
        client,
        button_map,
    );

    let r3_y = r2_y + btn_h + row_gap;
    let play_rect = Rect::from_min_size(Pos2::new(rect.min.x, r3_y), Vec2::new(half_w, btn_h));
    let rec_rect = Rect::from_min_size(
        Pos2::new(rect.min.x + half_w + 6.0, r3_y),
        Vec2::new(half_w, btn_h),
    );
    draw_control_button(
        ui,
        painter,
        play_rect,
        ControlButton::Play,
        "Play",
        state,
        client,
        button_map,
    );
    let rec_btn = if shift {
        ControlButton::CaptureMidi
    } else {
        ControlButton::Record
    };
    draw_control_button(
        ui,
        painter,
        rec_rect,
        rec_btn,
        if shift { "Capture" } else { "Rec" },
        state,
        client,
        button_map,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_control_button(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    button: ControlButton,
    default_caption: &str,
    state: &mut GuiState,
    client: &IpcClient,
    button_map: &ButtonMap,
) {
    let resp = ui.interact(rect, ui.id().with(("hw_btn", button)), Sense::click());
    if resp.clicked() {
        state.selected = SelectedControl::Button(button);
        state.close_palette_picker(client);
    }

    let selected = state.selected == SelectedControl::Button(button);
    let entry = state
        .active_profile_ref()
        .and_then(|p| p.buttons.get(&button));
    let bound = entry.is_some();

    let bg = if selected {
        Color32::from_rgb(56, 92, 148)
    } else if bound {
        Color32::from_rgb(48, 53, 64)
    } else {
        Color32::from_rgb(33, 36, 43)
    };
    let border = if selected {
        Stroke::new(2.0_f32, Color32::from_rgb(130, 198, 255))
    } else {
        Stroke::new(1.0_f32, Color32::from_rgb(68, 74, 88))
    };

    painter.rect(
        rect,
        CornerRadius::same(5),
        bg,
        border,
        egui::StrokeKind::Inside,
    );

    // Show subtle LED color indicator dot for RGB/Mono buttons when bound
    let led_kind = button_map.led_kind(button);
    if let Some(btn_entry) = entry {
        let idle_color = match &btn_entry.action {
            ButtonAction::Osc { color_idle, .. } | ButtonAction::Cc { color_idle, .. } => {
                Some(*color_idle)
            }
            _ => None,
        };
        if let Some(c) = idle_color {
            let (r, g, b) = c.to_rgb();
            if (r, g, b) != (0, 0, 0) {
                let dot_color = match led_kind {
                    ButtonLedKind::Monochrome => Color32::from_rgb(220, 226, 236),
                    ButtonLedKind::Rgb | ButtonLedKind::DirectChannel => Color32::from_rgb(r, g, b),
                    ButtonLedKind::None => Color32::TRANSPARENT,
                };
                if dot_color != Color32::TRANSPARENT {
                    painter.circle_filled(
                        Pos2::new(rect.min.x + 6.0, rect.min.y + 6.0),
                        2.5,
                        dot_color,
                    );
                }
            }
        }
    }

    let label = state.button_label(button, default_caption);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        truncate_str(&label, 12),
        FontId::proportional(9.5),
        if bound || selected {
            Color32::from_rgb(236, 240, 248)
        } else {
            Color32::from_rgb(150, 156, 170)
        },
    );
    resp.on_hover_text(format!("{default_caption} ({button}) — click to inspect"));
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
