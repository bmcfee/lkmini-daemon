use std::collections::HashMap;
use std::hash::Hash;

pub use lkmini_core::config::TakeoverMode;
use lkmini_core::protocol::POT_COUNT;

/// Tolerance for exact-match pickup comparison in normalized `[0.0, 1.0]` space.
/// One MIDI step is `1.0 / 127.0 ≈ 0.00787`; `1e-4` safely matches quantized values
/// without matching adjacent steps.
const EXACT_MATCH_EPS: f32 = 1e-4;

/// Per-pot, per-bank soft-takeover state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PotState {
    /// Normalized target value in `[0.0, 1.0]` (from DAW feedback or prior bank state).
    pub target_value: Option<f32>,
    /// Last observed hardware CC value (`0..=127`).
    pub last_hw_value: Option<u8>,
    /// Whether the physical knob has caught up to `target_value`.
    pub caught: bool,
}

impl Default for PotState {
    fn default() -> Self {
        Self::new()
    }
}

impl PotState {
    pub const fn new() -> Self {
        Self {
            target_value: None,
            last_hw_value: None,
            caught: false,
        }
    }

    pub fn with_target(target: f32) -> Self {
        Self {
            target_value: Some(target.clamp(0.0, 1.0)),
            last_hw_value: None,
            caught: false,
        }
    }

    /// Update the DAW-side target value (e.g., from incoming OSC feedback) and decouple pickup.
    pub fn set_target(&mut self, target: f32) {
        self.target_value = Some(target.clamp(0.0, 1.0));
        self.caught = false;
    }

    /// Decouple this pot (e.g., when switching banks/pot modes) and sync the physical knob position.
    pub fn decouple(&mut self, physical_hw: Option<u8>) {
        self.caught = false;
        self.last_hw_value = physical_hw;
    }

    /// Process a hardware CC value (`0..=127`) under `mode`, returning `Some(normalized)`
    /// (`0.0..=1.0`) when an output message should be emitted, or `None` when suppressed.
    pub fn process(&mut self, hw_value: u8, mode: TakeoverMode) -> Option<f32> {
        let hw = hw_value.min(127);
        let curr = f32::from(hw) / 127.0;

        match mode {
            TakeoverMode::PassThrough => {
                self.last_hw_value = Some(hw);
                self.target_value = Some(curr);
                self.caught = true;
                Some(curr)
            }
            TakeoverMode::Pickup => self.process_pickup(hw, curr),
            TakeoverMode::Scale => self.process_scale(hw, curr),
        }
    }

    fn process_pickup(&mut self, hw: u8, curr: f32) -> Option<f32> {
        if self.caught {
            self.last_hw_value = Some(hw);
            self.target_value = Some(curr);
            return Some(curr);
        }

        let Some(target) = self.target_value else {
            self.last_hw_value = Some(hw);
            self.target_value = Some(curr);
            self.caught = true;
            return Some(curr);
        };

        let exact_match = (curr - target).abs() <= EXACT_MATCH_EPS;
        let crossed = self.last_hw_value.is_some_and(|prev_hw| {
            let prev = f32::from(prev_hw) / 127.0;
            (prev < target && curr >= target) || (prev > target && curr <= target)
        });

        self.last_hw_value = Some(hw);

        if exact_match || crossed {
            self.caught = true;
            self.target_value = Some(curr);
            Some(curr)
        } else {
            None
        }
    }

