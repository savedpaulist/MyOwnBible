use super::*;
use crate::note_markup::{LinkKind, open_link_dialog};
use shell::notes::NoteSummary;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Query {
    range: Range<usize>,
    wiki: bool,
    text: String,
}
#[derive(Clone)]
enum Action {
    Insert(String),
    Picture,
    Draw,
    Verse,
    Web,
    Date,
}
#[derive(Clone)]
struct Choice {
    label: String,
    action: Action,
}
#[derive(Default)]
pub(super) struct Suggestions {
    query: Option<Query>,
    entries: Vec<Choice>,
    selected: usize,
    notes: Option<Vec<NoteSummary>>,
}

fn query(text: &str, caret: usize) -> Option<Query> {
    let before = text.get(..caret)?;
    let line = before.rsplit('\n').next()?;
    let start = before.len() - line.len();
    let (at, wiki) = if let Some(at) = line
        .rfind("[[")
        .filter(|at| !line[*at + 2..].contains(['[', ']', '|']))
    {
        (at, true)
    } else {
        let at = line.rfind('/')?;
        if !line[..at]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace)
            || line[at + 1..].contains(char::is_whitespace)
        {
            return None;
        }
        (at, false)
    };
    let raw = &line[at + if wiki { 2 } else { 1 }..];
    if raw.len() > 256 || line[..at].ends_with('\\') {
        return None;
    }
    if pulldown_cmark::Parser::new(text)
        .into_offset_iter()
        .any(|(e, r)| {
            r.contains(&(start + at))
                && matches!(
                    e,
                    pulldown_cmark::Event::Code(_)
                        | pulldown_cmark::Event::Start(pulldown_cmark::Tag::CodeBlock(_))
                )
        })
    {
        return None;
    }
    let end = if wiki && text[caret..].starts_with("]]") {
        caret + 2
    } else {
        caret
    };
    Some(Query {
        range: start + at..end,
        wiki,
        text: raw.to_lowercase(),
    })
}

fn search(q: &Query, notes: &[NoteSummary], current: &str) -> Vec<Choice> {
    let mut list = vec![];
    if q.wiki {
        for note in notes {
            let path = note.relpath.trim_end_matches(".md");
            if note.relpath == current || path.contains(['[', ']', '|', '\n']) {
                continue;
            }
            if !path.to_lowercase().contains(&q.text)
                && !note.title.to_lowercase().contains(&q.text)
                && !note
                    .aliases
                    .iter()
                    .any(|alias| alias.to_lowercase().contains(&q.text))
            {
                continue;
            }
            let label = path.rsplit('/').next().unwrap_or(path);
            let value = if label == path {
                format!("[[{path}]]")
            } else {
                format!("[[{path}|{label}]]")
            };
            list.push(Choice {
                label: path.to_owned(),
                action: Action::Insert(value),
            });
        }
        list.sort_by_key(|c| {
            (
                !c.label
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_lowercase()
                    .starts_with(&q.text),
                c.label.len(),
            )
        });
    } else {
        for (name, alias, action) in [
            ("Заголовок", "heading", Action::Insert("## ".into())),
            ("Список", "list", Action::Insert("- ".into())),
            ("Задача", "task", Action::Insert("- [ ] ".into())),
            ("Цитата", "quote", Action::Insert("> ".into())),
            ("Дата", "date", Action::Date),
            ("Стих", "verse", Action::Verse),
            ("Заметка", "note", Action::Insert("[[".into())),
            ("Ссылка", "link", Action::Web),
            ("Изображение", "image", Action::Picture),
            ("Рисунок", "draw", Action::Draw),
            ("Разделитель", "divider", Action::Insert("\n---\n".into())),
        ] {
            if name.to_lowercase().contains(&q.text) || alias.contains(&q.text) {
                list.push(Choice {
                    label: crate::i18n::tr_static(name).into(),
                    action,
                });
            }
        }
    }
    list
}

