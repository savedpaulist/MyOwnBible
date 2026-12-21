//! Theme loading and adaptation.
//!
//! Built-in themes use gpui-component's ThemeSet schema. Zed themes use the
//! official Theme Family schema (name/author/themes/style), so they are
//! converted into the palette consumed by gpui-kit at startup. No Zed theme
//! file is modified.

use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::component::theme::{Theme, ThemeRegistry};
use gpui_kit::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::hash::{Hash as _, Hasher as _};

use crate::services::app_services;

const EVERFOREST_JSON: &str = include_str!("../assets/themes/everforest.json");
const E_INK_JSON: &str = include_str!("../assets/themes/e_ink.json");
include!(concat!(env!("OUT_DIR"), "/embedded_zed_themes.rs"));

/// Theme applied when a saved theme has disappeared or cannot be loaded.
pub const DEFAULT_THEME: &str = "Everforest Dark Hard";
pub const CUSTOM_THEME_NAME: &str = "Моя тема";
const PREVIEW_THEME_FAMILY: &str = "__preview__";

/// Every independently configurable token used by BibleOWN's generated
/// palettes. Component-specific foregrounds and interaction states remain
/// separate on purpose, so the editor never silently changes a second colour.
pub const CUSTOM_THEME_FIELDS: &[(&str, &str)] = &[
    ("background", "#272E33"),
    ("foreground", "#D3C6AA"),
    ("caret", "#D3C6AA"),
    ("border", "#4F5B58"),
    ("ring", "#A7C080"),
    ("muted.background", "#323C41"),
    ("muted.foreground", "#9DA9A0"),
    ("popover.background", "#323C41"),
    ("popover.foreground", "#D3C6AA"),
    ("accent.background", "#40584B"),
    ("accent.foreground", "#F2F4EE"),
    ("primary.background", "#A7C080"),
    ("primary.foreground", "#1E2326"),
    ("primary.hover.background", "#B8CF94"),
    ("primary.active.background", "#C7D9A8"),
    ("secondary.background", "#374247"),
    ("secondary.foreground", "#D3C6AA"),
    ("secondary.hover.background", "#4B6154"),
    ("secondary.active.background", "#566D60"),
    ("danger.background", "#E67E80"),
    ("danger.foreground", "#1E2326"),
    ("warning.background", "#DBBC7F"),
    ("warning.foreground", "#1E2326"),
    ("info.background", "#7FBBB3"),
    ("info.foreground", "#1E2326"),
    ("success.background", "#A7C080"),
    ("success.foreground", "#1E2326"),
    ("link", "#83C092"),
    ("link.hover", "#A7D4B1"),
    ("selection.background", "#4B6557"),
    ("sidebar.background", "#2E383C"),
    ("sidebar.foreground", "#D3C6AA"),
    ("sidebar.border", "#4F5B58"),
    ("sidebar.accent.background", "#4B6557"),
    ("sidebar.accent.foreground", "#F2F4EE"),
    ("tab.background", "#2E383C"),
    ("tab.foreground", "#9DA9A0"),
    ("tab.active.background", "#272E33"),
    ("tab.active.foreground", "#D3C6AA"),
    ("tab_bar.background", "#323C41"),
    ("title_bar.background", "#374247"),
    ("title_bar.border", "#4F5B58"),
    ("status_bar.background", "#374247"),
    ("status_bar.border", "#4F5B58"),
    ("scrollbar.thumb.background", "#596763"),
    ("scrollbar.thumb.hover.background", "#83A598"),
    ("input.border", "#596763"),
    ("list.background", "#2E383C"),
    ("list.even.background", "#3A464A"),
    ("list.hover.background", "#506C5B"),
    ("list.active.background", "#665F46"),
    ("list.active.border", "#DBBC7F"),
    ("list.highlight.foreground", "#A7C080"),
    ("table.background", "#272E33"),
    ("table.head.background", "#374247"),
    ("table.head.foreground", "#D3C6AA"),
    ("table.even.background", "#323C41"),
    ("table.hover.background", "#506C5B"),
    ("table.active.background", "#665F46"),
    ("table.active.border", "#DBBC7F"),
    ("table.row.border", "#4F5B58"),
    ("base.red", "#E67E80"),
    ("base.yellow", "#DBBC7F"),
    ("base.green", "#A7C080"),
    ("base.cyan", "#83C092"),
    ("base.blue", "#7FBBB3"),
    ("base.magenta", "#D699B6"),
];