    fn process_scale(&mut self, hw: u8, curr: f32) -> Option<f32> {
        if self.caught {
            self.last_hw_value = Some(hw);
            self.target_value = Some(curr);
            return Some(curr);
        }

        let Some(target) = self.target_value else {
            self.last_hw_value = Some(hw);
            self.target_value = Some(curr);
            self.caught = true;
            return Some(curr);
        };

        let exact_match = (curr - target).abs() <= EXACT_MATCH_EPS;
        let Some(prev_hw) = self.last_hw_value else {
            self.last_hw_value = Some(hw);
            if exact_match {
                self.caught = true;
                self.target_value = Some(curr);
                return Some(curr);
            }
            return None;
        };

        if hw == prev_hw {
            return None;
        }

        let prev = f32::from(prev_hw) / 127.0;
        let crossed = (prev < target && curr >= target) || (prev > target && curr <= target);

        self.last_hw_value = Some(hw);

        if exact_match || crossed {
            self.caught = true;
            self.target_value = Some(curr);
            return Some(curr);
        }

        let new_val = if curr > prev {
            let rem_phys = 1.0 - prev;
            if rem_phys <= f32::EPSILON {
                1.0
            } else {
                let frac = (curr - prev) / rem_phys;
                (target + frac * (1.0 - target)).clamp(0.0, 1.0)
            }
        } else {
            let rem_phys = prev;
            if rem_phys <= f32::EPSILON {
                0.0
            } else {
                let frac = (prev - curr) / rem_phys;
                (target - frac * target).clamp(0.0, 1.0)
            }
        };

        if hw == 0 || hw == 127 || (new_val - curr).abs() <= EXACT_MATCH_EPS {
            self.caught = true;
        }
        self.target_value = Some(new_val);
        Some(new_val)
    }
}

/// Manages soft-takeover states across multiple pot/fader banks while tracking the latest
/// physical position of each hardware control (`N = 8` for pots/encoders, `N = 9` for faders).
#[derive(Debug, Clone)]
pub struct SoftTakeoverEngine<K: Eq + Hash, const N: usize = POT_COUNT> {
    states: HashMap<(K, u8), PotState>,
    physical_hw: [Option<u8>; N],
}

impl<K: Eq + Hash, const N: usize> Default for SoftTakeoverEngine<K, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + Hash, const N: usize> SoftTakeoverEngine<K, N> {
    pub fn new() -> Self {
        Self {
            states: HashMap::new(),
            physical_hw: [None; N],
        }
    }

    /// Process a physical pot movement (`pot` in `0..8`, `hw_value` in `0..=127`) for `bank`.
    pub fn process_hw(
        &mut self,
        bank: K,
        pot: u8,
        hw_value: u8,
        mode: TakeoverMode,
    ) -> Option<f32> {
        let hw = hw_value.min(127);
        let prev_phys = self.physical_hw.get(usize::from(pot)).copied().flatten();
        if let Some(slot) = self.physical_hw.get_mut(usize::from(pot)) {
            *slot = Some(hw);
        }

        let state = self.states.entry((bank, pot)).or_default();
        if state.last_hw_value.is_none() {
            state.last_hw_value = prev_phys;
        }
        state.process(hw, mode)
    }

    /// Apply an external parameter update (e.g., OSC feedback from the DAW) to `(bank, pot)`.
    /// Marks `caught = false` and stores `target` in `[0.0, 1.0]`.
    pub fn update_target(&mut self, bank: K, pot: u8, target: f32) {
        let phys = self.physical_hw.get(usize::from(pot)).copied().flatten();
        let state = self.states.entry((bank, pot)).or_default();
        state.set_target(target);
        state.last_hw_value = phys;
    }

    /// Notify the engine that the active pot/fader mode or pad bank has changed.
    /// Marks every control in `new_bank` as uncaught and syncs its `last_hw_value` to the
    /// current physical positions so stale bank positions never trigger false crossings.
    pub fn on_bank_switch(&mut self, new_bank: &K)
    where
        K: Clone,
    {
        for idx in 0..N as u8 {
            if let Some(state) = self.states.get_mut(&(new_bank.clone(), idx)) {
                state.decouple(self.physical_hw[usize::from(idx)]);
            }
        }
    }

    /// Synchronize an endless encoder directly to an external DAW target (caught = true).
    pub fn sync_external_caught(&mut self, bank: K, idx: u8, target: f32) {
        let clamped = target.clamp(0.0, 1.0);
        let hw = (clamped * 127.0).round().clamp(0.0, 127.0) as u8;
        if let Some(slot) = self.physical_hw.get_mut(usize::from(idx)) {
            *slot = Some(hw);
        }
        let state = self.states.entry((bank, idx)).or_default();
        state.target_value = Some(clamped);
        state.last_hw_value = Some(hw);
        state.caught = true;
    }

