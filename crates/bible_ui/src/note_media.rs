use anyhow::{Result, ensure};
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::{
    Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::EditorState,
};
use gpui_kit::*;
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
};

// Attachments are siblings of the note, so the vault stays portable.
pub fn resolve(dir: &Path, url: &str) -> Option<(PathBuf, u32)> {
    let (url, width) = url.split_once("#width=").unwrap_or((url, "480"));
    let file = url.strip_prefix(".attachments/")?;
    if file.contains(['/', '\\']) || file.starts_with('.') {
        return None;
    }
    let path = dir.join(url);
    if !path
        .canonicalize()
        .ok()?
        .starts_with(dir.canonicalize().ok()?)
    {
        return None;
    }
    Some((path, width.parse::<u32>().unwrap_or(480).clamp(80, 1600)))
}

pub fn read_file(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path)?;
    ensure!(file.metadata()?.is_file(), "Выберите файл изображения");
    file.take(32 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub fn attach(
    dir: &Path,
    bytes: &[u8],
    editor: &Entity<EditorState>,
    window: &mut Window,
    cx: &mut App,
) -> Result<()> {
    ensure!(bytes.len() <= 32 * 1024 * 1024, "Файл больше 32 МБ");
    let ext = match image::guess_format(bytes)? {
        image::ImageFormat::Png => "png",
        image::ImageFormat::Jpeg => "jpg",
        image::ImageFormat::WebP => "webp",
        _ => anyhow::bail!("Выберите PNG, JPEG или WebP"),
    };
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()?
        .into_dimensions()?;
    ensure!(
        u64::from(w) * u64::from(h) <= 40_000_000,
        "Изображение слишком большое"
    );
    let folder = dir.join(".attachments");
    std::fs::create_dir_all(&folder)?;
    ensure!(
        folder.canonicalize()?.starts_with(dir.canonicalize()?),
        "Недопустимый путь"
    );
    let file = format!(".attachments/{}.{ext}", uuid::Uuid::now_v7());
    std::fs::write(dir.join(&file), bytes)?;
    editor.update(cx, |field, cx| {
        field.replace(
            format!(
                "\n\n![{}]({file}#width=480)\n\n",
                crate::i18n::tr_static("Изображение")
            ),
            window,
            cx,
        );
        field.focus(window, cx);
    });
    Ok(())
}

#[derive(Clone)]
struct Stroke {
    color: u32,
    points: Vec<(f32, f32)>,
}
struct Sketch {
    bounds: Rc<Cell<Bounds<Pixels>>>,
    strokes: Vec<Stroke>,
    color: u32,
    editor: Entity<EditorState>,
    dir: PathBuf,
    error: Option<String>,
}
pub fn draw(editor: Entity<EditorState>, dir: PathBuf, window: &mut Window, cx: &mut App) {
    let view = cx.new(|_| Sketch {
        editor,
        dir,
        bounds: Default::default(),
        strokes: vec![],
        color: 0x20232b,
        error: None,
    });
    window.open_dialog(cx, move |dialog, window, _| {
        let sketch = view.clone();
        dialog
            .on_cancel(move |_, window, cx| {
                if !crate::mobile::is_mobile_layout() || sketch.read(cx).strokes.is_empty() {
                    return true;
                }
                let result = window.prompt(
                    PromptLevel::Warning,
                    crate::mobile::text("Удалить несохранённый рисунок?", "Discard sketch?"),
                    None,
                    &[
                        PromptButton::cancel(crate::i18n::tr_static("Отмена")),
                        PromptButton::new(crate::i18n::tr_static("Удалить")),
                    ],
                    cx,
                );
                let weak = sketch.downgrade();
                window
                    .spawn(cx, async move |cx| {
                        if result.await == Ok(1) && weak.upgrade().is_some() {
                            let _ = cx.update(|window, cx| window.close_dialog(cx));
                        }
                    })
                    .detach();
                false
            })
            .width(window.viewport_size().width.min(px(720.)) - px(20.))
            .child(view.clone())
    });
}
impl Sketch {
    fn sample(&mut self, p: Point<Pixels>, start: bool, cx: &mut Context<Self>) {
        let bounds = self.bounds.get();
        if !bounds.contains(&p) || bounds.size.width <= px(0.) {
            return;
        }
        if start {
            self.strokes.push(Stroke {
                color: self.color,
                points: vec![],
            });
        }
        if let Some(stroke) = self.strokes.last_mut() {
            stroke.points.push((
                (p.x - bounds.left()) / bounds.size.width,
                (p.y - bounds.top()) / bounds.size.height,
            ));
            cx.notify();
        }
    }
    fn save(&self, window: &mut Window, cx: &mut App) -> Result<()> {
        let mut bitmap = image::RgbImage::from_pixel(1600, 1000, image::Rgb([255; 3]));
        for stroke in &self.strokes {
            let [_, r, g, b] = stroke.color.to_be_bytes();
            let mut last = None;
            for &(u, v) in &stroke.points {
                let (x, y) = (u * 1600., v * 1000.);
                let (a, b0) = last.unwrap_or((x, y));
                let steps = (x - a).hypot(y - b0).ceil().max(1.) as i32;
                for i in 0..=steps {
                    let t = i as f32 / steps as f32;
                    for dx in -3..=3 {
                        for dy in -3..=3 {
                            if dx * dx + dy * dy <= 9
                                && let Some(pixel) = bitmap.get_pixel_mut_checked(
                                    ((a + t * (x - a)) as i32 + dx) as u32,
                                    ((b0 + t * (y - b0)) as i32 + dy) as u32,
                                )
                            {
                                *pixel = image::Rgb([r, g, b]);
                            }
                        }
                    }
                }
                last = Some((x, y));
            }
        }
        let mut out = std::io::Cursor::new(Vec::new());
        bitmap.write_to(&mut out, image::ImageFormat::Png)?;
        attach(&self.dir, out.get_ref(), &self.editor, window, cx)
    }
}
impl Render for Sketch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bounds = self.bounds.clone();
        let strokes = self.strokes.clone();
        let width = (window.viewport_size().width.min(px(720.)) - px(72.))
            .min((window.viewport_size().height - px(180.)) * 1.6)
            .max(px(120.));
        v_flex()
            .gap_2()
            .child(
                h_flex().gap_2().flex_wrap().children(
                    [0x20232b, 0x245cc4, 0xb82d39, 0x138060, 0x8145bb, 0xe19321]
                        .into_iter()
                        .enumerate()
                        .map(|(i, color)| {
                            div()
                                .id(("pen", i))
                                .size(px(if crate::mobile::is_mobile_layout() {
                                    48.
                                } else {
                                    32.
                                }))
                                .flex()
                                .items_center()
                                .justify_center()
                                .children(
                                    (self.color == color)
                                        .then(|| div().text_color(white()).child("✓")),
                                )
                                .rounded_full()
                                .bg(rgb(color))
                                .border_2()
                                .border_color(if self.color == color {
                                    rgb(0x909090)
                                } else {
                                    rgb(color)
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.color = color;
                                    cx.notify();
                                }))
                        }),
                ),
            )
            .child(
                div()
                    .id("paper")
                    .w(width)
                    .h(width * 0.625)
                    .bg(white())
                    .overflow_hidden()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &MouseDownEvent, _, cx| {
                            this.sample(e.position, true, cx)
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                        if e.dragging() {
                            this.sample(e.position, false, cx)
                        }
                    }))
                    .child(
                        canvas(
                            move |b, _, _| bounds.set(b),
                            move |b, _, window, _| {
                                for stroke in &strokes {
                                    let mut path = PathBuilder::stroke(b.size.width * (6. / 1600.));
                                    for (i, &(x, y)) in stroke.points.iter().enumerate() {
                                        let p =
                                            b.origin + point(b.size.width * x, b.size.height * y);
                                        if i == 0 {
                                            path.move_to(p);
                                            path.line_to(p + point(px(1.), px(0.)));
                                        } else {
                                            path.line_to(p);
                                        }
                                    }
                                    if let Ok(path) = path.build() {
                                        window.paint_path(path, rgb(stroke.color));
                                    }
                                }
                            },
                        )
                        .size_full(),
                    ),
            )
            .children(self.error.clone())
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("undo")
                            .small()
                            .min_h(px(48.))
                            .label(if crate::mobile::is_mobile_layout() {
                                crate::mobile::text("Убрать штрих", "Undo stroke")
                            } else {
                                "↶"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.strokes.pop();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("save")
                            .min_h(px(48.))
                            .primary()
                            .label(crate::i18n::tr_static("Вставить"))
                            .on_click(cx.listener(
                                |this, _, window, cx| match this.save(window, cx) {
                                    Ok(()) => window.close_dialog(cx),
                                    Err(e) => {
                                        this.error = Some(e.to_string());
                                        cx.notify();
                                    }
                                },
                            )),
                    ),
            )
    }
}
