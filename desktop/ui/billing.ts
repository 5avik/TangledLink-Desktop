import { invoke } from "@tauri-apps/api/core";
import { locale, t } from "./i18n";

type Plan = { id: string; amountKopecks: number; days: number };
type Order = { id: string; status: string; days?: number | null; expiresAt?: number | null; pendingSync: boolean; amountKopecks: number | null; promoCode: string | null; canPay: boolean };
type RenewalSnapshot = { subscribed: boolean | null; usage: { expires_at: number | null } | null };
type Billing = { keyedPurchases?: boolean; plans: Plan[]; order: Order | null; instructions: string | null };

const dialog = document.querySelector<HTMLDialogElement>("#billing-dialog")!;
const form = document.querySelector<HTMLFormElement>("#billing-form")!;
const plan = document.querySelector<HTMLSelectElement>("#billing-plan")!;
const email = document.querySelector<HTMLInputElement>("#billing-email")!;
const promo = document.querySelector<HTMLInputElement>("#billing-promo")!;
const lockedNote = document.querySelector<HTMLElement>("#billing-locked")!;
const create = document.querySelector<HTMLButtonElement>("#billing-create")!;
const resume = document.querySelector<HTMLButtonElement>("#billing-resume")!;
const refresh = document.querySelector<HTMLButtonElement>("#billing-refresh")!;
const close = document.querySelector<HTMLButtonElement>("#billing-close")!;
const status = document.querySelector("#billing-status")!;
const info = document.querySelector("#billing-order")!;
const instructions = document.querySelector("#billing-instructions")!;
let account: string | null = null;
let billing: Billing | null = null;
let order: Order | null = null;
let busy = false;
let error = "";
let awaitingBrowser = false;
let synced: string | null = null;
let renewedUntil: number | null = null;
let createdHere = false;
let watchedOrderId: string | null = null;
let selectedId: string | null = null;
let drafting = true;
type Attempt = { key: string; planId: string; email: string; promoCode: string };
let draft: Attempt | null = null;

function savePurchase() {
  try {
    if (account) sessionStorage.setItem("billing-selection:" + account, JSON.stringify({draft}));
  } catch { /* Keep the purchase in memory when storage is unavailable. */ }
}

function purchaseKey(details: Omit<Attempt, "key">) {
  if (draft && draft.planId === details.planId && draft.email === details.email && draft.promoCode === details.promoCode) {
    return draft.key;
  }
  draft = { ...details, key: crypto.randomUUID() };
  savePurchase();
  return draft.key;
}

function money(kopecks: number) {
  return new Intl.NumberFormat(locale(), { style: "currency", currency: "RUB" }).format(kopecks / 100);
}

const durations: Record<string, string> = {
  month30: "1 месяц",
  month90: "3 месяца",
  month180: "6 месяцев",
  month360: "12 месяцев",
};

function duration(days: number) {
  const label = durations["month" + days];
  return label ? t(label) : days + " " + t("дн.");
}

function fullyDiscounted(order: Order) {
  return order.amountKopecks === 0;
}

function renewalExpired(order: Order) {
  return order.status === "paid" && order.expiresAt != null && order.expiresAt <= Date.now();
}

function canCreate() {
  if (billing?.keyedPurchases) return drafting;
  return !order || order.status === "cancelled" || renewalExpired(order)
    || (order.status === "paid" && !createdHere && (watchedOrderId !== order.id || synced === order.id))
    || (order.status === "pending" && !order.canPay && !fullyDiscounted(order));
}

function render() {
  const selection = plan.value;
  plan.replaceChildren(...(billing?.plans ?? []).map(item => {
    const option = document.createElement("option");
    option.value = item.id;
    option.textContent = (durations[item.id] ? t(durations[item.id]) : duration(item.days)) + " · " + money(item.amountKopecks);
    return option;
  }));
  if (billing?.plans.some(item => item.id === selection)) plan.value = selection;
  else if (order?.days != null) {
    const existing = billing?.plans.find(item => item.days === order?.days);
    if (existing) plan.value = existing.id;
  }
  const editable = canCreate();
  const keyed = Boolean(billing?.keyedPurchases);
  const showOrder = !keyed || !drafting;
  form.hidden = !billing?.plans.length || (keyed && !editable);
  create.textContent = t(keyed ? "Купить" : "Перейти к оплате");
  lockedNote.hidden = editable;
  create.hidden = !editable;
  email.disabled = promo.disabled = !editable || busy;
  plan.disabled = busy;
  if (!editable) {
    email.value = "";
    promo.value = order?.promoCode ?? "";
  }
  resume.hidden = !showOrder || !order?.canPay || fullyDiscounted(order);
  refresh.hidden = !showOrder || Boolean(keyed && !order);
  resume.disabled = refresh.disabled = close.disabled = busy;
  const awaitingFree = order?.status === "pending" && fullyDiscounted(order);
  const state = order && renewalExpired(order) ? t("Предыдущий заказ оплачен. Срок подписки истёк.")
    : order?.status === "paid"
    ? t(synced !== order.id && watchedOrderId === order.id ? "Оплата подтверждена. Подписка обновляется…" : "Оплата подтверждена.")
    : awaitingFree ? t("Промокод покрыл всю сумму. Ждём подтверждения от Lava.top")
    : order?.status === "applying" || order?.status === "retry" ? t("Оплата обрабатывается.")
    : order?.status === "pending" ? t("Ожидаем оплату.")
    : order ? t("Проверь статус заказа.") : "";
  const total = order?.amountKopecks != null ? money(order.amountKopecks) : "";
  const expiry = order?.status === "paid" && synced === order.id && renewedUntil !== null
    ? t("Действует до ") + new Intl.DateTimeFormat(locale(), { dateStyle: "medium", timeStyle: "short" }).format(renewedUntil * 1000)
    : "";
  info.textContent = !showOrder ? "" : [state, order?.days != null ? duration(order.days) : "", total, order?.promoCode, expiry].filter(Boolean).join(" · ");
  instructions.textContent = showOrder && order?.status === "pending" && !order.canPay && !awaitingFree ? billing?.instructions ?? "" : "";
  status.textContent = busy ? t("Выполняется…") : t(error);
}

