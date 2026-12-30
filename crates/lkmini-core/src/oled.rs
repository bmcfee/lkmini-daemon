use std::collections::BTreeMap;

use crate::device::DeviceModel;

/// SysEx command byte to configure or trigger an MK4 OLED target.
pub const OLED_CMD_CONFIG: u8 = 0x04;
/// SysEx command byte to set a text field on an MK4 OLED target.
pub const OLED_CMD_TEXT: u8 = 0x06;

/// First analog fader OLED target (`0x05..=0x0D` for faders `0..=8`).
pub const OLED_TARGET_FADER_START: u8 = 0x05;
/// First rotary encoder OLED target (`0x15..=0x1C` for encoders `0..=7`).
pub const OLED_TARGET_ENCODER_START: u8 = 0x15;
/// Stationary status display target (`0x20`).
pub const OLED_TARGET_STATIC: u8 = 0x20;
/// Global temporary popup display target (`0x21`).
pub const OLED_TARGET_TEMP: u8 = 0x21;

/// Configuration byte to cancel a display target.
pub const OLED_CONFIG_CANCEL: u8 = 0x00;
/// Configuration byte to show/trigger a display target with its current contents.
pub const OLED_CONFIG_SHOW: u8 = 0x7F;
/// 2-line arrangement (Name + Value) with auto-trigger on change and touch (`0x61` = 97).
pub const OLED_CONFIG_TWO_LINE: u8 = 0x61;
/// 3-line arrangement (Title + Name + Value) with auto-trigger on change and touch (`0x62` = 98).
pub const OLED_CONFIG_THREE_LINE: u8 = 0x62;

/// Bit 6 flag on the text field byte that triggers the target display upon receipt.
pub const OLED_TRIGGER_FIELD_OFFSET: u8 = 0x40;
/// Maximum characters displayed cleanly per line on the 128x64 MK4 OLED and MK3 2x16 LCD.
pub const OLED_MAX_LINE_CHARS: usize = 16;

/// MK3 2x16 LCD SysEx command to set default notification text line (`0` or `1`).
pub const MK3_LCD_CMD_DEFAULT: u8 = 0x04;
/// MK3 2x16 LCD SysEx command to set a pot/fader parameter name.
pub const MK3_LCD_CMD_PARAM_NAME: u8 = 0x07;
/// MK3 2x16 LCD SysEx command to set a pot/fader parameter value.
pub const MK3_LCD_CMD_PARAM_VALUE: u8 = 0x08;
/// First MK3 LCD parameter index for pots `0..=7` (`56..=63`).
pub const MK3_LCD_POT_START: u8 = 56;
/// First MK3 LCD parameter index for faders `0..=8` (`80..=88`).
pub const MK3_LCD_FADER_START: u8 = 80;

/// Sanitize and truncate text for MK3 LCD / MK4 OLED (printable ASCII `0x20..=0x7E`, max `max_len`).
pub fn sanitize_oled_text(text: &str, max_len: usize) -> Vec<u8> {
    text.chars()
        .take(max_len)
        .map(|ch| {
            let code = ch as u32;
            if (0x20..=0x7E).contains(&code) {
                code as u8
            } else if matches!(ch, '\r' | '\n' | '\t') {
                b' '
            } else {
                b'?'
            }
        })
        .collect()
}

fn sanitize_oled_string(text: &str) -> String {
    let bytes = sanitize_oled_text(text, OLED_MAX_LINE_CHARS);
    String::from_utf8(bytes).unwrap_or_default()
}

/// Encode an MK4 OLED Configure Display SysEx message (`04h`).
pub fn encode_configure_display(model: DeviceModel, target: u8, config: u8) -> Option<Vec<u8>> {
    if !model.has_oled() {
        return None;
    }
    let header = model.sysex_header()?;
    let mut msg = Vec::with_capacity(header.len() + 4);
    msg.extend_from_slice(&header);
    msg.push(OLED_CMD_CONFIG);
    msg.push(target & 0x7F);
    msg.push(config & 0x7F);
    msg.push(0xF7);
    Some(msg)
}

