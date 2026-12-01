//! "Ctrl held, C pressed twice", recognised from a stream of key events, with DeepL's rules
//! (DefaultShortcutTracker): the second press must come within 1000 ms of the first, the first C must
//! be released in between, and Alt, Shift or Win cancel it. Pure logic, tested without keystrokes.

pub const WINDOW_MS: u64 = 1000;

const VK_C: u16 = 0x43;
const VK_INSERT: u16 = 0x2D;

#[derive(Clone, Copy, Default, Debug)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub win: bool,
    pub shift: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Press {
    /// A lone copy press: the owner may be about to press again.
    First,
    /// The second press completed the gesture; carries the time of the first one.
    Gesture { first: u64 },
}

#[derive(Default)]
pub struct Detector {
    first_press: Option<u64>,
    copy_key_held: bool,
}

impl Detector {
    pub fn on_key(&mut self, vk: u16, down: bool, mods: Modifiers, now: u64) -> Option<Press> {
        // 0xFF is a filler that Raw Input adds to some multi-byte keys.
        if is_modifier(vk) || vk == 0xFF || vk == 0 {
            return None;
        }
        let copy_key = vk == VK_C || (vk == VK_INSERT && !mods.shift);
        if !copy_key {
            if down {
                self.first_press = None;
            }
            return None;
        }
        if !down {
            self.copy_key_held = false;
            return None;
        }
        // Auto-repeat sends more "down" events without an "up" in between.
        if self.copy_key_held {
            return None;
        }
        self.copy_key_held = true;

        if !mods.ctrl || mods.alt || mods.win || mods.shift {
            self.first_press = None;
            return None;
        }
        match self.first_press.take() {
            Some(first) if now.saturating_sub(first) <= WINDOW_MS => Some(Press::Gesture { first }),
            _ => {
                self.first_press = Some(now);
                Some(Press::First)
            }
        }
    }
}

fn is_modifier(vk: u16) -> bool {
    matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: Modifiers = Modifiers { ctrl: true, alt: false, win: false, shift: false };
    const NONE: Modifiers = Modifiers { ctrl: false, alt: false, win: false, shift: false };
    const CTRL_SHIFT: Modifiers = Modifiers { ctrl: true, alt: false, win: false, shift: true };

    fn hits(events: &[(u16, bool, Modifiers, u64)]) -> usize {
        let mut detector = Detector::default();
        events
            .iter()
            .filter(|(vk, down, mods, at)| matches!(detector.on_key(*vk, *down, *mods, *at), Some(Press::Gesture { .. })))
            .count()
    }

    #[test]
    fn two_presses_with_ctrl_held() {
        assert_eq!(hits(&[(0x11, true, CTRL, 0), (VK_C, true, CTRL, 10), (VK_C, false, CTRL, 60),
            (VK_C, true, CTRL, 200), (VK_C, false, CTRL, 250)]), 1);
    }

    #[test]
    fn first_press_is_reported_for_warming_up() {
        let mut detector = Detector::default();
        assert_eq!(detector.on_key(VK_C, true, CTRL, 0), Some(Press::First));
        assert_eq!(detector.on_key(VK_C, false, CTRL, 30), None);
        assert_eq!(detector.on_key(VK_C, true, CTRL, 120), Some(Press::Gesture { first: 0 }));
    }

    #[test]
    fn ctrl_released_between_presses() {
        assert_eq!(hits(&[(VK_C, true, CTRL, 0), (VK_C, false, CTRL, 40), (0x11, false, NONE, 50),
            (0x11, true, CTRL, 150), (VK_C, true, CTRL, 200)]), 1);
    }

    #[test]
    fn too_slow_or_auto_repeat_or_other_key() {
        assert_eq!(hits(&[(VK_C, true, CTRL, 0), (VK_C, false, CTRL, 50), (VK_C, true, CTRL, 1100)]), 0);
        assert_eq!(hits(&[(VK_C, true, CTRL, 0), (VK_C, true, CTRL, 90), (VK_C, true, CTRL, 130)]), 0);
        assert_eq!(hits(&[(VK_C, true, CTRL, 0), (VK_C, false, CTRL, 40), (0x56, true, CTRL, 90),
            (0x56, false, CTRL, 120), (VK_C, true, CTRL, 180)]), 0);
    }

    #[test]
    fn three_presses_make_one_gesture() {
        assert_eq!(hits(&[(VK_C, true, CTRL, 0), (VK_C, false, CTRL, 30), (VK_C, true, CTRL, 100),
            (VK_C, false, CTRL, 130), (VK_C, true, CTRL, 200)]), 1);
    }

    #[test]
    fn needs_ctrl_and_nothing_else() {
        assert_eq!(hits(&[(VK_C, true, NONE, 0), (VK_C, false, NONE, 40), (VK_C, true, NONE, 90)]), 0);
        assert_eq!(hits(&[(VK_C, true, CTRL_SHIFT, 0), (VK_C, false, CTRL_SHIFT, 40),
            (VK_C, true, CTRL_SHIFT, 90)]), 0);
    }

    #[test]
    fn ctrl_insert_counts_as_copy() {
        assert_eq!(hits(&[(VK_INSERT, true, CTRL, 0), (VK_INSERT, false, CTRL, 40), (VK_INSERT, true, CTRL, 90)]), 1);
    }

    #[test]
    fn filler_key_does_not_break_the_gesture() {
        assert_eq!(hits(&[(VK_C, true, CTRL, 0), (VK_C, false, CTRL, 40), (0xFF, true, CTRL, 60),
            (VK_C, true, CTRL, 90)]), 1);
    }
}
