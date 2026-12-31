# RAyugram Desktop

[Русский](../README.md)　·　[English](../README.en.md)

RAyugram is an independent Telegram API client. The Rust application is released under the [GNU General Public License, version 3](../LICENSE). It is not an official release from Telegram or the AyuGram team.

## Interface and artwork

- [AyuGram Desktop](https://github.com/AyuGram/AyuGramDesktop/tree/0f2a31bb420de98f331990432265b131b8d836b5) and [Telegram Desktop](https://github.com/telegramdesktop/tdesktop) provide the design references, icons, themes, resources and export assets. See the upstream [license](https://github.com/AyuGram/AyuGramDesktop/blob/0f2a31bb420de98f331990432265b131b8d836b5/LICENSE) and [copyright notice](https://github.com/AyuGram/AyuGramDesktop/blob/0f2a31bb420de98f331990432265b131b8d836b5/LEGAL).
- [AyuGram/lib_ui](https://github.com/AyuGram/lib_ui/tree/e3d058223aea0b68938a07a7d436d67aaf2b1b30) provides the UI palette, emoji data and other shared assets. See [Desktop App Toolkit notices](https://github.com/desktop-app/legal/blob/master/LEGAL).
- The **Veil × Andromeda** mark adapts [AyuGram’s airplane silhouette](https://github.com/AyuGram/AyuGramDesktop/blob/0f2a31bb420de98f331990432265b131b8d836b5/Telegram/Resources/art/ayu/default/app.svg) with a folded R. The galaxy background is an illustration. [Editable artwork](../assets/brand/cosmos/07-veil-andromeda.svg) · [Windows icon](../assets/brand/cosmos/07-veil-andromeda.ico).
- Open Sans Regular and Semibold. Digitized data © 2010–2011 Google Corporation. [Apache License 2.0](../assets/fonts/LICENSE-APACHE).

## Libraries

- [grammers](https://github.com/Lonami/grammers) and the local [grammers-mtsender](../vendor/grammers-mtsender) patch. [MIT](../vendor/grammers-mtsender/LICENSE-MIT) or [Apache 2.0](../vendor/grammers-mtsender/LICENSE-APACHE).
- [NTgCalls 3.0.7](https://github.com/pytgcalls/ntgcalls/tree/v3.0.7) is dynamically linked. [LGPL v3](../vendor/ntgcalls-sys/LICENSE) · [Notices](../vendor/ntgcalls-sys/THIRD_PARTY_NOTICES.md) · [Binary origin, checksums and replacement instructions](../vendor/ntgcalls-sys/README.md).
- [Math rendering notices](../assets/article-math-notices.txt).

[Cargo.toml](../Cargo.toml) lists the direct Rust dependencies. [Cargo.lock](../Cargo.lock) records the resolved versions.
