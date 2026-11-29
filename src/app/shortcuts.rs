//! Mapping configurable shortcuts to egui keys and detecting conflicts.

use crate::app::*;

pub(in crate::app) fn shortcut_hint(
    bindings: &[ShortcutBinding],
    action: ShortcutAction,
) -> String {
    let Some(binding) = bindings.iter().find(|binding| binding.action == action) else {
        return "Unassigned".to_owned();
    };

    let mut parts = Vec::with_capacity(4);
    if binding.ctrl {
        parts.push("Ctrl");
    }
    if binding.shift {
        parts.push("Shift");
    }
    if binding.alt {
        parts.push("Alt");
    }
    parts.push(binding.key.label());
    parts.join("+")
}

pub(in crate::app) fn shortcut_pressed(
    input: &egui::InputState,
    bindings: &[ShortcutBinding],
    action: ShortcutAction,
) -> bool {
    let Some(binding) = bindings.iter().find(|binding| binding.action == action) else {
        return false;
    };
    input.key_pressed(shortcut_key_to_egui(binding.key))
        && input.modifiers.command == binding.ctrl
        && input.modifiers.shift == binding.shift
        && input.modifiers.alt == binding.alt
}

pub(in crate::app) fn shortcut_key_to_egui(key: ShortcutKey) -> egui::Key {
    use ShortcutKey as K;
    match key {
        K::A => egui::Key::A,
        K::B => egui::Key::B,
        K::C => egui::Key::C,
        K::D => egui::Key::D,
        K::E => egui::Key::E,
        K::F => egui::Key::F,
        K::G => egui::Key::G,
        K::H => egui::Key::H,
        K::I => egui::Key::I,
        K::J => egui::Key::J,
        K::K => egui::Key::K,
        K::L => egui::Key::L,
        K::M => egui::Key::M,
        K::N => egui::Key::N,
        K::O => egui::Key::O,
        K::P => egui::Key::P,
        K::Q => egui::Key::Q,
        K::R => egui::Key::R,
        K::S => egui::Key::S,
        K::T => egui::Key::T,
        K::U => egui::Key::U,
        K::V => egui::Key::V,
        K::W => egui::Key::W,
        K::X => egui::Key::X,
        K::Y => egui::Key::Y,
        K::Z => egui::Key::Z,
        K::Num0 => egui::Key::Num0,
        K::Num1 => egui::Key::Num1,
        K::Num2 => egui::Key::Num2,
        K::Num3 => egui::Key::Num3,
        K::Num4 => egui::Key::Num4,
        K::Num5 => egui::Key::Num5,
        K::Num6 => egui::Key::Num6,
        K::Num7 => egui::Key::Num7,
        K::Num8 => egui::Key::Num8,
        K::Num9 => egui::Key::Num9,
        K::F3 => egui::Key::F3,
        K::F4 => egui::Key::F4,
        K::F5 => egui::Key::F5,
        K::F11 => egui::Key::F11,
        K::F12 => egui::Key::F12,
        K::PageDown => egui::Key::PageDown,
        K::PageUp => egui::Key::PageUp,
        K::ArrowLeft => egui::Key::ArrowLeft,
        K::ArrowRight => egui::Key::ArrowRight,
        K::Home => egui::Key::Home,
        K::End => egui::Key::End,
        K::Escape => egui::Key::Escape,
        K::Space => egui::Key::Space,
        K::Tab => egui::Key::Tab,
    }
}

pub(in crate::app) fn find_shortcut_conflict(
    bindings: &[ShortcutBinding],
) -> Option<(ShortcutAction, ShortcutAction)> {
    for (index, left) in bindings.iter().enumerate() {
        for right in bindings.iter().skip(index + 1) {
            if left.key == right.key
                && left.ctrl == right.ctrl
                && left.shift == right.shift
                && left.alt == right.alt
            {
                return Some((left.action, right.action));
            }
        }
    }
    None
}
