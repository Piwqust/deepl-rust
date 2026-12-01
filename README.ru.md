<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg">
  <img src="docs/assets/banner-light.svg" alt="DeepL Rust: приложение DeepL для Windows, пересобранное на Rust" width="100%">
</picture>

<p align="center">
  <a href="https://github.com/Piwqust/deepl-rust/releases/latest"><img src="https://img.shields.io/github/v/release/Piwqust/deepl-rust?style=flat-square&color=c4321d&label=скачать" alt="Последний релиз"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-3f6fb5?style=flat-square" alt="Windows 10 и 11">
  <img src="https://img.shields.io/badge/Rust-stable-c4321d?style=flat-square&logo=rust&logoColor=white" alt="Rust stable">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-57534e?style=flat-square" alt="Лицензия MIT"></a>
  <a href="https://github.com/Piwqust/deepl-rust/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Piwqust/deepl-rust/ci.yml?style=flat-square&label=CI" alt="CI"></a>
</p>

<p align="center">
  <b>Выделите текст в любой программе, нажмите <kbd>Ctrl</kbd>+<kbd>C</kbd>+<kbd>C</kbd> — и читайте перевод.</b><br>
  Всё, ради чего ставят DeepL для Windows, в одном файле на 17 МБ, который ждёт в трее, занимая 42 МБ.
</p>

<p align="center">
  <a href="#установка">Установка</a> ·
  <a href="#что-умеет">Что умеет</a> ·
  <a href="#почему-так-легко">Почему так легко</a> ·
  <a href="#сборка">Сборка</a> ·
  <a href="CHANGELOG.md">История версий</a> ·
  <a href="README.md">English</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/main-translate-dark.png">
  <img src="docs/screenshots/main-translate-light.png" alt="Переводчик" width="100%">
</picture>

## Зачем

