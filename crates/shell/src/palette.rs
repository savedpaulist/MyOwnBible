//! Pure theme generation and Zed JSON conversion.
use serde_json::{Value, json};
pub fn generate(background: &str, user_name: &str) -> Result<(Value, Vec<String>), String> {
    let background = rgb_from_hex(background)?;
    let user_name = normalise_user_theme_name(user_name);
    let base = rgb_to_hsl(background);
    // A neutral background has no reliable hue, so start from an editorial
    // blue-green rather than pretending grey has a colour direction.
    let anchor_hue = if base.s < 0.08 { 0.43 } else { base.h };
    let schemes: [(&str, &[f32]); 5] = [
        ("Аналоговая", &[0.08]),
        ("Комплементарная", &[0.50]),
        ("Раздельно-комплементарная", &[0.42, 0.58]),
        ("Триада", &[1.0 / 3.0, 2.0 / 3.0]),
        ("Тетрада", &[0.25, 0.50, 0.75]),
    ];
    let mut themes = Vec::with_capacity(schemes.len());
    let mut names = Vec::with_capacity(schemes.len());
    for (label, rotations) in schemes {
        // The first wheel point is primary; extra points feed semantic roles
        // so triadic/tetradic variants use the whole harmony rather than only
        // receiving a decorative name.
        let accents: Vec<Rgb> = rotations
            .iter()
            .map(|rotation| {
                hsl_to_rgb(Hsl {
                    h: wrap_hue(anchor_hue + rotation),
                    s: (0.48 + base.s * 0.20).clamp(0.48, 0.68),
                    l: if base.l < 0.5 { 0.64 } else { 0.40 },
                })
            })
            .collect();
        let name = format!("USER+{user_name} · {label}");
        let accent = accents[0];
        let info = *accents.get(1).unwrap_or(&rotate_hue(accent, 0.12));
        let warning = rotate_hue(accent, 0.10);
        let danger = rotate_hue(accent, 0.50);
        let is_dark = base.l < 0.5;
        let foreground = if is_dark {
            Rgb::new(0.88, 0.87, 0.82)
        } else {
            Rgb::new(0.13, 0.15, 0.16)
        };
        let muted_foreground = mix(foreground, background, if is_dark { 0.42 } else { 0.48 });
        let surface = mix(background, foreground, if is_dark { 0.075 } else { 0.045 });
        let raised = mix(background, foreground, if is_dark { 0.13 } else { 0.09 });
        let hover = mix(background, accent, if is_dark { 0.18 } else { 0.12 });
        let mut colors = serde_json::Map::new();
        for (key, colour) in [
            ("background", background),
            ("foreground", foreground),
            ("caret", foreground),
            ("border", raised),
            ("ring", accent),
            ("muted.background", surface),
            ("muted.foreground", muted_foreground),
            ("popover.background", surface),
            ("popover.foreground", foreground),
            ("accent.background", hover),
            ("accent.foreground", foreground),
            ("primary.background", accent),
            ("primary.foreground", background),
            ("primary.hover.background", mix(accent, foreground, 0.14)),
            ("primary.active.background", mix(accent, foreground, 0.25)),
            ("secondary.background", surface),
            ("secondary.foreground", foreground),
            ("secondary.hover.background", hover),
            ("secondary.active.background", raised),
            ("danger.background", danger),
            ("danger.foreground", background),
            ("warning.background", warning),
            ("warning.foreground", background),
            ("info.background", info),
            ("info.foreground", background),
            ("success.background", accent),
            ("success.foreground", background),
            ("link", info),
            ("link.hover", mix(info, foreground, 0.18)),
            ("selection.background", hover),
            ("sidebar.background", surface),
            ("sidebar.foreground", foreground),
            ("sidebar.border", raised),
            ("sidebar.accent.background", hover),
            ("sidebar.accent.foreground", foreground),
            ("tab.background", surface),
            ("tab.foreground", muted_foreground),
            ("tab.active.background", background),
            ("tab.active.foreground", foreground),
            ("tab_bar.background", surface),
            ("title_bar.background", raised),
            ("title_bar.border", surface),
            ("status_bar.background", raised),
            ("status_bar.border", surface),
            ("scrollbar.thumb.background", raised),
            ("scrollbar.thumb.hover.background", hover),
            ("input.border", raised),
            ("list.background", surface),
            ("list.hover.background", hover),
            ("list.active.background", raised),
            ("list.active.border", accent),
            ("list.highlight.foreground", accent),
            ("table.background", background),
            ("table.head.background", surface),
            ("table.head.foreground", muted_foreground),
            ("table.hover.background", hover),
            ("table.active.background", raised),
            ("table.active.border", accent),
            ("table.row.border", raised),
            ("base.red", danger),
            ("base.yellow", warning),
            ("base.green", accent),
            ("base.cyan", info),
            ("base.blue", info),
            ("base.magenta", rotate_hue(accent, 0.75)),
        ] {
            colors.insert(key.into(), Value::String(rgb_hex(colour)));
        }
        themes.push(json!({"name": name, "mode": if is_dark { "dark" } else { "light" }, "is_default": false, "shadow": false, "colors": colors}));
        names.push(name);
    }
    let set = json!({
        "name": format!("USER+{user_name}"),
        "author": "BibleOWN User",
        "themes": themes
    });
    Ok((set, names))
}
pub fn dark(background: &str) -> Result<bool, String> {
    Ok(rgb_to_hsl(rgb_from_hex(background)?).l < 0.5)
}
pub fn normalise_user_theme_name(input: &str) -> String {
    let trimmed = input.trim();
    let without_prefix = trimmed
        .strip_prefix("USER+")
        .or_else(|| trimmed.strip_prefix("user+"))
        .unwrap_or(trimmed)
        .trim();
    let cleaned = without_prefix
        .chars()
        .filter(|character| !character.is_control())
        .take(48)
        .collect::<String>();
    if cleaned.is_empty() {
        "Моя тема".to_string()
    } else {
        cleaned
    }
}

