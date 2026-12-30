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
/// Maximum characters displayed cleanly per line on the 128x64 MK4 OLED.
pub const OLED_MAX_LINE_CHARS: usize = 16;

/// Sanitize and truncate text for the MK4 OLED (printable ASCII `0x20..=0x7E`, max `max_len`).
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

/// Diff-caching MK4 OLED display state manager.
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

    /// Update a cached OLED target, emitting only changed SysEx messages.
    ///
    /// Always updates `static_lines()` when `target == OLED_TARGET_STATIC`, even for models
    /// without an OLED display, so GUI previews stay synchronized.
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

    /// Emit an uncached transient 2-line popup on the global temporary OLED target (`0x21`).
    pub fn trigger_temp(&self, model: DeviceModel, line1: &str, line2: &str) -> Vec<Vec<u8>> {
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

    /// Replay all cached OLED targets (used on reconnect or hotplug recovery).
    pub fn flush_all(&self, model: DeviceModel) -> Vec<Vec<u8>> {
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

    /// Cancel all cached OLED targets and clear the cache (used on clean shutdown).
    pub fn clear_all(&mut self, model: DeviceModel) -> Vec<Vec<u8>> {
        let mut msgs = Vec::new();
        if model.has_oled() {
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
        // Config + 3 text fields + Show = 5 frames
        assert_eq!(initial.len(), 5);
        assert_eq!(
            cache.static_lines(),
            [
                "reaper".to_string(),
                "Bank: drums".to_string(),
                "Enc: Plugin".to_string()
            ]
        );

        // Identical update emits zero frames
        let noop = cache.set_target(
            DeviceModel::MiniMk4,
            OLED_TARGET_STATIC,
            OLED_CONFIG_THREE_LINE,
            &["reaper", "Bank: drums", "Enc: Plugin"],
            true,
        );
        assert!(noop.is_empty());

        // Single changed line emits only that text frame + Show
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

        // Flush replays full state, clear cancels all targets
        assert_eq!(cache.flush_all(DeviceModel::MiniMk4).len(), 5);
        let cleared = cache.clear_all(DeviceModel::MiniMk4);
        assert_eq!(cleared.len(), 2); // static + temp cancel
        assert!(cache.flush_all(DeviceModel::MiniMk4).is_empty());
    }
}
