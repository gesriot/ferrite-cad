// SPDX-License-Identifier: MIT
//! A command has the same name, help and refusal in every width of the window.
mod icons;
pub(crate) mod keys;
mod window;
pub(crate) use icons::Icon;
pub(crate) use window::top;

use crate::language::{Language, Text, phrases, tr};
use egui::{Align2, FontId, Response, Sense, Ui, WidgetInfo, WidgetType, vec2};

/// Font sizes of a caption under an icon and of a name beside one.
const CAPTION: f32 = 11.5;
const CAPTION_COMPACT: f32 = 10.0;
const NAME: f32 = 12.;

fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.fonts_mut(|f| {
        text.split('\n')
            .map(|line| {
                f.layout_no_wrap(
                    line.into(),
                    FontId::proportional(size),
                    egui::Color32::WHITE,
                )
                .size()
                .x
            })
            .fold(0.0_f32, f32::max)
    })
    .ceil()
}

#[derive(Clone, Copy)]
pub(crate) struct Command {
    pub name: Text,
    pub icon: Icon,
    pub help: Text,
    pub key: &'static str,
}

impl Command {
    pub const fn new(name: Text, icon: Icon, help: Text, key: &'static str) -> Self {
        assert!(!name.en.is_empty() && !name.ru.is_empty());
        assert!(!help.en.is_empty() && !help.ru.is_empty());
        Self {
            name,
            icon,
            help,
            key,
        }
    }

    pub(crate) fn matches_key(self, c: char) -> bool {
        self.key.len() == 1 && self.key.as_bytes()[0] as char == c.to_ascii_uppercase()
    }

    /// Single-line caption for tooltips and headings.
    pub(crate) fn caption_inline(self, lang: Language) -> &'static str {
        match lang {
            Language::English => match self.name.en {
                "New sketch…" => "Sketch",
                "Keep solid pieces" => "Keep",
                other => other.trim_end_matches('…'),
            },
            Language::Russian => match self.name.en {
                "New sketch…" => "Эскиз",
                "Keep solid pieces" => "Оставить",
                _ => self.name.ru.trim_end_matches('…'),
            },
        }
    }

    /// Ribbon tile caption; wraps multi-word Russian captions onto two centered lines
    /// so the Model strip keeps the same width breakpoints as English.
    fn caption(self, lang: Language) -> &'static str {
        match lang {
            Language::English => self.caption_inline(lang),
            Language::Russian => match self.name.en {
                "New sketch…" => "Эскиз",
                "Edit sketch…" => "Правка\nэскиза",
                "Sweep…" => "По\nпути",
                "Loft…" => "По\nсечениям",
                "Move faces…" => "Сдвиг\nграней",
                "Delete faces…" => "Удалить\nграни",
                "Keep solid pieces" => "Оставить",
                _ => self.name.ru.trim_end_matches('…'),
            },
        }
    }

    fn width(self, ui: &Ui, lang: Language, compact: bool) -> f32 {
        let font = if compact { CAPTION_COMPACT } else { CAPTION };
        let pad = if compact { 4. } else { 6. };
        let min = if compact { 26. } else { 33. };
        (text_width(ui, self.caption(lang), font) + pad).max(min)
    }

    pub fn button(
        self,
        ui: &mut Ui,
        layout: Tile,
        reason: Option<&str>,
        selected: bool,
        detail: Option<&str>,
    ) -> Response {
        let lang = Language::from_ui(ui);
        let display_name = self.name.get(lang);
        let response = ui.add_enabled(reason.is_none(), |ui: &mut Ui| {
            let (size, label, compact) = match layout {
                Tile::Menu => (vec2(ui.available_width().max(166.), 23.), true, false),
                Tile::Quick => (
                    vec2(text_width(ui, display_name, NAME) + 29., 20.),
                    true,
                    false,
                ),
                Tile::Strip(width, caption, compact) => (
                    vec2(width, if compact { 42. } else { 36. }),
                    caption,
                    compact,
                ),
            };
            let (rect, r) = ui.allocate_exact_size(size, Sense::click());
            r.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), display_name)
            });
            let visuals = ui.style().interact_selectable(&r, selected);
            let fg = visuals.fg_stroke.color;
            let accent = ui.visuals().hyperlink_color;
            let p = ui.painter();
            if r.hovered() || r.has_focus() || selected || r.is_pointer_button_down_on() {
                p.rect(
                    rect,
                    4.,
                    visuals.weak_bg_fill,
                    visuals.bg_stroke,
                    egui::StrokeKind::Inside,
                );
            }
            if r.has_focus() {
                p.rect_stroke(rect, 4., (1., accent), egui::StrokeKind::Inside);
            }
            let (center, side) = match layout {
                Tile::Strip(_, true, true) => (rect.center_top() + vec2(0., 9.0), 16.5),
                Tile::Strip(_, true, false) => (rect.center_top() + vec2(0., 11.), 20.),
                Tile::Strip(_, false, _) => (rect.center(), 20.),
                _ => (rect.left_center() + vec2(11., 0.), 16.),
            };
            self.icon.paint(p, center, side, fg, accent);
            if label {
                match layout {
                    Tile::Strip(..) => {
                        let text = self.caption(lang);
                        let font = if compact { CAPTION_COMPACT } else { CAPTION };
                        if let Some((top, bottom)) = text.split_once('\n') {
                            let line_h = font;
                            let y = rect.bottom() - 2. * line_h - 1.5;
                            p.text(
                                egui::pos2(rect.center().x, y),
                                Align2::CENTER_TOP,
                                top,
                                FontId::proportional(font),
                                fg,
                            );
                            p.text(
                                egui::pos2(rect.center().x, y + line_h),
                                Align2::CENTER_TOP,
                                bottom,
                                FontId::proportional(font),
                                fg,
                            );
                        } else if compact {
                            p.text(
                                egui::pos2(rect.center().x, rect.bottom() - 6.5),
                                Align2::CENTER_BOTTOM,
                                text,
                                FontId::proportional(font),
                                fg,
                            );
                        } else {
                            p.text(
                                rect.center_bottom(),
                                Align2::CENTER_BOTTOM,
                                text,
                                FontId::proportional(font),
                                fg,
                            );
                        }
                    }
                    _ => {
                        p.text(
                            rect.left_center() + vec2(23., 0.),
                            Align2::LEFT_CENTER,
                            display_name,
                            FontId::proportional(NAME),
                            fg,
                        );
                    }
                }
            }
            r
        });
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new(("top button", self.name.en)), response.rect);
            d.insert_temp(egui::Id::new(("command focus", self.name.en)), response.id);
        });
        if response.contains_pointer() {
            let blocked =
                (!ui.is_enabled()).then_some(tr!(lang, "Answer the open question first."));
            let tip = if response.enabled() {
                egui::Tooltip::for_enabled(&response)
            } else {
                egui::Tooltip::for_disabled(&response)
            };
            tip.width(260.).show(|ui| {
                ui.horizontal(|ui| {
                    ui.strong(self.caption_inline(lang));
                    if !self.key.is_empty() {
                        let key = if lang == Language::Russian && self.key == "Shift+click" {
                            "Shift+щелчок".to_owned()
                        } else {
                            self.key.replace("Primary", ferritecad_ui::SHORTCUT_PRIMARY)
                        };
                        ui.monospace(key);
                    }
                });
                ui.label(self.help.get(lang));
                if let Some(detail) = detail {
                    ui.label(detail);
                }
                if let Some(why) = reason.or(blocked) {
                    ui.separator();
                    ui.label(why);
                }
            });
        }
        response
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Tile {
    /// Width, whether the caption is drawn, and whether compact Russian two-line sizing is active.
    Strip(f32, bool, bool),
    Menu,
    Quick,
}

