use eframe::egui::{self, Color32, CornerRadius, Sense, Stroke, Vec2};
use lkmini_core::config::{
    ButtonAction, ButtonEntry, Color, FaderEntry, OscArgValue, PadAction, PadEntry, PotAction,
    PotEntry, TakeoverMode, TriggerMode, VelocityMode,
};
use lkmini_core::device::{DeviceModel, DeviceModelSetting};
use lkmini_core::palette::palette_rgb;
use lkmini_core::presets::{presets_for, OscPresetGroup, OscPresetKind};
use lkmini_core::protocol::{
    midi_note_name, ButtonLedKind, ControlButton, LedMode, LedTarget, PadLayout, MAX_CHORD_NOTES,
};

use crate::client::IpcClient;
use crate::state::{GuiState, PalettePickerSlot, SelectedControl};

/// Render the right-hand Control Inspector panel for the currently selected Pad, Pot, Fader, or Button.
pub fn show_inspector(ui: &mut egui::Ui, state: &mut GuiState, client: &IpcClient) {
    egui::ScrollArea::vertical().show(ui, |ui| match state.selected {
        SelectedControl::Pad(pad) => show_pad_inspector(ui, pad, state, client),
        SelectedControl::Pot(pot) => show_pot_inspector(ui, pot, state),
        SelectedControl::Fader(fader) => show_fader_inspector(ui, fader, state),
        SelectedControl::Button(btn) => show_button_inspector(ui, btn, state, client),
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PadActionKind {
    Unassigned,
    Note,
    Chord,
    Cc,
    Osc,
    BankSelect,
    NextBank,
    PrevBank,
    ProfileSelect,
}

impl PadActionKind {
    const ALL: [Self; 9] = [
        Self::Unassigned,
        Self::Note,
        Self::Chord,
        Self::Cc,
        Self::Osc,
        Self::BankSelect,
        Self::NextBank,
        Self::PrevBank,
        Self::ProfileSelect,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Unassigned => "Unassigned",
            Self::Note => "MIDI Note",
            Self::Chord => "MIDI Chord",
            Self::Cc => "MIDI CC",
            Self::Osc => "OSC Message",
            Self::BankSelect => "Bank Select",
            Self::NextBank => "Next Bank",
            Self::PrevBank => "Previous Bank",
            Self::ProfileSelect => "Profile Select",
        }
    }

    fn from_action(action: Option<&PadAction>) -> Self {
        match action {
            None => Self::Unassigned,
            Some(PadAction::Note { .. }) => Self::Note,
            Some(PadAction::Chord { .. }) => Self::Chord,
            Some(PadAction::Cc { .. }) => Self::Cc,
            Some(PadAction::Osc { .. }) => Self::Osc,
            Some(PadAction::BankSelect { .. }) => Self::BankSelect,
            Some(PadAction::NextBank { .. }) => Self::NextBank,
            Some(PadAction::PrevBank { .. }) => Self::PrevBank,
            Some(PadAction::ProfileSelect { .. }) => Self::ProfileSelect,
        }
    }
}

fn show_pad_inspector(ui: &mut egui::Ui, pad: u8, state: &mut GuiState, client: &IpcClient) {
    ui.heading(format!("Pad {} (Bank: {})", pad + 1, state.active_bank));
    ui.separator();

    let bank_names: Vec<String> = state
        .active_profile_ref()
        .map(|p| p.banks.iter().map(|b| b.name.clone()).collect())
        .unwrap_or_default();
    let profile_names: Vec<String> = state.draft_config.profiles.keys().cloned().collect();

    let current_entry = state
        .active_profile_ref()
        .and_then(|p| p.banks.iter().find(|b| b.name == state.active_bank))
        .and_then(|b| b.pads.iter().find(|e| e.pad == pad))
        .cloned();

    let current_kind = PadActionKind::from_action(current_entry.as_ref().map(|e| &e.action));
    let mut selected_kind = current_kind;

    egui::ComboBox::from_label("Action Type")
        .selected_text(selected_kind.label())
        .show_ui(ui, |ui| {
            for kind in PadActionKind::ALL {
                ui.selectable_value(&mut selected_kind, kind, kind.label());
            }
        });

    if selected_kind != current_kind {
        let prev_label = current_entry.as_ref().and_then(|e| e.label.clone());
        let (prev_idle, prev_active) = current_entry
            .as_ref()
            .map_or((Color::Palette(45), Color::Palette(21)), |e| {
                e.action.colors()
            });
        let default_bank = bank_names
            .first()
            .cloned()
            .unwrap_or_else(|| state.active_bank.clone());
        let default_profile = profile_names
            .first()
            .cloned()
            .unwrap_or_else(|| state.active_profile.clone());

        let new_entry = match selected_kind {
            PadActionKind::Unassigned => None,
            PadActionKind::Note => Some(PadEntry {
                pad,
                label: prev_label,
                action: PadAction::Note {
                    channel: 1,
                    note: 36 + pad,
                    velocity_mode: VelocityMode::Passthrough,
                    fixed_velocity: 100,
                    color_idle: prev_idle,
                    color_active: prev_active,
                },
            }),
            PadActionKind::Chord => Some(PadEntry {
                pad,
                label: prev_label,
                action: PadAction::Chord {
                    channel: 1,
                    notes: vec![60, 64, 67],
                    velocity_mode: VelocityMode::Passthrough,
                    fixed_velocity: 100,
                    color_idle: prev_idle,
                    color_active: prev_active,
                },
            }),
            PadActionKind::Cc => Some(PadEntry {
                pad,
                label: prev_label,
                action: PadAction::Cc {
                    channel: 1,
                    cc: 64,
                    mode: TriggerMode::Momentary,
                    on_value: 127,
                    off_value: 0,
                    color_idle: prev_idle,
                    color_active: prev_active,
                    led_mode_active: LedMode::Solid,
                },
            }),
            PadActionKind::Osc => Some(PadEntry {
                pad,
                label: prev_label,
                action: PadAction::Osc {
                    address: "/play".to_string(),
                    args: vec![OscArgValue::Float(1.0)],
                    off_args: None,
                    mode: TriggerMode::Momentary,
                    feedback_address: Some("/play".to_string()),
                    color_idle: prev_idle,
                    color_active: prev_active,
                    led_mode_active: LedMode::Solid,
                },
            }),
            PadActionKind::BankSelect => Some(PadEntry {
                pad,
                label: prev_label,
                action: PadAction::BankSelect {
                    target_bank: default_bank,
                    color_idle: prev_idle,
                    color_active: prev_active,
                },
            }),
            PadActionKind::NextBank => Some(PadEntry {
                pad,
                label: prev_label,
                action: PadAction::NextBank {
                    color_idle: prev_idle,
                    color_active: prev_active,
                },
            }),
            PadActionKind::PrevBank => Some(PadEntry {
                pad,
                label: prev_label,
                action: PadAction::PrevBank {
                    color_idle: prev_idle,
                    color_active: prev_active,
                },
            }),
            PadActionKind::ProfileSelect => Some(PadEntry {
                pad,
                label: prev_label,
                action: PadAction::ProfileSelect {
                    target_profile: default_profile,
                    color_idle: prev_idle,
                    color_active: prev_active,
                },
            }),
        };

        set_pad_entry(state, pad, new_entry);
        return;
    }

    let Some(mut entry) = current_entry else {
        ui.label("Select an action type above to assign this pad.");
        return;
    };

    let mut changed = false;

    // Optional label
    ui.horizontal(|ui| {
        ui.label("Label:");
        let mut lbl = entry.label.clone().unwrap_or_default();
        if ui.text_edit_singleline(&mut lbl).changed() {
            entry.label = if lbl.trim().is_empty() {
                None
            } else {
                Some(lbl)
            };
            changed = true;
        }
    });

    ui.add_space(4.0);

    let mut active_led_mode_for_preview = LedMode::Solid;

    match &mut entry.action {
        PadAction::Note {
            channel,
            note,
            velocity_mode,
            fixed_velocity,
            ..
        } => {
            changed |= edit_channel(ui, channel);
            let note_text = format!("({})", midi_note_name(*note));
            ui.horizontal(|ui| {
                ui.label("Note:");
                changed |= ui
                    .add(egui::Slider::new(note, 0..=127).text(note_text))
                    .changed();
            });
            changed |= edit_velocity_mode(ui, velocity_mode, fixed_velocity);
        }
        PadAction::Chord {
            channel,
            notes,
            velocity_mode,
            fixed_velocity,
            ..
        } => {
            changed |= edit_channel(ui, channel);
            changed |= edit_velocity_mode(ui, velocity_mode, fixed_velocity);
            ui.add_space(4.0);
            let notes_len = notes.len();
            ui.label(format!("Chord Notes ({notes_len}/{MAX_CHORD_NOTES}):"));
            let mut remove_idx = None;
            for (idx, n) in notes.iter_mut().enumerate() {
                let prefix = format!("{} ", midi_note_name(*n));
                ui.horizontal(|ui| {
                    changed |= ui
                        .add(egui::DragValue::new(n).range(0..=127).prefix(prefix))
                        .changed();
                    if notes_len > 1 && ui.small_button("×").clicked() {
                        remove_idx = Some(idx);
                    }
                });
            }
            if let Some(idx) = remove_idx {
                notes.remove(idx);
                changed = true;
            }
            if notes.len() < MAX_CHORD_NOTES && ui.button("+ Add Note").clicked() {
                let next = notes
                    .last()
                    .copied()
                    .unwrap_or(60)
                    .saturating_add(4)
                    .min(127);
                notes.push(next);
                changed = true;
            }
        }
        PadAction::Cc {
            channel,
            cc,
            mode,
            on_value,
            off_value,
            led_mode_active,
            ..
        } => {
            changed |= edit_channel(ui, channel);
            ui.horizontal(|ui| {
                ui.label("CC:");
                changed |= ui.add(egui::DragValue::new(cc).range(0..=127)).changed();
            });
            changed |= edit_trigger_mode(ui, mode);
            ui.horizontal(|ui| {
                ui.label("On:");
                changed |= ui
                    .add(egui::DragValue::new(on_value).range(0..=127))
                    .changed();
                ui.label("Off:");
                changed |= ui
                    .add(egui::DragValue::new(off_value).range(0..=127))
                    .changed();
            });
            changed |= edit_led_mode(ui, "Active LED Mode", led_mode_active);
            active_led_mode_for_preview = *led_mode_active;
        }
        PadAction::Osc {
            address,
            args,
            off_args,
            mode,
            feedback_address,
            led_mode_active,
            ..
        } => {
            changed |= show_osc_preset_picker(
                ui,
                OscPresetKind::PadOrButton,
                address,
                args,
                off_args,
                mode,
                feedback_address,
            );
            ui.horizontal(|ui| {
                ui.label("Address:");
                changed |= ui.text_edit_singleline(address).changed();
            });
            changed |= edit_trigger_mode(ui, mode);
            changed |= edit_osc_args_list(ui, "Args (Press / On)", args);
            changed |= edit_optional_osc_off_args(ui, "pad_off_args", off_args);
            changed |= edit_optional_osc_feedback(ui, feedback_address);
            changed |= edit_led_mode(ui, "Active LED Mode", led_mode_active);
            active_led_mode_for_preview = *led_mode_active;
        }
        PadAction::BankSelect { target_bank, .. } => {
            egui::ComboBox::from_label("Target Bank")
                .selected_text(target_bank.as_str())
                .show_ui(ui, |ui| {
                    for b in &bank_names {
                        if ui.selectable_value(target_bank, b.clone(), b).changed() {
                            changed = true;
                        }
                    }
                });
        }
        PadAction::ProfileSelect { target_profile, .. } => {
            egui::ComboBox::from_label("Target Profile")
                .selected_text(target_profile.as_str())
                .show_ui(ui, |ui| {
                    for p in &profile_names {
                        if ui.selectable_value(target_profile, p.clone(), p).changed() {
                            changed = true;
                        }
                    }
                });
        }
        PadAction::NextBank { .. } | PadAction::PrevBank { .. } => {}
    }

    ui.separator();
    ui.label("LED Color (128-color palette or 24-bit #RRGGBB):");
    let (idle_color, active_color) = entry.action.colors_mut();
    let target = LedTarget::Pad(pad);

    if edit_palette_color_row(
        ui,
        "Idle Color",
        idle_color,
        PalettePickerSlot::PadIdle,
        target,
        LedMode::Solid,
        state,
        client,
    ) {
        changed = true;
    }

    if edit_palette_color_row(
        ui,
        "Active Color",
        active_color,
        PalettePickerSlot::PadActive,
        target,
        active_led_mode_for_preview,
        state,
        client,
    ) {
        changed = true;
    }

    if changed {
        set_pad_entry(state, pad, Some(entry));
    }
}

fn set_pad_entry(state: &mut GuiState, pad: u8, new_entry: Option<PadEntry>) {
    let bank_name = state.active_bank.clone();
    if let Some(profile) = state.active_profile_mut() {
        if let Some(bank) = profile.banks.iter_mut().find(|b| b.name == bank_name) {
            bank.pads.retain(|e| e.pad != pad);
            if let Some(entry) = new_entry {
                bank.pads.push(entry);
                bank.pads.sort_by_key(|e| e.pad);
            }
        }
    }
    if !state.daemon_connected {
        state.refresh_offline_leds();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PotScope {
    PotModeOnly,
    PotModeAndBank,
    BankOnly,
    Global,
}

impl PotScope {
    const ALL: [Self; 4] = [
        Self::PotModeOnly,
        Self::PotModeAndBank,
        Self::BankOnly,
        Self::Global,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::PotModeOnly => "Active Pot Mode (all banks)",
            Self::PotModeAndBank => "Active Pot Mode + Active Bank",
            Self::BankOnly => "Active Bank (all pot modes)",
            Self::Global => "Global Fallback",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PotTargetKind {
    Unassigned,
    MidiCc,
    Osc,
}

fn show_pot_inspector(ui: &mut egui::Ui, pot: u8, state: &mut GuiState) {
    let model = state.effective_device_model();
    let noun = if model.is_mk4() { "Encoder" } else { "Pot" };
    ui.heading(format!(
        "{noun} {} ({} / {})",
        pot + 1,
        state.active_pot_mode.display_label_for(model),
        state.active_bank
    ));
    if model.is_mk4() && state.active_pot_mode.is_mk4_relative() {
        ui.label(
            egui::RichText::new(
                "MK4 Transport mode uses relative offset-binary encoders (CC 85..=92).",
            )
            .small()
            .weak(),
        );
    }
    ui.separator();

    let resolved_idx = state
        .active_profile_ref()
        .and_then(|p| p.resolve_pot_bank(state.active_pot_mode, &state.active_bank));

    // Determine current scope & takeover override for the resolved pot bank
    let (mut scope, mut takeover_override) = if let Some(idx) = resolved_idx {
        let pb = &state.active_profile_ref().unwrap().pot_banks[idx];
        let sc = match (pb.pot_mode, &pb.pad_bank) {
            (Some(_), Some(_)) => PotScope::PotModeAndBank,
            (Some(_), None) => PotScope::PotModeOnly,
            (None, Some(_)) => PotScope::BankOnly,
            (None, None) => PotScope::Global,
        };
        (sc, pb.takeover)
    } else {
        (PotScope::PotModeOnly, None)
    };

    let prev_scope = scope;
    egui::ComboBox::from_label("Bank Scope")
        .selected_text(scope.label())
        .show_ui(ui, |ui| {
            for s in PotScope::ALL {
                ui.selectable_value(&mut scope, s, s.label());
            }
        });
    if scope != prev_scope {
        let pm = match scope {
            PotScope::PotModeOnly | PotScope::PotModeAndBank => Some(state.active_pot_mode),
            PotScope::BankOnly | PotScope::Global => None,
        };
        let pb_name = match scope {
            PotScope::PotModeAndBank | PotScope::BankOnly => Some(state.active_bank.clone()),
            PotScope::PotModeOnly | PotScope::Global => None,
        };
        // Non-destructively create or select the exact scope slot (seeding from resolved bank if narrowing).
        let _ = state.ensure_pot_bank_exact(pm, pb_name, resolved_idx);
        return;
    }

    // Soft-takeover mode override for this pot bank
    let prev_to = takeover_override;
    egui::ComboBox::from_label("Soft Takeover")
        .selected_text(match takeover_override {
            None => format!(
                "Global ({})",
                state.draft_config.takeover.mode.display_label()
            ),
            Some(m) => m.display_label().to_string(),
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(
                &mut takeover_override,
                None,
                format!(
                    "Global ({})",
                    state.draft_config.takeover.mode.display_label()
                ),
            );
            for m in TakeoverMode::ALL {
                ui.selectable_value(&mut takeover_override, Some(m), m.display_label());
            }
        });
    if takeover_override != prev_to {
        let idx = ensure_pot_bank(state, scope);
        if let Some(profile) = state.active_profile_mut() {
            profile.pot_banks[idx].takeover = takeover_override;
        }
    }

    ui.separator();

    let current_entry = resolved_idx.and_then(|idx| {
        state
            .active_profile_ref()
            .and_then(|p| p.pot_banks.get(idx))
            .and_then(|pb| pb.pots.iter().find(|e| e.pot == pot))
            .cloned()
    });

    let current_kind = match current_entry.as_ref().map(|e| &e.action) {
        None => PotTargetKind::Unassigned,
        Some(PotAction::Cc { .. }) => PotTargetKind::MidiCc,
        Some(PotAction::Osc { .. }) => PotTargetKind::Osc,
    };
    let mut selected_kind = current_kind;

    egui::ComboBox::from_label("Target Type")
        .selected_text(match selected_kind {
            PotTargetKind::Unassigned => "Unassigned",
            PotTargetKind::MidiCc => "MIDI CC",
            PotTargetKind::Osc => "OSC Parameter",
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut selected_kind, PotTargetKind::Unassigned, "Unassigned");
            ui.selectable_value(&mut selected_kind, PotTargetKind::MidiCc, "MIDI CC");
            ui.selectable_value(&mut selected_kind, PotTargetKind::Osc, "OSC Parameter");
        });

    if selected_kind != current_kind {
        let prev_label = current_entry.as_ref().and_then(|e| e.label.clone());
        let idx = ensure_pot_bank(state, scope);
        let new_entry = match selected_kind {
            PotTargetKind::Unassigned => None,
            PotTargetKind::MidiCc => Some(PotEntry {
                pot,
                label: prev_label,
                action: PotAction::Cc {
                    channel: 1,
                    cc: 21 + pot,
                    min: 0,
                    max: 127,
                },
            }),
            PotTargetKind::Osc => Some(PotEntry {
                pot,
                label: prev_label,
                action: PotAction::Osc {
                    address: format!("/track/{}/volume", pot + 1),
                    min: 0.0,
                    max: 1.0,
                    feedback_address: Some(format!("/track/{}/volume", pot + 1)),
                },
            }),
        };
        set_pot_entry(state, idx, pot, new_entry);
        return;
    }

    let (Some(pb_idx), Some(mut entry)) = (resolved_idx, current_entry) else {
        ui.label("Select MIDI CC or OSC Parameter to assign this pot.");
        return;
    };

    let changed = edit_continuous_entry(ui, &mut entry.label, &mut entry.action);

    if changed {
        set_pot_entry(state, pb_idx, pot, Some(entry));
    }
}

fn show_fader_inspector(ui: &mut egui::Ui, fader: u8, state: &mut GuiState) {
    let title = if fader == 8 {
        "Master Fader (9)".to_string()
    } else {
        format!("Fader {}", fader + 1)
    };
    ui.heading(format!(
        "{title} ({} / {})",
        state
            .active_fader_mode
            .display_label_for(state.effective_device_model()),
        state.active_bank
    ));
    ui.separator();

    let resolved_idx = state
        .active_profile_ref()
        .and_then(|p| p.resolve_fader_bank(state.active_fader_mode, &state.active_bank));

    let (mut scope, mut takeover_override) = if let Some(idx) = resolved_idx {
        let fb = &state.active_profile_ref().unwrap().fader_banks[idx];
        let sc = match (fb.fader_mode, &fb.pad_bank) {
            (Some(_), Some(_)) => PotScope::PotModeAndBank,
            (Some(_), None) => PotScope::PotModeOnly,
            (None, Some(_)) => PotScope::BankOnly,
            (None, None) => PotScope::Global,
        };
        (sc, fb.takeover)
    } else {
        (PotScope::PotModeOnly, None)
    };

    let prev_scope = scope;
    egui::ComboBox::from_label("Bank Scope")
        .selected_text(match scope {
            PotScope::PotModeOnly => "Active Fader Mode (all banks)",
            PotScope::PotModeAndBank => "Active Fader Mode + Active Bank",
            PotScope::BankOnly => "Active Bank (all fader modes)",
            PotScope::Global => "Global Fallback",
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(
                &mut scope,
                PotScope::PotModeOnly,
                "Active Fader Mode (all banks)",
            );
            ui.selectable_value(
                &mut scope,
                PotScope::PotModeAndBank,
                "Active Fader Mode + Active Bank",
            );
            ui.selectable_value(
                &mut scope,
                PotScope::BankOnly,
                "Active Bank (all fader modes)",
            );
            ui.selectable_value(&mut scope, PotScope::Global, "Global Fallback");
        });
    if scope != prev_scope {
        let fm = match scope {
            PotScope::PotModeOnly | PotScope::PotModeAndBank => Some(state.active_fader_mode),
            PotScope::BankOnly | PotScope::Global => None,
        };
        let pb_name = match scope {
            PotScope::PotModeAndBank | PotScope::BankOnly => Some(state.active_bank.clone()),
            PotScope::PotModeOnly | PotScope::Global => None,
        };
        let _ = state.ensure_fader_bank_exact(fm, pb_name, resolved_idx);
        return;
    }

    let prev_to = takeover_override;
    egui::ComboBox::from_label("Soft Takeover")
        .selected_text(match takeover_override {
            None => format!(
                "Global ({})",
                state.draft_config.takeover.mode.display_label()
            ),
            Some(m) => m.display_label().to_string(),
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(
                &mut takeover_override,
                None,
                format!(
                    "Global ({})",
                    state.draft_config.takeover.mode.display_label()
                ),
            );
            for m in TakeoverMode::ALL {
                ui.selectable_value(&mut takeover_override, Some(m), m.display_label());
            }
        });
    if takeover_override != prev_to {
        let idx = ensure_fader_bank(state, scope);
        if let Some(profile) = state.active_profile_mut() {
            profile.fader_banks[idx].takeover = takeover_override;
        }
    }

    ui.separator();

    let current_entry = resolved_idx.and_then(|idx| {
        state
            .active_profile_ref()
            .and_then(|p| p.fader_banks.get(idx))
            .and_then(|fb| fb.faders.iter().find(|e| e.fader == fader))
            .cloned()
    });

    let current_kind = match current_entry.as_ref().map(|e| &e.action) {
        None => PotTargetKind::Unassigned,
        Some(PotAction::Cc { .. }) => PotTargetKind::MidiCc,
        Some(PotAction::Osc { .. }) => PotTargetKind::Osc,
    };
    let mut selected_kind = current_kind;

    egui::ComboBox::from_label("Target Type")
        .selected_text(match selected_kind {
            PotTargetKind::Unassigned => "Unassigned",
            PotTargetKind::MidiCc => "MIDI CC",
            PotTargetKind::Osc => "OSC Parameter",
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut selected_kind, PotTargetKind::Unassigned, "Unassigned");
            ui.selectable_value(&mut selected_kind, PotTargetKind::MidiCc, "MIDI CC");
            ui.selectable_value(&mut selected_kind, PotTargetKind::Osc, "OSC Parameter");
        });

    if selected_kind != current_kind {
        let prev_label = current_entry.as_ref().and_then(|e| e.label.clone());
        let idx = ensure_fader_bank(state, scope);
        let new_entry = match selected_kind {
            PotTargetKind::Unassigned => None,
            PotTargetKind::MidiCc => Some(FaderEntry {
                fader,
                label: prev_label,
                action: PotAction::Cc {
                    channel: 1,
                    cc: 5 + fader,
                    min: 0,
                    max: 127,
                },
            }),
            PotTargetKind::Osc => {
                let addr = if fader == 8 {
                    "/master/volume".to_string()
                } else {
                    format!("/track/{}/volume", fader + 1)
                };
                Some(FaderEntry {
                    fader,
                    label: prev_label,
                    action: PotAction::Osc {
                        address: addr.clone(),
                        min: 0.0,
                        max: 1.0,
                        feedback_address: Some(addr),
                    },
                })
            }
        };
        set_fader_entry(state, idx, fader, new_entry);
        return;
    }

    let (Some(fb_idx), Some(mut entry)) = (resolved_idx, current_entry) else {
        ui.label("Select MIDI CC or OSC Parameter to assign this fader.");
        return;
    };

    if edit_continuous_entry(ui, &mut entry.label, &mut entry.action) {
        set_fader_entry(state, fb_idx, fader, Some(entry));
    }
}

fn edit_continuous_entry(
    ui: &mut egui::Ui,
    label: &mut Option<String>,
    action: &mut PotAction,
) -> bool {
    let mut changed = false;

    ui.horizontal(|ui| {
        ui.label("Label:");
        let mut lbl = label.clone().unwrap_or_default();
        if ui.text_edit_singleline(&mut lbl).changed() {
            *label = if lbl.trim().is_empty() {
                None
            } else {
                Some(lbl)
            };
            changed = true;
        }
    });

    match action {
        PotAction::Cc {
            channel,
            cc,
            min,
            max,
        } => {
            changed |= edit_channel(ui, channel);
            ui.horizontal(|ui| {
                ui.label("CC:");
                changed |= ui.add(egui::DragValue::new(cc).range(0..=127)).changed();
            });
            ui.horizontal(|ui| {
                ui.label("Min:");
                changed |= ui.add(egui::DragValue::new(min).range(0..=127)).changed();
                ui.label("Max:");
                changed |= ui.add(egui::DragValue::new(max).range(0..=127)).changed();
            });
        }
        PotAction::Osc {
            address,
            min,
            max,
            feedback_address,
        } => {
            egui::ComboBox::from_label("OSC Preset")
                .selected_text("Apply preset…")
                .show_ui(ui, |ui| {
                    for group in [OscPresetGroup::Reaper, OscPresetGroup::Renoise] {
                        ui.label(egui::RichText::new(group.label()).strong());
                        for p in presets_for(OscPresetKind::Pot).filter(|p| p.group == group) {
                            if ui
                                .selectable_label(false, format!("{} ({})", p.name, p.address))
                                .clicked()
                            {
                                *address = p.address.to_string();
                                *min = p.min;
                                *max = p.max;
                                *feedback_address = p.feedback_address.map(ToString::to_string);
                                changed = true;
                            }
                        }
                    }
                });
            ui.horizontal(|ui| {
                ui.label("Address:");
                changed |= ui.text_edit_singleline(address).changed();
            });
            ui.horizontal(|ui| {
                ui.label("Min:");
                changed |= ui.add(egui::DragValue::new(min).speed(0.01)).changed();
                ui.label("Max:");
                changed |= ui.add(egui::DragValue::new(max).speed(0.01)).changed();
            });
            changed |= edit_optional_osc_feedback(ui, feedback_address);
        }
    }

    changed
}

fn ensure_fader_bank(state: &mut GuiState, scope: PotScope) -> usize {
    let fader_mode = match scope {
        PotScope::PotModeOnly | PotScope::PotModeAndBank => Some(state.active_fader_mode),
        PotScope::BankOnly | PotScope::Global => None,
    };
    let pad_bank = match scope {
        PotScope::PotModeAndBank | PotScope::BankOnly => Some(state.active_bank.clone()),
        PotScope::PotModeOnly | PotScope::Global => None,
    };
    state
        .ensure_fader_bank_exact(fader_mode, pad_bank, None)
        .expect("active profile exists")
}

fn set_fader_entry(state: &mut GuiState, fb_idx: usize, fader: u8, new_entry: Option<FaderEntry>) {
    if let Some(profile) = state.active_profile_mut() {
        if let Some(fb) = profile.fader_banks.get_mut(fb_idx) {
            fb.faders.retain(|e| e.fader != fader);
            if let Some(entry) = new_entry {
                fb.faders.push(entry);
                fb.faders.sort_by_key(|e| e.fader);
            }
        }
    }
}

fn ensure_pot_bank(state: &mut GuiState, scope: PotScope) -> usize {
    let pot_mode = match scope {
        PotScope::PotModeOnly | PotScope::PotModeAndBank => Some(state.active_pot_mode),
        PotScope::BankOnly | PotScope::Global => None,
    };
    let pad_bank = match scope {
        PotScope::PotModeAndBank | PotScope::BankOnly => Some(state.active_bank.clone()),
        PotScope::PotModeOnly | PotScope::Global => None,
    };
    state
        .ensure_pot_bank_exact(pot_mode, pad_bank, None)
        .expect("active profile exists")
}

fn set_pot_entry(state: &mut GuiState, pb_idx: usize, pot: u8, new_entry: Option<PotEntry>) {
    if let Some(profile) = state.active_profile_mut() {
        if let Some(pb) = profile.pot_banks.get_mut(pb_idx) {
            pb.pots.retain(|e| e.pot != pot);
            if let Some(entry) = new_entry {
                pb.pots.push(entry);
                pb.pots.sort_by_key(|e| e.pot);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ButtonActionKind {
    Unassigned,
    Osc,
    Cc,
    NextBank,
    PrevBank,
    BankSelect,
    NextProfile,
    PrevProfile,
    ProfileSelect,
}

impl ButtonActionKind {
    const ALL: [Self; 9] = [
        Self::Unassigned,
        Self::Osc,
        Self::Cc,
        Self::NextBank,
        Self::PrevBank,
        Self::BankSelect,
        Self::NextProfile,
        Self::PrevProfile,
        Self::ProfileSelect,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Unassigned => "Unassigned",
            Self::Osc => "OSC Message",
            Self::Cc => "MIDI CC",
            Self::NextBank => "Next Bank",
            Self::PrevBank => "Previous Bank",
            Self::BankSelect => "Bank Select",
            Self::NextProfile => "Next Profile",
            Self::PrevProfile => "Previous Profile",
            Self::ProfileSelect => "Profile Select",
        }
    }

    fn from_action(action: Option<&ButtonAction>) -> Self {
        match action {
            None => Self::Unassigned,
            Some(ButtonAction::Osc { .. }) => Self::Osc,
            Some(ButtonAction::Cc { .. }) => Self::Cc,
            Some(ButtonAction::NextBank) => Self::NextBank,
            Some(ButtonAction::PrevBank) => Self::PrevBank,
            Some(ButtonAction::BankSelect { .. }) => Self::BankSelect,
            Some(ButtonAction::NextProfile) => Self::NextProfile,
            Some(ButtonAction::PrevProfile) => Self::PrevProfile,
            Some(ButtonAction::ProfileSelect { .. }) => Self::ProfileSelect,
        }
    }
}

fn button_layer_pair(
    btn: ControlButton,
    model: DeviceModel,
) -> Option<(ControlButton, ControlButton)> {
    match model {
        DeviceModel::MiniMk3 => match btn {
            ControlButton::SceneLaunch | ControlButton::ShiftSceneUp => {
                Some((ControlButton::SceneLaunch, ControlButton::ShiftSceneUp))
            }
            ControlButton::StopSoloMute | ControlButton::ShiftSceneDown => {
                Some((ControlButton::StopSoloMute, ControlButton::ShiftSceneDown))
            }
            ControlButton::Record | ControlButton::CaptureMidi => {
                Some((ControlButton::Record, ControlButton::CaptureMidi))
            }
            _ => None,
        },
        DeviceModel::MiniMk4 => match btn {
            ControlButton::PadUp | ControlButton::TrackLeft => {
                Some((ControlButton::PadUp, ControlButton::TrackLeft))
            }
            ControlButton::PadDown | ControlButton::TrackRight => {
                Some((ControlButton::PadDown, ControlButton::TrackRight))
            }
            _ => None,
        },
        DeviceModel::Mk3Compact
        | DeviceModel::Mk3Full
        | DeviceModel::Mk3Full88
        | DeviceModel::Mk4Compact
        | DeviceModel::Mk4Full => None,
    }
}

fn show_button_inspector(
    ui: &mut egui::Ui,
    mut button: ControlButton,
    state: &mut GuiState,
    client: &IpcClient,
) {
    let model = state.effective_device_model();
    ui.heading(format!("Button: {button}"));

    // Primary vs Shift layer tabs for dual-layer buttons
    if let Some((primary, shift)) = button_layer_pair(button, model) {
        ui.horizontal(|ui| {
            if ui
                .selectable_label(button == primary, format!("Primary ({primary})"))
                .clicked()
            {
                button = primary;
                state.selected = SelectedControl::Button(primary);
                state.shift_inspect = false;
            }
            if ui
                .selectable_label(button == shift, format!("Shift ({shift})"))
                .clicked()
            {
                button = shift;
                state.selected = SelectedControl::Button(shift);
                state.shift_inspect = true;
            }
        });
    }
    ui.separator();

    let bank_names: Vec<String> = state
        .active_profile_ref()
        .map(|p| p.banks.iter().map(|b| b.name.clone()).collect())
        .unwrap_or_default();
    let profile_names: Vec<String> = state.draft_config.profiles.keys().cloned().collect();

    let current_entry = state
        .active_profile_ref()
        .and_then(|p| p.buttons.get(&button))
        .cloned();
    let current_kind = ButtonActionKind::from_action(current_entry.as_ref().map(|e| &e.action));
    let mut selected_kind = current_kind;

    egui::ComboBox::from_label("Action Type")
        .selected_text(selected_kind.label())
        .show_ui(ui, |ui| {
            for k in ButtonActionKind::ALL {
                ui.selectable_value(&mut selected_kind, k, k.label());
            }
        });

    if selected_kind != current_kind {
        let prev_label = current_entry.as_ref().and_then(|e| e.label.clone());
        let default_bank = bank_names
            .first()
            .cloned()
            .unwrap_or_else(|| state.active_bank.clone());
        let default_profile = profile_names
            .first()
            .cloned()
            .unwrap_or_else(|| state.active_profile.clone());

        let new_entry = match selected_kind {
            ButtonActionKind::Unassigned => None,
            ButtonActionKind::Osc => Some(ButtonEntry {
                label: prev_label,
                action: ButtonAction::Osc {
                    address: "/play".to_string(),
                    args: vec![OscArgValue::Float(1.0)],
                    off_args: None,
                    mode: TriggerMode::Momentary,
                    feedback_address: Some("/play".to_string()),
                    color_idle: Color::Palette(23),
                    color_active: Color::Palette(21),
                    led_mode_active: LedMode::Solid,
                },
            }),
            ButtonActionKind::Cc => Some(ButtonEntry {
                label: prev_label,
                action: ButtonAction::Cc {
                    channel: 1,
                    cc: 102,
                    mode: TriggerMode::Momentary,
                    on_value: 127,
                    off_value: 0,
                    color_idle: Color::Palette(1),
                    color_active: Color::Palette(21),
                    led_mode_active: LedMode::Solid,
                },
            }),
            ButtonActionKind::NextBank => Some(ButtonEntry {
                label: prev_label,
                action: ButtonAction::NextBank,
            }),
            ButtonActionKind::PrevBank => Some(ButtonEntry {
                label: prev_label,
                action: ButtonAction::PrevBank,
            }),
            ButtonActionKind::BankSelect => Some(ButtonEntry {
                label: prev_label,
                action: ButtonAction::BankSelect {
                    target_bank: default_bank,
                },
            }),
            ButtonActionKind::NextProfile => Some(ButtonEntry {
                label: prev_label,
                action: ButtonAction::NextProfile,
            }),
            ButtonActionKind::PrevProfile => Some(ButtonEntry {
                label: prev_label,
                action: ButtonAction::PrevProfile,
            }),
            ButtonActionKind::ProfileSelect => Some(ButtonEntry {
                label: prev_label,
                action: ButtonAction::ProfileSelect {
                    target_profile: default_profile,
                },
            }),
        };

        if let Some(profile) = state.active_profile_mut() {
            if let Some(entry) = new_entry {
                profile.buttons.insert(button, entry);
            } else {
                profile.buttons.remove(&button);
            }
        }
        return;
    }

    let Some(mut entry) = current_entry else {
        ui.label("Select an action type above to bind this button.");
        return;
    };

    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Label:");
        let mut lbl = entry.label.clone().unwrap_or_default();
        if ui.text_edit_singleline(&mut lbl).changed() {
            entry.label = if lbl.trim().is_empty() {
                None
            } else {
                Some(lbl)
            };
            changed = true;
        }
    });

    let button_map = state.draft_config.build_button_map_for_model(model);
    let btn_addr = button_map.address(button);
    let led_kind = button_map.led_kind(button);

    if led_kind == ButtonLedKind::Monochrome {
        ui.label(
            egui::RichText::new(
                "MK4 Monochrome LED: colors map by luminance to Off / Dim / Bright (Ch 4).",
            )
            .small()
            .weak(),
        );
    }

    match &mut entry.action {
        ButtonAction::Osc {
            address,
            args,
            off_args,
            mode,
            feedback_address,
            color_idle,
            color_active,
            led_mode_active,
        } => {
            changed |= show_osc_preset_picker(
                ui,
                OscPresetKind::PadOrButton,
                address,
                args,
                off_args,
                mode,
                feedback_address,
            );
            ui.horizontal(|ui| {
                ui.label("Address:");
                changed |= ui.text_edit_singleline(address).changed();
            });
            changed |= edit_trigger_mode(ui, mode);
            changed |= edit_osc_args_list(ui, "Args (Press / On)", args);
            changed |= edit_optional_osc_off_args(ui, "btn_off_args", off_args);
            changed |= edit_optional_osc_feedback(ui, feedback_address);
            changed |= edit_led_mode(ui, "Active LED Mode", led_mode_active);
            if led_kind != ButtonLedKind::None {
                if let Some(addr) = btn_addr {
                    let target = LedTarget::Button(addr);
                    if edit_palette_color_row(
                        ui,
                        "Idle Color",
                        color_idle,
                        PalettePickerSlot::ButtonIdle,
                        target,
                        LedMode::Solid,
                        state,
                        client,
                    ) {
                        changed = true;
                    }
                    if edit_palette_color_row(
                        ui,
                        "Active Color",
                        color_active,
                        PalettePickerSlot::ButtonActive,
                        target,
                        *led_mode_active,
                        state,
                        client,
                    ) {
                        changed = true;
                    }
                }
            }
        }
        ButtonAction::Cc {
            channel,
            cc,
            mode,
            on_value,
            off_value,
            color_idle,
            color_active,
            led_mode_active,
        } => {
            changed |= edit_channel(ui, channel);
            ui.horizontal(|ui| {
                ui.label("CC:");
                changed |= ui.add(egui::DragValue::new(cc).range(0..=127)).changed();
            });
            changed |= edit_trigger_mode(ui, mode);
            ui.horizontal(|ui| {
                ui.label("On:");
                changed |= ui
                    .add(egui::DragValue::new(on_value).range(0..=127))
                    .changed();
                ui.label("Off:");
                changed |= ui
                    .add(egui::DragValue::new(off_value).range(0..=127))
                    .changed();
            });
            changed |= edit_led_mode(ui, "Active LED Mode", led_mode_active);
            if led_kind != ButtonLedKind::None {
                if let Some(addr) = btn_addr {
                    let target = LedTarget::Button(addr);
                    if edit_palette_color_row(
                        ui,
                        "Idle Color",
                        color_idle,
                        PalettePickerSlot::ButtonIdle,
                        target,
                        LedMode::Solid,
                        state,
                        client,
                    ) {
                        changed = true;
                    }
                    if edit_palette_color_row(
                        ui,
                        "Active Color",
                        color_active,
                        PalettePickerSlot::ButtonActive,
                        target,
                        *led_mode_active,
                        state,
                        client,
                    ) {
                        changed = true;
                    }
                }
            }
        }
        ButtonAction::BankSelect { target_bank } => {
            egui::ComboBox::from_label("Target Bank")
                .selected_text(target_bank.as_str())
                .show_ui(ui, |ui| {
                    for b in &bank_names {
                        if ui.selectable_value(target_bank, b.clone(), b).changed() {
                            changed = true;
                        }
                    }
                });
        }
        ButtonAction::ProfileSelect { target_profile } => {
            egui::ComboBox::from_label("Target Profile")
                .selected_text(target_profile.as_str())
                .show_ui(ui, |ui| {
                    for p in &profile_names {
                        if ui.selectable_value(target_profile, p.clone(), p).changed() {
                            changed = true;
                        }
                    }
                });
        }
        ButtonAction::NextBank
        | ButtonAction::PrevBank
        | ButtonAction::NextProfile
        | ButtonAction::PrevProfile => {}
    }

    if changed {
        if let Some(profile) = state.active_profile_mut() {
            profile.buttons.insert(button, entry);
        }
    }
}

/// Modal Settings window editing OSC endpoints, hardware Port 2 match, default takeover, and default profile.
pub fn show_settings_dialog(ctx: &egui::Context, state: &mut GuiState) {
    if !state.show_settings {
        return;
    }
    let mut open = state.show_settings;
    egui::Window::new("Daemon Settings")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(420.0)
        .show(ctx, |ui| {
            ui.heading("Bidirectional UDP OSC");
            ui.checkbox(&mut state.draft_config.osc.enabled, "Enable OSC Bridge");
            ui.horizontal(|ui| {
                ui.label("Listen Addr (DAW feedback):");
                ui.text_edit_singleline(&mut state.draft_config.osc.listen_addr);
            });
            ui.horizontal(|ui| {
                ui.label("Target Addr (DAW OSC server):");
                ui.text_edit_singleline(&mut state.draft_config.osc.target_addr);
            });

            ui.separator();
            ui.heading("Hardware MIDI & Display Options");
            let prev_model_setting = state.draft_config.midi.device_model;
            egui::ComboBox::from_label("Device Model")
                .selected_text(state.draft_config.midi.device_model.display_label())
                .show_ui(ui, |ui| {
                    for setting in DeviceModelSetting::ALL {
                        ui.selectable_value(
                            &mut state.draft_config.midi.device_model,
                            setting,
                            setting.display_label(),
                        );
                    }
                });
            if state.draft_config.midi.device_model != prev_model_setting {
                state.ensure_valid_selection();
                if !state.daemon_connected {
                    state.refresh_offline_oled();
                }
            }
            ui.checkbox(
                &mut state.draft_config.midi.oled_enabled,
                "Enable hardware display feedback (MK3 2×16 LCD / MK4 OLED)",
            );
            ui.checkbox(
                &mut state.draft_config.midi.forward_aftertouch,
                "Forward pad aftertouch (Poly AT / Channel Pressure)",
            );
            ui.horizontal(|ui| {
                ui.label("Relative Encoder Step (Transport):");
                ui.add(
                    egui::DragValue::new(&mut state.draft_config.midi.relative_step_size)
                        .range(0.001..=0.5)
                        .speed(0.002)
                        .fixed_decimals(4),
                );
            });
            let match_buf = state
                .port_match_buf
                .get_or_insert_with(|| state.draft_config.midi.hardware_port_match.join(", "));
            ui.horizontal(|ui| {
                ui.label("Match terms (comma-sep):");
                if ui.text_edit_singleline(match_buf).changed() {
                    state.draft_config.midi.hardware_port_match = match_buf
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                }
            });
            let mut override_str = state
                .draft_config
                .midi
                .hardware_port_override
                .clone()
                .unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label("Port Override (optional):");
                if ui.text_edit_singleline(&mut override_str).changed() {
                    state.draft_config.midi.hardware_port_override =
                        if override_str.trim().is_empty() {
                            None
                        } else {
                            Some(override_str)
                        };
                }
            });
            ui.checkbox(
                &mut state.draft_config.midi.forward_clock,
                "Forward MIDI clock from virtual input to Port 2",
            );

            ui.separator();
            ui.heading("Defaults");
            egui::ComboBox::from_label("Default Soft Takeover")
                .selected_text(state.draft_config.takeover.mode.display_label())
                .show_ui(ui, |ui| {
                    for mode in TakeoverMode::ALL {
                        ui.selectable_value(
                            &mut state.draft_config.takeover.mode,
                            mode,
                            mode.display_label(),
                        );
                    }
                });

            let profiles: Vec<String> = state.draft_config.profiles.keys().cloned().collect();
            let current_def = state
                .draft_config
                .default_profile
                .clone()
                .unwrap_or_else(|| "(first)".to_string());
            egui::ComboBox::from_label("Default Profile")
                .selected_text(current_def)
                .show_ui(ui, |ui| {
                    for p in profiles {
                        let sel = state.draft_config.default_profile.as_deref() == Some(p.as_str());
                        if ui.selectable_label(sel, &p).clicked() {
                            state.draft_config.default_profile = Some(p);
                        }
                    }
                });
            if let Some(profile) = state.active_profile_mut() {
                let mut layout = profile.default_pad_layout;
                egui::ComboBox::from_label("Default Pad Layout (Active Profile)")
                    .selected_text(match layout {
                        PadLayout::Drum => "Drum",
                        PadLayout::Session | PadLayout::Custom => "Session",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut layout, PadLayout::Session, "Session");
                        ui.selectable_value(&mut layout, PadLayout::Drum, "Drum");
                    });
                profile.default_pad_layout = layout;
            }
            ui.separator();
            ui.label(
                egui::RichText::new(
                    "Note: OSC target address updates live on Apply; changing OSC listen address \
                     or MIDI port match requires restarting lkmini-daemon.",
                )
                .small()
                .weak(),
            );
        });
    if !open {
        state.port_match_buf = None;
    }
    state.show_settings = open;
}

// --- Shared Inspector Widget Helpers ---

fn edit_channel(ui: &mut egui::Ui, channel: &mut u8) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("MIDI Channel:");
        changed |= ui
            .add(egui::DragValue::new(channel).range(1..=16))
            .changed();
    });
    changed
}

