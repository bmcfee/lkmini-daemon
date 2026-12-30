use eframe::egui::{self, Color32, RichText, Vec2};
use lkmini_core::config::{Config, PadBankConfig, ProfileConfig};
use lkmini_core::device::{DeviceModel, DeviceModelSetting};
use lkmini_core::ipc::GuiToDaemon;
use lkmini_core::protocol::{PadLayout, PotMode};
use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::client::IpcClient;
use crate::inspector::{show_inspector, show_settings_dialog};
use crate::mockup::show_hardware_mockup;
use crate::state::GuiState;

pub const FULL_WINDOW_SIZE: [f32; 2] = [1180.0, 560.0];
pub const FULL_WINDOW_SIZE_FADERS: [f32; 2] = [1180.0, 680.0];
pub const HUD_WINDOW_SIZE: [f32; 2] = [840.0, 355.0];
pub const HUD_WINDOW_SIZE_FADERS: [f32; 2] = [840.0, 475.0];

pub struct LkminiGuiApp {
    state: GuiState,
    client: IpcClient,
    last_hud_mode: bool,
    last_has_faders: bool,
}

impl LkminiGuiApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        config_path: PathBuf,
        socket_path: PathBuf,
        hud_mode: bool,
    ) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let state = GuiState::new_offline(config_path, hud_mode);
        let has_faders = state.effective_device_model().has_faders();
        let client = IpcClient::start(socket_path, Some(cc.egui_ctx.clone()));
        Self {
            state,
            client,
            last_hud_mode: hud_mode,
            last_has_faders: has_faders,
        }
    }

    fn sync_hud_viewport(&mut self, ctx: &egui::Context) {
        let has_faders = self.state.effective_device_model().has_faders();
        if self.state.hud_mode != self.last_hud_mode || has_faders != self.last_has_faders {
            self.last_hud_mode = self.state.hud_mode;
            self.last_has_faders = has_faders;
            if self.state.hud_mode {
                self.state.close_palette_picker(&self.client);
            }
            let size = match (self.state.hud_mode, has_faders) {
                (true, true) => Vec2::from(HUD_WINDOW_SIZE_FADERS),
                (true, false) => Vec2::from(HUD_WINDOW_SIZE),
                (false, true) => Vec2::from(FULL_WINDOW_SIZE_FADERS),
                (false, false) => Vec2::from(FULL_WINDOW_SIZE),
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        }
    }

    fn load_template_into_draft(&mut self, cfg: Config, label: &str) {
        self.state.close_palette_picker(&self.client);
        self.state.draft_config = cfg;
        self.state.port_match_buf = None;
        self.state.apply_profile_defaults();
        self.state.refresh_offline_leds();
        self.state.refresh_offline_oled();
        self.state.status_banner = Some((
            format!("Loaded {label} starter template — click Apply or Save to activate"),
            false,
        ));
    }

    fn apply_or_save(&mut self, persist: bool) {
        if let Err(err) = self.state.draft_config.validate() {
            self.state.status_banner = Some((format!("Validation error: {err}"), true));
            return;
        }
        if self.state.daemon_connected {
            self.client.send(GuiToDaemon::ApplyConfig {
                config: Box::new(self.state.draft_config.clone()),
                persist,
            });
        } else if persist {
            if let Err(err) = self.state.save_offline() {
                self.state.status_banner = Some((format!("Save failed: {err}"), true));
            }
        } else {
            self.state.status_banner = Some((
                "Daemon offline — use Save to write config.toml directly".to_string(),
                false,
            ));
        }
    }

    fn show_top_toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_toolbar").show(ctx, |ui| {
            if self.state.hud_mode {
                self.show_hud_toolbar(ui);
                return;
            }

            // Row 1: Status badges + Profile management + Toggles + Apply/Save/Revert
            ui.horizontal_wrapped(|ui| {
                status_badge(
                    ui,
                    if self.state.daemon_connected {
                        "Daemon: Connected"
                    } else {
                        "Daemon: Offline"
                    },
                    self.state.daemon_connected,
                );
                let model = self.state.effective_device_model();
                let hw_badge = if self.state.device_connected {
                    format!("Launchkey ({}): Connected", model.short_badge())
                } else {
                    "Launchkey: Disconnected".to_string()
                };
                status_badge(ui, &hw_badge, self.state.device_connected);

                if !self.state.device_connected
                    && self.state.draft_config.midi.device_model == DeviceModelSetting::Auto
                {
                    let prev_preview = self.state.offline_preview_model;
                    egui::ComboBox::from_id_salt("offline_model_preview")
                        .width(105.0)
                        .selected_text(format!("View: {}", prev_preview.short_badge()))
                        .show_ui(ui, |ui| {
                            for m in DeviceModel::ALL {
                                ui.selectable_value(
                                    &mut self.state.offline_preview_model,
                                    m,
                                    m.display_name(),
                                );
                            }
                        });
                    if self.state.offline_preview_model != prev_preview {
                        self.state.ensure_valid_selection();
                        self.state.refresh_offline_oled();
                    }
                }

                ui.separator();

                // Profile selector + New / Duplicate / Delete
                let profile_names: Vec<String> =
                    self.state.draft_config.profiles.keys().cloned().collect();
                let prev_profile = self.state.active_profile.clone();
                egui::ComboBox::from_id_salt("profile_select")
                    .selected_text(format!("Profile: {}", self.state.active_profile))
                    .show_ui(ui, |ui| {
                        for name in &profile_names {
                            ui.selectable_value(&mut self.state.active_profile, name.clone(), name);
                        }
                    });
                if self.state.active_profile != prev_profile {
                    if self.state.daemon_connected {
                        self.state.ensure_valid_selection();
                        self.client.send(GuiToDaemon::SelectProfile(
                            self.state.active_profile.clone(),
                        ));
                    } else {
                        self.state.apply_profile_defaults();
                        self.state.refresh_offline_leds();
                        self.state.refresh_offline_oled();
                    }
                }

                if ui.small_button("+").on_hover_text("New Profile").clicked() {
                    let name = unique_name("profile", &profile_names);
                    self.state.draft_config.profiles.insert(
                        name.clone(),
                        ProfileConfig {
                            default_bank: Some("bank_1".to_string()),
                            default_pot_mode: PotMode::Device,
                            default_pad_layout: PadLayout::Session,
                            banks: vec![PadBankConfig {
                                name: "bank_1".to_string(),
                                pads: Vec::new(),
                            }],
                            pot_banks: Vec::new(),
                            fader_banks: Vec::new(),
                            buttons: BTreeMap::new(),
                        },
                    );
                    self.state.active_profile = name;
                    self.state.ensure_valid_selection();
                    self.state.refresh_offline_leds();
                    self.state.refresh_offline_oled();
                }
                if ui
                    .small_button("Dup")
                    .on_hover_text("Duplicate Active Profile")
                    .clicked()
                {
                    if let Some(clone) = self.state.active_profile_ref().cloned() {
                        let name = unique_name(&self.state.active_profile, &profile_names);
                        self.state.draft_config.profiles.insert(name.clone(), clone);
                        self.state.active_profile = name;
                    }
                }
                if profile_names.len() > 1
                    && ui
                        .small_button("Del")
                        .on_hover_text("Delete Active Profile")
                        .clicked()
                {
                    self.state.delete_active_profile();
                }

                ui.separator();

                ui.toggle_value(&mut self.state.follow_hardware, "Follow HW")
                    .on_hover_text("Auto-select pads and pots as you touch physical hardware");
                ui.toggle_value(&mut self.state.hud_mode, "HUD Mode")
                    .on_hover_text("Compact live legend without Inspector");
                if ui.button("Settings").clicked() {
                    self.state.show_settings = true;
                }

                ui.menu_button("Templates", |ui| {
                    if ui.button("REAPER + Renoise (Combined)").clicked() {
                        if let Ok(cfg) = Config::combined_starter() {
                            self.load_template_into_draft(cfg, "REAPER + Renoise");
                        }
                        ui.close_menu();
                    }
                    if ui.button("REAPER Starter").clicked() {
                        if let Ok(cfg) = Config::reaper_starter() {
                            self.load_template_into_draft(cfg, "REAPER");
                        }
                        ui.close_menu();
                    }
                    if ui.button("Renoise Starter").clicked() {
                        if let Ok(cfg) = Config::renoise_starter() {
                            self.load_template_into_draft(cfg, "Renoise");
                        }
                        ui.close_menu();
                    }
                });

                ui.separator();

                let dirty = self.state.is_dirty();
                if dirty {
                    ui.label(
                        RichText::new("● Unsaved")
                            .color(Color32::from_rgb(245, 185, 55))
                            .strong(),
                    );
                }
                if ui
                    .add_enabled(self.state.daemon_connected, egui::Button::new("Apply"))
                    .on_hover_text("Push config live to daemon without writing disk")
                    .clicked()
                {
                    self.apply_or_save(false);
                }
                if ui
                    .button("Save")
                    .on_hover_text("Apply and atomically persist config.toml")
                    .clicked()
                {
                    self.apply_or_save(true);
                }
                if ui.add_enabled(dirty, egui::Button::new("Revert")).clicked() {
                    self.state.revert();
                }
            });

            ui.separator();

            // Row 2: Pad Bank tabs + Bank management + Pot Mode selector
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Banks:").strong());
                let bank_names: Vec<String> = self
                    .state
                    .active_profile_ref()
                    .map(|p| p.banks.iter().map(|b| b.name.clone()).collect())
                    .unwrap_or_default();

                for name in &bank_names {
                    let selected = self.state.active_bank == *name;
                    if ui.selectable_label(selected, name).clicked() && !selected {
                        self.state.active_bank.clone_from(name);
                        if self.state.daemon_connected {
                            self.client.send(GuiToDaemon::SelectBank(name.clone()));
                        } else {
                            self.state.refresh_offline_leds();
                            self.state.refresh_offline_oled();
                        }
                    }
                }

                if ui.small_button("+").on_hover_text("Add Pad Bank").clicked() {
                    let name = unique_name("bank", &bank_names);
                    if let Some(profile) = self.state.active_profile_mut() {
                        profile.banks.push(PadBankConfig {
                            name: name.clone(),
                            pads: Vec::new(),
                        });
                    }
                    self.state.active_bank = name;
                    self.state.refresh_offline_leds();
                    self.state.refresh_offline_oled();
                }

                if let Some(mut buf) = self.state.rename_bank_buf.take() {
                    let resp = ui.add(egui::TextEdit::singleline(&mut buf).desired_width(100.0));
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.small_button("OK").clicked() || enter {
                        let trimmed = buf.trim().to_string();
                        if !trimmed.is_empty() && !bank_names.contains(&trimmed) {
                            let old = self.state.active_bank.clone();
                            rename_bank_in_profile(&mut self.state, &old, &trimmed);
                        }
                    } else if !ui.small_button("Cancel").clicked() {
                        self.state.rename_bank_buf = Some(buf);
                    }
                } else if ui
                    .small_button("Rename")
                    .on_hover_text("Rename Active Bank")
                    .clicked()
                {
                    self.state.rename_bank_buf = Some(self.state.active_bank.clone());
                }

                if bank_names.len() > 1
                    && ui
                        .small_button("Del")
                        .on_hover_text("Delete Active Bank")
                        .clicked()
                {
                    self.state.delete_active_bank();
                }

                ui.separator();

                let model = self.state.effective_device_model();
                ui.label(
                    RichText::new(if model.is_mk4() {
                        "Encoder Mode:"
                    } else {
                        "Pot Mode:"
                    })
                    .strong(),
                );
                for &mode in model.supported_pot_modes() {
                    let selected = self.state.active_pot_mode == mode;
                    let resp = ui.selectable_label(selected, mode.display_label_for(model));
                    let clicked = resp.clicked();
                    if mode == PotMode::Custom {
                        resp.on_hover_text(
                            "Custom: hardware sends MIDI CCs directly on Port 1 (for synth MIDI Learn)",
                        );
                    } else if model.is_mk4() && mode == PotMode::Transport {
                        resp.on_hover_text(
                            "Transport: MK4 relative encoders (CC 85..=92, offset binary)",
                        );
                    }
                    if clicked && !selected {
                        self.state.active_pot_mode = mode;
                        if self.state.daemon_connected {
                            self.client.send(GuiToDaemon::SelectPotMode(mode));
                        } else {
                            self.state.refresh_offline_oled();
                        }
                    }
                }

                if model.has_faders() {
                    ui.separator();
                    ui.label(RichText::new("Fader Mode:").strong());
                    for &mode in model.supported_fader_modes() {
                        let selected = self.state.active_fader_mode == mode;
                        if ui
                            .selectable_label(selected, mode.display_label_for(model))
                            .clicked()
                            && !selected
                        {
                            self.state.active_fader_mode = mode;
                            if self.state.daemon_connected {
                                self.client.send(GuiToDaemon::SelectFaderMode(mode));
                            }
                        }
                    }
                }

                ui.separator();
                ui.label(RichText::new("Pad Layout:").strong());
                for (layout, lbl) in [(PadLayout::Session, "Session"), (PadLayout::Drum, "Drum")] {
                    let selected = self.state.active_pad_layout == layout;
                    if ui.selectable_label(selected, lbl).clicked() && !selected {
                        self.state.active_pad_layout = layout;
                        if self.state.daemon_connected {
                            self.client.send(GuiToDaemon::SelectPadLayout(layout));
                        }
                    }
                }
            });

            if let Some((ref msg, is_err)) = self.state.status_banner {
                ui.horizontal(|ui| {
                    let color = if is_err {
                        Color32::from_rgb(255, 110, 110)
                    } else {
                        Color32::from_rgb(150, 210, 170)
                    };
                    ui.label(RichText::new(msg).color(color).small());
                });
            }
        });
    }

    fn show_hud_toolbar(&mut self, ui: &mut egui::Ui) {
        let model = self.state.effective_device_model();
        ui.horizontal(|ui| {
            status_badge(
                ui,
                if self.state.daemon_connected {
                    "Live"
                } else {
                    "Offline"
                },
                self.state.daemon_connected,
            );
            status_badge(
                ui,
                if self.state.device_connected {
                    model.short_badge()
                } else {
                    "No HW"
                },
                self.state.device_connected,
            );
            ui.separator();
            ui.label(
                RichText::new(format!(
                    "{}  /  Bank: {}  /  {}: {}",
                    self.state.active_profile,
                    self.state.active_bank,
                    if model.is_mk4() { "Enc" } else { "Pots" },
                    self.state.active_pot_mode.display_label_for(model)
                ))
                .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.toggle_value(&mut self.state.hud_mode, "HUD");
            });
        });
    }
}

