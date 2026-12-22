use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::workspace::WorkspaceView;

const CONTEXT: &str = "BibleOwnCommandPalette";

gpui_kit::actions!(bibleown_command_palette, [PaletteUp, PaletteDown]);

#[derive(Debug, Clone, Copy)]
pub enum PaletteCommand {
    VerseJump,
    HistoryBack,
    HistoryForward,
    OpenSettings,
    OpenChains,
    NewReadingTab,
    ToggleDock(gpui_kit::component::dock::DockPlacement),
}

struct PaletteEntry {
    label: &'static str,
    icon: assets::IconName,
    keywords: &'static [&'static str],
    command: PaletteCommand,
}

thread_local! {static RECENT: Cell<Option<usize>>=const{Cell::new(None)};}
impl PaletteEntry {
    fn display_name(&self) -> &'static str {
        if !crate::mobile::is_mobile_layout() {
            return self.label;
        }
        match self.command {
            PaletteCommand::ToggleDock(gpui_kit::component::dock::DockPlacement::Left) => {
                crate::mobile::text("Разделы", "Sections")
            }
            PaletteCommand::ToggleDock(_) => crate::mobile::text("Контекст", "Context"),
            _ => self.label,
        }
    }
}
const ENTRIES: &[PaletteEntry] = &[
    PaletteEntry {
        label: "Перейти к стиху…",
        icon: assets::IconName::BookOpenText,
        keywords: &["go", "verse", "jump", "стих", "переход", "ctrl+p"],
        command: PaletteCommand::VerseJump,
    },
    PaletteEntry {
        label: "Новая вкладка чтения",
        icon: assets::IconName::Plus,
        keywords: &[
            "new",
            "tab",
            "reading",
            "вкладка",
            "чтение",
            "новая",
            "ctrl+t",
        ],
        command: PaletteCommand::NewReadingTab,
    },
    PaletteEntry {
        label: "Назад по истории",
        icon: assets::IconName::ArrowLeft,
        keywords: &["history", "back", "назад", "история"],
        command: PaletteCommand::HistoryBack,
    },
    PaletteEntry {
        label: "Вперёд по истории",
        icon: assets::IconName::ArrowRight,
        keywords: &["history", "forward", "вперёд", "история"],
        command: PaletteCommand::HistoryForward,
    },
    PaletteEntry {
        label: "Настройки…",
        icon: assets::IconName::Settings,
        keywords: &["settings", "preferences", "настройки"],
        command: PaletteCommand::OpenSettings,
    },
    PaletteEntry {
        label: "Цепочки",
        icon: assets::IconName::Link,
        keywords: &["chains", "цепочки", "логика", "вывод"],
        command: PaletteCommand::OpenChains,
    },
    PaletteEntry {
        label: "Левая панель",
        icon: assets::IconName::PanelLeft,
        keywords: &["panel", "dock", "библиотека", "заметки", "панель"],
        command: PaletteCommand::ToggleDock(gpui_kit::component::dock::DockPlacement::Left),
    },
    PaletteEntry {
        label: "Правая панель",
        icon: assets::IconName::PanelRight,
        keywords: &["panel", "dock", "словарь", "контекст", "панель"],
        command: PaletteCommand::ToggleDock(gpui_kit::component::dock::DockPlacement::Right),
    },
];

struct PaletteView {
    focus: FocusHandle,
    input: Entity<InputState>,
    matches: Vec<usize>,
    selected: usize,
    workspace: WeakEntity<WorkspaceView>,
    _subscriptions: Vec<Subscription>,
}