#[derive(Clone, Copy)]
pub(crate) struct Group<T: 'static>(pub Text, pub &'static [T]);

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Named,
    Icons,
    Menu,
}

fn is_compact<T: Copy>(
    lang: Language,
    groups: &[Group<T>],
    command: &impl Fn(T) -> Command,
) -> bool {
    lang == Language::Russian
        && groups
            .iter()
            .flat_map(|g| g.1)
            .any(|&item| command(item).caption(lang).contains('\n'))
}

/// Whether every command keeps its caption.
pub(crate) fn all_named<T: Copy>(
    ui: &Ui,
    groups: &[Group<T>],
    command: impl Fn(T) -> Command,
) -> bool {
    let lang = Language::from_ui(ui);
    let compact = is_compact(lang, groups, &command);
    let captions = groups.iter().flat_map(|g| g.1);
    let captions: f32 = captions
        .map(|&item| command(item).width(ui, lang, compact))
        .sum();
    captions + 9. * (groups.len() - 1) as f32 <= ui.available_width()
}

/// The strip can keep all labels by using its four-point separators
/// and trimming padding on either side of each caption.
pub(crate) fn compact_captions_fit<T: Copy>(
    ui: &Ui,
    groups: &[Group<T>],
    command: impl Fn(T) -> Command,
) -> bool {
    let lang = Language::from_ui(ui);
    let compact = is_compact(lang, groups, &command);
    let trim = if compact { 1. } else { 2. };
    let captions: f32 = groups
        .iter()
        .flat_map(|g| g.1)
        .map(|&item| command(item).width(ui, lang, compact) - trim)
        .sum();
    captions + 4. * (groups.len() - 1) as f32 <= ui.available_width()
}

