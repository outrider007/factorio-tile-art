// Lets the page work without the internet. The page itself is always asked for first, so a new version shows
// at once; its other files have a hash in the name or never change, so the saved copy is enough.
const CACHE = 'tile-art-page';
const FONTS = [400, 600].flatMap(w => ['latin', 'latin-ext'].map(r => `fonts/titillium-${w}-${r}.woff2`));

// Saves the page with everything it links to and forgets the files of the last version.
async function keep(page) {
  const cache = await caches.open(CACHE);
  const linked = [...(await page.clone().text()).matchAll(/(?:href|src)="(\.?\/?[^":#]+)"/g)].map(m => m[1]);
  const wanted = new Set([...linked, ...FONTS].map(f => new URL(f, registration.scope).href));
  for (const { url } of await cache.keys()) if (wanted.has(url)) wanted.delete(url); else if (url !== registration.scope) await cache.delete(url);
  await Promise.all([...wanted].map(url => cache.add(url).catch(() => {})));
  await cache.put(registration.scope, page);
}

oninstall = e => e.waitUntil(fetch('./', { cache: 'no-cache' }).then(keep).then(() => skipWaiting()));
onactivate = e => e.waitUntil(clients.claim());
onfetch = e => {
  if (e.request.method !== 'GET' || !e.request.url.startsWith(registration.scope)) return;
  if (e.request.mode !== 'navigate') {
    e.respondWith(caches.open(CACHE).then(c => c.match(e.request.url)).then(saved => saved ?? fetch(e.request)));
    return;
  }
  const page = fetch(e.request);
  e.waitUntil(page.then(r => r.ok && keep(r.clone())).catch(() => {}));
  e.respondWith(page.catch(async () => (await (await caches.open(CACHE)).match(registration.scope)) ?? Response.error()));
};
