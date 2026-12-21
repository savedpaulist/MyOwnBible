//! Install MyBible databases without exposing half-written files to the watcher.
use anyhow::{Context, Result, ensure};
use std::{fs::File, io::Read, path::Path};
use tempfile::NamedTempFile;

fn database(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("sqlite3") || ext.eq_ignore_ascii_case("sqlite")
    })
}

pub fn import(source: &Path, dir: &Path) -> Result<usize> {
    ensure!(
        !dir.as_os_str().is_empty(),
        "Сначала выберите папку модулей"
    );
    std::fs::create_dir_all(dir)?;
    let mut input = File::open(source)?;
    let mut pending = Vec::new();
    let mut names = std::collections::HashSet::new();
    let mut remaining = 4_u64 * 1024 * 1024 * 1024;
    let mut stage = |path: &Path, reader: &mut dyn Read, size: u64| -> Result<()> {
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .context("Некорректное имя файла")?;
        ensure!(
            !name.contains([':', '\\']) && !name.starts_with('.'),
            "Некорректное имя: {name}"
        );
        let target = dir.join(name);
        ensure!(
            !target.try_exists()? && names.insert(name.to_lowercase()),
            "Модуль уже существует: {name}"
        );
        ensure!(
            size <= remaining && pending.len() < 512,
            "Слишком большой архив"
        );
        remaining -= size;
        let mut tmp = NamedTempFile::new_in(dir)?;
        let copied = std::io::copy(&mut reader.take(size + 1), &mut tmp)?;
        ensure!(copied == size, "Неверный размер: {name}");
        mybible::registry::classify_module(tmp.path())
            .with_context(|| format!("Не удалось прочитать модуль MyBible: {name}"))?;
        tmp.as_file().sync_all()?;
        pending.push((tmp, target));
        Ok(())
    };
    if database(source) {
        let len = input.metadata()?.len();
        stage(source, &mut input, len)?;
    } else {
        ensure!(
            source
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("zip")),
            "Выберите ZIP или SQLite3"
        );
        let mut archive = zip::ZipArchive::new(input)?;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index)?;
            if entry.is_dir() || !database(Path::new(entry.name())) {
                continue;
            }
            let path = entry
                .enclosed_name()
                .context("Недопустимый путь в архиве")?;
            ensure!(!entry.is_symlink(), "Ссылки в архиве не поддерживаются");
            let size = entry.size();
            stage(&path, &mut entry, size)?;
        }
    }
    let count = pending.len();
    ensure!(count > 0, "В архиве нет модулей SQLite3");
    for (tmp, target) in pending {
        tmp.persist_noclobber(target)?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn archive(path: &Path, entries: &[(&str, &[u8])]) {
        let mut writer = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in entries {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn imports_databases_and_preserves_originals() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("modules");
        drop(mybible::fixtures::bible(root.path(), "A"));
        let src = root.path().join("A.sqlite3");
        let data = std::fs::read(&src).unwrap();
        assert_eq!(import(&src, &dir).unwrap(), 1);
        assert!(import(&src, &dir).is_err());
        assert_eq!(std::fs::read(&src).unwrap(), data);
        let zip = root.path().join("test.ZIP");
        archive(
            &zip,
            &[
                ("folder/B.sqlite3", &data),
                ("C.SQLITE3", &data),
                ("notes.txt", b"ignore"),
            ],
        );
        assert_eq!(import(&zip, &dir).unwrap(), 2);
        for name in ["A.sqlite3", "B.sqlite3", "C.SQLITE3"] {
            assert_eq!(std::fs::read(dir.join(name)).unwrap(), data);
        }
        assert!(!dir.join("notes.txt").exists());
    }

    #[test]
    fn rejects_bad_archives_before_installing() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("modules");
        drop(mybible::fixtures::bible(root.path(), "A"));
        let data = std::fs::read(root.path().join("A.sqlite3")).unwrap();
        let zip = root.path().join("test.zip");
        for (name, bytes) in [
            ("../escape.sqlite3", data.as_slice()),
            ("bad.sqlite3", b"invalid".as_slice()),
            ("nested/B.sqlite3", &data),
        ] {
            archive(&zip, &[("B.sqlite3", &data), (name, bytes)]);
            assert!(import(&zip, &dir).is_err());
            assert_eq!(dir.read_dir().unwrap().count(), 0);
            assert!(!root.path().join("escape.sqlite3").exists());
        }
    }
}
