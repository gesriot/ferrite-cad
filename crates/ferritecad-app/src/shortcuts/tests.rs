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
    .plain(false)
}

#[test]
fn view_keys_accept_shift_but_no_command_modifier_or_text_focus() {
    use Requested::*;
    use Shortcut::{Look, View};
    use StandardView::*;
    for (text, code, expected) in [
        ("a", KeyA, View(FrameScene)),
        ("v", KeyV, View(Hide)),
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
        Some(Shortcut::Command('f'))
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

#[test]
fn command_keys_obey_focus_modifiers_and_sketch_scope() {
    for (letter, code, russian, sketch) in [
        ('e', KeyE, "у", false),
        ('r', KeyR, "к", false),
        ('f', KeyF, "а", false),
        ('h', KeyH, "р", false),
        ('m', KeyM, "ь", false),
        ('k', KeyK, "л", false),
        ('w', KeyW, "ц", false),
        ('x', KeyX, "ч", false),
        ('p', KeyP, "з", true),
        ('g', KeyG, "п", true),
        ('h', KeyH, "р", true),
        ('e', KeyE, "у", true),
        ('c', KeyC, "с", false),
        ('s', KeyS, "ы", false),
        ('s', KeyS, "ы", true),
        ('l', KeyL, "д", true),
        ('r', KeyR, "к", true),
        ('c', KeyC, "с", true),
        ('a', KeyA, "ф", true),
        ('d', KeyD, "в", true),
        ('t', KeyT, "е", true),
        ('o', KeyO, "щ", true),
        ('x', KeyX, "ч", true),
    ] {
        for text in [letter.to_string(), russian.to_owned()] {
            let press = |modifiers, claimed| {
                Stroke {
                    logical: &Key::Character(text.as_str().into()),
                    physical: code.into(),
                    text: Some(&text),
                    modifiers,
                    claimed,
                }
                .plain(sketch)
            };
            assert_eq!(press(Mods::empty(), false), Some(Shortcut::Command(letter)));
            assert_eq!(press(Mods::empty(), true), None);
            for modifier in [Mods::CONTROL, Mods::ALT, Mods::SUPER] {
                assert_eq!(press(modifier, false), None);
            }
        }
    }
    assert_eq!(
        view(&Key::Character("F".into()), KeyF, Mods::SHIFT, false),
        Some(Shortcut::View(Requested::FrameSelection))
    );
    assert_eq!(
        view(&Key::Character(",".into()), Slash, Mods::SHIFT, false),
        Some(Shortcut::Command('?'))
    );
    assert_eq!(
        view(&Key::Character("?".into()), Slash, Mods::SHIFT, false),
        Some(Shortcut::Command('?'))
    );
}
