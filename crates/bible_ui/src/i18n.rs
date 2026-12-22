//! Small, dependency-free UI localization layer.
//!
//! Russian source strings are stable message identifiers. This keeps the
//! presentation crate independent from platform locale APIs and lets every
//! control switch language immediately after `settings.json` is updated.

use gpui_kit::{App, SharedString};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::services::app_services;

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn sync(cx: &App) {
    let english = is_english(cx);
    ENGLISH.store(english, Ordering::Relaxed);
    gpui_kit::component::set_locale(if english { "en" } else { "ru" });
}

pub(crate) fn english_active() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn tr_static(russian: &'static str) -> &'static str {
    if ENGLISH.load(Ordering::Relaxed) {
        english(russian)
    } else {
        russian
    }
}

/// Insert the value after translation so user text is never interpreted as a message key.
pub fn message(template: &'static str, value: impl std::fmt::Display) -> String {
    tr_static(template).replacen("{}", &value.to_string(), 1)
}

pub fn pair(
    template: &'static str,
    first: impl std::fmt::Display,
    second: impl std::fmt::Display,
) -> String {
    let mut parts = tr_static(template).splitn(3, "{}");
    format!(
        "{}{first}{}{second}{}",
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default()
    )
}

pub fn is_english(cx: &App) -> bool {
    app_services(cx).settings().interface_language == shell::settings::InterfaceLanguage::English
}

/// Book names in references follow the interface, even for an original-language module.
pub fn short_book(number: i64, cx: &App) -> Option<&'static str> {
    bible_domain::book_aliases::display_names(number, is_english(cx)).map(|(_, short)| short)
}

pub fn tr(cx: &App, russian: &'static str) -> SharedString {
    if !is_english(cx) {
        return russian.into();
    }
    english(russian).into()
}

pub fn text(cx: &App, russian: &str) -> String {
    if !is_english(cx) {
        return russian.to_owned();
    }
    english(russian).to_owned()
}

/// Only localize original built-in section names. Keep user renames verbatim.
pub fn plan_section(id: &str, name: &str, cx: &App) -> String {
    static DEFAULTS: std::sync::LazyLock<shell::reading_plan::ReadingPlan> =
        std::sync::LazyLock::new(|| shell::reading_plan::ReadingPlan::professor_horner(""));
    if DEFAULTS
        .sections
        .iter()
        .any(|s| s.id == id && s.name == name)
    {
        text(cx, name)
    } else {
        name.to_owned()
    }
}