fn edit_velocity_mode(ui: &mut egui::Ui, mode: &mut VelocityMode, fixed_vel: &mut u8) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Velocity:");
        changed |= ui
            .selectable_value(mode, VelocityMode::Passthrough, "Passthrough")
            .changed();
        changed |= ui
            .selectable_value(mode, VelocityMode::Fixed, "Fixed")
            .changed();
        if *mode == VelocityMode::Fixed {
            changed |= ui
                .add(egui::DragValue::new(fixed_vel).range(1..=127))
                .changed();
        }
    });
    changed
}

fn edit_trigger_mode(ui: &mut egui::Ui, mode: &mut TriggerMode) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Mode:");
        changed |= ui
            .selectable_value(mode, TriggerMode::Momentary, "Momentary")
            .changed();
        changed |= ui
            .selectable_value(mode, TriggerMode::Toggle, "Toggle")
            .changed();
    });
    changed
}

fn edit_led_mode(ui: &mut egui::Ui, label: &str, mode: &mut LedMode) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        changed |= ui.selectable_value(mode, LedMode::Solid, "Solid").changed();
        changed |= ui
            .selectable_value(mode, LedMode::Flashing, "Flashing")
            .changed();
        changed |= ui
            .selectable_value(mode, LedMode::Pulsing, "Pulsing")
            .changed();
    });
    changed
}

