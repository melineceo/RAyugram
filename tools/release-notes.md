> [!WARNING]
> **Тестовая версия · Early build**<br>
> Возможны вылеты и ошибки. [Расскажите, что случилось](https://github.com/melineceo/RAyugram/issues/new?template=bug.yml).<br>
> Crashes and bugs are possible. [Report a problem](https://github.com/melineceo/RAyugram/issues/new?template=bug.yml).

[Русский](#русский)　·　[English](#english)

![RAyugram Desktop](https://raw.githubusercontent.com/melineceo/RAyugram/v{{VERSION}}/docs/RAyugram.png)

## Русский

**[Скачать установщик для Windows x64]({{SETUP_URL}})**

RAyugram Desktop {{VERSION}} — неофициальный клиент Telegram на Rust с интерфейсом на основе AyuGram. Приложение использует Telegram API.

1. Запустите `{{SETUP_NAME}}` и выберите папку. По умолчанию это `%LOCALAPPDATA%\Programs\RAyugram`.
2. Выберите ярлык, значок в трее и автозапуск. При обновлении сохраняются текущие настройки трея.
3. Нажмите **Установить**. Потребуется интернет. Мастер скачает приложение с GitHub, проверит SHA-256 и при необходимости установит компоненты Microsoft.

Файл `.package` скачает сам установщик. Для обновления закройте приложение, включая значок в трее. Удалить программу можно в параметрах Windows. Сессии и локальная история останутся на ПК.

[Описание и ограничения](https://github.com/melineceo/RAyugram/blob/v{{VERSION}}/README.md) · [Канал автора](https://t.me/hackerstonecorp)

## English

**[Download the Windows x64 installer]({{SETUP_URL}})**

RAyugram Desktop {{VERSION}} is an unofficial Telegram client written in Rust. It uses the Telegram API and follows AyuGram’s interface.

1. Run `{{SETUP_NAME}}` and choose a folder. The default is `%LOCALAPPDATA%\Programs\RAyugram`.
2. Choose the desktop shortcut, tray icon and sign-in options. Updates preserve existing tray preferences.
3. Click **Install**. An internet connection is required. Setup downloads the app from GitHub, verifies SHA-256 and installs any missing Microsoft runtimes.

Setup fetches the `.package` file automatically. Before updating, quit the app from the tray. Removing the app through Windows Settings keeps your sessions and local history.

[Features and limitations](https://github.com/melineceo/RAyugram/blob/v{{VERSION}}/README.en.md) · [Author’s channel](https://t.me/hackerstonecorp)

## SHA-256

```text
{{SETUP_SHA256}}  {{SETUP_NAME}}
```

[SHA256SUMS.txt]({{CHECKSUM_URL}}) · [Source](https://github.com/melineceo/RAyugram/tree/v{{VERSION}}) · [GPL v3](https://github.com/melineceo/RAyugram/blob/v{{VERSION}}/LICENSE)
