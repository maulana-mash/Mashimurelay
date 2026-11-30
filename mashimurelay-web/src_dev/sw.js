// Mashimurelay Offline Service Worker
const CACHE_NAME = 'mashimurelay-cache-v364-pwa-offline';
const ASSETS_TO_CACHE = [
  './',
  './index.html',
  './manifest.json',
  './components.json',
  './css/style.css',
  './js/components_data.js',
  './js/examples_data.js',
  './js/modules_data.js',
  './js/router.js',
  './js/engine.js',
  './js/sounds_data.js',
  './js/sound_manager.js',
  './js/canvas.js',
  './js/tauri_bridge.js',
  './js/projects.js',
  './js/instruction_video.js',
  './js/encyclopedia_data.js',
  './js/qrcode.js',
  './js/loading_screen.js',
  './assets/js/jspdf.umd.min.js',
  './assets/js/jspdf.plugin.autotable.min.js',
  './js/pdf_report_generator.js',
  './js/review_tabs.js',
  './js/app.js',
  './assets/logo_mashimurelay.png',
  './assets/icons/icon.png',
  './assets/icons/icon432.png',
  './assets/icons/icon_1024.png'
];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches.open(CACHE_NAME).then((cache) => {
      return cache.addAll(ASSETS_TO_CACHE);
    })
  );
  self.skipWaiting();
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches.keys().then((keys) => {
      return Promise.all(
        keys.filter((key) => key !== CACHE_NAME).map((key) => caches.delete(key))
      );
    })
  );
  self.clients.claim();
});

// Network-First with Cache Fallback (guarantees local edits are loaded immediately)
self.addEventListener('fetch', (event) => {
  if (event.request.method !== 'GET' || !event.request.url.startsWith('http')) return;

  // Hard-block raw media file requests (prevents IDM or browser download extensions from triggering)
  const url = event.request.url.toLowerCase();
  if (url.endsWith('.mp3') || url.endsWith('.wav') || url.endsWith('.ogg')) {
    event.respondWith(new Response(null, { status: 204, statusText: 'No Content' }));
    return;
  }

  event.respondWith(
    fetch(event.request)
      .then((networkResponse) => {
        if (networkResponse && networkResponse.status === 200) {
          const responseToCache = networkResponse.clone();
          caches.open(CACHE_NAME).then((cache) => {
            cache.put(event.request, responseToCache);
          });
        }
        return networkResponse;
      })
      .catch(() => {
        return caches.match(event.request, { ignoreSearch: true }).then((cachedResponse) => {
          if (cachedResponse) return cachedResponse;
          if (event.request.mode === 'navigate') {
            return caches.match('./index.html', { ignoreSearch: true });
          }
          return new Response('', { status: 503, statusText: 'Offline' });
        });
      })
  );
});
