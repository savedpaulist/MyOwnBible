use bible_domain::{
    ids::{BookNumber, ModuleId},
    interlinear::{Layout, parse},
};
use mybible::ModuleRegistry;

#[test]
#[ignore = "requires AnaTra+ and generated HebUNLi+ in MYBIBLE_INTERLINEAR_DIR"]
fn merged_module_changes_only_pronunciation() {
    let path = std::env::var_os("MYBIBLE_INTERLINEAR_DIR").unwrap();
    let mut registry = ModuleRegistry::scan(std::path::Path::new(&path));
    let base = ModuleId::from("AnaTra+");
    let merged = ModuleId::from("HebUNLi+");
    assert_eq!(
        registry.interlinear_layout(&merged),
        Some(Layout::OriginalFirst)
    );
    let mut spoken = 0;
    let mut total = 0;
    for book in registry.books_of(&base) {
        let number = BookNumber(book.book_number);
        let original = registry.verses_of_book(&base, number).unwrap();
        let result = registry.verses_of_book(&merged, number).unwrap();
        assert_eq!(original.len(), result.len());
        for ((ch, v, raw), (ch2, v2, text)) in original.into_iter().zip(result) {
            assert_eq!((ch, v), (ch2, v2));
            let before = parse(&raw, Layout::OriginalFirst);
            let after = parse(&text, Layout::OriginalFirst);
            assert_eq!(before.len(), after.len());
            if book.book_number == 10 && ch == 1 && v == 1 {
                assert_eq!(after[0].lines[1], "бэ·рэ·ши́т");
                assert_eq!(after[1].lines[1], "ба·ра́");
            }
            for (a, b) in before.iter().zip(after) {
                assert_eq!(a.lines[0], b.lines[0]);
                assert_eq!(a.lines[2], b.lines[2]);
                assert_eq!(a.strongs, b.strongs);
                assert_eq!(a.morph, b.morph);
                total += 1;
                spoken += usize::from(!b.lines[1].is_empty());
            }
        }
    }
    assert_eq!(total, 306054);
    assert!(spoken * 1000 > total * 998);
}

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
        ("IHBT+", Layout::TranscriptionInNote, 310107),
        ("ITBY+", Layout::OriginalFirst, 306057),
        ("VIN-ru+", Layout::OriginalInNote, 376562),
        ("VIN-el+", Layout::OriginalFirst, 321757),
    ] {
        let id = ModuleId::from(name);
        assert_eq!(registry.interlinear_layout(&id), Some(layout), "{name}");
        let mut count = 0;
        let mut glosses = 0;
        for book in registry.books_of(&id) {
            for (ch, v, raw) in registry
                .verses_of_book(&id, BookNumber(book.book_number))
                .unwrap()
            {
                let words = parse(&raw, layout);
                if layout == Layout::TranscriptionInNote {
                    assert_eq!(words.len(), raw.matches("<e>").count());
                    glosses += words.iter().filter(|w| !w.lines[2].is_empty()).count();
                } else if name != "VIN-el+" {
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
        if layout == Layout::TranscriptionInNote {
            assert_eq!(glosses, 2405);
        }
    }
}