/// Register built-in and locally installed Zed themes, then restore the saved
/// selection. The import is intentionally offline: it reads local JSON files.
pub fn init(cx: &mut App) {
    if let Err(error) = ThemeRegistry::global_mut(cx).load_themes_from_str(EVERFOREST_JSON) {
        log::error!("failed to load built-in themes: {error:#}");
        return;
    }
    if let Err(error) = ThemeRegistry::global_mut(cx).load_themes_from_str(E_INK_JSON) {
        log::error!("failed to load E-ink theme: {error:#}");
    }

    load_zed_themes(cx);
    let (generated_background, generated_name) = {
        let settings = app_services(cx).settings();
        (
            settings.theme_generator_background.clone(),
            settings.theme_generator_name.clone(),
        )
    };
    if let Err(error) = register_generated_themes(&generated_background, &generated_name, cx) {
        log::warn!("cannot restore generated palettes: {error}");
    }
    let custom = app_services(cx).settings().custom_theme_colors.clone();
    if let Err(error) = register_custom_theme(&custom, cx) {
        log::warn!("cannot restore custom theme: {error}");
    }

    let saved = app_services(cx).settings().theme.clone();
    apply(&saved, cx);
}

/// Register (or replace) the user's exact semantic palette.
pub fn register_custom_theme(
    overrides: &BTreeMap<String, String>,
    cx: &mut App,
) -> Result<(), String> {
    // Keep the historic stable name for settings created by older releases.
    // The versioned registration below is the overwrite-safe name used by
    // new saves and on subsequent launches.
    register_exact_palette(
        CUSTOM_THEME_NAME,
        "Пользовательская тема BibleOWN",
        overrides,
        cx,
    )?;
    let versioned = custom_theme_name(overrides)?;
    register_exact_palette(&versioned, "Пользовательская тема BibleOWN", overrides, cx)
}

fn custom_theme_name(colors: &BTreeMap<String, String>) -> Result<String, String> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for &(key, fallback) in CUSTOM_THEME_FIELDS {
        key.hash(&mut hasher);
        normalise_hex(colors.get(key).map(String::as_str).unwrap_or(fallback))?.hash(&mut hasher);
    }
    Ok(format!(
        "{CUSTOM_THEME_NAME} · {:08X}",
        hasher.finish() as u32
    ))
}