impl PaletteView {
    fn new(
        workspace: WeakEntity<WorkspaceView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx
            .new(|cx| InputState::new(window, cx).placeholder(crate::i18n::tr_static("Команда…")));
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
                InputEvent::Change => this.refresh(cx),
                InputEvent::PressEnter { .. } => this.confirm(window, cx),
                _ => {}
            });
        let mut palette = Self {
            focus: cx.focus_handle(),
            input,
            matches: (0..ENTRIES.len()).collect(),
            selected: 0,
            workspace,
            _subscriptions: vec![subscription],
        };
        palette.refresh(cx);
        palette
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let query = bible_domain::normalize::normalize(self.input.read(cx).value().trim());
        let mut ranked: Vec<_> = ENTRIES
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                if crate::mobile::is_mobile_layout()
                    && match entry.command {
                        PaletteCommand::HistoryBack => !crate::navigation::history_can_back(cx),
                        PaletteCommand::HistoryForward => {
                            !crate::navigation::history_can_forward(cx)
                        }
                        _ => false,
                    }
                {
                    return None;
                }
                if query.is_empty() {
                    Some((0, index))
                } else {
                    let searchable = bible_domain::normalize::normalize(&format!(
                        "{} {}",
                        entry.display_name(),
                        entry.keywords.join(" ")
                    ));
                    fuzzy_search::score(&query, &searchable).map(|matched| (matched.score, index))
                }
            })
            .collect();
        if query.is_empty() && crate::mobile::is_mobile_layout() {
            ranked.sort_by_key(|(_, idx)| RECENT.with(|r| r.get() != Some(*idx)));
        }
        if !query.is_empty() {
            ranked.sort_by(|(left_score, left), (right_score, right)| {
                right_score.cmp(left_score).then_with(|| left.cmp(right))
            });
        }
        self.matches = ranked.into_iter().map(|(_, index)| index).collect();
        self.selected = self.selected.min(self.matches.len().saturating_sub(1));
        cx.notify();
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.matches.is_empty() {
            return;
        }
        self.selected =
            (self.selected as isize + delta).rem_euclid(self.matches.len() as isize) as usize;
        cx.notify();
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(&entry_index) = self.matches.get(self.selected) else {
            return;
        };
        if crate::mobile::is_mobile_layout() {
            RECENT.with(|recent| recent.set(Some(entry_index)));
        }
        let command = ENTRIES[entry_index].command;
        window.close_dialog(cx);
        _ = self.workspace.update(cx, |workspace, cx| {
            workspace.execute_command(command, window, cx)
        });
    }
}

impl Focusable for PaletteView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PaletteView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let accent = cx.theme().accent;
        let mut rows = v_flex().w_full().gap_1();
        if self.matches.is_empty() {
            rows = rows.child(
                div()
                    .py_6()
                    .text_sm()
                    .text_color(muted)
                    .text_center()
                    .child(crate::i18n::tr(cx, "Ничего не найдено")),
            );
        }
        for (visible_index, entry_index) in self.matches.iter().copied().enumerate() {
            let entry = &ENTRIES[entry_index];
            let selected = visible_index == self.selected;
            rows = rows.child(
                h_flex()
                    .id(("command-palette-entry", entry_index))
                    .w_full()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .rounded_md()
                    .cursor_pointer()
                    .when(selected, |row| row.bg(accent.opacity(0.15)))
                    .hover(|style| style.bg(accent.opacity(0.1)))
                    .child(Icon::new(entry.icon).small())
                    .child(crate::i18n::tr(cx, entry.display_name()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(index) =
                            this.matches.iter().position(|index| *index == entry_index)
                        {
                            this.selected = index;
                        }
                        this.confirm(window, cx);
                    })),
            );
        }
        v_flex()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &PaletteUp, _, cx| this.move_selection(-1, cx)))
            .on_action(cx.listener(|this, _: &PaletteDown, _, cx| this.move_selection(1, cx)))
            .w_full()
            .gap_2()
            .child(Input::new(&self.input))
            .child(
                div()
                    .id("command-list")
                    .max_h(px(384.))
                    .overflow_y_scroll()
                    .child(rows),
            )
    }
}

pub fn open(window: &mut Window, cx: &mut App, view: WeakEntity<WorkspaceView>) {
    cx.bind_keys([
        KeyBinding::new("up", PaletteUp, Some(CONTEXT)),
        KeyBinding::new("down", PaletteDown, Some(CONTEXT)),
    ]);
    let palette = cx.new(|cx| PaletteView::new(view, window, cx));
    let focus_on_mount = Rc::new(Cell::new(true));
    window.open_dialog(cx, move |dialog, _, _| {
        let palette = palette.clone();
        let focus_on_mount = focus_on_mount.clone();
        dialog
            .close_button(false)
            .p_0()
            .width(px(480.))
            .content(move |content, window, cx| {
                if focus_on_mount.replace(false) {
                    let palette = palette.clone();
                    window.defer(cx, move |window, cx| {
                        palette
                            .read(cx)
                            .input
                            .read(cx)
                            .focus_handle(cx)
                            .focus(window, cx);
                    });
                }
                content.p_3().child(palette.clone())
            })
    });
}
