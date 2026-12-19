// SPDX-License-Identifier: MIT
use super::*;
use winit::keyboard::{KeyCode::*, ModifiersState as Mods, NamedKey};

fn view(key: &Key, code: KeyCode, modifiers: Mods, claimed: bool) -> Option<Shortcut> {
    Stroke {
        logical: key,
        physical: code.into(),
        text: None,
        modifiers,
        claimed,
    }
    .view()
}

#[test]
fn view_keys_accept_shift_but_no_command_modifier_or_text_focus() {
    use Requested::*;
    use Shortcut::{Look, View};
    use StandardView::*;
    for (text, code, expected) in [
        ("f", KeyF, View(FrameSelection)),
        ("a", KeyA, View(FrameScene)),
        ("h", KeyH, View(Hide)),
        ("i", KeyI, View(Isolate)),
        ("u", KeyU, View(ShowAll)),
        ("o", KeyO, View(Projection)),
        ("1", Digit1, Look(Front)),
        ("2", Digit2, Look(Back)),
        ("3", Digit3, Look(Left)),
        ("4", Digit4, Look(Right)),
        ("5", Digit5, Look(Top)),
        ("6", Digit6, Look(Bottom)),
        ("7", Digit7, Look(Isometric)),
        ("Home", Home, Look(Isometric)),
    ] {
        let key = if code == Home {
            Key::Named(NamedKey::Home)
        } else {
            Key::Character(text.into())
        };
        for mods in [Mods::empty(), Mods::SHIFT] {
            assert_eq!(view(&key, code, mods, false), Some(expected), "{text}");
            assert_eq!(view(&key, code, mods, true), None, "{text}");
            for blocked in [Mods::CONTROL, Mods::SUPER, Mods::ALT] {
                assert_eq!(
                    view(&key, code, mods | blocked, false),
                    None,
                    "{text} {blocked:?}"
                );
            }
        }
    }
}

#[test]
fn russian_letters_fall_back_to_their_positions() {
    assert_eq!(
        view(&Key::Character("а".into()), KeyF, Mods::empty(), false),
        Some(Shortcut::View(Requested::FrameSelection))
    );
    let primary = if cfg!(target_os = "macos") {
        Mods::SUPER
    } else {
        Mods::CONTROL
    };
    assert_eq!(
        document_command(
            &Key::Character("ы".into()),
            KeyS.into(),
            Some("ы"),
            primary,
            true
        ),
        Some(DocumentCommand::Save)
    );
}

#[test]
fn dvorak_keeps_its_logical_letter_even_on_another_shortcut_position() {
    assert_eq!(
        view(&Key::Character("u".into()), KeyF, Mods::empty(), false),
        Some(Shortcut::View(Requested::ShowAll))
    );
    assert_eq!(
        view(&Key::Character("b".into()), KeyF, Mods::empty(), false),
        None
    );
    let mac = cfg!(target_os = "macos");
    let primary = if mac { Mods::SUPER } else { Mods::CONTROL };
    assert_eq!(
        document_command(
            &Key::Character("n".into()),
            KeyW.into(),
            Some("o"),
            primary,
            true
        ),
        Some(if mac {
            DocumentCommand::Open
        } else {
            DocumentCommand::New
        })
    );
}

#[test]
fn azerty_uses_the_digit_position_for_an_ampersand() {
    assert_eq!(
        view(&Key::Character("&".into()), Digit1, Mods::empty(), false),
        Some(Shortcut::Look(StandardView::Front))
    );
    assert_eq!(
        view(&Key::Character("2".into()), Digit1, Mods::empty(), false),
        Some(Shortcut::Look(StandardView::Back))
    );
}
