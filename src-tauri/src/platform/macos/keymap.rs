//! Translates macOS hardware virtual keycodes (`CGKeyCode` / HIToolbox `kVK_*`)
//! to the canonical Windows VK codes stored in NeatSay's config format.

/// macOS `kVK_*` keycodes we need directly (e.g. copy Cmd+C, paste Cmd+V, Right Shift).
pub const KVK_ANSI_C: u16 = 0x08;
pub const KVK_ANSI_V: u16 = 0x09;
pub const KVK_COMMAND: u16 = 0x37;
pub const KVK_RIGHT_COMMAND: u16 = 0x36;
pub const KVK_SHIFT: u16 = 0x38;
pub const KVK_CAPS_LOCK: u16 = 0x39;
pub const KVK_OPTION: u16 = 0x3A;
pub const KVK_CONTROL: u16 = 0x3B;
pub const KVK_RIGHT_SHIFT: u16 = 0x3C;
pub const KVK_RIGHT_OPTION: u16 = 0x3D;
pub const KVK_RIGHT_CONTROL: u16 = 0x3E;

/// Canonical VK codes for modifiers.
pub const VK_SHIFT_L: u32 = 0xA0;
pub const VK_SHIFT_R: u32 = 0xA1;
pub const VK_CTRL_L: u32 = 0xA2;
pub const VK_CTRL_R: u32 = 0xA3;
pub const VK_ALT_L: u32 = 0xA4;
pub const VK_ALT_R: u32 = 0xA5;
pub const VK_WIN_L: u32 = 0x5B;
pub const VK_WIN_R: u32 = 0x5C;
pub const VK_ESCAPE: u32 = 0x1B;

/// Maps a macOS `CGKeyCode` (`kVK_*`) to the canonical VK code used by `hotkey_logic`.
pub fn mac_keycode_to_vk(keycode: u16) -> Option<u32> {
    let vk = match keycode {
        // Letters (ANSI layout)
        0x00 => 0x41, // A
        0x0B => 0x42, // B
        0x08 => 0x43, // C
        0x02 => 0x44, // D
        0x0E => 0x45, // E
        0x03 => 0x46, // F
        0x05 => 0x47, // G
        0x04 => 0x48, // H
        0x22 => 0x49, // I
        0x26 => 0x4A, // J
        0x28 => 0x4B, // K
        0x25 => 0x4C, // L
        0x2E => 0x4D, // M
        0x2D => 0x4E, // N
        0x1F => 0x4F, // O
        0x23 => 0x50, // P
        0x0C => 0x51, // Q
        0x0F => 0x52, // R
        0x01 => 0x53, // S
        0x11 => 0x54, // T
        0x20 => 0x55, // U
        0x09 => 0x56, // V
        0x0D => 0x57, // W
        0x07 => 0x58, // X
        0x10 => 0x59, // Y
        0x06 => 0x5A, // Z

        // Main-row digits (0-9)
        0x1D => 0x30, // 0
        0x12 => 0x31, // 1
        0x13 => 0x32, // 2
        0x14 => 0x33, // 3
        0x15 => 0x34, // 4
        0x17 => 0x35, // 5
        0x16 => 0x36, // 6
        0x1A => 0x37, // 7
        0x1C => 0x38, // 8
        0x19 => 0x39, // 9

        // Function keys F1-F12
        0x7A => 0x70, // F1
        0x78 => 0x71, // F2
        0x63 => 0x72, // F3
        0x76 => 0x73, // F4
        0x60 => 0x74, // F5
        0x61 => 0x75, // F6
        0x62 => 0x76, // F7
        0x64 => 0x77, // F8
        0x65 => 0x78, // F9
        0x6D => 0x79, // F10
        0x67 => 0x7A, // F11
        0x6F => 0x7B, // F12

        // Modifiers (side-specific)
        KVK_SHIFT => VK_SHIFT_L,
        KVK_RIGHT_SHIFT => VK_SHIFT_R,
        KVK_CONTROL => VK_CTRL_L,
        KVK_RIGHT_CONTROL => VK_CTRL_R,
        KVK_OPTION => VK_ALT_L,
        KVK_RIGHT_OPTION => VK_ALT_R,
        KVK_COMMAND => VK_WIN_L,
        KVK_RIGHT_COMMAND => VK_WIN_R,

        // Special / punctuation
        0x31 => 0x20, // Space
        0x30 => 0x09, // Tab
        0x24 => 0x0D, // Return
        0x33 => 0x08, // Delete (Backspace)
        0x35 => VK_ESCAPE,
        KVK_CAPS_LOCK => 0x14,
        0x32 => 0xC0, // Grave / Backquote `
        0x1B => 0xBD, // Minus -
        0x18 => 0xBB, // Equal =
        0x21 => 0xDB, // LeftBracket [
        0x1E => 0xDD, // RightBracket ]
        0x2A => 0xDC, // Backslash \
        0x29 => 0xBA, // Semicolon ;
        0x27 => 0xDE, // Quote '
        0x2B => 0xBC, // Comma ,
        0x2F => 0xBE, // Period .
        0x2C => 0xBF, // Slash /
        0x75 => 0x2E, // Forward Delete
        0x73 => 0x24, // Home
        0x77 => 0x23, // End
        0x74 => 0x21, // PageUp
        0x79 => 0x22, // PageDown
        0x7B => 0x25, // Left Arrow
        0x7E => 0x26, // Up Arrow
        0x7C => 0x27, // Right Arrow
        0x7D => 0x28, // Down Arrow

        _ => return None,
    };
    Some(vk)
}

