---
layout: default
title: MyOwnBible Privacy Policy
description: What MyOwnBible stores locally, how optional Google Drive sync works, and how to revoke access and delete your data.
permalink: /privacy/
lang: en
---
# MyOwnBible Privacy Policy

**Last updated December 12, 2026**

MyOwnBible lets you read the Bible, study words, write notes and track a reading plan offline. This policy covers the desktop, Android and E-Ink apps, optional Google Drive synchronization and the project website. You can read the website and use local study tools without a Google account.

MyOwnBible is an open-source Bible study application maintained through the [MyOwnBible GitHub project](https://github.com/savedpaulist/MyOwnBible). Contact the maintainers through [GitHub Issues](https://github.com/savedpaulist/MyOwnBible/issues). Do not include private notes, credentials or other sensitive material in a public issue.

## Local use

Bible modules, search indexes, settings and study materials are processed on your device. You can use the core local features without connecting a Google account. Your notes and study content may contain personal or sensitive information; you choose what you write and where your local files are stored.

## Optional Google Drive synchronization

When you explicitly connect Google Drive, MyOwnBible requests only **https://www.googleapis.com/auth/drive.appdata**. This non-sensitive scope permits access to the app's hidden **appDataFolder**. It does not grant general access to your ordinary Google Drive files, Gmail or contacts.

The app reads and writes its synchronization records: Markdown notes, tags, verse annotations and personal comments, thematic chains, study questions and answers, personal cross-references, reading-plan configuration and completion records. Synchronization may also keep identifiers, timestamps, revisions and conflict versions needed to reconcile changes between your devices. Bible modules and search indexes are not uploaded by this synchronization feature.

## What MyOwnBible reads from Google and why

- **Study records.** MyOwnBible downloads its own synchronization files from Drive to apply changes made on your other devices. It uploads new revisions so those devices can receive your edits. Markdown sync includes the contents and relative paths of eligible `.md` files in your selected notes folder and its subfolders. Choose a dedicated folder to avoid syncing unrelated notes.
- **File identifiers and change history.** MyOwnBible reads file IDs, app-specific properties and change tokens to locate its records, avoid duplicate uploads and download changes since the previous sync.
- **Authorization.** Google issues access and refresh tokens so that MyOwnBible can synchronize while connected. The app does not request access to your Google profile, email inbox, contact list or photos.

## Sharing and protection

Data is transferred directly between your device and Google Drive over HTTPS. The sync files contain JSON records. The app does not add end-to-end encryption to them. This feature does not send study content to a separate developer-operated storage server. Google processes data under its own [Privacy Policy](https://policies.google.com/privacy).

Google user data is used only to provide the synchronization you request. The project does not use this data for advertising, sell it to data brokers, or use it to train generalized AI or machine-learning models. MyOwnBible's use and transfer of information received from Google APIs adheres to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including its Limited Use requirements.

## Credentials and retention

OAuth tokens are stored on your device using the platform-specific credential mechanism. MyOwnBible does not ask you to enter your Google password into the application. Tokens are used to access the app's hidden Drive data folder on your behalf.

Local materials remain until you remove them. Synchronized data remains in your Google account until you delete the application's stored data. Deletions can require synchronization on your other devices; revision and conflict records may remain in the synchronization journal. Disconnecting Drive stops synchronization and removes the app's saved token, but **does not automatically delete your local study materials or all previously synchronized cloud data**.

## How to disconnect and delete your data

1. Export anything you want to keep. Protect exported files yourself. Disconnect Google Drive in MyOwnBible on each device to stop syncing.
2. To revoke authorization, open [Google Account connections](https://myaccount.google.com/connections), select MyOwnBible and remove its access.
3. To delete cloud records, open Google Drive on the web, go to **Settings → Manage apps**, find MyOwnBible and select **Options → Delete hidden app data**. See [Google Drive Help](https://support.google.com/drive/answer/6374270?hl=en).
4. To remove local copies, clear the app's local data on each device and separately delete any remaining notes, exports and backups you no longer need. If you reconnect a device that still has study records, they may be uploaded again.

## Website and third-party links

This project website does not embed analytics, advertising or third-party tracking scripts and does not provide a login form. It is hosted by GitHub Pages; GitHub processes requests under the [GitHub Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement). External module catalogs and other linked websites have their own policies. Installed modules and their text remain subject to their own licenses.

## Changes

Updates to this policy will be published here with a revised date. The public source code can be inspected in the project's repository.

## Кратко по-русски

Основная работа происходит на вашем устройстве. Google Drive подключается по желанию и используется только через **drive.appdata**, в скрытой папке приложения. Синхронизируются ваши заметки и учебные записи; модули и поисковые индексы не отправляются. Данные не передаются на отдельный сервер разработчика, не продаются и не используются проектом для рекламы или обучения универсальных ИИ-моделей.

Отключение синхронизации не удаляет автоматически ваши материалы или все облачные данные. Доступ можно отозвать в аккаунте Google, а данные приложения — удалить через управление приложениями в Google Drive. Перед удалением сделайте экспорт. Контакт с разработчиками — [GitHub Issues](https://github.com/savedpaulist/MyOwnBible/issues); личные данные в публичные обращения не прикладывайте.

[Home / На главную](../)
