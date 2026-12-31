> [!WARNING]
> **Ранняя версия.** RAyugram может вылетать, зависать и работать с ошибками. Если что-то пошло не так, [сообщите об этом в Issues](https://github.com/melineceo/RAyugram/issues/new?template=bug.yml). Перед отправкой скройте личные данные.

<p align="center"><strong>Русский</strong>　·　<a href="./README.en.md">English</a></p>

<p align="center">
  <img src="./docs/RAyugram.png" width="100%" alt="RAyugram Desktop для Windows x64. Знак «Вуаль × Андромеда»">
</p>

<p align="center">
  <strong>Неофициальный клиент Telegram для Windows, написанный на Rust.</strong><br>
  Интерфейс и поведение основаны на <a href="https://github.com/AyuGram/AyuGramDesktop">AyuGram Desktop</a>. Для подключения используется Telegram API.
</p>
<p align="center">
  <a href="https://github.com/melineceo/RAyugram/releases"><b>Релизы</b></a>　·　
  <a href="./docs/BUILD.md">Сборка</a>　·　
  <a href="https://github.com/melineceo/RAyugram/issues">Ошибки</a>　·　
  <a href="https://t.me/hackerstonecorp">Канал автора</a>　·　
  <a href="./LICENSE">GPL v3</a>
</p>

## С чего начать

Сейчас доступны **исходники версии 0.1.0**. Первый установщик для Windows x64 появится в [Releases](https://github.com/melineceo/RAyugram/releases) после проверки сборки. Портативной версии пока нет. Кнопка **Code → Download ZIP** скачивает исходный код без вложенных репозиториев. Для самостоятельной сборки воспользуйтесь [инструкцией с Git](./docs/BUILD.md).

Если хотите узнать о выходе установщика, выберите на GitHub **Watch → Custom → Releases**.

## Что умеет RAyugram

Здесь можно открыть привычные папки Telegram, ответить в теме форума, посмотреть историю и вернуться к разговору с того же места. Оформление опирается на ресурсы AyuGram, а окна, отрисовка и работа с сообщениями реализованы на Rust.

| Раздел | Возможности |
| :--- | :--- |
| **Чаты** | Папки аккаунта, архив, закрепления, поиск, ответы, реакции, комментарии к публикациям и темы форумов. |
| **Мультимедиа** | Альбомы, голосовые сообщения, видеокружки, истории, музыка, просмотр видео и управление загрузками. |
| **История сообщений** | Локальная история правок. Экспорт чата в HTML для чтения и JSON для обработки, с выбором дат и вложений. |
| **Группы и каналы** | Профили, настройки сообщества, розыгрыши и недавние действия в пределах прав аккаунта. |
| **Звонки** | Голосовые и видеозвонки, подключение к групповым видеочатам, управление микрофоном и камерой. |
| **Оформление** | Темы, обои, масштаб, скругление аватаров и набор значков, включая «Вуаль × Андромеда». |
| **Windows** | Область уведомлений, автозапуск, сочетания клавиш и режим стримера. |

## Что важно знать

- История изменений хранится на компьютере. Telegram не возвращает клиенту все прошлые редакции сообщений при первом входе.
- Видеочаты и воспроизведение медиа зависят от устройств и системных компонентов. Проверьте звук и видео до важного звонка.
- Режим стримера зависит от способа захвата экрана. Проверьте предпросмотр трансляции до показа личной переписки.
- Клиент поддерживает режим призрака. Его поведение затрагивает статусы чтения и присутствия, которые регулирует [пункт 1.4 условий Telegram API](https://core.telegram.org/api/terms). Учитывайте это при использовании и распространении сборок.

## Как сообщить об ошибке

[Создайте Issue](https://github.com/melineceo/RAyugram/issues/new?template=bug.yml) на русском или английском. Укажите версию из **О программе**, версию Windows, последовательность действий, ожидаемый результат и что произошло. Если проблема в звонке, уточните, был ли это личный звонок, видеочат группы или трансляция.

**Не прикладывайте** файлы сессий, базы сообщений, `.env`, API hash, коды входа и QR-коды авторизации. На скриншотах закройте номера телефонов, имена и содержимое чатов.

---

<p align="center">
  <img src="./assets/brand/cosmos/07-veil-andromeda-256.png" width="54" alt="Логотип RAyugram"><br>
  <strong>Вуаль × Андромеда</strong><br>
  <a href="./assets/brand/cosmos/07-veil-andromeda.svg">SVG</a>　·　
  <a href="./assets/brand/cosmos/07-veil-andromeda.png">PNG</a>　·　
  <a href="./assets/brand/cosmos/07-veil-andromeda.ico">ICO</a>
</p>

RAyugram — независимый проект [Hackerstone](https://t.me/hackerstonecorp). Спасибо авторам [AyuGram Desktop](https://github.com/AyuGram/AyuGramDesktop), [Telegram Desktop](https://github.com/telegramdesktop/tdesktop), [grammers](https://github.com/Lonami/grammers) и [NTgCalls](https://github.com/pytgcalls/ntgcalls).

[Лицензия GNU GPL v3](./LICENSE) · [Ресурсы и лицензии компонентов](./docs/NOTICES.md)
