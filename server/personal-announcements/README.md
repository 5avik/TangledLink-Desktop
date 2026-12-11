# Личные уведомления TangledLink

Сервер авторизации отдаёт личные уведомления через
`GET /v1/announcements/personal`. VPN-логин берётся из действующей
Bearer-сессии. Общая лента `GET /v1/announcements` работает отдельно.

## Подключение на сервере авторизации

Поместите оба файла `.mjs` рядом с `server.mjs`. Используйте ту же версию
Node.js с `node:sqlite`, на которой работает сервер авторизации.

В `server.mjs` импортируйте модуль и откройте базу после настройки `umask`.

```js
import { openPersonalAnnouncements, personalAnnouncementsRoute } from './personal-announcements.mjs';

const personalAnnouncements = openPersonalAnnouncements(
  process.env.PERSONAL_ANNOUNCEMENTS_DB ?? '/var/lib/tngl-auth/personal-announcements.sqlite',
);
```

Внутри существующего обработчика, после общего ограничения частоты запросов
и внутри блока `try`, добавьте маршрут перед обработчиком неизвестных путей.
Используйте текущий экземпляр `auth` и существующий `reply`.

```js
const personalFeed = personalAnnouncementsRoute(req, auth, personalAnnouncements);
if (personalFeed) return reply(200, personalFeed);
```

Если прокси перечисляет допустимые URL, направьте новый путь в сервер
авторизации с сохранением заголовка `Authorization`. Сохраните существующий
маршрут общей ленты. Без действующей сессии новый маршрут возвращает 401.

## Отправка

Запускайте команду от имени пользователя службы авторизации, с тем же
`PERSONAL_ANNOUNCEMENTS_DB`, если он задан. Указывайте точные VPN-логины
через запятую и срок действия в часах.

```sh
node send-personal.mjs 'login1,login2' 24 'Обслуживание' 'Сегодня обновляем ваш сервер.'
```

Команда выводит ID отправленного сообщения. Личные уведомления доступны
в обновлённом десктопном клиенте после входа. Пока клиент работает, в том
числе в трее, он опрашивает ленту примерно раз в 30 секунд.
