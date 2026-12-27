# Техническое задание: v2actl — CLI-клиент и контроллер для v2rayA

## 1. Общее описание и стек
* Цель: Разработать быстрый, надёжный CLI-клиент на языке Rust (Edition 2024) для управления демоном v2rayA через его внутренний HTTP/REST API.
* Сценарии использования: прямое управление из терминала, привязка к хоткеям оконного менеджера (Hyprland), интеграция со статус-барами (Caelestia/Waybar/QuickShell) через машиночитаемый JSON-вывод и автоматизация в скриптах.
* Требования к производительности: синхронный блокирующий стек (reqwest::blocking без tokio) для мгновенного холодного старта (< 5 мс) и минимального потребления памяти.

### Зависимости (Cargo.toml)
```toml
[dependencies]
clap = { version = "4", features = ["derive", "env"] }
reqwest = { version = "0.12", default-features = false, features = ["blocking", "json", "rustls-tls"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
toml = "0.8"
dirs = "6"
thiserror = "2"
keyring = { version = "3", features = ["linux-native"] }
rpassword = "7"
libc = "0.2"
```

## 2. Архитектура и структура проекта
Проект разделяется на библиотечный слой (lib.rs), инкапсулирующий протокол v2rayA, и тонкий CLI-слой (main.rs, cli/*):

```text
v2actl/
├── Cargo.toml
├── LICENSE                  # GNU GPL v3.0
├── README.md
├── SPEC.md
└── src/
    ├── main.rs              # Точка входа, парсинг CLI, маршрутизация команд, форматирование ошибок и exit codes
    ├── lib.rs               # Публичный реэкспорт SDK (V2aClient, Config, models, Error)
    ├── error.rs             # Иерархия ошибок (thiserror)
    ├── config.rs            # Работа с ~/.config/v2actl/config.toml (только нечувствительные данные)
    ├── secrets.rs           # Безопасное хранилище кредов и токенов (Keyring -> \$XDG_RUNTIME_DIR -> ~/.cache)
    ├── api/
    │   ├── mod.rs
    │   ├── client.rs        # HTTP-клиент: no_proxy, авто-релогин, бэкофф при REQUEST_IN_PROGRESS, wait_connected
    │   ├── models.rs        # Строго типизированные структуры данных API v2rayA
    │   └── endpoints.rs     # Реализация методов API поверх V2aClient
    └── cli/
        ├── mod.rs           # Декларация команд и флагов на clap
        ├── auth.rs          # Команды: login, logout
        ├── power.rs         # Команды: on, off, toggle, status (--json)
        ├── nodes.rs         # Команды: list, use, ping
        ├── subs.rs          # Команды: sub list, sub update, import
        └── logs.rs          # Команды: logs (-f), version
```

## 3. Требования к безопасности и хранению данных
1. Запрет на хранение секретов в config.toml:
   Файл ~/.config/v2actl/config.toml содержит только нечувствительные параметры:
   ```toml
   url = "http://localhost:2017"
   username = "Fantom19011"
   default_outbound = "proxy"
   ```
2. Хранилище секретов (src/secrets.rs):
   * Приоритет 1 — Freedesktop Secret Service (keyring): сервис "v2actl", ключи "password:<username>" и "token:<username>".
   * Приоритет 2 (fallback для headless/SSH без D-Bus) — $XDG_RUNTIME_DIR/v2actl/token (/run/user/$UID/v2actl/token в tmpfs).
   * Приоритет 3 (если $XDG_RUNTIME_DIR отсутствует) — ~/.cache/v2actl/token.
3. Правила безопасной работы с файловой системой (для fallback-файлов):
   * Директории создаются с правами 0700.
   * Файлы создаются сразу с правами 0600 (OpenOptions::new().mode(0o600) на этапе open, а не chmod после записи).
   * Запись выполняется атомарно: во временный файл token.tmp.<pid> в той же директории -> sync_all() -> fs::rename().
   * Проверка перед чтением: владелец (st_uid) обязан совпадать с libc::geteuid(), а права (st_mode & 0o077) обязаны быть равны 0.
4. Безопасный ввод пароля (v2actl login):
   * Запрещено принимать пароль через CLI-флаг (виден в /proc/<pid>/cmdline и истории шелла).
   * Поддерживаемые способы: интерактивный ввод без эха (rpassword::prompt_password), чтение из stdin (--password-stdin) или env V2ACTL_PASS (удалить через env::remove_var после чтения).

## 4. Спецификация протокола API v2rayA (src/api/)
### 4.1. Особенности транспорта (client.rs)
1. Изоляция от системного прокси: reqwest::blocking::Client инициализируется с .no_proxy().
2. Заголовки: Authorization: <jwt_token> (без префикса Bearer).
3. Единый конверт ответов: HTTP 200 OK с JSON { "code": "SUCCESS" | "FAIL", "message": "...", "errorCode": "...", "data": { ... } }. Исключение: GET /api/logger возвращает text/plain.
4. Автоматическое обновление сессии: при HTTP 401 или errorCode == "SESSION_INVALID" клиент берёт пароль из secrets, вызывает POST /api/login, сохраняет новый токен и повторяет исходный запрос (строго 1 раз).
5. Ретраи при занятости бэкенда: если на GET-запрос приходит errorCode == "REQUEST_IN_PROGRESS", клиент делает до 3 повторов с задержками 400ms, 800ms, 1600ms.
6. Устойчивость к обрыву сокета при смене маршрутов (wait_connected): при сетевой ошибке/таймауте на POST /api/v2ray и PUT /api/outboundConnections клиент переходит в поллинг GET /api/touch (интервал 500ms, таймаут 15s) до running == true и непустого connected_server.
7. Сериализация сложных Query-параметров: параметры touch и whiches в GET-запросах сериализуются в JSON-строку и кодируются через URL-encoding.

### 4.2. Модели данных (models.rs)
* TouchType: "server" | "subscription" | "subscriptionServer"
* Which: { _type: TouchType, id: i64, sub?: i64, pingLatency?: String, Link?: String, outbound?: String, selected?: bool }
* TouchServer: { id: i64, _type: TouchType, name: String, address: String, net: String, pingLatency: String, sub?: i64, connected?: bool }
* TouchSubscription: { id: i64, _type: TouchType, remarks?: String, profileTitle?: String, host: String, address: String, status: String, info: String, servers: Vec<TouchServer>, autoSelect: bool }
* TouchResponse: { running: bool, networkPaused: bool, touch: { servers, subscriptions, connectedServer: Option<Vec<Which>> } }
* OutboundSetting: { probeURL: String, probeInterval: String, type: String, selected?: String }
* VersionResponse: { version: String, coreVersion?: String, os: String, isRoot: bool, tunSupported: bool, lite: i32 }

### 4.3. Карта эндпоинтов (endpoints.rs)
* POST /api/login — авторизация ({"username", "password"} -> {"token"}).
* GET /api/version — информация о демоне и ядре.
* GET /api/touch — полное состояние подключений, подписок и серверов.
* POST /api/v2ray / DELETE /api/v2ray — запуск / остановка ядра и прозрачного прокси.
* PUT /api/outboundConnections — назначение списка нод (touches: Vec<Which>) для указанного outbound.
* PUT /api/outboundSelection — фиксация одной ноды (which: Option<Which>) внутри балансируемой группы (null — сброс).
* GET /api/outbounds / GET /api/outbound?outbound=<name> — список и настройки аутбаундов.
* PUT /api/subscription — обновление подписки (Which + опционально "bypassProxy": true).
* POST /api/import — импорт подписки или ссылки ({"url", "which": null, "bypassProxy"}).
* GET /api/nodeLatency?whiches=<json> / GET /api/httpLatency?whiches=<json> — замер TCP/HTTP-задержек.
* GET /api/logger?skip=<usize> — чтение логов ядра с байтового смещения.

## 5. Спецификация команд CLI (src/cli/)
Все команды чтения поддерживают флаг --json (-j). Ошибки выводятся строго в stderr, exit code: 0 (успех), 1 (ошибка API/сети/конфига), 2 (неверные аргументы).

* v2actl login [--url <url>] [--user <username>] [--password-stdin] — сохраняет конфиг и креды в secrets.
* v2actl logout — удаляет креды и токен из Keyring и очищает fallback-файл.
* v2actl on (start) / off (stop) / toggle — управление питанием ядра.
* v2actl status [--json] (команда по умолчанию) — статус ядра, активный сервер outbound=="proxy", адрес, протокол, пинг, extra_count.
* v2actl list (ls) [--sub <id>] [--json] — список нод в формате <sub_id>:<server_id> с маркерами активности (* proxy, + extra).
* v2actl use <target> [--outbound <name>] [--select-only] — переключение ноды (<sub_id>:<server_id> или <server_id>).
* v2actl ping [--http] [--sub <id>] [--json] — замер TCP/HTTP задержек.
* v2actl sub list [--json] / sub update [id] [--bypass-proxy] / import <url> [--bypass-proxy] — управление подписками.
* v2actl logs [-f | --follow] — чтение и стриминг логов ядра.
* v2actl version [--json] — версии v2actl, демона v2rayA и ядра.

## 6. Критерии приёмки
1. cargo clippy --all-targets и cargo test проходят без предупреждений.
2. При запуске v2actl status --json в stdout попадает исключительно валидный JSON.
3. При удалении токена из Keyring/кэша следующая команда прозрачно выполняет релогин и завершается с кодом 0.
4. В config.toml ни при каких сценариях не записываются ни пароль, ни JWT-токен.