/// Preserve the viewport when switching tabs or resizing. The first `named`
/// groups keep their captions: groups behind them turn into menus, the last
/// one first. The menu reuses the actual command widget.
pub(crate) fn strip<T: Copy>(
    ui: &mut Ui,
    named: usize,
    groups: &[Group<T>],
    command: impl Fn(T) -> Command,
    mut draw: impl FnMut(&mut Ui, T, Tile),
) {
    let lang = Language::from_ui(ui);
    let compact = is_compact(lang, groups, &command);
    let row_height = if compact { 56. } else { 48. };
    let count = groups.iter().map(|g| g.1.len()).sum::<usize>();
    let mut widths: Vec<_> = groups
        .iter()
        .flat_map(|g| g.1)
        .map(|&item| command(item).width(ui, lang, compact))
        .collect();
    // Tighten separators before folding the last groups. This keeps the
    // body tools directly accessible beside the extra Create command.
    let separators = (groups.len() - 1) as f32;
    let captions = groups.iter().take(named).map(|g| g.1.len()).sum::<usize>();
    let preferred = widths[..captions].iter().sum::<f32>() + 21. * (count - captions) as f32;
    let gap = if named > 0 && preferred + 9. * separators > ui.available_width() {
        4.
    } else {
        9.
    };
    let room = ui.available_width() - gap * separators;
    // Leave padding on either side of each caption before folding the body
    // tools into a menu.
    if captions > 0 && preferred > room {
        let max_trim = if compact { 1. } else { 2. };
        let trim = ((preferred - room) / captions as f32).ceil().min(max_trim);
        for width in &mut widths[..captions] {
            *width -= trim;
        }
    }
    // Allow adjacent 20-point icons to use their exact width before
    // collapsing the groups into menus on a narrow window.
    let icon_width = (room / count as f32).clamp(20., 21.);
    let mut offset = 0;
    let cost: Vec<_> = groups
        .iter()
        .map(|Group(title, items)| {
            let next = offset + items.len();
            let captions = widths[offset..next].iter().sum::<f32>();
            offset = next;
            let menu = text_width(ui, title.get(lang), NAME) + 16.;
            move |look| match look {
                Look::Named => captions,
                Look::Icons => icon_width * items.len() as f32,
                Look::Menu => menu,
            }
        })
        .collect();
    let mut looks: Vec<_> = (0..groups.len())
        .map(|i| if i < named { Look::Named } else { Look::Icons })
        .collect();
    let spare = |looks: &[Look]| room - looks.iter().zip(&cost).map(|(l, c)| c(*l)).sum::<f32>();
    // Icons that share the row exactly add up to it within rounding.
    let fits = |looks: &[Look]| spare(looks) > -0.01;
    for i in (named..groups.len()).rev() {
        if !fits(&looks) && cost[i](Look::Menu) < cost[i](Look::Icons) {
            looks[i] = Look::Menu;
        }
    }
    // Without room for the first names, return to icons for every group.
    if !fits(&looks) {
        looks.fill(Look::Icons);
    }
    if !fits(&looks) {
        looks.fill(Look::Menu);
    } else {
        // Keep each group's captions together. Give spare room to the leftmost
        // groups first so that drawing tools keep their names as long as possible.
        for i in 0..groups.len() {
            if looks[i] == Look::Icons {
                looks[i] = Look::Named;
                if !fits(&looks) {
                    looks[i] = Look::Icons;
                }
            }
        }
    }
    let extra = (spare(&looks) / count as f32).clamp(0., 12.).floor();
    let mut widths = widths.into_iter();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(0., 0.);
        for (i, Group(title, items)) in groups.iter().enumerate() {
            let group_label = title.get(lang);
            if i > 0 {
                let (rect, _) = ui.allocate_exact_size(vec2(gap, row_height), Sense::hover());
                ui.painter().vline(
                    rect.center().x,
                    rect.y_range().shrink(3.),
                    ui.visuals().widgets.noninteractive.bg_stroke,
                );
            }
            let start = ui.next_widget_position();
            let natural: Vec<_> = widths.by_ref().take(items.len()).collect();
            if looks[i] == Look::Menu {
                let title_text = egui::RichText::new(group_label).size(NAME);
                let menu = ui.menu_button(title_text, |ui| {
                    for &item in *items {
                        draw(ui, item, Tile::Menu);
                    }
                });
                menu.response
                    .on_hover_text(phrases::show_group_commands(lang, group_label));
            } else {
                let captions = looks[i] == Look::Named;
                for (&item, natural) in items.iter().zip(natural) {
                    let width = if captions { natural } else { icon_width };
                    draw(ui, item, Tile::Strip(width + extra, captions, compact));
                }
                let end = ui.next_widget_position();
                let title_y = if compact {
                    start.y + 50.
                } else {
                    start.y + 42.
                };
                ui.painter().text(
                    egui::pos2((start.x + end.x) * 0.5, title_y),
                    Align2::CENTER_CENTER,
                    group_label,
                    FontId::proportional(10.),
                    ui.visuals().weak_text_color(),
                );
            }
        }
        ui.set_min_height(row_height);
    });
}
