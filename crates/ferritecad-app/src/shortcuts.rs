// SPDX-License-Identifier: MIT
//! Resolve each key press once, before dispatch to a window action or the camera.

use super::{
    DocumentCommand, Requested, document_command, named_view, requested, sessions::Sessions,
    tabs::Tabs,
};
use ferritecad_viewport::StandardView;
use winit::keyboard::{Key, KeyCode, ModifiersState, PhysicalKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shortcut {
    Document(DocumentCommand),
    Command(char),
    View(Requested),
    Look(StandardView),
}

pub(super) struct Stroke<'a> {
    pub logical: &'a Key,
    pub physical: PhysicalKey,
    pub text: Option<&'a str>,
    pub modifiers: ModifiersState,
    pub claimed: bool,
}

impl Stroke<'_> {
    pub(super) fn resolve(
        &self,
        tabs: &Tabs,
        confirming: bool,
        sketch: bool,
        can_open: bool,
        can_leave: bool,
        sessions: &Sessions,
    ) -> Option<Shortcut> {
        if tabs.closing_form() || tabs.quitting() || confirming {
            return None;
        }
        if let Some(command) = document_command(
            self.logical,
            self.physical,
            self.text,
            self.modifiers,
            self.claimed,
        ) {
            let enabled = match command {
                DocumentCommand::Open => can_open,
                DocumentCommand::New => can_leave,
                DocumentCommand::Close => can_leave && sessions.has_session(),
                _ => true,
            };
            return enabled.then_some(Shortcut::Document(command));
        }
        // egui-winit suppresses text for a primary-modifier chord. Only
        // this exact modifier may look through a focused value field.
        let primary = if cfg!(target_os = "macos") {
            ModifiersState::SUPER
        } else {
            ModifiersState::CONTROL
        };
        if self.modifiers == primary
            && let Some(digit @ '1'..='7') = symbol(self.logical, self.physical)
        {
            return named_view(&Key::Character(digit.to_string().into())).map(Shortcut::Look);
        }
        self.plain(sketch)
    }

    fn plain(&self, sketch: bool) -> Option<Shortcut> {
        let mods = self.modifiers;
        if self.claimed || mods.control_key() || mods.super_key() || mods.alt_key() {
            return None;
        }
        let key = match self.logical {
            Key::Named(winit::keyboard::NamedKey::Home) => self.logical.clone(),
            Key::Character(s) if s == "?" => return Some(Shortcut::Command('?')),
            _ => {
                if mods.shift_key()
                    && self.physical == PhysicalKey::Code(KeyCode::Slash)
                    && !matches!(self.logical, Key::Character(s) if ascii(s).is_some())
                {
                    return Some(Shortcut::Command('?'));
                }
                let c = symbol(self.logical, self.physical)?;
                if mods.shift_key()
                    && let Some(view) =
                        requested(&Key::Character(format!("Shift+{c}").into()), false)
                {
                    return Some(Shortcut::View(view));
                }
                if !mods.shift_key()
                    && (c == 's'
                        || if sketch {
                            super::sketch_mode::has_key(c)
                        } else {
                            super::commands::bar::has_key(c) || c == 'x'
                        })
                {
                    return Some(Shortcut::Command(c));
                }
                Key::Character(c.to_string().into())
            }
        };
        requested(&key, false)
            .map(Shortcut::View)
            .or_else(|| named_view(&key).map(Shortcut::Look))
    }
}

pub(super) fn document_letter(
    logical: &Key,
    physical: PhysicalKey,
    text: Option<&str>,
) -> Option<char> {
    // macOS provides the layout's Command mapping. On other platforms Ctrl
    // can turn the text into a control character.
    if cfg!(target_os = "macos")
        && let Some(text) = text
    {
        return ascii(text)
            .filter(char::is_ascii_alphabetic)
            .or_else(|| position(physical));
    }
    symbol(logical, physical)
}

fn ascii(text: &str) -> Option<char> {
    match text.as_bytes() {
        [byte] if byte.is_ascii_alphanumeric() => Some(char::from(byte.to_ascii_lowercase())),
        _ => None,
    }
}

fn symbol(logical: &Key, physical: PhysicalKey) -> Option<char> {
    if let Key::Character(text) = logical
        && let Some(c) = ascii(text)
    {
        return Some(c);
    }
    position(physical)
}

/// Only positions with a shortcut need a fallback.
fn position(physical: PhysicalKey) -> Option<char> {
    let PhysicalKey::Code(code) = physical else {
        return None;
    };
    Some(match code {
        KeyCode::KeyA => 'a',
        KeyCode::KeyC => 'c',
        KeyCode::KeyD => 'd',
        KeyCode::KeyE => 'e',
        KeyCode::KeyF => 'f',
        KeyCode::KeyH => 'h',
        KeyCode::KeyI => 'i',
        KeyCode::KeyK => 'k',
        KeyCode::KeyL => 'l',
        KeyCode::KeyM => 'm',
        KeyCode::KeyN => 'n',
        KeyCode::KeyO => 'o',
        KeyCode::KeyP => 'p',
        KeyCode::KeyG => 'g',
        KeyCode::KeyR => 'r',
        KeyCode::KeyS => 's',
        KeyCode::KeyT => 't',
        KeyCode::KeyU => 'u',
        KeyCode::KeyV => 'v',
        KeyCode::KeyW => 'w',
        KeyCode::KeyX => 'x',
        KeyCode::KeyY => 'y',
        KeyCode::KeyZ => 'z',
        KeyCode::Digit1 => '1',
        KeyCode::Digit2 => '2',
        KeyCode::Digit3 => '3',
        KeyCode::Digit4 => '4',
        KeyCode::Digit5 => '5',
        KeyCode::Digit6 => '6',
        KeyCode::Digit7 => '7',
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
