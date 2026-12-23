use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use lkmini_core::ipc::GuiToDaemon;
use lkmini_core::palette::{contrasting_text_rgb, palette_rgb};
use lkmini_core::protocol::{ControlButton, LedMode};
use std::f32::consts::PI;
use std::time::Duration;

use crate::client::IpcClient;
use crate::state::{GuiState, SelectedControl};

/// Draw the interactive Novation Launchkey Mini MK3 hardware top-panel mockup.
pub fn show_hardware_mockup(ui: &mut egui::Ui, state: &mut GuiState, client: &IpcClient) {
    let chassis_fill = Color32::from_rgb(24, 26, 31);
    let chassis_stroke = Stroke::new(1.5_f32, Color32::from_rgb(56, 60, 70));

    let avail = ui.available_size();
    let width = avail.x.max(660.0);
    let height = if state.hud_mode {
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

    draw_left_strip(ui, &painter, left_rect, state);
    draw_center_pots_and_pads(ui, &painter, center_rect, state, client);
    draw_right_cluster(ui, &painter, right_rect, state, client);
}

fn draw_left_strip(ui: &mut egui::Ui, painter: &egui::Painter, rect: Rect, state: &mut GuiState) {
    // Shift button at top of left strip (clickable to inspect Shift layer)
    let shift_h = 30.0;
    let shift_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), shift_h));
    let shift_resp = ui.interact(shift_rect, ui.id().with("hw_shift"), Sense::click());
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
        shift_rect,
        CornerRadius::same(5),
        shift_bg,
        Stroke::new(1.0_f32, Color32::from_rgb(86, 92, 106)),
        egui::StrokeKind::Inside,
    );
    painter.text(
        shift_rect.center(),
        Align2::CENTER_CENTER,
        if state.shift_held {
            "SHIFT (HW)"
        } else {
            "SHIFT"
        },
        FontId::proportional(11.0),
        shift_fg,
    );
    shift_resp.on_hover_text(
        "Click to toggle Shift-layer button view (Port 1 hardware Shift also highlights live)",
    );

    // Octave - / + indicators (Port 1 non-editable)
    let oct_top = shift_rect.max.y + 8.0;
    let oct_h = 24.0;
    let half_w = (rect.width() - 6.0) * 0.5;
    for (i, label) in ["Oct -", "Oct +"].iter().enumerate() {
        let r = Rect::from_min_size(
            Pos2::new(rect.min.x + (i as f32) * (half_w + 6.0), oct_top),
            Vec2::new(half_w, oct_h),
        );
        painter.rect(
            r,
            CornerRadius::same(4),
            Color32::from_rgb(35, 38, 45),
            Stroke::new(1.0_f32, Color32::from_rgb(58, 62, 72)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            *label,
            FontId::proportional(9.5),
            Color32::from_rgb(138, 144, 158),
        );
    }

    // Decorative Pitch & Mod touch strips (Port 1)
    let strip_top = oct_top + oct_h + 12.0;
    let strip_h = (rect.max.y - strip_top - 16.0).max(60.0);
    let strip_w = (rect.width() - 14.0) * 0.5;
    for (i, label) in ["Pitch", "Mod"].iter().enumerate() {
        let x = rect.min.x + 2.0 + (i as f32) * (strip_w + 10.0);
        let strip_rect = Rect::from_min_size(Pos2::new(x, strip_top), Vec2::new(strip_w, strip_h));
        painter.rect(
            strip_rect,
            CornerRadius::same(6),
            Color32::from_rgb(16, 18, 22),
            Stroke::new(1.0_f32, Color32::from_rgb(60, 64, 74)),
            egui::StrokeKind::Inside,
        );
        // Subtle capacitive strip center/bottom notch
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
            Stroke::new(2.0_f32, Color32::from_rgb(76, 84, 98)),
        );
        painter.text(
            Pos2::new(strip_rect.center().x, strip_rect.max.y + 8.0),
            Align2::CENTER_CENTER,
            *label,
            FontId::proportional(9.5),
            Color32::from_rgb(130, 136, 150),
        );
    }
}