#[derive(Clone, Copy)]
struct Rgb {
    r: f32,
    g: f32,
    b: f32,
}
impl Rgb {
    const fn new(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b }
    }
}
#[derive(Clone, Copy)]
struct Hsl {
    h: f32,
    s: f32,
    l: f32,
}
fn mix(a: Rgb, b: Rgb, amount: f32) -> Rgb {
    Rgb::new(
        a.r + (b.r - a.r) * amount,
        a.g + (b.g - a.g) * amount,
        a.b + (b.b - a.b) * amount,
    )
}
fn wrap_hue(hue: f32) -> f32 {
    hue.rem_euclid(1.0)
}
fn rotate_hue(rgb: Rgb, amount: f32) -> Rgb {
    let mut hsl = rgb_to_hsl(rgb);
    hsl.h = wrap_hue(hsl.h + amount);
    hsl_to_rgb(hsl)
}
fn rgb_from_hex(input: &str) -> Result<Rgb, String> {
    let hex = normalise_hex(input)?;
    Ok(Rgb::new(
        u8::from_str_radix(&hex[1..3], 16).unwrap() as f32 / 255.,
        u8::from_str_radix(&hex[3..5], 16).unwrap() as f32 / 255.,
        u8::from_str_radix(&hex[5..7], 16).unwrap() as f32 / 255.,
    ))
}
pub fn normalise_hex(input: &str) -> Result<String, String> {
    let raw = input.trim().trim_start_matches('#');
    let expanded = match raw.len() {
        3 => raw.chars().flat_map(|c| [c, c]).collect(),
        6 => raw.to_owned(),
        _ => return Err("Нужен цвет формата #RRGGBB или #RGB.".into()),
    };
    if !expanded.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Цвет содержит не шестнадцатеричные символы.".into());
    };
    Ok(format!("#{}", expanded.to_ascii_uppercase()))
}
fn rgb_hex(rgb: Rgb) -> String {
    format!(
        "#{:02X}{:02X}{:02X}",
        (rgb.r.clamp(0., 1.) * 255.).round() as u8,
        (rgb.g.clamp(0., 1.) * 255.).round() as u8,
        (rgb.b.clamp(0., 1.) * 255.).round() as u8
    )
}
fn rgb_to_hsl(rgb: Rgb) -> Hsl {
    let max = rgb.r.max(rgb.g).max(rgb.b);
    let min = rgb.r.min(rgb.g).min(rgb.b);
    let d = max - min;
    let l = (max + min) / 2.;
    if d < f32::EPSILON {
        return Hsl { h: 0., s: 0., l };
    };
    let s = d / (1. - (2. * l - 1.).abs());
    let h = if max == rgb.r {
        ((rgb.g - rgb.b) / d).rem_euclid(6.)
    } else if max == rgb.g {
        (rgb.b - rgb.r) / d + 2.
    } else {
        (rgb.r - rgb.g) / d + 4.
    } / 6.;
    Hsl { h, s, l }
}
fn hsl_to_rgb(hsl: Hsl) -> Rgb {
    let c = (1. - (2. * hsl.l - 1.).abs()) * hsl.s;
    let x = c * (1. - ((hsl.h * 6.).rem_euclid(2.) - 1.).abs());
    let (r, g, b) = match (hsl.h * 6.).floor() as i32 {
        0 => (c, x, 0.),
        1 => (x, c, 0.),
        2 => (0., c, x),
        3 => (0., x, c),
        4 => (x, 0., c),
        _ => (c, 0., x),
    };
    let m = hsl.l - c / 2.;
    Rgb::new(r + m, g + m, b + m)
}

