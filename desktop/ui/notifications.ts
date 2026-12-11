import { invoke } from "@tauri-apps/api/core";
import { t } from "./i18n";

type Notice = { id: string; title: string; body: string; unread: boolean };
const trigger = document.querySelector<HTMLButtonElement>("#notifications-trigger")!;
const dialog = document.querySelector<HTMLDialogElement>("#notifications-dialog")!;
const list = document.querySelector<HTMLUListElement>("#notifications-list")!;
const status = document.querySelector<HTMLParagraphElement>("#notifications-status")!;
let account: string | null = null;
let revision = 0;
let rendered = "";

function setUnread(unread: boolean) {
  trigger.toggleAttribute("data-unread", unread);
  trigger.setAttribute("aria-label", t(unread ? "Уведомления, есть новые" : "Уведомления"));
}

async function refresh(markRead = dialog.open) {
  if (!account) return;
  const request = ++revision;
  try {
    const notices = await invoke<Notice[]>("notification_history", { markRead });
    if (request !== revision) return;
    setUnread(notices.some(notice => notice.unread));
    if (!dialog.open) return;
    status.textContent = notices.length ? "" : t("Пока нет уведомлений");
    const signature = JSON.stringify(notices);
    if (signature === rendered) return;
    rendered = signature;
    list.replaceChildren(...notices.map(notice => {
      const row = document.createElement("li");
      const heading = document.createElement("strong");
      const body = document.createElement("p");
      heading.textContent = notice.title;
      body.textContent = notice.body;
      row.append(heading, body);
      return row;
    }));
  } catch {
    if (request === revision && dialog.open) status.textContent = t("Не удалось загрузить уведомления");
  }
}

export function setNotificationAccount(next: string | null) {
  if (account === next) return;
  account = next;
  revision++;
  rendered = "";
  list.replaceChildren();
  status.textContent = "";
  setUnread(false);
  if (dialog.open) dialog.close();
  void refresh();
}

trigger.addEventListener("click", () => {
  dialog.showModal();
  void refresh(true);
});
window.setInterval(() => void refresh(), 5000);
