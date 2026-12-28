// Shows what the PC sent where the browser does not do that by itself, and opens what is tapped. It also keeps Luma's
// page, so that it opens while the PC is away. That page is the same for everybody: no chat and no name is in it.
const KEPT = "page", PATIENCE = 2500;
addEventListener("fetch", e => {
  if (e.request.mode !== "navigate" || new URL(e.request.url).pathname !== "/") return;
  // With Luma closed something else answers in its place, and that is no page to keep or to show.
  const fresh = fetch(e.request).then(async said => {
    if (!said.ok || !said.headers.get("Content-Type")?.startsWith("text/html")) return null;
    await (await caches.open(KEPT)).put("/", said.clone());
    return said;
  });
  e.waitUntil(fresh.catch(() => {}));
  e.respondWith((async () => {
    const kept = await caches.open(KEPT).then(all => all.match("/")).catch(() => null);
    if (!kept) return await fresh ?? Response.error();
    return await Promise.race([fresh.catch(() => null), new Promise(done => setTimeout(done, PATIENCE))]) ?? kept;
  })());
});
addEventListener("install", () => skipWaiting());
addEventListener("activate", e => e.waitUntil(clients.claim()));
addEventListener("push", e => {
  // An iPhone shows it by itself, and only woke this first in case it wants to say something else.
  if (e.notification) return;
  let said = null;
  try { said = e.data.json(); } catch {}
  const n = said?.notification ?? {}, waiting = Number(said?.app_badge) || 0;
  e.waitUntil(Promise.allSettled([
    registration.showNotification(n.title || "Luma", { body: n.body || "There is something new.", tag: n.tag || "luma", renotify: true, icon: "/icon-512.png", data: { to: n.navigate } }),
    waiting ? navigator.setAppBadge?.(waiting) : navigator.clearAppBadge?.(),
  ]));
});
addEventListener("notificationclick", e => {
  e.notification.close();
  let to = new URL(location.origin);
  try { const said = new URL(e.notification.data?.to); if (said.origin === location.origin) to = said; } catch {}
  e.waitUntil((async () => {
    const page = (await clients.matchAll({ type: "window", includeUncontrolled: true }))[0];
    if (!page) return clients.openWindow(to.href);
    page.postMessage({ open: to.searchParams.get("open") });
    await page.focus().catch(() => {});
  })());
});