fn register_exact_palette(
    name: &str,
    family: &str,
    overrides: &BTreeMap<String, String>,
    cx: &mut App,
) -> Result<(), String> {
    let mut colors = serde_json::Map::new();
    for &(key, fallback) in CUSTOM_THEME_FIELDS {
        let color = overrides.get(key).map(String::as_str).unwrap_or(fallback);
        colors.insert(key.into(), Value::String(normalise_hex(color)?));
    }
    let background = overrides
        .get("background")
        .map(String::as_str)
        .unwrap_or("#272E33");
    let mode = if shell::palette::dark(background)? {
        "dark"
    } else {
        "light"
    };
    let set = json!({
        "name": family,
        "author": "Пользователь BibleOWN",
        "themes": [{
            "name": name,
            "mode": mode,
            "is_default": false,
            "shadow": false,
            "colors": colors
        }]
    });
    ThemeRegistry::global_mut(cx)
        .load_themes_from_str(&serde_json::to_string(&set).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

/// Apply an exact semantic palette without touching settings.json. A hash in
/// the hidden theme name is required because ThemeRegistry deliberately keeps
/// the first registration for a name.
pub fn preview_custom_theme(colors: &BTreeMap<String, String>, cx: &mut App) -> Result<(), String> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (key, value) in colors {
        key.hash(&mut hasher);
        normalise_hex(value)?.hash(&mut hasher);
    }
    let name = format!("{PREVIEW_THEME_FAMILY}-custom-{:016x}", hasher.finish());
    register_exact_palette(&name, &name, colors, cx)?;
    apply(&name, cx);
    Ok(())
}

/// Resolved palette of the theme currently visible on screen. The editor uses
/// this instead of the previously saved custom theme, so opening it always
/// starts from what the user is actually looking at.
pub fn current_palette(cx: &App) -> BTreeMap<String, String> {
    let theme = &Theme::global(cx).colors;
    let entries = [
        ("background", theme.background),
        ("foreground", theme.foreground),
        ("caret", theme.caret),
        ("border", theme.border),
        ("ring", theme.ring),
        ("muted.background", theme.muted),
        ("muted.foreground", theme.muted_foreground),
        ("popover.background", theme.popover),
        ("popover.foreground", theme.popover_foreground),
        ("accent.background", theme.accent),
        ("accent.foreground", theme.accent_foreground),
        ("primary.background", theme.primary),
        ("primary.foreground", theme.primary_foreground),
        ("primary.hover.background", theme.primary_hover),
        ("primary.active.background", theme.primary_active),
        ("secondary.background", theme.secondary),
        ("secondary.foreground", theme.secondary_foreground),
        ("secondary.hover.background", theme.secondary_hover),
        ("secondary.active.background", theme.secondary_active),
        ("danger.background", theme.danger),
        ("danger.foreground", theme.danger_foreground),
        ("warning.background", theme.warning),
        ("warning.foreground", theme.warning_foreground),
        ("info.background", theme.info),
        ("info.foreground", theme.info_foreground),
        ("success.background", theme.success),
        ("success.foreground", theme.success_foreground),
        ("link", theme.link),
        ("link.hover", theme.link_hover),
        ("selection.background", theme.selection),
        ("sidebar.background", theme.sidebar),
        ("sidebar.foreground", theme.sidebar_foreground),
        ("sidebar.border", theme.sidebar_border),
        ("sidebar.accent.background", theme.sidebar_accent),
        ("sidebar.accent.foreground", theme.sidebar_accent_foreground),
        ("tab.background", theme.tab),
        ("tab.foreground", theme.tab_foreground),
        ("tab.active.background", theme.tab_active),
        ("tab.active.foreground", theme.tab_active_foreground),
        ("tab_bar.background", theme.tab_bar),
        ("title_bar.background", theme.title_bar),
        ("title_bar.border", theme.title_bar_border),
        ("status_bar.background", theme.status_bar),
        ("status_bar.border", theme.status_bar_border),
        ("scrollbar.thumb.background", theme.scrollbar_thumb),
        (
            "scrollbar.thumb.hover.background",
            theme.scrollbar_thumb_hover,
        ),
        ("input.border", theme.input),
        ("list.background", theme.list),
        ("list.even.background", theme.list_even),
        ("list.hover.background", theme.list_hover),
        ("list.active.background", theme.list_active),
        ("list.active.border", theme.list_active_border),
        ("list.highlight.foreground", theme.list_highlight_foreground),
        ("table.background", theme.table),
        ("table.head.background", theme.table_head),
        ("table.head.foreground", theme.table_head_foreground),
        ("table.even.background", theme.table_even),
        ("table.hover.background", theme.table_hover),
        ("table.active.background", theme.table_active),
        ("table.active.border", theme.table_active_border),
        ("table.row.border", theme.table_row_border),
        ("base.red", theme.red),
        ("base.yellow", theme.yellow),
        ("base.green", theme.green),
        ("base.cyan", theme.cyan),
        ("base.blue", theme.blue),
        ("base.magenta", theme.magenta),
    ];
    entries
        .into_iter()
        .map(|(key, color)| (key.to_string(), crate::annotations::to_hex(color)))
        .collect()
}

/// Persist, register and immediately select the palette assembled in Settings.
pub fn save_custom_theme(colors: BTreeMap<String, String>, cx: &mut App) -> Result<(), String> {
    register_custom_theme(&colors, cx)?;
    let name = custom_theme_name(&colors)?;
    shell::settings::update(app_services(cx), |settings| {
        settings.custom_theme_colors = colors;
        settings.theme = name.clone();
    })
    .map_err(|error| error.to_string())?;
    apply(&name, cx);
    Ok(())
}

/// Registers five colour-wheel harmonies for a user supplied canvas colour.
/// The calculation starts in HSL (the input colour supplies luminance and, if
/// meaningful, hue); neutral backgrounds use a calm green-blue anchor. Each
/// scheme rotates the accent around the wheel while surfaces remain derived
/// from the exact supplied background. This is deliberately deterministic:
/// the same #RRGGBB always reconstructs the same accessible themes.
pub fn generate_from_background(
    background: &str,
    user_name: &str,
    cx: &mut App,
) -> Result<Vec<String>, String> {
    let user_name = normalise_user_theme_name(user_name);
    let names = register_generated_themes(background, &user_name, cx)?;
    let selected = names
        .first()
        .cloned()
        .ok_or_else(|| "Не удалось создать аналоговую тему".to_string())?;
    let background = normalise_hex(background)?;
    shell::settings::update(app_services(cx), |settings| {
        settings.theme_generator_background = background;
        settings.theme_generator_name = user_name;
        settings.theme = selected.clone();
    })
    .map_err(|error| error.to_string())?;
    apply(&selected, cx);
    Ok(names)
}

/// Apply the analogous generated palette without touching settings.json.
/// The temporary family is hidden from the theme chooser and is replaced on
/// every slider movement, so live preview does not create persistent themes.
pub fn preview_analogous(background: &str, cx: &mut App) -> Result<(), String> {
    // ThemeRegistry intentionally never overwrites an existing name. Reusing
    // one preview name therefore kept applying the very first slider value.
    // Give each RGB value a deterministic hidden family: moving the sliders
    // repeatedly now applies every intermediate colour, while revisiting the
    // same colour reuses its already registered preview.
    let preview_family = preview_family_name(background)?;
    let names = register_generated_themes(background, &preview_family, cx)?;
    let name = names
        .first()
        .ok_or_else(|| "Не удалось создать предпросмотр темы".to_string())?;
    apply(name, cx);
    Ok(())
}

fn preview_family_name(background: &str) -> Result<String, String> {
    Ok(format!(
        "{PREVIEW_THEME_FAMILY}-{}",
        normalise_hex(background)?.trim_start_matches('#')
    ))
}

fn register_generated_themes(
    background: &str,
    user_name: &str,
    cx: &mut App,
) -> Result<Vec<String>, String> {
    let (set, names) = shell::palette::generate(background, user_name)?;
    ThemeRegistry::global_mut(cx)
        .load_themes_from_str(&serde_json::to_string(&set).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(names)
}

use shell::palette::{
    convert_zed_theme_family, normalise_hex, normalise_user_theme_name, parse_zed_json,
};
/// Names registered themes for the settings dropdown.
pub fn available(cx: &App) -> Vec<SharedString> {
    let settings = app_services(cx).settings();
    let selected = settings.theme.clone();
    let current_custom = custom_theme_name(&settings.custom_theme_colors).ok();
    drop(settings);
    ThemeRegistry::global(cx)
        .sorted_themes()
        .into_iter()
        .filter(|config| !config.name.contains(PREVIEW_THEME_FAMILY))
        .filter(|config| {
            let name = config.name.as_ref();
            if name == CUSTOM_THEME_NAME {
                return selected == CUSTOM_THEME_NAME;
            }
            if name.starts_with(&format!("{CUSTOM_THEME_NAME} · ")) {
                return current_custom.as_deref() == Some(name);
            }
            true
        })
        .map(|config| config.name.clone())
        .collect()
}

/// Select the previous or next registered theme, wrapping at both ends.
pub fn select_adjacent(forward: bool, cx: &mut App) {
    let themes = available(cx);
    if themes.is_empty() {
        return;
    }
    let current = app_services(cx).settings().theme.clone();
    let index = themes
        .iter()
        .position(|name| name.as_ref() == current)
        .unwrap_or(0);
    let next = if forward {
        (index + 1) % themes.len()
    } else {
        index.checked_sub(1).unwrap_or(themes.len() - 1)
    };
    select(themes[next].as_ref(), cx);
}

/// Apply one registered palette and the saved global typography.
pub fn apply(name: &str, cx: &mut App) {
    let registry = ThemeRegistry::global(cx);
    let config = registry
        .themes()
        .get(name)
        .or_else(|| registry.themes().get(DEFAULT_THEME))
        .cloned();
    match config {
        Some(config) => {
            let preserve_custom_interactions = config.name.starts_with(CUSTOM_THEME_NAME)
                || config.name.contains(PREVIEW_THEME_FAMILY);
            // Release the settings read-lock before mutating GPUI's app context.
            let (ui_font_family, ui_font_size) = {
                let settings = app_services(cx).settings();
                let font_size = if settings.ui_font_size.is_finite() {
                    settings.ui_font_size.clamp(10.0, 32.0)
                } else {
                    16.0
                };
                (settings.ui_font_family.clone(), font_size)
            };
            Theme::update(cx, |theme| {
                theme.apply_config(&config);
                if cfg!(feature = "eink") {
                    theme.cursor_blink = gpui_kit::component::input::CursorBlink::steady();
                } else if cfg!(target_os = "android") {
                    theme.cursor_blink = gpui_kit::component::input::CursorBlink::default()
                        .with_idle_timeout(std::time::Duration::from_secs(5));
                }
                // A modal backdrop dims the workspace in both light and dark palettes.
                theme.overlay = gpui_kit::hsla(0., 0., 0., 0.48);
                // A single quiet scrollbar treatment across reading, lists,
                // popups and editors. The transparent track does not add a
                // visual gutter; the rounded thumb stays visible and gains
                // contrast only on hover/drag.
                theme.scrollbar_mode = ScrollbarMode::Always;
                theme.scrollbar = theme.background.opacity(0.0);
                theme.scrollbar_thumb = theme.foreground.opacity(0.22);
                theme.scrollbar_thumb_hover = theme.accent.opacity(0.62);
                if !preserve_custom_interactions {
                    // Imported themes often use interaction colours that are
                    // only a few percent away from their background. BibleOWN
                    // has dense module/note lists, so hover, selection and row
                    // striping need to remain recognisable in peripheral vision.
                    theme.list_even = gpui_kit::Hsla {
                        l: (theme.background.l + 0.02).min(1.0),
                        ..theme.background
                    };
                    theme.list_hover = theme.accent.opacity(0.40);
                    theme.list_active = theme.warning.opacity(0.30);
                    theme.list_active_border = theme.warning.opacity(0.90);
                    theme.table_even = theme.foreground.opacity(0.12);
                    theme.table_hover = theme.accent.opacity(0.40);
                    theme.table_active = theme.warning.opacity(0.30);
                    theme.sidebar_accent = theme.accent.opacity(0.36);
                    theme.secondary_hover = theme.accent.opacity(0.32);
                }
                theme.list_highlight_foreground = crate::morphology_colors::readable_text_accent(
                    theme.list_highlight_foreground,
                    theme.background,
                    theme.foreground,
                );
                // Text selection is deliberately inverted everywhere: normal
                // foreground becomes the solid selection fill, while the
                // text renderer chooses opposite black/white ink above it.
                theme.selection = theme.foreground;
                if !ui_font_family.is_empty() {
                    theme.font_family = ui_font_family.into();
                }
                theme.font_size = px(ui_font_size);
            });
        }
        None => log::warn!("theme {name:?} not found in registry, keeping current"),
    }
}

/// Re-apply the currently selected palette so a changed interface font can be
/// restored to the proper theme defaults when the user chooses "По умолчанию".
pub fn refresh_typography(cx: &mut App) {
    let name = app_services(cx).settings().theme.clone();
    apply(&name, cx);
}

/// Persist then apply the selected theme.
pub fn select(name: &str, cx: &mut App) {
    let name = name.to_string();
    match shell::settings::update(app_services(cx), |settings| {
        settings.theme = name.clone();
    }) {
        Ok(()) => {
            crate::settings::set_save_status(
                "Последнее изменение успешно записано в settings.json.".to_string(),
            );
            apply(&name, cx);
        }
        Err(error) => {
            let message = crate::i18n::message(
                "Не удалось сохранить тему в settings.json: {}",
                format_args!("{error:#}"),
            );
            log::error!("{message}");
            crate::settings::set_save_status(message);
        }
    }
    crate::navigation::notify_settings_changed(cx);
}

fn load_zed_themes(cx: &mut App) {
    let mut loaded = 0usize;
    for (name, contents) in EMBEDDED_ZED_THEMES {
        loaded += register_zed_theme(cx, name, contents);
    }
    for source in shell::themes::external_sources() {
        loaded += register_zed_theme(cx, &source.path.display().to_string(), &source.contents);
    }

    if loaded > 0 {
        log::info!("loaded {loaded} embedded or locally installed Zed-compatible themes");
    }
}

fn register_zed_theme(cx: &mut App, name: &str, contents: &str) -> usize {
    let family: Value = match parse_zed_json(contents) {
        Ok(value) => value,
        Err(error) => {
            log::warn!("invalid theme JSON {name}: {error}");
            return 0;
        }
    };
    let converted = match convert_zed_theme_family(&family, EVERFOREST_JSON) {
        Ok(converted) => converted,
        Err(error) => {
            log::debug!("skip non-Zed theme {name}: {error:#}");
            return 0;
        }
    };
    let count = converted["themes"]
        .as_array()
        .map_or(0, |themes| themes.len());
    let converted_json = match serde_json::to_string(&converted) {
        Ok(json) => json,
        Err(error) => {
            log::warn!("cannot serialize converted theme {name}: {error}");
            return 0;
        }
    };
    match ThemeRegistry::global_mut(cx).load_themes_from_str(&converted_json) {
        Ok(()) => count,
        Err(error) => {
            log::warn!("cannot register Zed theme {name}: {error:#}");
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::theme::ThemeSet;
    use serde_json::json;

    use super::{
        CUSTOM_THEME_FIELDS, DEFAULT_THEME, EMBEDDED_ZED_THEMES, EVERFOREST_JSON,
        convert_zed_theme_family, custom_theme_name, normalise_hex, normalise_user_theme_name,
        parse_zed_json, preview_family_name,
    };

    #[test]
    fn live_preview_uses_a_stable_name_per_colour() {
        assert_eq!(
            preview_family_name("#112233").unwrap(),
            "__preview__-112233"
        );
        assert_ne!(
            preview_family_name("#112233").unwrap(),
            preview_family_name("#122233").unwrap()
        );
        assert_eq!(
            preview_family_name("#112233").unwrap(),
            preview_family_name("112233").unwrap()
        );
    }

    #[test]
    fn embedded_theme_set_parses_with_six_themes() {
        let set: ThemeSet = serde_json::from_str(EVERFOREST_JSON).unwrap();
        assert_eq!(set.themes.len(), 6);
        let dark = set
            .themes
            .iter()
            .filter(|theme| theme.mode.is_dark())
            .count();
        assert_eq!(dark, 3);
        assert!(set.themes.iter().any(|theme| theme.name == DEFAULT_THEME));
    }

    #[test]
    fn zed_theme_family_is_converted_to_gpui_palette() {
        let zed = json!({
            "name": "Example Pack",
            "author": "BibleOWN test",
            "themes": [{
                "name": "Example Night",
                "appearance": "dark",
                "style": {
                    "background": "#101010",
                    "text": "#f0f0f0",
                    "text.muted": "#888888",
                    "accent": "#66ccaa",
                    "border": "#333333",
                    "element.hover": "#222222"
                }
            }]
        });

        let converted = convert_zed_theme_family(&zed, EVERFOREST_JSON).unwrap();
        assert_eq!(converted["themes"][0]["colors"]["background"], "#101010");
        let set: ThemeSet = serde_json::from_value(converted).unwrap();
        assert_eq!(set.themes.len(), 1);
        assert_eq!(set.themes[0].name, "Example Night");
    }

    #[test]
    fn bundled_zed_theme_files_are_convertible() {
        assert!(!EMBEDDED_ZED_THEMES.is_empty());
        let mut converted_count = 0usize;
        for (name, contents) in EMBEDDED_ZED_THEMES {
            let family = parse_zed_json(contents).unwrap_or_else(|error| panic!("{name}: {error}"));
            match convert_zed_theme_family(&family, EVERFOREST_JSON) {
                Ok(converted) => {
                    converted_count += converted["themes"].as_array().map_or(0, Vec::len);
                }
                Err(error) => {
                    // The downloaded Zed extension directory can also contain
                    // extension metadata JSON; only theme-family files count.
                    assert!(
                        !name.replace('\\', "/").contains("/themes/"),
                        "theme file {name} cannot be converted: {error:#}"
                    );
                }
            }
        }
        assert!(converted_count > 0);
    }

    #[test]
    fn custom_theme_editor_has_unique_valid_tokens() {
        let mut keys = std::collections::HashSet::new();
        for &(key, color) in CUSTOM_THEME_FIELDS {
            assert!(keys.insert(key), "duplicate custom theme token: {key}");
            assert_eq!(normalise_hex(color).unwrap(), color);
        }
        assert!(keys.contains("background"));
        assert!(keys.contains("list.even.background"));
        assert!(keys.contains("list.hover.background"));
        assert!(keys.contains("list.active.background"));
        assert!(keys.contains("scrollbar.thumb.hover.background"));
    }

    #[test]
    fn saved_custom_theme_name_changes_with_palette() {
        let mut first = std::collections::BTreeMap::new();
        first.insert("background".to_string(), "#101010".to_string());
        let mut second = first.clone();
        second.insert("background".to_string(), "#202020".to_string());
        assert_ne!(
            custom_theme_name(&first).unwrap(),
            custom_theme_name(&second).unwrap()
        );
    }

    #[test]
    fn generated_theme_names_have_one_user_prefix() {
        assert_eq!(normalise_user_theme_name("  Study  "), "Study");
        assert_eq!(normalise_user_theme_name("USER+Study"), "Study");
        assert_eq!(normalise_user_theme_name("  "), "Моя тема");
    }
}
