use bible_domain::{
    ids::{BookNumber, ModuleId},
    interlinear::{Layout, parse},
};
use mybible::ModuleRegistry;

#[test]
#[ignore = "set MYBIBLE_INTERLINEAR_DIR to the local module directory"]
fn real_interlinear_modules() {
    let path = std::env::var_os("MYBIBLE_INTERLINEAR_DIR").unwrap();
    let mut registry = ModuleRegistry::scan(std::path::Path::new(&path));
    for name in [
        "BHSEk+",
        "RST'47+",
        "LXXSw",
        "LSV",
        "LXXAJ+ + Byz2005+",
        "LXXR",
        "MAK-CAS",
        "RusLXXByz",
    ] {
        assert!(
            !registry.books_of(&ModuleId::from(name)).is_empty(),
            "{name}"
        );
        assert_eq!(
            registry.interlinear_layout(&ModuleId::from(name)),
            None,
            "{name}"
        );
    }
    for (name, layout, expected) in [
        ("AnaTra+", Layout::OriginalFirst, 306054),
        ("ITBY+", Layout::OriginalFirst, 306057),
        ("VIN-ru+", Layout::OriginalInNote, 376562),
        ("VIN-el+", Layout::OriginalFirst, 321757),
    ] {
        let id = ModuleId::from(name);
        assert_eq!(registry.interlinear_layout(&id), Some(layout), "{name}");
        let mut count = 0;
        for book in registry.books_of(&id) {
            for (ch, v, raw) in registry
                .verses_of_book(&id, BookNumber(book.book_number))
                .unwrap()
            {
                let words = parse(&raw, layout);
                if name != "VIN-el+" {
                    assert_eq!(words.len(), raw.matches("<n>").count(), "{name} {ch}:{v}");
                }
                assert_eq!(
                    words.iter().map(|w| w.strongs.len()).sum::<usize>(),
                    raw.matches("<S>").count()
                );
                assert_eq!(
                    words.iter().filter(|w| w.morph.is_some()).count(),
                    raw.matches("<m>").count(),
                    "{name} {ch}:{v} {raw}"
                );
                count += if name == "VIN-el+" {
                    raw.matches("<n>").count()
                } else {
                    words.len()
                };
            }
        }
        assert_eq!(count, expected);
    }
}