async function syncPaid(owner: string) {
  if (order?.status !== "paid" || renewalExpired(order) || synced === order.id) return;
  const { id, expiresAt } = order;
  const snapshot = await invoke<RenewalSnapshot>("refresh_account");
  if (account !== owner || order?.id !== id || snapshot.subscribed !== true) return;
  const expiry = snapshot.usage?.expires_at ?? null;
  const expected = expiresAt == null ? null : Math.floor(expiresAt / 1000);
  if (expiry !== null && expected !== null && expiry < expected) return;
  synced = id;
  renewedUntil = expiry ?? expected;
}

async function run(work: (owner: string) => Promise<void>) {
  if (busy || !account) return;
  const owner = account;
  busy = true;
  error = "";
  render();
  try {
    await work(owner);
    if (account === owner && (!billing?.keyedPurchases || !drafting)) await syncPaid(owner);
  } catch (reason) {
    if (account === owner) error = String(reason);
  } finally {
    busy = false;
    render();
  }
}

function load(poll = false) {
  return run(async owner => {
    for (let attempt = 0; attempt < (poll ? 7 : 1); attempt++) {
      const result = await invoke<Billing>("billing_status", { orderId: selectedId });
      if (owner !== account || !dialog.open) return;
      billing = result;
      order = result.order;
      if (order && (!billing.keyedPurchases || !drafting) && ["pending", "applying", "retry"].includes(order.status)) watchedOrderId = order.id;
      render();
      if (attempt === 6 || !order || !order.pendingSync && !["pending", "applying", "retry"].includes(order.status)) break;
      if (poll) await new Promise(resolve => window.setTimeout(resolve, 1500));
    }
  });
}

function checkout(action: { kind: "create"; planId: string; email: string; promoCode: string; purchaseKey?: string } | { kind: "resume"; orderId: string }) {
  return run(async owner => {
    const result = await invoke<Order>("billing_checkout", { action });
    if (owner !== account) return;
    order = result;
    if (billing?.keyedPurchases) {
      selectedId = result.id;
      drafting = false;
      draft = null;
      savePurchase();
    }
    watchedOrderId = result.id;
    createdHere = true;
    awaitingBrowser = result.canPay;
  });
}

function openBilling() {
  if (!account || dialog.open) return;
  billing = order = null;
  createdHere = awaitingBrowser = false;
  drafting = true;
  selectedId = null;
  email.value = promo.value = "";
  if (draft) {
    email.value = draft.email;
    promo.value = draft.promoCode;
  }
  dialog.showModal();
  void load().then(() => { if (draft && drafting && billing?.plans.some(item => item.id === draft?.planId)) plan.value = draft.planId; });
}

export function setBillingAccount(next: string | null) {
  if (next === account) return;
  account = next;
  selectedId = null;
  draft = null;
  try {
    const saved = next ? JSON.parse(sessionStorage.getItem("billing-selection:" + next) ?? "null") : null;
    draft = saved?.draft ?? null;
  } catch { /* Start without a saved selection. */ }
  drafting = true;
  billing = order = null;
  synced = null;
  renewedUntil = null;
  watchedOrderId = null;
  awaitingBrowser = false;
  if (dialog.open) dialog.close();
}

for (const button of document.querySelectorAll("[data-open-billing]")) button.addEventListener("click", openBilling);
form.addEventListener("submit", event => {
  event.preventDefault();
  if (busy || !canCreate()) return;
  const details = {planId: plan.value, email: email.value.trim().toLowerCase(), promoCode: promo.value.trim().toUpperCase()};
  void checkout({kind: "create", ...details, purchaseKey: billing?.keyedPurchases ? purchaseKey(details) : undefined});
});
resume.addEventListener("click", () => {
  if (order?.canPay && !fullyDiscounted(order)) void checkout({kind: "resume", orderId: order.id});
});
refresh.addEventListener("click", () => { awaitingBrowser = false; void load(); });
close.addEventListener("click", () => dialog.close());
dialog.addEventListener("cancel", event => { if (busy) event.preventDefault(); });
function checkDiscountedOrder() {
  if (!dialog.open || (billing?.keyedPurchases && drafting) || document.hidden || !order || !fullyDiscounted(order) || busy) return;
  if (["pending", "applying", "retry"].includes(order.status) ||
    (order.status === "paid" && synced !== order.id && !renewalExpired(order))) {
    void load();
  }
}

window.setInterval(checkDiscountedOrder, 5000);
window.addEventListener("focus", () => {
  if (dialog.open && awaitingBrowser && !busy) {
    awaitingBrowser = false;
    void load(true);
  } else {
    checkDiscountedOrder();
  }
});
document.addEventListener("language-changed", render);
