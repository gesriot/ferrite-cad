// SPDX-License-Identifier: MIT
//! The open documents of the window as a row of tabs (§30O): a name, a `*` while
//! it has unsaved changes, which one is shown, and a close button each. Words and
//! buttons only: what a tab holds, whether it may be shown or closed and what
//! closing asks belong to the window.

/// The close button of every tab.
pub const CLOSE_TAB: &str = "×";

/// One tab, in the words a person reads.
#[derive(Debug, Clone, Copy)]
pub struct TabLabel<'a> {
    /// The window's identity of the tab, handed back when it is pressed. Never a
    /// position: a tab closed in between would shift every position after it.
    pub key: u64,
    /// The document's name (never a path, never a private file).
    pub name: &'a str,
    pub description: &'a str,
    pub dirty: bool,
    /// The tab whose document is on screen.
    pub active: bool,
}

/// Why the tab buttons are disabled. Only a lasting operation needs a row of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabBlock<'a> {
    Operation(&'a str),
    Gesture,
}

/// What the row shows this frame.
#[derive(Debug, Clone, Copy)]
pub struct TabStrip<'a> {
    pub tabs: &'a [TabLabel<'a>],
    /// `Err` holds why another tab cannot be shown or a tab closed now.
    pub available: Result<(), TabBlock<'a>>,
}

/// What was pressed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum TabChoice {
    #[default]
    Waiting,
    /// Show this tab's document.
    Show(u64),
    /// Close this tab (the window asks first when it has unsaved changes).
    Close(u64),
}

/// The text of one tab: its name, marked while unsaved.
pub fn tab_title(label: &TabLabel<'_>) -> String {
    if label.dirty {
        format!("*{}", label.name)
    } else {
        label.name.to_owned()
    }
}