    /// Apply a relative encoder delta (e.g. MK4 Transport mode) and return the new normalized value.
    pub fn apply_relative_delta(&mut self, bank: K, idx: u8, delta: i8, step: f32) -> f32 {
        let state = self.states.entry((bank, idx)).or_default();
        let curr = state.target_value.unwrap_or(0.5);
        let next = (curr + f32::from(delta) * step).clamp(0.0, 1.0);
        let hw = (next * 127.0).round().clamp(0.0, 127.0) as u8;
        state.target_value = Some(next);
        state.last_hw_value = Some(hw);
        state.caught = true;
        if let Some(slot) = self.physical_hw.get_mut(usize::from(idx)) {
            *slot = Some(hw);
        }
        next
    }

    /// Clear all per-bank states (e.g., on config hot-reload) while retaining `physical_hw`.
    pub fn clear_banks(&mut self) {
        self.states.clear();
    }

    /// Inspect the `PotState` for `(bank, pot)`, if initialized.
    pub fn state(&self, bank: &K, pot: u8) -> Option<&PotState>
    where
        K: Clone,
    {
        self.states.get(&(bank.clone(), pot))
    }

    /// Record the physical position (`0..=127`) of a hardware pot (`0..8`) without processing
    /// a bank binding (used when a pot is moved while unmapped so bank switches stay accurate).
    pub fn record_physical_hw(&mut self, pot: u8, hw_value: u8) {
        if let Some(slot) = self.physical_hw.get_mut(usize::from(pot)) {
            *slot = Some(hw_value.min(127));
        }
    }

