# MyOwnBible

## От чтения — к собственному исследованию

**Библия, словари, параллельные места и ваши мысли — в одном рабочем пространстве.**

MyOwnBible — приложение для вдумчивого изучения Писания на компьютере, Android и E-Ink-ридерах. Читайте привычный перевод, исследуйте греческий и иврит, сопоставляйте стихи и постепенно собирайте свою базу заметок, вопросов и тематических цепочек.

Основная работа доступна офлайн. Облачная синхронизация подключается по желанию.

<a id="скачать"></a>

## Скачать MyOwnBible 0.1.3 · бета

| Устройство | Системные требования | Скачать |
| --- | --- | --- |
| Mac с чипом Apple M1 и новее | macOS 11 Big Sur и выше | [DMG для Apple Silicon](https://github.com/savedpaulist/MyOwnBible/releases/download/v0.1.3-beta/MyOwnBible-macOS-arm64.dmg) |
| Mac с процессором Intel | macOS 10.15 Catalina и выше | [DMG для Intel](https://github.com/savedpaulist/MyOwnBible/releases/download/v0.1.3-beta/MyOwnBible-macOS-x86_64.dmg) |
| Windows | x64 | [EXE для Windows](https://github.com/savedpaulist/MyOwnBible/releases/download/v0.1.3-beta/MyOwnBible.exe) |
| Телефон или планшет | Android 8+, ARM64 | [APK для Android](https://github.com/savedpaulist/MyOwnBible/releases/download/v0.1.3-beta/MyOwnBible-release-arm64-v8a.apk) |
| Onyx Boox и другие ридеры E-Ink | Android 8+, ARM64 | [APK для E-Ink](https://github.com/savedpaulist/MyOwnBible/releases/download/v0.1.3-beta/MyOwnBible-E-ink-release-arm64-v8a.apk) |

**Как выбрать версию для Mac.** Откройте меню  → «Об этом Mac». Если в строке «Чип» указано Apple M1, M2 или более новое поколение, выберите Apple Silicon. Если видите Intel, скачайте DMG для Intel. Откройте образ, перетащите MyOwnBible в «Программы» и извлеките диск. Для Apple Silicon также доступен [ZIP](https://github.com/savedpaulist/MyOwnBible/releases/download/v0.1.3-beta/MyOwnBible-macOS-arm64.zip).

Обе сборки DMG подписаны локально и не прошли нотариализацию Apple. macOS может заблокировать первый запуск. В свойствах приложения указана версия 0.1.0. У EXE нет цифровой подписи.

**Перед обновлением** экспортируйте важные данные. На Android обычный APK и версия для E-Ink заменяют друг друга. Если установлена старая сборка с отладочной подписью, сохраните экспорт за пределами папки приложения, удалите старую сборку и импортируйте данные после установки новой.

## Что нового в 0.1.3

**Граф в «Цепочках».** Покажите, как один стих помогает понять другой. Например, поместите рядом два параллельных места, свяжите их с общим выводом и добавьте промежуточный стих прямо на линии связи. Карточки можно перетаскивать. Если вы подключили Google Drive, их расположение синхронизируется вместе с цепочкой. Обновите приложение на обоих устройствах.

**Подстрочник.** Откройте совместимый модуль MyBible и выберите «Подстрочник». Сопоставляйте каждое слово оригинала с переводом и транскрипцией, если они есть в модуле. Для каждого модуля можно менять порядок строк, шрифты и расстояние между столбцами.

**На Android** удерживайте карточку полсекунды, затем перетащите её. Чтобы переставить несколько карточек подряд, включите «Перемещение». **На Windows** исправлен сбой при открытии цепочки.

[Описание выпуска](https://github.com/savedpaulist/MyOwnBible/releases/tag/v0.1.3-beta) · [Сборка из исходников](https://github.com/savedpaulist/MyOwnBible/blob/main/DEVELOPMENT.md) · [Обратная связь](https://github.com/savedpaulist/MyOwnBible/issues)

![Чтение греческого текста с цветовым выделением морфологии и несколькими вкладками](assets/screenshots/reading.jpg)

### Читайте так, как удобно вам

Несколько вкладок, быстрый переход «книга — глава — стих», настраиваемые шрифты, размер текста и темы. Для Android предусмотрен компактный интерфейс, а для E-Ink — отдельная сборка. Сохраняются открытые вкладки и место чтения. Доступен план чтения с календарём и отметками выполнения.

### Загляните глубже одного перевода

Нажмите на слово, чтобы увидеть номера Strong’s, словарные значения и морфологию, если они присутствуют в установленном модуле. Работа с греческим и ивритом помогает исследовать не только перевод, но и устройство исходного текста.

![Исследование слова: Strong’s, морфология и словарь рядом с текстом Библии](assets/screenshots/word-study.jpg)

### Свяжите места Писания между собой

Параллельные ссылки собираются из установленных источников. Можно добавить свои: личные ссылки показываются первыми. Предпросмотр открывает стих из текущего модуля; переход выполняется в текущей или новой вкладке согласно настройкам.

![Параллельные места из нескольких источников с возможностью добавить свою ссылку](assets/screenshots/cross-references.jpg)

### Сохраняйте ход исследования

- **Заметки Markdown:** ссылки между заметками, обратные ссылки, вставка ссылки на стих вместе с его текстом. Файлы можно открыть и в другом Markdown-редакторе.
- **Тематические цепочки:** объединяйте стихи и утверждения, вставляйте новые узлы до или после существующих, стройте ветви рассуждения.
- **Вопросы:** фиксируйте вопрос, добавляйте связанные стихи, комментарии и ответ. Поиск помогает вернуться к уже начатой теме.
- **Теги и пометки:** организуйте стихи по темам и отмечайте важные фрагменты.
- **Поиск:** ищите по установленным переводам и справочным модулям, в том числе по частям слов.

## Ваши данные — под вашим контролем

Для локального чтения не нужен аккаунт MyOwnBible. Заметки хранятся в Markdown, пользовательские записи — в локальных базах SQLite. Экспорт и импорт позволяют переносить материалы и делать резервные копии.

Если подключить Google Drive, приложение синхронизирует свои пользовательские записи через скрытую папку **appDataFolder**. Запрашивается только разрешение **https://www.googleapis.com/auth/drive.appdata**: оно не даёт приложению доступ ко всем обычным файлам вашего Диска. Модули Библии и поисковые индексы через эту синхронизацию не загружаются.

Данные передаются напрямую между приложением и Google. В проекте нет отдельного сервера разработчика для хранения ваших исследований.

[Политика конфиденциальности / Privacy policy](https://savedpaulist.github.io/MyOwnBible/privacy/) · [Условия использования / Terms](https://savedpaulist.github.io/MyOwnBible/terms/)

## Как начать

1. [Скачайте MyOwnBible для своего устройства](https://github.com/savedpaulist/MyOwnBible/releases/tag/v0.1.3-beta) и запустите приложение.
2. Установите нужные модули MyBible (*.SQLite3). Например, их можно найти в [каталоге ph4.ru](https://www.ph4.ru/b4_1.php). Модули не входят в приложение; соблюдайте условия их правообладателей.
3. Распакуйте модули в общую папку и укажите её в настройках. Выберите перевод и откройте нужное место.
4. При желании задайте папку Markdown-заметок и подключите синхронизацию Google Drive на своих устройствах.

**Статус: бета-версия.** Перед важными обновлениями сохраняйте экспорт пользовательских данных. Состав доступных переводов, словарей и морфологических сведений зависит от ваших модулей. Скриншоты показывают реальную настольную версию; расположение элементов на телефонах и ридерах отличается.

## Обратная связь и разработка

Есть идея или нашли ошибку? Напишите в [GitHub Issues](https://github.com/savedpaulist/MyOwnBible/issues). Для публичного обращения не прикладывайте токены доступа, личные заметки или другие конфиденциальные данные.

Приложение написано на **Rust и GPUI**. Инструкции по сборке для Windows, macOS и настройке синхронизации: [DEVELOPMENT.md](https://github.com/savedpaulist/MyOwnBible/blob/main/DEVELOPMENT.md). Android-сборки описаны в [ANDROID.md](https://github.com/savedpaulist/MyOwnBible/blob/main/ANDROID.md).

Исходный код распространяется по [GNU GPL v3 или более поздней версии](https://github.com/savedpaulist/MyOwnBible/blob/main/LICENSE). MyOwnBible также известно под прежним рабочим названием BibleOWN / MOB.

## English

**MyOwnBible is a local-first Bible study application for desktop, Android and compatible E-Ink readers.** Explore MyBible translations, Strong’s dictionaries, morphology and cross-references; keep Markdown notes, tags, questions and thematic chains in one workspace. Core study features work offline. Optional Google Drive synchronization uses only the non-sensitive drive.appdata scope and the app’s hidden data folder, not general access to your Drive files.

[Apple Silicon DMG](https://github.com/savedpaulist/MyOwnBible/releases/download/v0.1.3-beta/MyOwnBible-macOS-arm64.dmg) · [Intel DMG](https://github.com/savedpaulist/MyOwnBible/releases/download/v0.1.3-beta/MyOwnBible-macOS-x86_64.dmg) · [Build instructions](https://github.com/savedpaulist/MyOwnBible/blob/main/DEVELOPMENT.md) · [Privacy policy](https://savedpaulist.github.io/MyOwnBible/privacy/) · [Terms of use](https://savedpaulist.github.io/MyOwnBible/terms/) · [Support](https://github.com/savedpaulist/MyOwnBible/issues)