/// Inverse mapping for querying live hardware key state via `CGEventSourceKeyState`.
pub fn vk_to_mac_keycode(vk: u32) -> Option<u16> {
    let kc = match vk {
        VK_SHIFT_L => KVK_SHIFT,
        VK_SHIFT_R => KVK_RIGHT_SHIFT,
        VK_CTRL_L => KVK_CONTROL,
        VK_CTRL_R => KVK_RIGHT_CONTROL,
        VK_ALT_L => KVK_OPTION,
        VK_ALT_R => KVK_RIGHT_OPTION,
        VK_WIN_L => KVK_COMMAND,
        VK_WIN_R => KVK_RIGHT_COMMAND,
        0x20 => 0x31, // Space
        0x09 => 0x30, // Tab
        0x14 => KVK_CAPS_LOCK,
        VK_ESCAPE => 0x35,
        0xC0 => 0x32, // `
        0x41 => 0x00,
        0x42 => 0x0B,
        0x43 => 0x08,
        0x44 => 0x02,
        0x45 => 0x0E,
        0x46 => 0x03,
        0x47 => 0x05,
        0x48 => 0x04,
        0x49 => 0x22,
        0x4A => 0x26,
        0x4B => 0x28,
        0x4C => 0x25,
        0x4D => 0x2E,
        0x4E => 0x2D,
        0x4F => 0x1F,
        0x50 => 0x23,
        0x51 => 0x0C,
        0x52 => 0x0F,
        0x53 => 0x01,
        0x54 => 0x11,
        0x55 => 0x20,
        0x56 => 0x09,
        0x57 => 0x0D,
        0x58 => 0x07,
        0x59 => 0x10,
        0x5A => 0x06,
        0x30 => 0x1D,
        0x31 => 0x12,
        0x32 => 0x13,
        0x33 => 0x14,
        0x34 => 0x15,
        0x35 => 0x17,
        0x36 => 0x16,
        0x37 => 0x1A,
        0x38 => 0x1C,
        0x39 => 0x19,
        0x70 => 0x7A,
        0x71 => 0x78,
        0x72 => 0x63,
        0x73 => 0x76,
        0x74 => 0x60,
        0x75 => 0x61,
        0x76 => 0x62,
        0x77 => 0x64,
        0x78 => 0x65,
        0x79 => 0x6D,
        0x7A => 0x67,
        0x7B => 0x6F,
        _ => return None,
    };
    Some(kc)
}

