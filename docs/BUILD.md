[← RAyugram](../README.md)　·　[English](#english)

# Сборка для Windows x64

Понадобятся Git, стабильный Rust 1.95 или новее для `x86_64-pc-windows-msvc`, средства сборки Visual Studio с компонентами C++ и Windows SDK, CMake. На первой сборке Cargo скачивает зависимости. Оставьте достаточно места для промежуточных файлов. На ПК с ограниченной памятью используйте один поток сборки.

## Получение исходников

```powershell
git clone https://github.com/melineceo/RAyugram.git
cd RAyugram
git submodule update --init --depth 1 .upstream/AyuGramDesktop
git -C .upstream/AyuGramDesktop submodule update --init --depth 1 Telegram/lib_ui
```

Подмодули предоставляют ресурсы, палитру и метрики. Компилировать AyuGram или устанавливать Qt для этих шагов не требуется. После обновления исходников повторите обе команды `submodule update`.

## Сборка клиента

Запустите в **Developer PowerShell for Visual Studio** для x64.

```powershell
cargo build --locked --release --bin rayugram -j 1 --config profile.release.package.rayugram.codegen-units=16
.\target\release\rayugram.exe
```

Рядом с EXE должна быть `ntgcalls.dll`. Её копирует [скрипт сборки библиотеки](../vendor/ntgcalls-sys/build.rs). Для мини-приложений нужен [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/), для нативных компонентов — [Microsoft Visual C++ Redistributable x64](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist).

В чистой сборке можно ввести API ID и API hash своего приложения при первом запуске. Получите их [на портале Telegram](https://my.telegram.org/apps) согласно [условиям Telegram API](https://core.telegram.org/api/terms). Используйте только данные зарегистрированного вами приложения. **Сборка с заполненным `.env` или переменными `RAYUGRAM_API_ID` и `RAYUGRAM_API_HASH` встраивает их в программу.** Значения можно извлечь из EXE. Удаление `.env` не меняет уже собранные файлы.

Для запуска локальных тестов используйте `cargo test --locked -j 1`. Не публикуйте содержимое `target`, каталоги с данными аккаунта и журналы сборки целиком.

---

## English

[← RAyugram](../README.en.md)　·　[Русский](#сборка-для-windows-x64)

Use Git, stable Rust 1.95 or newer targeting `x86_64-pc-windows-msvc`, Visual Studio Build Tools with C++ and the Windows SDK, and CMake. Cargo downloads dependencies on the first build. The commands below use one build job to reduce peak memory use.

```powershell
git clone https://github.com/melineceo/RAyugram.git
cd RAyugram
git submodule update --init --depth 1 .upstream/AyuGramDesktop
git -C .upstream/AyuGramDesktop submodule update --init --depth 1 Telegram/lib_ui
cargo build --locked --release --bin rayugram -j 1 --config profile.release.package.rayugram.codegen-units=16
.\target\release\rayugram.exe
```

Run the build from an x64 **Developer PowerShell for Visual Studio**. Repeat both submodule commands after updating. The submodules provide assets, colors and layout data. No Qt build is needed. The [library build script](../vendor/ntgcalls-sys/build.rs) places `ntgcalls.dll` beside the executable. Mini apps use the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Native components use the [Visual C++ Redistributable for x64](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist).

A clean build lets you supply your own application’s API ID and API hash on first run. Register your application at [my.telegram.org](https://my.telegram.org/apps) and review the [Telegram API terms](https://core.telegram.org/api/terms). **Building with configured values in `.env` or the `RAYUGRAM_API_ID` and `RAYUGRAM_API_HASH` environment variables embeds them in the executable.** They can be recovered from the EXE. Removing the file leaves earlier builds unchanged.

Run local tests with `cargo test --locked -j 1`. Keep your build directory, account data and unredacted build logs private.
