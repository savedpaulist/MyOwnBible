# MyOwnBible

## От чтения — к собственному исследованию

**Библия, словари, параллельные места и ваши мысли — в одном рабочем пространстве.**

MyOwnBible — приложение для вдумчивого изучения Писания на компьютере, Android и E-Ink-ридерах. Читайте привычный перевод, исследуйте греческий и иврит, сопоставляйте стихи и постепенно собирайте свою базу заметок, вопросов и тематических цепочек.

Основная работа доступна офлайн. Облачная синхронизация подключается по желанию.

<a id="скачать"></a>

## Скачать MyOwnBible 0.1.1 · бета

- [Android 8+ · ARM64 · APK](https://github.com/savedpaulist/MyOwnBible/releases/download/v0.1.1-beta/MyOwnBible-release-arm64-v8a.apk)
- [Onyx Boox и другие E-Ink · Android 8+ · ARM64 · APK](https://github.com/savedpaulist/MyOwnBible/releases/download/v0.1.1-beta/MyOwnBible-E-ink-release-arm64-v8a.apk)
- [Windows · x64 · EXE](https://github.com/savedpaulist/MyOwnBible/releases/download/v0.1.1-beta/MyOwnBible.exe)
- [macOS · Apple Silicon · ZIP](https://github.com/savedpaulist/MyOwnBible/releases/download/v0.1.1-beta/MyOwnBible-macOS-arm64.zip)

**Что нового в 0.1.1.** Синхронизация объединяет независимые правки. При конфликте побеждает последняя версия, включая удаление. Перед первой синхронизацией сохраните экспорт важных записей. На Android приложение дожидается возврата из браузера и повторяет запрос при временном сбое DNS.

**Обновление Android.** Установите APK поверх выпуска 0.1.0-beta. Обычная версия и E-Ink заменяют друг друга. Если у вас более ранняя сборка с отладочной подписью, сначала экспортируйте данные за пределы папки приложения. Затем удалите прежнее приложение, установите новую версию и импортируйте данные.

У EXE нет цифровой подписи. На Mac распакуйте ZIP и перенесите MyOwnBible.app в «Программы». В свойствах новой сборки Mac (20261212.132604) по-прежнему указана версия 0.1.0.

[Описание выпуска](https://github.com/savedpaulist/MyOwnBible/releases/tag/v0.1.1-beta) · [Сборка из исходников](https://github.com/savedpaulist/MyOwnBible/blob/main/DEVELOPMENT.md) · [Обратная связь](https://github.com/savedpaulist/MyOwnBible/issues)

![Чтение греческого текста с цветовым выделением морфологии и несколькими вкладками](assets/screenshots/reading.jpg)

### Читайте так, как удобно вам

Несколько вкладок, быстрый переход «книга — глава — стих», настраиваемые шрифты, размер текста и темы. Для Android предусмотрен компактный интерфейс, а для E-Ink — отдельная сборка. Сохраняются открытые вкладки и место чтения. Доступен план чтения с календарём и отметками выполнения.

### Загляните глубже одного перевода

Нажмите на слово, чтобы увидеть номера Strong’s, словарные значения и морфологию, если они присутствуют в установленном модуле. Работа с греческим и ивритом помогает исследовать не только перевод, но и устройство исходного текста.

![Исследование слова: Strong’s, морфология и словарь рядом с текстом Библии](assets/screenshots/word-study.jpg)

### Свяжите места Писания между собой

Параллельные ссылки собираются из установленных источников. Можно добавить свои: личные ссылки показываются первыми. Предпросмотр открывает стих из текущего модуля; переход выполняется в текущей или новой вкладке согласно настройкам.

![Параллельные места из нескольких источников с возможностью добавить свою ссылку](assets/screenshots/cross-references.jpg)

### Сохраняйте ход исследования, а не только результат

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

1. [Скачайте MyOwnBible для своего устройства](https://github.com/savedpaulist/MyOwnBible/releases/tag/v0.1.1-beta) и запустите приложение.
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

[Build instructions](https://github.com/savedpaulist/MyOwnBible/blob/main/DEVELOPMENT.md) · [Privacy policy](https://savedpaulist.github.io/MyOwnBible/privacy/) · [Terms of use](https://savedpaulist.github.io/MyOwnBible/terms/) · [Support](https://github.com/savedpaulist/MyOwnBible/issues)