impl Suggestions {
    pub(super) fn visible(&self) -> bool {
        !self.entries.is_empty()
    }
    pub(super) fn invalidate_notes(&mut self) {
        self.notes = None;
    }
    pub(super) fn invalidate(&mut self) {
        self.notes = None;
        self.query = None;
        self.entries.clear();
    }
    pub(super) fn update(&mut self, editor: &EditorState, path: &str, cx: &App) {
        let q = if editor.selected_range().is_empty() && !editor.composing() {
            query(&editor.value(), editor.cursor())
        } else {
            None
        };
        if q == self.query {
            return;
        }
        self.selected = 0;
        self.entries.clear();
        if let Some(q) = &q {
            if q.wiki && self.notes.is_none() {
                self.notes = notes_index(cx).and_then(|n| shell::notes::list_notes(&n).ok());
            }
            self.entries = search(q, self.notes.as_deref().unwrap_or_default(), path);
        }
        self.query = q;
    }
}
impl NoteTab {
    fn accept(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        let Some(choice) = self.suggestions.entries.get(i).cloned() else {
            return;
        };
        let Some(q) = self.suggestions.query.clone() else {
            return;
        };
        let field = editor.read(cx);
        if field.composing()
            || !field.selected_range().is_empty()
            || query(&field.value(), field.cursor()) != Some(q.clone())
        {
            return;
        }
        self.suggestions.entries.clear();
        let value = match &choice.action {
            Action::Insert(text) => text.clone(),
            Action::Date => chrono::Local::now().format("%d.%m.%Y").to_string(),
            _ => String::new(),
        };
        editor.update(cx, |field, cx| {
            field.set_selected_range(q.range, cx);
            field.replace(value, window, cx);
            field.focus(window, cx);
        });
        match choice.action {
            Action::Picture | Action::Draw => {
                let Some(index) = notes_index(cx) else { return };
                let dir = shell::notes::absolute_path(&index, &self.relpath)
                    .parent()
                    .unwrap()
                    .to_owned();
                if matches!(choice.action, Action::Draw) {
                    note_media::draw(editor, dir, window, cx)
                } else {
                    self.pick(dir, editor, window, cx)
                }
            }
            Action::Web | Action::Verse => open_link_dialog(
                editor.downgrade(),
                self.relpath.clone(),
                if matches!(choice.action, Action::Web) {
                    LinkKind::Web
                } else {
                    LinkKind::BibleText
                },
                window,
                cx,
            ),
            _ => {}
        }
        cx.notify();
    }
    pub(super) fn menu_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        if !editor.read(cx).focus_handle(cx).is_focused(window) || editor.read(cx).composing() {
            return;
        }
        let n = self.suggestions.entries.len();
        if n == 0 {
            return;
        }
        let i = self.suggestions.selected;
        match key {
            "down" => self.suggestions.selected = (i + 1) % n,
            "up" => self.suggestions.selected = (i + n - 1) % n,
            "escape" => self.suggestions.entries.clear(),
            "enter" | "tab" => self.accept(i, window, cx),
            _ => return,
        }

        cx.stop_propagation();
        cx.notify();
    }
    pub(super) fn suggestions_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.suggestions.selected;
        let n = self.suggestions.entries.len();
        let mut bar = h_flex()
            .w_full()
            .gap_1()
            .py_1()
            .px_1()
            .bg(cx.theme().background)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());
        for (id, label, delta) in [("prev", "‹", n - 1), ("next", "›", 1)] {
            bar = bar.child(Button::new(id).label(label).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.suggestions.selected = (selected + delta) % n;
                    cx.notify();
                },
            )));
        }
        let mut strip = h_flex()
            .id("suggestions")
            .min_w_0()
            .flex_1()
            .gap_1()
            .overflow_x_scroll();
        for i in selected..(selected + 12).min(n) {
            let mut item = Button::new(("choice", i))
                .label(self.suggestions.entries[i].label.clone())
                .flex_shrink_0()
                .on_click(cx.listener(move |this, _, window, cx| this.accept(i, window, cx)));
            item = if i == selected {
                item.primary()
            } else {
                item.ghost()
            };
            strip = strip.child(item);
        }
        bar.child(strip)
            .child(
                Button::new("dismiss")
                    .ghost()
                    .label("×")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.suggestions.entries.clear();
                        cx.notify();
                    })),
            )
            .into_any_element()
    }
}

#[::core::prelude::v1::test]
fn triggers_and_completions() {
    for s in [
        "https://example.com",
        "текст/слово",
        "[[один]]",
        "`/код`",
        "/текст далее",
        "\x60\x60\x60\n[[а",
    ] {
        assert!(query(s, s.len()).is_none(), "{s}");
    }
    let text = "α [[св]]";
    let q = query(text, text.len() - 2).unwrap();
    assert_eq!(&text[q.range.clone()], "[[св]]");
    let list = search(
        &q,
        &[NoteSummary {
            relpath: "Глава/Логос.md".into(),
            title: "Логос".into(),
            aliases: vec!["Свет".into()],
        }],
        "",
    );
    assert!(matches!(&list[0].action,Action::Insert(s) if s=="[[Глава/Логос|Логос]]"));
    let slash = "α /дат";
    let q = query(slash, slash.len()).unwrap();
    assert_eq!(&slash[q.range], "/дат");
}
