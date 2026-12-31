[← RAyugram](../README.md)　·　[English](#english)

# Выпуск для Windows x64

`Release.bat` предназначен для сопровождающего проекта. Пользователям нужен установщик из [Releases](https://github.com/melineceo/RAyugram/releases).

## Перед первым выпуском

1. Установите [инструменты сборки клиента](./BUILD.md), [.NET SDK 8 или новее](https://dotnet.microsoft.com/download) для компиляции установщика и [GitHub CLI](https://cli.github.com/).
2. Проверьте `gh auth status`. Аккаунту потребуется право записи в `melineceo/RAyugram`. HTTPS-адрес `origin` должен вести в этот репозиторий.
3. Проверьте изменения, зафиксируйте исходники в `main` и обновите оба подмодуля. Не включайте в коммиты локальные данные или ключи. Батник берёт снимок файлов из индекса Git при чистом рабочем дереве.
4. Получите собственные реквизиты приложения на [my.telegram.org](https://my.telegram.org/apps). Изучите [условия Telegram API](https://core.telegram.org/api/terms), в том числе ограничения режима призрака и требование собственного API ID.

| Команда из корня проекта | Результат |
| --- | --- |
| `.\Release.bat -Check` | Изолированные проверки без API-ключей, полноценной сборки клиента и публикации. |
| `.\Release.bat -Local` | Локальная сборка программы, пакета и установщика. Отправки на GitHub нет. |
| `.\Release.bat` | Сборка и автоматическая публикация публичного предварительного релиза. |
| `.\Release.bat -Version 0.2.0` | То же для выбранной свободной версии. |

## Обычный запуск

Дважды щёлкните `Release.bat`. Проверьте предложенный номер версии и нажмите Enter или укажите свой. Затем введите API ID и API hash **своего** приложения. Ввод хеша скрыт. После этого батник продолжит без дополнительного вопроса о публикации. При необходимости остановите его до сборки клавишами Ctrl+C.

В первой сборке предлагается версия из Cargo. Если номер уже занят, батник предложит увеличить третье число. На обновление версии и ссылок создаются отдельные коммиты. Старые теги и релизы не перезаписываются.

> [!WARNING]
> **Встроенные параметры доступны в распространяемом EXE.** Выбирайте только реквизиты приложения, предназначенного для этой публикации. Не используйте ключи других клиентов или проектов. Батник не читает ваш `.env` и не записывает в него данные. Временный файл закрывается с удалением после компиляции. Готовые EXE, пакеты и промежуточные файлы сборки всё равно следует считать содержащими параметры приложения.

Сборка выполняется на вашем ПК в один поток. Результат находится в `target\releases\v<версия>\<номер запуска>\`. GitHub получает только три файла релиза.

- `RAyugram-Setup-<версия>-x64.exe` — установщик с русским и английским интерфейсом.
- `RAyugram-<версия>-x64.package` — данные приложения, библиотека звонков и лицензии. Установщик загружает именно этот пакет по закреплённому адресу версии.
- `SHA256SUMS.txt` — суммы SHA-256 обоих файлов.

Батник создаёт [черновик релиза](https://cli.github.com/manual/gh_release_create), проверяет размеры и [контрольные суммы файлов GitHub](https://docs.github.com/en/rest/releases/assets), публикует релиз как **Pre-release** и обновляет ссылки в обоих README. Если при загрузке произошёл сбой, проверьте черновик в Releases. Батник не заменяет существующие файлы автоматически.

Установщик требует доступ к GitHub. В режиме `-Local` можно проверить упаковку и внешний вид, но сетевое скачивание требует публикации соответствующего пакета. Установщик не подписан сертификатом разработчика. Для проверки скачанного файла используйте `Get-FileHash .\RAyugram-Setup-0.1.0-x64.exe -Algorithm SHA256`, подставив свою версию.

## Состав установки

Стандартная папка — `%LOCALAPPDATA%\Programs\RAyugram`. Установка выполняется для текущего пользователя. Мастер проверит [Visual C++ x64](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist) и [WebView2](https://learn.microsoft.com/microsoft-edge/webview2/concepts/distribution). Если компонент отсутствует, мастер загрузит его с сервера Microsoft и проверит подпись через [WinVerifyTrust](https://learn.microsoft.com/windows/win32/api/wintrust/nf-wintrust-winverifytrust). Для системного компонента Windows может запросить повышение прав.

В разделе «Установленные приложения» можно удалить RAyugram. Данные аккаунта и пользовательские файлы сохраняются. Идентификатор установки Windows для всех обновлений — `{40AB17F9-BA72-44D2-B690-4683639110C1}`.

---

## English

[← RAyugram](../README.en.md)　·　[Русский](#выпуск-для-windows-x64)

`Release.bat` is for maintainers. Install the [client build tools](./BUILD.md#english), [.NET SDK 8+](https://dotnet.microsoft.com/download) and [GitHub CLI](https://cli.github.com/). Check `gh auth status`, write access to `melineceo/RAyugram`, the HTTPS push URL of `origin`, a clean `main` branch and both pinned submodules.

- `.\Release.bat -Check` runs offline packaging, installer and publishing checks with synthetic input. It never uploads anything.
- `.\Release.bat -Local` builds the client and release files locally. The installer needs the corresponding package to be published before it can download it.
- `.\Release.bat` prompts for a version, your own application’s API ID and a masked API hash. Press Enter for the suggested version or use `-Version 0.2.0` to select an unused version. **The default run publishes automatically after the checks.**

Register your own application at [my.telegram.org](https://my.telegram.org/apps) and review the [Telegram API terms](https://core.telegram.org/api/terms). Never use credentials that belong to another client. The release script skips the local `.env` and deletes its temporary input when compilation finishes. **The distributed EXE still contains the supplied values.** Keep build intermediates private.

The script builds locally with one job. It prepares a Windows x64 setup EXE, a version-specific application package and `SHA256SUMS.txt` under `target\releases\v<version>\<run>\`. It pushes the source commit, uploads the three files to a draft, verifies GitHub’s asset sizes and SHA-256 digests, publishes a pre-release and updates the download links in both READMEs. It does not replace an existing release. Check for an unfinished draft if an upload fails.

The unsigned installer defaults to `%LOCALAPPDATA%\Programs\RAyugram`. It verifies the application package against an embedded SHA-256 digest and checks Microsoft’s signature before running missing Visual C++ x64 or WebView2 installers. Uninstalling through Windows Settings keeps the user’s account data. The persistent Windows product ID is `{40AB17F9-BA72-44D2-B690-4683639110C1}`.
