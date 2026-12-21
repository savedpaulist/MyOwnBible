use crate::AppServices;
use crate::settings::{InterlinearMode as Mode, InterlinearSettings as Profile};
use bible_domain::ids::ModuleId;
use bible_domain::interlinear::Layout;
pub fn profile(module: &ModuleId, services: &AppServices) -> (Option<Layout>, Profile) {
    let mut profile = services
        .settings
        .read()
        .interlinear
        .get(&module.0)
        .cloned()
        .unwrap_or_default();
    let mut sorted = profile.order;
    sorted.sort();
    if sorted != [0, 1, 2] {
        profile.order = [0, 1, 2];
    }
    let layout = match profile.mode {
        Mode::Auto => services.registry.lock().interlinear_layout(module),
        Mode::Plain => None,
        Mode::OriginalFirst => Some(match services.registry.lock().interlinear_layout(module) {
            Some(Layout::TranscriptionInNote) => Layout::TranscriptionInNote,
            _ => Layout::OriginalFirst,
        }),
        Mode::OriginalInNote => Some(Layout::OriginalInNote),
    };
    (layout, profile)
}

pub fn copy_profile(module: &ModuleId, services: &AppServices) -> Option<(Layout, Profile)> {
    let (layout, s) = profile(module, services);
    layout.map(|l| (l, s))
}

pub fn copy_text(raw: &str, profile: Option<&(Layout, Profile)>) -> Option<String> {
    let (layout, s) = profile?;
    let words = bible_domain::interlinear::parse(raw, *layout);
    let text = words
        .iter()
        .flat_map(|w| {
            s.order.iter().filter_map(|&i| {
                (!s.lines[i].hidden && !w.lines[i].is_empty()).then_some(w.lines[i].as_str())
            })
        })
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::{Layout, Profile, copy_text};
    #[test]
    fn copy_uses_visible_rows_in_module_order() {
        let raw = "אָב <S>1</S> <n>{ав} <e>отец</e></n> אֵת <S>853</S> <n>{эт} <e>»</e></n>";
        let mut profile = Profile {
            order: [2, 0, 1],
            ..Default::default()
        };
        profile.lines[1].hidden = true;
        assert_eq!(
            copy_text(raw, Some(&(Layout::OriginalFirst, profile))).as_deref(),
            Some("отец אָב » אֵת")
        );
        assert_eq!(copy_text(raw, None), None);
    }
}