fn edit_optional_osc_off_args(
    ui: &mut egui::Ui,
    id_salt: &str,
    off_args: &mut Option<Vec<OscArgValue>>,
) -> bool {
    let mut changed = false;
    let mut enabled = off_args.is_some();
    if ui
        .checkbox(&mut enabled, "Custom Off / Release Args")
        .changed()
    {
        if enabled {
            *off_args = Some(vec![OscArgValue::Float(0.0)]);
        } else {
            *off_args = None;
        }
        changed = true;
    }
    if let Some(list) = off_args.as_mut() {
        ui.indent(id_salt, |ui| {
            changed |= edit_osc_args_list(ui, "Off / Release Args", list);
        });
    }
    changed
}

fn edit_optional_osc_feedback(ui: &mut egui::Ui, feedback: &mut Option<String>) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Feedback Addr:");
        let mut s = feedback.clone().unwrap_or_default();
        if ui.text_edit_singleline(&mut s).changed() {
            *feedback = if s.trim().is_empty() { None } else { Some(s) };
            changed = true;
        }
    });
    changed
}

fn show_osc_preset_picker(
    ui: &mut egui::Ui,
    kind: OscPresetKind,
    address: &mut String,
    args: &mut Vec<OscArgValue>,
    off_args: &mut Option<Vec<OscArgValue>>,
    mode: &mut TriggerMode,
    feedback_address: &mut Option<String>,
) -> bool {
    let mut changed = false;
    egui::ComboBox::from_label("OSC Preset")
        .selected_text("Apply preset…")
        .show_ui(ui, |ui| {
            for group in [OscPresetGroup::Reaper, OscPresetGroup::Renoise] {
                ui.label(egui::RichText::new(group.label()).strong());
                for p in presets_for(kind).filter(|p| p.group == group) {
                    if ui
                        .selectable_label(false, format!("{} ({})", p.name, p.address))
                        .clicked()
                    {
                        *address = p.address.to_string();
                        *args = p.default_args();
                        *off_args = p.default_off_args();
                        *mode = p.mode;
                        *feedback_address = p.feedback_address.map(ToString::to_string);
                        changed = true;
                    }
                }
            }
        });
    changed
}

