# Relay для собственного хоста

Отдельный Python-сервис для Claim Borders. Minecraft-сервер ничего не устанавливает и не пересылает: мод подключается к вашему `wss://relay.example.com/v1/relay` напрямую. Relay проверяет подписи идентичности Ed25519 и направляет непрозрачные зашифрованные сообщения между подключёнными клиентами одного realm. Содержимое сообщений он не расшифровывает и не журналирует. Формат обмена описан в [PROTOCOL.md](PROTOCOL.md).

Сертификаты самоподписанные: имя и Minecraft UUID — заявления владельца ключа, а не проверка владения аккаунтом. При добавлении друга сверяйте его код ключа через доверенный канал. Realm разделяет каталоги и маршруты; это не пароль. При необходимости ограничьте доступ общим токеном оператора.

## Managed release endpoint

Use the [managed deployment guide](DEPLOY-MANAGED.md) and `compose.managed.yaml` for the project endpoint on TCP 9443. The generic private deployment below remains separate.

The release client uses `wss://relay-horizon.draimcido.net:9443/v1/relay` on the owner's host.
It authenticates using its existing local Ed25519 identity; it sends no shared bearer token.
For this public instance, leave `RELAY_ACCESS_TOKEN` empty and retain the normal signed challenge
authentication, realm isolation and queue/rate limits. Do not copy service secrets into a client package.

The release client does not use the former private Shared DeepL fallback. Existing private client
settings remain untouched for rollback; personal DeepL keys remain local. The private deployment
instructions below describe the separate token-protected service mode.

Embedding this endpoint does not deploy or verify the production service. TLS, real client authentication,
delivery monitoring, capacity, recovery/failover and the release soak test still require acceptance.

## Запуск через Docker Compose и HTTPS

Нужны собственный сервер с Docker Compose, домен с DNS A/AAAA на этот сервер и доступные TCP 80/443 (UDP 443 необязателен). Скопируйте **весь каталог `relay/`** на свой сервер и выполните в нём:

```sh
cp .env.example .env
chmod 600 .env
python3 -c 'import secrets; print(secrets.token_urlsafe(32))'
```

В `.env` задайте `DOMAIN=relay.example.com`. При желании вставьте созданный токен в `RELAY_ACCESS_TOKEN=` и укажите тот же токен в настройке relay клиента. Токен передаётся заголовком `Authorization: Bearer …`, никогда в URL. Пустое значение разрешает доступ всем, кто предъявил корректную подпись ключа. Не отправляйте `.env` в Git и не публикуйте токен в чате.

```sh
docker compose up -d --build
curl --fail https://relay.example.com/healthz
```

Ожидаемый ответ: `["ok","1.2.0"]`. Caddy получает и обновляет TLS-сертификат автоматически. Клиентам задайте `wss://relay.example.com/v1/relay`. Relay доступен только во внутренней Docker-сети, наружу выставлен Caddy. DNS и сертификаты настраиваются на вашем сервере; публикация из этого репозитория не выполняется.

```sh
docker compose ps
docker compose down
```

Стандартные логи контейнеров отключены; не включайте access/debug-логи прокси с заголовками авторизации или телами сообщений. Healthcheck не требует токена и раскрывает только статус и версию.

## Запуск без Docker

Требуется Python 3.12 или новее:

```sh
python3 -m venv .venv
. .venv/bin/activate
pip install -r requirements.txt
python -m dhrelay --host 127.0.0.1 --port 8765
curl --fail http://127.0.0.1:8765/healthz
```

`RELAY_ACCESS_TOKEN`, `RELAY_HOST`, `RELAY_PORT` и `RELAY_TRUSTED_PROXY_CIDRS` читаются из окружения. Файл `.env` автоматически читает только Compose: для ручного запуска задайте переменные в вашем менеджере сервиса. Без параметров сервис слушает `127.0.0.1:8765`. Используйте systemd или другой менеджер для автозапуска и отдельного непривилегированного пользователя.

Для существующего Caddy, установленного на том же хосте, блок сайта:

```caddy
relay.example.com {
    reverse_proxy 127.0.0.1:8765 {
        header_up X-Real-IP {remote_host}
    }
}
```

