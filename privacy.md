---
layout: default
title: MyOwnBible — Privacy policy / Политика конфиденциальности
permalink: /privacy/
lang: en
---
# Privacy policy

**Application:** MyOwnBible (previously BibleOWN / MOB). **Last updated:** December 8, 2026.

MyOwnBible is an open-source Bible study application maintained through the [MyOwnBible GitHub project](https://github.com/savedpaulist/MyOwnBible). Contact the maintainers through [GitHub Issues](https://github.com/savedpaulist/MyOwnBible/issues). Do not include private notes, credentials or other sensitive material in a public issue.

## Local use

Bible modules, search indexes, settings and study materials are processed on your device. You can use the core local features without connecting a Google account. Your notes and study content may contain personal or sensitive information; you choose what you write and where your local files are stored.

## Optional Google Drive synchronization

When you explicitly connect Google Drive, MyOwnBible requests only **https://www.googleapis.com/auth/drive.appdata**. This non-sensitive scope permits access to the app's hidden **appDataFolder**. It does not grant general access to your ordinary Google Drive files, Gmail or contacts.

The app reads and writes its synchronization records: Markdown notes, tags, verse annotations and personal comments, thematic chains, study questions and answers, personal cross-references, reading-plan configuration and completion records. Synchronization may also keep identifiers, timestamps, revisions and conflict versions needed to reconcile changes between your devices. Bible modules and search indexes are not uploaded by this synchronization feature.

Data is transferred directly between your device and Google Drive over HTTPS. This feature does not send study content to a separate developer-operated storage server. Google processes data under its own [Privacy Policy](https://policies.google.com/privacy).

Google user data is used only to provide the synchronization you request. The project does not use this data for advertising, sell it to data brokers, or use it to train generalized AI or machine-learning models. MyOwnBible's use and transfer of information received from Google APIs adheres to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including its Limited Use requirements.

## Credentials and retention

OAuth tokens are stored on your device using the platform-specific credential mechanism. MyOwnBible does not ask you to enter your Google password into the application. Tokens are used to access the app's hidden Drive data folder on your behalf.

Local materials remain until you remove them. Synchronized data remains in your Google account until you delete the application's stored data. Deletions can require synchronization on your other devices; revision and conflict records may remain in the synchronization journal. Disconnecting Drive stops synchronization and removes the app's saved token, but **does not automatically delete your local study materials or all previously synchronized cloud data**.

You can disconnect in MyOwnBible's synchronization settings and revoke its access in your [Google Account permissions](https://myaccount.google.com/permissions). You can manage the application's hidden data through Google Drive's app management settings. Keep an export of any material you want to retain before removing app data. Local exports are ordinary files and must be protected by you.

## Website and third-party links

This project website does not embed analytics, advertising or third-party tracking scripts and does not provide a login form. It is hosted by GitHub Pages; GitHub processes requests under the [GitHub Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement). External module catalogs and other linked websites have their own policies. Installed modules and their text remain subject to their own licenses.

## Changes

Updates to this policy will be published here with a revised date. The public source code can be inspected in the project's repository.

## Кратко по-русски

Основная работа происходит на вашем устройстве. Google Drive подключается по желанию и используется только через **drive.appdata**, в скрытой папке приложения. Синхронизируются ваши заметки и учебные записи; модули и поисковые индексы не отправляются. Данные не передаются на отдельный сервер разработчика, не продаются и не используются проектом для рекламы или обучения универсальных ИИ-моделей.

Отключение синхронизации не удаляет автоматически ваши материалы или все облачные данные. Доступ можно отозвать в аккаунте Google, а данные приложения — удалить через управление приложениями в Google Drive. Перед удалением сделайте экспорт. Контакт с разработчиками — [GitHub Issues](https://github.com/savedpaulist/MyOwnBible/issues); личные данные в публичные обращения не прикладывайте.

[Home / На главную](../)
