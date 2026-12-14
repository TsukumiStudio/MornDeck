// 画面の部品だけを手元に置く。/api はいつもネットワークへ (返事や状態を古いまま見せない)
const CACHE = "morndeck-shell-v2";
// 画面が置いたトークンと言語 (localStorage は Service Worker から読めない)
const AUTH = "morndeck-auth";
const SHELL = ["./", "app.js", "app.css", "icon.svg", "manifest.webmanifest"];

self.addEventListener("install", (e) => {
  e.waitUntil(caches.open(CACHE).then((c) => c.addAll(SHELL)));
  self.skipWaiting();
});

self.addEventListener("activate", (e) => {
  e.waitUntil(
    caches.keys().then((keys) => Promise.all(keys.filter((k) => k !== CACHE && k !== AUTH).map((k) => caches.delete(k))))
  );
  self.clients.claim();
});

self.addEventListener("fetch", (e) => {
  const url = new URL(e.request.url);
  if (e.request.method !== "GET" || url.origin !== location.origin || url.pathname.includes("/api/")) return;
  // 新しい版があればそれを使い、つながらないときだけ手元の分
  e.respondWith(
    fetch(e.request)
      .then((r) => {
        const copy = r.clone();
        caches.open(CACHE).then((c) => c.put(e.request, copy));
        return r;
      })
      .catch(() => caches.match(e.request, { ignoreSearch: true }))
  );
});

// push は本文が無い。通知の中身は /api/push/notices から読む
async function readAuth(key) {
  const r = await (await caches.open(AUTH)).match(key);
  return r ? r.text() : null;
}

const LABEL = {
  en: { done: "Replied", choices: "Needs your answer", fallback: "New activity in MornDeckApp" },
  ja: { done: "返事が来ました", choices: "回答が必要です", fallback: "MornDeckApp に動きがありました" },
};

async function showNotices() {
  const lang = (await readAuth("lang")) === "ja" ? "ja" : "en";
  const token = await readAuth("token");
  const since = Number((await readAuth("since")) || 0);
  let notices = [];
  if (token) {
    try {
      const r = await fetch(`api/push/notices?since=${since}`, { headers: { Authorization: `Bearer ${token}` } });
      notices = (await r.json()).notices || [];
    } catch {}
  }
  // iOS と Chrome は、push ごとに通知を出さないと受け取りを止めることがある
  if (!notices.length) return self.registration.showNotification("MornDeckApp", { body: LABEL[lang].fallback, tag: "morndeck" });
  await (await caches.open(AUTH)).put("since", new Response(String(notices[notices.length - 1].time)));
  // タブごとに最後の 1 件 (同じタブの古い通知は置き換える)
  const last = new Map();
  for (const n of notices) last.set(n.tab, n);
  await Promise.all(
    [...last.values()].map((n) =>
      self.registration.showNotification(n.name || "MornDeckApp", {
        body: n.text ? `${LABEL[lang][n.kind]}: ${n.text}` : LABEL[lang][n.kind],
        tag: `tab-${n.tab}`,
        icon: "icon.svg",
        data: { tab: n.tab },
      })
    )
  );
}

self.addEventListener("push", (e) => e.waitUntil(showNotices()));

self.addEventListener("notificationclick", (e) => {
  e.notification.close();
  const url = new URL(e.notification.data?.tab ? `./?tab=${encodeURIComponent(e.notification.data.tab)}` : "./", self.registration.scope).href;
  e.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true }).then((list) => {
      for (const c of list) {
        if ("focus" in c) {
          c.navigate(url).catch(() => {});
          return c.focus();
        }
      }
      return self.clients.openWindow(url);
    })
  );
});
