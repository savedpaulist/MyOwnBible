---
layout: default
title: MyOwnBible
description: MyOwnBible — приложение для чтения и изучения Библии с заметками, словарями и синхронизацией через Google Drive по желанию.
---
{% capture readme %}{% include_relative README.md %}{% endcapture %}
{{ readme | remove_first: "# MyOwnBible" }}