Приложение DeepL для Windows — это .NET, WPF и встроенный Chromium: пять процессов, 415 файлов и почти
гигабайт памяти, в основном ради того, чтобы ждать в трее нажатия Ctrl+C+C. DeepL Rust делает то же
самое одним процессом без браузера внутри. Переводит **ваш собственный аккаунт DeepL** (подойдёт и
бесплатный) через официальный [сервер DeepL MCP](https://developers.deepl.com/docs/mcp). Ключ API не
нужен, платить ничего не нужно.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/compare-dark.svg">
  <img src="docs/assets/compare-light.svg" alt="Память в трее: DeepL 895–972 МБ, DeepL Rust 42 МБ. Процессов: 5 и 1. Файлов: 415 и 1." width="100%">
</picture>

| Замеры на одном компьютере | DeepL для Windows 26.11 | DeepL Rust 0.5 |
|---|---:|---:|
| Выделено памяти, в трее | 895–972 МБ | **42 МБ** |
| Выделено памяти, открыто главное окно | 895–972 МБ | **70–74 МБ** |
| Рабочий набор в трее (столбец «Память» в Диспетчере задач) | 840–950 МБ | **1,1 МБ** |
| От запуска до готовых окон | не замерялось | **0,06–0,07 с** |
| От Ctrl+C+C до готового мини-окна | не замерялось | **2 мс** |
| Процессов / файлов | 5 / 415 | **1 / 1** |

i9-14900K, RTX 4080, Windows 11; `deepl-rust.exe --bench`, три прогона. Как мерили и сырые числа:
[docs/PERFORMANCE.md](docs/PERFORMANCE.md).

## Установка

1. Скачайте `deepl-rust.exe` из [последнего релиза](https://github.com/Piwqust/deepl-rust/releases/latest).
2. Закройте приложение DeepL, иначе на Ctrl+C+C ответят обе программы.
3. Запустите `deepl-rust.exe`, нажмите «Войти», войдите в DeepL в браузере и разрешите доступ.
4. Выделите текст в любой программе и дважды нажмите C, удерживая Ctrl.

Если закрыть окно, DeepL Rust останется в трее. Данные хранятся в `%LOCALAPPDATA%\DeepLRust`. Вход и
история зашифрованы для вашей учётной записи Windows. В журнал пишутся только события и время, без
текстов и токенов.

## Что умеет

<table>
<tr>
<td width="50%" valign="top">

**Ctrl+C+C где угодно.** Мини-окно появляется рядом с текстом: перевод, поиск языка, «Скопировать»,
«Редактировать» и «Заменить», которая ставит результат на место выделенного.

</td>
<td width="50%" valign="top">

**DeepL Write.** Исправление и улучшение, стиль и тон, правки подсвечены.
<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>W</kbd> на любом выделенном тексте.

</td>
</tr>
<tr>
<td valign="top">

**Перевод при письме.** Выделите свой текст в редакторе, нажмите сочетание, и перевод встанет на
его место. Включается в настройках.

</td>
<td valign="top">

**Текст с экрана.** <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>O</kbd>: обведите любой текст, Windows его
распознает (до трёх языков, с поддержкой тёмных тем), DeepL переведёт.

</td>
</tr>
<tr>
<td valign="top">

**Файлы и картинки.** DOCX, PPTX, XLSX, PDF и другие через DeepL. Картинки и `.txt` переводятся как
текст и не тратят месячный лимит DeepL на документы.

</td>
<td valign="top">

**История и «Сохраненное».** Зашифрованы на вашем компьютере, есть поиск. Отметьте звёздочкой то,
что пригодится снова, и выгрузите в CSV.

</td>
</tr>
<tr>
<td valign="top">

**Настройки как у DeepL.** Автозапуск, что делает крестик, свои сочетания клавиш, программы, где
сочетания не работают, прокси, экспорт журнала, светлая и тёмная тема.

</td>
<td valign="top">

**Спокойные анимации.** Ответ плавно проявляется, страницы сменяются за 180 мс, кольцо загрузки
появляется только у долгого ответа. Если в Windows выключено «Показывать анимацию», ничего не движется.

</td>
</tr>
</table>

<table>
<tr>
<td width="50%">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/quick-translate-dark.png">
  <img src="docs/screenshots/quick-translate-light.png" alt="Мини-окно" width="100%">
</picture>
</td>
<td width="50%">
<img src="docs/screenshots/quick-write-style.png" alt="Write в мини-окне: стиль и тон" width="100%">
</td>
</tr>
<tr>
<td>
<img src="docs/screenshots/main-history.png" alt="История" width="100%">
</td>
<td>
<img src="docs/screenshots/main-write-light.png" alt="DeepL Write в главном окне" width="100%">
</td>
</tr>
</table>

## Почему так легко

- **Никакого браузера внутри.** Один процесс на Rust рисует свои окна через
  [GPUI](https://github.com/zed-industries/zed) и [GPUI Kit](https://github.com/longbridge/gpui-kit).
- **Программная отрисовка по умолчанию.** Один только видеодрайвер приносит в процесс больше 100 МБ.
  WARP, собственный растеризатор Windows, переводчику хватает с запасом и запускается втрое быстрее.
  Видеокарту можно включить в настройках.
- **Ничего не создаётся заранее без нужды.** Мини-окно ждёт готовым и скрытым, поэтому Ctrl+C+C его
  только заполняет и показывает. Главное окно создаётся при первом открытии (~10–14 мс) и освобождается
  через три минуты в трее; набранный текст сохраняется.
- **Память возвращается Windows,** когда программа уходит в трей.
- **Raw Input вместо перехвата клавиатуры.** Программа не стоит на пути чужих нажатий.

Подробности: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Сборка

Windows 10 или 11 (x64), Rust stable с набором MSVC и Windows SDK (GPUI собирает шейдеры через `fxc.exe`).

```powershell
cargo build --release -p deepl-rust
```

```powershell
cargo test -p deepl-rust-core -p deepl-rust
```

```powershell
target\release\deepl-rust.exe --selftest $env:TEMP\deepl-rust-selftest
```

## Участие и безопасность

- Баг-репорты, идеи и переводы интерфейса приветствуются: см. [CONTRIBUTING.md](CONTRIBUTING.md).
- Подробности о хранении данных и безопасности: [SECURITY.md](SECURITY.md).

## Вопросы

**Это приложение DeepL?** Нет. Это независимый проект, который обращается к открытому серверу DeepL
MCP от имени вашего аккаунта.

**Нужен ключ API или платный тариф?** Нет. Подойдёт бесплатный аккаунт DeepL с его лимитами (50 000
символов текста и один документ в месяц); считает их сервер DeepL.

**Чего нет?** Голосового перевода, редактирования глоссариев и командных функций: через сервер MCP
DeepL их не даёт. Страница «Голос» ведёт в DeepL Voice.

## Правовое

DeepL Rust — независимый неофициальный проект, не связанный с DeepL SE. «DeepL» — товарный знак
DeepL SE, здесь он только называет сервис, к которому подключается программа. Кода DeepL в программе
нет; значок приложения — перекрашенный в красный цвет Rust логотип DeepL для обозначения сервиса, к
которому подключается программа. Лицензия [MIT](LICENSE), сторонние лицензии в [NOTICE.md](NOTICE.md).