fn edit_osc_args_list(ui: &mut egui::Ui, label: &str, args: &mut Vec<OscArgValue>) -> bool {
    let mut changed = false;
    ui.label(format!("{label}:"));
    let mut remove_idx = None;
    for (idx, arg) in args.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let kind_tag = match arg {
                OscArgValue::Int(_) => "Int",
                OscArgValue::Float(_) => "Float",
                OscArgValue::Bool(_) => "Bool",
                OscArgValue::String(_) => "String",
            };
            egui::ComboBox::from_id_salt(("osc_arg_kind", label, idx))
                .width(62.0)
                .selected_text(kind_tag)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(matches!(arg, OscArgValue::Float(_)), "Float")
                        .clicked()
                    {
                        *arg = OscArgValue::Float(1.0);
                        changed = true;
                    }
                    if ui
                        .selectable_label(matches!(arg, OscArgValue::Int(_)), "Int")
                        .clicked()
                    {
                        *arg = OscArgValue::Int(1);
                        changed = true;
                    }
                    if ui
                        .selectable_label(matches!(arg, OscArgValue::Bool(_)), "Bool")
                        .clicked()
                    {
                        *arg = OscArgValue::Bool(true);
                        changed = true;
                    }
                    if ui
                        .selectable_label(matches!(arg, OscArgValue::String(_)), "String")
                        .clicked()
                    {
                        *arg = OscArgValue::String(String::new());
                        changed = true;
                    }
                });

            match arg {
                OscArgValue::Float(f) => {
                    changed |= ui.add(egui::DragValue::new(f).speed(0.05)).changed();
                }
                OscArgValue::Int(i) => {
                    changed |= ui.add(egui::DragValue::new(i)).changed();
                }
                OscArgValue::Bool(b) => {
                    changed |= ui.checkbox(b, "").changed();
                }
                OscArgValue::String(s) => {
                    changed |= ui.text_edit_singleline(s).changed();
                }
            }
            if ui.small_button("×").clicked() {
                remove_idx = Some(idx);
            }
        });
    }
    if let Some(idx) = remove_idx {
        args.remove(idx);
        changed = true;
    }
    ui.horizontal(|ui| {
        if ui.small_button("+ Float").clicked() {
            args.push(OscArgValue::Float(1.0));
            changed = true;
        }
        if ui.small_button("+ Int").clicked() {
            args.push(OscArgValue::Int(1));
            changed = true;
        }
        if ui.small_button("+ Bool").clicked() {
            args.push(OscArgValue::Bool(true));
            changed = true;
        }
        if ui.small_button("+ String").clicked() {
            args.push(OscArgValue::String(String::new()));
            changed = true;
        }
    });
    changed
}