    /// Last known physical value (`0..=127`) of a hardware pot (`0..8`).
    pub fn physical_hw(&self, pot: u8) -> Option<u8> {
        self.physical_hw.get(usize::from(pot)).copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pickup_crossing_from_below() {
        let mut pot = PotState::with_target(0.5);

        assert_eq!(pot.process(20, TakeoverMode::Pickup), None);
        assert!(!pot.caught);
        assert_eq!(pot.process(60, TakeoverMode::Pickup), None);
        assert!(!pot.caught);

        let out = pot.process(64, TakeoverMode::Pickup);
        assert!(out.is_some());
        assert!((out.unwrap() - 64.0 / 127.0).abs() < 1e-6);
        assert!(pot.caught);

        let out2 = pot.process(70, TakeoverMode::Pickup);
        assert!((out2.unwrap() - 70.0 / 127.0).abs() < 1e-6);
    }

    #[test]
    fn pickup_crossing_from_above() {
        let mut pot = PotState::with_target(0.5);

        assert_eq!(pot.process(110, TakeoverMode::Pickup), None);
        assert!(!pot.caught);
        assert_eq!(pot.process(70, TakeoverMode::Pickup), None);
        assert!(!pot.caught);

        let out = pot.process(63, TakeoverMode::Pickup);
        assert!(out.is_some());
        assert!((out.unwrap() - 63.0 / 127.0).abs() < 1e-6);
        assert!(pot.caught);
    }

    #[test]
    fn pickup_exact_match() {
        let target = 64.0 / 127.0;
        let mut pot = PotState::with_target(target);

        let out = pot.process(64, TakeoverMode::Pickup);
        assert!(out.is_some());
        assert!((out.unwrap() - target).abs() < 1e-6);
        assert!(pot.caught);
    }

    #[test]
    fn target_update_decouples_pot() {
        let mut engine: SoftTakeoverEngine<&str> = SoftTakeoverEngine::new();

        assert!(engine
            .process_hw("vol", 0, 20, TakeoverMode::Pickup)
            .is_some());
        assert!(engine.state(&"vol", 0).unwrap().caught);

        engine.update_target("vol", 0, 0.8);
        let st = engine.state(&"vol", 0).unwrap();
        assert!(!st.caught);
        assert!((st.target_value.unwrap() - 0.8).abs() < 1e-6);

        assert_eq!(engine.process_hw("vol", 0, 30, TakeoverMode::Pickup), None);
        assert!(!engine.state(&"vol", 0).unwrap().caught);

        let out = engine.process_hw("vol", 0, 105, TakeoverMode::Pickup);
        assert!(out.is_some());
        assert!(engine.state(&"vol", 0).unwrap().caught);
    }

    #[test]
    fn bank_switching_prevents_jumps_and_false_crossings() {
        let mut engine: SoftTakeoverEngine<&str> = SoftTakeoverEngine::new();

        assert!(engine
            .process_hw("A", 0, 20, TakeoverMode::Pickup)
            .is_some());

        engine.on_bank_switch(&"B");
        assert!(engine
            .process_hw("B", 0, 100, TakeoverMode::Pickup)
            .is_some());

        engine.on_bank_switch(&"A");
        assert!(!engine.state(&"A", 0).unwrap().caught);
        assert_eq!(engine.state(&"A", 0).unwrap().last_hw_value, Some(100));

        assert_eq!(engine.process_hw("A", 0, 102, TakeoverMode::Pickup), None);
        assert!(!engine.state(&"A", 0).unwrap().caught);

        assert_eq!(engine.process_hw("A", 0, 50, TakeoverMode::Pickup), None);
        let out = engine.process_hw("A", 0, 18, TakeoverMode::Pickup);
        assert!(out.is_some());
        assert!(engine.state(&"A", 0).unwrap().caught);
    }

    #[test]
    fn passthrough_always_emits() {
        let mut pot = PotState::with_target(0.9);
        let out = pot.process(10, TakeoverMode::PassThrough);
        assert!((out.unwrap() - 10.0 / 127.0).abs() < 1e-6);
        assert!(pot.caught);
    }

    #[test]
    fn scale_mode_interpolates_smoothly_to_endpoints() {
        let mut pot = PotState::with_target(0.8);
        assert_eq!(pot.process(20, TakeoverMode::Scale), None);
        assert!(!pot.caught);

        let mid = pot.process(73, TakeoverMode::Scale).unwrap();
        assert!(
            mid > 0.8 && mid < 1.0,
            "expected interpolation in (0.8, 1.0), got {mid}"
        );
        assert!(!pot.caught);

        let top = pot.process(127, TakeoverMode::Scale).unwrap();
        assert!((top - 1.0).abs() < 1e-5);
        assert!(pot.caught);
    }

    #[test]
    fn relative_delta_and_external_caught_sync() {
        let mut engine: SoftTakeoverEngine<&str> = SoftTakeoverEngine::new();
        // Starts at 0.5 default when unset
        let v1 = engine.apply_relative_delta("tr", 0, 2, 0.05);
        assert!((v1 - 0.6).abs() < 1e-5);
        assert!(engine.state(&"tr", 0).unwrap().caught);

        // Clamps at 1.0 and 0.0
        let v2 = engine.apply_relative_delta("tr", 0, 20, 0.05);
        assert!((v2 - 1.0).abs() < 1e-5);
        let v3 = engine.apply_relative_delta("tr", 0, -40, 0.05);
        assert!((v3 - 0.0).abs() < 1e-5);

        // External caught sync sets both physical_hw and target_value
        engine.sync_external_caught("pl", 3, 0.5);
        let st = engine.state(&"pl", 3).unwrap();
        assert!(st.caught);
        assert_eq!(st.last_hw_value, Some(64));
        assert_eq!(engine.physical_hw(3), Some(64));
    }

    #[test]
    fn nine_fader_engine_handles_master_fader() {
        let mut faders: SoftTakeoverEngine<&str, 9> = SoftTakeoverEngine::new();
        faders.update_target("vol", 8, 0.8);
        assert_eq!(faders.process_hw("vol", 8, 20, TakeoverMode::Pickup), None);
        let out = faders.process_hw("vol", 8, 105, TakeoverMode::Pickup);
        assert!(out.is_some());
        assert!(faders.state(&"vol", 8).unwrap().caught);
    }
}