fn draw_center_pots_and_pads(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    state: &mut GuiState,
    client: &IpcClient,
) {
    let col_gap = 8.0;
    let col_w = (rect.width() - col_gap * 7.0) / 8.0;

    // Top row: 8 Rotary Knobs aligned over the 8 pad columns
    let knob_row_h = (rect.height() * 0.36).clamp(86.0, 118.0);
    for pot in 0..8u8 {
        let x = rect.min.x + f32::from(pot) * (col_w + col_gap);
        let cell = Rect::from_min_size(Pos2::new(x, rect.min.y), Vec2::new(col_w, knob_row_h));
        draw_rotary_knob(ui, painter, cell, pot, state, client);
    }

    // Center 2x8 RGB Pad Grid
    let pad_top = rect.min.y + knob_row_h + 10.0;
    let pad_area_h = (rect.max.y - pad_top).max(110.0);
    let row_gap = 8.0;
    let pad_h = (pad_area_h - row_gap) * 0.5;

    let time = ui.input(|i| i.time);
    let mut any_animated = false;

    for row in 0..2u8 {
        for col in 0..8u8 {
            let pad = row * 8 + col;
            let x = rect.min.x + f32::from(col) * (col_w + col_gap);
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

    // Short label above dial
    painter.text(
        Pos2::new(cell.center().x, cell.min.y + 7.0),
        Align2::CENTER_CENTER,
        truncate_str(&title, 10),
        FontId::proportional(10.0),
        Color32::from_rgb(220, 224, 232),
    );

    let radius = ((cell.width().min(cell.height() - 34.0)) * 0.42).clamp(16.0, 26.0);
    let center = Pos2::new(cell.center().x, cell.min.y + 18.0 + radius);

    // Knob body
    painter.circle_filled(center, radius - 3.0, Color32::from_rgb(38, 42, 50));
    painter.circle_stroke(
        center,
        radius - 3.0,
        Stroke::new(1.0_f32, Color32::from_rgb(76, 82, 96)),
    );

    // Sweep angle: -225 deg (7:30 o'clock) to +45 deg (4:30 o'clock) in screen coordinates (+y down)
    let start_angle = 0.75 * PI; // 135 deg (bottom-left)
    let sweep_total = 1.5 * PI; // 270 deg clockwise

    // Background track arc
    draw_arc(
        painter,
        center,
        radius + 1.5,
        start_angle,
        start_angle + sweep_total,
        Stroke::new(2.5_f32, Color32::from_rgb(52, 56, 66)),
        false,
    );

    // Status ring color: green when caught, amber dashed when uncaught in Pickup/Scale
    let ring_color = if telemetry.target_value.is_some() && !telemetry.caught {
        Color32::from_rgb(245, 178, 48)
    } else if telemetry.hw_value.is_some() || telemetry.target_value.is_some() {
        Color32::from_rgb(64, 214, 112)
    } else {
        Color32::from_rgb(100, 110, 128)
    };
    let uncaught = telemetry.target_value.is_some() && !telemetry.caught;

    // Physical hardware arc + pointer line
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
        // Default neutral indicator dot
        let angle = start_angle + 0.5 * sweep_total;
        let dir = Vec2::new(angle.cos(), angle.sin());
        painter.line_segment(
            [center + dir * 5.0, center + dir * (radius - 5.0)],
            Stroke::new(1.5_f32, Color32::from_rgb(110, 116, 130)),
        );
    }

    // Target value tick marker on outer perimeter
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

    // Mapped CC/OSC summary below dial
    painter.text(
        Pos2::new(cell.center().x, cell.max.y - 7.0),
        Align2::CENTER_CENTER,
        truncate_str(&sub, 12),
        FontId::proportional(9.5),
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

    let (led_mode, color_idx) = state.display_pad_led(pad);
    let (r, g, b) = palette_rgb(color_idx);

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
    let fill_rgb = if color_idx == 0 {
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

    // Pad index corner badge (1..16)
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
            FontId::proportional(11.0),
            text_color,
        );
        if !secondary.is_empty() {
            painter.text(
                Pos2::new(rect.center().x, rect.center().y + 11.0),
                Align2::CENTER_CENTER,
                truncate_str(&secondary, 11),
                FontId::proportional(9.0),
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

fn draw_right_cluster(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    state: &mut GuiState,
    client: &IpcClient,
) {
    let shift = state.effective_shift();
    let row_gap = 7.0;
    let btn_h = (rect.height() - row_gap * 3.0) / 4.0;
    let half_w = (rect.width() - 6.0) * 0.5;

    // Row 0: Arp (Shift: Track <) | Fixed Chord (Shift: Track >)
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
    );
    draw_control_button(
        ui,
        painter,
        fc_rect,
        ControlButton::TrackRight,
        if shift { "Track >" } else { "Chord / >" },
        state,
        client,
    );

    // Row 1: Scene Launch (> / Shift: Up)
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
    );

    // Row 2: Stop/Solo/Mute (Shift: Down)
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
    );

    // Row 3: Play | Record (Shift: Capture MIDI)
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
    );
}

fn draw_control_button(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    button: ControlButton,
    default_caption: &str,
    state: &mut GuiState,
    client: &IpcClient,
) {
    let resp = ui.interact(rect, ui.id().with(("hw_btn", button)), Sense::click());
    if resp.clicked() {
        state.selected = SelectedControl::Button(button);
        state.close_palette_picker(client);
    }

    let selected = state.selected == SelectedControl::Button(button);
    let bound = state
        .active_profile_ref()
        .is_some_and(|p| p.buttons.contains_key(&button));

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

    let label = state.button_label(button, default_caption);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        truncate_str(&label, 14),
        FontId::proportional(10.0),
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