/// Checks whether a specific left/right modifier is down given `CGEventFlags`.
/// Uses the device-dependent side bit when present, falling back to the generic mask.
pub fn is_modifier_down_in_flags(keycode: u16, flags: u64) -> Option<bool> {
    let (generic, side) = match keycode {
        KVK_SHIFT => (0x0002_0000u64, 0x0000_0002u64),
        KVK_RIGHT_SHIFT => (0x0002_0000, 0x0000_0004),
        KVK_CONTROL => (0x0004_0000, 0x0000_0001),
        KVK_RIGHT_CONTROL => (0x0004_0000, 0x0000_2000),
        KVK_OPTION => (0x0008_0000, 0x0000_0020),
        KVK_RIGHT_OPTION => (0x0008_0000, 0x0000_0040),
        KVK_COMMAND => (0x0010_0000, 0x0000_0008),
        KVK_RIGHT_COMMAND => (0x0010_0000, 0x0000_0010),
        KVK_CAPS_LOCK => (0x0001_0000, 0),
        _ => return None,
    };
    if side != 0 && (flags & (side | generic)) != 0 {
        // On real HID events macOS sets both the generic mask and the side bit.
        // If any side bit for this modifier family is set, trust the exact side bit.
        let family_sides = match keycode {
            KVK_SHIFT | KVK_RIGHT_SHIFT => 0x0000_0002 | 0x0000_0004,
            KVK_CONTROL | KVK_RIGHT_CONTROL => 0x0000_0001 | 0x0000_2000,
            KVK_OPTION | KVK_RIGHT_OPTION => 0x0000_0020 | 0x0000_0040,
            KVK_COMMAND | KVK_RIGHT_COMMAND => 0x0000_0008 | 0x0000_0010,
            _ => 0,
        };
        if (flags & family_sides) != 0 {
            return Some((flags & side) != 0);
        }
    }
    Some((flags & generic) != 0)
}

/// Checks whether a canonical modifier VK code (`VK_SHIFT_L`, `VK_ALT_R`, etc.)
/// is active in a `CGEventFlags` bitmask (respecting macOS modifier remapping).
pub fn is_modifier_vk_down_in_flags(vk: u32, flags: u64) -> bool {
    let Some(kc) = vk_to_mac_keycode(vk) else {
        return false;
    };
    is_modifier_down_in_flags(kc, flags).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keycode_roundtrip_for_modifiers_and_common_keys() {
        let cases = [
            (KVK_RIGHT_OPTION, VK_ALT_R),
            (KVK_OPTION, VK_ALT_L),
            (KVK_RIGHT_SHIFT, VK_SHIFT_R),
            (KVK_SHIFT, VK_SHIFT_L),
            (KVK_RIGHT_CONTROL, VK_CTRL_R),
            (KVK_CONTROL, VK_CTRL_L),
            (KVK_COMMAND, VK_WIN_L),
            (KVK_RIGHT_COMMAND, VK_WIN_R),
            (0x31, 0x20), // Space
            (0x35, VK_ESCAPE),
            (0x78, 0x71), // F2
            (0x12, 0x31), // Digit 1
            (0x15, 0x34), // Digit 4
        ];
        for (kc, vk) in cases {
            assert_eq!(mac_keycode_to_vk(kc), Some(vk), "kc={kc:#x}");
            assert_eq!(vk_to_mac_keycode(vk), Some(kc), "vk={vk:#x}");
        }
    }

    #[test]
    fn side_specific_modifier_flags_distinguish_left_and_right() {
        let right_opt_down = 0x0008_0040u64;
        assert_eq!(is_modifier_down_in_flags(KVK_RIGHT_OPTION, right_opt_down), Some(true));
        assert_eq!(is_modifier_down_in_flags(KVK_OPTION, right_opt_down), Some(false));
        assert_eq!(is_modifier_down_in_flags(KVK_RIGHT_OPTION, 0), Some(false));
    }
}