/// Encode an MK4 OLED Set Text SysEx message (`06h`).
pub fn encode_display_text(
    model: DeviceModel,
    target: u8,
    field: u8,
    text: &str,
    trigger: bool,
) -> Option<Vec<u8>> {
    if !model.has_oled() {
        return None;
    }
    let header = model.sysex_header()?;
    let sanitized = sanitize_oled_text(text, OLED_MAX_LINE_CHARS);
    let field_byte = (field & 0x3F)
        | if trigger {
            OLED_TRIGGER_FIELD_OFFSET
        } else {
            0
        };

    let mut msg = Vec::with_capacity(header.len() + 4 + sanitized.len());
    msg.extend_from_slice(&header);
    msg.push(OLED_CMD_TEXT);
    msg.push(target & 0x7F);
    msg.push(field_byte);
    msg.extend_from_slice(&sanitized);
    msg.push(0xF7);
    Some(msg)
}

/// Encode an MK3 2x16 LCD default line message (`[header..., 0x04, line, text..., 0xF7]`).
pub fn encode_mk3_lcd_line(model: DeviceModel, line: u8, text: &str) -> Option<Vec<u8>> {
    if !model.has_mk3_lcd() {
        return None;
    }
    let header = model.sysex_header()?;
    let sanitized = sanitize_oled_text(text, OLED_MAX_LINE_CHARS);
    let mut msg = Vec::with_capacity(header.len() + 3 + sanitized.len());
    msg.extend_from_slice(&header);
    msg.push(MK3_LCD_CMD_DEFAULT);
    msg.push(line & 0x01);
    msg.extend_from_slice(&sanitized);
    msg.push(0xF7);
    Some(msg)
}

/// Encode an MK3 2x16 LCD parameter name message (`[header..., 0x07, idx, text..., 0xF7]`).
pub fn encode_mk3_lcd_param_name(
    model: DeviceModel,
    control_idx: u8,
    name: &str,
) -> Option<Vec<u8>> {
    if !model.has_mk3_lcd() {
        return None;
    }
    let header = model.sysex_header()?;
    let sanitized = sanitize_oled_text(name, OLED_MAX_LINE_CHARS);
    let mut msg = Vec::with_capacity(header.len() + 3 + sanitized.len());
    msg.extend_from_slice(&header);
    msg.push(MK3_LCD_CMD_PARAM_NAME);
    msg.push(control_idx & 0x7F);
    msg.extend_from_slice(&sanitized);
    msg.push(0xF7);
    Some(msg)
}

/// Encode an MK3 2x16 LCD parameter value message (`[header..., 0x08, idx, text..., 0xF7]`).
pub fn encode_mk3_lcd_param_value(
    model: DeviceModel,
    control_idx: u8,
    value: &str,
) -> Option<Vec<u8>> {
    if !model.has_mk3_lcd() {
        return None;
    }
    let header = model.sysex_header()?;
    let sanitized = sanitize_oled_text(value, OLED_MAX_LINE_CHARS);
    let mut msg = Vec::with_capacity(header.len() + 3 + sanitized.len());
    msg.extend_from_slice(&header);
    msg.push(MK3_LCD_CMD_PARAM_VALUE);
    msg.push(control_idx & 0x7F);
    msg.extend_from_slice(&sanitized);
    msg.push(0xF7);
    Some(msg)
}

fn mk3_lcd_control_index(target: u8) -> Option<u8> {
    if (OLED_TARGET_ENCODER_START..OLED_TARGET_ENCODER_START + 8).contains(&target) {
        Some(MK3_LCD_POT_START + (target - OLED_TARGET_ENCODER_START))
    } else if (OLED_TARGET_FADER_START..OLED_TARGET_FADER_START + 9).contains(&target) {
        Some(MK3_LCD_FADER_START + (target - OLED_TARGET_FADER_START))
    } else {
        None
    }
}

/// Diff-caching hardware display state manager supporting both MK4 OLED and MK3 2x16 LCD.
#[derive(Debug, Clone, Default)]
pub struct OledCache {
    targets: BTreeMap<u8, (u8, Vec<String>)>,
    static_preview: [String; 3],
}