pub fn error_message(error: &str) -> String {
    if !ENGLISH.load(Ordering::Relaxed) {
        return error.to_owned();
    }
    error
        .split(": ")
        .map(|part| {
            if let Some(detail) = part.strip_prefix("Нет связи с Google Drive (curl ") {
                format!("Could not connect to Google Drive (curl {detail}")
            } else if let Some(status) = part.strip_prefix("Google Drive вернул HTTP ") {
                format!("Google Drive returned HTTP {status}")
            } else {
                english(part).to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(": ")
}

fn english(russian: &str) -> &str {
    match russian {
        "Продолжить загрузку" => "Resume download",
        "Скачать вручную" => "Download manually",
        "Скопировать ссылку" => "Copy link",
        "Ссылка скопирована" => "Link copied",
        "Установить модель из файла" => "Install model from file",
        "Добавить модуль вручную из файлов" => "Add module from files",
        "Скачайте модули MyBible и выберите файл ZIP или SQLite3." => "Download MyBible modules and select a ZIP or SQLite3 file.",
        "Добавление модуля…" => "Adding module…",
        "Скопировано модулей: {}. Папка: {}. Исходный файл можно удалить из «Загрузок»." => "Modules copied: {}. Folder: {}. You can delete the original file from Downloads.",
        "Не удалось добавить модуль: {}" => "Could not add module: {}",
        "Включить AI-поиск" => "Enable AI search",
        "Опишите стих своими словами…" => "Describe the verse in your own words…",
        "AI-поиск" => "AI search",
        "Включить AI-поиск, скачать модель и векторы" => "Enable AI search and download model and vectors",
        "Скачивание…" => "Downloading…",
        "Скачать заново" => "Download again",
        "Ошибка загрузки" => "Download failed",
        "Установлено. Переключатель AI находится в панели поиска." => "Installed. Toggle AI in the search panel.",
        "331,5 МБ с GitHub. Поиск работает без интернета." => "331.5 MB from GitHub. Search works offline.",
        "Опишите стих своими словами. Поиск по смыслу охватывает переводы Библии." => "Describe the verse in your own words. Semantic search covers Bible translations.",
        "Скачайте модель в настройках → Общие → AI-поиск." => "Download the model in Settings → General → AI search.",
        "По смыслу · до 50 стихов" => "By meaning · up to 50 verses",
        "Загрузка модели AI…" => "Loading AI model…",
        "Подстрочник" => "Interlinear",
        "Авто" => "Auto",
        "Обычный текст" => "Plain text",
        "Оригинал в тексте" => "Original in text",
        "Оригинал в примечании" => "Original in note",
        "Слева" => "Left",
        "По центру" => "Center",
        "Справа" => "Right",
        "По направлению текста" => "Text direction",
        "По ширине" => "Justify",
        "Столбик" => "Column",
        "Строка" => "Row",
        "Сплошной текст" => "Continuous",
        "Стихи с новой строки" => "One verse per line",
        "Интервал" => "Gap",
        "Оригинал" => "Original",
        "Произношение" => "Pronunciation",
        "Перевод" => "Translation",
        "Цвет темы" => "Theme color",
        "Приглушённый" => "Muted",
        "Синий" => "Blue",
        "Зелёный" => "Green",
        "Оранжевый" => "Orange",
        "Фиолетовый" => "Purple",
        "Розовый" => "Pink",
        "Жёлтый" => "Yellow",
        "Показать" => "Show",
        "Скрыть" => "Hide",
        "Жирный" => "Bold",
        "Курсив" => "Italic",
        "Настройки" => "Settings",
        "Контекст" => "Context",
        "Общие" => "General",
        "Обучение" => "Learning",
        "Язык интерфейса" => "Interface language",
        "Русский" => "Russian",
        "Английский" => "English",
        "Язык" => "Language",
        "Загрузка модулей" => "Download modules",
        "Пути хранения" => "Storage paths",
        "Папка модулей" => "Modules folder",
        "Папка заметок" => "Notes folder",
        "Последние изменения" => "Recent changes",
        "Перейти к элементу" => "Go to item",
        "Не удалось открыть элемент" => "Could not open item",
        "Изменений пока нет" => "No changes yet",
        "Ранее" => "Older",
        "Новее" => "Newer",
        "Где скачать модули" => "Where to download modules",
        "Скачать модули MyBible, распаковать архивы и сложить файлы в одну папку." => {
            "Download MyBible modules, unpack the archives, and put the files in one folder."
        }
        "Поисковый индекс" => "Search index",
        "Реиндексировать модули" => "Reindex modules",
        "Индексация модулей" => "Indexing modules",
        "Индексация завершена" => "Indexing complete",
        "Полностью пересоздаёт индексы переводов, словарей и комментариев." => {
            "Fully rebuilds translation, dictionary, and commentary indexes."
        }
        "Подсказки" => "Help hints",
        "Показывать подсказки функций" => "Show feature hints",
        "Скрывает знаки вопроса и развёрнутые подсказки интерфейса." => {
            "Hides question marks and detailed interface hints."
        }
        "Файл настроек" => "Settings file",
        "По умолчанию" => "Defaults",
        "Авто — первый доступный перевод" => {
            "Auto — first available translation"
        }
        "Текущий модуль" => "Current module",
        "Компактный" => "Compact",
        "Обычный" => "Normal",
        "Крупный" => "Large",
        "Автоматически" => "Automatic",
        "Плотно" => "Dense",
        "Компактно" => "Compact",
        "Обычно" => "Normal",
        "Свободно" => "Relaxed",
        "Очень свободно" => "Very relaxed",
        "Выкл" => "Off",
        "По частям речи" => "By parts of speech",
        "В текущей вкладке" => "In current tab",
        "В новой вкладке" => "In new tab",
        "Внешний вид" => "Appearance",
        "Оформление окна" => "Window appearance",
        "Шрифты" => "Fonts",
        "Системные шрифты" => "System fonts",
        "Интерфейс приложения" => "Application interface",
        "Текст Библии" => "Bible text",
        "Чтение" => "Reading",
        "Горячие клавиши" => "Hotkeys",
        "Прокрутка активной вкладки" => "Active tab scrolling",
        "Скролл вверх" => "Scroll up",
        "Скролл вниз" => "Scroll down",
        "Скролл вверх по" => "Scroll up by",
        "Скролл вниз по" => "Scroll down by",
        "Стиху" => "Verse",
        "Странице" => "Page",
        "Назначить клавишу" => "Assign key",
        "Нажмите клавишу…" => "Press a key…",
        "Не назначена" => "Not assigned",
        "Сбросить" => "Reset",
        "Громкость +" => "Volume +",
        "Громкость −" => "Volume −",
        "Отключение звука" => "Mute",
        "Копирование" => "Copying",
        "Ссылки на источник" => "Source references",
        "Библия: вставлять ссылку" => "Bible: include reference",
        "Словари: вставлять ссылку на модуль" => {
            "Dictionaries: include module reference"
        }
        "Комментарии: вставлять ссылку на модуль" => {
            "Commentaries: include module reference"
        }
        "Положение ссылки" => "Reference position",
        "В начале" => "At the beginning",
        "В конце" => "At the end",
        "Просмотр" => "Preview",
        "Правка" => "Edit",
        "сохранено" => "saved",
        "не сохранено…" => "unsaved…",
        "Выбор книги" => "Choose book",
        "Выбор главы" => "Choose chapter",
        "Выбор стиха" => "Choose verse",
        "Содержание текста" => "Text content",
        "Переходы" => "Navigation",
        "Библейские ссылки" => "Bible links",
        "Перевод для новых вкладок" => "Translation for new tabs",
        "Цветовая тема" => "Color theme",
        "Предыдущая тема" => "Previous theme",
        "Следующая тема" => "Next theme",
        "Предпросмотр отменён" => "Preview cancelled",
        "Предпросмотр: Аналоговая" => "Preview: Analogous",
        "Название" => "Name",
        "Базовый цвет" => "Base color",
        "Создать тему" => "Create theme",
        "Редактор своей темы" => "Custom theme editor",
        "Все цвета темы" => "All theme colors",
        "Собрать 5 вариантов" => "Build 5 variants",
        "Собрать и применить мою тему" => "Build and apply my theme",
        "Изменение базового цвета сразу показывает аналоговую тему. «Создать тему» сохраняет варианты и выбирает аналоговый; «Отмена» возвращает прежнюю тему." => {
            "Changing the base color previews the analogous theme immediately. Create theme saves the variants and selects the analogous one; Cancel restores the previous theme."
        }
        "Каждый используемый приложением цвет настраивается отдельно. Название токена показано слева, color picker — в центре, пример назначения — справа. После настройки нажмите кнопку внизу списка." => {
            "Each color used by the app is configurable. The token is on the left, its color picker in the center, and an example on the right. Apply the theme using the button below."
        }
        "Удалить" => "Delete",
        "Удалить тег?" => "Delete tag?",
        "Удалить заметку?" => "Delete note?",
        "Удалить цепочку?" => "Delete chain?",
        "Удалить заметку…" => "Delete note…",
        "Эту операцию нельзя отменить" => {
            "This operation cannot be undone"
        }
        "Масштаб интерфейса" => "Interface scale",
        "Размер вкладок" => "Tab size",
        "Размер иконок" => "Icon size",
        "Ширина текста Библии" => "Bible text width",
        "Интервал между стихами" => "Verse spacing",
        "Размер шрифта интерфейса" => "Interface font size",
        "Размер текста Библии" => "Bible text size",
        "Левое меню" => "Left menu",
        "Размер текста правой панели" => "Right-panel text size",
        "Дополнительный масштаб панелей" => "Additional panel scale",
        "Подсветка морфологии" => "Morphology highlighting",
        "Открывать места Писания" => "Open Scripture references",
        "Библиотека" => "Library",
        "Статья" => "Article",
        "Текст" => "Text",
        "Поиск…" => "Searching…",
        "Статьи не найдены." => "No articles found.",
        "Поиск по словарям" => "Search dictionaries",
        "Искать также в тексте статьи" => "Also search article text",
        "Перейти к стиху" => "Go to verse",
        "Формат: Книга глава[:стих] — например, «Ин 3:16»" => {
            "Format: Book chapter[:verse] — for example, John 3:16"
        }
        "Книга не найдена — проверьте написание" => {
            "Book not found — check the spelling"
        }
        "Перейти к стиху…" => "Go to verse…",
        "Новая вкладка чтения" => "New reading tab",
        "Назад по истории" => "Back in history",
        "Вперёд по истории" => "Forward in history",
        "Настройки…" => "Settings…",
        "Левая панель" => "Left panel",
        "Нижняя панель" => "Bottom panel",
        "Команда…" => "Command…",
        "Ничего не найдено" => "Nothing found",
        "Вся Библия" => "Entire Bible",
        "возлюбил* мир, \"благодать и истина\", G26…" => {
            "loved* world, \"grace and truth\", G26…"
        }
        "Ветхий Завет" => "Old Testament",
        "Новый Завет" => "New Testament",
        "Выбрать все" => "Select all",
        "Снять все" => "Clear all",
        "Выполняется поиск по модулям…" => "Searching modules…",
        "Первый поиск может занять больше времени: приложение подготавливает поисковые индексы." => {
            "The first search may take longer while the application prepares search indexes."
        }
        "Введите слово, фразу в кавычках или Strong’s-номер. Поиск охватывает переводы, словари и комментарии." => {
            "Enter a word, a quoted phrase, or a Strong's number. Search covers Bibles, dictionaries, and commentaries."
        }
        "Обновляю результаты…" => "Updating results…",
        "Совпадений не найдено." => "No matches found.",
        "Найти" => "Search",
        "Источники" => "Sources",
        "Синхронизация" => "Synchronization",
        "Перенос данных" => "Data transfer",
        "Экспортировать…" => "Export…",
        "Импортировать…" => "Import…",
        "Google Drive подключён" => "Google Drive connected",
        "Есть неотправленные изменения" => "Changes pending upload",
        "Выполняется…" => "Working…",
        "Google Drive отключён" => "Google Drive disconnected",
        "Подключить Google Drive" => "Connect Google Drive",
        "OAuth-клиент…" => "OAuth client…",
        "Синхронизировать сейчас" => "Sync now",
        "Переподключить…" => "Reconnect…",
        "Выйти из Google-аккаунта" => "Sign out of Google account",
        "Выберите JSON-файл OAuth-клиента Google типа Desktop app." => {
            "Choose a Desktop app Google OAuth client JSON file."
        }
        "Конфликты синхронизации" => "Sync conflicts",
        "Выбрать эту версию" => "Choose this version",
        "Оформление стиха или слова" => "Verse or word styling",
        "Цепочка" => "Chain",
        "Тег" => "Tag",
        "Вопрос" => "Question",
        "Параллельное место" => "Cross-reference",
        "Удаление записи" => "Deleted record",
        "← Книги" => "← Books",
        "← Назад" => "← Back",
        "Вернуться к списку вопросов" => "Return to the question list",
        "+ До" => "+ Before",
        "+ Добавить ссылку на стих" => "+ Add verse link",
        "+ Новый вопрос" => "+ New question",
        "+ Новая заметка" => "+ New note",
        "+ Новая папка" => "+ New folder",
        "+ Новая цепочка" => "+ New chain",
        "+ Новый тег" => "+ New tag",
        "+ После" => "+ After",
        "Добавить причину" => "Add cause",
        "Добавить следствие" => "Add consequence",
        "+ Создать" => "+ Create",
        "+ Узел" => "+ Node",
        "⩒ слияние" => "⩒ merge",
        "⩓ ветвь" => "⩓ branch",
        "1:1 · Образец текста Писания" => "1:1 · Scripture text sample",
        "Бытие · Глава 1" => "Genesis · Chapter 1",
        "Введите вопрос" => "Enter a question",
        "Введите ответ" => "Enter an answer",
        "Вопросов пока нет." => "No questions yet.",
        "Вставить" => "Insert",
        "Вставить узел в разрыв этой связи" => {
            "Insert a node into this connection"
        }
        "Выберите заметку слева или создайте новую." => {
            "Select a note on the left or create one."
        }
        "Готово" => "Done",
        "Далее" => "Next",
        "Добавить" => "Add",
        "Добавить предпосылку перед узлом" => {
            "Add a premise before the node"
        }
        "Добавить следствие после узла" => {
            "Add a consequence after the node"
        }
        "Загрузка…" => "Loading…",
        "Заметки из выбранной папки и записи для изучения Библии синхронизируются напрямую с вашим Google Drive." => {
            "Notes and Bible study records sync directly with your Google Drive."
        }
        "Заметки отключены: укажите папку заметок в настройках." => {
            "Notes are disabled: choose a notes folder in Settings."
        }
        "Заметки отключены: укажите notes_dir в settings.json." => {
            "Notes are disabled: set notes_dir in settings.json."
        }
        "Заметок пока нет — создайте первую в поле ниже." => {
            "No notes yet — create the first one below."
        }
        "Заметок пока нет — создайте первую." => {
            "No notes yet — create the first one."
        }
        "Изменить" => "Edit",
        "Имя тега…" => "Tag name…",
        "Ин 3:16, Быт 1:1, John 3…" => "John 3:16, Gen 1:1…",
        "Комментарий к стиху" => "Verse note",
        "Добавить параллельный стих" => "Add cross-reference",
        "Каждое сохранение создаёт отдельную заметку." => {
            "Each save creates a separate note."
        }
        "Удалить заметку" => "Delete note",
        "Модуль Библии для предпросмотра" => "Bible module for preview",
        "Мой комментарий к стиху…" => "My verse note…",
        "Нажмите на заголовок выше, чтобы выбрать книгу." => {
            "Click the heading above to choose a book."
        }
        "Название новой цепочки…" => "New chain title…",
        "Название новой папки" => "New folder name",
        "Название цепочки…" => "Chain title…",
        "Обратные ссылки" => "Backlinks",
        "Обратных ссылок нет." => "No backlinks.",
        "Ок" => "OK",
        "Оставить мои" => "Keep mine",
        "Ответ получен" => "Answered",
        "Отмена" => "Cancel",
        "Выйти" => "Exit",
        "Выйти из MyOwnBible?" => "Exit MyOwnBible?",
        "Панель справа" => "Right panel",
        "Папка/Название новой заметки" => "Folder/New note title",
        "Перезагрузить" => "Reload",
        "Поиск по всем переводам Библии" => {
            "Search all Bible translations"
        }
        "Ссылка: Рим 6 14 или Суд 7:2" => "Reference: Rom 6 14 or Judg 7:2",
        "Предыдущая глава" => "Previous chapter",
        "Проверка шрифта на греческом, английском, русском и иврите в контексте выбранного профиля. Недостающие глифы могут отображаться системным fallback-шрифтом." => {
            "Preview Greek, English, Russian, and Hebrew in the selected font profile. Missing glyphs may use a system fallback font."
        }
        "Пустая цепочка. Добавьте первый узел — ссылку на стих и утверждение." => {
            "This chain is empty. Add the first node with a verse link and statement."
        }
        "Редактировать" => "Edit",
        "С этим тегом пока нет стихов." => "No verses have this tag yet.",
        "Следующая глава" => "Next chapter",
        "Словарь · Статья «Логос»" => "Dictionary · “Logos” entry",
        "Ссылка" => "Link",
        "Ссылки через запятую — как в палитре перехода (Ин 3:16)." => {
            "Comma-separated references, as in the passage palette (John 3:16)."
        }
        "Ссылки: Ин 3:16, Рим 5:8…" => "References: John 3:16, Rom 5:8…",
        "Тегов пока нет — поставьте первый из меню стиха («Теги стиха…»)." => {
            "No tags yet — add the first one from the verse menu."
        }
        "Убрать ссылку" => "Remove link",
        "Установите хотя бы один перевод Библии." => {
            "Install at least one Bible translation."
        }
        "Утверждение…" => "Statement…",
        "Файл изменён на диске (внешняя правка)." => {
            "The file was modified externally."
        }
        "Фильтр или новая цепочка…" => "Filter or new chain…",
        "Фильтр или новый тег…" => "Filter or new tag…",
        "Фильтр цепочек…" => "Filter chains…",
        "Экспорт создаёт папку с заметками Markdown и файлом bibleown.json. Для экспорта и импорта Google Drive не требуется." => {
            "Export creates a folder with Markdown notes and bibleown.json. Google Drive is not required for export or import."
        }
        "Ширина колонки чтения" => "Reading column width",
        "Межстрочный интервал" | "Межстрочное расстояние" => {
            "Line spacing"
        }
        "Между столбиками" => "Column gap",
        "Семейство шрифта" => "Font family",
        "Размер шрифта" => "Font size",
        "Цветовая схема морфологии" => "Morphology color scheme",
        "График употребляемости" => "Usage chart",
        "Независимый шрифт окна графика употребляемости. Значение «По умолчанию» наследует шрифт интерфейса." => {
            "Independent font for the usage-chart window. Default inherits the interface font."
        }
        "Размер текста окна графика. Значение «По умолчанию» использует размер интерфейса." => {
            "Usage-chart text size. Default uses the interface size."
        }
        "Курсор" => "Cursor",
        "Синхронизировать выделение во вкладках" => "Sync selection in linked tabs",
        "Отображать курсор" => "Show cursor",
        "Показывать блочный курсор в стиле VIM на выбранном слове." => {
            "Show a VIM-style block cursor on the selected word."
        }
        "Масштаб текста иврита" => "Hebrew text scale",
        "Положительный коэффициент для увеличения текста в еврейских модулях." => {
            "Positive multiplier that enlarges text in Hebrew modules."
        }
        "Контрастность морфологии" => "Morphology contrast",
        "Регулирует яркость и насыщенность цветов раскраски морфологии." => {
            "Adjusts the brightness and saturation of morphology highlighting colours."
        }
        "Критический аппарат" => "Critical apparatus",
        "Номера стихов" => "Verse numbers",
        "Открывать ссылки" => "Open links",
        "Обзор…" => "Browse…",
        "Выбрать папку в проводнике" => "Choose a folder",
        "Применить" => "Apply",
        "Обновить список" => "Refresh list",
        "Не выбрано — заметки отключены" => {
            "Not selected — notes are disabled"
        }
        "Папка с базами модулей MyBible (*.sqlite3). Выберите её через проводник или вставьте путь вручную." => {
            "Folder containing MyBible module databases (*.sqlite3). Choose it or paste the path manually."
        }
        "Папка Markdown-хранилища (например, Obsidian). Пустое значение отключает заметки." => {
            "Markdown vault folder (for example, Obsidian). An empty value disables notes."
        }
        "Изменение языка применяется сразу во всех окнах приложения." => {
            "The language change is applied immediately in every application window."
        }
        "Перевод, который будет выбран при открытии нового окна чтения." => {
            "Translation selected when a new reading tab is opened."
        }
        "Увеличивает или уменьшает элементы и отступы во всех окнах." => {
            "Scales controls and spacing in every window."
        }
        "Ограничивает ширину текстовой колонки. Полезно для чтения на широких мониторах." => {
            "Limits the text column width for comfortable reading on wide displays."
        }
        "Меняет отступ между стихами. Расстояние между строками настраивается в разделе «Шрифты»." => {
            "Adjusts the gap between verses. Set line spacing under Fonts."
        }
        "Основное семейство для меню, кнопок, заголовков и всех рабочих окон. Список берётся из шрифтов, доступных GPUI в системе." => {
            "Main font for menus, buttons, headings, and application windows."
        }
        "Базовый кегль интерфейса. Масштаб окна применяется дополнительно." => {
            "Base interface font size; window scale is applied separately."
        }
        "Независимый шрифт текста Писания. Значение «По умолчанию» наследует шрифт интерфейса." => {
            "Independent Scripture font. Default inherits the interface font."
        }
        "Размер основного текста иврита, греческого и переводов Библии." => {
            "Main font size for Hebrew, Greek, and Bible translations."
        }
        "Шрифт правой панели и областей с общим профилем." => {
            "Font used by the right panel and related areas."
        }
        "Базовый кегль боковых панелей. Относительные подписи сохраняют визуальную иерархию." => {
            "Base side-panel font size; relative labels retain their hierarchy."
        }
        "Тонкая подстройка поверх базового размера шрифта." => {
            "Fine adjustment on top of the base font size."
        }
        "Цвета можно переопределить в разделе morphology_colors файла settings.json." => {
            "Colors can be overridden in the morphology_colors section of settings.json."
        }
        "Показывать текстологические пометки ({…}, 「…」, <n>…) в переводе." => {
            "Show textual-critical marks ({…}, 「…」, <n>…) in translations."
        }
        "Показывать номера стихов в отдельной колонке." => {
            "Show verse numbers in a separate column."
        }
        "Куда открываются перекрёстные ссылки, результаты поиска и переходы из статей." => {
            "Where cross-references, search results, and article links open."
        }
        "Назад (Ctrl+Alt+←)" => "Back (Ctrl+Alt+←)",
        "Вперёд (Ctrl+Alt+→)" => "Forward (Ctrl+Alt+→)",
        "Перейти к месту (Ctrl+P)" => "Go to passage (Ctrl+P)",
        "Поиск" => "Search",
        "Словари" => "Dictionaries",
        "Перекрёстные ссылки к стиху" => "Verse cross-references",
        "Мой комментарий к стиху" => "My verse note",
        "Теги стиха" => "Verse tags",
        "Добавить стих в цепочку" => "Add verse to chain",
        "Правая панель" => "Right panel",
        "СТИХ" => "VERSE",
        "Слово" => "Word",
        "Стих" => "Verse",
        "Тег стиха…" => "Verse tag…",
        "Добавить в цепочку…" => "Add to chain…",
        "Копировать слово" => "Copy word",
        "Копировать" => "Copy",
        "Копировать стих" => "Copy verse",
        "Подробнее — панель «Слово»" => "More details — Word panel",
        "Изменить теги…" => "Edit tags…",
        "Фон" => "Background",
        "Цвет шрифта" => "Text color",
        "Подчёркивание" => "Underline",
        "Снять" => "Clear",
        "Снять всё" => "Clear all",
        "Морфология" => "Morphology",
        "Открыть в словаре" => "Open in dictionary",
        "Искать слово" => "Search word",
        "Найти это слово в переводах" => "Find this word in translations",
        "Найти номер Strong's в переводах" => {
            "Find this Strong's number in translations"
        }
        "Словарь Strong's:" => "Strong's dictionary:",
        "Открыть перевод" => "Open translation",
        "+ Добавить параллельное место" => "+ Add cross-reference",
        "Мои параллельные места" => "My cross-references",
        "Удалить параллельное место" => "Remove cross-reference",
        "Комментарий привязан к активному переводу стиха." => {
            "The note is linked to the active verse translation."
        }
        "Сохранить" => "Save",
        "Пустой текст удаляет комментарий." => {
            "Empty text deletes the note."
        }
        "Другие переводы" => "Other translations",
        "Параллельные ссылки" => "Cross-references",
        "Комментарии" => "Commentaries",
        "Модули комментариев не найдены." => {
            "No commentary modules found."
        }
        "Заметки" => "Notes",
        "Теги" => "Tags",
        "Добавить тег" => "Add tag",
        "Имя нового тега…" => "New tag name…",
        "Новый тег" => "New tag",
        "Новая заметка" => "New note",
        "Создать новый тег" => "Create new tag",
        "Создать новую заметку" => "Create new note",
        "Создать новую цепочку" => "Create new chain",
        "Новая цепочка" => "New chain",
        "Комментариев пока нет." => "There are no comments yet.",
        "Цепочки" => "Chains",
        "Вопросы" => "Questions",
        "Кликните по слову в тексте чтения" => {
            "Click a word in the reading text."
        }
        "Кликните по стиху в тексте чтения." => {
            "Click a verse in the reading text."
        }
        "Другие переводы не найдены." => "No other translations found.",
        "Нет комментария к этому стиху." => {
            "No commentary for this verse."
        }
        "Нет параллельных мест для этого стиха." => {
            "No cross-references for this verse."
        }
        "Расшифровка недоступна." => "Explanation is unavailable.",
        "Статья не найдена в Strong's-словаре." => {
            "No entry found in the Strong's dictionary."
        }
        "Для этого слова нет данных Strong's и морфологии." => {
            "No Strong's or morphology data is available for this word."
        }
        "Развернуть меню" => "Expand menu",
        "Свернуть меню" => "Collapse menu",
        "Показать или скрыть содержимое" => "Show or hide content",
        "Новая вкладка" => "New tab",
        "Библия" => "Bible",
        "Точное" => "Exact",
        "Частичное" => "Partial",
        "Похожее" => "Similar",
        "Учитывать диакритику/огласовки" => {
            "Respect diacritics/vowel marks"
        }
        "Уч.Диак." => "Diacritics",
        "Источники и книги поиска" => "Search sources and books",
        "Выбранные книги Библии" => "Selected Bible books",
        "Все" => "All",
        "Тора" => "Torah",
        "Исторические книги" => "Historical books",
        "Поэтические книги" => "Poetic books",
        "Большие пророки" => "Major prophets",
        "Малые пророки" => "Minor prophets",
        "Евангелия и Деяния" => "Gospels and Acts",
        "Послания Павла" => "Pauline epistles",
        "Соборные послания" => "General epistles",
        "Откровение" => "Revelation",
        "Словарь" => "Dictionary",
        "Заметка" => "Note",
        "Состояние вкладок" => "Tab state",
        "Закрыть вкладку" => "Close tab",
        "Действия вкладки" => "Tab actions",
        "Восстановить размер" => "Restore size",
        "Развернуть вкладку" => "Maximize tab",
        "Закрыть разделение" => "Close split view",
        "Форма курсора" => "Cursor shape",
        "Блок" => "Block",
        "Узкий блок" => "Narrow block",
        "Палочка" => "Bar",
        "Мигание курсора" => "Blink cursor",
        "Показывать курсор на выбранном слове." => {
            "Show the cursor on the selected word."
        }
        "Список вкладок" => "Tab list",
        "Прервать" => "Cancel",
        "Синхронизация прервана" => "Sync cancelled",
        "Синхронизировать" => "Synchronize",
        "Убрать из синхронизации" => "Remove from sync group",
        "▸ Комментарий" => "▸ Comment",
        "▾ Комментарий" => "▾ Comment",
        "Кратко" => "Brief",
        "Подробно" => "Detailed",
        "Загрузка текста…" => "Loading text…",
        "Место отсутствует в выбранном модуле." => {
            "Passage unavailable in this module."
        }
        "План" => "Plan",
        "Откройте ещё одну вкладку Библии" => "Open another Bible tab",
        "жёлтый" => "Yellow",
        "зелёный" => "Green",
        "синий" => "Blue",
        "розовый" => "Pink",
        "оранжевый" => "Orange",
        "фиолетовый" => "Purple",
        "<p>Статья не найдена.</p>" => "<p>Article not found.</p>",
        "цепочка не найдена (удалена?)" => {
            "Chain not found. It may have been deleted."
        }
        "Как в цепочке" => "Same as the chain",
        "Текущий перевод" => "Current translation",
        "Граф" => "Graph",
        "Добавить стих" => "Add verse",
        "Параллельный стих" => "Parallel verse",
        "Добавить основание" => "Add premise",
        "Вставить стих между узлами" => "Insert verse between nodes",
        "Цепочка уже закрыта" => "This chain is already closed",
        "Добавьте ссылку или утверждение." => {
            "Add a reference or a statement."
        }
        "Цепочек пока нет — создайте первую выше." => {
            "No chains yet. Create one above."
        }
        "По фильтру ничего не найдено." => "No matches for this filter.",
        "(без названия)" => "(untitled)",
        "Добавить ссылку на стих" => "Add verse reference",
        "узел" => "node",
        "Убрать связь" => "Remove link",
        "первый словарь, где есть статья" => {
            "first dictionary with an entry"
        }
        "Количество употреблений по книгам текущего модуля" => {
            "Occurrences by book in this module"
        }
        "+ Добавить свой комментарий" => "+ Add my comment",
        "Меню слова" => "Word menu",
        "Контекстное меню слова" => "Word context menu",
        "Закрыть нижнюю панель" => "Close bottom panel",
        "В 1 цепочке:" => "In one chain:",
        "Не удалось сохранить предыдущую заметку. Откройте её, чтобы проверить изменения." => {
            "Failed to save the previous note. Open it to check your changes."
        }
        "Полужирный" => "Bold",
        "Зачёркивание" => "Strikethrough",
        "Выделение цветом" => "Highlight",
        "Заголовок" => "Heading",
        "Список" => "List",
        "Цитата" => "Quote",
        "Код" => "Code",
        "Библейский стих" => "Bible verse",
        "Вставить стих с текстом" => "Insert verse with text",
        "Статья словаря" => "Dictionary entry",
        "Комментарий" => "Commentary",
        "Другая заметка" => "Another note",
        "Выберите стих" => "Choose verse",
        "Модуль/Тема, например Strong/G3056" => "Module/Topic, e.g. Strong/G3056",
        "Модуль/Ссылка, например Комментарий/Ин 3:16" => {
            "Module/Reference, e.g. Commentary/John 3:16"
        }
        "Название или путь заметки внутри хранилища" => {
            "Note title or path within the vault"
        }
        "Вставить ссылку на стих" => "Insert verse link",
        "Выделенный текст изменился. Откройте окно ссылки заново." => {
            "The selection changed. Reopen the link dialog."
        }
        "Укажите адрес ссылки без квадратных скобок и переноса строки." => {
            "Enter a link without square brackets or line breaks."
        }
        "Цель не найдена. Проверьте название заметки, модуль или место Писания." => {
            "Target not found. Check the note title, module or Bible reference."
        }
        "Хранилище заметок сменилось — вкладка относится к прежнему." => {
            "This tab belongs to the previous notes vault."
        }
        "Заметки отключены: укажите notes_dir в настройках." => {
            "Notes are disabled. Set the notes folder in Settings."
        }
        "Название шаблона" => "Template title",
        "Текст новой заметки в Markdown" => "New note text in Markdown",
        "Папка, например Дневник/2026" => "Folder, e.g. Journal/2026",
        "Укажите имя шаблона и шаблон названия." => {
            "Enter a template name and a title pattern."
        }
        "Шаблоны сохранены." => "Templates saved.",
        "Новый шаблон" => "New template",
        "Имя шаблона" => "Template name",
        "Название новой заметки" => "New note title",
        "В название" => "Into title",
        "Папка по умолчанию" => "Default folder",
        "Выбрать папку…" => "Choose folder…",
        "Корень хранилища" => "Vault root",
        "Текст заметки" => "Note text",
        "В текст" => "Into text",
        "Дата: ГГГГ-ММ-ДД; время в имени использует ЧЧ-ММ, чтобы путь оставался допустимым." => {
            "Dates use YYYY-MM-DD. Times in file names use HH-MM to keep paths valid."
        }
        "Шаблоны заметок" => "Note templates",
        "Закрыть" => "Close",
        "Поиск по вопросам и ответам…" => "Search questions and answers…",
        "Вопрос не найден." => "Question not found.",
        "Сохранённый вопрос не найден." => "Saved question not found.",
        "Этот вопрос уже закрыт." => "This question is already closed.",
        "Ничего не найдено." => "No matches.",
        "Удалить вопрос…" => "Delete question…",
        "Удалить вопрос?" => "Delete question?",
        "Вопрос, ответ и ссылки на стихи будут удалены." => {
            "The question, answer and verse links will be deleted."
        }
        "Ответ" => "Answer",
        "Для плана чтения не найден модуль Библии" => {
            "No Bible module found for the reading plan"
        }
        "Добавьте хотя бы одну ссылку или утверждение." => {
            "Add at least one reference or statement."
        }
        "Новый вопрос или поиск существующего…" => {
            "New question or search existing questions…"
        }
        "Введите вопрос." => "Enter a question.",
        "Перейти: Рим 5 7, Rom 4 6, Ρωμ 4 6" => "Go to Rom 5 7, Рим 4 6, Ρωμ 4 6",
        "Поиск по тексту всех переводов Библии" => {
            "Search all Bible translations"
        }
        "Чтение закончено — снять отметку" => {
            "Reading complete — click to unmark"
        }
        "Закончил чтение" => "Finished reading",
        "Искать по тегам…" => "Search tags…",
        "Цвет слова" => "Word color",
        "Сбросить фон и цвет слова" => "Reset word background and text color",
        "Цвет стиха" => "Verse color",
        "Тег выделенных стихов…" => "Tag selected verses…",
        "Добавить параллельное место для выделенных стихов" => {
            "Add a cross-reference for selected verses"
        }
        "Добавить вопрос…" => "Add question…",
        "Выбор модуля" => "Select module",
        "Назад" => "Back",
        "Вперёд" => "Forward",
        "Меню выбранных стихов" => "Selected verses menu",
        "Снять выделение" => "Clear selection",
        "Выбрать другую цепочку" => "Choose another chain",
        "Отдельный узел" => "Separate node",
        "= Параллель" => "= Parallel",
        "+ Часть вывода" => "+ Part of conclusion",
        "↑ Основание" => "↑ Premise",
        "↓ Следствие" => "↓ Consequence",
        "Неизвестная книга" => "Unknown book",
        "Добавить вопрос" => "Add question",
        "Или добавить стих к существующему вопросу:" => {
            "Or add the verse to an existing question:"
        }
        "Есть пустые секции или нераспределённые книги" => {
            "Some sections are empty or books are unassigned"
        }
        "Выберите установленный модуль Библии" => {
            "Select an installed Bible module"
        }
        "Выбранная дата раньше начала плана" => {
            "The selected date precedes the plan start"
        }
        "Выберите модуль" => "Choose module",
        "План профессора Хорнера" => "Professor Horner’s reading plan",
        "Настроить план" => "Configure plan",
        "Прочитано — нажмите, чтобы снять отметку" => {
            "Read — click to unmark"
        }
        "Отметить выбранный день прочитанным" => {
            "Mark selected day as read"
        }
        "Открыть прочитанный день" => "Open completed day",
        "Выгрузить план в новую вкладку" => "Open plan in a new tab",
        "Пустая секция — переместите сюда книги" => {
            "Empty section — move books here"
        }
        "Настройка плана" => "Plan settings",
        "Модуль Библии" => "Bible module",
        "Обязательная дата начала" => "Required start date",
        "Глав в день" => "Chapters per day",
        "Одна глава из каждой секции" => "One chapter per section",
        "Сохранить план" => "Save plan",
        "Вс" => "Sun",
        "Пн" => "Mon",
        "Вт" => "Tue",
        "Ср" => "Wed",
        "Чт" => "Thu",
        "Пт" => "Fri",
        "Сб" => "Sat",
        "Январь" => "January",
        "Февраль" => "February",
        "Март" => "March",
        "Апрель" => "April",
        "Май" => "May",
        "Июнь" => "June",
        "Июль" => "July",
        "Август" => "August",
        "Сентябрь" => "September",
        "Октябрь" => "October",
        "Ноябрь" => "November",
        "Декабрь" => "December",
        "Пустая папка" => "Empty folder",
        "План чтения" => "Reading plan",
        "Поиск по тегам…" => "Search tags…",
        "Перенести в корень" => "Move to root",
        "Заметок пока нет — создайте первую выше." => {
            "No notes yet. Create one above."
        }
        "История версий" => "Version history",
        "Нет сохранённых версий" => "No saved versions",
        "Пустая заметка" => "Empty note",
        "Восстановить" => "Restore",
        "Задача" => "Task",
        "Разделитель" => "Divider",
        "Дата" => "Date",
        "Изображение" => "Image",
        "Рисунок" => "Drawing",
        "Новая папка" => "New folder",
        "+ Заметка" => "+ Note",
        "+ Из шаблона" => "+ Template",
        "+ Папка" => "+ Folder",
        "Создать по шаблону" => "Create from template",
        "Шаблоны…" => "Templates…",
        "Последняя синхронизация только что" => {
            "Last synced just now"
        }
        "Выберите JSON-файл OAuth-клиента Google" => {
            "Choose Google OAuth client JSON"
        }
        "Выберите папку, в которой создать экспорт" => {
            "Select an export folder"
        }
        "Выберите экспортированную папку BibleOWN" => {
            "Select the exported BibleOWN folder"
        }
        "Импорт завершён. Разные версии одной записи доступны в разделе «Конфликты»." => {
            "Import complete. Different versions of a record are available under Conflicts."
        }
        "Не удалось открыть выбор файла или папки." => {
            "Could not open the file or folder picker."
        }
        "Нажмите на столбик, чтобы показать стихи" => {
            "Click a bar to see verses"
        }
        "Подсчитываю употребления во всём модуле…" => {
            "Counting occurrences in the entire module…"
        }
        "по Strong’s" => "by Strong’s number",
        "по точному слову" => "by exact word",
        "Добавить параллельное место" => "Add cross-reference",
        "Мысль к стиху (необязательно)" => {
            "Thought on this verse (optional)"
        }
        "Рим 6:14" => "Rom 6:14",
        "По стих включительно (необязательно)" => {
            "Through verse (optional)"
        }
        "Ссылка не распознана." => "Reference not recognized.",
        "Последний стих отсутствует в выбранной главе." => {
            "The last verse is missing from the selected chapter."
        }
        "Последний стих должен быть не меньше первого." => {
            "The last verse must be at least the first verse."
        }
        "Загрузка стихов…" => "Loading verses…",
        "Стихи отсутствуют." => "No verses available.",
        "Глава" => "Chapter",
        "Поиск ссылки…" => "Search references…",
        "Стихи не найдены." => "No verses found.",
        "Ожидаю индексацию переводов…" => {
            "Waiting for translations to be indexed…"
        }
        "В текущем модуле стих отсутствует." => {
            "Verse unavailable in this module."
        }
        "Параллельные места" => "Cross-references",
        "Модуль" => "Module",
        "Стих не найден." => "Verse not found.",
        "Нажмите, чтобы перейти" => "Click to go to verse",
        "В этом модуле стих отсутствует." => {
            "Verse unavailable in this module."
        }
        "Цепочка закрыта" => "Chain closed",
        "Добавить недостающую часть" => "Add missing part",
        "Вставить стих в связь" => "Insert verse into link",
        "Свернуть" => "Collapse",
        "Новый узел" => "New node",
        "Параллельное свидетельство" => "Parallel evidence",
        "Основание для выбранного вывода" => {
            "Premise for selected conclusion"
        }
        "Следствие" => "Consequence",
        "Вставка между узлами" => "Insert between nodes",
        "Изменить узел" => "Edit node",
        "Фокус" => "Focus",
        "✓ Готово" => "✓ Done",
        "Перемещение" => "Move",
        "+ Стих" => "+ Verse",
        "+ Мысль" => "+ Thought",
        "Отменить изменение" => "Undo change",
        "Детали" => "Details",
        "Скрыть детали" => "Hide details",
        "Упорядочить" => "Arrange",
        "Уменьшить" => "Zoom out",
        "Увеличить" => "Zoom in",
        "Добавьте первый стих через «+ Стих» или начните с собственной мысли." => {
            "Add the first verse with “+ Verse” or start with your own thought."
        }
        "= Параллельное свидетельство" => "= Parallel evidence",
        "Выберите вывод на графе" => "Select a conclusion in the graph",
        "Связать" => "Link",
        "Добавить следствие или протянуть стрелку" => {
            "Add consequence or drag an arrow"
        }
        "Размер номера стиха" => "Verse number size",
        "Библия: брать текст в кавычки" => {
            "Enclose Bible text in quotation marks"
        }
        "Сохранить как отдельную тему" => "Save as a separate theme",
        "Предпросмотр интерфейса" => "Interface preview",
        "Предпросмотр текста Библии" => "Bible text preview",
        "Предпросмотр боковых панелей" => "Sidebar preview",
        "Системный шрифт (по умолчанию)" => "System font (default)",
        "Поиск · Библиотека · Настройки" => "Search · Library · Settings",
        "Греческий" => "Greek",
        "Λόγος — значение и употребление" => {
            "Λόγος — meaning and usage"
        }
        "Словарная статья и комментарий" => {
            "Dictionary entry and commentary"
        }
        "Ожидает первого изменения настроек." => {
            "Waiting for the first settings change."
        }
        "720 px — компактно" => "720 px — compact",
        "880 px — стандарт" => "880 px — standard",
        "1040 px — широко" => "1040 px — wide",
        "1200 px — очень широко" => "1200 px — extra wide",
        "Выберите папку для хранилища заметок" => {
            "Select a notes vault folder"
        }
        "Выберите папку с модулями MyBible" => {
            "Select the MyBible modules folder"
        }
        "Ожидаю выбор папки…" => "Waiting for folder selection…",
        "Папка не выбрана." => "No folder selected.",
        "Выбор папки отменён." => "Folder selection cancelled.",
        "Диалог выбора папки закрылся без результата." => {
            "Folder picker closed without a selection."
        }
        "Последнее изменение успешно записано в settings.json." => {
            "Last change saved to settings.json."
        }
        "Папка заметок применена." => "Notes folder updated.",
        "Хранилище заметок отключено." => "Notes vault disabled.",
        "Не удалось открыть хранилище заметок. Подробности — в журнале." => {
            "Could not open the notes vault. See the log for details."
        }
        "Укажите папку с модулями MyBible." => {
            "Specify the MyBible modules folder."
        }
        "Модуль «{}» не найден." => "Module “{}” not found.",
        "Кн.{}" => "Book {}",
        "Не удалось загрузить расположение графа — {}" => {
            "Could not load graph layout — {}"
        }
        "не разобрал ссылку: {}" => "Unrecognized reference: {}",
        "узлов: {}" => "Nodes: {}",
        "Искать {}" => "Search for {}",
        "В {} цепочках:" => "In {} chains:",
        "Вставить ссылку · {}" => "Insert link · {}",
        "Не удалось сохранить: {}" => "Could not save: {}",
        "Не удалось удалить: {}" => "Could not delete: {}",
        "Ответ получен {}" => "Answered {}",
        "Создан {}" => "Created {}",
        "Отмечен {}" => "Marked {}",
        "Кн. {}" => "Book {}",
        "Книга {}" => "Book {}",
        "Не удалось сохранить модуль плана: {}" => {
            "Could not save the plan module: {}"
        }
        "Не удалось сформировать план: {}" => {
            "Could not create the plan: {}"
        }
        "Не удалось сохранить выполнение плана: {}" => {
            "Could not save reading progress: {}"
        }
        "Не удалось изменить тег: {}" => "Could not change the tag: {}",
        "Не удалось поставить тег: {}" => "Could not apply the tag: {}",
        "Не удалось создать тег: {}" => "Could not create the tag: {}",
        "Не удалось сохранить узел: {}" => "Could not save the node: {}",
        "Не удалось создать цепочку: {}" => "Could not create the chain: {}",
        "Не удалось сохранить вопрос: {}" => {
            "Could not save the question: {}"
        }
        "{} — текст недоступен" => "{} — text unavailable",
        "План на {} прочитан" => "Reading completed for {}",
        "Strong's {} — в словаре" => "Strong’s {} — in dictionary",
        "Не удалось прочитать стих: {}" => "Could not read the verse: {}",
        "стих · {}" => "Verse · {}",
        "Создать тег «{}»" => "Create tag “{}”",
        "{} — выберите место вставки" => "{} — choose insertion point",
        "Создать цепочку «{}» и добавить" => "Create chain “{}” and add",
        "Не удалось сохранить модуль: {}" => {
            "Could not save the module: {}"
        }
        "Секция {}" => "Section {}",
        "Не удалось сохранить отметку: {}" => {
            "Could not save completion: {}"
        }
        "Переместить в «{}»" => "Move to “{}”",
        "{} гл." => "{} ch.",
        "Не удалось показать тему: {}" => "Could not preview theme: {}",
        "Не удалось собрать тему: {}" => "Could not build theme: {}",
        "Не удалось сохранить тему: {}" => "Could not save theme: {}",
        "Не удалось сохранить settings.json: {}" => {
            "Could not save settings.json: {}"
        }
        "Папка не найдена: {}" => "Folder not found: {}",
        "Не удалось сохранить настройки: {}" => {
            "Could not save settings: {}"
        }
        "Папка заметок не найдена: {}" => "Notes folder not found: {}",
        "Не удалось открыть проводник: {}" => {
            "Could not open file manager: {}"
        }
        "{} (не найден сейчас)" => "{} (currently unavailable)",
        "Перенести в {}" => "Move to {}",
        "Данные экспортированы в {}" => "Data exported to {}",
        "Не удалось сохранить тему в settings.json: {}" => {
            "Could not save theme to settings.json: {}"
        }
        "{} стихов" => "{} verses",
        "Употребляемость: {}" => "Occurrences: {}",
        "Глава {}" => "Chapter {}",
        "Индексируется {}" => "Indexing {}",
        "Из {} ↓" => "From {} ↓",
        "Не удалось сохранить расположение графа — {}" => {
            "Could not save graph layout — {}"
        }
        "{} глав в день · начало {}" => "{} chapters per day · starts {}",
        "Есть пропущенный день: {}. Сейчас будет выгружен выбранный день {}." => {
            "You missed {}. Opening the selected day, {}."
        }
        "Нет связи с Google Drive" => "Could not connect to Google Drive",
        "Подключите Google Drive заново" => "Reconnect Google Drive",
        "Время входа истекло." => "Sign-in timed out.",
        "Добавьте файл OAuth-клиента Google" => {
            "Add the Google OAuth client file"
        }
        "Срок доступа истёк. Подключите Google Drive заново" => {
            "Access expired. Reconnect Google Drive."
        }
        "Закрыть настройки" => "Close settings",
        "Моя тема" => "My theme",
        "Предпросмотр темы" => "Theme preview",
        "Редактор загружает текущую тему. Каждое движение ползунка сразу применяется ко всему приложению без сохранения. Кнопка внизу сохраняет результат отдельно как тему «Моя тема», а «Отмена» возвращает исходную тему." => {
            "The editor previews changes across the app as you move the sliders. Save a separate copy as “My theme” or cancel to restore the original."
        }
        "Текущая редакция сохранена отдельной темой «Моя тема»." => {
            "Saved a separate copy as “My theme”."
        }
        "Первоначальная настройка" => "Initial setup",
        "Выберите язык и папки модулей/заметок на странице «Общие», затем тему и масштаб на странице «Внешний вид». Модули нужно скачать, распаковать из архивов в одну папку и указать эту папку здесь." => {
            "Choose the interface language and module/notes folders on General, then choose a theme and scale on Appearance. Modules must be downloaded, unpacked from their archives into one folder, and that folder selected here."
        }
        "Завершить настройку" => "Finish setup",
        "Шаблон названия, например {date} {title}" => {
            "Title pattern, e.g. {date} {title}"
        }
        "Послания Павла I" => "Pauline Epistles I",
        "Послания и Откровение" => "Epistles and Revelation",
        "Поэзия и мудрость" => "Poetry and Wisdom",
        "Псалмы" => "Psalms",
        "Ранняя история" => "Early History",
        "Поздняя история" => "Later History",
        "Не указана дата начала плана" => "Set the plan start date",
        "Неверная дата начала плана" => "Invalid plan start date",
        "В плане нет секций" => "The plan has no sections",
        "Одна книга не может находиться в двух секциях" => {
            "A book cannot belong to two sections"
        }
        "База вопросов недоступна." => "Question database unavailable.",
        "Вопрос удалён" => "Question deleted",
        "Не удалось открыть секцию «{}»: {}" => {
            "Could not open section “{}”: {}"
        }
        "Каталог модулей применён. Найдено модулей: {}." => {
            "Module folder updated. Modules found: {}."
        }
        "Для синхронизированной вкладки не найдено доступной книги в модуле «{}»." => {
            "No book available in module “{}” for the synced tab."
        }
        "В цепочку" => "Add to chain",
        "укажите относительный путь внутри хранилища заметок" => {
            "Enter a relative path inside the notes vault"
        }
        "путь не должен содержать . или .." => {
            "The path cannot contain . or .."
        }
        "не удалось прочитать шаблоны заметок" => {
            "Could not read note templates"
        }
        "Восстановите OAuth-клиент, с которым подключён Google Drive" => {
            "Restore the OAuth client used to connect Google Drive"
        }
        "Время входа истекло. Повторите вход и вернитесь в MyOwnBible после разрешения доступа." => {
            "Sign-in timed out. Try again and return to MyOwnBible after granting access."
        }
        "Время подключения Google Drive истекло" => {
            "Google Drive connection timed out"
        }
        "Вход в Google отменён" => "Google sign-in cancelled",
        "Выбрана другая папка заметок. Верните подключённую папку" => {
            "Restore the notes folder linked to Google Drive"
        }
        "Для этой библиотеки уже выбран другой OAuth-клиент" => {
            "Another OAuth client is already selected for this library"
        }
        "Журнал синхронизации уже открыт другим процессом" => {
            "Another process has the sync journal open"
        }
        "Запрос авторизации отклонён." => {
            "Authorization request rejected."
        }
        "Не удалось запустить curl" => "Could not start curl",
        "Не удалось определить адрес сервера Google (DNS). Проверьте доступ MyOwnBible к сети и настройки VPN или частного DNS." => {
            "Could not resolve Google’s server address. Check network access, VPN and private DNS settings."
        }
        "Не удалось определить Google Drive" => {
            "Could not identify Google Drive"
        }
        "Не удалось подготовить запрос Google Drive" => {
            "Could not prepare the Google Drive request"
        }
        "Не удалось подготовить HTTPS для Google Drive" => {
            "Could not initialize HTTPS for Google Drive"
        }
        "Не удалось прочитать ответ Google Drive" => {
            "Could not read the Google Drive response"
        }
        "Не удалось прочитать ответ Google" => {
            "Could not read the response from Google"
        }
        "Неверный ID файла Google Drive" => "Invalid Google Drive file ID",
        "Нет ответа от Google" => "No response from Google",
        "Нужен OAuth-клиент Google типа Desktop app" => {
            "Choose a Google Desktop app OAuth client"
        }
        "Обновите BibleOWN для чтения журнала Google Drive" => {
            "Update BibleOWN to read the Google Drive journal"
        }
        "Ответ Google Drive слишком большой" => {
            "Google Drive response too large"
        }
        "Сначала отключите синхронизацию" => "Disconnect sync first",
        "Существующий пакет Google Drive отличается от отправленного" => {
            "The existing Google Drive batch differs from the uploaded batch"
        }
        "Файл OAuth не найден" => "OAuth file not found",
        "Эта библиотека привязана к другому Google Drive" => {
            "This library is linked to a different Google Drive"
        }
        "Google вернул неверный токен" => "Google returned an invalid token",
        "Google не выдал токен для фоновой синхронизации" => {
            "Google did not issue a background sync token"
        }
        "Google не сообщил причину" => "Google did not provide a reason",
        "Google Drive не вернул позицию журнала" => {
            "Google Drive did not return a journal cursor"
        }
        "Google Drive не выдал ID файла" => "Google Drive did not return a file ID",
        "OAuth-клиент изменился. Начните подключение заново" => {
            "The OAuth client changed. Connect again."
        }
        "Enter — перейти · {}" => "Press Enter to open · {}",
        "Модуль «{}» из синхронизированной вкладки отсутствует на этом устройстве." => {
            "Module “{}” from the synced tab is unavailable on this device."
        }
        "Модуль «{}» отсутствует на этом устройстве. Открыт доступный перевод." => {
            "Module “{}” is unavailable on this device. Opened an available translation."
        }
        "Вставить перед {}" => "Insert before {}",
        "{} · выбор главы" => "{} · choose chapter",
        "Всего: {} · поиск {}" => "Total: {} · search {}",
        "Создано {} вариантов USER+{}. Выбрана аналоговая тема." => {
            "Created {} USER+{} variants. Selected the analogous theme."
        }
        _ => russian,
    }
}

#[cfg(test)]
mod tests {
    use super::english;

    #[test]
    fn translated_controls_have_english_labels() {
        for key in [
            "Список вкладок",
            "Синхронизировать",
            "Убрать из синхронизации",
            "Прервать",
            "Кратко",
            "Подробно",
            "▸ Комментарий",
            "▾ Комментарий",
            "Форма курсора",
            "Блок",
            "Узкий блок",
            "Палочка",
            "Мигание курсора",
            "Текущий перевод",
            "Масштаб текста иврита",
        ] {
            assert_ne!(english(key), key);
        }
        for section in shell::reading_plan::ReadingPlan::professor_horner("").sections {
            assert_ne!(english(&section.name), section.name);
        }
    }

    #[test]
    fn translation_templates_preserve_slots() {
        for line in include_str!("i18n.rs").lines() {
            if let Some((source, translated)) = line.trim().split_once(" => ")
                && source.starts_with('"')
                && translated.starts_with('"')
            {
                assert_eq!(
                    source.matches("{}").count(),
                    translated.matches("{}").count(),
                    "{source}"
                );
            }
        }
        assert_eq!(super::message("узлов: {}", 4), "узлов: 4");
        assert_eq!(super::pair("{} / {}", "a{}", "b"), "a{} / b");
    }

    #[test]
    fn known_and_unknown_messages_are_stable() {
        assert_eq!(english("Настройки"), "Settings");
        assert_eq!(english("module-id"), "module-id");
    }
}