impl eframe::App for LkminiGuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        for evt in self.client.drain_events() {
            self.state.apply_client_event(evt);
        }

        self.sync_hud_viewport(ctx);
        self.show_top_toolbar(ctx);

        if !self.state.hud_mode {
            egui::SidePanel::right("control_inspector")
                .resizable(true)
                .default_width(340.0)
                .min_width(280.0)
                .show(ctx, |ui| {
                    show_inspector(ui, &mut self.state, &self.client);
                });
            show_settings_dialog(ctx, &mut self.state);
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            show_hardware_mockup(ui, &mut self.state, &self.client);
        });
    }
}

fn status_badge(ui: &mut egui::Ui, label: &str, ok: bool) {
    let color = if ok {
        Color32::from_rgb(70, 215, 115)
    } else {
        Color32::from_rgb(220, 120, 75)
    };
    ui.label(RichText::new(format!("● {label}")).color(color).strong());
}

fn unique_name(prefix: &str, existing: &[String]) -> String {
    for i in 1..1000 {
        let candidate = format!("{prefix}_{i}");
        if !existing.contains(&candidate) {
            return candidate;
        }
    }
    format!("{prefix}_new")
}

fn rename_bank_in_profile(state: &mut GuiState, old_name: &str, new_name: &str) {
    if let Some(profile) = state.active_profile_mut() {
        for bank in &mut profile.banks {
            if bank.name == old_name {
                bank.name = new_name.to_string();
            }
            for pad in &mut bank.pads {
                if let lkmini_core::config::PadAction::BankSelect { target_bank, .. } =
                    &mut pad.action
                {
                    if target_bank == old_name {
                        *target_bank = new_name.to_string();
                    }
                }
            }
        }
        if profile.default_bank.as_deref() == Some(old_name) {
            profile.default_bank = Some(new_name.to_string());
        }
        for pb in &mut profile.pot_banks {
            if pb.pad_bank.as_deref() == Some(old_name) {
                pb.pad_bank = Some(new_name.to_string());
            }
        }
        for fb in &mut profile.fader_banks {
            if fb.pad_bank.as_deref() == Some(old_name) {
                fb.pad_bank = Some(new_name.to_string());
            }
        }
        for entry in profile.buttons.values_mut() {
            if let lkmini_core::config::ButtonAction::BankSelect { target_bank } = &mut entry.action
            {
                if target_bank == old_name {
                    *target_bank = new_name.to_string();
                }
            }
        }
    }
    state.active_bank = new_name.to_string();
}
