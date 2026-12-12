# MyOwnBible: GitHub Pages и Google OAuth

Главная страница сайта строится из README.md. Оформление находится в
`_layouts/default.html` и `assets/site.css`; `_config.yml` задаёт адрес сайта.
GitHub Pages должен публиковать `main`, каталог `/`.

## Ссылки для Google Auth Platform → Branding

| Поле | Значение |
| --- | --- |
| App name | MyOwnBible |
| Application home page | https://savedpaulist.github.io/MyOwnBible/ |
| Privacy policy | https://savedpaulist.github.io/MyOwnBible/privacy/ |
| Terms of service | https://savedpaulist.github.io/MyOwnBible/terms/ |
| Authorized domain | savedpaulist.github.io — подтвердите владение по запросу Google |

Support email и Developer contact email должны принадлежать владельцу проекта.
Сайт не назначает эти адреса и не меняет настройки Google Cloud автоматически.

## Подтверждение владения

В Google Search Console под аккаунтом владельца или редактора проекта Google Cloud
добавьте ресурс с префиксом URL `https://savedpaulist.github.io/`. Корневой сайт
публикуется из [отдельного репозитория](https://github.com/savedpaulist/savedpaulist.github.io).
Для подтверждения корня укажите метатег в его `index.html`. Если
дополнительно подтверждаете `https://savedpaulist.github.io/MyOwnBible/` и
выбран способ HTML tag, перенесите **только значение content** выданного
`google-site-verification` в поле `google_site_verification` файла `_config.yml`,
опубликуйте изменение и нажмите Verify в Search Console. Не публикуйте OAuth
client secret, refresh token или содержимое личных данных. Если Google требует
подтверждение другого URL-prefix, используйте именно указанный Google адрес;
наличие доступного сайта само по себе ещё не означает подтверждение домена.

## Scope и срок действия токенов

В коде запрашивается только `https://www.googleapis.com/auth/drive.appdata`;
записи хранятся в скрытой папке `appDataFolder`. В разделе **Data Access**
согласуйте список scopes с этим фактическим запросом. Google классифицирует
`drive.appdata` как non-sensitive; это не равнозначно отсутствию требований к
корректному брендингу и публичной политике конфиденциальности.

Для внешнего OAuth-приложения в режиме **Testing** refresh token с этим scope
обычно истекает через 7 дней. Для публикации откройте **Audience → Publish app /
In production**. Это настройка OAuth в Google Auth Platform, а не публикация
APK в Google Play Console. После изменения режима переподключите Google Drive
в MyOwnBible, чтобы получить новое разрешение. Токены также могут быть отозваны
пользователем или Google по другим причинам; бессрочная работа не гарантируется.

Публичный сайт и его публикация не меняют режим Audience автоматически и не
подменяют проверку, которую может запросить Google.

Официальные источники:

- [Хранение данных приложения и drive.appdata](https://developers.google.com/workspace/drive/api/guides/appdata)
- [Классификация scopes Google Drive](https://developers.google.com/workspace/drive/api/guides/api-specific-auth)
- [Истечение refresh tokens в Testing](https://developers.google.com/identity/protocols/oauth2#expiration)
- [Требования к домашней странице и доменам](https://developers.google.com/identity/protocols/oauth2/production-readiness/policy-compliance)