impl OledCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Current 3-line stationary display text for GUI preview.
    pub fn static_lines(&self) -> [String; 3] {
        self.static_preview.clone()
    }

    /// Update a cached display target, emitting only changed SysEx messages.
    ///
    /// Always updates `static_lines()` when `target == OLED_TARGET_STATIC`, even for models
    /// without a screen, so GUI previews stay synchronized.
    pub fn set_target(
        &mut self,
        model: DeviceModel,
        target: u8,
        config: u8,
        lines: &[&str],
        show_immediately: bool,
    ) -> Vec<Vec<u8>> {
        let sanitized: Vec<String> = lines.iter().map(|s| sanitize_oled_string(s)).collect();

        if target == OLED_TARGET_STATIC {
            self.static_preview = [
                sanitized.first().cloned().unwrap_or_default(),
                sanitized.get(1).cloned().unwrap_or_default(),
                sanitized.get(2).cloned().unwrap_or_default(),
            ];
        }

        if model.has_mk3_lcd() {
            return self.set_target_mk3_lcd(model, target, config, sanitized);
        }

        if !model.has_oled() {
            return Vec::new();
        }

        let mut msgs = Vec::new();
        match self.targets.get(&target) {
            Some((prev_cfg, prev_lines))
                if *prev_cfg == config && prev_lines.len() == sanitized.len() =>
            {
                for (idx, (old, new)) in prev_lines.iter().zip(sanitized.iter()).enumerate() {
                    if old != new {
                        if let Some(m) = encode_display_text(model, target, idx as u8, new, false) {
                            msgs.push(m);
                        }
                    }
                }
            }
            _ => {
                if let Some(cfg_msg) = encode_configure_display(model, target, config) {
                    msgs.push(cfg_msg);
                }
                for (idx, line) in sanitized.iter().enumerate() {
                    if let Some(m) = encode_display_text(model, target, idx as u8, line, false) {
                        msgs.push(m);
                    }
                }
            }
        }

        if !msgs.is_empty() {
            if show_immediately {
                if let Some(show_msg) = encode_configure_display(model, target, OLED_CONFIG_SHOW) {
                    msgs.push(show_msg);
                }
            }
            self.targets.insert(target, (config, sanitized));
        }

        msgs
    }

    fn set_target_mk3_lcd(
        &mut self,
        model: DeviceModel,
        target: u8,
        config: u8,
        sanitized: Vec<String>,
    ) -> Vec<Vec<u8>> {
        let mut msgs = Vec::new();
        let prev_lines = self.targets.get(&target).map(|(_, l)| l.clone());

        if target == OLED_TARGET_STATIC {
            let l0 = sanitized.first().map(String::as_str).unwrap_or("");
            let l1 = sanitized.get(1).map(String::as_str).unwrap_or("");
            let prev0 = prev_lines
                .as_ref()
                .and_then(|v| v.first())
                .map(String::as_str);
            let prev1 = prev_lines
                .as_ref()
                .and_then(|v| v.get(1))
                .map(String::as_str);
            if prev0 != Some(l0) {
                if let Some(m) = encode_mk3_lcd_line(model, 0, l0) {
                    msgs.push(m);
                }
            }
            if prev1 != Some(l1) {
                if let Some(m) = encode_mk3_lcd_line(model, 1, l1) {
                    msgs.push(m);
                }
            }
        } else if let Some(ctrl_idx) = mk3_lcd_control_index(target) {
            let name = sanitized.get(1).map(String::as_str).unwrap_or("");
            let val = sanitized.get(2).map(String::as_str).unwrap_or("");
            let prev_name = prev_lines
                .as_ref()
                .and_then(|v| v.get(1))
                .map(String::as_str);
            let prev_val = prev_lines
                .as_ref()
                .and_then(|v| v.get(2))
                .map(String::as_str);
            if prev_name != Some(name) {
                if let Some(m) = encode_mk3_lcd_param_name(model, ctrl_idx, name) {
                    msgs.push(m);
                }
            }
            if prev_val != Some(val) {
                if let Some(m) = encode_mk3_lcd_param_value(model, ctrl_idx, val) {
                    msgs.push(m);
                }
            }
        }

        if !msgs.is_empty() {
            self.targets.insert(target, (config, sanitized));
        }
        msgs
    }

    /// Emit an uncached transient 2-line popup / notification on MK4 OLED or MK3 2x16 LCD.
    pub fn trigger_temp(&self, model: DeviceModel, line1: &str, line2: &str) -> Vec<Vec<u8>> {
        if model.has_mk3_lcd() {
            let mut msgs = Vec::with_capacity(2);
            if let Some(m) = encode_mk3_lcd_line(model, 0, line1) {
                msgs.push(m);
            }
            if let Some(m) = encode_mk3_lcd_line(model, 1, line2) {
                msgs.push(m);
            }
            return msgs;
        }
        if !model.has_oled() {
            return Vec::new();
        }
        let mut msgs = Vec::with_capacity(4);
        if let Some(m) = encode_configure_display(model, OLED_TARGET_TEMP, OLED_CONFIG_TWO_LINE) {
            msgs.push(m);
        }
        if let Some(m) = encode_display_text(model, OLED_TARGET_TEMP, 0, line1, false) {
            msgs.push(m);
        }
        if let Some(m) = encode_display_text(model, OLED_TARGET_TEMP, 1, line2, false) {
            msgs.push(m);
        }
        if let Some(m) = encode_configure_display(model, OLED_TARGET_TEMP, OLED_CONFIG_SHOW) {
            msgs.push(m);
        }
        msgs
    }

    /// Replay all cached display targets (used on reconnect or hotplug recovery).
    pub fn flush_all(&self, model: DeviceModel) -> Vec<Vec<u8>> {
        if model.has_mk3_lcd() {
            let mut msgs = Vec::new();
            for (&target, (_, lines)) in &self.targets {
                if target == OLED_TARGET_STATIC {
                    if let Some(m) = encode_mk3_lcd_line(
                        model,
                        0,
                        lines.first().map(String::as_str).unwrap_or(""),
                    ) {
                        msgs.push(m);
                    }
                    if let Some(m) = encode_mk3_lcd_line(
                        model,
                        1,
                        lines.get(1).map(String::as_str).unwrap_or(""),
                    ) {
                        msgs.push(m);
                    }
                } else if let Some(ctrl_idx) = mk3_lcd_control_index(target) {
                    if let Some(m) = encode_mk3_lcd_param_name(
                        model,
                        ctrl_idx,
                        lines.get(1).map(String::as_str).unwrap_or(""),
                    ) {
                        msgs.push(m);
                    }
                    if let Some(m) = encode_mk3_lcd_param_value(
                        model,
                        ctrl_idx,
                        lines.get(2).map(String::as_str).unwrap_or(""),
                    ) {
                        msgs.push(m);
                    }
                }
            }
            return msgs;
        }
        if !model.has_oled() {
            return Vec::new();
        }
        let mut msgs = Vec::new();
        for (&target, &(config, ref lines)) in &self.targets {
            if let Some(cfg_msg) = encode_configure_display(model, target, config) {
                msgs.push(cfg_msg);
            }
            for (idx, line) in lines.iter().enumerate() {
                if let Some(m) = encode_display_text(model, target, idx as u8, line, false) {
                    msgs.push(m);
                }
            }
            if target == OLED_TARGET_STATIC {
                if let Some(show_msg) = encode_configure_display(model, target, OLED_CONFIG_SHOW) {
                    msgs.push(show_msg);
                }
            }
        }
        msgs
    }

    /// Cancel all cached display targets and clear the cache (used on clean shutdown).
    pub fn clear_all(&mut self, model: DeviceModel) -> Vec<Vec<u8>> {
        let mut msgs = Vec::new();
        if model.has_mk3_lcd() {
            if let Some(m) = encode_mk3_lcd_line(model, 0, " ") {
                msgs.push(m);
            }
            if let Some(m) = encode_mk3_lcd_line(model, 1, " ") {
                msgs.push(m);
            }
        } else if model.has_oled() {
            for &target in self.targets.keys() {
                if let Some(m) = encode_configure_display(model, target, OLED_CONFIG_CANCEL) {
                    msgs.push(m);
                }
            }
            if !self.targets.contains_key(&OLED_TARGET_TEMP) {
                if let Some(m) =
                    encode_configure_display(model, OLED_TARGET_TEMP, OLED_CONFIG_CANCEL)
                {
                    msgs.push(m);
                }
            }
        }
        self.targets.clear();
        msgs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_mini_and_regular_sysex_headers() {
        assert_eq!(
            encode_configure_display(DeviceModel::MiniMk3, OLED_TARGET_STATIC, OLED_CONFIG_SHOW),
            None
        );

        let mini =
            encode_configure_display(DeviceModel::MiniMk4, OLED_TARGET_STATIC, OLED_CONFIG_SHOW)
                .unwrap();
        assert_eq!(
            mini,
            vec![0xF0, 0x00, 0x20, 0x29, 0x02, 0x13, 0x04, 0x20, 0x7F, 0xF7]
        );

        let regular = encode_display_text(DeviceModel::Mk4Full, 0x15, 1, "Cutoff", true).unwrap();
        assert_eq!(
            regular,
            vec![
                0xF0, 0x00, 0x20, 0x29, 0x02, 0x14, 0x06, 0x15, 0x41, b'C', b'u', b't', b'o', b'f',
                b'f', 0xF7
            ]
        );
    }

    #[test]
    fn encodes_mk3_lcd_lines_and_parameter_frames() {
        let line0 = encode_mk3_lcd_line(DeviceModel::Mk3Full, 0, "reaper").unwrap();
        assert_eq!(
            line0,
            vec![
                0xF0, 0x00, 0x20, 0x29, 0x02, 0x0F, 0x04, 0x00, b'r', b'e', b'a', b'p', b'e', b'r',
                0xF7
            ]
        );

        let name88 = encode_mk3_lcd_param_name(DeviceModel::Mk3Full88, 88, "Master").unwrap();
        assert_eq!(
            name88,
            vec![
                0xF0, 0x00, 0x20, 0x29, 0x02, 0x12, 0x07, 88, b'M', b'a', b's', b't', b'e', b'r',
                0xF7
            ]
        );

        let val49 = encode_mk3_lcd_param_value(DeviceModel::Mk3Full, 56, "75%").unwrap();
        assert_eq!(
            val49,
            vec![0xF0, 0x00, 0x20, 0x29, 0x02, 0x0F, 0x08, 56, b'7', b'5', b'%', 0xF7]
        );
    }

    #[test]
    fn sanitizes_and_truncates_oled_text() {
        assert_eq!(
            sanitize_oled_text("Track\t1\nVol ✨ 1234567890", 16),
            b"Track 1 Vol ? 12".to_vec()
        );
    }

    #[test]
    fn cache_suppresses_redundant_writes_and_replays_on_flush() {
        let mut cache = OledCache::new();
        let initial = cache.set_target(
            DeviceModel::MiniMk4,
            OLED_TARGET_STATIC,
            OLED_CONFIG_THREE_LINE,
            &["reaper", "Bank: drums", "Enc: Plugin"],
            true,
        );
        assert_eq!(initial.len(), 5);
        assert_eq!(
            cache.static_lines(),
            [
                "reaper".to_string(),
                "Bank: drums".to_string(),
                "Enc: Plugin".to_string()
            ]
        );

        let noop = cache.set_target(
            DeviceModel::MiniMk4,
            OLED_TARGET_STATIC,
            OLED_CONFIG_THREE_LINE,
            &["reaper", "Bank: drums", "Enc: Plugin"],
            true,
        );
        assert!(noop.is_empty());

        let partial = cache.set_target(
            DeviceModel::MiniMk4,
            OLED_TARGET_STATIC,
            OLED_CONFIG_THREE_LINE,
            &["reaper", "Bank: mixer", "Enc: Plugin"],
            true,
        );
        assert_eq!(partial.len(), 2);
        assert_eq!(
            partial[0],
            encode_display_text(
                DeviceModel::MiniMk4,
                OLED_TARGET_STATIC,
                1,
                "Bank: mixer",
                false
            )
            .unwrap()
        );
        assert_eq!(
            partial[1],
            encode_configure_display(DeviceModel::MiniMk4, OLED_TARGET_STATIC, OLED_CONFIG_SHOW)
                .unwrap()
        );

        assert_eq!(cache.flush_all(DeviceModel::MiniMk4).len(), 5);
        let cleared = cache.clear_all(DeviceModel::MiniMk4);
        assert_eq!(cleared.len(), 2);
        assert!(cache.flush_all(DeviceModel::MiniMk4).is_empty());
    }

    #[test]
    fn cache_handles_mk3_lcd_diffing_and_clear() {
        let mut cache = OledCache::new();
        let init = cache.set_target(
            DeviceModel::Mk3Full,
            OLED_TARGET_STATIC,
            OLED_CONFIG_THREE_LINE,
            &["reaper", "Bank: drums", "Pot: Device"],
            true,
        );
        assert_eq!(init.len(), 2);
        assert!(cache
            .set_target(
                DeviceModel::Mk3Full,
                OLED_TARGET_STATIC,
                OLED_CONFIG_THREE_LINE,
                &["reaper", "Bank: drums", "Pot: Device"],
                true,
            )
            .is_empty());

        let pot0 = cache.set_target(
            DeviceModel::Mk3Full,
            OLED_TARGET_ENCODER_START,
            OLED_CONFIG_THREE_LINE,
            &["Device", "Cutoff", "50%"],
            false,
        );
        assert_eq!(
            pot0,
            vec![
                encode_mk3_lcd_param_name(DeviceModel::Mk3Full, 56, "Cutoff").unwrap(),
                encode_mk3_lcd_param_value(DeviceModel::Mk3Full, 56, "50%").unwrap(),
            ]
        );
        assert_eq!(cache.flush_all(DeviceModel::Mk3Full).len(), 4);
        assert_eq!(cache.clear_all(DeviceModel::Mk3Full).len(), 2);
    }
}
