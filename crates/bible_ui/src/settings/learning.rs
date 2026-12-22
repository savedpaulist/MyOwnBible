use gpui_kit::base::v_flex;
use gpui_kit::component::setting::{SettingGroup, SettingItem, SettingPage};
use gpui_kit::*;

use crate::i18n;

pub(super) fn page(cx: &App) -> SettingPage {
    let english = i18n::is_english(cx);
    let title = i18n::tr(cx, "Обучение");
    let topic = |ru: [&'static str; 3], en: [&'static str; 3]| {
        let [heading, first, second] = if english { en } else { ru };
        let body = SettingItem::render(move |_, _, _| {
            v_flex()
                .w_full()
                .min_w_0()
                .gap_2()
                .text_sm()
                .child(div().child(first))
                .child(div().child(second))
        })
        .keywords([title.clone(), heading.into(), first.into(), second.into()]);
        SettingGroup::new().title(heading).item(body)
    };

    SettingPage::new(title.clone()).resettable(false).groups([
        topic(
            [
                "Первый перевод",
                "Модуль — это файл с переводом Библии, словарём или комментариями. Для чтения нужен хотя бы один перевод. В разделе «Общие» нажмите «Где скачать модули» и скачайте перевод MyBible.",
                "Нажмите «Добавить модуль вручную из файлов» и выберите ZIP или SQLite3. Если на компьютере уже есть распакованные файлы .sqlite3, укажите их папку в «Путях хранения» и нажмите «Применить». Откройте перевод в «Библиотеке».",
            ],
            [
                "Your first translation",
                "A module is a file containing a Bible translation, dictionary or commentary. To start reading, you need at least one translation. In General, select Where to download modules and download a MyBible translation.",
                "Choose Add module from files and select a ZIP or SQLite3 file. If you already have extracted .sqlite3 files on your computer, select their folder under Storage paths and click Apply. Open the translation in Library.",
            ],
        ),
        topic(
            [
                "Переход к стиху",
                "Выберите книгу, главу и стих. Если знаете адрес, откройте «Перейти к стиху» и введите «Ин 3:16». На компьютере окно перехода открывается по Ctrl+P.",
                "Чтобы сохранить исходную главу на экране при изучении ссылок, выберите «Переходы» → «Открывать места Писания» → «В новой вкладке». Это правило действует и для результатов поиска.",
            ],
            [
                "Go to a verse",
                "Choose a book, chapter and verse. If you know the reference, open Go to verse and enter “Rom 4 6”. On desktop, press Ctrl+P to open this dialog.",
                "To keep your original chapter open as you follow links, go to Navigation → Open Scripture references and choose a new tab. This also applies to search results.",
            ],
        ),
        topic(
            [
                "Сравнение переводов",
                "Выберите стих и откройте «Другие переводы». Для сравнения установите ещё один перевод, в котором есть эта книга и стих.",
                "Чтобы читать целую главу параллельно, откройте переводы в разных вкладках. Нажмите значок цепочки на вкладке и выберите вторую вкладку. Для общего выделения включите «Синхронизировать выделение во вкладках» в разделе «Чтение».",
            ],
            [
                "Compare translations",
                "Select a verse and open Other translations. You need a second translation that includes the same book and verse.",
                "To read a whole chapter in parallel, open the translations in separate tabs. Use the chain icon on one tab to link it to the other. To share the selection, enable Sync selection in linked tabs under Reading.",
            ],
        ),
        topic(
            [
                "Поиск по тексту",
                "В «Поиске» введите слово или заключите фразу в прямые кавычки, например \"Бог есть любовь\". Если фраза не нашлась, оставьте одно ключевое слово. В разных переводах формулировки отличаются.",
                "Проверьте «Источники и книги поиска». Можно искать и в словарях, и в комментариях. После установки модуля дождитесь индексации. Если текст есть в книге, но поиск его пропускает, выберите «Общие» → «Реиндексировать модули».",
            ],
            [
                "Text search",
                "In Search, enter a word or enclose a phrase in straight quotes, such as \"God is love\". If you get no matches, try one key word. Translations often use different wording.",
                "Check Search sources and books. You can also search dictionaries and commentaries. Allow new modules to finish indexing. If a passage you can see in a book is still missing, choose General → Reindex modules.",
            ],
        ),
        topic(
            [
                "AI-поиск по смыслу",
                "Если помните сюжет, откройте «Общие» → «AI-поиск» и скачайте модель и векторы. После установки поиск работает без интернета. В панели поиска включите AI.",
                "Опишите эпизод своими словами, например «пастух ищет одну пропавшую овцу». AI подбирает близкие по смыслу стихи из переводов Библии. Откройте главу и проверьте контекст. Для точной цитаты выключите AI.",
            ],
            [
                "Search by meaning",
                "If you remember the story, go to General → AI search and download the model and vectors. Once installed, search works offline. Turn on AI in the search panel.",
                "Describe the scene in your own words, such as “a shepherd looks for one lost sheep”. AI finds related verses in Bible translations. Open the chapter to check the context. Switch AI off to find an exact quote.",
            ],
        ),
        topic(
            [
                "Слова и номера Strong’s",
                "Нажмите на слово. Номер Strong’s связывает его со словом оригинала. Для этого нужна разметка в переводе, а для толкования — словарь с соответствующими номерами.",
                "Введите номер, например G26, в обычный поиск, чтобы сравнить употребление слова в разных стихах. Морфология показывает грамматическую форму. Её подсветка в разделе «Чтение» работает только там, где модуль содержит разбор.",
            ],
            [
                "Words and Strong’s numbers",
                "Select a word. A Strong’s number links it to the original word. This requires a tagged translation. To see a definition, install a dictionary with matching numbers.",
                "Enter a number such as G26 in text search to compare uses across verses. Morphology describes the grammatical form. Highlighting under Reading works only where the module supplies this information.",
            ],
        ),
        topic(
            [
                "Параллельные места",
                "Выберите стих и откройте «Параллельные места». Ссылки поступают из установленных модулей перекрёстных ссылок. Предпросмотр показывает текст текущего перевода.",
                "Нашли ещё одно место по теме? Выделите стих, откройте его меню и добавьте параллельное место. Ваши ссылки появятся первыми. Перед сохранением прочитайте соседние стихи в обоих отрывках.",
            ],
            [
                "Cross-references",
                "Select a verse and open Cross-references. Suggested passages come from installed cross-reference modules. The preview uses your current translation.",
                "Found another relevant passage? Select the verse and use its menu to add a cross-reference. Your links appear first. Read the surrounding verses in both passages before saving.",
            ],
        ),
        topic(
            [
                "Теги",
                "Выделите стихи и выберите в меню «Тег выделенных стихов…». Введите тему, например «Молитва», и создайте тег. Используйте тот же тег для других отрывков, чтобы собрать их через «Искать по тегам…».",
                "Для короткой пометки достаточно тега. Если хотите объяснить, что связывает отрывки, запишите наблюдения в заметке.",
            ],
            [
                "Tags",
                "Select verses and choose “Tag selected verses…” from the menu. Enter a topic such as “Prayer” and create a tag. Reuse it for other passages to find them together with “Search tags…”.",
                "Use a tag to group passages quickly. To explain what connects them, write a note.",
            ],
        ),
        topic(
            [
                "Заметки. Первая запись",
                "В разделе «Общие» → «Пути хранения» выберите папку заметок и нажмите «Применить». Приложение хранит записи в ней как файлы Markdown. При пустом пути заметки отключены. Если список пуст после смены папки, проверьте, где лежат прежние файлы.",
                "В «Заметках» нажмите «+ Заметка» и назовите запись «Молитва о нуждах». Своими словами запишите, что заметили в Флп 4:6. Для серии однотипных разборов используйте «+ Из шаблона».",
            ],
            [
                "Notes · Your first entry",
                "In General → Storage paths, select a notes folder and click Apply. Notes are stored there as Markdown files. A blank path disables notes. If the list is empty after switching folders, check where your previous files are stored.",
                "In Notes, choose “+ Note” and name it “Praying about our needs”. Write down what you noticed in Philippians 4:6. Use “+ Template” for studies that follow the same outline.",
            ],
        ),
        topic(
            [
                "Заметки. Стихи и связи",
                "В начале новой строки введите / и выберите «Стих». Укажите Флп 4:6, чтобы вставить ссылку. Команды «Заголовок», «Цитата» и «Задача» помогут отделить текст Писания от своих выводов и отметить, что ещё проверить.",
                "Чтобы связать запись с другой заметкой, например «Благодарность», введите [[ и выберите её из списка. Откройте «Благодарность» и посмотрите «Обратные ссылки». Там можно найти записи, которые на неё ссылаются.",
            ],
            [
                "Notes · Verses and links",
                "Type / at the start of a line and choose Verse. Enter Philippians 4:6 to insert a reference. Use heading, quote and task commands to separate Scripture from your observations and list what to check next.",
                "To link to another note, such as “Gratitude”, type [[ and select it from the list. Open “Gratitude” and check Backlinks to find the notes that refer to it.",
            ],
        ),
        topic(
            [
                "Цепочки. От стиха к выводу",
                "В меню стиха Флп 4:6 выберите «Добавить в цепочку…». Найдите существующую цепочку или введите новое название «Молитва и мир». Можно начать и в разделе «Цепочки» через «+ Новая цепочка».",
                "Узел — это один шаг рассуждения. Добавьте ссылку, утверждение или оба сразу. К Флп 4:6 запишите мысль «Приносить просьбы Богу с благодарностью». Если несколько стихов подтверждают одну мысль, укажите их через запятую.",
            ],
            [
                "Chains · From verse to conclusion",
                "Open the menu for Philippians 4:6 and choose “Add to chain…”. Find an existing chain or enter a new name, “Prayer and peace”. You can also start in Chains with “+ New chain”.",
                "Each node represents one step in your reasoning. Add a reference, a statement or both. For Philippians 4:6, write “Bring requests to God with thanksgiving”. Separate references with commas if several verses support the same point.",
            ],
        ),
        topic(
            [
                "Цепочки. Связи на графе",
                "Выберите узел с Флп 4:6. Добавьте следствие со ссылкой на Флп 4:7 и запишите, что сказано о мире Божьем. Если начали с вывода в стихе 7, добавьте стих 6 как основание перед ним.",
                "Для сравнения добавьте 1 Пет 5:7 как параллельное свидетельство. Так на графе видно, где продолжается рассуждение, а где приведён близкий по теме отрывок. Если текст стиха недоступен, проверьте, есть ли он в выбранном переводе.",
            ],
            [
                "Chains · Graph connections",
                "Select the Philippians 4:6 node. Add a consequence pointing to Philippians 4:7 and record what it says about God’s peace. If you started with the conclusion in verse 7, add verse 6 as its premise.",
                "Add 1 Peter 5:7 as parallel evidence. This distinguishes a related passage from the next step in the argument. If a verse is unavailable, check whether the selected translation includes it.",
            ],
        ),
        topic(
            [
                "Вопросы. Сбор стихов",
                "В меню Флп 4:6 выберите «Добавить вопрос…». Введите «Как связаны молитва и мир?» или выберите существующий вопрос, чтобы добавить к нему этот стих. Без привязки к стиху начните в разделе «Вопросы» с кнопки «+ Новый вопрос».",
                "В карточке нажмите «+ Добавить ссылку на стих» и выберите Флп 4:7. В комментарии к стиху запишите, чем он помогает ответить на вопрос. Так при повторном чтении будет понятно, зачем вы добавили каждую ссылку.",
            ],
            [
                "Questions · Collect verses",
                "Open the menu for Philippians 4:6 and choose “Add question…”. Enter “How are prayer and peace connected?” or select an existing question to attach the verse. To start without a verse, choose “+ New question” in Questions.",
                "In the question, choose “+ Add verse link” and select Philippians 4:7. Use the verse note to explain how this passage helps answer the question. This preserves the reason for each reference.",
            ],
        ),
        topic(
            [
                "Вопросы. Ответ и статус",
                "Откройте «Вопросы» и найдите запись по словам из вопроса или ответа. Нажмите карандаш рядом с полем «Ответ», запишите вывод и нажмите «Готово». Изменения сохраняются автоматически, если заполнен сам вопрос.",
                "У ответа есть отдельный переключатель «Ответ получен». Оставьте его выключенным, пока проверяете предварительный вывод. Когда закончите, включите переключатель, чтобы отметить дату. Если появились новые доводы, отметку можно снять.",
            ],
            [
                "Questions · Answer and status",
                "In Questions, search for words in the question or its answer. Use the pencil beside Answer, enter your conclusion and choose Done. Edits save automatically once the question has text.",
                "The Answered switch is separate from the answer text. Leave it off while you check a tentative conclusion. Turn it on to record the date when you finish. You can turn it off again if new evidence comes up.",
            ],
        ),
        topic(
            [
                "План чтения",
                "В «Плане чтения» откройте «Настроить план». Задайте дату начала, распределите книги по секциям и выберите темп. Каждая книга должна входить только в одну секцию.",
                "Для чтения нескольких книг параллельно выберите «Одна глава из каждой секции». Сохраните план. Выберите день в календаре, прочитайте назначенные главы и отметьте этот день прочитанным.",
            ],
            [
                "Reading plan",
                "In Reading plan, choose Configure plan. Set the start date, arrange the books into sections and choose a pace. Assign each book to exactly one section.",
                "To read several books in parallel, choose one chapter from each section. Save the plan. Select a day in the calendar, read the assigned chapters and mark the day as read.",
            ],
        ),
        topic(
            [
                "Оформление и копирование",
                "В разделе «Внешний вид» выберите тему и масштаб интерфейса. Если мелок только текст Библии, измените его размер и межстрочный интервал в «Шрифтах». Расстояние между стихами меняется в разделе «Чтение».",
                "Для цитат откройте «Копирование». Включите ссылку на стих и выберите её положение. Для словарей и комментариев указание источника включается отдельно. Скопируйте один стих в заметку, чтобы проверить формат.",
            ],
            [
                "Appearance and copying",
                "Choose a theme and interface scale in Appearance. If only the Bible text is too small, adjust its size and line spacing in Fonts. Adjust the space between verses in Reading.",
                "For quotations, open Copying. Enable the verse reference and choose its position. Source references for dictionaries and commentaries have separate controls. Copy a verse into a note to check the format.",
            ],
        ),
        topic(
            [
                "Перенос и синхронизация",
                "Для резервной копии откройте «Синхронизация» → «Перенос данных» → «Экспортировать…». Сохраните всю папку с заметками Markdown и файлом bibleown.json. На другом устройстве выберите «Импортировать…». Google Drive для этого не нужен.",
                "Для обмена записями через интернет подключите один аккаунт Google Drive на обоих устройствах. Нажмите «Синхронизировать сейчас» сначала на устройстве с новыми записями, дождитесь завершения и повторите на втором. Модули установите отдельно.",
            ],
            [
                "Transfer and sync",
                "For a backup, go to Synchronization → Data transfer and choose “Export…”. Keep the entire folder with your Markdown notes and bibleown.json. Choose “Import…” on the other device. This works without Google Drive.",
                "To share study data online, connect the same Google Drive account on both devices. Choose Sync now on the device with your latest changes. Wait for it to finish, then sync the second device. Install modules separately.",
            ],
        ),
    ])
}