/// Zed accepts JSON with JavaScript-style comments. Theme extensions in its
/// catalogue use that form, while `serde_json` intentionally does not.
pub fn parse_zed_json(contents: &str) -> serde_json::Result<Value> {
    match serde_json::from_str(contents) {
        Ok(value) => Ok(value),
        Err(_) => serde_json::from_str(&strip_json_comments(contents)),
    }
}

fn strip_json_comments(contents: &str) -> String {
    let mut output = String::with_capacity(contents.len());
    let mut chars = contents.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;

    while let Some(ch) = chars.next() {
        if in_string {
            output.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }

        if ch == '"' {
            in_string = true;
            output.push(ch);
        } else if ch == '/' && chars.peek() == Some(&'/') {
            chars.next();
            for comment in chars.by_ref() {
                if comment == '\n' {
                    output.push('\n');
                    break;
                }
            }
        } else if ch == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut previous = '\0';
            for comment in chars.by_ref() {
                if comment == '\n' {
                    output.push('\n');
                }
                if previous == '*' && comment == '/' {
                    break;
                }
                previous = comment;
            }
        } else {
            output.push(ch);
        }
    }
    output
}

/// Convert official Zed Theme Family JSON into the color palette format used
/// by gpui-kit. Syntax scopes and terminal-specific colors are intentionally
/// ignored because BibleOWN currently has no code editor or terminal surface.
pub fn convert_zed_theme_family(family: &Value, built_in: &str) -> anyhow::Result<Value> {
    let family_name = family
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("Zed theme");
    let author = family.get("author").and_then(Value::as_str).unwrap_or("");
    let themes = family
        .get("themes")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("missing Zed theme family `themes` array"))?;

    let built_in: Value = serde_json::from_str(built_in)?;
    let mut converted_themes = Vec::with_capacity(themes.len());

    for theme in themes {
        let name = theme
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .ok_or_else(|| anyhow::anyhow!("theme entry has no name"))?;
        let mode = theme
            .get("appearance")
            .and_then(Value::as_str)
            .filter(|appearance| *appearance == "light" || *appearance == "dark")
            .unwrap_or("dark");
        let style = theme
            .get("style")
            .ok_or_else(|| anyhow::anyhow!("theme {name:?} has no style object"))?;

        let fallback = built_in["themes"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["mode"] == mode))
            .or_else(|| {
                built_in["themes"]
                    .as_array()
                    .and_then(|items| items.first())
            })
            .ok_or_else(|| anyhow::anyhow!("built-in fallback palette is missing"))?;
        let mut colors = fallback["colors"].as_object().cloned().unwrap_or_default();

        let mappings: &[(&str, &[&str])] = &[
            ("background", &["background", "editor.background"]),
            ("foreground", &["text", "editor.foreground"]),
            ("caret", &["editor.foreground", "text"]),
            ("border", &["border", "pane_group.border"]),
            (
                "ring",
                &["border.focused", "pane.focused_border", "border.selected"],
            ),
            (
                "muted.background",
                &["surface.background", "panel.background"],
            ),
            ("muted.foreground", &["text.muted", "text.disabled"]),
            (
                "popover.background",
                &["elevated_surface.background", "surface.background"],
            ),
            ("popover.foreground", &["text"]),
            (
                "accent.background",
                &["element.selected", "element.active", "accent"],
            ),
            ("accent.foreground", &["text.accent", "text"]),
            (
                "primary.background",
                &["accent", "element.selected", "element.background"],
            ),
            ("primary.foreground", &["background"]),
            ("primary.hover.background", &["element.hover", "accent"]),
            (
                "primary.active.background",
                &["element.active", "element.selected"],
            ),
            (
                "secondary.background",
                &["element.background", "surface.background"],
            ),
            ("secondary.foreground", &["text"]),
            (
                "secondary.hover.background",
                &["element.hover", "ghost_element.hover"],
            ),
            (
                "secondary.active.background",
                &["element.active", "ghost_element.active"],
            ),
            ("danger.background", &["error.background", "error"]),
            ("danger.foreground", &["text"]),
            ("warning.background", &["warning.background", "warning"]),
            ("warning.foreground", &["text"]),
            ("info.background", &["info.background", "info"]),
            ("info.foreground", &["text"]),
            ("success.background", &["success.background", "success"]),
            ("success.foreground", &["text"]),
            ("link", &["text.accent", "accent"]),
            ("link.hover", &["link_text.hover", "text.accent"]),
            (
                "selection.background",
                &[
                    "search.match_background",
                    "editor.document_highlight.read_background",
                    "element.selected",
                ],
            ),
            (
                "sidebar.background",
                &["panel.background", "surface.background"],
            ),
            ("sidebar.foreground", &["text"]),
            ("sidebar.border", &["border"]),
            (
                "sidebar.accent.background",
                &["element.hover", "ghost_element.hover"],
            ),
            ("sidebar.accent.foreground", &["text"]),
            (
                "tab.background",
                &[
                    "tab.inactive_background",
                    "tab_bar.background",
                    "surface.background",
                ],
            ),
            ("tab.foreground", &["text.muted"]),
            (
                "tab.active.background",
                &["tab.active_background", "surface.background"],
            ),
            ("tab.active.foreground", &["text"]),
            (
                "tab_bar.background",
                &["tab_bar.background", "panel.background"],
            ),
            (
                "title_bar.background",
                &["title_bar.background", "background"],
            ),
            ("title_bar.border", &["border"]),
            (
                "status_bar.background",
                &["status_bar.background", "panel.background"],
            ),
            (
                "scrollbar.thumb.background",
                &["scrollbar.thumb.background"],
            ),
            (
                "scrollbar.thumb.hover.background",
                &[
                    "scrollbar.thumb.hover_background",
                    "scrollbar.thumb.background",
                ],
            ),
            ("input.border", &["border"]),
            (
                "list.background",
                &["panel.background", "surface.background"],
            ),
            (
                "list.hover.background",
                &["element.hover", "ghost_element.hover"],
            ),
            (
                "list.active.background",
                &["element.selected", "element.active"],
            ),
            (
                "list.active.border",
                &["border.selected", "pane.focused_border"],
            ),
            ("list.highlight.foreground", &["text.accent"]),
            ("table.background", &["editor.background", "background"]),
            (
                "table.head.background",
                &["surface.background", "panel.background"],
            ),
            ("table.head.foreground", &["text.muted"]),
            ("table.hover.background", &["element.hover"]),
            ("table.active.background", &["element.selected"]),
            ("table.active.border", &["border.selected"]),
            ("table.row.border", &["border"]),
        ];

        for (target, sources) in mappings {
            if let Some(color) = first_style_color(style, sources) {
                colors.insert((*target).to_string(), Value::String(color.to_string()));
            }
        }

        // Import the Zed ANSI palette as the semantic accent palette used by
        // gpui-kit charts, annotations and status indicators.
        for (target, source) in [
            ("base.red", "terminal.ansi.red"),
            ("base.yellow", "terminal.ansi.yellow"),
            ("base.green", "terminal.ansi.green"),
            ("base.cyan", "terminal.ansi.cyan"),
            ("base.blue", "terminal.ansi.blue"),
            ("base.magenta", "terminal.ansi.magenta"),
        ] {
            if let Some(color) = style.get(source).and_then(Value::as_str) {
                colors.insert(target.to_string(), Value::String(color.to_string()));
            }
        }

        converted_themes.push(json!({
            "name": name,
            "mode": mode,
            "is_default": false,
            "shadow": false,
            "colors": colors,
        }));
    }

    anyhow::ensure!(
        !converted_themes.is_empty(),
        "theme family contains no themes"
    );
    Ok(json!({
        "name": family_name,
        "author": author,
        "themes": converted_themes,
    }))
}

fn first_style_color<'a>(style: &'a Value, candidates: &[&str]) -> Option<&'a str> {
    candidates.iter().find_map(|key| {
        style
            .get(*key)
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generated_theme_math_roundtrips_and_preserves_background() {
        let background = rgb_from_hex("#272e33").unwrap();
        assert_eq!(rgb_hex(background), "#272E33");
        let hsl = rgb_to_hsl(background);
        let restored = hsl_to_rgb(hsl);
        assert!((restored.r - background.r).abs() < 0.001);
        assert!((restored.g - background.g).abs() < 0.001);
        assert!((restored.b - background.b).abs() < 0.001);
        // Rotations are a colour-wheel operation, not arbitrary RGB shifts.
        assert!((rgb_to_hsl(rotate_hue(background, 0.5)).h - wrap_hue(hsl.h + 0.5)).abs() < 0.001);
    }

    #[test]
    fn generated_theme_input_accepts_short_and_long_hex() {
        assert_eq!(normalise_hex("#abc").unwrap(), "#AABBCC");
        assert_eq!(normalise_hex("272e33").unwrap(), "#272E33");
        assert!(normalise_hex("not-a-colour").is_err());
    }
}