#[allow(clippy::too_many_arguments)]
fn edit_palette_color_row(
    ui: &mut egui::Ui,
    label: &str,
    color: &mut Color,
    slot: PalettePickerSlot,
    preview_target: LedTarget,
    preview_mode: LedMode,
    state: &mut GuiState,
    client: &IpcClient,
) -> bool {
    let mut changed = false;
    let is_open = state.palette_picker_open == Some(slot);
    let (r, g, b) = color.to_rgb();
    let mut idx = color.index();
    let mut srgb = [r, g, b];

    ui.horizontal(|ui| {
        ui.label(format!("{label}:"));
        let (swatch_rect, resp) = ui.allocate_exact_size(Vec2::new(36.0, 18.0), Sense::click());
        ui.painter().rect(
            swatch_rect,
            CornerRadius::same(3),
            Color32::from_rgb(r, g, b),
            Stroke::new(1.0_f32, Color32::from_rgb(180, 185, 195)),
            egui::StrokeKind::Inside,
        );
        if resp.clicked()
            || ui
                .button(if is_open { "Close Palette" } else { "Pick…" })
                .clicked()
        {
            if is_open {
                state.close_palette_picker(client);
            } else {
                state.palette_picker_open = Some(slot);
            }
        }
        if ui
            .add(egui::DragValue::new(&mut idx).range(0..=127))
            .changed()
        {
            *color = Color::Palette(idx);
            state.preview_led_if_changed(client, preview_target, preview_mode, idx, None);
            changed = true;
        }
        if ui.color_edit_button_srgb(&mut srgb).changed() {
            *color = Color::Rgb(srgb[0], srgb[1], srgb[2]);
            let fallback = color.index();
            state.preview_led_if_changed(
                client,
                preview_target,
                preview_mode,
                fallback,
                Some((srgb[0], srgb[1], srgb[2])),
            );
            changed = true;
        }
    });

    if let Color::Rgb(cr, cg, cb) = *color {
        let model = state.effective_device_model();
        let note = if model.has_rgb_sysex() {
            format!("#{cr:02X}{cg:02X}{cb:02X} (native MK4 24-bit RGB)")
        } else {
            format!(
                "#{cr:02X}{cg:02X}{cb:02X} (MK3 uses nearest palette #{})",
                color.index()
            )
        };
        ui.label(egui::RichText::new(note).small().weak());
    }

    if state.palette_picker_open == Some(slot) {
        ui.group(|ui| {
            let cell = 16.0;
            let gap = 2.0;
            let grid_w = 16.0 * cell + 15.0 * gap;
            let grid_h = 8.0 * cell + 7.0 * gap;
            let (grid_rect, _) = ui.allocate_exact_size(Vec2::new(grid_w, grid_h), Sense::hover());
            let painter = ui.painter_at(grid_rect);

            for row in 0..8u8 {
                for col in 0..16u8 {
                    let pal_idx = row * 16 + col;
                    let x = grid_rect.min.x + f32::from(col) * (cell + gap);
                    let y = grid_rect.min.y + f32::from(row) * (cell + gap);
                    let rct = egui::Rect::from_min_size(egui::pos2(x, y), Vec2::splat(cell));
                    let resp =
                        ui.interact(rct, ui.id().with(("pal", slot, pal_idx)), Sense::click());
                    let (pr, pg, pb) = palette_rgb(pal_idx);
                    let selected = *color == Color::Palette(pal_idx);
                    painter.rect(
                        rct,
                        CornerRadius::same(2),
                        Color32::from_rgb(pr, pg, pb),
                        if selected {
                            Stroke::new(2.0_f32, Color32::WHITE)
                        } else {
                            Stroke::new(0.5_f32, Color32::from_rgb(60, 64, 72))
                        },
                        egui::StrokeKind::Inside,
                    );

                    if resp.hovered() {
                        state.preview_led_if_changed(
                            client,
                            preview_target,
                            preview_mode,
                            pal_idx,
                            None,
                        );
                    }
                    if resp.clicked() {
                        *color = Color::Palette(pal_idx);
                        changed = true;
                        state.close_palette_picker(client);
                    }
                    resp.on_hover_text(format!("Palette #{pal_idx} RGB({pr}, {pg}, {pb})"));
                }
            }
        });
    }

    changed
}
