//! Chord matching on stored Windows virtual-key codes (the config format),
//! independent of how an OS delivers key events.

use std::sync::atomic::{AtomicU64, Ordering};

pub fn is_vk_satisfied<F>(vk_target: u32, is_down: F) -> bool
where
    F: Fn(u32) -> bool,
{
    match vk_target {
        0x11 => is_down(0x11) || is_down(0xA2) || is_down(0xA3), // Generic Ctrl
        0x10 => is_down(0x10) || is_down(0xA0) || is_down(0xA1), // Generic Shift
        0x12 => is_down(0x12) || is_down(0xA4) || is_down(0xA5), // Generic Alt
        exact => is_down(exact),
    }
}

pub fn is_chord_satisfied<F>(keys: &[u32], is_down: F) -> bool
where
    F: Fn(u32) -> bool,
{
    !keys.is_empty() && keys.iter().all(|&target| is_vk_satisfied(target, &is_down))
}

pub fn key_belongs_to_chord(keys: &[u32], vk: u32) -> bool {
    keys.iter().any(|&target| match target {
        0x11 => vk == 0x11 || vk == 0xA2 || vk == 0xA3,
        0x10 => vk == 0x10 || vk == 0xA0 || vk == 0xA1,
        0x12 => vk == 0x12 || vk == 0xA4 || vk == 0xA5,
        exact => vk == exact,
    })
}


/// Which of the 256 virtual keys are down; lock-free for the hook thread.
pub(crate) struct KeyBitset([AtomicU64; 4]);

impl KeyBitset {
    pub(crate) fn new() -> Self {
        Self([
            AtomicU64::new(0),
            AtomicU64::new(0),
            AtomicU64::new(0),
            AtomicU64::new(0),
        ])
    }

    pub(crate) fn set(&self, vk: u32) {
        if vk < 256 {
            let word = (vk / 64) as usize;
            let bit = 1_u64 << (vk % 64);
            self.0[word].fetch_or(bit, Ordering::SeqCst);
        }
    }

    pub(crate) fn clear(&self, vk: u32) {
        if vk < 256 {
            let word = (vk / 64) as usize;
            let bit = 1_u64 << (vk % 64);
            self.0[word].fetch_and(!bit, Ordering::SeqCst);
        }
    }

    pub(crate) fn clear_and_was_set(&self, vk: u32) -> bool {
        if vk >= 256 {
            return false;
        }
        let word = (vk / 64) as usize;
        let bit = 1_u64 << (vk % 64);
        let prev = self.0[word].fetch_and(!bit, Ordering::SeqCst);
        (prev & bit) != 0
    }

    pub(crate) fn is_down(&self, vk: u32) -> bool {
        if vk >= 256 {
            return false;
        }
        let word = (vk / 64) as usize;
        let bit = 1_u64 << (vk % 64);
        (self.0[word].load(Ordering::SeqCst) & bit) != 0
    }

    pub(crate) fn clear_all(&self) {
        for word in &self.0 {
            word.store(0, Ordering::SeqCst);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_key_chord_supports_right_ctrl_plus_right_shift() {
        let chord = vec![0xA3_u32, 0xA1_u32]; // Right Ctrl + Right Shift
        let pressed = KeyBitset::new();

        // Only Right Ctrl -> not satisfied
        pressed.set(0xA3);
        assert!(!is_chord_satisfied(&chord, |k| pressed.is_down(k)));

        // Left Shift + Right Ctrl -> still not satisfied (side-specific!)
        pressed.set(0xA0);
        assert!(!is_chord_satisfied(&chord, |k| pressed.is_down(k)));

        // Add Right Shift -> satisfied
        pressed.set(0xA1);
        assert!(is_chord_satisfied(&chord, |k| pressed.is_down(k)));
        assert!(key_belongs_to_chord(&chord, 0xA3));
        assert!(key_belongs_to_chord(&chord, 0xA1));
        assert!(!key_belongs_to_chord(&chord, 0xA0));

        // Release Right Ctrl -> no longer satisfied
        pressed.clear(0xA3);
        assert!(!is_chord_satisfied(&chord, |k| pressed.is_down(k)));
    }

    #[test]
    fn generic_alt_plus_space_matches_either_alt() {
        let chord = vec![0x12_u32, 0x20_u32]; // Generic Alt + Space
        let pressed = KeyBitset::new();
        pressed.set(0xA4); // Left Alt
        pressed.set(0x20); // Space
        assert!(is_chord_satisfied(&chord, |k| pressed.is_down(k)));
        assert!(key_belongs_to_chord(&chord, 0xA5));
    }
}