Прокси должен поддерживать WebSocket upgrade и сохранять `Authorization`. Снаружи используйте WSS; HTTP/WS допустим только на локальном соединении между прокси и сервисом. Сервис не доверяет `X-Forwarded-For`. Заголовок `X-Real-IP` используется только от TCP-адресов из `RELAY_TRUSTED_PROXY_CIDRS` (через запятую; по умолчанию только loopback). Caddy всегда перезаписывает этот заголовок адресом TCP-клиента. Compose задаёт отдельную сеть `172.29.50.0/24`, адрес Caddy `172.29.50.2` и доверие только его `/32` плюс loopback; при явно включённом IP-лимите он поэтому относится к реальным клиентам. Если сеть пересекается с вашей инфраструктурой, согласованно измените подсеть, оба адреса и доверенный `/32` в `compose.yaml`. Для другого прокси добавьте только его точный адрес/CIDR и обязательно настройте перезапись `X-Real-IP`; пустое значение отключает доверие заголовку.

## Общий резервный перевод DeepL

На приватном relay задай `RELAY_DEEPL_API_KEY` личным ключом DeepL и `RELAY_ACCESS_TOKEN` общим токеном доступа. В Compose добавь их в серверный `.env` и выполни `docker compose up -d --build`. При ручном запуске задай переменные в окружении сервиса. DeepL используется через бесплатный API endpoint. Ключ DeepL остаётся на сервере.

Друзьям нужен обновлённый мод, WSS-адрес relay и его токен в **J → Настройки → Связь и друзья**. У всех с этим токеном есть доступ к резерву. При сбое Google мод отправляет текст для перевода через отдельный маршрут `/v1/translate`. Relay передаёт этот текст DeepL и не хранит его. Если игрок настроил личный ключ DeepL, мод использует его вместо общего.

Relay принимает до 500 символов за запрос, до четырёх запросов одновременно и в среднем 600 символов в минуту на всех участников. Месячную или суммарную квоту определяет тариф DeepL.

## Ограничения и хранение

По умолчанию нет квот общего числа подключений, участников одного realm, подключений с одного IP и частоты кадров. Вместимость определяется ресурсами VPS. Срок аутентификации — 10 секунд. Для сохранения отзывчивости оставлены ограничения размера кадра (16 КиБ), шифрованного пакета (8192 байта) и очереди отдельного получателя (128 кадров). Медленный получатель не блокирует остальных; начальный каталог участников передаётся отдельно и не переполняет эту очередь.

Для ручного запуска при необходимости можно задать `RELAY_MAX_CONNECTIONS`, `RELAY_MAX_REALM`, `RELAY_MAX_IP`, `RELAY_RATE`: значение 0 отключает соответствующую квоту. В Compose дополнительные переменные нужно явно добавить в `environment`. Повторное подключение одного ключа ожидает закрытия старой сессии. Сервер и клиент поддерживают WebSocket ping/pong; клиент обнаруживает мёртвое соединение и переподключается. Снимки координат на клиенте объединяются до последнего значения, управляющие кадры дружбы и страницы приватов сохраняют порядок.


Базы данных, истории сообщений, отложенной доставки, сохранения replay-кэша и файлов пользователей нет. Перезапуск очищает присутствие и очереди, клиенты подключаются заново. Fresh challenge привязывает аутентификацию к конкретному соединению. Проверку replay зашифрованных сообщений и доверия друзьям выполняют клиенты; relay не разбирает их содержимое. Оператор видит ключи, realm, имена из сертификатов, IP, время, объём и адресатов трафика; E2E скрывает содержимое, но не эту метаинформацию.

Для резервного копирования достаточно собственной `.env` (безопасное хранилище) и конфигурации. Docker-тома `caddy_data`/`caddy_config` содержат состояние Caddy и сертификаты: их можно резервировать, чтобы избежать повторной выдачи сертификатов. Данных переписки для копирования нет. Обновление: сохраните локальную `.env`, замените исходники и выполните `docker compose up -d --build`.

## Проверка

```sh
python -m unittest discover -s tests -v
```

Тесты поднимают реальные WebSocket-соединения только на `127.0.0.1`, создают ключи Ed25519 в памяти, проверяют доставку непрозрачного сообщения, изоляцию realm, подделку подписи, replay challenge, дубликат ключа, очистку присутствия, ограничения, таймаут, токен и HTTP healthcheck.

## Обновление с 1.0.0

Для мода 0.5.0 нужен relay 1.1.0: у старой версии остаётся ограничение 10 сообщений/с. Сохрани свою `.env` и настройки портов. Если сервис установлен через git и `compose.yaml` менялся только локально, обновление исходников не меняет его порты:

```sh
git pull --ff-only
sudo docker compose up -d --build
curl --fail https://твой-домен:8443/healthz
```

При стандартном HTTPS убери `:8443`. Ответ должен содержать `1.1.0`. Коды друзей и ключи находятся у клиентов; после обновления relay переподключатся автоматически.
