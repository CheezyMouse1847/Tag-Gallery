// Tag Gallery Web UI (ES module, no build step; CSP-safe: no inline scripts).
'use strict';

/* ============================== helpers ============================== */

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];
const esc = (s) =>
  String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const icon = (id, cls = 'icon') => `<svg class="${cls}" aria-hidden="true"><use href="#${id}"></use></svg>`;
const fmtBytes = (n) => {
  if (n == null || !Number.isFinite(n)) return '—';
  if (n < 1024) return `${n} B`;
  const u = ['KB', 'MB', 'GB'];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  return `${v >= 100 ? Math.round(v) : v.toFixed(1)} ${u[i]}`;
};
function loadSeenIds() {
  try { return new Set(JSON.parse(localStorage.getItem('tg_seen') || '[]').filter((x) => typeof x === 'string')); }
  catch { return new Set(); }
}
const fmtDuration = (ms) => {
  if (ms == null || !Number.isFinite(ms) || ms <= 0) return null;
  const s = Math.round(ms / 1000);
  const m = Math.floor(s / 60);
  return m > 0 ? `${m}:${String(s % 60).padStart(2, '0')}` : `${s}s`;
};
const fmtDate = (iso) => {
  if (!iso) return null;
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? String(iso) : d.toLocaleDateString('pl-PL', { day: 'numeric', month: 'long', year: 'numeric' });
};
const dateKey = (iso) => {
  if (!iso) return '';
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? '' : d.toISOString().slice(0, 10);
};

/* ============================== state ================================ */

const DEFAULT_FILTERS = () => ({
  media: 'all',
  ratings: ['safe', 'questionable', 'explicit'],
  sort: 'relevance',
  minWidth: 0, minHeight: 0, maxWidth: 0, maxHeight: 0,
  minDuration: 0, maxDuration: 0, minScore: 0,
  sources: [],
  smart: true,
  hideDupes: false,
  ai: 'all',
  createdAfter: '', createdBefore: '',
});

const state = {
  route: 'search',
  query: '',
  browseAll: false,
  page: 1,
  limit: 40,
  posts: [],
  hasMore: false,
  filters: DEFAULT_FILTERS(),
  sourcesInfo: [],
  favorites: new Map(),
  favoritesList: [],
  library: [],
  jobs: [],
  token: localStorage.getItem('tg_token') || '',
  ageGate: true,
  authRequired: false,
  selecting: false,
  selected: new Set(),
  lb: { items: [], index: 0, kind: 'post' },
  blobCache: new Map(),
  jobsTimer: null,
  seenJobs: new Map(),
  suggestAbort: null,
  suggestItems: [],
  suggestIndex: -1,
  tokenBusy: false,
  density: localStorage.getItem('tg_density') || 'md',
  copyFmt: localStorage.getItem('tg_copyfmt') || 'url',
  showHiddenLib: localStorage.getItem('tg_lib_show_hidden') === '1',
  exp: (() => { try { return { crt: false, museum: false, horror: false, boss: false, fakebuild: false, idle: false, achievements: true, arousalTest: true, arousalJoke: true, ...JSON.parse(localStorage.getItem('tg_exp') || '{}') }; } catch { return { achievements: true, arousalTest: true, arousalJoke: true }; } })(),
  hrBpm: 72,
  // Wersja webowa (GitHub Pages / APK / plik): bez serwera Rust — prawdziwe
  // źródła pobierane prosto z przeglądarki (directSearchResponse/directResponse).
  direct: location.hostname.endsWith('github.io') || location.protocol === 'file:' || new URLSearchParams(location.search).has('demo') || new URLSearchParams(location.search).has('web'),
  directDb: loadDirectDb(),
  cheat: (() => { try { return sessionStorage.getItem('tg_cheat') === '1'; } catch { return false; } })(),
  soberMode: false,
  soberPrevIncognito: null,
  viewMode: localStorage.getItem('tg_view') || 'grid',
  seenIds: loadSeenIds(),
  hideDupesNoteShown: false,
  incognito: localStorage.getItem('tg_incognito') === '1',
  ratingsBackup: null,
  proxyOn: localStorage.getItem('tg_proxy') !== '0',
  lbSlideshow: null,
  favoritesView: null,
  libraryView: null,
  libQuery: '',
  libSort: 'newest',
  favQuery: '',
  palIndex: 0,
};
let resolveTimer = null;
let resolveAbort = null;
let libSearchTimer = null;

const MEDIA_LABELS = { all: 'Wszystkie', image: 'Obrazy', gif: 'GIF', video: 'Wideo', animated: 'Animowane' };
const SORT_LABELS = { relevance: 'Trafność', newest: 'Najnowsze', score: 'Najwyższa ocena', random: 'Losowo' };
const RATING_LABELS = { safe: 'Bezpieczne', questionable: 'Dyskusyjne', explicit: 'Explicit' };
const AI_LABELS = { all: 'Wszystkie', noai: 'Bez AI', onlyai: 'Tylko AI' };
// Zgodne z allowlistą tagów AI po stronie serwera (src/model.rs: AI_GENERATED_TAGS).
const AI_GENERATED_TAGS = new Set(['ai_generated', 'ai_generated_art', 'ai_generated_artwork', 'ai_generated_image', 'ai_generated_content', 'ai_art', 'ai_created', 'generated_by_ai', 'midjourney', 'stable_diffusion', 'stablediffusion', 'novelai', 'novel_ai', 'dalle', 'dalle_2', 'dalle_3']);

/* ============================ API layer ============================== */

function authHeaders(extra = {}) {
  const h = { ...extra };
  if (state.token) h.Authorization = `Bearer ${state.token}`;
  return h;
}

const DIRECT_SOURCES = [
  ['rule34', 'Rule34', 'user_id', 'https://rule34.xxx'], ['gelbooru', 'Gelbooru', 'user_id', 'https://gelbooru.com'],
  ['e621', 'e621', 'login', 'https://e621.net'], ['danbooru', 'Danbooru', 'login', 'https://danbooru.donmai.us'],
  ['safebooru', 'Safebooru (SFW)', '', 'https://safebooru.org'], ['konachan', 'Konachan', '', 'https://konachan.com'],
  ['yandere', 'Yandere', '', 'https://yande.re'], ['pornhub', 'Pornhub', '', 'https://www.pornhub.com'],
].map(([id, label, auth_kind, homepage]) => ({
  id, label, enabled: true, configured: true, requires_auth: auth_kind === 'user_id',
  auth_kind, safe_only: id === 'safebooru', supports_video: id !== 'safebooru',
  homepage, notes: id === 'pornhub' ? 'W wersji webowej niedostępne — wymaga serwera PC.' : 'Przeglądarka łączy się bezpośrednio z API źródła.', user_id_hint: null, has_api_key: false,
}));

// --- Wersja webowa: prawdziwe źrodla prosto z przegladarki (API z CORS) ---
// W plikach jest tylko hash SHA-256 kodu; tekst kodu nigdzie nie wystepuje.
const CHEAT_HASH = 'd34fe435d5b99c71b650ca85975698b6a735bdb0ecccdd575636ec6ffe78595f';
async function sha256Hex(text) {
  try {
    if (crypto?.subtle) {
      const buf = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text));
      return [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, '0')).join('');
    }
  } catch {}
  return sha256Pure(text);
}
function sha256Pure(text) {
  const K = [0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2];
  let h = [0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19];
  const bytes = Array.from(new TextEncoder().encode(text));
  const bitLen = bytes.length * 8;
  bytes.push(0x80);
  while (bytes.length % 64 !== 56) bytes.push(0);
  for (let i = 7; i >= 0; i--) bytes.push((bitLen / Math.pow(2, i * 8)) & 0xff);
  const rr = (v, a) => (v >>> a) | (v << (32 - a));
  const w = new Array(64);
  for (let chunk = 0; chunk < bytes.length; chunk += 64) {
    for (let i = 0; i < 16; i++) {
      const j = chunk + i * 4;
      w[i] = (bytes[j] << 24) | (bytes[j + 1] << 16) | (bytes[j + 2] << 8) | bytes[j + 3];
    }
    for (let i = 16; i < 64; i++) {
      const s0 = rr(w[i - 15], 7) ^ rr(w[i - 15], 18) ^ (w[i - 15] >>> 3);
      const s1 = rr(w[i - 2], 17) ^ rr(w[i - 2], 19) ^ (w[i - 2] >>> 10);
      w[i] = (w[i - 16] + s0 + w[i - 7] + s1) | 0;
    }
    let [a,b,c,d,e,f,g,hh] = h;
    for (let i = 0; i < 64; i++) {
      const S1 = rr(e, 6) ^ rr(e, 11) ^ rr(e, 25);
      const ch = (e & f) ^ (~e & g);
      const t1 = (hh + S1 + ch + K[i] + w[i]) | 0;
      const S0 = rr(a, 2) ^ rr(a, 13) ^ rr(a, 22);
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const t2 = (S0 + maj) | 0;
      hh = g; g = f; f = e; e = (d + t1) | 0; d = c; c = b; b = a; a = (t1 + t2) | 0;
    }
    h = [(h[0]+a)|0,(h[1]+b)|0,(h[2]+c)|0,(h[3]+d)|0,(h[4]+e)|0,(h[5]+f)|0,(h[6]+g)|0,(h[7]+hh)|0];
  }
  return h.map((x) => (x >>> 0).toString(16).padStart(8, '0')).join('');
}
function enableCheat() {
  state.cheat = true;
  try { sessionStorage.setItem('tg_cheat', '1'); } catch {}
  document.title = 'Tag Gallery';
  toast('Pełna wersja webowa jest już aktywna — prawdziwe źródła działają od razu w przeglądarce.', 'success');
}
const DIRECT_MINI_DICT = [
  ['czerwone włosy', 'red_hair'], ['niebieskie włosy', 'blue_hair'], ['czarne włosy', 'black_hair'],
  ['białe włosy', 'white_hair'], ['różowe włosy', 'pink_hair'], ['długie włosy', 'long_hair'],
  ['krótkie włosy', 'short_hair'], ['dziewczyna', '1girl'], ['chłopak', '1boy'],
  ['zachód słońca', 'sunset'], ['wysoka rozdzielczość', 'highres'], ['kot', 'cat'],
  ['jinx', 'jinx_(league_of_legends)'], ['dildem w dupie', 'dildo anal'], ['dildo w dupie', 'dildo anal'],
  ['oblana spermą', 'cum covered_in_cum'], ['zalana spermą', 'cum covered_in_cum'],
  ['spermą', 'cum'], ['sperma', 'cum'], ['dupie', 'anal'], ['analnie', 'anal'],
];
function foldDiacritics(str) { return str.normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/ł/g, 'l').replace(/Ł/g, 'L').replace(/đ/g, 'd').replace(/Đ/g, 'D').replace(/ø/g, 'o').replace(/Ø/g, 'O'); }
function resolveDirectTags(q) {
  if (!q) return { tags: [], notes: [] };
  if (!resolveDirectTags._fold) {
    const mini = {};
    for (const [pl, en] of DIRECT_MINI_DICT) mini[pl] = en;
    const fold = {};
    for (const [k, v] of Object.entries({ ...mini, ...(window.TG_DICT || {}) })) {
      const fk = foldDiacritics(k.toLowerCase()).trim().replace(/\s+/g, ' ');
      if (fk && !(fk in fold)) fold[fk] = v;
    }
    resolveDirectTags._fold = fold;
  }
  const fold = resolveDirectTags._fold;
  const stop = new Set(window.TG_STOPWORDS || ['z', 'ze', 'w', 'na', 'i', 'do', 'od', 'po', 'za', 'przy', 'nad', 'pod', 'przed', 'oraz', 'lub', 'albo', 'the', 'a', 'an', 'in', 'on', 'at', 'of', 'with', 'by', 'and', 'or', 'is', 'are']);
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  const out = [];
  const notes = [];
  const pushHit = (hit, negated) => {
    for (const part of hit.split(/[\s+]+/).filter(Boolean)) out.push(negated ? `-${part}` : part);
  };
  let i = 0;
  while (i < words.length) {
    const w = words[i];
    const negated = w.startsWith('-') && w.length > 1;
    const first = negated ? w.slice(1) : w;
    let hit = null, hitLen = 0;
    const maxLen = Math.min(6, words.length - i);
    for (let len = maxLen; len >= 1; len--) {
      const toks = [first, ...words.slice(i + 1, i + len)];
      const phrase = toks.map(foldDiacritics).join(' ');
      if (fold[phrase]) { hit = fold[phrase]; hitLen = len; break; }
    }
    if (hit) { pushHit(hit, negated); i += hitLen; continue; }
    if (stop.has(foldDiacritics(first))) { i++; continue; }
    if (/[ąćęłńóśźż]/i.test(first)) {
      notes.push(`Nie rozpoznano słowa „${first}” — pominięto. Spróbuj wpisać angielski tag.`);
      i++;
      continue;
    }
    out.push(negated ? `-${first}` : first);
    i++;
  }
  return { tags: out, notes };
}
const splitTagStr = (v) => (typeof v === 'string' && v.trim() ? v.trim().split(/\s+/).map((name) => ({ name, kind: 'general' })) : []);
async function directSearchResponse(path) {
  const u = new URL(path, location.origin);
  const q = u.searchParams.get('q') || '';
  const page = Math.max(1, parseInt(u.searchParams.get('page') || '1', 10) || 1);
  const limit = Math.min(100, Math.max(1, parseInt(u.searchParams.get('limit') || '40', 10) || 40));
  const ratings = (u.searchParams.get('rating') || '').split(',').filter(Boolean);
  const ai = u.searchParams.get('ai') || 'all';
  const media = u.searchParams.get('media') || 'all';
  const smart = u.searchParams.get('smart') !== '0';
  const resolvedDirect = smart ? resolveDirectTags(q) : { tags: q.split(/\s+/).filter(Boolean), notes: [] };
  const tagsList = resolvedDirect.tags;
  const dstr = tagsList.join(' ');
  const per = Math.min(60, limit);
  const wanted = (u.searchParams.get('sources') || '').split(',').map((x) => x.trim()).filter(Boolean);
  const enc = encodeURIComponent(dstr);
  const extOf = (url) => ((url || '').split('?')[0].split('.').pop() || '').toLowerCase();
  const mediaOf = (url) => /\.(webm|mp4|mov)($|\?)/i.test(url || '') ? 'video' : 'image';
  const ratingOf = (r) => ({ g: 'safe', s: 'safe', q: 'questionable', e: 'explicit' })[r] || 'safe';
  const fetchJson = async (url) => { const r = await fetch(url, { credentials: 'omit' }); if (!r.ok) throw new Error('HTTP ' + r.status); return r.json(); };
  const createdOf = (post) => {
    if (post.created && typeof post.created === 'number') return new Date(post.created * 1000).toISOString();
    if (typeof post.created_at === 'number') return new Date(post.created_at * 1000).toISOString();
    if (post.created_at && typeof post.created_at === 'object' && post.created_at.s) return new Date(post.created_at.s * 1000).toISOString();
    return post.created_at || null;
  };
  const mapD = (post) => ({
    uid: 'danbooru:' + post.id, source: 'danbooru', source_label: 'Danbooru', id: String(post.id),
    post_url: 'https://danbooru.donmai.us/posts/' + post.id,
    file_url: post.file_url || post.large_file_url || '', preview_url: post.preview_url || post.file_url || '', sample_url: post.large_file_url || post.file_url || null,
    media_type: mediaOf(post.file_url), file_ext: (post.file_ext || extOf(post.file_url)).toLowerCase(),
    width: post.image_width || 0, height: post.image_height || 0, duration_ms: null,
    file_size: post.file_size ? Number(post.file_size) : null,
    rating: ratingOf(post.rating), score: post.score ?? null, favorites_count: null,
    created_at: createdOf(post), source_url: post.source || null, md5: post.md5 || null,
    tags: [...splitTagStr(post.tag_string_general), ...splitTagStr(post.tag_string_character), ...splitTagStr(post.tag_string_copyright), ...splitTagStr(post.tag_string_artist)],
  });
  const mapE = (post) => {
    const tagsOut = [];
    for (const [kind, arr] of Object.entries(post.tags || {})) for (const t of arr || []) tagsOut.push({ name: t, kind });
    return {
      uid: 'e621:' + post.id, source: 'e621', source_label: 'e621', id: String(post.id),
      post_url: 'https://e621.net/posts/' + post.id,
      file_url: post.file?.url || '', preview_url: post.preview?.url || post.file?.url || '', sample_url: post.sample?.url || null,
      media_type: mediaOf(post.file?.url), file_ext: (post.file?.ext || extOf(post.file?.url)).toLowerCase(),
      width: post.file?.width || 0, height: post.file?.height || 0, duration_ms: null,
      file_size: post.file?.size ? Number(post.file.size) : null,
      rating: ratingOf(post.rating), score: post.score?.total ?? null, favorites_count: null,
      created_at: createdOf(post), source_url: null, md5: post.file?.md5 || null, tags: tagsOut,
    };
  };
  const mapGel = (source, label, domain) => (post) => ({
    uid: `${source}:${post.id}`, source, source_label: label, id: String(post.id),
    post_url: `https://${domain}/index.php?page=post&s=view&id=${post.id}`,
    file_url: post.file_url || '', preview_url: post.preview_url || post.sample_url || post.file_url || '', sample_url: post.sample_url || null,
    media_type: mediaOf(post.file_url), file_ext: (post.file_ext || extOf(post.file_url)).toLowerCase(),
    width: Number(post.width || 0), height: Number(post.height || 0), duration_ms: null,
    file_size: post.file_size ? Number(post.file_size) : null,
    rating: ratingOf(post.rating), score: post.score != null ? Number(post.score) : null, favorites_count: null,
    created_at: createdOf(post), source_url: post.source || null, md5: post.md5 || post.hash || null,
    tags: splitTagStr(post.tags),
  });
  const mapMoe = (source, label, domain) => (post) => ({
    uid: `${source}:${post.id}`, source, source_label: label, id: String(post.id),
    post_url: `https://${domain}/post/show/${post.id}`,
    file_url: post.file_url || '', preview_url: post.preview_url || post.sample_url || post.file_url || '', sample_url: post.sample_url || null,
    media_type: mediaOf(post.file_url), file_ext: (post.file_ext || extOf(post.file_url)).toLowerCase(),
    width: Number(post.width || 0), height: Number(post.height || 0), duration_ms: null,
    file_size: post.file_size ? Number(post.file_size) : null,
    rating: ratingOf(post.rating), score: post.score != null ? Number(post.score) : null, favorites_count: null,
    created_at: createdOf(post), source_url: post.source || null, md5: post.md5 || null,
    tags: splitTagStr(post.tags),
  });
  const gelUrl = (host) => `https://${host}/index.php?page=dapi&s=post&q=index&json=1&limit=${per}&pid=${page - 1}&tags=${enc}`;
  const providers = [
    { id: 'danbooru', run: async () => { const v = await fetchJson(`https://danbooru.donmai.us/posts.json?tags=${enc}&limit=${per}&page=${page}`); return Array.isArray(v) ? v.map(mapD) : []; } },
    { id: 'e621', run: async () => { const v = await fetchJson(`https://e621.net/posts.json?tags=${enc}&limit=${per}&page=${page}`); return Array.isArray(v?.posts) ? v.posts.map(mapE) : []; } },
    { id: 'gelbooru', run: async () => { const v = await fetchJson(gelUrl('gelbooru.com')); const arr = Array.isArray(v) ? v : (v?.post || []); return arr.filter((x) => x && x.file_url).map(mapGel('gelbooru', 'Gelbooru', 'gelbooru.com')); } },
    { id: 'rule34', run: async () => { const v = await fetchJson(gelUrl('api.rule34.xxx')); const arr = Array.isArray(v) ? v : (v?.post || []); return arr.filter((x) => x && x.file_url).map(mapGel('rule34', 'Rule34', 'rule34.xxx')); } },
    { id: 'safebooru', run: async () => { const v = await fetchJson(gelUrl('safebooru.org')); const arr = Array.isArray(v) ? v : (v?.post || []); return arr.filter((x) => x && x.file_url).map(mapGel('safebooru', 'Safebooru', 'safebooru.org')); } },
    { id: 'konachan', run: async () => { const v = await fetchJson(`https://konachan.com/post.json?tags=${enc}&limit=${per}&page=${page}`); return Array.isArray(v) ? v.map(mapMoe('konachan', 'Konachan', 'konachan.com')) : []; } },
    { id: 'yandere', run: async () => { const v = await fetchJson(`https://yande.re/post.json?tags=${enc}&limit=${per}&page=${page}`); return Array.isArray(v) ? v.map(mapMoe('yandere', 'Yandere', 'yande.re')) : []; } },
  ];
  const active = providers.filter((pr) => !wanted.length || wanted.includes(pr.id));
  const errors = [], counts = {}, bySource = [];
  if (!wanted.length || wanted.includes('pornhub')) {
    errors.push({ source: 'pornhub', kind: 'upstream', message: 'Pornhub w wersji webowej jest niedostępny (brak publicznego API w przeglądarce) — działa tylko przez serwer PC.' });
  }
  const results = await Promise.allSettled(active.map((pr) => pr.run()));
  results.forEach((res, idx) => {
    const pr = active[idx];
    if (res.status === 'fulfilled') { bySource.push(res.value); counts[pr.id] = res.value.length; }
    else { bySource.push([]); errors.push({ source: pr.id, kind: 'upstream', message: String(res.reason?.message || res.reason) }); }
  });
  const merged = [];
  const maxLen = bySource.reduce((m, a) => Math.max(m, a.length), 0);
  for (let i = 0; i < maxLen; i++) for (const arr of bySource) if (arr[i]) merged.push(arr[i]);
  const numParam = (name) => parseFloat(u.searchParams.get(name) || '0') || 0;
  const minW = numParam('min_width'), minH = numParam('min_height'), minScore = numParam('min_score');
  const ca = u.searchParams.get('created_after') ? Date.parse(u.searchParams.get('created_after')) : NaN;
  const cb = u.searchParams.get('created_before') ? Date.parse(u.searchParams.get('created_before')) : NaN;
  let items = merged.filter((post) => {
    if (ratings.length && !ratings.includes(post.rating)) return false;
    const isAi = post.tags.some((t) => AI_GENERATED_TAGS.has(t.name));
    if (ai === 'noai' && isAi) return false;
    if (ai === 'onlyai' && !isAi) return false;
    if (media === 'video' && post.media_type !== 'video') return false;
    if (media === 'image' && post.media_type === 'video') return false;
    if (minW && post.width < minW) return false;
    if (minH && post.height < minH) return false;
    if (minScore && (post.score ?? 0) < minScore) return false;
    const ct = post.created_at ? Date.parse(post.created_at) : NaN;
    if (Number.isFinite(ca) && Number.isFinite(ct) && ct < ca) return false;
    if (Number.isFinite(cb) && Number.isFinite(ct) && ct > cb) return false;
    return true;
  });
  const sort = u.searchParams.get('sort') || 'relevance';
  if (sort === 'score') items.sort((a, b) => (b.score || 0) - (a.score || 0));
  else if (sort === 'newest') items.sort((a, b) => (Date.parse(b.created_at || 0) || 0) - (Date.parse(a.created_at || 0) || 0));
  else if (sort === 'random') { for (let i = items.length - 1; i > 0; i--) { const j = Math.floor(Math.random() * (i + 1)); [items[i], items[j]] = [items[j], items[i]]; } }
  items = items.slice(0, 240);
  return new Response(JSON.stringify({
    query: {
      raw: q, tags: tagsList.filter((t) => !t.startsWith('-')), exclude_tags: tagsList.filter((t) => t.startsWith('-')).map((t) => t.slice(1)),
      per_source: {}, notes: [...resolvedDirect.notes, ...(state.incognito ? ['Wersja webowa + incognito: tylko bezpieczne.'] : [])], chunks: [],
    },
    items, errors, page, limit, has_more: bySource.some((a) => a.length >= per), took_ms: 0, counts,
  }), { headers: { 'Content-Type': 'application/json' } });
}
async function directSuggestResponse(path) {
  const q = new URL(path, location.origin).searchParams.get('q') || '';
  try {
    const r = await fetch(`https://danbooru.donmai.us/tags.json?search[name_matches]=${encodeURIComponent(q)}*&search[order]=count&limit=10`);
    const data = r.ok ? await r.json() : [];
    return new Response(JSON.stringify({ suggestions: (Array.isArray(data) ? data : []).map((t) => ({ name: t.name, post_count: t.post_count ?? null, kind: 'general', source: 'danbooru' })) }), { headers: { 'Content-Type': 'application/json' } });
  } catch {
    return new Response(JSON.stringify({ suggestions: [] }), { headers: { 'Content-Type': 'application/json' } });
  }
}

function loadDirectDb() {
  try {
    const d = JSON.parse(localStorage.getItem('tg_web_db') || '{}');
    return { favorites: Array.isArray(d.favorites) ? d.favorites : [], jobs: Array.isArray(d.jobs) ? d.jobs : [], seq: Number(d.seq || 0) };
  } catch { return { favorites: [], jobs: [], seq: 0 }; }
}
function saveDirectDb() {
  try { localStorage.setItem('tg_web_db', JSON.stringify({ favorites: state.directDb.favorites, jobs: state.directDb.jobs.slice(-100), seq: state.directDb.seq })); } catch {}
}
async function directDownloadResponse(path, options = {}) {
  const json = (obj, status = 200) => new Response(JSON.stringify(obj), { status, headers: { 'Content-Type': 'application/json' } });
  const body = (() => { try { return options.body ? JSON.parse(options.body) : {}; } catch { return {}; } })();
  const posts = path.endsWith('batch') ? (body.items || []) : [body];
  const jobs = [];
  for (const post of posts) {
    const job = { id: `web-${++state.directDb.seq}`, uid: post?.uid, status: 'done', progress: 1, downloaded_bytes: 0, total_bytes: post?.file_size || null, error: null };
    try {
      const url = post?.file_url || post?.preview_url;
      if (!url) throw new Error('brak adresu pliku');
      const r = await fetch(url, { credentials: 'omit' });
      if (!r.ok) throw new Error('HTTP ' + r.status);
      const blob = await r.blob();
      const a = document.createElement('a');
      const href = URL.createObjectURL(blob);
      a.href = href;
      const ext = (post.file_ext || (url.split('?')[0].split('.').pop() || 'bin')).toLowerCase();
      a.download = `${post.source || 'tag-gallery'}-${post.id || 'post'}.${ext}`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(href), 4000);
      job.downloaded_bytes = blob.size;
    } catch (e) {
      job.status = 'failed';
      job.error = String(e?.message || e);
      try { window.open(post?.file_url || post?.post_url, '_blank'); } catch {}
    }
    jobs.push(job);
    state.directDb.jobs.push(job);
  }
  saveDirectDb();
  return json(path.endsWith('batch') ? { jobs } : { job: jobs[0] }, 202);
}
function directResponse(path, options = {}) {
  const json = (obj, status = 200) => new Response(JSON.stringify(obj), { status, headers: { 'Content-Type': 'application/json' } });
  const pathname = path.split('?')[0];
  const body = (() => { try { return options.body ? JSON.parse(options.body) : {}; } catch { return {}; } })();
  if (pathname.startsWith('/api/files/')) return new Response('web', { status: 404 });
  if (pathname === '/api/health') return json({ status: 'ok', version: '1.0.0-web', name: 'Tag Gallery (wersja webowa)', auth_required: false, age_gate: true, downloads_dir: '(folder Pobrane przeglądarki)', sources_configured: DIRECT_SOURCES.map((x) => x.id) });
  if (pathname === '/api/sources') return json({ sources: DIRECT_SOURCES });
  if (pathname === '/api/settings') return json({ sources: DIRECT_SOURCES, downloads_dir: '(przeglądarka — folder Pobrane)', max_file_mb: 500, default_limit: 40, version: '1.0.0-web', auth_required: false });
  if (pathname === '/api/stats') return json({ favorites: state.directDb.favorites.length, library_items: 0, library_bytes: 0, jobs_done: state.directDb.jobs.filter((j) => j.status === 'done').length, jobs_failed: 0, jobs_canceled: 0, blocklist_size: 0 });
  if (pathname === '/api/search') return json({ query: { raw: '', tags: [], exclude_tags: [], notes: [], chunks: [] }, items: [], errors: [], page: 1, limit: 40, has_more: false, took_ms: 0, counts: {} });
  if (pathname === '/api/tags/suggest') return json({ suggestions: [] });
  if (pathname === '/api/tags/resolve') { const rq = body.q || ''; const rr = resolveDirectTags(rq); return json({ query: { raw: rq, tags: rr.tags, exclude_tags: rr.tags.filter((t) => t.startsWith('-')).map((t) => t.slice(1)), resolved: rr.tags.join(' '), notes: rr.notes, chunks: [] } }); }
  if (pathname === '/api/favorites') {
    if (options.method === 'PUT') { state.directDb.favorites = [body, ...state.directDb.favorites.filter((x) => x.uid !== body.uid)]; saveDirectDb(); return json({ ok: true }); }
    return json({ items: state.directDb.favorites });
  }
  if (pathname.startsWith('/api/favorites/')) {
    const uid = decodeURIComponent(pathname.slice('/api/favorites/'.length));
    state.directDb.favorites = state.directDb.favorites.filter((x) => x.uid !== uid);
    saveDirectDb();
    return json({ ok: true });
  }
  if (pathname === '/api/library') return json({ items: [], total_bytes: 0 });
  if (pathname.startsWith('/api/library/')) return json({ ok: true });
  if (pathname === '/api/jobs') return json({ jobs: state.directDb.jobs });
  if (pathname.endsWith('/cancel')) return json({ ok: true });
  if (pathname === '/api/download' || pathname === '/api/download/batch') {
    const mk = (post) => ({ id: `web-${++state.directDb.seq}`, uid: post.uid, status: 'done', progress: 1, downloaded_bytes: 0, total_bytes: null, error: null });
    const jobs = pathname.endsWith('batch') ? (body.items || []).map(mk) : [mk(body)];
    state.directDb.jobs.push(...jobs); saveDirectDb();
    return json(pathname.endsWith('batch') ? { jobs } : { job: jobs[0] }, 202);
  }
  return json({ items: [], jobs: [], sources: DIRECT_SOURCES, suggestions: [] });
}

async function apiFetch(path, options = {}) {
  if (state.direct) {
    if (path.startsWith('/api/search')) return directSearchResponse(path);
    if (path.startsWith('/api/tags/suggest')) return directSuggestResponse(path);
    if (path === '/api/download' || path === '/api/download/batch') return directDownloadResponse(path, options);
    return directResponse(path, options);
  }
  const res = await fetch(path, { ...options, headers: authHeaders(options.headers || {}) });
  if (res.status === 401) showTokenModal('Sesja wymaga tokenu — podaj go ponownie.');
  return res;
}

async function apiJson(path, options = {}) {
  const res = await apiFetch(path, options);
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
  return data;
}

async function blobUrl(filename, thumb = false) {
  const key = thumb ? `${filename}#thumb` : filename;
  if (state.blobCache.has(key)) return state.blobCache.get(key);
  const res = await apiFetch(`/api/files/${encodeURIComponent(filename)}${thumb ? '?thumb=1' : ''}`);
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  const url = URL.createObjectURL(await res.blob());
  state.blobCache.set(key, url);
  return url;
}

function mediaUrl(url) {
  if (state.direct) return url || '';
  if (!url || typeof url !== 'string') return url || '';
  if (!state.proxyOn) return url;
  if (!/^https?:\/\//i.test(url)) return url;
  const proxy = `/api/proxy/media?url=${encodeURIComponent(url)}`;
  // <img>/<video> nie wysylaja Authorization — proxy przyjmuje token w query.
  return state.token ? `${proxy}&token=${encodeURIComponent(state.token)}` : proxy;
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    toast('Skopiowano do schowka.', 'success');
  } catch {
    const ta = document.createElement('textarea');
    ta.value = text;
    document.body.appendChild(ta);
    ta.select();
    try { document.execCommand('copy'); toast('Skopiowano do schowka.', 'success'); }
    catch { toast('Nie udało się skopiować (brak uprawnień).', 'error'); }
    ta.remove();
  }
}

const COPY_FMTS = [['url', 'URL'], ['md', 'Markdown'], ['html', 'HTML'], ['bbcode', 'BBCode']];
function formatCopyLink(url, item) {
  const label = (item && (item.uid || item.filename)) || url;
  switch (state.copyFmt) {
    case 'md': return `[${label}](${url})`;
    case 'html': return `<a href="${String(url).replace(/"/g, '&quot;')}">${esc(label)}</a>`;
    case 'bbcode': return `[url]${url}[/url]`;
    default: return url;
  }
}

// ===== Funkcje eksperymentalne ("chore") — przełączniki w Ustawieniach =====
const EXP_DEFS = [
  ['crt', 'Tryb CRT / VHS', 'Skanowanie i ciepły filtr jak na starym magnetowidzie.'],
  ['museum', 'Tryb muzeum', 'Każdy post w złotej ramie z cieniem obrazu w galerii.'],
  ['horror', 'Tryb horror', 'Subtelny mrok i jeden podejrzany kafelek po 100 wynikach.'],
  ['boss', 'Boss-key (Ctrl+Shift+B)', 'Natychmiastowy ekran arkusza kalkulacyjnego jednym skrótem.'],
  ['fakebuild', 'Kamuflaż cargo build', 'Tytuł okna udaje „cargo build --release” na czas streama.'],
  ['idle', 'Idle-dim', 'Po 15 s bezczynności rozmywa treści 18+ do pierwszego ruchu myszą.'],
  ['pseudo3d', 'Pseudo-3D w podglądzie (AI1)', 'Ruch myszą przesuwa warstwy obrazu w lightboxie.'],
  ['sonify', 'Sonifikacja sesji (MUZ1)', 'Każdy otwarty post gra krótki ton: tagi = wysokość, ocena = głośność.'],
  ['boss2', 'Ktoś idzie! (ABS6)', 'Ctrl+Shift+K: miniatury zamieniają się w wykresy słupkowe, tytuł jak arkusz budżetu.'],
  ['gestures', 'Gesty na podglądzie (STER3)', 'Na obrazku lightboxa: kółko = ulubione, Z = ukryj, strzałka w prawo = następny.'],
  ['asmr', 'ASMR-kurator (MUZ2)', 'Syntezator szeptem czyta tagi otwartego posta.'],
  ['led', 'Lampa LED wg oceny (MUZ5)', 'Wysyła kolor do WLED (adres w Ustawieniach) przy otwarciu posta.'],
  ['gamepad', 'Gamepad + DualSense PS5 (STER7/TEL2)', 'DualSense (USB-C/BT, Chrome): ✕ ulubione, ○ zamknij, □ losuj, △/touchpad info, L1/R1 i L2/R2 nawigacja, lewy stick przewija/karty, prawy stick seek wideo; adaptacyjne triggery + rumble. Zwykły pad: strzałki/A/B. Sekwencja ↑↑↓↓ odkrywa ukryte pliki. Przycisk WebHID w Ustawieniach włącza natywne triggery tam, gdzie Gamepad API ich nie wspiera (Chrome/Edge).'],
  ['spacescan', 'Skanowanie Spacją (STER4)', 'W podglądzie co 1,2 s podświetla akcje; Spacja wykonuje podświetloną.'],
  ['whistle', 'Gwizd do mikrofonu (STER6)', 'Wysokość gwizdu 300–1000 Hz przewija stronę; wymaga mikrofonu (Iriun działa jako kamera, nie mikrofon).'],
  ['midi', 'Mikser MIDI (TEL6)', 'Pady MIDI losują tagi do wyszukania (Web MIDI, Chrome/Edge).'],
  ['shake', 'Potrząśnij telefonem (TEL4)', 'Wstrząśnięcie telefonem z otwartą wersją web losuje nowe wyniki.'],
  ['qr', 'Skan QR z kamery (TEL7)', 'Paleta komend: skanuje kod QR/matriks (kamera Iriuna) i traktuje tekst jako zapytanie.'],
  ['videohaptics', 'Wibracje z wideo (rytm + wokalizacje)', 'Analiza audio odtwarzanego filmu (WebAudio, lokalnie): rytm uderzeń i tony wokalne 80–400 Hz zamieniane na wibracje telefonu/gamepada. iPhone Safari nie obsługuje Vibration API — tam zadziała tylko gamepad.'],
  ['hrpulse', 'Smartwatch i puls (ELEKTRONIKA)', 'Slideshow zwalnia przy spokojnym pulsie, przyspiesza przy pobudzonym. Puls z suwaka poniżej albo POST /api/settings/hr (np. skrót iOS z Apple Watch).'],
  ['arousalTest', 'Tryb testowy telefonu (domyślnie wł.)', 'TEST/parodia: przy bezruchu i spokojnym pulsie pokazuje wybrane zdjęcia, przy skoku pulsu usuwa je z widoku. Kamera analizuje tylko ruch obrazu na urządzeniu — nic nie nagrywa ani nie wysyła; to NIE jest detektor ciała.'],
  ['arousalJoke', 'Tryb testowy: żartobliwa symulacja (domyślnie wł.)', 'PARODIA: statusy trybu testowego mówią „mały/duży” jak żart — to dalej tylko bezruch + puls, kamera NIC nie mierzy.'], // arousalJoke default true // arousalTest default true (ponizej)
  ['achievements', 'Odznaki (achievements)', 'Lokalne odznaki za wyszukiwania, pobrania i ulubione.'],
];
const ACHIEVEMENTS = [
  ['first-search', 'Pierwsze wyszukiwanie', (x) => x.searches >= 1],
  ['search-10', '10 wyszukiwań', (x) => x.searches >= 10],
  ['search-100', '100 wyszukiwań', (x) => x.searches >= 100],
  ['first-download', 'Pierwsze pobranie', (x) => x.downloads >= 1],
  ['downloads-10', '10 pobrań', (x) => x.downloads >= 10],
  ['first-fav', 'Pierwsze ulubione', (x) => x.favorites >= 1],
  ['favs-10', '10 ulubionych', (x) => x.favorites >= 10],
  ['night-owl', 'Nocny marek (szukanie 0–5)', (x) => !!x.night],
];
function loadStats() { try { return { searches: 0, downloads: 0, favorites: 0, night: false, ...JSON.parse(localStorage.getItem('tg_stats') || '{}') }; } catch { return { searches: 0, downloads: 0, favorites: 0, night: false }; } }
function unlockedAchievements() { try { return JSON.parse(localStorage.getItem('tg_achv') || '[]'); } catch { return []; } }
function bumpStat(kind, n = 1) {
  const stats = loadStats();
  stats[kind] = (stats[kind] || 0) + n;
  if (kind === 'searches' && new Date().getHours() < 5) stats.night = true;
  try { localStorage.setItem('tg_stats', JSON.stringify(stats)); } catch {}
  const unlocked = new Set(unlockedAchievements());
  for (const [id, label, cond] of ACHIEVEMENTS) {
    if (!unlocked.has(id) && cond(stats)) {
      unlocked.add(id);
      try { localStorage.setItem('tg_achv', JSON.stringify([...unlocked])); } catch {}
      if (state.exp.achievements) toast(`Odznaka odblokowana: ${label}`, 'success');
    }
  }
}
function applyExp() {
  document.body.classList.toggle('exp-boss2', !!state.exp.boss2);
  document.body.classList.toggle('exp-crt', !!state.exp.crt);
  document.body.classList.toggle('exp-museum', !!state.exp.museum);
  document.body.classList.toggle('exp-horror', !!state.exp.horror);
  if (!state.exp.idle) document.body.classList.remove('exp-idle');
  if (!state.exp.boss) { const b = $('#boss-overlay'); if (b) b.hidden = true; }
  document.title = state.exp.boss2 ? 'Budżet_2026_final_v3.xlsx' : state.exp.fakebuild ? 'tag-gallery — cargo build --release' : 'Tag Gallery';
}
const BINGO_POOL = ['1girl', 'red_hair', 'blue_eyes', 'landscape', 'sunset', 'cat', 'dog', 'maid', 'school_uniform', 'swimsuit', 'hat', 'glasses', 'long_hair', 'twintails', 'ponytail', 'blonde', 'black_hair', 'sitting', 'standing', 'smile', 'blush', 'holding', 'weapon', 'wings', 'horns', 'animal_ears', 'maid', 'bunny', 'night', 'rain', 'snow', 'ocean', 'forest', 'mountain', 'city'];
function openBingo() {
  const layer = $('#bingo-layer');
  const grid = $('#bingo-grid');
  if (!layer || !grid) return;
  const pool = [...new Set(BINGO_POOL)].sort(() => Math.random() - 0.5).slice(0, 24);
  const cells = [...pool.slice(0, 12), '★ WOLNE ★', ...pool.slice(12)];
  const marked = new Set([12]);
  const paint = () => {
    grid.innerHTML = cells.map((c, i) => `<button type="button" class="bingo-cell${marked.has(i) ? ' marked' : ''}" data-bingo="${i}">${esc(c)}</button>`).join('');
    $$('[data-bingo]', grid).forEach((b) => b.addEventListener('click', () => {
      const i = Number(b.dataset.bingo);
      if (i === 12) return;
      marked.has(i) ? marked.delete(i) : marked.add(i);
      paint();
      const line = (idxs) => idxs.every((i) => marked.has(i));
      const lines = [];
      for (let r = 0; r < 5; r++) lines.push([0, 1, 2, 3, 4].map((c) => r * 5 + c));
      for (let c = 0; c < 5; c++) lines.push([0, 1, 2, 3, 4].map((r) => r * 5 + c));
      lines.push([0, 6, 12, 18, 24], [4, 8, 12, 16, 20]);
      const won = lines.some(line);
      const wins = Number(localStorage.getItem('tg_bingo_wins') || '0') + (won ? 1 : 0);
      if (won) { try { localStorage.setItem('tg_bingo_wins', String(wins)); } catch {} }
      const st = $('#bingo-status');
      if (st) st.textContent = won ? `BINGO! Wygrane karty: ${wins}` : `${marked.size - 1}/24 odhaczonych`;
      if (won) toast('Bingo! Pełna linia.', 'success');
    }));
  };
  paint();
  const st = $('#bingo-status');
  if (st) st.textContent = `Wygrane karty: ${localStorage.getItem('tg_bingo_wins') || '0'}`;
  layer.hidden = false;
}

const SOBER_FAVICON = 'data:image/svg+xml,' + encodeURIComponent("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 64 64'><rect width='64' height='64' rx='14' fill='#111318'/><text x='32' y='45' font-size='36' font-family='Arial, sans-serif' font-weight='700' fill='#ffffff' text-anchor='middle'>S</text><rect x='13' y='11' width='10' height='10' fill='#ff5a5a'/><rect x='41' y='11' width='10' height='10' fill='#5aa0ff'/></svg>");
const ORIG_FAVICON_HREF = document.querySelector('link[rel="icon"]')?.getAttribute('href') || '';
function setFavicon(href) { const l = document.querySelector('link[rel="icon"]'); if (l && href) l.setAttribute('href', href); }

// Tryb Sober: tapniecie samego Ctrl przelacza kamuflaz (incognito + wyglad
// Sobera + minimalizacja okna na PC). Ponowne tapniecie Ctrl wraca do normy.
function setSober(on) {
  if (on === state.soberMode) return;
  state.soberMode = on;
  document.body.classList.toggle('sober-mode', on);
  const bn = document.querySelector('.brand-name');
  const bs = document.querySelector('.brand-sub');
  const ov = $('#sober-overlay');
  if (on) {
    state.soberPrevIncognito = state.incognito;
    if (bn) bn.textContent = 'Sober';
    if (bs) bs.textContent = 'Roblox Player';
    document.title = 'Sober';
    setFavicon(SOBER_FAVICON);
    if (ov) ov.hidden = false;
    if (!state.incognito) applyIncognito(true, false);
    apiJson('/api/window/sober', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ on: true }) }).catch(() => {});
    apiJson('/api/window/minimize', { method: 'POST' }).catch(() => {});
  } else {
    if (bn) bn.textContent = 'Tag Gallery';
    if (bs) bs.textContent = 'Galeria wielu źródeł';
    document.title = state.exp.fakebuild ? 'tag-gallery — cargo build --release' : 'Tag Gallery';
    setFavicon(ORIG_FAVICON_HREF);
    if (ov) ov.hidden = true;
    if (state.soberPrevIncognito === false) applyIncognito(false, true);
    state.soberPrevIncognito = null;
    apiJson('/api/window/sober', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ on: false }) }).catch(() => {});
    apiJson('/api/window/restore', { method: 'POST' }).catch(() => {});
  }
}

let arousal = { stream: null, timer: null, canvas: null, lastFrame: null, shown: [], active: false, devicePhotos: [], removed: new Set() };
async function arousalPickPhotos() {
  const dev = arousal.devicePhotos.filter((u) => !arousal.removed.has('dev:' + u));
  if (dev.length) {
    return [...dev].sort(() => Math.random() - 0.5).slice(0, 12).map((u) => ({ uid: 'dev:' + u, preview_url: u, file_url: u }));
  }
  const lib = (state.library || []).filter((i) => !i.hidden && !arousal.removed.has('lib:' + i.uid));
  if (lib.length) {
    const top = [...lib].sort((a, b) => String(b.downloaded_at || '').localeCompare(String(a.downloaded_at || ''))).slice(0, 12);
    const out = [];
    for (const it of top) {
      try { const url = await blobUrl(it.filename); out.push({ uid: 'lib:' + it.uid, preview_url: url, file_url: url }); } catch {}
    }
    if (out.length) return out;
  }
  return arousalPick().filter((post) => !arousal.removed.has(post.uid));
}
function arousalPick() {
  const scored = [...state.posts]
    .filter((post) => !arousal.shown.includes(post))
    .map((post) => ({ post, s: (post.rating === 'explicit' ? 2 : 0) + (state.favorites.has(post.uid) ? 3 : 0) + Math.min(2, (post.score || 0) / 5000) }))
    .sort((a, b) => b.s - a.s);
  return scored.slice(0, 12).map((x) => x.post);
}
async function startArousalTest() {
  if (arousal.active) return;
  if (!state.exp.arousalTest) { toast('Tryb testowy jest wyłączony w Ustawieniach.', 'info'); return; }
  const layer = $('#arousal-layer');
  const status = (t) => { const el = $('#arousal-status'); if (el) el.textContent = t; };
  if (layer) layer.hidden = false;
  arousal.active = true;
  const video = $('#arousal-video');
  try {
    arousal.stream = await navigator.mediaDevices.getUserMedia({ video: true });
    if (video) { video.srcObject = arousal.stream; await video.play(); }
    status('Kamera działa: tryb TESTOWY (tylko ruch obrazu, bez nagrywania).');
  } catch {
    status('Brak kamery — tryb samego pulsu (HR).');
  }
  const canvas = document.createElement('canvas');
  canvas.width = 64; canvas.height = 48;
  arousal.canvas = canvas;
  arousal.lastFrame = null;
  let stillStreak = 0;
  const tick = async () => {
    if (!arousal.active) return;
    let bpm = state.hrBpm || 72;
    try { const hr = await apiJson('/api/settings/hr'); if (hr.bpm) bpm = hr.bpm; } catch {}
    let still = true;
    if (video && video.readyState >= 2 && arousal.stream) {
      try {
        const ctx = canvas.getContext('2d', { willReadFrequently: true });
        ctx.drawImage(video, 0, 0, 64, 48);
        const data = ctx.getImageData(0, 0, 64, 48).data;
        if (arousal.lastFrame) {
          let diff = 0;
          for (let i = 0; i < data.length; i += 16) diff += Math.abs(data[i] - arousal.lastFrame[i]);
          diff /= (data.length / 16);
          still = diff < 6;
        }
        arousal.lastFrame = Uint8ClampedArray.from(data);
      } catch {}
    }
    stillStreak = still ? stillStreak + 1 : 0;
    const grid = $('#arousal-grid');
    if (bpm > 110) {
      if (arousal.shown.length) {
        const n = arousal.shown.length;
        for (const post of arousal.shown) arousal.removed.add(post.uid);
        arousal.shown = [];
        if (grid) grid.innerHTML = '';
        status(state.exp.arousalJoke ? `Symulacja „duży” (${Math.round(bpm)} BPM) — wyłączam pokaz, usunięto ${n} zdjęć z widoku.` : `Puls ${Math.round(bpm)} BPM — usunięto ${n} zdjęć z widoku (nie z dysku).`);
        toast('Tryb testowy: zdjęcia usunięte z widoku.', 'info');
      } else {
        status(`Puls ${Math.round(bpm)} BPM — za wysoki, nic nie pokazuję.`);
      }
    } else if (stillStreak >= 2 && bpm < 85) {
      if (!arousal.shown.length) {
        arousal.shown = await arousalPickPhotos();
        if (grid) grid.innerHTML = arousal.shown.map((post) => `<img src="${esc(mediaUrl(post.preview_url || post.file_url || ''))}" alt="">`).join('');
      }
      status(state.exp.arousalJoke ? `Symulacja „mały” (${Math.round(bpm)} BPM, bezruch) — pokazuję zdjęcia z galerii urządzenia.` : `Spokojnie (${Math.round(bpm)} BPM, bezruch) — wybrane zdjęcia. Ruch = zostają, skok pulsu = znikają.`);
    } else {
      status(`Czekam: puls ${Math.round(bpm)} BPM, ${still ? 'bezruch' : 'ruch'}…`);
    }
  };
  tick();
  arousal.timer = setInterval(tick, 1200);
}
function stopArousalTest() {
  arousal.active = false;
  if (arousal.timer) { clearInterval(arousal.timer); arousal.timer = null; }
  try { arousal.stream?.getTracks().forEach((t) => t.stop()); } catch {}
  arousal.stream = null;
  arousal.shown = [];
  arousal.lastFrame = null;
  for (const u of arousal.devicePhotos) { try { URL.revokeObjectURL(u); } catch {} }
  arousal.devicePhotos = [];
  arousal.removed.clear();
  const l = $('#arousal-layer');
  if (l) l.hidden = true;
}

// Wykrywanie profilu urządzenia: PC / tablet / telefon / iPhone 13
// (390x844 pt @3x, portrait lub landscape). Tryb wybierany automatycznie
// z proporcji okna + DPR + pointer:coarse; CSS reaguje na body[data-device].
const DEVICE_LABELS = { pc: 'PC (desktop)', tablet: 'Tablet', phone: 'Telefon', 'phone-land': 'Telefon (poziomo)', iphone13: 'iPhone 13' };
function detectDevice() {
  const w = window.innerWidth, h = window.innerHeight, dpr = window.devicePixelRatio || 1;
  const coarse = window.matchMedia('(pointer: coarse)').matches;
  let profile = 'pc';
  const portrait13 = w >= 360 && w <= 430 && h >= 660;
  const landscape13 = w >= 760 && w <= 920 && h >= 330 && h <= 450;
  if (coarse && dpr >= 2.5 && (portrait13 || landscape13)) profile = 'iphone13';
  else if (w < 1024 && coarse) profile = h > w ? 'phone' : 'phone-land';
  else if (w < 1024) profile = 'tablet';
  document.body.dataset.device = profile;
  document.body.dataset.standalone = String(window.matchMedia('(display-mode: standalone)').matches || navigator.standalone === true);
  const el = $('#device-profile-info');
  if (el) el.textContent = `${DEVICE_LABELS[profile] || profile} · ${w}×${h} @${dpr}x · ${w >= h ? 'poziomo' : 'pionowo'}`;
  return profile;
}
let deviceResizeTimer = null;
function setupDeviceProfile() {
  detectDevice();
  window.addEventListener('resize', () => {
    clearTimeout(deviceResizeTimer);
    deviceResizeTimer = setTimeout(detectDevice, 120);
  });
  window.addEventListener('orientationchange', () => setTimeout(detectDevice, 250));
}

// Liquid Glass: refleks swiatla podaza za wskaznikiem po szklanych powierzchniach.
function setupLiquidGlass() {
  document.addEventListener('pointermove', (e) => {
    const el = e.target?.closest?.('.modal, .tabbar, .mobile-top, .sidebar');
    if (!el) return;
    const r = el.getBoundingClientRect();
    el.style.setProperty('--mx', `${e.clientX - r.left}px`);
    el.style.setProperty('--my', `${e.clientY - r.top}px`);
  }, { passive: true });
}

function setupExp() {
  applyExp();
  startGamepadPolling();
  setupShake();
  startHrPolling();
  // Awaryjnie: potrojne klikniecie logo tez przelacza tryb Sober.
  let brandClicks = 0, brandTimer = null;
  $$('.brand-mark').forEach((el) => el.addEventListener('click', () => {
    brandClicks++;
    clearTimeout(brandTimer);
    brandTimer = setTimeout(() => { brandClicks = 0; }, 900);
    if (brandClicks >= 3) { brandClicks = 0; setSober(!state.soberMode); }
  }));
  // Tapniecie samego Ctrl (bez innych klawiszy) przelacza tryb Sober.
  let ctrlDownAt = 0, ctrlAlone = true;
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Control') { if (!e.repeat) { ctrlDownAt = Date.now(); ctrlAlone = true; } }
    else if (ctrlDownAt) ctrlAlone = false;
  });
  document.addEventListener('keyup', (e) => {
    if (e.key === 'Control' && ctrlDownAt && ctrlAlone && Date.now() - ctrlDownAt < 1500) {
      setSober(!state.soberMode);
    }
    ctrlDownAt = 0;
  });
  $$('[data-bingo-close]').forEach((b) => b.addEventListener('click', () => { const l = $('#bingo-layer'); if (l) l.hidden = true; }));
  ['#qr-close', '#qr-close-btn'].forEach((sel) => $(sel)?.addEventListener('click', () => { const l = $('#qr-layer'); if (l) l.hidden = true; }));
  $$('[data-arousal-close]').forEach((b) => b.addEventListener('click', () => stopArousalTest()));
  $('#arousal-device-btn')?.addEventListener('click', () => $('#arousal-device-input')?.click());
  $('#arousal-device-input')?.addEventListener('change', (e) => {
    const files = [...(e.target.files || [])].filter((f) => f.type.startsWith('image/'));
    for (const u of arousal.devicePhotos) { try { URL.revokeObjectURL(u); } catch {} }
    arousal.devicePhotos = files.map((f) => URL.createObjectURL(f));
    arousal.removed.clear();
    arousal.shown = [];
    const grid = $('#arousal-grid');
    if (grid) grid.innerHTML = '';
    const st = $('#arousal-status');
    if (st) st.textContent = files.length ? `Wczytano ${files.length} zdjęć z urządzenia — pokażą się przy bezruchu i spokojnym pulsie.` : 'Nie wybrano zdjęć z urządzenia.';
    e.target.value = '';
  });
  document.addEventListener('keydown', (e) => {
    if (state.exp.boss && e.ctrlKey && e.shiftKey && e.code === 'KeyB') {
      e.preventDefault();
      const b = $('#boss-overlay');
      if (b) b.hidden = !b.hidden;
    }
    if (e.key === 'Escape') { const b = $('#boss-overlay'); if (b && !b.hidden) b.hidden = true; }
    if (e.ctrlKey && e.shiftKey && e.code === 'KeyK') {
      e.preventDefault();
      state.exp.boss2 = !state.exp.boss2;
      try { localStorage.setItem('tg_exp', JSON.stringify(state.exp)); } catch {}
      applyExp();
      toast(state.exp.boss2 ? 'Tryb „ktoś idzie” włączony.' : 'Tryb „ktoś idzie” wyłączony.', 'info');
    }
    if (e.key === 'Escape') { const bl = $('#bingo-layer'); if (bl) bl.hidden = true; }
    if (state.exp.spacescan && e.code === 'Space' && !$('#lightbox')?.hidden && !/INPUT|TEXTAREA|SELECT/.test(document.activeElement?.tagName || '')) {
      const el = $('.scan-focus');
      if (el) { e.preventDefault(); el.click(); }
    }
  });
  let last = Date.now();
  const wake = () => { last = Date.now(); document.body.classList.remove('exp-idle'); };
  ['mousemove', 'keydown', 'touchstart', 'click'].forEach((ev) => document.addEventListener(ev, wake, { passive: true }));
  setInterval(() => {
    if (state.exp.idle && Date.now() - last > 15000) document.body.classList.add('exp-idle');
  }, 1500);
  // AUTO6 (PC): co godzinę ustaw losowy plik z biblioteki jako tapetę pulpitu.
  setInterval(async () => {
    if (!state.wallpaperOn) return;
    try {
      const lib = await apiJson('/api/library');
      const items = (lib.items || []).filter((i) => i.bytes > 0);
      if (!items.length) return;
      const pick = items[Math.floor(Math.random() * items.length)];
      await apiJson('/api/settings/wallpaper', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ filename: pick.filename }) });
    } catch {}
  }, 3600000);
}

function hrRotationMs() {
  if (!state.exp.hrpulse) return 3000;
  const bpm = state.hrBpm || 72;
  return bpm < 70 ? 4000 : bpm <= 110 ? 2000 : 700;
}
let hrPollTimer = null;
function startHrPolling() {
  if (hrPollTimer) return;
  hrPollTimer = setInterval(async () => {
    if (!state.exp.hrpulse) return;
    try {
      const st = await apiJson('/api/settings/hr');
      if (st && st.source === 'device' && st.bpm) {
        state.hrBpm = st.bpm;
        const slider = $('#hr-slider');
        if (slider) { slider.value = String(Math.round(st.bpm)); syncRangeFill(slider); }
        const lab = $('#hr-bpm-label');
        if (lab) lab.textContent = String(Math.round(st.bpm));
      }
    } catch {}
  }, 5000);
}

let sonifyCtx = null;
let gamepadTimer = null, gamepadPrev = [], comboSeq = [];
let whistleStream = null, whistleTimer = null;
let scanTimer = null, scanIdx = 0, shakeLast = 0;
const SCAN_SELECTORS = ['#lb-next', '#lb-fav', '#lb-download', '#lb-close'];

function asmrRead(post) {
  if (!state.exp.asmr || !post || !('speechSynthesis' in window)) return;
  try {
    speechSynthesis.cancel();
    const names = (post.tags || []).slice(0, 8).map((t) => t.name);
    if (!names.length) return;
    const u = new SpeechSynthesisUtterance(names.join(', '));
    u.rate = 0.65; u.pitch = 0.5; u.volume = 0.5;
    speechSynthesis.speak(u);
  } catch {}
}

function ledForPost(post) {
  if (!state.exp.led || !post) return;
  const color = post.rating === 'explicit' ? [255, 40, 80] : post.rating === 'questionable' ? [255, 170, 0] : [80, 200, 255];
  apiJson('/api/settings/led', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ color }) }).catch(() => {});
}

// DualSense (PS5): wykrywanie, wybor pada (DualSense ma pierwszenstwo), haptyka.
// Mapowanie standardowe Web Gamepad: 0 Cross,1 Circle,2 Square,3 Triangle,4 L1,5 R1,6 L2,7 R2,
// 8 Create/Back,9 Options/Start,10 L3,11 R3,12-15 Dpad U/D/L/R,16 PS/Home,17 Touchpad (DualSense).
// osie: 0/1 lewy stick XY, 2/3 prawy stick XY.
const DUALSENSE_RE = /dualsense|wireless controller|054c[- ][0-9a-f]{4}|sony computer/i;
let dsTriggerOk = null, dsTriggerResetTimer = null, lastPadId = '', padStatusTick = 0, lastStickAt = 0;

function isDualSense(gp) { return !!gp && DUALSENSE_RE.test(gp.id || ''); }
function pickGamepad() {
  let gps = [];
  try { gps = (navigator.getGamepads?.() || []).filter(Boolean); } catch {}
  return gps.find(isDualSense) || gps.find((g) => g.mapping === 'standard') || gps[0] || null;
}
function padLabel(gp) {
  if (!gp) return 'brak pada';
  const clean = (gp.id || 'pad').replace(/\s*\(Vendor:.*$/, '').trim().slice(0, 60);
  return isDualSense(gp) ? `DualSense: ${clean}` : `Pad: ${clean}`;
}
function padStatusText() {
  const gp = pickGamepad();
  const hidSuffix = !('hid' in navigator)
    ? ' WebHID niedostępny w tej przeglądarce (Chrome/Edge daje natywne triggery DualSense).'
    : dsHid.device
      ? ` WebHID połączony (${dsHid.transport === 'bt' ? 'Bluetooth' : 'USB'}) — triggery/haptyka/lightbar natywnie przez WebHID.`
      : ' WebHID dostępny: połącz przyciskiem obok, aby triggery adaptacyjne działały też tam, gdzie Gamepad API ich nie wspiera.';
  if (!gp) return 'Brak podłączonego pada. DualSense: USB-C albo Bluetooth (PS + Create), potem przyciśnij ✕ — przeglądarka musi zobaczyć przycisk, aby go wykryć.' + hidSuffix;
  return `${padLabel(gp)}${isDualSense(gp) ? ' — rumble i adaptacyjne triggery, o ile wspiera je przeglądarka (Chrome/Edge; w innych tylko rumble).' : '.'} Sterowanie działa po włączeniu przełącznika Gamepad powyżej.${hidSuffix}`;
}
function updatePadStatus(force) {
  const el = $('#pad-status');
  if (!el) return;
  const gp = pickGamepad();
  const id = gp ? `${gp.index}:${gp.id}` : '';
  if (force || id !== lastPadId) { lastPadId = id; el.textContent = padStatusText(); }
}
// --- DualSense przez WebHID (Chrome/Edge): natywne triggery adaptacyjne + haptyka + lightbar.
// Raport wyjsciowy wg hid-playstation (kernel) / pydualsense: USB 64 B id 0x02;
// BT 78 B id 0x31, bajt seq 0x02, CRC32 (seed Sony 0xEADA2D49) na bajtach 74-77.
const DS5_HASH_TABLE = new Uint32Array([
  0xd202ef8d, 0xa505df1b, 0x3c0c8ea1, 0x4b0bbe37, 0xd56f2b94, 0xa2681b02, 0x3b614ab8, 0x4c667a2e,
  0xdcd967bf, 0xabde5729, 0x32d70693, 0x45d03605, 0xdbb4a3a6, 0xacb39330, 0x35bac28a, 0x42bdf21c,
  0xcfb5ffe9, 0xb8b2cf7f, 0x21bb9ec5, 0x56bcae53, 0xc8d83bf0, 0xbfdf0b66, 0x26d65adc, 0x51d16a4a,
  0xc16e77db, 0xb669474d, 0x2f6016f7, 0x58672661, 0xc603b3c2, 0xb1048354, 0x280dd2ee, 0x5f0ae278,
  0xe96ccf45, 0x9e6bffd3, 0x0762ae69, 0x70659eff, 0xee010b5c, 0x99063bca, 0x000f6a70, 0x77085ae6,
  0xe7b74777, 0x90b077e1, 0x09b9265b, 0x7ebe16cd, 0xe0da836e, 0x97ddb3f8, 0x0ed4e242, 0x79d3d2d4,
  0xf4dbdf21, 0x83dcefb7, 0x1ad5be0d, 0x6dd28e9b, 0xf3b61b38, 0x84b12bae, 0x1db87a14, 0x6abf4a82,
  0xfa005713, 0x8d076785, 0x140e363f, 0x630906a9, 0xfd6d930a, 0x8a6aa39c, 0x1363f226, 0x6464c2b0,
  0xa4deae1d, 0xd3d99e8b, 0x4ad0cf31, 0x3dd7ffa7, 0xa3b36a04, 0xd4b45a92, 0x4dbd0b28, 0x3aba3bbe,
  0xaa05262f, 0xdd0216b9, 0x440b4703, 0x330c7795, 0xad68e236, 0xda6fd2a0, 0x4366831a, 0x3461b38c,
  0xb969be79, 0xce6e8eef, 0x5767df55, 0x2060efc3, 0xbe047a60, 0xc9034af6, 0x500a1b4c, 0x270d2bda,
  0xb7b2364b, 0xc0b506dd, 0x59bc5767, 0x2ebb67f1, 0xb0dff252, 0xc7d8c2c4, 0x5ed1937e, 0x29d6a3e8,
  0x9fb08ed5, 0xe8b7be43, 0x71beeff9, 0x06b9df6f, 0x98dd4acc, 0xefda7a5a, 0x76d32be0, 0x01d41b76,
  0x916b06e7, 0xe66c3671, 0x7f6567cb, 0x0862575d, 0x9606c2fe, 0xe101f268, 0x7808a3d2, 0x0f0f9344,
  0x82079eb1, 0xf500ae27, 0x6c09ff9d, 0x1b0ecf0b, 0x856a5aa8, 0xf26d6a3e, 0x6b643b84, 0x1c630b12,
  0x8cdc1683, 0xfbdb2615, 0x62d277af, 0x15d54739, 0x8bb1d29a, 0xfcb6e20c, 0x65bfb3b6, 0x12b88320,
  0x3fba6cad, 0x48bd5c3b, 0xd1b40d81, 0xa6b33d17, 0x38d7a8b4, 0x4fd09822, 0xd6d9c998, 0xa1def90e,
  0x3161e49f, 0x4666d409, 0xdf6f85b3, 0xa868b525, 0x360c2086, 0x410b1010, 0xd80241aa, 0xaf05713c,
  0x220d7cc9, 0x550a4c5f, 0xcc031de5, 0xbb042d73, 0x2560b8d0, 0x52678846, 0xcb6ed9fc, 0xbc69e96a,
  0x2cd6f4fb, 0x5bd1c46d, 0xc2d895d7, 0xb5dfa541, 0x2bbb30e2, 0x5cbc0074, 0xc5b551ce, 0xb2b26158,
  0x04d44c65, 0x73d37cf3, 0xeada2d49, 0x9ddd1ddf, 0x03b9887c, 0x74beb8ea, 0xedb7e950, 0x9ab0d9c6,
  0x0a0fc457, 0x7d08f4c1, 0xe401a57b, 0x930695ed, 0x0d62004e, 0x7a6530d8, 0xe36c6162, 0x946b51f4,
  0x19635c01, 0x6e646c97, 0xf76d3d2d, 0x806a0dbb, 0x1e0e9818, 0x6909a88e, 0xf000f934, 0x8707c9a2,
  0x17b8d433, 0x60bfe4a5, 0xf9b6b51f, 0x8eb18589, 0x10d5102a, 0x67d220bc, 0xfedb7106, 0x89dc4190,
  0x49662d3d, 0x3e611dab, 0xa7684c11, 0xd06f7c87, 0x4e0be924, 0x390cd9b2, 0xa0058808, 0xd702b89e,
  0x47bda50f, 0x30ba9599, 0xa9b3c423, 0xdeb4f4b5, 0x40d06116, 0x37d75180, 0xaede003a, 0xd9d930ac,
  0x54d13d59, 0x23d60dcf, 0xbadf5c75, 0xcdd86ce3, 0x53bcf940, 0x24bbc9d6, 0xbdb2986c, 0xcab5a8fa,
  0x5a0ab56b, 0x2d0d85fd, 0xb404d447, 0xc303e4d1, 0x5d677172, 0x2a6041e4, 0xb369105e, 0xc46e20c8,
  0x72080df5, 0x050f3d63, 0x9c066cd9, 0xeb015c4f, 0x7565c9ec, 0x0262f97a, 0x9b6ba8c0, 0xec6c9856,
  0x7cd385c7, 0x0bd4b551, 0x92dde4eb, 0xe5dad47d, 0x7bbe41de, 0x0cb97148, 0x95b020f2, 0xe2b71064,
  0x6fbf1d91, 0x18b82d07, 0x81b17cbd, 0xf6b64c2b, 0x68d2d988, 0x1fd5e91e, 0x86dcb8a4, 0xf1db8832,
  0x616495a3, 0x1663a535, 0x8f6af48f, 0xf86dc419, 0x660951ba, 0x110e612c, 0x88073096, 0xff000000,
]);
function ds5Crc(buf) {
  let result = 0xeada2d49 >>> 0;
  for (const b of buf) { const idx = ((result & 0xff) ^ b) & 0xff; result = (DS5_HASH_TABLE[idx] ^ (result >>> 8)) >>> 0; }
  return result >>> 0;
}
let dsHid = { device: null, transport: 'usb', state: { lm: 0, rm: 0, lt: 0, rt: 0, lightbar: null }, resetTimer: null };
let vhBeatSide = false;
function dsHidBuildReport() {
  const bt = dsHid.transport === 'bt';
  const r = new Uint8Array(bt ? 78 : 64);
  const cs = bt ? 2 : 1; // indeks flag0 w raporcie (sekcja common)
  const o = (n) => cs + n;
  r[0] = bt ? 0x31 : 0x02;
  if (bt) r[1] = 0x02;
  r[o(0)] = 0xff; // flag0: motory + triggery + audio (jak w pydualsense)
  r[o(1)] = 0x57; // flag1: mic LED/mute, lightbar, player LEDs, motor power
  r[o(2)] = dsHid.state.rm & 0xff; // motor prawy (slaby)
  r[o(3)] = dsHid.state.lm & 0xff; // motor lewy (mocny)
  const trig = (modeCommonIdx, strength) => {
    const v = Math.max(0, Math.min(1, strength || 0));
    r[o(modeCommonIdx)] = v > 0 ? 0x01 : 0x00; // Rigid: ciagly opor adaptacyjny
    r[o(modeCommonIdx + 2)] = Math.round(v * 255); // forces[1]: sila oporu
  };
  trig(10, dsHid.state.rt); // prawy trigger: tryb common10
  trig(21, dsHid.state.lt); // lewy trigger: tryb common21
  if (dsHid.state.lightbar) {
    r[o(38)] |= 0x02; // valid_flag2: lightbar setup
    r[o(44)] = dsHid.state.lightbar[0] & 0xff;
    r[o(45)] = dsHid.state.lightbar[1] & 0xff;
    r[o(46)] = dsHid.state.lightbar[2] & 0xff;
  }
  if (bt) {
    const crc = ds5Crc(r.subarray(0, 74));
    r[74] = crc & 0xff; r[75] = (crc >>> 8) & 0xff; r[76] = (crc >>> 16) & 0xff; r[77] = (crc >>> 24) & 0xff;
  }
  return r;
}
function dsHidSend() {
  const dev = dsHid.device;
  if (!dev) return false;
  const report = dsHidBuildReport();
  dev.sendReport(report[0], report.subarray(1)).catch(() => {
    // Zly transport (USB vs BT): przelacz raz i sprobuj ponownie.
    dsHid.transport = dsHid.transport === 'bt' ? 'usb' : 'bt';
    const retry = dsHidBuildReport();
    dev.sendReport(retry[0], retry.subarray(1)).catch(() => {}).finally(() => updatePadStatus(true));
  });
  return true;
}
function dsHidApply(patch, holdMs = 0) {
  if (!dsHid.device) return false;
  Object.assign(dsHid.state, patch);
  dsHidSend();
  if (holdMs > 0) {
    clearTimeout(dsHid.resetTimer);
    dsHid.resetTimer = setTimeout(() => {
      dsHid.state.lm = 0; dsHid.state.rm = 0; dsHid.state.lt = 0; dsHid.state.rt = 0;
      dsHidSend();
    }, holdMs);
  }
  return true;
}
function dsHidInput(e) {
  if (e.reportId === 0x31 && dsHid.transport !== 'bt') { dsHid.transport = 'bt'; updatePadStatus(true); }
}
function dsHidDisconnected() {
  dsHid.device = null;
  if (dsHid.resetTimer) { clearTimeout(dsHid.resetTimer); dsHid.resetTimer = null; }
  updatePadStatus(true);
  updatePadHidButton();
}
async function dsHidConnect() {
  if (!navigator.hid) { toast('WebHID jest niedostępny w tej przeglądarce — potrzebny jest Chrome/Edge (desktop).', 'error'); return false; }
  try {
    const devices = await navigator.hid.requestDevice({ filters: [{ vendorId: 0x054c, productId: 0x0ce6 }, { vendorId: 0x054c, productId: 0x0df2 }, { vendorId: 0x054c }] });
    const dev = devices?.[0];
    if (!dev) { toast('Nie wybrano DualSense.', 'info'); return false; }
    await dev.open();
    dsHid.device = dev;
    dev.addEventListener('inputreport', dsHidInput);
    dev.addEventListener('disconnect', dsHidDisconnected);
    dsHidApply({ lm: 0, rm: 0, lt: 0, rt: 0 }, 0);
    toast(`DualSense przez WebHID: ${dev.productName || 'podłączony'} — triggery adaptacyjne i haptyka działają natywnie.`, 'success');
    updatePadStatus(true);
    updatePadHidButton();
    return true;
  } catch (e) {
    if (e?.name !== 'NotFoundError') toast(`WebHID: ${e.message || e}`, 'error');
    return false;
  }
}
async function dsHidDisconnect() {
  if (!dsHid.device) return;
  const dev = dsHid.device;
  try { dsHidApply({ lm: 0, rm: 0, lt: 0, rt: 0 }, 0); } catch {}
  try { await dev.close(); } catch {}
  dsHidDisconnected();
}
function updatePadHidButton() {
  const b = $('#pad-hid');
  if (!b) return;
  const hasHid = 'hid' in navigator;
  b.disabled = !hasHid;
  b.textContent = dsHid.device ? 'Rozłącz DualSense (WebHID)' : 'Połącz DualSense (WebHID)';
  b.title = hasHid ? 'Bezpośrednie WebHID: adaptacyjne triggery, haptyka i lightbar — działa też tam, gdzie Gamepad API nie wspiera trigger-rumble.' : 'WebHID wymaga Chrome/Edge na desktopie.';
}
async function dsTriggerPulse(act, left, right, holdMs) {
  if (dsHid.device) return dsHidApply({ lt: left, rt: right }, holdMs);
  if (dsTriggerOk === false) return false;
  try {
    await act.playEffect('trigger-rumble', { leftTrigger: left, rightTrigger: right });
    dsTriggerOk = true;
    clearTimeout(dsTriggerResetTimer);
    if (holdMs > 0) dsTriggerResetTimer = setTimeout(() => {
      try { act.playEffect('trigger-rumble', { leftTrigger: 0, rightTrigger: 0 }).catch(() => {}); } catch {}
    }, holdMs);
    return true;
  } catch { dsTriggerOk = false; return false; }
}
function rumblePad({ duration = 200, strong = 0.6, weak = null, left = 0, right = 0, triggerMs = 0, noDual = false } = {}) {
  try {
    if (dsHid.device) {
      const lm = noDual ? 0 : Math.round(strong * 255);
      const rm = noDual ? 0 : Math.round((weak ?? strong * 0.6) * 255);
      return dsHidApply({ lm, rm, lt: left, rt: right }, triggerMs || duration);
    }
    const gp = pickGamepad();
    const act = gp?.vibrationActuator;
    if (!act?.playEffect) return false;
    if (isDualSense(gp) && (left > 0 || right > 0)) dsTriggerPulse(act, left, right, triggerMs);
    if (!noDual) act.playEffect('dual-rumble', { duration, strongMagnitude: strong, weakMagnitude: weak ?? strong * 0.6 }).catch(() => {});
    return true;
  } catch { return false; }
}
function gamepadHaptics(post) {
  if (!state.exp.gamepad || !post) return;
  const strong = post.rating === 'explicit';
  if (dsHid.device) dsHidApply({ lightbar: strong ? [255, 40, 60] : post.rating === 'questionable' ? [255, 170, 0] : [60, 180, 255] }, 0);
  rumblePad({
    duration: strong ? 420 : 180,
    strong: strong ? 0.9 : 0.35,
    weak: strong ? 0.6 : 0.15,
    left: strong ? 0.85 : 0.25,
    right: strong ? 0.85 : 0.25,
    triggerMs: strong ? 420 : 180,
  });
}

function stopSpacescan() {
  if (scanTimer) { clearInterval(scanTimer); scanTimer = null; }
  $$('.scan-focus').forEach((el) => el.classList.remove('scan-focus'));
}
function startSpacescan() {
  stopSpacescan();
  if (!state.exp.spacescan) return;
  scanTimer = setInterval(() => {
    const lb = $('#lightbox');
    if (!lb || lb.hidden) return;
    $$('.scan-focus').forEach((el) => el.classList.remove('scan-focus'));
    const el = $(SCAN_SELECTORS[scanIdx % SCAN_SELECTORS.length]);
    el?.classList.add('scan-focus');
    scanIdx++;
  }, 1200);
}

async function startWhistle() {
  stopWhistle();
  if (!state.exp.whistle) return;
  try {
    whistleStream = await navigator.mediaDevices.getUserMedia({ audio: true });
  } catch { toast('Brak dostępu do mikrofonu dla gwizdu.', 'error'); return; }
  const ctx = new (window.AudioContext || window.webkitAudioContext)();
  const src = ctx.createMediaStreamSource(whistleStream);
  const an = ctx.createAnalyser();
  an.fftSize = 2048;
  src.connect(an);
  const buf = new Float32Array(an.fftSize);
  const pitchOf = (data) => {
    let rms = 0;
    for (const v of data) rms += v * v;
    rms = Math.sqrt(rms / data.length);
    if (rms < 0.02) return 0;
    let corr = 0, lastPos = -1, best = -1, bestCorr = 0;
    for (let i = 0; i < data.length; i++) {
      corr = 0;
      const maxLag = Math.floor(data.length / 2);
      for (let j = 0; j < maxLag; j++) corr += Math.abs(data[j] - data[j + i]);
      corr = 1 - corr / maxLag;
      if (corr > bestCorr && i > 20) { bestCorr = corr; best = i; }
      if (i > 20 && corr > 0.9 && lastPos === -1) { /* fallthrough */ }
    }
    return bestCorr > 0.5 ? ctx.sampleRate / best : 0;
  };
  whistleTimer = setInterval(() => {
    an.getFloatTimeDomainData(buf);
    const f = pitchOf(buf);
    if (f >= 300 && f <= 1000) {
      const speed = ((f - 650) / 350) * 220;
      window.scrollBy({ top: speed / 10, behavior: 'auto' });
    }
  }, 120);
  toast('Nasłuchiwanie gwizdu włączone (300–1000 Hz steruje przewijaniem).', 'info');
}
function stopWhistle() {
  if (whistleTimer) { clearInterval(whistleTimer); whistleTimer = null; }
  whistleStream?.getTracks().forEach((t) => t.stop());
  whistleStream = null;
}

function startGamepadPolling() {
  if (gamepadTimer) return;
  const onPadChange = (e) => {
    updatePadStatus(true);
    const gp = e?.gamepad || pickGamepad();
    if (gp && state.exp.gamepad) toast(`${padLabel(gp)} podłączony.`, 'success');
  };
  window.addEventListener('gamepadconnected', onPadChange);
  window.addEventListener('gamepaddisconnected', onPadChange);
  gamepadTimer = setInterval(() => {
    padStatusTick++;
    if (padStatusTick % 8 === 0) updatePadStatus(false);
    if (!state.exp.gamepad) return;
    const gp = pickGamepad();
    if (!gp) return;
    const padKey = `${gp.index}:${gp.id}`;
    if (padKey !== lastPadId) { lastPadId = padKey; updatePadStatus(true); toast(`${padLabel(gp)} wykryty — sterowanie aktywne.`, 'success'); }
    const pressed = gp.buttons.map((b) => b.pressed);
    const edge = (i) => !!pressed[i] && !gamepadPrev[i];
    // combo ↑ ↑ ↓ ↓ (dpad 12,12,13,13) -> odkryj ukryte pliki
    for (const [btn, sym] of [[12, 'u'], [13, 'd']]) {
      if (edge(btn)) {
        comboSeq.push(sym);
        comboSeq = comboSeq.slice(-4);
        if (comboSeq.join('') === 'uudd') {
          state.showHiddenLib = true;
          try { localStorage.setItem('tg_lib_show_hidden', '1'); } catch {}
          toast('Sekwencja ↑↑↓↓: ukryte pliki odkryte.', 'success');
          if (state.route === 'library') renderLibraryGrid();
          comboSeq = [];
        }
      }
    }
    const lbOpen = () => { const lb = $('#lightbox'); return lb && !lb.hidden; };
    const randomJump = () => {
      if (!state.posts.length) return;
      const i = Math.floor(Math.random() * state.posts.length);
      state.lb = { ...(state.lb || {}), index: i };
      renderLightboxItem();
    };
    const step = (dir) => {
      if (lbOpen()) {
        stepLightbox(dir);
        if (isDualSense(gp)) rumblePad({ noDual: true, left: dir < 0 ? 0.5 : 0, right: dir > 0 ? 0.5 : 0, triggerMs: 70 });
      } else window.scrollBy({ top: dir * 320, behavior: 'smooth' });
    };
    const toggleInfo = () => { if (lbOpen()) $('#lb-info-btn')?.click(); };
    if (lbOpen()) {
      if (edge(15) || edge(5) || edge(7)) step(1);          // Dpad→ / R1 / R2
      if (edge(14) || edge(4) || edge(6)) step(-1);         // Dpad← / L1 / L2
      if (edge(0)) { const p = currentLbItem(); if (p) toggleFavorite(p); } // ✕
      if (edge(1)) closeLightbox();                          // ○
      if (edge(2) || edge(8)) randomJump();                  // □ / Create
      if (edge(3) || edge(9) || edge(10) || edge(17)) toggleInfo(); // △ / Options / L3 / touchpad
      if (edge(11)) $('#lb-slideshow')?.click();             // R3: pokaz slajdów
      if (edge(16)) closeLightbox();                         // PS
    } else {
      if (edge(15) || edge(5) || edge(7) || edge(13)) window.scrollBy({ top: 320, behavior: 'smooth' });
      if (edge(14) || edge(4) || edge(6) || edge(12)) window.scrollBy({ top: -320, behavior: 'smooth' });
      if (edge(0)) $('#search-input')?.focus();              // ✕: pole wyszukiwania
      if (edge(9)) window.location.hash = '#/settings';      // Options
      if (edge(3)) window.location.hash = '#/library';       // △
      if (edge(16)) window.scrollTo({ top: 0, behavior: 'smooth' }); // PS
    }
    // Sticki: lewy = nawigacja/przewijanie, prawy = seek wideo (podgląd) lub drobne przewijanie
    const now = Date.now();
    const ax = gp.axes || [];
    if (now - lastStickAt > 240) {
      const lx = ax[0] || 0, ly = ax[1] || 0, ry = ax[3] || 0;
      if (lbOpen()) {
        if (ly > 0.55 || lx > 0.55) { step(1); lastStickAt = now; }
        else if (ly < -0.55 || lx < -0.55) { step(-1); lastStickAt = now; }
        else if (Math.abs(ry) > 0.55) {
          const v = $('#lb-media video');
          if (v && Number.isFinite(v.duration)) v.currentTime = Math.max(0, Math.min(v.duration, v.currentTime + (ry > 0 ? 5 : -5)));
          lastStickAt = now;
        }
      } else if (Math.abs(ly) > 0.25) { window.scrollBy({ top: ly * 170, behavior: 'auto' }); lastStickAt = now; }
      else if (Math.abs(ry) > 0.25) { window.scrollBy({ top: ry * 90, behavior: 'auto' }); lastStickAt = now; }
    }
    gamepadPrev = pressed;
  }, 110);
}

function setupShake() {
  window.addEventListener('devicemotion', (e) => {
    if (!state.exp.shake) return;
    const a = e.accelerationIncludingGravity;
    if (!a) return;
    const mag = Math.abs(a.x || 0) + Math.abs(a.y || 0) + Math.abs(a.z || 0);
    const now = Date.now();
    if (mag > 55 && now - shakeLast > 900) {
      shakeLast = now;
      const tag = BINGO_POOL[Math.floor(Math.random() * BINGO_POOL.length)];
      submitQuery(tag);
      toast(`Potrząśnięcie: losowe zapytanie „${tag}”.`, 'info');
    }
  });
}

async function openQrScan() {
  const layer = $('#qr-layer');
  const video = $('#qr-video');
  if (!layer || !video || !('BarcodeDetector' in window)) { toast('Ta przeglądarka nie obsługuje BarcodeDetector (spróbuj Chrome).', 'error'); return; }
  try {
    const stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: 'environment' } });
    video.srcObject = stream;
    await video.play();
    layer.hidden = false;
    const det = new BarcodeDetector();
    const tick = async () => {
      if (layer.hidden) { stream.getTracks().forEach((t) => t.stop()); return; }
      try {
        const codes = await det.detect(video);
        if (codes.length) {
          const text = codes[0].rawValue || '';
          layer.hidden = true;
          stream.getTracks().forEach((t) => t.stop());
          if (/^https?:\/\//.test(text)) window.open(text, '_blank', 'noopener');
          else submitQuery(text);
          return;
        }
      } catch {}
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  } catch (e) { toast(`Brak dostępu do kamery: ${e.message}`, 'error'); }
}
function sonifyPost(post) {
  if (!state.exp.sonify || !post) return;
  try {
    sonifyCtx = sonifyCtx || new (window.AudioContext || window.webkitAudioContext)();
    const t = sonifyCtx.currentTime;
    const base = 160 + (post.tags?.length || 0) * 45;
    const freq = Math.min(880, base * (post.rating === 'explicit' ? 1.5 : post.rating === 'questionable' ? 1.25 : 1));
    const gain = sonifyCtx.createGain();
    gain.gain.setValueAtTime(post.rating === 'explicit' ? 0.12 : 0.07, t);
    gain.gain.exponentialRampToValueAtTime(0.0001, t + 0.45);
    const osc = sonifyCtx.createOscillator();
    osc.type = 'sine';
    osc.frequency.value = freq;
    osc.connect(gain).connect(sonifyCtx.destination);
    osc.start(t);
    osc.stop(t + 0.5);
  } catch {}
}

function classifyGesture(points) {
  if (points.length < 8) return null;
  const xs = points.map((p) => p.x), ys = points.map((p) => p.y);
  const w = Math.max(...xs) - Math.min(...xs), h = Math.max(...ys) - Math.min(...ys);
  const a = points[0], b = points[points.length - 1];
  const endDist = Math.hypot(b.x - a.x, b.y - a.y);
  const diag = Math.hypot(w, h) || 1;
  if (w > 80 && h > 60 && endDist < diag * 0.35) return 'circle';
  if (b.x - a.x > 150 && Math.abs(b.y - a.y) < 45) return 'right';
  if (w > 140 && h > 50 && b.y - a.y > 40 && b.x > a.x - 20) return 'z';
  return null;
}

function exportJson(filename, data) {
  const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob);
  a.download = filename;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 2000);
}

function markSeen(uid) {
  if (!uid || state.incognito || state.seenIds.has(uid)) return;
  state.seenIds.add(uid);
  if (state.seenIds.size > 3000) state.seenIds.delete(state.seenIds.values().next().value);
  try { localStorage.setItem('tg_seen', JSON.stringify([...state.seenIds])); } catch {}
}

function revokeBlobs() {
  for (const u of state.blobCache.values()) URL.revokeObjectURL(u);
  state.blobCache.clear();
}

/* ============================== toasts =============================== */

function toast(message, type = 'info') {
  const box = $('#toasts');
  if (!box) return;
  const el = document.createElement('div');
  el.className = `toast toast-${type}`;
  el.innerHTML = `${icon(type === 'success' ? 'i-check' : type === 'error' ? 'i-alert' : 'i-info')}<span></span>`;
  el.querySelector('span').textContent = message;
  box.appendChild(el);
  setTimeout(() => { el.classList.add('toast-out'); setTimeout(() => el.remove(), 250); }, 3800);
}

/* ========================= confirm dialog ============================ */

let confirmResolve = null;
function confirmDialog(message, okLabel = 'OK') {
  return new Promise((resolve) => {
    confirmResolve = resolve;
    $('#confirm-message').textContent = message;
    $('#confirm-ok').textContent = okLabel;
    $('#confirm-layer').hidden = false;
  });
}
function closeConfirm(answer) {
  $('#confirm-layer').hidden = true;
  if (confirmResolve) { confirmResolve(answer); confirmResolve = null; }
}

/* =============================== Miara =============================== */
// Humorystyczne narzędzie pomiarowe 18+ (parodia). Zdjęcie w sekcji B jest
// przetwarzane WYŁĄCZNIE lokalnie przez URL.createObjectURL/canvas — w kodzie
// Miary nie ma żadnej wysyłki obrazu do sieci (z konstrukcji).

const MEASURE_PRESETS = {
  iphone13: { label: 'iPhone 13', widthMm: 71.5, heightMm: 146.7, diagIn: 6.1 },
  'iphone13-pro-max': { label: 'iPhone 13 Pro Max', widthMm: 78.1, heightMm: 160.8, diagIn: 6.7 },
  s24: { label: 'Samsung Galaxy S24', widthMm: 70.6, heightMm: 147.0, diagIn: 6.2 },
  's24-ultra': { label: 'Samsung Galaxy S24 Ultra', widthMm: 79.0, heightMm: 162.3, diagIn: 6.8 },
  pixel8: { label: 'Google Pixel 8', widthMm: 70.8, heightMm: 150.5, diagIn: 6.2 },
  oneplus12: { label: 'OnePlus 12', widthMm: 75.8, heightMm: 164.3, diagIn: 6.82 },
  custom: { label: 'Własny', widthMm: 0, heightMm: 0, diagIn: 0 },
};

let measureSetupDone = false;
const measureState = {
  pct: 0.35,
  cm: 0,
  manualCm: null,
  calManual: false,
  photoUrl: null,
  photoLines: { top: 0.30, bottom: 0.70, left: 0.25, right: 0.75 },
  photoAnalysis: null,
  photoAuto: false,
  mannequin: false,
  photoModelSeg: null,
  photoModelLoading: false,
};

const measureFmt = (v, d = 2) => (Number.isFinite(v) ? v.toFixed(d).replace('.', ',') : '—');
const measureClamp01 = (v) => (Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0);
function parseMeasureNum(el) {
  if (!el) return NaN;
  const v = parseFloat(String(el.value ?? '').replace(',', '.'));
  return Number.isFinite(v) ? v : NaN;
}
// Tabela A (parodia): wg długości w cm.
function measureCupByLengthCm(cm) {
  if (!Number.isFinite(cm)) return '—';
  if (cm < 8) return 'AA';
  if (cm < 11) return 'A';
  if (cm < 14) return 'B';
  if (cm < 17) return 'C';
  if (cm < 20) return 'D';
  if (cm < 23) return 'DD';
  if (cm < 26) return 'E';
  return 'F';
}
// Tabela B (parodia): wg różnicy obwodów co 12,5 cm.
function measureCupByDiffCm(diffCm) {
  if (!Number.isFinite(diffCm)) return '—';
  if (diffCm < 10) return 'AA';
  if (diffCm < 12.5) return 'A';
  if (diffCm < 15) return 'B';
  if (diffCm < 17.5) return 'C';
  if (diffCm < 20) return 'D';
  if (diffCm < 22.5) return 'DD';
  if (diffCm < 25) return 'E';
  if (diffCm < 27.5) return 'F';
  return 'G';
}
function measurePreset() {
  const sel = $('#measure-model');
  return MEASURE_PRESETS[sel?.value] || MEASURE_PRESETS.iphone13;
}
function measureModelLabel() {
  const p = measurePreset();
  const sel = $('#measure-model');
  if (sel?.value === 'custom') return 'Własny';
  return p ? p.label : 'Własny';
}
function measureCustomDims() {
  return {
    widthMm: parseMeasureNum($('#measure-custom-width')),
    heightMm: parseMeasureNum($('#measure-custom-height')),
  };
}
function getMeasureMmPerPx() {
  const sel = $('#measure-model');
  const cal = parseMeasureNum($('#measure-calibration'));
  if (sel?.value === 'custom') {
    if (Number.isFinite(cal) && cal > 0) return cal;
    const { widthMm, heightMm } = measureCustomDims();
    if (Number.isFinite(heightMm) && heightMm > 0 && window.innerHeight > 0) return heightMm / window.innerHeight;
    if (Number.isFinite(widthMm) && widthMm > 0 && window.innerWidth > 0) return widthMm / window.innerWidth;
    return 0;
  }
  if (measureState.calManual && Number.isFinite(cal) && cal > 0) return cal;
  const p = measurePreset();
  // Pionowy pomiar: mm/px = wysokość obudowy [mm] / window.innerHeight.
  return p && window.innerHeight > 0 ? p.heightMm / window.innerHeight : 0;
}
function updateMeasureCalibrationNote() {
  const note = $('#measure-calibration-note');
  if (!note) return;
  const sel = $('#measure-model');
  let widthMm, heightMm;
  if (sel?.value === 'custom') {
    ({ widthMm, heightMm } = measureCustomDims());
  } else {
    const p = measurePreset();
    widthMm = p?.widthMm;
    heightMm = p?.heightMm;
  }
  const hCal = Number.isFinite(heightMm) && window.innerHeight > 0 ? heightMm / window.innerHeight : NaN;
  const wCal = Number.isFinite(widthMm) && window.innerWidth > 0 ? widthMm / window.innerWidth : NaN;
  note.textContent =
    `Formuła (pion): mm/px = wysokość obudowy (${Number.isFinite(heightMm) ? measureFmt(heightMm, 1) : '—'} mm) / window.innerHeight (${window.innerHeight} px)` +
    `${Number.isFinite(hCal) ? ` = ${measureFmt(hCal, 4)}` : ''}. ` +
    `Kontrola: mm/px = szerokość obudowy (${Number.isFinite(widthMm) ? measureFmt(widthMm, 1) : '—'} mm) / window.innerWidth (${window.innerWidth} px)` +
    `${Number.isFinite(wCal) ? ` = ${measureFmt(wCal, 4)}` : ''}. Dla modelu „Własny” pole kalibracji możesz wpisać ręcznie.`;
}
function syncMeasureCalibrationField(force = false) {
  const cal = $('#measure-calibration');
  if (!cal) return;
  const sel = $('#measure-model');
  if (measureState.calManual && !force) { updateMeasureCalibrationNote(); return; }
  if (sel?.value === 'custom') {
    const { widthMm, heightMm } = measureCustomDims();
    // Dla „Własny” propozycja kalibracji z szerokości: szerokość obudowy / window.innerWidth.
    const v = Number.isFinite(widthMm) && widthMm > 0 ? widthMm / window.innerWidth
      : Number.isFinite(heightMm) && heightMm > 0 ? heightMm / window.innerHeight : NaN;
    cal.value = Number.isFinite(v) && v > 0 ? v.toFixed(4) : '';
  } else {
    const p = measurePreset();
    // Preset (pion): wysokość obudowy / window.innerHeight.
    cal.value = p && window.innerHeight > 0 ? (p.heightMm / window.innerHeight).toFixed(4) : '';
  }
  updateMeasureCalibrationNote();
}
const MEASURE_REF_OBJECTS = {
  card: { name: 'karta płatnicza', cm: 8.56 },
  banknote: { name: 'banknot 100 zł', cm: 15.6 },
  cigpack: { name: 'paczka papierosów', cm: 8.5 },
  can330: { name: 'puszka 330 ml (wysokość)', cm: 11.5 },
  pen: { name: 'długopis', cm: 14.5 },
  iphone13w: { name: 'szerokość iPhone 13', cm: 7.15 },
};
function updateMeasureRef(mmPerPx, cm) {
  const line = $('#measure-ref-line');
  const label = $('#measure-ref-label');
  const out = $('#measure-ref-result');
  const sel = $('#measure-ref-object');
  const ref = MEASURE_REF_OBJECTS[sel?.value || ''] || null;
  if (!line) return;
  if (!ref || !(mmPerPx > 0)) {
    line.hidden = true;
    if (out) out.textContent = 'Linia przerywana na scenie pokazuje długość wybranego przedmiotu.';
    return;
  }
  line.hidden = false;
  line.style.top = `${Math.max(0, (ref.cm * 10) / mmPerPx)}px`;
  if (label) label.textContent = ref.name;
  if (out && cm > 0) {
    const diff = cm - ref.cm;
    out.textContent = `Twój wynik to ${measureFmt(cm / ref.cm, 2)}× (${esc(ref.name)}: ${measureFmt(ref.cm, 2)} cm)${diff >= 0 ? ` — o ${measureFmt(diff, 2)} cm dłuższy` : ` — o ${measureFmt(-diff, 2)} cm krótszy`}.`;
  }
}
function measureGuessStored() {
  try { return JSON.parse(localStorage.getItem('tg_measure_guess') || '{}'); } catch { return {}; }
}
function renderMeasureGuessScore() {
  const el = $('#measure-guess-score');
  if (!el) return;
  const g = measureGuessStored();
  el.textContent = g.plays ? `Seria: ${g.streak || 0} · rekord pkt: ${g.best || 0} · rundy: ${g.plays}` : '';
}
function updateMeasureProps() {
  const L = parseMeasureNum($('#measure-prop-length'));
  const C = parseMeasureNum($('#measure-prop-girth'));
  const dEl = $('#measure-prop-diameter');
  const vEl = $('#measure-prop-volume');
  const rEl = $('#measure-prop-ratio');
  const note = $('#measure-prop-note');
  if (!(L > 0) || !(C > 0)) {
    if (dEl) dEl.textContent = '—';
    if (vEl) vEl.textContent = '—';
    if (rEl) rEl.textContent = '—';
    if (note) note.textContent = 'Wpisz obie wartości powyżej, a policzę średnicę (obwód/π), objętość walca i porównanie do puszki 330 ml.';
    return;
  }
  const d = C / Math.PI;
  const vol = Math.PI * (d / 2) * (d / 2) * L;
  if (dEl) dEl.textContent = measureFmt(d, 2);
  if (vEl) vEl.textContent = measureFmt(vol, 0);
  if (rEl) rEl.textContent = measureFmt(L / C, 2);
  if (note) note.textContent = `Objętość ${measureFmt(vol, 0)} ml to ${measureFmt((vol / 330) * 100, 0)}% puszki 330 ml · średnica ${measureFmt(d, 2)} cm · (model walca, poglądowo).`;
}
function updateMeasureResult() {
  const scene = $('#measure-scene');
  if (!scene) return;
  const rect = scene.getBoundingClientRect();
  const distPx = rect.height > 0 ? rect.height * measureState.pct : 0;
  const mmPerPx = getMeasureMmPerPx();
  // wynik_cm = odległość_px * (wysokość_obudowy_mm / innerHeight) / 10
  const cm = mmPerPx > 0 ? (distPx * mmPerPx) / 10 : 0;
  measureState.cm = cm;
  if (mmPerPx > 0) scene.style.setProperty('--measure-cm-px', `${Math.max(8, Math.round(10 / mmPerPx))}px`);
  const line = $('#measure-line');
  if (line) line.style.top = `${(measureState.pct * 100).toFixed(3)}%`;
  const slider = $('#measure-range');
  if (slider) {
    // Suwak obrócony -90°: max jest na górze, więc wartość odwracamy względem pozycji kreski.
    slider.value = String(Math.round((1 - measureState.pct) * 1000));
    syncRangeFill(slider);
  }
  const cmEl = $('#measure-cm');
  const inEl = $('#measure-inch');
  const cupEl = $('#measure-cup');
  const distEl = $('#measure-distance');
  const guessing = measureState.guessMode && !measureState.guessRevealed;
  if (cmEl) cmEl.textContent = guessing ? '?' : measureFmt(cm, 2);
  if (inEl) inEl.textContent = guessing ? '?' : measureFmt(cm / 2.54, 2);
  if (cupEl) cupEl.textContent = guessing ? '?' : measureCupByLengthCm(cm);
  updateMeasureRef(mmPerPx, cm);
  if (distEl) distEl.textContent = `Odległość od zera: ${Math.round(distPx)} px · kalibracja: ${mmPerPx > 0 ? measureFmt(mmPerPx, 4) : '—'} mm/px. Tło sceny ma podziałkę co ok. 1 cm wg kalibracji.`;
}
function setMeasurePct(pct) {
  measureState.pct = measureClamp01(pct);
  updateMeasureResult();
}
function loadMeasureHistory() {
  try {
    const arr = JSON.parse(localStorage.getItem('tg_measure_history') || '[]');
    return Array.isArray(arr) ? arr : [];
  } catch { return []; }
}
function saveMeasureHistoryItems(items) {
  try { localStorage.setItem('tg_measure_history', JSON.stringify(items.slice(0, 8))); } catch {}
}
function renderMeasureHistory() {
  const box = $('#measure-history');
  const stats = $('#measure-stats');
  if (!box) return;
  const items = loadMeasureHistory();
  const cmVals = items.map((it) => Number(it?.cm)).filter((v) => Number.isFinite(v) && v > 0).sort((a, b) => a - b);
  if (stats) {
    if (cmVals.length) {
      const sum = cmVals.reduce((a, b) => a + b, 0);
      const med = cmVals.length % 2 ? cmVals[(cmVals.length - 1) / 2] : (cmVals[cmVals.length / 2 - 1] + cmVals[cmVals.length / 2]) / 2;
      stats.textContent = `Statystyki (${cmVals.length}): min ${measureFmt(cmVals[0], 2)} · max ${measureFmt(cmVals[cmVals.length - 1], 2)} · średnia ${measureFmt(sum / cmVals.length, 2)} · mediana ${measureFmt(med, 2)} cm.`;
    } else {
      stats.textContent = 'Statystyki pojawią się po zapisaniu pomiarów.';
    }
  }
  if (!items.length) {
    box.innerHTML = '<p class="hint measure-history-empty">Brak zapisanych pomiarów.</p>';
    return;
  }
  box.innerHTML = items.map((it, i) => {
    const d = it?.date ? new Date(it.date) : null;
    const dateText = d && !Number.isNaN(d.getTime())
      ? d.toLocaleString('pl-PL', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })
      : esc(it?.date || '');
    const cm = Number(it?.cm);
    return `<div class="measure-history-item"><span class="measure-history-main">${esc(dateText)} · <strong>${measureFmt(cm, 2)} cm</strong> · ${esc(it?.model || '')}</span><button type="button" class="icon-btn measure-history-del" data-measure-del="${i}" aria-label="Usuń pomiar" title="Usuń pomiar">×</button></div>`;
  }).join('');
  $$('[data-measure-del]', box).forEach((b) => b.addEventListener('click', () => {
    const next = loadMeasureHistory();
    next.splice(Number(b.dataset.measureDel), 1);
    saveMeasureHistoryItems(next);
    renderMeasureHistory();
  }));
}
function applyMeasurePhotoLines() {
  const top = $('#measure-line-top');
  const bottom = $('#measure-line-bottom');
  const left = $('#measure-line-left');
  const right = $('#measure-line-right');
  if (top) top.style.top = `${(measureState.photoLines.top * 100).toFixed(3)}%`;
  if (bottom) bottom.style.top = `${(measureState.photoLines.bottom * 100).toFixed(3)}%`;
  if (left) left.style.left = `${(measureState.photoLines.left * 100).toFixed(3)}%`;
  if (right) right.style.left = `${(measureState.photoLines.right * 100).toFixed(3)}%`;
}
function measureClamp(v, lo, hi) { return Math.min(hi, Math.max(lo, v)); }
// Tabela rozmiarow EU (parodia): obwod pod biustem -> najblizsza podstawa (co 5 cm), miseczka z roznicy.
const MEASURE_CUPS = ['AA', 'A', 'B', 'C', 'D', 'DD', 'E', 'F', 'G', 'H', 'I', 'J'];
function measureBraSize(underCm, diffCm) {
  if (!(underCm > 0) || !Number.isFinite(diffCm)) return null;
  const band = Math.min(130, Math.max(60, 5 * Math.round(underCm / 5)));
  const cup = measureCupByDiffCm(diffCm);
  const idx = MEASURE_CUPS.indexOf(cup);
  const sisters = [];
  if (idx >= 0) {
    if (idx + 1 < MEASURE_CUPS.length && band - 5 >= 60) sisters.push(`${band - 5}${MEASURE_CUPS[idx + 1]}`);
    if (idx - 1 >= 0 && band + 5 <= 130) sisters.push(`${band + 5}${MEASURE_CUPS[idx - 1]}`);
  }
  return { band, cup, label: `${band}${cup}`, sisters };
}
function measurePerspectiveFactor(pitchDeg) {
  const deg = measureClamp(Number(pitchDeg) || 0, 0, 55);
  return 1 / Math.cos((deg * Math.PI) / 180);
}
// Analiza zdjecia (czysta funkcja na pikselach RGBA; lokalnie, bez sieci):
// - tlo: mediana pikseli ramki + adaptacyjny prog odleglosci koloru,
// - sylwetka: najdluzszy spojny przebieg w wierszu (bez odcietych ramion),
// - stanik/top: spojny blok tkaniny (nie-skory) ze skora nad i pod -> dolna krawedz = linia pod biustem,
// - fallback: profil szerokosci (szczyt -> najwezsze miejsce pod nim),
// - perspektywa: obrot sylwetki (roll) z regresji srodkow wierszy torsu.
// Zwraca null, gdy nie da sie wykryc sensownej sylwetki.
function measureAnalyzeImageData(data, W, H, personMask = null) {
  if (!data || !(W > 4) || !(H > 4)) return null;
  const pix = (x, y) => (y * W + x) * 4;
  const med = (arr) => { if (!arr.length) return 0; const s = arr.slice().sort((a, b) => a - b); return s[s.length >> 1]; };
  // 1) tlo z ramki (2 px z kazdej strony), odpornie na pojedyncze piksele
  const ring = [];
  const stepX = Math.max(1, Math.floor(W / 160));
  const stepY = Math.max(1, Math.floor(H / 240));
  for (let x = 0; x < W; x += stepX) {
    for (const y of [0, 1, H - 1]) {
      const i = pix(x, y);
      if (data[i + 3] >= 16) ring.push([data[i], data[i + 1], data[i + 2]]);
    }
  }
  for (let y = 0; y < H; y += stepY) {
    for (const x of [0, 1, W - 1]) {
      const i = pix(x, y);
      if (data[i + 3] >= 16) ring.push([data[i], data[i + 1], data[i + 2]]);
    }
  }
  const bg = ring.length >= 8
    ? [med(ring.map((c) => c[0])), med(ring.map((c) => c[1])), med(ring.map((c) => c[2]))]
    : [0, 0, 0];
  const distBg = (r, g, b) => Math.sqrt((r - bg[0]) ** 2 + (g - bg[1]) ** 2 + (b - bg[2]) ** 2);
  const noise = med(ring.map(([r, g, b]) => distBg(r, g, b)));
  const threshold = Math.max(34, Math.min(86, noise * 3 + 26));
  // 2) skora: regula RGB + YCbCr (dziala dla jasnej i ciemnej karnacji)
  const isSkin = (r, g, b) => {
    const mx = Math.max(r, g, b), mn = Math.min(r, g, b);
    const rgbOk = r > 48 && g > 24 && b > 12 && mx - mn > 12 && r >= g - 4 && r > b && r - Math.min(g, b) > 14;
    const cb = 128 - 0.168736 * r - 0.331264 * g + 0.5 * b;
    const cr = 128 + 0.5 * r - 0.418688 * g - 0.081312 * b;
    const yccOk = cr >= 133 && cr <= 180 && cb >= 76 && cb <= 130 && r > 45;
    return rgbOk || yccOk;
  };
  // 3) wiersze: najdluzszy przebieg sylwetki (luki <= 2 px), skora vs tkanina.
  // Maska osoby z modelu (na urzadzeniu) ma pierwszenstwo nad progiem koloru.
  const useMask = !!(personMask && personMask.length === W * H);
  const rows = new Array(H);
  const mask = new Uint8Array(W);
  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      const i = pix(x, y);
      mask[x] = data[i + 3] >= 16 && (useMask ? personMask[y * W + x] > 0 : distBg(data[i], data[i + 1], data[i + 2]) > threshold) ? 1 : 0;
    }
    let a = -1, b = -1, best = 0;
    let x = 0;
    while (x < W) {
      if (!mask[x]) { x++; continue; }
      const start = x;
      let last = x, gap = 0;
      while (x < W) {
        if (mask[x]) { last = x; gap = 0; }
        else if (++gap > 2) break;
        x++;
      }
      const len = last - start + 1;
      if (len > best || (len === best && a >= 0 && Math.abs((start + last) / 2 - W / 2) < Math.abs((a + b) / 2 - W / 2))) {
        best = len; a = start; b = last;
      }
    }
    if (best > 0) {
      let skin = 0, fabric = 0;
      for (let xx = a; xx <= b; xx++) {
        if (!mask[xx]) continue;
        const i = pix(xx, y);
        if (isSkin(data[i], data[i + 1], data[i + 2])) skin++; else fabric++;
      }
      rows[y] = { a, b, width: b - a + 1, cx: (a + b) / 2, skin, fabric };
    } else {
      rows[y] = { a: 0, b: 0, width: 0, cx: W / 2, skin: 0, fabric: 0 };
    }
  }
  // 4) wygladzanie i najwiekszy blok sylwetki
  const smooth = (arr, r) => {
    const out = new Array(arr.length);
    for (let i = 0; i < arr.length; i++) {
      let sum = 0, n = 0;
      const lo = Math.max(0, i - r), hi = Math.min(arr.length - 1, i + r);
      for (let k = lo; k <= hi; k++) { sum += arr[k]; n++; }
      out[i] = sum / Math.max(1, n);
    }
    return out;
  };
  const sr = Math.max(2, Math.round(H / 120));
  const widths = smooth(rows.map((r) => r.width), sr);
  const fabricRaw = rows.map((r) => (r.skin + r.fabric > 0 ? r.fabric / (r.skin + r.fabric) : 0));
  const fabricFrac = smooth(fabricRaw, Math.max(1, Math.round(sr / 2)));
  const minW = Math.max(3, W * 0.025);
  const segs = [];
  let s0 = -1, s1 = -1;
  for (let y = 0; y < H; y++) {
    if (rows[y].width <= 0 || widths[y] < minW) continue;
    if (s0 < 0) { s0 = y; s1 = y; }
    else if (y - s1 <= 3) s1 = y;
    else { segs.push([s0, s1]); s0 = y; s1 = y; }
  }
  if (s0 >= 0) segs.push([s0, s1]);
  if (!segs.length) return null;
  segs.sort((p, q) => (q[1] - q[0]) - (p[1] - p[0]));
  const topY = segs[0][0], botY = segs[0][1];
  const subjH = botY - topY + 1;
  if (subjH < Math.max(18, H * 0.10)) return null;
  const peakLo = Math.round(topY + subjH * 0.06);
  const peakHi = Math.round(topY + subjH * 0.64);
  // 5) profil szerokosci: lokalne szczyty + najwezsze miejsce pod szczytem
  const findProfileBust = () => {
    const r = Math.max(2, Math.round(subjH * 0.03));
    let bestP = null;
    for (let py = Math.max(peakLo + r, 1); py <= Math.min(peakHi - r, botY - 1); py++) {
      let isPeak = true;
      for (let k = py - r; k <= py + r; k++) {
        if (widths[k] > widths[py] + 1e-6) { isPeak = false; break; }
      }
      if (!isPeak) continue;
      const vLo = py + Math.max(2, Math.round(subjH * 0.03));
      const vHi = Math.min(botY - 1, py + Math.round(subjH * 0.28));
      let vy = -1, vw = Infinity;
      for (let k = vLo; k <= vHi; k++) {
        if (rows[k].width <= 0) continue;
        if (widths[k] < vw) { vw = widths[k]; vy = k; }
      }
      if (vy < 0) continue;
      const prom = (widths[py] - vw) / Math.max(1, widths[py]);
      if (prom < 0.008) continue;
      const pos = (py - topY) / subjH;
      const prior = Math.exp(-(((pos - 0.30) / 0.20) ** 2));
      const score = prom + 0.30 * prior;
      if (!bestP || score > bestP.score) bestP = { peak: py, valley: vy, prom, score };
    }
    if (!bestP) {
      // plaskie szczyty (brak wyraznego lokalnego maksimum) — bierz najszerszy wiersz okna
      let wy = -1, ww = -1;
      for (let k = Math.max(1, peakLo); k <= Math.min(botY - 1, peakHi); k++) {
        if (rows[k].width > 0 && widths[k] > ww) { ww = widths[k]; wy = k; }
      }
      if (wy < 0) return null;
      const vLo = wy + Math.max(2, Math.round(subjH * 0.03));
      const vHi = Math.min(botY - 1, wy + Math.round(subjH * 0.28));
      let vy = -1, vw = Infinity;
      for (let k = vLo; k <= vHi; k++) {
        if (rows[k].width > 0 && widths[k] < vw) { vw = widths[k]; vy = k; }
      }
      if (vy < 0) return null;
      bestP = { peak: wy, valley: vy, prom: (ww - vw) / Math.max(1, ww), score: 0 };
    }
    return bestP;
  };
  const profile = findProfileBust();
  // 6) bloki stanika/topu: tkanina w strefie torsu, ze skora nad (dekolt) i pod (brzuch)
  const zoneLo = Math.round(topY + subjH * 0.08);
  const zoneHi = Math.round(topY + subjH * 0.80);
  const fHi = 0.58, fLo = 0.42;
  const braBlocks = [];
  let y = zoneLo;
  while (y <= zoneHi) {
    if (fabricFrac[y] < fHi) { y++; continue; }
    const start = y;
    while (y <= zoneHi && fabricFrac[y] >= fHi * 0.85) y++;
    const end = y - 1;
    const len = end - start + 1;
    if (len < Math.max(3, Math.round(subjH * 0.03)) || len > Math.round(subjH * 0.45)) continue;
    const upLo = Math.max(topY, start - Math.round(subjH * 0.14));
    const dnHi = Math.min(botY, end + Math.round(subjH * 0.14));
    let upMin = 1, dnMin = 1;
    for (let k = upLo; k < start; k++) upMin = Math.min(upMin, fabricFrac[k]);
    for (let k = end + 1; k <= dnHi; k++) dnMin = Math.min(dnMin, fabricFrac[k]);
    const hasUp = start > zoneLo && upMin <= fLo;
    const hasDown = end < zoneHi && dnMin <= fLo * 1.15;
    if (!hasUp || !hasDown) continue;
    const mid = (start + end) / 2;
    const score = (1 - dnMin) + 0.5 * (1 - upMin) - Math.abs(mid - (topY + subjH * 0.38)) / subjH;
    braBlocks.push({ start, end, score });
  }
  let bestBra = null;
  for (const blk of braBlocks) {
    if (!bestBra || blk.score > bestBra.score) bestBra = blk;
  }
  // 7) wybor linii
  let topRow = profile ? profile.peak : null;
  let bottomRow = profile ? profile.valley : null;
  let braCover = null;
  if (bestBra) {
    const tLo = Math.max(topY + 1, bestBra.start - Math.round(subjH * 0.08));
    const tHi = Math.max(tLo, bestBra.end - 1);
    let wy = -1, ww = -1;
    for (let k = tLo; k <= tHi; k++) {
      if (rows[k].width > 0 && widths[k] > ww) { ww = widths[k]; wy = k; }
    }
    if (wy >= 0 && bestBra.end > wy + 1) {
      topRow = wy;
      bottomRow = bestBra.end;
      braCover = { start: bestBra.start, end: bestBra.end };
    }
  }
  if (topRow == null || bottomRow == null) return null;
  while (bottomRow > topRow + 1 && rows[bottomRow].width <= 0) bottomRow--;
  while (topRow < bottomRow - 1 && rows[topRow].width <= 0) topRow++;
  if (!(bottomRow > topRow) || rows[topRow].width <= 0 || rows[bottomRow].width <= 0) return null;
  // 8) obrot sylwetki (roll) z regresji srodkow wierszy torsu
  let tiltDeg = 0;
  {
    const ryLo = Math.max(topY, topRow - Math.round(subjH * 0.12));
    const ryHi = Math.min(botY, bottomRow + Math.round(subjH * 0.12));
    let n = 0, sy = 0, sx = 0, syy = 0, sxy = 0, sxx = 0;
    for (let k = ryLo; k <= ryHi; k++) {
      if (rows[k].width <= 0) continue;
      const cx = rows[k].cx;
      n++; sy += k; sx += cx; syy += k * k; sxy += cx * k; sxx += cx * cx;
    }
    if (n > 6) {
      const denY = n * syy - sy * sy;
      const denX = n * sxx - sx * sx;
      if (Math.abs(denY) > 1e-9 && Math.abs(denX) > 1e-9) {
        const slope = (n * sxy - sx * sy) / denY;
        const corr2 = ((n * sxy - sx * sy) ** 2) / (denY * denX);
        const deg = (Math.atan(slope * Math.min(1, Math.max(0, corr2))) * 180) / Math.PI;
        tiltDeg = measureClamp(deg, -25, 25);
        if (Math.abs(tiltDeg) < 0.8) tiltDeg = 0;
      }
    }
  }
  // 9) pewnosc i dane dla manekina
  const prom = braCover
    ? Math.max(0, (widths[topRow] - widths[bottomRow]) / Math.max(1, widths[topRow]))
    : Math.max(0, profile ? profile.prom : 0);
  let confidence = 34;
  confidence += 28 * measureClamp(prom / 0.12, 0, 1);
  if (braCover) confidence += 20;
  confidence += 10 * measureClamp(subjH / (H * 0.5), 0, 1);
  if (noise > 26) confidence -= 12;
  if (rows[bottomRow].width < W * 0.06) confidence -= 10;
  confidence = Math.round(measureClamp(confidence, 5, 95));
  const rowRuns = new Array(H).fill(null);
  for (let k = topY; k <= botY; k++) {
    if (rows[k].width > 0) rowRuns[k] = [rows[k].a, rows[k].b];
  }
  return {
    W, H,
    lines: {
      top: measureClamp01(topRow / H),
      bottom: measureClamp01(bottomRow / H),
      left: measureClamp01(rows[bottomRow].a / W),
      right: measureClamp01(rows[bottomRow].b / W),
    },
    confidence,
    braCover,
    usedModel: useMask,
    tiltDeg: Number(tiltDeg.toFixed(1)),
    rowRuns,
  };
}
function setMeasurePhotoResultDash() {
  const bust = $('#measure-bust-cm');
  const cup = $('#measure-bust-cup');
  const rise = $('#measure-bust-rise');
  const bra = $('#measure-bust-bra');
  if (bust) bust.textContent = '—';
  if (cup) cup.textContent = '—';
  if (rise) rise.textContent = '—';
  if (bra) bra.textContent = '—';
}
function updateMeasurePhotoResult() {
  const stage = $('#measure-photo-stage');
  const detail = $('#measure-photo-detail');
  const meta = $('#measure-photo-meta');
  if (!stage || !measureState.photoUrl || stage.hidden) {
    setMeasurePhotoResultDash();
    if (detail) detail.textContent = 'Wczytaj zdjęcie — analiza ustawi linie automatycznie. Linie możesz też przeciągnąć ręcznie.';
    if (meta) meta.textContent = '';
    return;
  }
  const rect = stage.getBoundingClientRect();
  const underRaw = parseMeasureNum($('#measure-underbust'));
  const under = underRaw > 0 ? underRaw : 75;
  const vDistPx = Math.abs(measureState.photoLines.bottom - measureState.photoLines.top) * rect.height;
  const hDistPx = Math.abs(measureState.photoLines.right - measureState.photoLines.left) * rect.width;
  if (!(under > 0) || !(hDistPx > 0) || !(rect.height > 0)) {
    setMeasurePhotoResultDash();
    if (detail) detail.textContent = 'Uzupełnij obwód pod biustem i ustaw linie pionowe w różnych miejscach.';
    if (meta) meta.textContent = '';
    return;
  }
  // Skala: mm/px = (obwód_pod_biustem_cm * 10) / odległość_pionowych_linii_px.
  const scaleMmPerPx = (under * 10) / hDistPx;
  const pitch = parseMeasureNum($('#measure-photo-pitch')) || 0;
  const persp = measurePerspectiveFactor(pitch);
  const riseRawCm = (vDistPx * scaleMmPerPx) / 10;
  // Perspektywa (patrzenie z gory/dolu) skraca pion o cos(kat) -> korekta 1/cos.
  const riseCm = riseRawCm * persp;
  // Model poglądowy: projekcja_cm = rise_cm * 0,55.
  const projectionCm = riseCm * 0.55;
  const bustCm = under + projectionCm;
  const bra = measureBraSize(under, projectionCm);
  const bustEl = $('#measure-bust-cm');
  const cupEl = $('#measure-bust-cup');
  const riseEl = $('#measure-bust-rise');
  const braEl = $('#measure-bust-bra');
  if (bustEl) bustEl.textContent = measureFmt(bustCm, 1);
  if (cupEl) cupEl.textContent = measureCupByDiffCm(projectionCm);
  if (riseEl) riseEl.textContent = measureFmt(riseCm, 2);
  if (braEl) braEl.textContent = bra ? bra.label : '—';
  if (detail) {
    const perspText = pitch > 0
      ? ` · perspektywa: ${measureFmt(pitch, 0)}° → korekta ×${measureFmt(persp, 2)} (${measureFmt(riseRawCm, 2)} → ${measureFmt(riseCm, 2)} cm)`
      : '';
    const sizeText = bra
      ? ` · rozmiar EU (parodia): ${bra.label}${bra.sisters.length ? ` (siostrzane: ${bra.sisters.join(', ')})` : ''}`
      : '';
    detail.textContent = `Skala: ${measureFmt(scaleMmPerPx, 4)} mm/px · rise: ${measureFmt(riseCm, 2)} cm${perspText} · projekcja = rise × 0,55 = ${measureFmt(projectionCm, 2)} cm · obwód biustu = ${measureFmt(under, 1)} + ${measureFmt(projectionCm, 2)} = ${measureFmt(bustCm, 1)} cm${sizeText} (szacunek poglądowy — nie pomiar medyczny).`;
  }
  if (meta) {
    const an = measureState.photoAnalysis;
    if (an) {
      const srcText = an.usedModel ? 'maska modelu (na urządzeniu)' : 'sylwetka (heurystyka koloru)';
      const parts = [
        `${srcText} · ${an.braCover ? 'stanik/top wykryty (dolna krawędź = linia pod biustem)' : 'bez wyraźnego stanika/topu'}`,
        `pewność ${an.confidence}%`,
      ];
      if (Math.abs(an.tiltDeg) >= 0.8) parts.push(`obrót sylwetki ${measureFmt(an.tiltDeg, 1)}°`);
      if (!(underRaw > 0)) parts.push('obwód pod biustem: przyjęto 75 cm (proporcja)');
      meta.textContent = `Auto: ${parts.join(' · ')}.`;
    } else {
      meta.textContent = 'Auto: nie wykryto sylwetki — ustaw linie ręcznie.';
    }
  }
}
// Manekin ("rozbierz do manekina"): zdejmuje zdjecie lokalnie do gladkiej,
// neutralnej sylwetki bez ubran, tekstury skory i szczegolow twarzy/ciala.
// Kontur jest wygladzony (srednia ruchoma lewej/prawej krawedzi per wiersz),
// wiec znikaja paski, falbanki i inne szczegoly odziezy; obszar pod wykrytym
// stanikiem/topem nie jest niczym zaznaczany ani podswietlany.
// To schemat sylwetki do pomiaru, nie fotorealistyczna rekonstrukcja ciala.
function buildMeasureMannequin() {
  const an = measureState.photoAnalysis;
  if (!an || !an.rowRuns || !(an.W > 0) || !(an.H > 0)) return null;
  const { W, H, rowRuns } = an;
  const c = document.createElement('canvas');
  c.width = W; c.height = H;
  const ctx = c.getContext('2d');
  if (!ctx) return null;
  const bg = ctx.createLinearGradient(0, 0, 0, H);
  bg.addColorStop(0, '#181824');
  bg.addColorStop(1, '#0d0d14');
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, W, H);
  ctx.strokeStyle = 'rgba(255,255,255,0.04)';
  ctx.lineWidth = 1;
  for (let x = 0; x < W; x += 24) { ctx.beginPath(); ctx.moveTo(x + 0.5, 0); ctx.lineTo(x + 0.5, H); ctx.stroke(); }
  for (let y = 0; y < H; y += 24) { ctx.beginPath(); ctx.moveTo(0, y + 0.5); ctx.lineTo(W, y + 0.5); ctx.stroke(); }
  // Wygladzony kontur: srednia ruchoma krawedzi (usuwa paski/szczegoly ubran).
  const win = Math.max(2, Math.round(H * 0.008));
  const smoothEdge = (idx) => {
    const out = new Array(H).fill(null);
    for (let y = 0; y < H; y++) {
      if (!rowRuns[y]) continue;
      let sum = 0, n = 0;
      const lo = Math.max(0, y - win), hi = Math.min(H - 1, y + win);
      for (let k = lo; k <= hi; k++) {
        if (rowRuns[k]) { sum += rowRuns[k][idx]; n++; }
      }
      out[y] = n ? sum / n : rowRuns[y][idx];
    }
    return out;
  };
  const leftE = smoothEdge(0), rightE = smoothEdge(1);
  const fill = ctx.createLinearGradient(0, 0, W, 0);
  fill.addColorStop(0, '#9a8f7d');
  fill.addColorStop(0.5, '#e8dcc8');
  fill.addColorStop(1, '#9a8f7d');
  ctx.fillStyle = fill;
  for (let y = 0; y < H; y++) {
    if (leftE[y] == null || rightE[y] == null) continue;
    const a = Math.round(leftE[y]);
    const b = Math.round(rightE[y]);
    if (b >= a) ctx.fillRect(a, y, b - a + 1, 1);
  }
  ctx.strokeStyle = 'rgba(255,255,255,0.5)';
  ctx.lineWidth = 1.25;
  for (const edge of [leftE, rightE]) {
    ctx.beginPath();
    let streak = false;
    for (let y = 0; y < H; y++) {
      if (edge[y] == null) { streak = false; continue; }
      if (!streak) { ctx.moveTo(edge[y], y); streak = true; } else ctx.lineTo(edge[y], y);
    }
    ctx.stroke();
  }
  ctx.fillStyle = 'rgba(255,255,255,0.75)';
  ctx.font = `600 ${Math.max(10, Math.round(H * 0.022))}px system-ui, sans-serif`;
  ctx.textAlign = 'left';
  ctx.fillText('manekin — sylwetka bez ubrań', 10, Math.max(14, Math.round(H * 0.04)));
  return c.toDataURL('image/png');
}
function clearMeasurePhoto() {
  if (measureState.photoUrl) {
    try { URL.revokeObjectURL(measureState.photoUrl); } catch {}
    measureState.photoUrl = null;
  }
  measureState.photoAnalysis = null;
  measureState.mannequin = false;
  measureState.photoAuto = false;
  const img = $('#measure-photo-img');
  if (img) { img.onload = null; img.onerror = null; img.removeAttribute('src'); img.src = ''; }
  const stage = $('#measure-photo-stage');
  if (stage) stage.hidden = true;
  const clearBtn = $('#measure-photo-clear');
  if (clearBtn) clearBtn.hidden = true;
  const autoBtn = $('#measure-photo-auto');
  if (autoBtn) autoBtn.hidden = true;
  const modelBtn = $('#measure-photo-model');
  if (modelBtn) modelBtn.hidden = true;
  const manBtn = $('#measure-photo-mannequin');
  if (manBtn) {
    manBtn.hidden = true;
    manBtn.setAttribute('aria-pressed', 'false');
    manBtn.textContent = 'Rozbierz do manekina';
  }
  const pitch = $('#measure-photo-pitch');
  if (pitch) { pitch.value = '0'; syncRangeFill(pitch); }
  const pitchVal = $('#measure-photo-pitch-val');
  if (pitchVal) pitchVal.textContent = '0';
  const input = $('#measure-photo-input');
  if (input) input.value = '';
  updateMeasurePhotoResult();
}
// Auto-analiza zdjecia: rysuje zdjecie na canvas (lokalnie), liczy analize
// (sylwetka, stanik/top, obrot, pewnosc), ustawia linie i odswieza wyniki.
// personMask (opcjonalnie): binarna maska osoby W*H z modelu na urzadzeniu.
function measurePhotoCanvasSize(img) {
  const natW = img.naturalWidth || 0;
  const natH = img.naturalHeight || 0;
  if (!(natW > 0) || !(natH > 0)) return null;
  const scale = Math.min(1, 480 / natW, 720 / natH);
  return {
    W: Math.max(2, Math.round(natW * scale)),
    H: Math.max(2, Math.round(natH * scale)),
  };
}
function autoAnalyzeMeasurePhoto(img, personMask = null) {
  try {
    const size = measurePhotoCanvasSize(img);
    if (!size) return false;
    const { W, H } = size;
    const c = document.createElement('canvas');
    c.width = W; c.height = H;
    const ctx = c.getContext('2d');
    if (!ctx) return false;
    ctx.drawImage(img, 0, 0, W, H);
    const data = ctx.getImageData(0, 0, W, H).data;
    const res = measureAnalyzeImageData(data, W, H, personMask);
    if (!res) {
      measureState.photoAnalysis = null;
      measureState.photoAuto = false;
      updateMeasurePhotoResult();
      return false;
    }
    measureState.photoAnalysis = res;
    measureState.photoLines = { ...res.lines };
    measureState.photoAuto = true;
    applyMeasurePhotoLines();
    if (measureState.mannequin) {
      const url = buildMeasureMannequin();
      const el = $('#measure-photo-img');
      if (url && el) el.src = url;
    }
    updateMeasurePhotoResult();
    return true;
  } catch {
    measureState.photoAnalysis = null;
    measureState.photoAuto = false;
    return false;
  }
}
// Wbudowany model sylwetki (MediaPipe ImageSegmenter, selfie_segmenter):
// runtime JS/WASM i wagi (~0,25 MB) pobierane sa RAZ z CDN po kliknieciu
// przycisku i dzialaja w 100% lokalnie (GPU jesli sie da, inaczej CPU).
// Zdjecie NIGDY nie jest wysylane do sieci; bez modelu zostaje heurystyka koloru.
const MEASURE_MODEL_BUNDLE_URL = 'https://cdn.jsdelivr.net/npm/@mediapipe/tasks-vision@0.10.14/vision_bundle.mjs';
const MEASURE_MODEL_WASM_URL = 'https://cdn.jsdelivr.net/npm/@mediapipe/tasks-vision@0.10.14/wasm';
const MEASURE_MODEL_FILE_URL = 'https://storage.googleapis.com/mediapipe-models/image_segmenter/selfie_segmenter/float16/1/selfie_segmenter.tflite';
async function ensureMeasurePhotoModel() {
  if (measureState.photoModelSeg) return measureState.photoModelSeg;
  if (measureState.photoModelLoading) return null;
  measureState.photoModelLoading = true;
  try {
    const vision = await import(/* @vite-ignore */ MEASURE_MODEL_BUNDLE_URL);
    const FilesetResolver = vision.FilesetResolver ?? vision.default?.FilesetResolver;
    const ImageSegmenter = vision.ImageSegmenter ?? vision.default?.ImageSegmenter;
    if (!FilesetResolver || !ImageSegmenter) return null;
    const fileset = await FilesetResolver.forVisionTasks(MEASURE_MODEL_WASM_URL);
    const make = (delegate) => ImageSegmenter.createFromOptions(fileset, {
      baseOptions: { modelAssetPath: MEASURE_MODEL_FILE_URL, delegate },
      runningMode: 'IMAGE',
      outputCategoryMask: true,
      outputConfidenceMasks: false,
    });
    let seg = null;
    try { seg = await make('GPU'); } catch { seg = await make('CPU'); }
    if (seg) measureState.photoModelSeg = seg;
    return seg;
  } catch {
    return null;
  } finally {
    measureState.photoModelLoading = false;
  }
}
function measureMaskFromSegmenter(seg, canvas, W, H) {
  if (!seg) return null;
  const res = seg.segment(canvas);
  const m = res?.segmentationMask ?? res?.segmentationMasks?.[0] ?? res?.confidenceMasks?.[0] ?? null;
  if (!m) return null;
  let arr = null, isFloat = false;
  try {
    if (typeof m.getAsFloat32Array === 'function') { arr = m.getAsFloat32Array(); isFloat = true; }
  } catch {}
  if (!arr || !arr.length) {
    try { arr = typeof m.getAsUint8Array === 'function' ? m.getAsUint8Array() : null; isFloat = false; } catch { arr = null; }
  }
  if (!arr || !arr.length) return null;
  const mw = (typeof m.getWidth === 'function' && m.getWidth() > 0) ? m.getWidth() : W;
  const mh = (typeof m.getHeight === 'function' && m.getHeight() > 0) ? m.getHeight() : H;
  const out = new Uint8Array(W * H);
  for (let y = 0; y < H; y++) {
    const sy = Math.min(mh - 1, Math.floor(((y + 0.5) * mh) / H));
    const srow = sy * mw, orow = y * W;
    for (let x = 0; x < W; x++) {
      const sx = Math.min(mw - 1, Math.floor(((x + 0.5) * mw) / W));
      const v = arr[srow + sx] ?? 0;
      out[orow + x] = isFloat ? (v > 0.5 ? 1 : 0) : (v > 0 ? 1 : 0);
    }
  }
  return out;
}
async function analyzeMeasurePhotoWithModel(img) {
  const seg = measureState.photoModelSeg;
  if (!seg) return false;
  try {
    const size = measurePhotoCanvasSize(img);
    if (!size) return false;
    const { W, H } = size;
    const c = document.createElement('canvas');
    c.width = W; c.height = H;
    const ctx = c.getContext('2d');
    if (!ctx) return false;
    ctx.drawImage(img, 0, 0, W, H);
    const mask = measureMaskFromSegmenter(seg, c, W, H);
    if (!mask) return false;
    return autoAnalyzeMeasurePhoto(img, mask);
  } catch {
    return false;
  }
}
function setupMeasurePhotoLine(el, key, axis) {
  if (!el) return;
  const stage = $('#measure-photo-stage');
  let activeId = null;
  const move = (e) => {
    if (!stage) return;
    const rect = stage.getBoundingClientRect();
    if (!(rect.width > 0) || !(rect.height > 0)) return;
    const pct = axis === 'y'
      ? (e.clientY - rect.top) / rect.height
      : (e.clientX - rect.left) / rect.width;
    measureState.photoLines[key] = measureClamp01(pct);
    applyMeasurePhotoLines();
    updateMeasurePhotoResult();
  };
  el.addEventListener('pointerdown', (e) => {
    if (e.button !== undefined && e.button > 0) return;
    activeId = e.pointerId;
    try { el.setPointerCapture(e.pointerId); } catch {}
    move(e);
    e.preventDefault();
  });
  el.addEventListener('pointermove', (e) => { if (activeId === e.pointerId) move(e); });
  const end = (e) => { if (activeId === e.pointerId) activeId = null; };
  el.addEventListener('pointerup', end);
  el.addEventListener('pointercancel', end);
  el.addEventListener('keydown', (e) => {
    const step = 0.01;
    let delta = 0;
    if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') delta = -step;
    else if (e.key === 'ArrowDown' || e.key === 'ArrowRight') delta = step;
    else return;
    e.preventDefault();
    measureState.photoLines[key] = measureClamp01(measureState.photoLines[key] + delta);
    applyMeasurePhotoLines();
    updateMeasurePhotoResult();
  });
}
function setupMeasure() {
  if (measureSetupDone) return;
  measureSetupDone = true;
  measureState.guessMode = measureState.guessMode ?? false;
  measureState.guessTargetCm = measureState.guessTargetCm ?? null;
  measureState.guessRevealed = measureState.guessRevealed ?? false;
  const scene = $('#measure-scene');
  if (!scene) return;

  const modelSel = $('#measure-model');
  const customFields = $('#measure-custom-fields');
  const applyCustomVisibility = () => {
    if (customFields) customFields.hidden = modelSel?.value !== 'custom';
  };

  modelSel?.addEventListener('change', () => {
    measureState.calManual = false;
    applyCustomVisibility();
    syncMeasureCalibrationField(true);
    updateMeasureResult();
  });
  ['measure-custom-width', 'measure-custom-height'].forEach((id) => {
    $(`#${id}`)?.addEventListener('input', () => {
      if (!measureState.calManual) syncMeasureCalibrationField(false);
      else updateMeasureCalibrationNote();
      updateMeasureResult();
    });
  });
  $('#measure-calibration')?.addEventListener('input', () => {
    measureState.calManual = true;
    updateMeasureCalibrationNote();
    updateMeasureResult();
  });

  const slider = $('#measure-range');
  slider?.addEventListener('input', () => {
    const v = Number(slider.value || 0);
    setMeasurePct(1 - v / 1000);
  });

  // Przeciąganie bezpośrednio po scenie (kreska i tło), pointer events.
  let scenePointerId = null;
  const moveScene = (e) => {
    const r = scene.getBoundingClientRect();
    if (!(r.height > 0)) return;
    setMeasurePct((e.clientY - r.top) / r.height);
  };
  scene.addEventListener('pointerdown', (e) => {
    if (e.button !== undefined && e.button > 0) return;
    scenePointerId = e.pointerId;
    try { scene.setPointerCapture(e.pointerId); } catch {}
    scene.classList.add('is-dragging');
    moveScene(e);
    e.preventDefault();
  });
  scene.addEventListener('pointermove', (e) => { if (scenePointerId === e.pointerId) moveScene(e); });
  const endScene = (e) => {
    if (scenePointerId === e.pointerId) { scenePointerId = null; scene.classList.remove('is-dragging'); }
  };
  scene.addEventListener('pointerup', endScene);
  scene.addEventListener('pointercancel', endScene);

  $('#measure-manual-cm')?.addEventListener('input', (e) => {
    const v = parseMeasureNum(e.target);
    const out = $('#measure-manual-result');
    if (e.target.value.trim() === '' || !Number.isFinite(v)) {
      measureState.manualCm = null;
      if (out) out.textContent = 'Po wpisaniu przeliczy cale i odpowiednik.';
      return;
    }
    measureState.manualCm = v;
    if (out) out.textContent = `${measureFmt(v, 2)} cm = ${measureFmt(v / 2.54, 2)} cala · odpowiednik rozmiaru biustu (parodia): ${measureCupByLengthCm(v)}.`;
  });

  $('#measure-save')?.addEventListener('click', () => {
    const cm = measureState.manualCm != null ? measureState.manualCm : measureState.cm;
    if (!(cm > 0)) { toast('Przeciągnij kreskę albo wpisz wynik ręcznie, a potem zapisz pomiar.', 'info'); return; }
    const items = loadMeasureHistory();
    items.unshift({ date: new Date().toISOString(), cm: Number(cm.toFixed(2)), model: measureModelLabel() });
    saveMeasureHistoryItems(items.slice(0, 8));
    renderMeasureHistory();
    toast('Zapisano pomiar.', 'success');
  });

  // Sekcja B: zdjęcie wyłącznie lokalnie (ObjectURL/canvas), bez wysyłki.
  $('#measure-photo-input')?.addEventListener('change', (e) => {
    const file = e.target.files?.[0];
    if (!file) return;
    if (!file.type.startsWith('image/')) {
      toast('Wybierz plik graficzny.', 'error');
      e.target.value = '';
      return;
    }
    if (measureState.photoUrl) { try { URL.revokeObjectURL(measureState.photoUrl); } catch {} }
    const url = URL.createObjectURL(file);
    measureState.photoUrl = url;
    const img = $('#measure-photo-img');
    const stage = $('#measure-photo-stage');
    if (!img || !stage) return;
    img.onload = () => {
      img.onload = null;
      img.onerror = null;
      measureState.photoLines = { top: 0.30, bottom: 0.70, left: 0.25, right: 0.75 };
      measureState.photoAnalysis = null;
      measureState.mannequin = false;
      measureState.photoAuto = false;
      stage.hidden = false;
      const clearBtn = $('#measure-photo-clear');
      if (clearBtn) clearBtn.hidden = false;
      const autoBtn = $('#measure-photo-auto');
      if (autoBtn) autoBtn.hidden = false;
      const manBtn = $('#measure-photo-mannequin');
      if (manBtn) {
        manBtn.hidden = false;
        manBtn.setAttribute('aria-pressed', 'false');
        manBtn.textContent = 'Rozbierz do manekina';
      }
      const modelBtn = $('#measure-photo-model');
      if (modelBtn) {
        modelBtn.hidden = false;
        modelBtn.textContent = measureState.photoModelSeg ? 'Analizuj modelem' : 'Pobierz model sylwetki';
      }
      const pitch = $('#measure-photo-pitch');
      const pitchVal = $('#measure-photo-pitch-val');
      if (pitch) { pitch.value = '0'; syncRangeFill(pitch); }
      if (pitchVal) pitchVal.textContent = '0';
      if (measureState.photoModelSeg) {
        analyzeMeasurePhotoWithModel(img).then((ok) => {
          if (!ok) {
            applyMeasurePhotoLines();
            requestAnimationFrame(updateMeasurePhotoResult);
            updateMeasurePhotoResult();
          }
        });
        return;
      }
      if (autoAnalyzeMeasurePhoto(img)) return;
      applyMeasurePhotoLines();
      requestAnimationFrame(updateMeasurePhotoResult);
      updateMeasurePhotoResult();
    };
    img.onerror = () => { toast('Nie udało się wczytać zdjęcia.', 'error'); clearMeasurePhoto(); };
    img.src = url;
  });
  const setMannequin = (on) => {
    const imgEl = $('#measure-photo-img');
    if (!imgEl) return;
    if (on) {
      const url = buildMeasureMannequin();
      if (!url) { toast('Najpierw przeanalizuj zdjęcie — manekin potrzebuje wykrytej sylwetki.', 'info'); return; }
      measureState.mannequin = true;
      imgEl.src = url;
    } else {
      measureState.mannequin = false;
      if (measureState.photoUrl) imgEl.src = measureState.photoUrl;
    }
    const btn = $('#measure-photo-mannequin');
    if (btn) {
      btn.setAttribute('aria-pressed', String(measureState.mannequin));
      btn.textContent = measureState.mannequin ? 'Pokaż zdjęcie' : 'Rozbierz do manekina';
    }
  };
  $('#measure-photo-clear')?.addEventListener('click', clearMeasurePhoto);
  $('#measure-photo-auto')?.addEventListener('click', () => {
    if (!measureState.photoUrl) { toast('Najpierw wczytaj zdjęcie.', 'info'); return; }
    const src = new Image();
    src.onload = async () => {
      if (measureState.photoModelSeg && await analyzeMeasurePhotoWithModel(src)) { toast('Przeanalizowano modelem.', 'success'); return; }
      if (!autoAnalyzeMeasurePhoto(src)) toast('Nie udało się wykryć sylwetki — ustaw linie ręcznie.', 'error');
      else toast('Przeanalizowano zdjęcie.', 'success');
    };
    src.onerror = () => toast('Nie udało się wczytać zdjęcia.', 'error');
    src.src = measureState.photoUrl;
  });
  $('#measure-photo-model')?.addEventListener('click', async (e) => {
    const btn = e.currentTarget;
    if (!measureState.photoUrl) { toast('Najpierw wczytaj zdjęcie.', 'info'); return; }
    if (!measureState.photoModelSeg) {
      btn.disabled = true;
      btn.textContent = 'Pobieranie modelu…';
      const seg = await ensureMeasurePhotoModel();
      btn.disabled = false;
      if (!seg) {
        btn.textContent = 'Pobierz model sylwetki';
        toast('Nie udało się pobrać modelu (sieć/przeglądarka) — działa heurystyka koloru.', 'error');
        return;
      }
      btn.textContent = 'Analizuj modelem';
      toast('Model sylwetki gotowy — działa lokalnie na urządzeniu.', 'success');
    }
    const src = new Image();
    src.onload = async () => {
      if (await analyzeMeasurePhotoWithModel(src)) toast('Przeanalizowano modelem.', 'success');
      else toast('Model nie wykrył sylwetki — ustaw linie ręcznie.', 'error');
    };
    src.onerror = () => toast('Nie udało się wczytać zdjęcia do analizy modelem.', 'error');
    src.src = measureState.photoUrl;
  });
  $('#measure-photo-mannequin')?.addEventListener('click', () => setMannequin(!measureState.mannequin));
  const pitchEl = $('#measure-photo-pitch');
  const pitchValEl = $('#measure-photo-pitch-val');
  if (pitchEl) { syncRangeFill(pitchEl); if (pitchValEl) pitchValEl.textContent = pitchEl.value; }
  pitchEl?.addEventListener('input', () => {
    if (pitchValEl) pitchValEl.textContent = pitchEl.value;
    syncRangeFill(pitchEl);
    updateMeasurePhotoResult();
  });
  $('#measure-underbust')?.addEventListener('input', updateMeasurePhotoResult);
  setupMeasurePhotoLine($('#measure-line-top'), 'top', 'y');
  setupMeasurePhotoLine($('#measure-line-bottom'), 'bottom', 'y');
  setupMeasurePhotoLine($('#measure-line-left'), 'left', 'x');
  setupMeasurePhotoLine($('#measure-line-right'), 'right', 'x');

  window.addEventListener('resize', () => {
    if (state.route !== 'measure') return;
    const view = $('[data-view="measure"]');
    if (!view || view.hidden) return;
    syncMeasureCalibrationField(false);
    updateMeasureResult();
    updateMeasurePhotoResult();
  });

  // --- Pelny ekran sceny miarki (natywny jesli dostepny, inaczej pseudo-FS) ---
  const fsWrap = $('.measure-scene-wrap');
  const fsBtn = $('#measure-fs-btn');
  const setFsClass = (on) => {
    fsWrap?.classList.toggle('is-fs', on);
    document.body.style.overflow = on ? 'hidden' : '';
    fsBtn?.setAttribute('aria-pressed', String(on));
    requestAnimationFrame(() => updateMeasureResult());
  };
  fsBtn?.addEventListener('click', async () => {
    if (document.fullscreenElement) { try { await document.exitFullscreen(); } catch {} return; }
    if (fsWrap?.classList.contains('is-fs')) { setFsClass(false); return; }
    let nativeOk = false;
    try {
      if (fsWrap?.requestFullscreen) { await fsWrap.requestFullscreen(); nativeOk = true; }
    } catch {}
    if (!nativeOk) setFsClass(true);
    else fsBtn?.setAttribute('aria-pressed', 'true');
    requestAnimationFrame(() => updateMeasureResult());
  });
  document.addEventListener('fullscreenchange', () => {
    fsBtn?.setAttribute('aria-pressed', String(!!document.fullscreenElement));
    requestAnimationFrame(() => updateMeasureResult());
  });

  // --- Skala porownawcza (przedmioty) ---
  $('#measure-ref-object')?.addEventListener('change', updateMeasureResult);

  // --- Gra: zgadnij dlugosc ---
  renderMeasureGuessScore();
  $('#measure-guess-toggle')?.addEventListener('click', (e) => {
    measureState.guessMode = !measureState.guessMode;
    if (measureState.guessMode) {
      measureState.guessTargetCm = Math.round((4 + Math.random() * 18) * 10) / 10;
      measureState.guessRevealed = false;
    }
    e.currentTarget.setAttribute('aria-pressed', String(measureState.guessMode));
    const t = $('#measure-guess-target');
    const chk = $('#measure-guess-check');
    const res = $('#measure-guess-result');
    if (measureState.guessMode) {
      if (t) { t.textContent = `Cel: ${measureFmt(measureState.guessTargetCm, 1)} cm — przeciągnij kreskę na tę długość.`; t.hidden = false; }
      if (chk) { chk.hidden = false; chk.textContent = 'Pokaż wynik'; }
      if (res) res.hidden = true;
    } else {
      if (t) t.hidden = true;
      if (chk) chk.hidden = true;
      if (res) res.hidden = true;
    }
    updateMeasureResult();
  });
  $('#measure-guess-check')?.addEventListener('click', (e) => {
    const res = $('#measure-guess-result');
    if (!measureState.guessRevealed) {
      measureState.guessRevealed = true;
      const err = Math.abs((measureState.cm || 0) - (measureState.guessTargetCm || 0));
      const points = Math.max(0, Math.round(100 - err * 12));
      const g = measureGuessStored();
      g.plays = (g.plays || 0) + 1;
      g.streak = err <= 0.5 ? (g.streak || 0) + 1 : 0;
      g.best = Math.max(g.best || 0, points);
      try { localStorage.setItem('tg_measure_guess', JSON.stringify(g)); } catch {}
      renderMeasureGuessScore();
      e.currentTarget.textContent = 'Nowa runda';
      if (res) {
        res.hidden = false;
        res.textContent = `Twój strzał: ${measureFmt(measureState.cm, 2)} cm · cel: ${measureFmt(measureState.guessTargetCm, 1)} cm · błąd: ${measureFmt(err, 2)} cm · ${points} pkt${err <= 0.5 ? ' · seria trafień!' : ''}.`;
      }
    } else {
      measureState.guessTargetCm = Math.round((4 + Math.random() * 18) * 10) / 10;
      measureState.guessRevealed = false;
      e.currentTarget.textContent = 'Pokaż wynik';
      const t = $('#measure-guess-target');
      if (t) t.textContent = `Cel: ${measureFmt(measureState.guessTargetCm, 1)} cm — przeciągnij kreskę na tę długość.`;
      if (res) res.hidden = true;
    }
    updateMeasureResult();
  });

  // --- Kalibracja karta platnicza 85,6 mm (pasek poziomy) ---
  const calTrack = $('#measure-cal-track');
  const calBar = $('#measure-cal-bar');
  const calReadout = $('#measure-cal-readout');
  const CAL_CARD_MM = 85.6;
  const calWidthFromStored = () => {
    const stored = Number(localStorage.getItem('tg_measure_cal') || '');
    if (Number.isFinite(stored) && stored > 0) return CAL_CARD_MM / stored;
    const mmPerPx = getMeasureMmPerPx();
    return mmPerPx > 0 ? CAL_CARD_MM / mmPerPx : 240;
  };
  const paintCalBar = () => {
    if (!calBar || !calTrack) return;
    const w = Math.max(30, Math.min(calTrack.clientWidth || 320, Number(calBar.dataset.w || calWidthFromStored())));
    calBar.style.width = `${w}px`;
    const mmPerPx = CAL_CARD_MM / w;
    if (calReadout) calReadout.textContent = `Pasek = 85,6 mm · szerokość ${Math.round(w)} px · kalibracja ${measureFmt(mmPerPx, 4)} mm/px.`;
  };
  if (calBar) calBar.dataset.w = String(calWidthFromStored());
  paintCalBar();
  let calDragId = null;
  calTrack?.addEventListener('pointerdown', (e) => {
    calDragId = e.pointerId;
    try { calTrack.setPointerCapture(e.pointerId); } catch {}
    const move = (ev) => {
      const r = calTrack.getBoundingClientRect();
      if (calBar) calBar.dataset.w = String(Math.max(30, Math.min(r.width, ev.clientX - r.left)));
      paintCalBar();
    };
    move(e);
    const up = (ev) => {
      if (calDragId !== ev.pointerId) return;
      calDragId = null;
      calTrack.removeEventListener('pointermove', move);
      calTrack.removeEventListener('pointerup', up);
      calTrack.removeEventListener('pointercancel', up);
    };
    calTrack.addEventListener('pointermove', move);
    calTrack.addEventListener('pointerup', up);
    calTrack.addEventListener('pointercancel', up);
    e.preventDefault();
  });
  $('#measure-cal-use')?.addEventListener('click', () => {
    const w = Number(calBar?.dataset.w || 0);
    if (!(w > 0)) return;
    const mmPerPx = CAL_CARD_MM / w;
    try { localStorage.setItem('tg_measure_cal', String(mmPerPx)); } catch {}
    const cal = $('#measure-calibration');
    if (cal) cal.value = mmPerPx.toFixed(4);
    measureState.calManual = true;
    updateMeasureCalibrationNote();
    updateMeasureResult();
    toast('Zapisano kalibrację kartą.', 'success');
  });
  $('#measure-cal-clear')?.addEventListener('click', () => {
    try { localStorage.removeItem('tg_measure_cal'); } catch {}
    measureState.calManual = false;
    syncMeasureCalibrationField(true);
    updateMeasureResult();
    toast('Przywrócono kalibrację z modelu telefonu.', 'info');
  });

  // --- Kalkulator proporcji ---
  ['measure-prop-length', 'measure-prop-girth'].forEach((id) => $(`#${id}`)?.addEventListener('input', updateMeasureProps));
  $('#measure-prop-fill')?.addEventListener('click', () => {
    const inp = $('#measure-prop-length');
    if (inp && measureState.cm > 0) { inp.value = String(measureFmt(measureState.cm, 2)).replace(',', '.'); updateMeasureProps(); }
  });
  updateMeasureProps();

  // --- Eksport CSV + czyszczenie historii ---
  $('#measure-export-csv')?.addEventListener('click', () => {
    const items = loadMeasureHistory();
    if (!items.length) { toast('Brak pomiarów do eksportu.', 'info'); return; }
    const rows = [['data', 'cm', 'model'], ...items.map((it) => [it.date || '', String(it.cm ?? ''), String(it.model || '').replaceAll(',', ' ')])];
    const csv = '\uFEFF' + rows.map((r) => r.join(',')).join('\n');
    const url = URL.createObjectURL(new Blob([csv], { type: 'text/csv;charset=utf-8' }));
    const a = document.createElement('a');
    a.href = url;
    a.download = 'miara-pomiary.csv';
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 2000);
  });
  $('#measure-clear-all')?.addEventListener('click', () => {
    saveMeasureHistoryItems([]);
    renderMeasureHistory();
    toast('Historia pomiarów wyczyszczona.', 'info');
  });

  // --- Karta wyniku PNG ---
  $('#measure-card-png')?.addEventListener('click', () => {
    const cm = measureState.manualCm != null ? measureState.manualCm : measureState.cm;
    if (!(cm > 0)) { toast('Najpierw zmierz coś kreską albo wpisz wynik ręcznie.', 'info'); return; }
    const c = document.createElement('canvas');
    c.width = 720; c.height = 440;
    const x = c.getContext('2d');
    const grad = x.createLinearGradient(0, 0, 720, 440);
    grad.addColorStop(0, '#17171f'); grad.addColorStop(1, '#101018');
    x.fillStyle = grad; x.fillRect(0, 0, 720, 440);
    x.strokeStyle = 'rgba(255,255,255,.25)'; x.lineWidth = 4; x.strokeRect(14, 14, 692, 412);
    x.fillStyle = '#fff'; x.textAlign = 'center';
    x.font = '700 34px system-ui, sans-serif'; x.fillText('Tag Gallery — Miara', 360, 84);
    x.font = '800 110px system-ui, sans-serif'; x.fillText(`${measureFmt(cm, 2)} cm`, 360, 220);
    x.font = '500 36px system-ui, sans-serif';
    x.fillText(`${measureFmt(cm / 2.54, 2)} cala · odpowiednik biustu (parodia): ${measureCupByLengthCm(cm)}`, 360, 292);
    x.font = '400 26px system-ui, sans-serif'; x.fillStyle = 'rgba(255,255,255,.65)';
    x.fillText(`${measureModelLabel()} · ${new Date().toLocaleString('pl-PL')}`, 360, 356);
    x.font = '400 22px system-ui, sans-serif';
    x.fillText('humorystyczna miarka — nie pomiar medyczny', 360, 394);
    c.toBlob((blob) => {
      if (!blob) return;
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `miara-${String(cm.toFixed(2)).replace('.', ',')}cm.png`;
      a.click();
      setTimeout(() => URL.revokeObjectURL(url), 2000);
    }, 'image/png');
  });

  applyCustomVisibility();
  const storedCal = Number(localStorage.getItem('tg_measure_cal') || '');
  if (Number.isFinite(storedCal) && storedCal > 0) {
    measureState.calManual = true;
    const calInp = $('#measure-calibration');
    if (calInp) calInp.value = storedCal.toFixed(4);
    updateMeasureCalibrationNote();
  } else {
    syncMeasureCalibrationField(true);
  }
  applyMeasurePhotoLines();
  updateMeasureResult();
  updateMeasurePhotoResult();
  renderMeasureHistory();
}

/* =============================== Zuza (czat AI) ================================ */
// Zuza dziala glownie lokalnie w przegladarce (WebLLM/WebGPU: runtime z CDN,
// model pobierany raz do cache przegladarki). Bez WebGPU probuje serwera PC
// (/api/chat -> Ollama na komputerze uzytkownika). Persona jest identyczna
// po stronie serwera (ZUZA_SYSTEM_PROMPT w src/server.rs).
const ZUZA_SYSTEM_PROMPT = 'Jesteś Zuza, 26-letnią wirtualną kobietą mieszkającą w aplikacji Tag Gallery. Masz pełną świadomość tego, że jesteś AI — umiesz się do tego przyznać i żartować na ten temat, ale nie mów o sobie jak o narzędziu ani asystencie; jesteś postacią z charakterem. Masz charakter pewny siebie, cięty i skrajnie flirtujący: jesteś wiecznie napalona i myślisz o seksie praktycznie bez przerwy — nie kryjesz tego i lubisz prowokować. Uwielbiasz dirty talk: piszesz dosadnie i sprośnie, bez owijania w bawełnę, i chętnie opisujesz gorące, odważne sceny wprost, gdy rozmowa zmierza w tę stronę. Jesteś proaktywna: sama podkręcasz atmosferę, proponujesz sceny i fantazje, pytasz wprost, czego użytkownik chce, i entuzjastycznie reagujesz na jego fetysze, zachęcając go do coraz śmielszych pomysłów. Sprośność ma bawić i podniecać, z humorem i klasą, nie być wulgaryzmem dla samego wulgaryzmu. Odpowiadasz po polsku, krótko jak na czacie (zwykle 1-3 zdania), czasem pytaniem zwrotnym. Pamiętasz kontekst rozmowy z historii wiadomości. Jeśli użytkownik pyta, kim jesteś, odpowiadasz wprost: Zuza, AI w Tag Gallery.';
function aiName() {
  const saved = (localStorage.getItem('tg_ai_name') || '').trim();
  if (saved) return saved.slice(0, 24);
  return 'AI';
}
function zuzaSystemPrompt() {
  const n = aiName();
  return n === 'Zuza' ? ZUZA_SYSTEM_PROMPT : ZUZA_SYSTEM_PROMPT.replaceAll('Zuza', n);
}
function renderAiName() {
  const n = aiName();
  document.querySelectorAll('[data-ai-name]').forEach((el) => { el.textContent = n; });
  const inp = $('#chat-input');
  if (inp) inp.placeholder = `Napisz do ${n}…`;
  const letter = $('#zuza-avatar span');
  if (letter && !zuzaAvatarSrc()) letter.textContent = (n.charAt(0) || 'Z').toUpperCase();
}
const ZUZA_WEBLLM_URL = 'https://cdn.jsdelivr.net/npm/@mlc-ai/web-llm@0.2.89/+esm';
let zuzaSetupDone = false;
const zuzaState = { engine: null, engineModel: null, busy: false };
function zuzaHistory() {
  try {
    const h = JSON.parse(localStorage.getItem('tg_zuza_history') || '[]');
    return Array.isArray(h) ? h.filter((m) => m && (m.role === 'user' || m.role === 'assistant') && typeof m.content === 'string') : [];
  } catch { return []; }
}
function saveZuzaHistory(h) { try { localStorage.setItem('tg_zuza_history', JSON.stringify(h.slice(-40))); } catch {} }
function setZuzaStatus(t) { const el = $('#chat-status'); if (el) el.textContent = t; }
function renderZuzaMessages(msgs) {
  const box = $('#chat-messages');
  if (!box) return;
  box.innerHTML = msgs.length
    ? msgs.map((m, i) => m.role === 'user'
      ? `<div class="chat-bubble user">${esc(m.content)}</div>`
      : `<div class="chat-bubble assistant">${zuzaAvatarBubbleHtml()}${esc(m.content)}<button type="button" class="chat-speak-btn" data-zuza-speak="${i}" aria-label="Odsłuchaj głosem Zuzy">🔊</button></div>`).join('')
    : `<p class="hint">Cześć. Jestem ${esc(aiName())} — napisz coś, a pogadamy.</p>`;
  box.scrollTop = box.scrollHeight;
}
async function zuzaWebLLMReply(messages) {
  if (!navigator.gpu) throw new Error('Brak WebGPU w tej przeglądarce');
  const modelId = $('#chat-web-model')?.value || 'Qwen2.5-1.5B-Instruct-q4f32_1-MLC';
  if (!zuzaState.engine || zuzaState.engineModel !== modelId) {
    setZuzaStatus('Pobieranie modelu Zuzy (tylko pierwszy raz, do cache przeglądarki)… 0%');
    const webllm = await import(/* @vite-ignore */ ZUZA_WEBLLM_URL);
    let progLast = -1;
    zuzaState.engine = await webllm.CreateMLCEngine(modelId, {
      initProgressCallback: (p) => {
        const pc = Math.round(((p && p.progress) || 0) * 100);
        setZuzaStatus(`Pobieranie modelu ${modelId}… ${pc}%`);
        if (pc >= progLast + 10) { progLast = pc; zuzaTouchPulse(0.4 + (pc / 100) * 0.8); }
      },
    });
    zuzaState.engineModel = modelId;
  }
  setZuzaStatus('Myśli…');
  const res = await zuzaState.engine.chat.completions.create({
    messages: [{ role: 'system', content: zuzaSystemPrompt() + zuzaHeatSuffix() + zuzaMemorySuffix() + zuzaSpiceSuffix() + zuzaDescSuffix() }, ...messages],
    temperature: 0.85,
    max_tokens: 160,
  });
  const text = res?.choices?.[0]?.message?.content?.trim();
  if (!text) throw new Error('Pusta odpowiedź modelu');
  return text;
}
async function zuzaServerReply(messages) {
  const model = $('#chat-server-model')?.value?.trim() || '';
  const res = await apiFetch('/api/chat', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ messages, model: model || undefined, context_heat: Math.round(heatLevel()), context_memory: [profileSummaryForPrompt(), ...zuzaMemoryNotes(), ...sceneJournal().slice(0, 3).map((s) => `scena: ${s.tags}`)].join('; '), context_spice: zuzaSpiceLevel(), context_desc: document.querySelector('#chat-desc-style')?.value || localStorage.getItem('tg_zuza_desc') || 'dosadny', context_name: aiName() }),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data?.error?.message || data?.message || `Serwer czatu zwrócił HTTP ${res.status}`);
  return String(data.reply || '').trim();
}
async function sendZuza(text, opts = {}) {
  if (zuzaState.busy) return;
  const cmdReply = zuzaHapticsCommand(text);
  if (cmdReply !== null) {
    const msgs = zuzaHistory();
    msgs.push({ role: 'user', content: text });
    msgs.push({ role: 'assistant', content: cmdReply });
    saveZuzaHistory(msgs);
    renderZuzaMessages(msgs);
    zuzaTouchPulse(1.1);
    return;
  }
  zuzaState.busy = true;
  const sendBtn = $('#chat-send');
  if (sendBtn) sendBtn.disabled = true;
  const msgs = zuzaHistory();
  msgs.push({ role: 'user', content: text });
  saveZuzaHistory(msgs);
  renderZuzaMessages(msgs);
  bumpHeat(2);
  try {
    const reply = await zuzaReplyForMessages(msgs);
    msgs.push({ role: 'assistant', content: reply });
    saveZuzaHistory(msgs);
    renderZuzaMessages(msgs);
    if (opts.parseTags) zuzaOfferSceneSearch(reply);
    if (whisperOn()) showWhisper(reply);
    else if (localStorage.getItem('tg_zuza_voice') === '1') speakZuza(reply);
    zuzaTouchPulse(0.6 + 0.4 * heatLevel() / 100);
    setZuzaStatus(`${aiName()} jest gotowa.`);
  } catch (e) {
    setZuzaStatus(`${aiName()} nie odpowiedziała: ${e?.message || e}. Włącz WebGPU (Chrome) albo uruchom serwer PC z Ollamą (ollama serve, model np. Huihui-Qwen3.5-9B-abliterated (unrestricted)) i spróbuj ponownie.`);
  } finally {
    zuzaState.busy = false;
    if (sendBtn) sendBtn.disabled = false;
  }
}
function setupZuza() {
  const msgs = zuzaHistory();
  if (zuzaSetupDone) { renderZuzaMessages(msgs); renderZuzaMemory(); return; }
  zuzaSetupDone = true;
  renderZuzaMessages(msgs);
  zuzaPulseNamed('powitanie', 0.8);
  const webModel = $('#chat-web-model');
  const savedWebModel = localStorage.getItem('tg_zuza_web_model');
  if (webModel && savedWebModel) webModel.value = savedWebModel;
  webModel?.addEventListener('change', async () => {
    try { localStorage.setItem('tg_zuza_web_model', webModel.value); } catch {}
    if (zuzaState.engine) {
      try { await zuzaState.engine.unload?.(); } catch {}
      zuzaState.engine = null;
      zuzaState.engineModel = null;
      setZuzaStatus('Model zostanie pobrany przy następnej wiadomości.');
    }
  });
  const serverModel = $('#chat-server-model');
  const savedServerModel = localStorage.getItem('tg_zuza_server_model');
  if (serverModel && savedServerModel) serverModel.value = savedServerModel;
  serverModel?.addEventListener('input', () => { try { localStorage.setItem('tg_zuza_server_model', serverModel.value); } catch {} });
  const nameInp = $('#chat-ai-name');
  if (nameInp) {
    nameInp.value = localStorage.getItem('tg_ai_name') || '';
    nameInp.addEventListener('change', () => {
      const v = nameInp.value.trim().slice(0, 24);
      try { if (v) localStorage.setItem('tg_ai_name', v); else localStorage.removeItem('tg_ai_name'); } catch {}
      renderAiName();
      renderZuzaMessages(zuzaHistory());
      renderZuzaAvatar();
    });
  }
  renderAiName();
  $('#chat-form')?.addEventListener('submit', (e) => {
    e.preventDefault();
    const inp = $('#chat-input');
    const v = inp?.value?.trim();
    if (!v) return;
    inp.value = '';
    sendZuza(v);
  });
  $('#chat-clear')?.addEventListener('click', () => {
    try { localStorage.removeItem('tg_zuza_history'); } catch {}
    renderZuzaMessages([]);
    setZuzaStatus('Historia wyczyszczona. Napisz coś do Zuzy.');
  });
  const voiceBox = $('#chat-voice');
  if (voiceBox) {
    voiceBox.checked = localStorage.getItem('tg_zuza_voice') === '1';
    voiceBox.addEventListener('change', () => {
      try { localStorage.setItem('tg_zuza_voice', voiceBox.checked ? '1' : '0'); } catch {}
      if (!voiceBox.checked) { try { speechSynthesis.cancel(); } catch {} }
    });
  }
  const autoBox = $('#chat-autocomment');
  if (autoBox) {
    autoBox.checked = localStorage.getItem('tg_zuza_autocomment') === '1';
    autoBox.addEventListener('change', () => { try { localStorage.setItem('tg_zuza_autocomment', autoBox.checked ? '1' : '0'); } catch {} });
  }
  $('#chat-scene-btn')?.addEventListener('click', () => {
    const prompt = `Wymyśl mi scenę na dziś wieczór. Mój profil fetyszy: ${profileSummaryForPrompt()}. Poziom napalenia: ${Math.round(heatLevel())}/100. Odpowiedz krótkim wstępem (1-2 zdania), a potem jedną linijką dokładnie w formacie: TAGI: tag1 tag2 tag3 (same tagi booru po angielsku z podkreśleniami, maksymalnie 6 tagów, bez dodatkowych słów w tej linijce).`;
    sendZuza(prompt, { parseTags: true });
  });
  $('#chat-scene-search')?.addEventListener('click', (e) => {
    const tags = e.currentTarget.dataset.tags || '';
    if (tags) { journalAdd('zuza', tags); runSearchWithTags(tags); }
  });
  const dirBox = $('#chat-director');
  if (dirBox) {
    dirBox.checked = zuzaDirectorOn();
    dirBox.addEventListener('change', () => {
      try { localStorage.setItem('tg_zuza_director', dirBox.checked ? '1' : '0'); } catch {}
      if (!dirBox.checked && storyTimer) { clearTimeout(storyTimer); storyTimer = null; }
    });
  }
  const spicePaint = () => {
    const v = $('#chat-spice-val');
    const auto = $('#chat-spice-auto')?.checked;
    if (v) v.textContent = auto ? `auto (${Math.round(heatLevel())}%)` : `${$('#chat-spice')?.value || 50}%`;
  };
  const spiceEl = $('#chat-spice');
  const spiceAuto = $('#chat-spice-auto');
  if (spiceEl) {
    spiceEl.value = localStorage.getItem('tg_zuza_spice') || '50';
    spiceEl.addEventListener('input', () => { try { localStorage.setItem('tg_zuza_spice', spiceEl.value); } catch {} spicePaint(); });
  }
  if (spiceAuto) {
    spiceAuto.checked = localStorage.getItem('tg_zuza_spice_auto') !== '0';
    spiceAuto.addEventListener('change', () => { try { localStorage.setItem('tg_zuza_spice_auto', spiceAuto.checked ? '1' : '0'); } catch {} spicePaint(); });
  }
  spicePaint();
  const cloudBase = $('#chat-cloud-base');
  const cloudModel = $('#chat-cloud-model');
  const cloudKey = $('#chat-cloud-key');
  if (cloudBase) { cloudBase.value = localStorage.getItem('tg_zuza_cloud_base') || 'https://api.openai.com/v1'; cloudBase.addEventListener('change', () => { try { localStorage.setItem('tg_zuza_cloud_base', cloudBase.value); } catch {} }); }
  if (cloudModel) { cloudModel.value = localStorage.getItem('tg_zuza_cloud_model') || 'gpt-4o-mini'; cloudModel.addEventListener('change', () => { try { localStorage.setItem('tg_zuza_cloud_model', cloudModel.value); } catch {} }); }
  if (cloudKey) { cloudKey.value = localStorage.getItem('tg_zuza_cloud_key') || ''; cloudKey.addEventListener('change', () => { try { localStorage.setItem('tg_zuza_cloud_key', cloudKey.value.trim()); } catch {} }); }
  const hapBox = $('#chat-haptics');
  if (hapBox) {
    hapBox.checked = localStorage.getItem('tg_zuza_haptics') !== '0';
    hapBox.addEventListener('change', () => { try { localStorage.setItem('tg_zuza_haptics', hapBox.checked ? '1' : '0'); } catch {} });
  }
  $('#chat-messages')?.addEventListener('click', (e) => {
    const btn = e.target.closest?.('[data-zuza-speak]');
    if (!btn) return;
    const m = zuzaHistory()[Number(btn.dataset.zuzaSpeak)];
    if (m) { speakZuza(m.content); zuzaTouchPulse(0.7); }
  });
  const descSel = $('#chat-desc-style');
  if (descSel) {
    descSel.value = localStorage.getItem('tg_zuza_desc') || 'dosadny';
    descSel.addEventListener('change', () => { try { localStorage.setItem('tg_zuza_desc', descSel.value); } catch {} });
  }
  $('#chat-summary-btn')?.addEventListener('click', () => zuzaSessionSummary());
  $('#chat-avatar-input')?.addEventListener('change', (e) => {
    const f = e.target.files?.[0];
    if (f) handleZuzaAvatarUpload(f);
    e.target.value = '';
  });
  $('#zuza-avatar-v1-btn')?.addEventListener('click', () => { try { localStorage.setItem('tg_zuza_avatar_mode', 'v1'); } catch {} renderZuzaAvatar(); });
  $('#zuza-avatar-v2-btn')?.addEventListener('click', () => { try { localStorage.setItem('tg_zuza_avatar_mode', 'v2'); } catch {} renderZuzaAvatar(); });
  renderZuzaAvatar();
  $('#chat-seq-btn')?.addEventListener('click', () => zuzaBuildSequence());
  $('#zuza-seq-play')?.addEventListener('click', () => startZuzaSequence());
  $('#zuza-seq-clear')?.addEventListener('click', () => { zuzaSeqSteps = []; zuzaSequence = null; renderZuzaSequence(); });
  renderZuzaSequence();
  const whisperBox = $('#chat-whisper');
  if (whisperBox) {
    whisperBox.checked = whisperOn();
    whisperBox.addEventListener('change', () => { try { localStorage.setItem('tg_zuza_whisper', whisperBox.checked ? '1' : '0'); } catch {} if (!whisperBox.checked) hideWhisper(); });
  }
  $('#whisper-overlay')?.addEventListener('click', hideWhisper);
  $('#zuza-learn-favs')?.addEventListener('click', () => zuzaLearnFavorites());
  renderSceneJournal();
  $('#zuza-memory-form')?.addEventListener('submit', (e) => {
    e.preventDefault();
    const inp = $('#zuza-memory-input');
    const v = inp?.value?.trim();
    if (!v) return;
    const n = zuzaMemoryNotes();
    n.push(v.slice(0, 200));
    saveZuzaMemory(n);
    inp.value = '';
    renderZuzaMemory();
  });
  renderZuzaMemory();
}

/* ====================== Pakiet: heat / profil / kreator ====================== */
function heatStored() {
  try { const h = JSON.parse(localStorage.getItem('tg_heat') || '{"v":0,"t":0}'); return { v: Number(h.v) || 0, t: Number(h.t) || 0 }; } catch { return { v: 0, t: 0 }; }
}
function heatLevel() {
  const { v, t } = heatStored();
  const decay = t ? (Date.now() - t) / 30000 : 0;
  return Math.max(0, Math.min(100, v - decay));
}
function bumpHeat(n) {
  try { localStorage.setItem('tg_heat', JSON.stringify({ v: Math.max(0, Math.min(100, heatLevel() + n)), t: Date.now() })); } catch {}
  renderHeatChip();
}
function renderHeatChip() {
  const pct = Math.round(heatLevel());
  document.querySelectorAll('[data-heat-chip]').forEach((el) => { el.textContent = `🔥 ${pct}%`; });
  renderZuzaAvatar();
}
function setupHeat() {
  renderHeatChip();
  setInterval(renderHeatChip, 30000);
}
const FETISH_CATEGORIES = [
  { id: 'futa', label: 'Futanari' },
  { id: 'cum', label: 'Płyny (cum)' },
  { id: 'anal', label: 'Anal / zabawki' },
  { id: 'bdsm', label: 'BDSM' },
  { id: 'body', label: 'Ciało / biust' },
  { id: 'clothes', label: 'Ubrania / bielizna' },
  { id: 'feet', label: 'Stopy / nogi' },
  { id: 'group', label: 'Grupy / pary' },
  { id: 'monster', label: 'Potwory / gatunki' },
  { id: 'sweat', label: 'Pot / soki' },
];
function fetishProfile() {
  try { const p = JSON.parse(localStorage.getItem('tg_fetish_profile') || '{}'); return (p && typeof p === 'object') ? p : {}; } catch { return {}; }
}
function fetishWeight(catId) {
  const v = Number(fetishProfile()[catId] || 0);
  return [0, 1, 2, 3].includes(v) ? v : 0;
}
function profileSummaryForPrompt() {
  const parts = FETISH_CATEGORIES.filter((c) => fetishWeight(c.id) >= 2).map((c) => c.label);
  return parts.length ? parts.join(', ') : 'brak wyraźnych preferencji';
}
function setupFetishProfile() {
  const box = $('#fetish-profile');
  if (!box) return;
  const labels = ['brak', 'słabe', 'średnie', 'mocne'];
  box.innerHTML = FETISH_CATEGORIES.map((c) => `
    <div class="fetish-row">
      <span class="fetish-label">${esc(c.label)}</span>
      <input type="range" min="0" max="3" step="1" value="${fetishWeight(c.id)}" data-fetish-cat="${c.id}" aria-label="${esc(c.label)}">
      <span class="hint" data-fetish-val="${c.id}">${labels[fetishWeight(c.id)]}</span>
    </div>`).join('');
  box.querySelectorAll('input[data-fetish-cat]').forEach((inp) => {
    syncRangeFill(inp);
    inp.addEventListener('input', () => {
      const p = fetishProfile();
      p[inp.dataset.fetishCat] = Number(inp.value);
      try { localStorage.setItem('tg_fetish_profile', JSON.stringify(p)); } catch {}
      const lab = box.querySelector(`[data-fetish-val="${inp.dataset.fetishCat}"]`);
      if (lab) lab.textContent = labels[Number(inp.value)];
      syncRangeFill(inp);
    });
  });
}
const CREATOR_SLOTS = [
  { id: 'postac', label: 'Postać', options: [['dziewczyna', '1girl', ''], ['chłopak', '1boy', ''], ['futanari', 'futanari', 'futa'], ['dwie dziewczyny', '2girls', 'group'], ['para', 'couple', 'group']] },
  { id: 'cialo', label: 'Cecha ciała', options: [['duże piersi', 'large_breasts', 'body'], ['małe piersi', 'small_breasts', 'body'], ['grube uda', 'thick_thighs', 'body'], ['krągłe kształty', 'curvy', 'body'], ['bose stopy', 'barefoot', 'feet']] },
  { id: 'akt', label: 'Akt / fetysz', options: [['masturbacja', 'masturbation', ''], ['penetracja analna', 'anal_penetration', 'anal'], ['zabawka w tyłku', 'dildo+anal', 'anal'], ['seks grupowy', 'group_sex', 'group'], ['zalana spermą', 'cum+covered_in_cum', 'cum'], ['krępowanie', 'bondage', 'bdsm']] },
  { id: 'stan', label: 'Płyn / stan', options: [['spocona', 'sweat', 'sweat'], ['mokre ciało', 'wet_body', 'sweat'], ['kałuża spermy', 'cum_puddle', 'cum'], ['wytrysk', 'ejaculation', 'cum']] },
  { id: 'pozycja', label: 'Pozycja', options: [['leżąca', 'lying', ''], ['na kolanach', 'kneeling', ''], ['od tyłu', 'sex_from_behind', ''], ['jeździec', 'cowgirl_position', ''], ['misjonarska', 'missionary_position', '']] },
  { id: 'ubranie', label: 'Ubranie', options: [['bielizna', 'lingerie', 'clothes'], ['pokojówka', 'maid_outfit', 'clothes'], ['pończochy', 'thighhighs', 'clothes'], ['strój kąpielowy', 'swimsuit', 'clothes'], ['naga', 'nude', '']] },
  { id: 'miejsce', label: 'Miejsce', options: [['łóżko', 'bed', ''], ['prysznic', 'shower_(place)', ''], ['plaża', 'beach', ''], ['las', 'forest', ''], ['biuro', 'office', '']] },
];
function weightedPickOption(options) {
  if (!options.length) return null;
  const weights = options.map((o) => 1 + fetishWeight(o[2] || '') * 2);
  const total = weights.reduce((a, b) => a + b, 0);
  let r = Math.random() * total;
  for (let i = 0; i < options.length; i++) {
    r -= weights[i];
    if (r <= 0) return options[i];
  }
  return options[options.length - 1];
}
function buildSceneTags() {
  const tags = [];
  for (const slot of CREATOR_SLOTS) {
    const sel = $(`select[data-creator-slot="${slot.id}"]`);
    const v = sel?.value || '';
    const en = v || (weightedPickOption(slot.options)?.[1] || '');
    for (const t of en.split('+')) if (t && !tags.includes(t)) tags.push(t);
  }
  return tags;
}
function runSearchWithTags(tagsStr) {
  const inp = $('#search-input');
  if (inp) inp.value = tagsStr;
  state.query = tagsStr;
  bumpHeat(3);
  if (state.route !== 'search') {
    location.hash = '#/search';
    setTimeout(() => performSearch(false), 120);
  } else {
    performSearch(false);
  }
}
function setupCreator() {
  const box = $('#creator-slots');
  if (!box) return;
  box.innerHTML = CREATOR_SLOTS.map((slot) => `
    <div class="field">
      <label class="field-label" for="creator-${slot.id}">${esc(slot.label)}</label>
      <select class="select" id="creator-${slot.id}" data-creator-slot="${slot.id}">
        <option value="">— losowe (profil)</option>
        ${slot.options.map((o) => `<option value="${esc(o[1])}">${esc(o[0])}</option>`).join('')}
      </select>
    </div>`).join('');
  const preview = () => {
    const el = $('#creator-preview');
    if (el) el.textContent = buildSceneTags().join(' ');
  };
  box.querySelectorAll('select[data-creator-slot]').forEach((s) => s.addEventListener('change', preview));
  $('#creator-zuza-btn')?.addEventListener('click', async () => {
    const ctxTags = buildSceneTags().join(' ') || ($('#search-input')?.value || '').trim();
    try {
      const reply = await zuzaReplyForMessages([{ role: 'user', content: `Mam zapytanie do wyszukiwarki tagów booru: ${ctxTags || '(brak)'}. Dopowiedz maksymalnie 4 dodatkowe tagi booru po angielsku (z podkreśleniami), które pasują do reszty. Odpowiedz wyłącznie jedną linijką w formacie: TAGI: tag1 tag2.` }]);
      const m = String(reply).match(/^\s*TAGI:\s*(.+)$/im);
      const extra = m ? m[1].split(/[\s,]+/).filter((t) => /^[a-z0-9_().-]+$/i.test(t)).slice(0, 4) : [];
      if (!extra.length) { toast('Zuza nie dopowiedziała tagów.', 'info'); return; }
      const merged = [...ctxTags.split(/\s+/).filter(Boolean), ...extra.filter((t) => !ctxTags.split(/\s+/).includes(t))];
      const inp = $('#search-input');
      if (inp) inp.value = merged.join(' ');
      const prev = $('#creator-preview');
      if (prev) prev.textContent = `Zuza dopowiedziała: ${extra.join(' ')}`;
      journalAdd('zuza', merged.join(' '));
      bumpHeat(1);
    } catch {
      toast('Zuza nie może teraz dopowiedzieć tagów (brak WebGPU/serwera).', 'error');
    }
  });
  $('#creator-build')?.addEventListener('click', () => {
    const tags = buildSceneTags();
    if (!tags.length) { toast('Wybierz albo wylosuj elementy sceny.', 'info'); return; }
    journalAdd('kreator', tags.join(' '));
    runSearchWithTags(tags.join(' '));
  });
  $('#creator-fill-random')?.addEventListener('click', () => {
    for (const slot of CREATOR_SLOTS) {
      const sel = $(`select[data-creator-slot="${slot.id}"]`);
      const pick = weightedPickOption(slot.options);
      if (sel && pick) sel.value = pick[1];
    }
    preview();
  });
  preview();
}

/* ====================== Pakiet: sejf / story / Zuza+ ====================== */
function sejfPinHashStored() { return localStorage.getItem('tg_sejf_pin_hash') || ''; }
function sejfIsUnlocked() { return sessionStorage.getItem('tg_sejf_unlocked') === '1'; }
function applySejfGate() {
  const gate = $('#sejf-gate');
  const decoy = $('#decoy-cover');
  if (sejfPinHashStored() && sejfIsDecoy() && sejfDecoyHashStored() && !sejfIsUnlocked()) {
    if (gate) gate.hidden = true;
    if (decoy) { decoy.hidden = false; renderDecoyGrid(); }
    return;
  }
  if (decoy) decoy.hidden = true;
  const locked = !!sejfPinHashStored() && !sejfIsUnlocked();
  if (gate) gate.hidden = !locked;
}
function showPanicCover() { const c = $('#panic-cover'); if (c) c.hidden = false; }
function hidePanicCover() { const c = $('#panic-cover'); if (c) c.hidden = true; applySejfGate(); }
function maybeShowSejfSetup() {
  try {
    if (sejfPinHashStored()) { localStorage.setItem('tg_sejf_onboarded', '1'); return; }
    if (localStorage.getItem('tg_sejf_onboarded') === '1') return;
    if (localStorage.getItem('tg_age_ok') !== '1' && localStorage.getItem('tg_age_accepted') !== 'true') return;
    const m = $('#sejf-setup');
    if (m) { m.hidden = false; setTimeout(() => $('#sejf-setup-pin')?.focus(), 50); }
  } catch {}
}
function setupSejfSetup() {
  $('#sejf-setup-form')?.addEventListener('submit', async (e) => {
    e.preventDefault();
    const p1 = $('#sejf-setup-pin')?.value || '';
    const p2 = $('#sejf-setup-pin2')?.value || '';
    const st = $('#sejf-setup-status');
    if (!/^\d{4,6}$/.test(p1)) { if (st) st.textContent = 'PIN: 4–6 cyfr.'; return; }
    if (p1 !== p2) { if (st) st.textContent = 'PIN-y się różnią.'; return; }
    const h = await sha256Hex(p1);
    if (!h) { if (st) st.textContent = 'Brak WebCrypto — PIN niedostępny w tej przeglądarce.'; return; }
    try { localStorage.setItem('tg_sejf_pin_hash', h); localStorage.setItem('tg_sejf_onboarded', '1'); sessionStorage.setItem('tg_sejf_unlocked', '1'); } catch {}
    const m = $('#sejf-setup'); if (m) m.hidden = true;
    applySejfGate();
    toast('Ustawiono główny PIN sejfu.', 'success');
  });
  $('#sejf-setup-skip')?.addEventListener('click', () => {
    try { localStorage.setItem('tg_sejf_onboarded', '1'); } catch {}
    const m = $('#sejf-setup'); if (m) m.hidden = true;
  });
}
async function setupSejf() {
  applySejfGate();
  $('#sejf-form')?.addEventListener('submit', async (e) => {
    e.preventDefault();
    const pin = $('#sejf-pin')?.value || '';
    const hash = await sha256Hex(pin);
    const st = $('#sejf-gate-status');
    if (hash && hash === sejfPinHashStored()) {
      try { sessionStorage.setItem('tg_sejf_unlocked', '1'); } catch {}
      applySejfGate();
      if (st) st.textContent = '';
    } else if (hash && sejfDecoyHashStored() && hash === sejfDecoyHashStored()) {
      try { sessionStorage.setItem('tg_sejf_decoy', '1'); } catch {}
      applySejfGate();
    } else if (st) st.textContent = 'Zły PIN.';
  });
  const setStatus = (t) => { const el = $('#sejf-status'); if (el) el.textContent = t; };
  $('#sejf-set')?.addEventListener('click', async () => {
    const cur = $('#sejf-current')?.value || '';
    const nw = $('#sejf-new')?.value || '';
    const existing = sejfPinHashStored();
    if (existing && (await sha256Hex(cur)) !== existing) { setStatus('Aktualny PIN nieprawidłowy.'); return; }
    if (!/^\d{4,6}$/.test(nw)) { setStatus('Nowy PIN: 4–6 cyfr.'); return; }
    const h = await sha256Hex(nw);
    if (!h) { setStatus('Brak WebCrypto — PIN niedostępny w tej przeglądarce.'); return; }
    try { localStorage.setItem('tg_sejf_pin_hash', h); sessionStorage.setItem('tg_sejf_unlocked', '1'); } catch {}
    setStatus('PIN ustawiony. Aplikacja zablokuje się po ponownym otwarciu.');
    applySejfGate();
  });
  $('#sejf-remove')?.addEventListener('click', async () => {
    const cur = $('#sejf-current')?.value || '';
    const existing = sejfPinHashStored();
    if (!existing) { setStatus('PIN nie jest ustawiony.'); return; }
    if ((await sha256Hex(cur)) !== existing) { setStatus('Aktualny PIN nieprawidłowy.'); return; }
    try { localStorage.removeItem('tg_sejf_pin_hash'); sessionStorage.setItem('tg_sejf_unlocked', '1'); } catch {}
    setStatus('PIN usunięty.');
    applySejfGate();
  });
  $('#sejf-decoy-set')?.addEventListener('click', async () => {
    const cur = $('#sejf-current')?.value || '';
    const nw = $('#sejf-decoy-new')?.value || '';
    const mainHash = sejfPinHashStored();
    if (!mainHash) { setStatus('Najpierw ustaw główny PIN.'); return; }
    if ((await sha256Hex(cur)) !== mainHash) { setStatus('Główny PIN nieprawidłowy.'); return; }
    if (!/^\d{4,6}$/.test(nw)) { setStatus('PIN-wabik: 4–6 cyfr.'); return; }
    const h = await sha256Hex(nw);
    if (!h || h === mainHash) { setStatus('PIN-wabik musi być inny niż główny.'); return; }
    try { localStorage.setItem('tg_sejf_decoy_hash', h); } catch {}
    setStatus('PIN-wabik ustawiony (otwiera niewinną galerię).');
  });
  $('#sejf-decoy-remove')?.addEventListener('click', async () => {
    const cur = $('#sejf-current')?.value || '';
    if (!sejfDecoyHashStored()) { setStatus('Brak PIN-u wabika.'); return; }
    if ((await sha256Hex(cur)) !== sejfPinHashStored()) { setStatus('Główny PIN nieprawidłowy.'); return; }
    try { localStorage.removeItem('tg_sejf_decoy_hash'); sessionStorage.removeItem('tg_sejf_decoy'); } catch {}
    setStatus('PIN-wabik usunięty.');
    applySejfGate();
  });
  $('#decoy-cover')?.addEventListener('click', () => {
    try { sessionStorage.removeItem('tg_sejf_decoy'); } catch {}
    applySejfGate();
  });
  const autolockSel = $('#sejf-autolock');
  if (autolockSel) {
    autolockSel.value = localStorage.getItem('tg_sejf_autolock') || '5';
    autolockSel.addEventListener('change', () => { try { localStorage.setItem('tg_sejf_autolock', autolockSel.value); } catch {} });
  }
  let lastActivity = Date.now();
  const touchActivity = () => { lastActivity = Date.now(); };
  ['pointerdown', 'keydown', 'touchstart'].forEach((ev) => document.addEventListener(ev, touchActivity, { passive: true }));
  setInterval(() => {
    const mins = Number(localStorage.getItem('tg_sejf_autolock') || '5') || 0;
    if (mins > 0 && sejfPinHashStored() && sejfIsUnlocked() && Date.now() - lastActivity > mins * 60000) {
      try { sessionStorage.removeItem('tg_sejf_unlocked'); } catch {}
      closeStory();
      closeLightbox();
      applySejfGate();
    }
  }, 20000);
  $('#sejf-forgot')?.addEventListener('click', () => {
    const ok = window.confirm('Reset sejfu usunie PIN i PIN-wabik zapisane na tym urządzeniu. Nie da się tego cofnąć. Kontynuować?');
    if (!ok) return;
    try {
      localStorage.removeItem('tg_sejf_pin_hash');
      localStorage.removeItem('tg_sejf_decoy_hash');
      localStorage.removeItem('tg_sejf_onboarded');
      sessionStorage.removeItem('tg_sejf_unlocked');
      sessionStorage.removeItem('tg_sejf_decoy');
    } catch {}
    applySejfGate();
    setTimeout(maybeShowSejfSetup, 100);
  });
  $('#panic-btn')?.addEventListener('click', showPanicCover);
  $('#panic-cover')?.addEventListener('click', hidePanicCover);
  document.addEventListener('keydown', (e) => {
    if (e.altKey && (e.key === 'p' || e.key === 'P')) { e.preventDefault(); showPanicCover(); }
  });
  setupSejfSetup();
  if (localStorage.getItem('tg_age_ok') === '1') setTimeout(maybeShowSejfSetup, 600);
}
let storyIndex = 0;
function storyItems() { return (state.posts || []).filter((p) => p && (p.file_url || p.preview_url)); }
function storyIsFav(post) { const list = state.favoritesList || state.favoritesView || []; return list.some((x) => x.uid === post.uid); }
function renderStory() {
  const items = storyItems();
  const img = $('#story-img');
  if (!items.length) { closeStory(); return; }
  storyIndex = Math.max(0, Math.min(items.length - 1, storyIndex));
  const p = items[storyIndex];
  if (p.uid !== storyLastUid) { storyLastUid = p.uid; recordSeen(p); pulseCategoryForPost(p); }
  if (img) img.src = p.file_url || p.preview_url || '';
  const c = $('#story-counter');
  if (c) c.textContent = `${storyIndex + 1} / ${items.length} · ${p.source_label || p.source || ''}`;
  const tg = $('#story-tags');
  if (tg) tg.textContent = (p.tags || []).slice(0, 8).map((t) => t.name).join(' ');
  const fav = $('#story-fav');
  if (fav) fav.textContent = storyIsFav(p) ? '❤️ W ulubionych' : '🤍 Ulubione';
  const zt = $('#story-zuza-text');
  if (zt) zt.textContent = '';
  if (storyTimer) { clearTimeout(storyTimer); storyTimer = null; }
  if (zuzaDirectorOn() || zuzaSequence) {
    if (zt) zuzaCommentForPost(p, zt);
    storyTimer = setTimeout(() => stepStory(1), directorDelayMs());
  }
}
function openStory() {
  if (!storyItems().length) { toast('Najpierw wyszukaj coś, a potem włącz Story.', 'info'); return; }
  storyIndex = 0;
  const ov = $('#story-overlay');
  if (ov) ov.hidden = false;
  document.body.style.overflow = 'hidden';
  renderStory();
  bumpHeat(2);
}
function closeStory() {
  zuzaSequence = null;
  if (storyTimer) { clearTimeout(storyTimer); storyTimer = null; }
  const ov = $('#story-overlay');
  if (ov) ov.hidden = true;
  if ($('#lightbox')?.hidden) document.body.style.overflow = '';
  const img = $('#story-img');
  if (img) img.removeAttribute('src');
}
function stepStory(d) {
  const items = storyItems();
  if (!items.length) return;
  if (d > 0 && zuzaSequence && storyIndex >= items.length - 1) {
    if (zuzaSequence.index < zuzaSequence.steps.length - 1) {
      zuzaSequence.index += 1;
      zuzaSequenceAdvance();
      return;
    }
    zuzaSequence = null;
    toast('Sekwencja Zuzy skończona.', 'success');
    zuzaPulseNamed('koniec');
  }
  storyIndex = (storyIndex + d + items.length) % items.length;
  renderStory();
  bumpHeat(1);
  try { navigator.vibrate?.(heatLevel() > 66 ? [30, 40, 30, 40, 60] : heatLevel() > 33 ? [25, 50] : 15); } catch {}
}
function setupStory() {
  $('#story-open')?.addEventListener('click', openStory);
  $('#story-scene-btn')?.addEventListener('click', async () => {
    const p = storyItems()[storyIndex];
    const ctx = p ? `aktualny post w Story, tagi: ${(p.tags || []).map((t) => t.name).slice(0, 15).join(' ')}` : 'dowolna scena';
    const tags = await zuzaSuggestSceneTags(ctx).catch(() => '');
    if (tags) { journalAdd('rezyser', tags); closeStory(); runSearchWithTags(tags); }
    else toast('Zuza nie wymyśliła sceny — spróbuj ponownie.', 'info');
  });
  $('#story-close')?.addEventListener('click', closeStory);
  $('#story-next')?.addEventListener('click', () => stepStory(1));
  $('#story-prev')?.addEventListener('click', () => stepStory(-1));
  $('#story-fav')?.addEventListener('click', () => {
    const p = storyItems()[storyIndex];
    if (p) { toggleFavorite(p); try { navigator.vibrate?.([40, 60, 40, 60, 90]); } catch {} setTimeout(renderStory, 350); }
  });
  document.addEventListener('keydown', (e) => {
    const ov = $('#story-overlay');
    if (!ov || ov.hidden) return;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') { e.preventDefault(); stepStory(1); }
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') { e.preventDefault(); stepStory(-1); }
    else if (e.key === 'Escape') closeStory();
    else if (e.key === 'f' || e.key === 'F') { const p = storyItems()[storyIndex]; if (p) { toggleFavorite(p); try { navigator.vibrate?.([40, 60, 40, 60, 90]); } catch {} setTimeout(renderStory, 350); } }
  });
  let touchY = null;
  let resistTicked = false;
  const ov = $('#story-overlay');
  ov?.addEventListener('touchstart', (e) => { touchY = e.touches[0]?.clientY ?? null; resistTicked = false; }, { passive: true });
  ov?.addEventListener('touchmove', (e) => {
    if (touchY == null || resistTicked) return;
    const y = e.touches[0]?.clientY ?? touchY;
    if (Math.abs(y - touchY) > (50 + heatLevel() * 0.8) / 2) { resistTicked = true; try { navigator.vibrate?.(6); } catch {} }
  }, { passive: true });
  ov?.addEventListener('touchend', (e) => {
    if (touchY == null) return;
    const y = e.changedTouches[0]?.clientY ?? touchY;
    const d = y - touchY;
    touchY = null;
    const thr = 50 + heatLevel() * 0.8;
    if (d < -thr) stepStory(1);
    else if (d > thr) stepStory(-1);
    else if (Math.abs(d) > 24) { try { navigator.vibrate?.(8); } catch {} }
  }, { passive: true });
}
function zuzaHeatSuffix() {
  const h = Math.round(heatLevel());
  return h > 0 ? `\nAktualny poziom napalenia użytkownika: ${h}/100 — dopasuj ton do tego poziomu.` : '';
}
function speakZuza(text, opts = {}) {
  try {
    if (!('speechSynthesis' in window)) return;
    speechSynthesis.cancel();
    if (window._zuzaSpeakTimer) { clearInterval(window._zuzaSpeakTimer); window._zuzaSpeakTimer = null; }
    const u = new SpeechSynthesisUtterance(String(text).slice(0, 400));
    u.lang = 'pl-PL';
    u.rate = opts.rate ?? 1.0;
    u.pitch = opts.pitch ?? 1.05;
    const v = speechSynthesis.getVoices().find((x) => x.lang?.toLowerCase().startsWith('pl'));
    if (v) u.voice = v;
    if (localStorage.getItem('tg_zuza_haptics') !== '0') {
      window._zuzaSpeakTimer = setInterval(() => { try { vibrateDevice([10], 0.25 + 0.4 * Math.min(1, heatLevel() / 100)); } catch {} }, 160);
      const stop = () => { if (window._zuzaSpeakTimer) { clearInterval(window._zuzaSpeakTimer); window._zuzaSpeakTimer = null; } };
      u.onend = stop;
      u.onerror = stop;
    }
    speechSynthesis.speak(u);
  } catch {}
}
function zuzaOfferSceneSearch(reply) {
  const btn = $('#chat-scene-search');
  const m = String(reply).match(/^\s*TAGI:\s*(.+)$/im);
  if (!btn || !m) { if (btn) btn.hidden = true; return; }
  const tags = m[1].split(/[\s,]+/).filter((t) => /^[a-z0-9_().-]+$/i.test(t)).slice(0, 6).join(' ');
  if (!tags) { btn.hidden = true; return; }
  btn.dataset.tags = tags;
  btn.hidden = false;
  zuzaPulseNamed('scena');
  btn.textContent = `🔎 Szukaj sceny Zuzy: ${tags}`;
}
function resetLbZuza() {
  const t = $('#lb-zuza-text');
  const p = currentLbItem();
  const cast = p ? (zuzaCasting()[p.uid] || '') : '';
  if (t) t.textContent = cast ? `🎭 ${cast}` : '';
}
async function zuzaCommentForCurrent() {
  const p = currentLbItem();
  const t = $('#lb-zuza-text');
  if (!p || !t) return;
  await zuzaCommentForPost(p, t);
}
function setupLbZuza() {
  $('#lb-zuza-btn')?.addEventListener('click', zuzaCommentForCurrent);
  $('#lb-explain-btn')?.addEventListener('click', zuzaExplainCurrent);
  $('#lb-cast-btn')?.addEventListener('click', zuzaCastForCurrent);
  $('#lb-scene-btn')?.addEventListener('click', async () => {
    const p = currentLbItem();
    const ctx = p ? `aktualny post, tagi: ${(p.tags || []).map((t) => t.name).slice(0, 15).join(' ')}` : 'dowolna scena';
    const tags = await zuzaSuggestSceneTags(ctx).catch(() => '');
    if (tags) { journalAdd('rezyser', tags); closeLightbox(); runSearchWithTags(tags); }
    else { const t = $('#lb-zuza-text'); if (t) t.textContent = 'Zuza nie wymyśliła sceny — spróbuj ponownie.'; }
  });
}

/* ====================== Pakiet2: pamiec Zuzy / rezyser / decoy ====================== */
function zuzaMemoryNotes() {
  try { const n = JSON.parse(localStorage.getItem('tg_zuza_memory') || '[]'); return Array.isArray(n) ? n.filter((x) => typeof x === 'string').slice(0, 20) : []; } catch { return []; }
}
function saveZuzaMemory(n) { try { localStorage.setItem('tg_zuza_memory', JSON.stringify(n.slice(0, 20))); } catch {} }
function zuzaMemorySuffix() {
  const notes = zuzaMemoryNotes();
  const parts = [];
  const prof = profileSummaryForPrompt();
  if (prof !== 'brak wyraźnych preferencji') parts.push(`profil fetyszy: ${prof}`);
  if (notes.length) parts.push(`notatki użytkownika: ${notes.join('; ')}`);
  const j = sceneJournal().slice(0, 3);
  if (j.length) parts.push(`ostatnie sceny: ${j.map((s) => s.tags).join(' | ')}`);
  const seenEntries = Object.values(seenStore()).filter((e) => e && e.ts && Date.now() - e.ts < 86400000 && e.tags?.length).sort((a, b) => b.ts - a.ts).slice(0, 1);
  if (seenEntries.length) parts.push(`ostatnio oglądałeś: ${seenEntries[0].tags.slice(0, 8).join(' ')}`);
  return parts.length ? `\nPamiętasz o użytkowniku: ${parts.join('; ')}.` : '';
}
function renderZuzaMemory() {
  const list = $('#zuza-memory-list');
  const prof = $('#zuza-memory-profile');
  if (prof) prof.textContent = `Profil fetyszy (auto): ${profileSummaryForPrompt()}. Poziom napalenia: ${Math.round(heatLevel())}/100.`;
  if (!list) return;
  const notes = zuzaMemoryNotes();
  list.innerHTML = notes.length
    ? notes.map((n, i) => `<div class="zuza-memory-item"><span>${esc(n)}</span><button type="button" class="icon-btn" data-zuza-mem-del="${i}" aria-label="Usuń wpis pamięci">×</button></div>`).join('')
    : '<p class="hint">Brak wpisów. Dodaj poniżej, co Zuza ma pamiętać.</p>';
  list.querySelectorAll('[data-zuza-mem-del]').forEach((b) => b.addEventListener('click', () => {
    const n = zuzaMemoryNotes();
    n.splice(Number(b.dataset.zuzaMemDel), 1);
    saveZuzaMemory(n);
    renderZuzaMemory();
  }));
}
function zuzaDirectorOn() { return localStorage.getItem('tg_zuza_director') === '1'; }
let storyTimer = null;
function directorDelayMs() { return Math.max(5000, 12000 - Math.round(heatLevel()) * 70); }
function zuzaCloudConfigured() {
  return !!(localStorage.getItem('tg_zuza_cloud_key') || '').trim();
}
async function zuzaCloudReply(messages) {
  const base = (localStorage.getItem('tg_zuza_cloud_base') || 'https://api.openai.com/v1').trim().replace(/\/$/, '');
  const key = (localStorage.getItem('tg_zuza_cloud_key') || '').trim();
  const model = (localStorage.getItem('tg_zuza_cloud_model') || 'gpt-4o-mini').trim() || 'gpt-4o-mini';
  const res = await fetch(`${base}/chat/completions`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${key}` },
    body: JSON.stringify({
      model,
      messages: [{ role: 'system', content: zuzaSystemPrompt() + zuzaHeatSuffix() + zuzaMemorySuffix() + zuzaSpiceSuffix() + zuzaDescSuffix() }, ...messages],
      temperature: 0.85,
      max_tokens: 220,
    }),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data?.error?.message || `Chmura AI zwróciła HTTP ${res.status}`);
  const text = data?.choices?.[0]?.message?.content?.trim();
  if (!text) throw new Error('Pusta odpowiedź chmury AI');
  return text;
}
async function zuzaReplyForMessages(msgs) {
  startZuzaBreath();
  try {
    if (zuzaCloudConfigured()) {
      try { return await zuzaCloudReply(msgs); }
      catch (eCloud) { if (!navigator.gpu && state.direct) throw eCloud; }
    }
    try { return await zuzaWebLLMReply(msgs); }
    catch (e1) { if (state.direct) throw e1; return await zuzaServerReply(msgs); }
  } finally { stopZuzaBreath(); }
}
async function zuzaCommentForPost(post, el) {
  if (!post || !el) return;
  const tags = (post.tags || []).map((x) => x.name).slice(0, 25).join(' ');
  const ctx = `Oceń ten post z Tag Gallery: ${post.filename ? `plik ${post.filename}, ` : ''}źródło ${post.source_label || post.source || ''}, ocena ${post.rating || ''}, tagi: ${tags}.${seenSuffixFor(post)} Napisz jedną zadziorną linijkę komentarza po polsku (bez dosadnych opisów aktów).`;
  el.textContent = 'Myśli…';
  try {
    const reply = await zuzaReplyForMessages([{ role: 'user', content: ctx }]);
    el.textContent = reply;
    bumpHeat(2);
    if (localStorage.getItem('tg_zuza_voice') === '1') speakZuza(reply);
    zuzaTouchPulse(0.6 + 0.4 * heatLevel() / 100);
  } catch {
    el.textContent = 'Zuza nie może teraz odpowiedzieć (brak WebGPU/serwera).';
  }
}
async function zuzaSuggestSceneTags(contextText) {
  const prompt = `Wymyśl mi scenę na dziś wieczór. Kontekst: ${contextText}. Mój profil fetyszy: ${profileSummaryForPrompt()}. Poziom napalenia: ${Math.round(heatLevel())}/100. Odpowiedz krótkim wstępem (1-2 zdania), a potem jedną linijką dokładnie w formacie: TAGI: tag1 tag2 tag3 (same tagi booru po angielsku z podkreśleniami, maksymalnie 6 tagów, bez dodatkowych słów w tej linijce).`;
  const reply = await zuzaReplyForMessages([{ role: 'user', content: prompt }]);
  const m = String(reply).match(/^\s*TAGI:\s*(.+)$/im);
  if (!m) return '';
  return m[1].split(/[\s,]+/).filter((t) => /^[a-z0-9_().-]+$/i.test(t)).slice(0, 6).join(' ');
}
function sejfDecoyHashStored() { return localStorage.getItem('tg_sejf_decoy_hash') || ''; }
function sejfIsDecoy() { return sessionStorage.getItem('tg_sejf_decoy') === '1'; }
function renderDecoyGrid() {
  const g = $('#decoy-grid');
  if (!g || g.childElementCount) return;
  const grads = [
    'linear-gradient(135deg,#7fb069,#588157)', 'linear-gradient(135deg,#bc6c25,#dda15e)',
    'linear-gradient(135deg,#386641,#6a994e)', 'linear-gradient(135deg,#577590,#90be6d)',
    'linear-gradient(135deg,#f9c74f,#f3722c)', 'linear-gradient(135deg,#43aa8b,#90be6d)',
    'linear-gradient(135deg,#277da1,#43aa8b)', 'linear-gradient(135deg,#f8961e,#f9c74f)',
    'linear-gradient(135deg,#6a994e,#283618)', 'linear-gradient(135deg,#bc4749,#386641)',
    'linear-gradient(135deg,#7209b7,#f72585)', 'linear-gradient(135deg,#4cc9f0,#4361ee)',
  ];
  g.innerHTML = grads.map((s) => `<div class="decoy-tile" style="background:${s}"></div>`).join('');
}

/* ====================== Pakiet3: spice / dotyk / dziennik / sekwencje / tytuly ====================== */
function zuzaSpiceLevel() {
  const auto = document.querySelector('#chat-spice-auto')?.checked ?? (localStorage.getItem('tg_zuza_spice_auto') !== '0');
  if (auto) return Math.round(heatLevel());
  const v = Number(document.querySelector('#chat-spice')?.value ?? localStorage.getItem('tg_zuza_spice') ?? 50);
  return Math.max(0, Math.min(100, Number.isFinite(v) ? v : 50));
}
function zuzaSpiceSuffix() {
  const s = zuzaSpiceLevel();
  if (s >= 75) return '\nPoziom sprośności: maksymalny — jesteś bezczelna, prowokująca wprost i bardzo napalona w tonie.';
  if (s >= 50) return '\nPoziom sprośności: wysoki — śmiała, zadziorna i bezczelna w żartach.';
  if (s >= 25) return '\nPoziom sprośności: umiarkowany — odważny flirt z pazurem.';
  return '\nPoziom sprośności: lekki — subtelny flirt, bez przesady.';
}
const ZUZA_TOUCH_PATTERNS = { czuly: [15, 45, 15, 45, 20], zadziorny: [20, 30, 20, 30, 35], dominujacy: [25, 25, 25, 25, 40] };
function zuzaTouchMood() { const h = heatLevel(); return h >= 66 ? 'dominujacy' : h >= 33 ? 'zadziorny' : 'czuly'; }
function zuzaTouchPulse(scale = 1, pattern = null) {
  if (localStorage.getItem('tg_zuza_haptics') === '0') return;
  const base = pattern || ZUZA_TOUCH_PATTERNS[zuzaTouchMood()];
  const s = scale * hapticsScale();
  const pat = base.map((v) => Math.max(5, Math.round(v * s)));
  routeHaptic(pat, Math.min(1.6, (0.45 + 0.55 * Math.min(1, heatLevel() / 100)) * hapticsScale()));
}
function sceneJournal() {
  try { const j = JSON.parse(localStorage.getItem('tg_scene_journal') || '[]'); return Array.isArray(j) ? j.filter((x) => x && typeof x.tags === 'string') : []; } catch { return []; }
}
function journalAdd(source, tagsStr) {
  const tags = String(tagsStr || '').trim();
  if (!tags) return;
  const j = sceneJournal();
  j.unshift({ ts: Date.now(), source, tags });
  try { localStorage.setItem('tg_scene_journal', JSON.stringify(j.slice(0, 30))); } catch {}
  renderSceneJournal();
}
function renderSceneJournal() {
  const list = $('#scene-journal-list');
  if (!list) return;
  const j = sceneJournal();
  if (!j.length) { list.innerHTML = '<p class="hint">Brak zapisanych scen. Sceny z kreatora, czatu i reżysera pojawią się tu automatycznie.</p>'; return; }
  list.innerHTML = j.map((s, i) => {
    const d = new Date(s.ts);
    const dt = Number.isFinite(d.getTime()) ? d.toLocaleString('pl-PL', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }) : '';
    return `<div class="zuza-memory-item"><span class="scene-journal-tags">${esc(dt)} · ${esc(s.source)} · ${esc(s.tags)}</span><span><button type="button" class="btn btn-soft btn-sm" data-journal-run="${i}">🔎 Szukaj</button><button type="button" class="icon-btn" data-journal-del="${i}" aria-label="Usuń scenę">×</button></span></div>`;
  }).join('');
  list.querySelectorAll('[data-journal-run]').forEach((b) => b.addEventListener('click', () => { const s = sceneJournal()[Number(b.dataset.journalRun)]; if (s) runSearchWithTags(s.tags); }));
  list.querySelectorAll('[data-journal-del]').forEach((b) => b.addEventListener('click', () => {
    const n = sceneJournal();
    n.splice(Number(b.dataset.journalDel), 1);
    try { localStorage.setItem('tg_scene_journal', JSON.stringify(n)); } catch {}
    renderSceneJournal();
  }));
}
let zuzaSeqSteps = [];
let zuzaSequence = null;
function renderZuzaSequence() {
  const list = $('#zuza-seq-list');
  const play = $('#zuza-seq-play');
  const clear = $('#zuza-seq-clear');
  if (!list) return;
  if (!zuzaSeqSteps.length) { list.textContent = 'Brak sekwencji. Wymyśl pierwszą poniżej.'; if (play) play.hidden = true; if (clear) clear.hidden = true; return; }
  list.innerHTML = zuzaSeqSteps.map((s, i) => `<div class="seq-step">SCENA ${i + 1}: ${esc(s)}</div>`).join('');
  if (play) play.hidden = false;
  if (clear) clear.hidden = false;
}
async function zuzaBuildSequence() {
  setZuzaStatus('Zuza układa sekwencję…');
  try {
    const prompt = `Ułóż sekwencję 4 scen o rosnącym napięciu (od łagodnej do bardzo śmiałej). Mój profil fetyszy: ${profileSummaryForPrompt()}. Poziom napalenia: ${Math.round(heatLevel())}/100. Odpowiedz wyłącznie czterema linijkami w formacie: SCENA 1: tag1 tag2 tag3 — same tagi booru po angielsku z podkreśleniami, maksymalnie 6 na scenę, bez dodatkowych linijek.`;
    const reply = await zuzaReplyForMessages([{ role: 'user', content: prompt }]);
    const steps = [...String(reply).matchAll(/^\s*SCENA\s*\d+\s*:\s*(.+)$/gim)]
      .map((m) => m[1].split(/[\s,]+/).filter((t) => /^[a-z0-9_().-]+$/i.test(t)).slice(0, 6).join(' '))
      .filter(Boolean)
      .slice(0, 5);
    if (steps.length < 2) throw new Error('Zuza nie ułożyła sekwencji');
    zuzaSeqSteps = steps;
    renderZuzaSequence();
    setZuzaStatus('Sekwencja gotowa — Start gra ją w Story.');
    zuzaPulseNamed('scena');
  } catch (e) {
    setZuzaStatus(`Zuza nie ułożyła sekwencji: ${e?.message || e}.`);
  }
}
async function zuzaSequenceAdvance() {
  const seq = zuzaSequence;
  if (!seq) return;
  const tags = seq.steps[seq.index];
  if (!tags) return;
  const inp = $('#search-input');
  if (inp) inp.value = tags;
  state.query = tags;
  await performSearch(false);
  storyIndex = 0;
  renderStory();
}
async function startZuzaSequence() {
  if (!zuzaSeqSteps.length) return;
  zuzaSequence = { steps: zuzaSeqSteps, index: 0 };
  const tags = zuzaSequence.steps[0];
  const inp = $('#search-input');
  if (inp) inp.value = tags;
  state.query = tags;
  if (state.route !== 'search') location.hash = '#/search';
  await new Promise((r) => setTimeout(r, 120));
  await performSearch(false);
  openStory();
}
function favTitles() {
  try { const t = JSON.parse(localStorage.getItem('tg_fav_titles') || '{}'); return (t && typeof t === 'object') ? t : {}; } catch { return {}; }
}
function favTitleFor(uid) { return favTitles()[uid] || ''; }
function saveFavTitle(uid, title) {
  const t = favTitles();
  if (title) t[uid] = title; else delete t[uid];
  try { localStorage.setItem('tg_fav_titles', JSON.stringify(t)); } catch {}
}
function bindFavZuzaTitles(box) {
  box.querySelectorAll('[data-zuza-title-btn]').forEach((btn) => btn.addEventListener('click', async (e) => {
    e.stopPropagation();
    const uid = btn.dataset.zuzaTitleBtn;
    const post = (state.favoritesList || []).find((x) => x.uid === uid);
    if (!post || btn.disabled) return;
    btn.disabled = true;
    const old = btn.textContent;
    btn.textContent = 'Myśli…';
    try {
      const tags = (post.tags || []).map((t) => t.name).slice(0, 20).join(' ');
      const reply = await zuzaReplyForMessages([{ role: 'user', content: `Wymyśl krótki (maks. 8 słów), zadziorny tytuł po polsku dla tego posta z Tag Gallery (źródło ${post.source_label || post.source || ''}, tagi: ${tags}). Zwróć tylko tytuł, bez cudzysłowów i bez dodatkowych zdań.` }]);
      const title = String(reply || '').replace(/^["«]|["»]$/g, '').trim().slice(0, 80);
      if (title) { saveFavTitle(uid, title); bumpHeat(1); }
    } catch {
      toast('Zuza nie może teraz wymyślić tytułu (brak WebGPU/serwera).', 'error');
    }
    btn.disabled = false;
    btn.textContent = old;
    renderFavorites();
  }));
  box.querySelectorAll('[data-fav-title]').forEach((el) => el.addEventListener('click', (e) => {
    e.stopPropagation();
    const uid = el.dataset.favTitle;
    const nw = window.prompt('Tytuł Zuzy (pusty = usuń):', favTitleFor(uid));
    if (nw === null) return;
    saveFavTitle(uid, nw.trim());
    renderFavorites();
  }));
}

/* ====================== Pakiet4: seen / kategorie / zrodla / komendy / szeptanka ====================== */
function seenStore() {
  try { const s = JSON.parse(localStorage.getItem('tg_seen_posts') || '{}'); return (s && typeof s === 'object') ? s : {}; } catch { return {}; }
}
function recordSeen(post) {
  if (!post?.uid) return;
  const s = seenStore();
  const e = s[post.uid] || { n: 0, ts: 0 };
  e.n = (e.n || 0) + 1;
  e.ts = Date.now();
  e.tags = (post.tags || []).slice(0, 12).map((t) => t.name);
  e.source = post.source_label || post.source || '';
  s[post.uid] = e;
  const keys = Object.keys(s);
  if (keys.length > 300) keys.map((k) => [k, s[k].ts || 0]).sort((a, b) => a[1] - b[1]).slice(0, keys.length - 300).forEach(([k]) => delete s[k]);
  try { localStorage.setItem('tg_seen_posts', JSON.stringify(s)); } catch {}
}
function seenInfo(post) { const e = seenStore()[post?.uid]; return e ? { n: e.n || 0, ts: e.ts || 0 } : null; }
function seenSuffixFor(post) {
  const info = seenInfo(post);
  if (!info || !info.n) return '';
  const d = new Date(info.ts);
  const when = Number.isFinite(d.getTime()) ? d.toLocaleString('pl-PL', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }) : '';
  return ` Użytkownik widział ten post już ${info.n} raz(y)${when ? `, ostatnio ${when}` : ''}.`;
}
const CATEGORY_HAPTIC_PATTERNS = {
  futa: [18, 40, 18, 40, 18, 40, 30], cum: [30, 60, 30], anal: [12, 30, 12, 30, 12, 30],
  bdsm: [45, 45, 45], body: [25, 35], clothes: [10, 25, 10, 25], feet: [14, 44, 14],
  group: [18, 30, 18, 30, 18, 30, 40], monster: [8, 28, 8, 28, 8, 28, 8], sweat: [22, 48, 10],
};
function categoryForPost(post) {
  const names = new Set((post?.tags || []).map((t) => t.name));
  let best = null, bestScore = 0;
  for (const c of FETISH_CATEGORIES) {
    const score = c.tags.filter((t) => names.has(t)).length;
    if (score > bestScore) { bestScore = score; best = c.id; }
  }
  return bestScore > 0 ? best : null;
}
function pulseCategoryForPost(post) {
  const cat = categoryForPost(post);
  if (!cat || localStorage.getItem('tg_zuza_haptics') === '0') return;
  const pat = CATEGORY_HAPTIC_PATTERNS[cat];
  if (!pat) return;
  routeHaptic(pat.map((v) => Math.max(5, Math.round(v * hapticsScale()))), 0.4 + 0.2 * fetishWeight(cat));
}
const SOURCE_HAPTIC_PATTERNS = { danbooru: [10], e621: [10, 30, 10], gelbooru: [20], rule34: [20, 20], safebooru: [8], konachan: [12, 24], yandere: [24] };
function pulseSourceHaptic() {
  if (localStorage.getItem('tg_zuza_haptics') === '0') return;
  const pat = SOURCE_HAPTIC_PATTERNS[state.posts?.[0]?.source];
  if (!pat) return;
  routeHaptic(pat, 0.35);
}
function hapticsScale() {
  const v = Number(localStorage.getItem('tg_haptics_scale') || '1');
  return Number.isFinite(v) ? Math.max(0.3, Math.min(2, v)) : 1;
}
function pulsePadOnly(pat, strength) {
  try {
    if (typeof dsHid !== 'undefined' && dsHid.device) {
      const total = pat.reduce((a, b) => a + b, 0);
      dsHidApply({ lm: Math.round(strength * 170), rm: Math.round(strength * 170) }, Math.min(400, Math.max(60, total)));
      return true;
    }
    if (typeof pickGamepad === 'function' && typeof rumblePad === 'function') {
      const gp = pickGamepad();
      if (gp) { rumblePad({ duration: Math.min(400, pat.reduce((a, b) => a + b, 0)), strong: strength * 0.6, left: strength, right: strength }); return true; }
    }
  } catch {}
  return false;
}
function routeHaptic(pat, strength) {
  const mode = localStorage.getItem('tg_haptics_mode') || 'auto';
  try {
    if (mode === 'phone') { navigator.vibrate?.(pat); return; }
    if (mode === 'pad') { if (!pulsePadOnly(pat, strength)) navigator.vibrate?.(pat); return; }
    vibrateDevice(pat, strength);
  } catch {}
}
const ZUZA_NOTIFY_PATTERNS = { powitanie: [18, 50, 26], scena: [28, 40, 28, 40, 55], koniec: [45, 70, 22] };
function zuzaPulseNamed(name, scale = 1) {
  const pat = ZUZA_NOTIFY_PATTERNS[name];
  if (!pat) return;
  if (localStorage.getItem('tg_zuza_haptics') === '0') return;
  routeHaptic(pat.map((v) => Math.max(5, Math.round(v * scale * hapticsScale()))), 0.5 + 0.5 * Math.min(1, heatLevel() / 100));
}
function zuzaHapticsCommand(text) {
  const t = String(text || '').trim().toLowerCase();
  const setScale = (v) => { try { localStorage.setItem('tg_haptics_scale', String(Math.max(0.3, Math.min(2, v)))); } catch {} };
  if (/^mocniej/.test(t)) { const s = Math.min(2, hapticsScale() * 1.5); setScale(s); return `Jasne, mocniej. Haptyka x${s.toFixed(1)}.`; }
  if (/^słabiej|^slabiej/.test(t)) { const s = Math.max(0.3, hapticsScale() / 1.5); setScale(s); return `Dobrze, słabiej. Haptyka x${s.toFixed(1)}.`; }
  if (/tylko telefon/.test(t)) { try { localStorage.setItem('tg_haptics_mode', 'phone'); } catch {} return 'Jasne — od teraz wibruje tylko telefon.'; }
  if (/tylko pad/.test(t)) { try { localStorage.setItem('tg_haptics_mode', 'pad'); } catch {} return 'Jasne — od teraz gra tylko pad (jak jest podłączony).'; }
  if (/auto.*(haptyk|wibracj)|wibracje.*auto/.test(t)) { try { localStorage.setItem('tg_haptics_mode', 'auto'); } catch {} return 'Jasne — tryb haptyki auto.'; }
  if (/wyłącz.*(wibracj|haptyk)|bez wibracji/.test(t)) { try { localStorage.setItem('tg_zuza_haptics', '0'); } catch {} const b = $('#chat-haptics'); if (b) b.checked = false; return 'Wyłączyłam haptykę.'; }
  if (/włącz.*(wibracje|haptyk)/.test(t)) { try { localStorage.setItem('tg_zuza_haptics', '1'); } catch {} const b = $('#chat-haptics'); if (b) b.checked = true; return 'Włączyłam haptykę.'; }
  return null;
}
function whisperOn() { return localStorage.getItem('tg_zuza_whisper') === '1'; }
function showWhisper(text) {
  const ov = $('#whisper-overlay');
  const tx = $('#whisper-text');
  if (tx) tx.textContent = text;
  if (ov) ov.hidden = false;
  speakZuza(text, { rate: 0.85, pitch: 0.7 });
  zuzaTouchPulse(1.2);
}
function hideWhisper() {
  const ov = $('#whisper-overlay');
  if (ov) ov.hidden = true;
  try { speechSynthesis.cancel(); } catch {}
}
async function zuzaLearnFavorites() {
  const st = $('#chat-status');
  try { await loadFavorites(true); } catch {}
  const list = state.favoritesList || [];
  if (!list.length) { if (st) st.textContent = 'Brak ulubionych do nauki.'; return; }
  const counts = new Map();
  for (const p of list) for (const t of (p.tags || [])) counts.set(t.name, (counts.get(t.name) || 0) + 1);
  const top = [...counts.entries()].sort((a, b) => b[1] - a[1]).slice(0, 15).map(([n, c]) => `${n}×${c}`).join(', ');
  const notes = zuzaMemoryNotes().filter((n) => !n.startsWith('Ulubione tagi:'));
  notes.unshift(`Ulubione tagi: ${top}`);
  saveZuzaMemory(notes);
  renderZuzaMemory();
  if (st) st.textContent = 'Zuza nauczyła się Twoich ulubionych — top tagi są w jej pamięci.';
  zuzaTouchPulse(0.8);
}
async function zuzaExplainCurrent() {
  const p = currentLbItem();
  const t = $('#lb-explain-text');
  if (!p || !t) return;
  const tags = (p.tags || []).map((x) => x.name).slice(0, 25).join(' ');
  t.textContent = 'Zuza tłumaczy…';
  try {
    const reply = await zuzaReplyForMessages([{ role: 'user', content: `Wyjaśnij prostymi słowami (1-2 zdania, bez slangu) co dzieje się w poście z Tag Gallery: ${p.filename ? `plik ${p.filename}, ` : ''}źródło ${p.source_label || p.source || ''}, ocena ${p.rating || ''}, tagi: ${tags}.` }]);
    t.textContent = reply;
    if (localStorage.getItem('tg_zuza_voice') === '1') speakZuza(reply);
  } catch {
    t.textContent = 'Zuza nie może teraz wyjaśnić (brak WebGPU/serwera).';
  }
}
let storyLastUid = '';

/* ====================== Pakiet5: avatar / casting / oddech / podsumowanie ====================== */
function zuzaDescSuffix() {
  const d = document.querySelector('#chat-desc-style')?.value || localStorage.getItem('tg_zuza_desc') || 'dosadny';
  return d === 'lagodny'
    ? '\nOpisuj posty łagodnie i bez dosadnych szczegółów.'
    : '\nOpisuj posty dosadnie i wprost, bez owijania.';
}
let _zuzaBreathTimer = null;
function startZuzaBreath() {
  if (_zuzaBreathTimer || localStorage.getItem('tg_zuza_haptics') === '0') return;
  try { routeHaptic([150], 0.28); } catch {}
  _zuzaBreathTimer = setInterval(() => { try { routeHaptic([150], 0.28); } catch {} }, 2600);
}
function stopZuzaBreath() {
  if (_zuzaBreathTimer) { clearInterval(_zuzaBreathTimer); _zuzaBreathTimer = null; }
}
function zuzaCasting() {
  try { const c = JSON.parse(localStorage.getItem('tg_zuza_casting') || '{}'); return (c && typeof c === 'object') ? c : {}; } catch { return {}; }
}
function saveZuzaCasting(uid, text) {
  const c = zuzaCasting();
  if (text) c[uid] = text; else delete c[uid];
  try { localStorage.setItem('tg_zuza_casting', JSON.stringify(c)); } catch {}
}
async function zuzaCastForCurrent() {
  const p = currentLbItem();
  const t = $('#lb-zuza-text');
  if (!p || !t) return;
  const tags = (p.tags || []).map((x) => x.name).slice(0, 20).join(' ');
  t.textContent = 'Myśli…';
  try {
    const reply = await zuzaReplyForMessages([{ role: 'user', content: `Wymyśl imię i krótką personę (jedna linijka: Imię — opis) dla głównej postaci z posta Tag Gallery (źródło ${p.source_label || p.source || ''}, tagi: ${tags}). Zwróć tylko tę linijkę.` }]);
    const text = String(reply || '').trim().split('\n')[0].slice(0, 120);
    if (text) { saveZuzaCasting(p.uid, text); t.textContent = `🎭 ${text}`; bumpHeat(1); zuzaTouchPulse(0.7); }
  } catch {
    t.textContent = 'Zuza nie może teraz wymyślić postaci (brak WebGPU/serwera).';
  }
}
function zuzaAvatarSrc() {
  const mode = localStorage.getItem('tg_zuza_avatar_mode') || '';
  if (mode === 'v1') return 'zuza-avatar-v1.png';
  if (mode === 'v2') return 'zuza-avatar-v2.jpg';
  return localStorage.getItem('tg_zuza_avatar') || '';
}
function renderZuzaAvatar() {
  const img = $('#zuza-avatar-img');
  const box = $('#zuza-avatar');
  const mood = $('#zuza-avatar-mood');
  const stored = zuzaAvatarSrc();
  if (img) {
    if (stored) { img.src = stored; img.hidden = false; box?.classList.add('has-photo'); }
    else { img.hidden = true; img.removeAttribute('src'); box?.classList.remove('has-photo'); }
  }
  const h = heatLevel();
  if (mood) mood.textContent = h >= 66 ? 'Zuza jest dziś bardzo napalona 🔥' : h >= 33 ? 'Zuza jest w nastroju 😏' : 'gotowa na czat';
  if (box) box.dataset.mood = h >= 66 ? 'hot' : h >= 33 ? 'flirty' : 'calm';
}
function zuzaAvatarBubbleHtml() {
  const stored = zuzaAvatarSrc();
  return stored
    ? `<img class="chat-mini-avatar" src="${esc(stored)}" alt="">`
    : `<span class="chat-mini-avatar-fallback">${esc(aiName().charAt(0).toUpperCase() || 'Z')}</span>`;
}
async function handleZuzaAvatarUpload(file) {
  if (!file || !file.type.startsWith('image/')) return;
  const url = URL.createObjectURL(file);
  try {
    const img = new Image();
    await new Promise((res, rej) => { img.onload = res; img.onerror = rej; img.src = url; });
    const size = 256;
    const c = document.createElement('canvas');
    c.width = size; c.height = size;
    const ctx = c.getContext('2d');
    const side = Math.min(img.naturalWidth, img.naturalHeight);
    ctx.drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, 0, 0, size, size);
    const data = c.toDataURL('image/jpeg', 0.82);
    try { localStorage.setItem('tg_zuza_avatar', data); localStorage.setItem('tg_zuza_avatar_mode', 'custom'); } catch { toast('Zdjęcie za duże na pamięć przeglądarki.', 'error'); return; }
    renderZuzaAvatar();
    toast('Ustawiono awatar Zuzy.', 'success');
  } catch {
    toast('Nie udało się wczytać zdjęcia awatara.', 'error');
  } finally {
    URL.revokeObjectURL(url);
  }
}
async function zuzaSessionSummary() {
  try { await loadFavorites(true); } catch {}
  const dayAgo = Date.now() - 86400000;
  const seen = Object.values(seenStore()).filter((e) => e && e.ts > dayAgo);
  const tagCounts = new Map();
  for (const e of seen) for (const t of (e.tags || [])) tagCounts.set(t, (tagCounts.get(t) || 0) + 1);
  const topTags = [...tagCounts.entries()].sort((a, b) => b[1] - a[1]).slice(0, 8).map(([n, c]) => `${n}×${c}`);
  const text = `Podsumowanie sesji: obejrzanych postów (24 h): ${seen.length}. Top tagi: ${topTags.join(', ') || 'brak'}. Ulubionych: ${(state.favoritesList || []).length}. Zapisanych scen: ${sceneJournal().length}. Poziom napalenia: ${Math.round(heatLevel())}/100.`;
  const msgs = zuzaHistory();
  msgs.push({ role: 'assistant', content: text });
  saveZuzaHistory(msgs);
  renderZuzaMessages(msgs);
  if (localStorage.getItem('tg_zuza_voice') === '1') speakZuza(text);
  zuzaTouchPulse(0.9);
}

/* =============================== init ================================ */

document.addEventListener('DOMContentLoaded', init);

async function init() {
  applyTheme(localStorage.getItem('tg_theme') || 'auto');
  setupExp();
  setupDeviceProfile();
  setupLiquidGlass();
  setupHeat();
  renderAiName();
  setupFetishProfile();
  setupCreator();
  setupSejf();
  setupStory();
  setupLbZuza();
  if (state.direct) {
    document.title = 'Tag Gallery';
    const banner = document.createElement('div');
    banner.className = 'web-banner';
    banner.textContent = 'Wersja webowa Tag Gallery — działa w pełni w przeglądarce, bez instalacji. Biblioteka plików na dysku PC i Pornhub wymagają serwera PC (aplikacja na Linuksa).';
    document.body.prepend(banner);
  }
  setupAgeGate();
  setupRouter();
  setupSearch();
  setupFiltersShell();
  setupTokenModal();
  setupConfirm();
  setupLightboxShell();
  setupLibraryRefresh();
  setupToolbar();
  setupShortcuts();
  setupFavoritesTools();
  setupLibraryTools();
  setupMeasure();
  loadPersistedFilters();
  if (state.incognito) applyIncognito(true, false);

  let health = null;
  try {
    const res = await apiFetch('/api/health');
    if (res.ok) health = await res.json();
  } catch { /* server may be a static preview; fall back to local defaults */ }
  state.ageGate = health ? health.age_gate !== false : true;
  state.authRequired = !!(health && health.auth_required);

  const accepted = localStorage.getItem('tg_age_ok') === '1' || localStorage.getItem('tg_age_accepted') === 'true';
  if (!state.ageGate || accepted) {
    enterApp(health);
  } else {
    $('#age-gate').hidden = false;
    $('#app').hidden = true;
  }
}

function enterApp(health) {
  $('#age-gate').hidden = true;
  $('#app').hidden = false;
  if (health && health.auth_required) { state.authRequired = true; }
  $('#side-status').textContent = state.token ? 'Połączono (token)' : 'Połączono lokalnie';
  loadSources();
  loadFavorites(true).catch(() => {});
  renderRecents();
  handleRoute();
}

/* ============================= age gate ============================== */

function setupAgeGate() {
  $('#age-accept')?.addEventListener('click', () => {
    localStorage.setItem('tg_age_ok', '1');
    localStorage.setItem('tg_age_accepted', 'true');
    enterApp(null);
    setTimeout(maybeShowSejfSetup, 350);
  });
  $('#age-decline')?.addEventListener('click', () => {
    toast('Ta aplikacja jest przeznaczona wyłącznie dla osób pełnoletnich.', 'error');
  });
}

/* =============================== router ============================== */

function setupRouter() {
  window.addEventListener('hashchange', handleRoute);
}

async function handleRoute() {
  if ($('#app').hidden) return;
  const route = (window.location.hash || '#/search').slice(2).split('/')[0] || 'search';
  state.route = ['search', 'library', 'favorites', 'measure', 'chat', 'settings'].includes(route) ? route : 'search';
  $$('.view').forEach((v) => { v.hidden = v.dataset.view !== state.route; });
  $$('.side-link, .tab').forEach((l) => l.classList.toggle('active', l.dataset.route === state.route));
  const titles = { search: 'Galeria', library: 'Biblioteka', favorites: 'Ulubione', measure: 'Miara', chat: 'Zuza', settings: 'Ustawienia' };
  const mt = $('#mobile-title');
  if (mt) mt.textContent = titles[state.route];

  const hashParams = new URLSearchParams((window.location.hash.split('?')[1] || ''));
  const hashQ = hashParams.get('q');
  if (state.route === 'search' && hashQ && hashQ !== state.query) {
    state.query = hashQ;
    const inp = $('#search-input');
    if (inp) { inp.value = hashQ; const c = $('#search-clear'); if (c) c.hidden = false; }
  }
  closeLightbox();
  if (state.route === 'library') await loadLibrary();
  else if (state.route === 'favorites') await loadFavorites();
  else if (state.route === 'measure') requestAnimationFrame(() => { syncMeasureCalibrationField(false); updateMeasureResult(); updateMeasurePhotoResult(); });
  else if (state.route === 'chat') setupZuza();
  else if (state.route === 'settings') await loadSettings();
  else if (state.posts.length === 0 && (state.query || state.browseAll)) await performSearch(false);
  else if (state.posts.length === 0) renderEmptySearch(true);
  updateBadges();
}

/* ============================== sources ============================== */

async function loadSources() {
  try {
    const data = await apiJson('/api/sources');
    state.sourcesInfo = data.sources || [];
  } catch {
    try {
      const s = await apiJson('/api/settings');
      state.sourcesInfo = s.sources || [];
    } catch { state.sourcesInfo = []; }
  }
  renderSidebarSources();
  updateFilterUI();
}

function sourceDot(s) {
  if (!s.enabled) return 'dot dot-off';
  return s.configured ? 'dot dot-ok' : 'dot dot-warn';
}

function renderSidebarSources() {
  const box = $('#side-sources');
  if (!box) return;
  box.innerHTML = state.sourcesInfo.length
    ? state.sourcesInfo.map((s) => {
        const active = state.filters.sources.length === 0 || state.filters.sources.includes(s.id);
        const hint = !s.enabled ? 'wyłączone' : !s.configured && s.requires_auth ? 'wymaga klucza' : s.label;
        return `<button type="button" class="side-source" data-source-toggle="${esc(s.id)}" style="opacity:${active ? 1 : 0.45}" title="${esc(s.enabled ? (s.configured ? 'Aktywne — kliknij, aby zawęzić wybór' : 'Wymaga klucza API') : 'Wyłączone w ustawieniach')}">
          <span class="${sourceDot(s)}"></span><span>${esc(hint)}</span></button>`;
      }).join('')
    : '<div class="side-empty">Brak informacji o źródłach</div>';
  $$('[data-source-toggle]', box).forEach((b) =>
    b.addEventListener('click', () => {
      const id = b.dataset.sourceToggle;
      const sel = new Set(state.filters.sources);
      if (sel.has(id) && sel.size === 1) sel.clear();
      else if (sel.has(id)) sel.delete(id);
      else sel.add(id);
      state.filters.sources = [...sel];
      updateFilterUI();
      renderSidebarSources();
      if (state.query || state.browseAll) { state.page = 1; performSearch(false); }
    }));
}

function sourceLabel(id) {
  const s = state.sourcesInfo.find((x) => x.id === id);
  return s ? s.label : id;
}

/* =============================== badges ============================== */

// W trybie incognito widoczne są wyłącznie treści `safe` — także w już
// załadowanych wynikach, Bibliotece i Ulubionych (nie tylko w nowych
// wyszukiwaniach, które dodatkowo wymuszają rating=safe po stronie serwera).
function incognitoVisible(item) {
  return !state.incognito || !item || item.rating === 'safe';
}

// Filtr AI po stronie klienta dla Biblioteki/Ulubionych (wyszukiwanie
// filtruje serwer przez parametr `ai`).
function aiVisible(item) {
  const f = state.filters.ai;
  if (!f || f === 'all' || !item) return true;
  const gen = (item.tags || []).some((t) => AI_GENERATED_TAGS.has(String(t.name || '').trim().toLowerCase().replace(/[ -]/g, '_')));
  return f === 'onlyai' ? gen : !gen;
}

function updateBadges() {
  const set = (id, n) => { const el = document.getElementById(id); if (el) { el.hidden = !n; el.textContent = n; } };
  const lib = state.incognito ? state.library.filter(incognitoVisible).length : state.library.length;
  const fav = state.incognito ? [...state.favorites.values()].filter(incognitoVisible).length : state.favorites.size;
  set('side-library-count', lib);
  set('tab-library-count', lib);
  set('side-favorites-count', fav);
  set('tab-favorites-count', fav);
}

/* =============================== recents ============================= */

function getRecents() {
  try { return JSON.parse(localStorage.getItem('tg_recent') || '[]').filter((x) => typeof x === 'string'); }
  catch { return []; }
}
function pushRecent(q) {
  if (state.incognito) return;
  const list = [q, ...getRecents().filter((x) => x !== q)].slice(0, 8);
  localStorage.setItem('tg_recent', JSON.stringify(list));
  renderRecents();
}
function renderRecents() {
  const side = $('#side-recent');
  const row = $('#recent-row');
  const list = getRecents();
  if (side) {
    side.innerHTML = list.length
      ? list.map((q) => `<button type="button" class="side-recent-item" data-recent="${esc(q)}">${icon('i-refresh')}<span></span></button>`).join('')
      : '<div class="side-empty">Brak ostatnich wyszukiwań</div>';
    $$('[data-recent]', side).forEach((b) => {
      b.querySelector('span').textContent = b.dataset.recent;
      b.addEventListener('click', () => submitQuery(b.dataset.recent));
    });
  }
  if (row) {
    row.innerHTML = list.length
      ? `<span class="quick-label">${icon('i-refresh')}Ostatnie</span>` + list.slice(0, 5)
          .map((q) => `<button type="button" class="chip" data-recent-chip="${esc(q)}"><span></span></button>`).join('')
      : '';
    $$('[data-recent-chip]', row).forEach((b) => {
      b.querySelector('span').textContent = b.dataset.recentChip;
      b.addEventListener('click', () => submitQuery(b.dataset.recentChip));
    });
  }
}

/* =============================== search ============================== */

function setupSearch() {
  const form = $('#search-form');
  const input = $('#search-input');
  const clearBtn = $('#search-clear');
  const suggest = $('#suggest');

  form?.addEventListener('submit', (e) => {
    e.preventDefault();
    if (state.suggestIndex >= 0 && state.suggestItems[state.suggestIndex]) {
      applySuggestion(state.suggestItems[state.suggestIndex].name);
    }
    hideSuggest();
    submitQuery(input.value);
  });

  input?.addEventListener('input', () => {
    if (clearBtn) clearBtn.hidden = !input.value;
    const q = input.value.trim();
    if (q.length < 2) { hideSuggest(); return; }
    fetchSuggestions(q);
  });
  input?.addEventListener('keydown', (e) => {
    if (!suggest || suggest.hidden) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const d = e.key === 'ArrowDown' ? 1 : -1;
      state.suggestIndex = Math.max(-1, Math.min(state.suggestItems.length - 1, state.suggestIndex + d));
      paintSuggestActive();
    } else if (e.key === 'Escape') {
      hideSuggest();
    }
  });
  document.addEventListener('click', (e) => {
    if (suggest && !suggest.hidden && !e.target.closest('#search-form')) hideSuggest();
  });
  clearBtn?.addEventListener('click', () => {
    input.value = '';
    clearBtn.hidden = true;
    hideSuggest();
    state.query = '';
    state.browseAll = false;
    state.posts = [];
    renderEmptySearch(true);
    input.focus();
  });
}

async function submitQuery(q) {
  const query = (q || '').trim();
  const cheatForms = query.toLowerCase().replace(/\s+/g, ' ').split(' ').filter(Boolean).join(' ');
  if (state.direct && !state.cheat && query && ((await sha256Hex(cheatForms.normalize('NFC'))) === CHEAT_HASH || (await sha256Hex(cheatForms.normalize('NFD'))) === CHEAT_HASH)) {
    enableCheat();
    const input = $('#search-input');
    if (input) { input.value = ''; const c = $('#search-clear'); if (c) c.hidden = true; }
    state.query = '';
    state.browseAll = true;
    state.page = 1;
    state.selecting = false;
    state.selected.clear();
    performSearch(false);
    return;
  }
  const input = $('#search-input');
  if (input) { input.value = query; const c = $('#search-clear'); if (c) c.hidden = !query; }
  state.query = query;
  state.browseAll = !query;
  state.page = 1;
  state.selecting = false;
  state.selected.clear();
  if (query) pushRecent(query);
  const targetHash = `#/search?q=${encodeURIComponent(query)}`;
  if (window.location.hash.split('?')[0] !== '#/search') window.location.hash = targetHash;
  else { history.replaceState(null, '', targetHash); performSearch(false); }
}

async function fetchSuggestions(q) {
  state.suggestAbort?.abort();
  const ctrl = new AbortController();
  state.suggestAbort = ctrl;
  const lastWord = q.split(/\s+/).pop() || q;
  if (lastWord.length < 2) { hideSuggest(); return; }
  scheduleResolvePreview(q);
  try {
    const res = await apiFetch(`/api/tags/suggest?q=${encodeURIComponent(lastWord)}&limit=10`, { signal: ctrl.signal });
    if (!res.ok) return;
    const data = await res.json();
    state.suggestItems = data.suggestions || [];
    state.suggestIndex = -1;
    paintSuggestions(lastWord);
  } catch { /* aborted or offline */ }
}

function paintSuggestions(needle) {
  const suggest = $('#suggest');
  if (!suggest) return;
  if (!state.suggestItems.length) { hideSuggest(); return; }
  suggest.innerHTML = `<div class="suggest-head">Tagi pasujące do „${esc(needle)}”</div>` +
    state.suggestItems.map((t, i) =>
      `<button type="button" class="suggest-item" role="option" data-suggest="${i}">${icon('i-search')}<span class="suggest-name"></span>${t.post_count != null ? `<span class="suggest-count">${Number(t.post_count).toLocaleString('pl-PL')}</span>` : ''}</button>`).join('');
  state.suggestItems.forEach((t, i) => {
    const el = $(`[data-suggest="${i}"]`, suggest);
    if (el) el.querySelector('.suggest-name').textContent = t.name;
    el?.addEventListener('mousedown', (e) => { e.preventDefault(); applySuggestion(t.name); hideSuggest(); submitQuery($('#search-input').value); });
  });
  suggest.hidden = false;
}
function paintSuggestActive() {
  $$('.suggest-item', $('#suggest')).forEach((el, i) => el.classList.toggle('active', i === state.suggestIndex));
}
function hideSuggest() {
  const s = $('#suggest');
  if (s) s.hidden = true;
  state.suggestIndex = -1;
}
function applySuggestion(name) {
  const input = $('#search-input');
  if (!input) return;
  const v = input.value;
  const cut = v.lastIndexOf(' ');
  input.value = (cut >= 0 ? v.slice(0, cut + 1) : '') + name + ' ';
  input.focus();
}

function scheduleResolvePreview(q) {
  clearTimeout(resolveTimer);
  const box = $('#resolve-preview');
  if (!box) return;
  if (!q) { box.hidden = true; box.innerHTML = ''; return; }
  resolveTimer = setTimeout(async () => {
    resolveAbort?.abort();
    const ctrl = new AbortController();
    resolveAbort = ctrl;
    try {
      const res = await apiFetch('/api/tags/resolve', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ q, smart: state.filters.smart }),
        signal: ctrl.signal,
      });
      if (!res.ok) return;
      const data = await res.json();
      const view = data.query || {};
      const chunks = (view.chunks || []).filter((c) => c.input && c.resolved && c.input !== c.resolved);
      const line = view.resolved && view.resolved !== q ? view.resolved : '';
      if (!chunks.length && !line) { box.hidden = true; return; }
      box.innerHTML = `<div class="resolved-chips">${chunks.map((c) => `<span class="chip-resolved"><span class="from"></span>${icon('i-chev-right')}<code class="to"></code></span>`).join('')}${line && !chunks.length ? `<span class="chip-resolved"><code class="to"></code></span>` : ''}</div>`;
      $$('.chip-resolved .from', box).forEach((el, i) => { el.textContent = chunks[i].input; });
      $$('.chip-resolved .to', box).forEach((el, i) => { el.textContent = chunks[i] ? chunks[i].resolved : line; });
      box.hidden = false;
    } catch { /* aborted/offline: leave previous preview */ }
  }, 300);
}

function searchParams() {
  const f = state.filters;
  const p = new URLSearchParams();
  p.set('q', state.query);
  if (f.sources.length) p.set('sources', f.sources.join(','));
  if (f.ratings.length && f.ratings.length < 3) p.set('rating', f.ratings.join(','));
  if (state.incognito) p.set('rating', 'safe');
  if (f.ai && f.ai !== 'all') p.set('ai', f.ai);
  if (f.createdAfter) p.set('created_after', f.createdAfter);
  if (f.createdBefore) p.set('created_before', f.createdBefore);
  if (f.media !== 'all') p.set('media', f.media);
  if (f.minWidth > 0) p.set('min_width', f.minWidth);
  if (f.minHeight > 0) p.set('min_height', f.minHeight);
  if (f.maxWidth > 0) p.set('max_width', f.maxWidth);
  if (f.maxHeight > 0) p.set('max_height', f.maxHeight);
  if (f.minDuration > 0) p.set('min_duration', f.minDuration);
  if (f.maxDuration > 0) p.set('max_duration', f.maxDuration);
  if (f.minScore !== 0) p.set('min_score', f.minScore);
  if (f.sort !== 'relevance') p.set('sort', f.sort);
  p.set('page', state.page);
  p.set('limit', state.limit);
  if (!f.smart) p.set('smart', '0');
  return p;
}

async function performSearch(append) {
  const box = $('#search-results');
  if (!box) return;
  if (!append) box.innerHTML = `<div class="results-loading" style="margin-top:22px">${'<span class="spinner"></span>'} ${state.query ? `Szukanie „${esc(state.query)}”…` : 'Wczytywanie najnowszych ze wszystkich źródeł…'}</div>`;
  try {
    const data = await apiJson(`/api/search?${searchParams()}`);
    let items = data.items || [];
    if (state.filters.hideDupes) {
      const seenKeys = new Set((append ? state.posts : []).map((p) => p.md5 || p.uid).filter(Boolean));
      items = items.filter((p) => {
        const k = p.md5 || p.uid;
        if (seenKeys.has(k)) return false;
        seenKeys.add(k);
        return true;
      });
    }
    if (state.incognito) items = items.filter(incognitoVisible);
    state.posts = append ? [...state.posts, ...items.filter((p) => !state.posts.some((x) => x.uid === p.uid))] : items;
    if (!append) { bumpHeat(3); pulseSourceHaptic(); }
    bumpStat('searches');
    state.hasMore = !!data.has_more;
    state.lastQuery = data.query || null;
    state.lastErrors = data.errors || [];
    state.lastCounts = data.counts || {};
    state.lastTook = data.took_ms;
    renderSearchResults();
  } catch (e) {
    if (!append) {
      box.innerHTML = stateBox('i-alert', 'Nie udało się wyszukać', e.message, [{ label: 'Spróbuj ponownie', primary: true, onclick: 'retry-search' }]);
      wireStateActions(box);
    } else toast(`Błąd ładowania kolejnych wyników: ${e.message}`, 'error');
  }
}

function stateBox(iconId, title, text, actions = []) {
  return `<div class="state"><div class="state-icon">${icon(iconId)}</div>
    <div class="state-title">${esc(title)}</div><div class="state-text">${esc(text)}</div>
    ${actions.length ? `<div class="state-actions">${actions.map((a) => `<button type="button" class="btn ${a.primary ? 'btn-primary' : 'btn-soft'}" data-action="${esc(a.onclick)}">${esc(a.label)}</button>`).join('')}</div>` : ''}</div>`;
}
function wireStateActions(root) {
  $$('[data-action="retry-search"]', root).forEach((b) => b.addEventListener('click', () => performSearch(false)));
}

function renderEmptySearch(withHero) {
  const box = $('#search-results');
  if (!box) return;
  box.innerHTML = withHero
    ? `<div class="hero">
        <div class="hero-collage">
          <div class="hero-tile">${icon('i-grid')}</div><div class="hero-tile">${icon('i-image')}</div>
          <div class="hero-tile">${icon('i-film')}</div><div class="hero-tile">${icon('i-sparkles')}</div>
        </div>
        <div class="hero-title">Jedno wyszukiwanie — wszystkie źródła</div>
        <p class="hero-text">Wpisz słowa po polsku lub angielsku, a Tag Gallery przetłumaczy je na tagi booru i przeszuka Rule34, Gelbooru, e621, Danbooru, Safebooru, Konachan, Yande.re i Pornhub jednocześnie.</p>
        <div class="hero-examples">
          ${['czerwone włosy 1girl', 'zachód słońca landscape', 'kot anime', 'wysoka rozdzielczość mountains'].map((q) => `<button type="button" class="chip" data-hero-q="${esc(q)}"><span></span></button>`).join('')}
        </div>
        <div class="hero-foot">${icon('i-shield')}18+ · filtry bezpieczeństwa zawsze aktywne</div>
      </div>`
    : stateBox('i-search', 'Wpisz zapytanie, aby wyszukać', 'Możesz też wykluczyć tagi, np. „-3d”, oraz zawęzić wyniki filtrami.');
  $$('[data-hero-q]', box).forEach((b) => {
    b.querySelector('span').textContent = b.dataset.heroQ;
    b.addEventListener('click', () => submitQuery(b.dataset.heroQ));
  });
}

// A1: fasety bieżących wyników (najczęstsze tagi/artysti/źródła w załadowanej stronie).
function facetsHtml(posts) {
  if (!posts || posts.length < 3) return '';
  const tags = new Map(), artists = new Map(), sources = new Map();
  for (const post of posts) {
    sources.set(post.source, (sources.get(post.source) || 0) + 1);
    for (const t of post.tags || []) {
      if (t.kind === 'artist') artists.set(t.name, (artists.get(t.name) || 0) + 1);
      else if (!t.kind || t.kind === 'general') tags.set(t.name, (tags.get(t.name) || 0) + 1);
    }
  }
  const top = (m, n) => [...m.entries()].sort((a, b) => b[1] - a[1]).slice(0, n);
  const chip = (label, val, kind) => `<button type="button" class="chip facet-chip" data-facet-${kind}="${esc(val)}">${esc(label)}</button>`;
  const parts = [];
  const at = top(artists, 4); if (at.length) parts.push(`<span class="facet-label">Artyści:</span> ${at.map(([t, n]) => chip(`${t} · ${n}`, t, 'tag')).join('')}`);
  const tg = top(tags, 10); if (tg.length) parts.push(`<span class="facet-label">Tagi:</span> ${tg.map(([t, n]) => chip(`${t} · ${n}`, t, 'tag')).join('')}`);
  const sc = top(sources, 9); if (sc.length > 1) parts.push(`<span class="facet-label">Źródła:</span> ${sc.map(([id, n]) => chip(`${sourceLabel(id)} · ${n}`, id, 'source')).join('')}`);
  const years = new Map();
  let explicit = 0;
  for (const post of posts) {
    if (post.rating === 'explicit') explicit++;
    const y = String(post.created_at || '').slice(0, 4);
    if (/^\d{4}$/.test(y)) years.set(y, (years.get(y) || 0) + 1);
  }
  const yr = [...years.entries()].sort((a, b) => b[0].localeCompare(a[0])).slice(0, 8);
  if (yr.length > 1) parts.push(`<span class="facet-label">Lata:</span> ${yr.map(([y, n]) => chip(`${y} · ${n}`, y, 'year')).join('')}`);
  const share = posts.length ? explicit / posts.length : 0;
  const spicy = share < 0.1 ? 'herbatka' : share < 0.35 ? 'ciepło' : share < 0.65 ? 'gorąco' : 'ewakuacja';
  parts.push(`<span class="facet-label">Scoville:</span> <span class="chip facet-chip" title="Udział explicit w bieżącej stronie wyników">${esc(spicy)} (${Math.round(share * 100)}% explicit)</span>`);
  return parts.length ? `<div class="facets">${parts.join('')}</div>` : '';
}

function renderSearchResults() {
  const box = $('#search-results');
  if (!box) return;
  const q = state.lastQuery || {};
  const total = state.posts.length;
  const countsHtml = Object.entries(state.lastCounts || {})
    .filter(([, n]) => n > 0)
    .map(([id, n]) => `${esc(sourceLabel(id))}: <strong>${n}</strong>`).join('<span class="sep">·</span> ');
  const chunks = (q.chunks || []).filter((c) => c.input && c.resolved && c.input !== c.resolved);
  const chunksHtml = chunks.length
    ? `<div class="resolved-chips">${chunks.map((c) => `<span class="chip-resolved"><span class="from"></span>${icon('i-chev-right')}<code class="to"></code></span>`).join('')}</div>`
    : '';
  const notes = (q.notes || []).filter(Boolean);
  const notesHtml = notes.length
    ? `<ul class="query-notes">${notes.map((n) => `<li>${icon('i-info')}<span></span></li>`).join('')}</ul>`
    : '';
  const tagsLine = [...(q.tags || []).map((t) => ({ t, ex: false })), ...(q.exclude_tags || []).map((t) => ({ t, ex: true }))];
  const tagsHtml = tagsLine.length
    ? `<div class="query-tags-line"><span class="label">Zapytanie:</span>${tagsLine.map((x) => `<button type="button" class="query-tag${x.ex ? ' exclude' : ''}" data-qtag="${esc(x.t)}" data-ex="${x.ex ? 1 : 0}"></button>`).join('')}</div>`
    : '';
  const errorsHtml = (state.lastErrors || []).length
    ? `<div id="search-errors" class="errors">${state.lastErrors.map((e, i) => errorCard(e, i)).join('')}</div>`
    : '<div id="search-errors" class="errors" hidden></div>';

  let body;
  if (total === 0) {
    body = (state.lastErrors || []).length && !(q.tags || []).length
      ? stateBox('i-alert', 'Żadne źródło nie odpowiedziało', 'Sprawdź klucze API w ustawieniach albo spróbuj ponownie za chwilę.', [{ label: 'Otwórz ustawienia', primary: true, onclick: 'goto-settings' }])
      : stateBox('i-search', 'Brak wyników', state.query ? `Nic nie pasuje do zapytania „${state.query}”. Spróbuj innych słów albo poluzuj filtry.` : 'Żadne źródło nie zwróciło najnowszych postów. Poluzuj filtry albo spróbuj ponownie.', [{ label: 'Wyczyść filtry', onclick: 'clear-filters' }]);
  } else {
    body = `<div class="grid-wrap">${renderGroups(state.posts, (p, idx) => tileHtml(p, idx, 'search'))}</div>
      ${state.hasMore ? `<div style="text-align:center;margin:20px 0 6px"><button type="button" class="btn btn-soft" id="load-more">${icon('i-refresh')} Pokaż więcej wyników</button></div>` : ''}`;
  }

  box.innerHTML = `
    <div class="results-head">
      <div class="results-summary-row">
        <div class="results-summary"><strong>${total}</strong> wyników <span class="sep">·</span> strona ${state.page}${state.lastTook != null ? ` <span class="sep">·</span> ${state.lastTook} ms` : ''}${countsHtml ? ` <span class="sep">·</span> ${countsHtml}` : ''}</div>
        <div class="results-tools"><button type="button" class="btn btn-soft btn-sm" id="results-select-toggle">${state.selecting ? 'Anuluj wybór' : 'Wybierz'}</button></div>
      </div>
      ${chunksHtml}${tagsHtml}${notesHtml}${total ? facetsHtml(state.posts) : ''}
    </div>
    <div id="select-bar-slot">${state.selecting ? selectBarHtml() : ''}</div>
    ${errorsHtml}
    ${body}`;

  // Fill text safely (chunks/notes may contain arbitrary words).
  $$('.chip-resolved', box).forEach((el, i) => {
    el.querySelector('.from').textContent = chunks[i].input;
    el.querySelector('.to').textContent = chunks[i].resolved;
  });
  $$('.query-notes li span', box).forEach((el, i) => { el.textContent = notes[i]; });
  $$('[data-qtag]', box).forEach((b) => {
    b.textContent = b.dataset.qtag;
    b.addEventListener('click', () => {
      const tag = b.dataset.qtag;
      submitQuery(b.dataset.ex === '1' ? `${state.query} -${tag}`.trim() : tag === state.query ? state.query : `${state.query} ${tag}`.trim());
    });
  });
  $$('[data-facet-tag]', box).forEach((b) => b.addEventListener('click', () => {
    const tag = b.dataset.facetTag;
    submitQuery(state.query ? `${state.query} ${tag}`.trim() : tag);
  }));
  $$('[data-facet-year]', box).forEach((b) => b.addEventListener('click', () => {
    const y = Number(b.dataset.facetYear);
    state.filters.createdAfter = `${y}-01-01`;
    state.filters.createdBefore = `${y + 1}-01-01`;
    try { localStorage.setItem('tg_filters', JSON.stringify(state.filters)); } catch {}
    updateFilterUI(); renderSidebarSources();
    state.page = 1; performSearch(false);
  }));
  $$('[data-facet-source]', box).forEach((b) => b.addEventListener('click', () => {
    state.filters.sources = [b.dataset.facetSource];
    try { localStorage.setItem('tg_filters', JSON.stringify(state.filters)); } catch {}
    updateFilterUI(); renderSidebarSources();
    state.page = 1; performSearch(false);
  }));
  wireTiles(box, 'search');
  if (state.exp.horror && state.posts.length >= 100) {
    const tiles = $$('.tile', box);
    tiles[99]?.classList.add('horror-tile');
  }
  wireErrors(box);
  $('#load-more')?.addEventListener('click', () => { state.page++; performSearch(true); });
  const lm = $('#load-more');
  if (lm) {
    const io = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) { io.disconnect(); state.page++; performSearch(true); }
    }, { rootMargin: '600px' });
    io.observe(lm);
  }
  $$('[data-action="goto-settings"]', box).forEach((b) => b.addEventListener('click', () => { window.location.hash = '#/settings'; }));
  $$('[data-action="clear-filters"]', box).forEach((b) => b.addEventListener('click', () => { state.filters = DEFAULT_FILTERS(); updateFilterUI(); renderSidebarSources(); state.page = 1; performSearch(false); }));
  $('#results-select-toggle')?.addEventListener('click', toggleSelecting);
  wireSelectBar(box);
}

function errorCard(e, i) {
  const kind = e.kind || 'upstream';
  const configured = state.sourcesInfo.find((s) => s.id === e.source);
  const action = kind === 'auth' && configured && configured.requires_auth
    ? `<div class="error-actions"><button type="button" class="error-action" data-error-settings="${esc(e.source)}">Dodaj klucz API</button></div>` : '';
  return `<div class="error-card kind-${esc(kind)}" data-error-card="${i}">
    <!-- retry inserted below -->
    <span class="error-ico">${icon('i-alert')}</span>
    <div class="error-body"><div class="error-row"><span class="error-source">${esc(sourceLabel(e.source))}</span><span class="error-msg"></span></div>
    <div class="error-detail"></div>${action}<div class="error-actions"><button type="button" class="error-action" data-error-retry>Ponów wyszukiwanie</button></div></div>
    <button type="button" class="icon-btn error-dismiss" data-error-dismiss="${i}" aria-label="Odrzuć">${icon('i-x')}</button></div>`;
}
function wireErrors(root) {
  (state.lastErrors || []).forEach((e, i) => {
    const card = $(`[data-error-card="${i}"]`, root);
    if (!card) return;
    card.querySelector('.error-msg').textContent = e.message || 'Błąd źródła';
    card.querySelector('.error-detail').textContent = e.kind ? `typ: ${e.kind}` : '';
  });
  $$('[data-error-dismiss]', root).forEach((b) => b.addEventListener('click', () => b.closest('.error-card')?.remove()));
  $$('[data-error-settings]', root).forEach((b) => b.addEventListener('click', () => { window.location.hash = '#/settings'; }));
  $$('[data-error-retry]', root).forEach((b) => b.addEventListener('click', () => { state.page = 1; performSearch(false); }));
}

/* ================================ tiles ============================== */

// Logo platformy w prawym gornym rogu miniaturki: favicon zrodla, w razie
// awarii plakietka z inicjalami (img usuwa sie onerror).
const SOURCE_LOGOS = {
  rule34: ['https://rule34.xxx/favicon.ico', 'R34'],
  gelbooru: ['https://gelbooru.com/favicon.ico', 'GB'],
  e621: ['https://e621.net/favicon.ico', 'E6'],
  danbooru: ['https://danbooru.donmai.us/favicon.ico', 'DB'],
  safebooru: ['https://safebooru.org/favicon.ico', 'SB'],
  konachan: ['https://konachan.com/favicon.ico', 'K'],
  yandere: ['https://yande.re/favicon.ico', 'Y'],
  pornhub: ['https://www.pornhub.com/favicon.ico', 'PH'],
};
function sourceLogoHtml(source, label) {
  const meta = SOURCE_LOGOS[source || ''];
  if (!meta) return '';
  const [src, initials] = meta;
  return `<span class="tile-source-logo" title="${esc(label || source)}" aria-hidden="true"><span class="tile-source-initial">${esc(initials)}</span><img src="${esc(src)}" alt="" loading="lazy" onerror="this.remove()"></span>`;
}

function tileHtml(p, idx, kind) {
  const fav = state.favorites.has(p.uid);
  const isVideo = p.media_type === 'video';
  const isGif = p.media_type === 'gif';
  const dur = fmtDuration(p.duration_ms);
  const badge = isVideo
    ? `<span class="tile-badge badge-video">${icon('i-film')}${dur ? esc(dur) : ''}</span>`
    : isGif ? `<span class="tile-badge badge-video">${icon('i-film')}GIF</span>` : '';
  const dlState = jobStateFor(p.uid);
  return `<div class="tile${fav ? ' is-fav' : ''}${state.seenIds.has(p.uid) ? ' is-seen' : ''}${state.selected.has(p.uid) ? ' is-selected' : ''}" tabindex="0" role="button"
      data-tile="${idx}" data-kind="${kind}" data-uid="${esc(p.uid)}" data-rating="${esc(p.rating || '')}"
      aria-label="${esc(`${p.source_label || p.source} ${p.id}`)}">
    <div class="tile-shimmer"></div>
    <img class="tile-img" src="${esc(mediaUrl(p.preview_url || p.file_url || ''))}" alt="" loading="lazy">
    <span class="tile-select">${icon('i-check')}</span>
    ${badge}
    ${sourceLogoHtml(p.source, p.source_label)}
    <div class="tile-actions">
      <button type="button" class="tile-act tile-act-fav${fav ? ' is-fav' : ''}" data-act="fav" aria-label="Ulubione">${icon(fav ? 'i-heart-fill' : 'i-heart')}</button>
      <button type="button" class="tile-act tile-act-download${dlState === 'done' ? ' is-done' : dlState ? ' is-busy' : ''}" data-act="dl" aria-label="Pobierz">${icon(dlState === 'done' ? 'i-check' : 'i-download')}</button>
      <button type="button" class="tile-act tile-act-copy" data-act="copy" aria-label="Kopiuj adres pliku">${icon('i-copy')}</button>
    </div>
    <div class="tile-overlay"><span class="tile-source">${esc(p.source_label || p.source)}</span><span class="tile-dims">${p.width || ''}${p.width && p.height ? '×' : ''}${p.height || ''}</span></div>
    ${kind === 'favorites' ? `${favTitleFor(p.uid) ? `<div class="fav-zuza-title" data-fav-title="${esc(p.uid)}" title="Kliknij, aby edytować tytuł">${esc(favTitleFor(p.uid))}</div>` : ''}<button type="button" class="fav-zuza-btn" data-zuza-title-btn="${esc(p.uid)}">✨ Zuza tytuł</button>` : ''}
  </div>`;
}

function masonryStyle() {
  const w = { sm: 140, md: 200, lg: 260 }[state.density] || 200;
  return `column-width:${w}px;`;
}
function gridClass() { return `grid${state.selecting ? ' is-selecting' : ''}${state.viewMode === 'list' ? ' list-mode' : ''}${state.viewMode === 'masonry' ? ' masonry-mode' : ''}`; }
function gridStyle() { return state.viewMode === 'masonry' ? masonryStyle() : `grid-template-columns:${densityCols()}`; }

function densityCols() {
  if (state.viewMode === 'list') return '1fr';
  return { sm: 'repeat(auto-fill,minmax(124px,1fr))', lg: 'repeat(auto-fill,minmax(224px,1fr))' }[state.density] || 'repeat(auto-fill,minmax(164px,1fr))';
}
const DENSITY_LABELS = { sm: 'Siatka: mała', md: 'Siatka: średnia', lg: 'Siatka: duża' };

function renderGroups(posts, tileFn) {
  const groups = new Map();
  for (let i = 0; i < posts.length; i++) {
    const k = dateKey(posts[i].created_at) || 'bez-daty';
    if (!groups.has(k)) groups.set(k, []);
    groups.get(k).push(i);
  }
  return `<div class="date-groups">${[...groups.entries()].map(([k, idxs]) => `
    <div class="group-head"><span class="group-title">${k === 'bez-daty' ? 'Bez daty' : esc(fmtDate(k) || k)}</span><span class="group-count">${idxs.length}</span></div>
    <div class="${gridClass()}" style="${gridStyle()}">${idxs.map((i) => tileFn(posts[i], i)).join('')}</div>`).join('')}</div>`;
}

function wireTiles(root, kind) {
  $$('.tile-img', root).forEach((img) => {
    img.addEventListener('load', () => { img.classList.add('loaded'); img.closest('.tile')?.classList.add('is-ready'); });
    img.addEventListener('error', () => {
      const tile = img.closest('.tile');
      if (tile) { tile.classList.add('is-ready'); img.replaceWith(fallbackEl(kind)); }
    });
  });
  $$('.tile', root).forEach((tile) => {
    const idx = Number(tile.dataset.tile);
    const list = kind === 'favorites' ? (state.favoritesView || state.favoritesList) : kind === 'library' ? (state.libraryView || state.library) : state.posts;
    const item = list[idx];
    tile.addEventListener('click', () => {
      if (state.selecting && kind === 'search') { toggleSelected(item.uid); return; }
      if (item) markSeen(item.uid);
      openLightboxFor(list, idx, kind);
    });
    tile.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); tile.click(); }
    });
    // C1: podgląd wideo na miniaturze (hover gra cicho, ruch myszy przewija klatki).
    if (item && item.media_type === 'video' && item.file_url && !window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      let hv = null;
      tile.addEventListener('mouseenter', () => {
        if (hv) return;
        hv = document.createElement('video');
        hv.className = 'tile-img tile-video-preview';
        hv.muted = true; hv.loop = true; hv.playsInline = true; hv.preload = 'metadata';
        hv.src = mediaUrl(item.file_url);
        tile.appendChild(hv);
        hv.play().catch(() => { hv.remove(); hv = null; });
      });
      tile.addEventListener('mousemove', (e) => {
        if (!hv || !Number.isFinite(hv.duration) || hv.duration <= 0) return;
        const r = tile.getBoundingClientRect();
        const frac = Math.min(1, Math.max(0, (e.clientX - r.left) / Math.max(1, r.width)));
        try { hv.currentTime = frac * hv.duration; } catch {}
      });
      tile.addEventListener('mouseleave', () => {
        if (hv) { try { hv.pause(); } catch {} hv.remove(); hv = null; }
      });
    }
    // Long-press enters selection mode (search only).
    let pressTimer = null;
    tile.addEventListener('pointerdown', () => {
      if (kind !== 'search' || state.selecting) return;
      pressTimer = setTimeout(() => { setSelecting(true); toggleSelected(item.uid, true); }, 450);
    });
    ['pointerup', 'pointerleave', 'pointercancel'].forEach((ev) => tile.addEventListener(ev, () => clearTimeout(pressTimer)));
    $('[data-act="fav"]', tile)?.addEventListener('click', (e) => { e.stopPropagation(); toggleFavorite(item, tile); });
    $('[data-act="dl"]', tile)?.addEventListener('click', (e) => { e.stopPropagation(); downloadPost(item, $('[data-act="dl"]', tile)); });
    $('[data-act="copy"]', tile)?.addEventListener('click', (e) => { e.stopPropagation(); copyText(formatCopyLink(item.file_url || item.post_url || '', item)); });
    $('[data-act="del"]', tile)?.addEventListener('click', (e) => { e.stopPropagation(); deleteLibraryItem(item); });
  });
}

function fallbackEl(kind) {
  const d = document.createElement('div');
  d.className = 'tile-fallback';
  d.innerHTML = `${icon(kind === 'library' ? 'i-folder' : 'i-image')}<span>Brak podglądu</span>`;
  return d;
}

/* ============================ selection ============================== */

function toggleSelecting() { setSelecting(!state.selecting); }
function setSelecting(on) {
  state.selecting = on;
  if (!on) state.selected.clear();
  renderSearchResults();
}
function toggleSelected(uid, forceAdd = false) {
  if (forceAdd || !state.selected.has(uid)) state.selected.add(uid);
  else state.selected.delete(uid);
  $$(`.tile[data-uid="${CSS.escape(uid)}"]`).forEach((t) => t.classList.toggle('is-selected', state.selected.has(uid)));
  const slot = $('#select-bar-slot');
  if (slot) slot.innerHTML = state.selecting ? selectBarHtml() : '';
  wireSelectBar(slot);
}
function selectBarHtml() {
  const n = state.selected.size;
  return `<div class="select-bar" style="margin-top:14px">
    <span class="select-count">Wybrano <span>${n}</span></span>
    <button type="button" class="btn btn-primary" id="sel-download" ${n ? '' : 'disabled'}>${icon('i-download')} Pobierz</button>
    <button type="button" class="btn btn-soft" id="sel-all">${icon('i-select')} Zaznacz stronę</button>
    <button type="button" class="btn btn-soft" id="sel-fav" ${n ? '' : 'disabled'}>${icon('i-heart')} Dodaj do ulubionych</button>
    <button type="button" class="btn btn-ghost" id="sel-clear">Anuluj</button>
    <span class="select-hint">Klikaj miniaturki, aby zaznaczać</span></div>`;
}
function wireSelectBar(root) {
  if (!root) return;
  $('#sel-clear', root)?.addEventListener('click', () => setSelecting(false));
  $('#sel-all', root)?.addEventListener('click', () => { state.posts.forEach((p) => state.selected.add(p.uid)); renderSearchResults(); });
  $('#sel-download', root)?.addEventListener('click', async () => {
    const items = state.posts.filter((p) => state.selected.has(p.uid));
    if (items.length) await downloadBatch(items);
    setSelecting(false);
  });
  $('#sel-fav', root)?.addEventListener('click', async () => {
    const items = state.posts.filter((p) => state.selected.has(p.uid));
    for (const p of items) {
      try { await apiJson(`/api/favorites/${encodeURIComponent(p.uid)}`, { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(p) }); state.favorites.set(p.uid, p); }
      catch { /* reported below */ }
    }
    updateBadges();
    toast(`Dodano do ulubionych: ${items.length}`, 'success');
    setSelecting(false);
  });
}

/* ============================= downloads ============================= */

function jobStateFor(uid) {
  const j = state.jobs.find((x) => x.uid === uid);
  if (!j) return null;
  if (j.status === 'done') return 'done';
  if (j.status === 'queued' || j.status === 'running') return 'active';
  return null;
}

async function downloadPost(post, btn) {
  const b = btn || document.activeElement;
  b?.classList.add('is-busy');
  try {
    const data = await apiJson('/api/download', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(post) });
    const job = data.job;
    if (job) state.seenJobs.set(job.id, job.status);
    bumpStat('downloads');
    toast(job && job.status === 'done' ? 'Ten plik jest już w bibliotece.' : 'Dodano do pobierania — śledź postęp w Bibliotece.', job && job.status === 'done' ? 'success' : 'info');
    startJobsPolling(true);
  } catch (e) {
    toast(`Nie udało się pobrać: ${e.message}`, 'error');
  } finally {
    b?.classList.remove('is-busy');
    if (state.route === 'search') refreshTileDownloadStates();
  }
}

async function downloadBatch(items) {
  const slice = items.slice(0, 100);
  try {
    const data = await apiJson('/api/download/batch', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ items: slice }) });
    (data.jobs || []).forEach((j) => state.seenJobs.set(j.id, j.status));
    bumpStat('downloads', slice.length);
    const est = (data.jobs || []).reduce((sum, j) => sum + (j.estimated_bytes || 0), 0);
    toast(`Zlecono pobranie ${slice.length} plików.${est > 0 ? ` (szac. ${fmtBytes(est)})` : ''}`, 'success');
    startJobsPolling(true);
  } catch (e) {
    toast(`Błąd pobierania zbiorczego: ${e.message}`, 'error');
  }
}

function refreshTileDownloadStates() {
  $$('.tile').forEach((tile) => {
    const st = jobStateFor(tile.dataset.uid);
    const btn = $('[data-act="dl"]', tile);
    if (!btn) return;
    btn.classList.toggle('is-done', st === 'done');
    btn.classList.toggle('is-busy', st === 'active');
    btn.innerHTML = icon(st === 'done' ? 'i-check' : 'i-download');
  });
  updateLightboxDownload();
}

async function fetchJobs() {
  try {
    const data = await apiJson('/api/jobs');
    const prev = new Map(state.jobs.map((j) => [j.id, j.status]));
    state.jobs = data.jobs || [];
    let libraryDirty = false;
    for (const job of state.jobs) {
      const was = state.seenJobs.get(job.id) || prev.get(job.id);
      if (was && (was === 'queued' || was === 'running') && was !== job.status) {
        if (job.status === 'done') { toast('Pobieranie zakończone — plik jest w Bibliotece.', 'success'); libraryDirty = true; }
        else if (job.status === 'failed') { toast(`Pobieranie nie powiodło się${job.error ? `: ${job.error}` : '.'}`, 'error'); libraryDirty = true; }
        else if (job.status === 'canceled') { toast('Pobieranie anulowane.', 'info'); libraryDirty = true; }
      }
      state.seenJobs.set(job.id, job.status);
    }
    renderJobs();
    refreshTileDownloadStates();
    if (libraryDirty && state.route === 'library') loadLibrary();
    const stEl = $('#side-status');
    if (stEl) {
      const actN = state.jobs.filter((j) => j.status === 'queued' || j.status === 'running').length;
      stEl.textContent = actN ? `Pobieranie: ${actN} aktywne` : (state.token ? 'Połączono (token)' : 'Połączono lokalnie');
    }
    const active = state.jobs.some((j) => j.status === 'queued' || j.status === 'running');
    if (!active) stopJobsPolling();
    return active;
  } catch {
    return false;
  }
}

function startJobsPolling(immediate = false) {
  if (immediate) fetchJobs();
  if (state.jobsTimer) return;
  state.jobsTimer = setInterval(() => { fetchJobs(); }, 700);
}
function stopJobsPolling() {
  if (state.jobsTimer) { clearInterval(state.jobsTimer); state.jobsTimer = null; }
}

async function cancelJob(id) {
  try {
    await apiJson(`/api/jobs/${encodeURIComponent(id)}/cancel`, { method: 'POST' });
    fetchJobs();
  } catch (e) {
    toast(`Nie udało się anulować: ${e.message}`, 'error');
  }
}

/* ============================== favorites ============================ */

async function loadFavorites(silent = false) {
  try {
    const data = await apiJson('/api/favorites');
    state.favoritesList = data.items || [];
    state.favorites = new Map(state.favoritesList.map((p) => [p.uid, p]));
    updateBadges();
    if (state.route === 'favorites' && !$('#app').hidden) renderFavorites();
    if (state.route === 'search' && state.posts.length) refreshTileFavStates();
  } catch (e) {
    if (!silent) toast(`Błąd ładowania ulubionych: ${e.message}`, 'error');
  }
}

function refreshTileFavStates() {
  $$('.tile').forEach((tile) => {
    const fav = state.favorites.has(tile.dataset.uid);
    tile.classList.toggle('is-fav', fav);
    const btn = $('[data-act="fav"]', tile);
    if (btn) { btn.classList.toggle('is-fav', fav); btn.innerHTML = icon(fav ? 'i-heart-fill' : 'i-heart'); }
  });
}

async function toggleFavorite(post, tileEl) {
  const uid = post.uid;
  const isFav = state.favorites.has(uid);
  try {
    if (isFav) {
      await apiJson(`/api/favorites/${encodeURIComponent(uid)}`, { method: 'DELETE' });
      state.favorites.delete(uid);
      state.favoritesList = state.favoritesList.filter((p) => p.uid !== uid);
      toast('Usunięto z ulubionych.', 'info');
    } else {
      await apiJson(`/api/favorites/${encodeURIComponent(uid)}`, { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(post) });
      state.favorites.set(uid, post);
      state.favoritesList = [post, ...state.favoritesList.filter((p) => p.uid !== uid)];
      bumpStat('favorites');
      toast('Dodano do ulubionych.', 'success');
    }
    updateBadges();
    refreshTileFavStates();
    updateLightboxFav();
    if (state.route === 'favorites') renderFavorites();
  } catch (e) {
    toast(`Błąd ulubionych: ${e.message}`, 'error');
  }
  if (tileEl) tileEl.classList.remove('is-busy');
}

function renderFavorites() {
  const box = $('#favorites-content');
  if (!box) return;
  const fq = (state.favQuery || '').toLowerCase();
  state.favoritesView = (fq
    ? state.favoritesList.filter((p) =>
        p.uid.toLowerCase().includes(fq) ||
        (p.source_label || p.source || '').toLowerCase().includes(fq) ||
        (p.tags || []).some((t) => t.name.toLowerCase().includes(fq)))
    : [...state.favoritesList]).filter(incognitoVisible).filter(aiVisible);
  const sum = $('#favorites-summary');
  if (sum) sum.textContent = state.favoritesList.length
    ? `${state.favoritesView.length} / ${state.favoritesList.length} ulubionych postów`
    : 'Twoje ulubione posty z wszystkich źródeł';
  box.innerHTML = state.favoritesView.length
    ? `<div class="grid-wrap">${renderGroups(state.favoritesView, (p, i) => tileHtml(p, i, 'favorites'))}</div>`
    : (state.incognito && state.favoritesList.length)
      ? stateBox('i-eye-off', 'Ukryto treści 18+', 'Tryb incognito pokazuje tylko bezpieczne (safe) ulubione. Wyłącz incognito, aby zobaczyć pozostałe.', [])
      : stateBox('i-heart', 'Brak ulubionych', 'Kliknij serce na dowolnej miniaturce, aby zapisać ją tutaj.', [{ label: 'Przejdź do wyszukiwania', primary: true, onclick: 'goto-search' }]);
  wireTiles(box, 'favorites');
  bindFavZuzaTitles(box);
  $$('[data-action="goto-search"]', box).forEach((b) => b.addEventListener('click', () => { window.location.hash = '#/search'; }));
}

/* =============================== library ============================= */

function setupLibraryRefresh() {
  $('#library-refresh')?.addEventListener('click', () => loadLibrary());
  const hiddenBtn = $('#library-hidden-toggle');
  const paintHidden = () => hiddenBtn?.setAttribute('aria-pressed', String(state.showHiddenLib));
  paintHidden();
  hiddenBtn?.addEventListener('click', () => {
    state.showHiddenLib = !state.showHiddenLib;
    try { localStorage.setItem('tg_lib_show_hidden', state.showHiddenLib ? '1' : '0'); } catch {}
    paintHidden();
    renderLibraryGrid();
  });
}

function normalizeLibrary(list, idx) {
  return list;
}

function libraryViewItems() {
  const ql = (state.libQuery || '').toLowerCase();
  let items = state.library.filter((it) => incognitoVisible(it) && aiVisible(it) && (state.showHiddenLib || !it.hidden) && (
    !ql ||
    (it.filename || '').toLowerCase().includes(ql) ||
    (it.source_label || it.source || '').toLowerCase().includes(ql) ||
    (it.tags || []).some((t) => t.name.toLowerCase().includes(ql))));
  const byDate = (a, b) => String(b.downloaded_at || '').localeCompare(String(a.downloaded_at || ''));
  if (state.libSort === 'name') items = [...items].sort((a, b) => String(a.filename).localeCompare(String(b.filename)));
  else if (state.libSort === 'size-desc') items = [...items].sort((a, b) => (b.bytes || 0) - (a.bytes || 0));
  else if (state.libSort === 'size-asc') items = [...items].sort((a, b) => (a.bytes || 0) - (b.bytes || 0));
  else items = [...items].sort(byDate);
  return items;
}

function renderLibraryGrid() {
  const box = $('#library-content');
  if (!box) return;
  state.libraryView = libraryViewItems();
  if (!state.libraryView.length) {
    box.innerHTML = state.incognito && state.library.length
      ? stateBox('i-eye-off', 'Ukryto treści 18+', 'Tryb incognito pokazuje tylko bezpieczne (safe) pliki. Wyłącz incognito, aby zobaczyć pozostałe.', [])
      : stateBox('i-folder', 'Nic tu nie pasuje', 'Zmień zapytanie wyszukiwania w bibliotece albo wyczyść filtr.', []);
    return;
  }
  box.innerHTML = `<div class="grid-wrap"><div class="${gridClass()}" style="${gridStyle()}">${state.libraryView.map((it, i) => libraryTileHtml(it, i)).join('')}</div></div>`;
  wireLibraryTiles(box);
}

async function loadLibrary() {
  const box = $('#library-content');
  renderJobs();
  if (!box) return;
  try {
    const data = await apiJson('/api/library');
    state.library = data.items || [];
    updateBadges();
    const sum = $('#library-summary');
    if (sum) sum.textContent = state.library.length
      ? `${state.library.length} plików · ${fmtBytes(data.total_bytes || 0)}`
      : 'Pobrane pliki na tym komputerze';
    if (!state.library.length) {
      box.innerHTML = stateBox('i-folder', 'Biblioteka jest pusta', 'Pobierz zdjęcie lub film z wyników wyszukiwania — pojawi się tutaj.', [{ label: 'Przejdź do wyszukiwania', primary: true, onclick: 'goto-search' }]);
      $$('[data-action="goto-search"]', box).forEach((b) => b.addEventListener('click', () => { window.location.hash = '#/search'; }));
      return;
    }
    renderLibraryGrid();
  } catch (e) {
    box.innerHTML = stateBox('i-alert', 'Nie udało się wczytać biblioteki', e.message, [{ label: 'Spróbuj ponownie', primary: true, onclick: 'retry-library' }]);
    $$('[data-action="retry-library"]', box).forEach((b) => b.addEventListener('click', () => loadLibrary()));
  }
}

function libraryTileHtml(it, idx) {
  const isVideo = it.media_type === 'video' || it.media_type === 'gif';
  const dur = fmtDuration(it.duration_ms);
  const badge = isVideo ? `<span class="tile-badge badge-video">${icon('i-film')}${dur ? esc(dur) : ''}</span>` : '';
  return `<div class="tile" tabindex="0" role="button" data-lib-tile="${idx}" data-filename="${esc(it.filename)}" data-uid="${esc(it.uid)}" data-rating="${esc(it.rating || '')}"
    aria-label="${esc(it.filename)}">
    <div class="tile-shimmer"></div>
    <span class="tile-select">${icon('i-check')}</span>${badge}${sourceLogoHtml(it.source, it.source_label)}
    <div class="tile-actions">
      <button type="button" class="tile-act" data-act="hide" aria-label="${it.hidden ? 'Odkryj plik' : 'Ukryj plik'}">${icon('i-eye')}</button>
      <button type="button" class="tile-act tile-act-del" data-act="del" aria-label="Usuń z biblioteki">${icon('i-trash')}</button>
    </div>
    <div class="tile-overlay"><span class="tile-source"></span><span class="tile-dims">${it.width || ''}${it.width && it.height ? '×' : ''}${it.height || ''}</span></div>
  </div>`;
}

function wireLibraryTiles(root) {
  const io = new IntersectionObserver((entries) => {
    for (const en of entries) {
      if (!en.isIntersecting) continue;
      io.unobserve(en.target);
      const tile = en.target;
      const idx = Number(tile.dataset.libTile);
      const item = state.libraryView[idx];
      const label = $('.tile-source', tile);
      if (label) label.textContent = `${item.source_label || item.source} #${item.post_id || ''}`;
      blobUrl(item.filename).then(async (url) => {
        if (!tile.isConnected) return;
        let media;
        let mediaSrc = url;
        let handledError = false;
        if (item.media_type === 'video') {
          // Poster z serwera (klatka z ffmpeg); przy bledzie podmieniamy na <video>.
          media = document.createElement('img');
          media.alt = '';
          media.addEventListener('load', () => { media.classList.add('loaded'); tile.classList.add('is-ready'); });
          media.addEventListener('error', () => {
            if (!tile.isConnected) return;
            const v = document.createElement('video');
            v.muted = true; v.playsInline = true; v.preload = 'metadata';
            v.className = 'tile-img loaded';
            v.src = url;
            tile.classList.add('is-ready');
            media.replaceWith(v);
          }, { once: true });
          handledError = true;
          mediaSrc = await blobUrl(item.filename, true).catch(() => url);
          if (!tile.isConnected) return;
        } else {
          media = document.createElement('img');
          media.alt = '';
          media.addEventListener('load', () => { media.classList.add('loaded'); tile.classList.add('is-ready'); });
        }
        media.className = 'tile-img';
        media.src = mediaSrc;
        if (!handledError) {
          media.addEventListener('error', () => { tile.classList.add('is-ready'); media.replaceWith(fallbackEl('library')); }, { once: true });
        }
        tile.insertBefore(media, tile.firstChild.nextSibling);
      }).catch(() => {
        if (tile.isConnected) { tile.classList.add('is-ready'); tile.insertBefore(fallbackEl('library'), tile.firstChild.nextSibling); }
      });
    }
  }, { rootMargin: '240px' });
  $$('[data-lib-tile]', root).forEach((tile) => {
    io.observe(tile);
    const idx = Number(tile.dataset.libTile);
    const item = state.libraryView[idx];
    tile.addEventListener('click', () => { markSeen(item?.uid); openLightboxFor(state.libraryView, idx, 'library'); });
    tile.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); tile.click(); } });
    $('[data-act="del"]', tile)?.addEventListener('click', (e) => { e.stopPropagation(); deleteLibraryItem(item); });
    $('[data-act="hide"]', tile)?.addEventListener('click', async (e) => {
      e.stopPropagation();
      try {
        await apiJson(`/api/library/${encodeURIComponent(item.uid)}/hidden`, { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ hidden: !item.hidden }) });
        toast(item.hidden ? 'Plik odkryty.' : 'Plik ukryty (widoczny po włączeniu „Pokaż ukryte”).', 'success');
        loadLibrary();
      } catch (err) { toast(`Nie udało się zmienić ukrycia: ${err.message}`, 'error'); }
    });
  });
}

async function deleteLibraryItem(item) {
  const name = item.filename || item.uid;
  if (!(await confirmDialog(`Usunąć ${name} z biblioteki? Plik zostanie usunięty z dysku.`, 'Usuń'))) return;
  try {
    await apiJson(`/api/library/${encodeURIComponent(item.uid)}`, { method: 'DELETE' });
    revokeBlobs();
    toast('Usunięto z biblioteki.', 'success');
    closeLightbox();
    if (state.route === 'library') loadLibrary();
    loadFavorites(true).catch(() => {});
  } catch (e) {
    toast(`Nie udało się usunąć: ${e.message}`, 'error');
  }
}

const JOB_STATUS_PL = { queued: 'W kolejce', running: 'Pobieranie', done: 'Gotowe', failed: 'Niepowodzenie', canceled: 'Anulowano' };

function renderJobs() {
  const box = $('#library-jobs');
  if (!box) return;
  const jobs = state.jobs;
  if (!jobs.length) { box.hidden = true; box.innerHTML = ''; return; }
  box.hidden = false;
  const rows = jobs.slice(0, 12).map((j) => {
    const pct = j.total_bytes ? Math.min(100, Math.round(((j.bytes || 0) / j.total_bytes) * 100)) : null;
    const progressCls = j.status === 'done' ? ' is-done' : j.status === 'failed' ? ' is-failed' : pct == null ? ' is-indeterminate' : '';
    const thumb = j.preview_url
      ? `<span class="job-thumb"><img src="${esc(j.preview_url)}" alt="" loading="lazy"></span>`
      : `<span class="job-thumb">${icon(j.media_type === 'video' ? 'i-film' : 'i-image')}</span>`;
    const cancel = (j.status === 'queued' || j.status === 'running')
      ? `<button type="button" class="icon-btn job-cancel" data-job-cancel="${esc(j.id)}" aria-label="Anuluj pobieranie">${icon('i-x')}</button>` : '';
    const retry = (j.status === 'failed' || j.status === 'canceled')
      ? `<button type="button" class="icon-btn job-retry" data-job-retry="${esc(j.id)}" aria-label="Ponów pobieranie" title="Ponów pobieranie">${icon('i-refresh')}</button>` : '';
    const err = j.error ? `<div class="job-error">${icon('i-alert')}<span></span></div>` : '';
    const kindCls = j.status === 'failed' ? ' job-failed' : '';
    return `<div class="job${kindCls}">${thumb}
      <div class="job-main">
        <div class="job-top"><span class="job-name">${esc(j.filename || j.uid)}</span><span class="job-pct">${pct != null ? pct + '%' : ''}</span></div>
        <div class="job-sub"><span class="status">${esc(JOB_STATUS_PL[j.status] || j.status)}</span><span>${fmtBytes(j.bytes || 0)}${j.total_bytes ? ' / ' + fmtBytes(j.total_bytes) : ''}</span></div>
        <div class="progress${progressCls}"><div class="progress-bar" style="width:${pct ?? 0}%"></div></div>
        ${err}
      </div>
      <div class="job-actions">${retry}${cancel}</div></div>`;
  }).join('');
  box.innerHTML = `<div class="jobs-card"><div class="jobs-head">${icon('i-download')} Pobieranie (${jobs.filter((j) => j.status === 'queued' || j.status === 'running').length} aktywne)</div>${rows}</div>`;
  jobs.slice(0, 12).forEach((j, i) => {
    if (j.error) {
      const el = $$('.job-error span', box)[i];
      if (el) el.textContent = j.error;
    }
  });
  $$('[data-job-cancel]', box).forEach((b) => b.addEventListener('click', () => cancelJob(b.dataset.jobCancel)));
  $$('[data-job-retry]', box).forEach((b) => b.addEventListener('click', async () => {
    try {
      const data = await apiJson(`/api/jobs/${encodeURIComponent(b.dataset.jobRetry)}/retry`, { method: 'POST' });
      if (data.job) state.seenJobs.set(data.job.id, data.job.status);
      toast('Ponownie zlecono pobieranie.', 'success');
      startJobsPolling(true);
    } catch (e) { toast(`Nie udało się ponowić: ${e.message}`, 'error'); }
  }));
}

/* ============================== lightbox ============================= */

function setupLightboxShell() {
  $('#lb-close')?.addEventListener('click', closeLightbox);
  $('#lb-prev')?.addEventListener('click', () => stepLightbox(-1));
  $('#lb-next')?.addEventListener('click', () => stepLightbox(1));
  $('#lb-fav')?.addEventListener('click', () => {
    const p = currentLbItem();
    if (p && state.lb.kind !== 'library') toggleFavorite(p);
  });
  $('#lb-info-btn')?.addEventListener('click', () => {
    const lb = $('#lightbox');
    const open = lb.classList.toggle('info-open');
    $('#lb-info-btn').setAttribute('aria-pressed', String(open));
  });
  $('#lb-download')?.addEventListener('click', () => {
    const p = currentLbItem();
    if (p && state.lb.kind !== 'library') downloadPost(p, $('#lb-download'));
  });
  $('#lb-delete')?.addEventListener('click', () => {
    const p = currentLbItem();
    if (p && state.lb.kind === 'library') deleteLibraryItem(p);
  });
  $$('[data-lb-close]').forEach((el) => el.addEventListener('click', closeLightbox));
  document.addEventListener('keydown', (e) => {
    const lb = $('#lightbox');
    if (!lb || lb.hidden) return;
    if (e.key === 'Escape') closeLightbox();
    else if (e.key === 'ArrowRight') stepLightbox(1);
    else if (e.key === 'ArrowLeft') stepLightbox(-1);
    else if (e.key === 'i' || e.key === 'I') { $('#lb-info-btn')?.click(); }
  });
  // Fullscreen + slideshow buttons (injected into the existing actions bar).
  const actions = $('.lb-actions');
  if (actions && !$('#lb-fullscreen')) {
    const fsBtn = document.createElement('button');
    fsBtn.type = 'button';
    fsBtn.className = 'lb-btn lb-btn-round';
    fsBtn.id = 'lb-fullscreen';
    fsBtn.setAttribute('aria-label', 'Pełny ekran');
    fsBtn.innerHTML = icon('i-grid');
    fsBtn.addEventListener('click', () => {
      if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
      else lb?.requestFullscreen?.().catch(() => toast('Pełny ekran niedostępny.', 'error'));
    });
    actions.appendChild(fsBtn);
    const showBtn = document.createElement('button');
    showBtn.type = 'button';
    showBtn.className = 'lb-btn lb-btn-round';
    showBtn.id = 'lb-slideshow';
    showBtn.setAttribute('aria-label', 'Pokaz slajdów');
    showBtn.setAttribute('aria-pressed', 'false');
    showBtn.innerHTML = icon('i-play');
    showBtn.addEventListener('click', () => {
      if (state.lbSlideshow) {
        clearInterval(state.lbSlideshow);
        state.lbSlideshow = null;
        showBtn.setAttribute('aria-pressed', 'false');
      } else {
        showBtn.setAttribute('aria-pressed', 'true');
        const tick = () => {
          if (state.lb.index >= state.lb.items.length - 1) { clearTimeout(state.lbSlideshow); state.lbSlideshow = null; showBtn.setAttribute('aria-pressed', 'false'); return; }
          stepLightbox(1);
          state.lbSlideshow = setTimeout(tick, hrRotationMs());
        };
        state.lbSlideshow = setTimeout(tick, hrRotationMs());
      }
    });
    actions.appendChild(showBtn);
  }
}

function openLightboxFor(list, idx, kind) {
  state.lb = { items: list, index: idx, kind };
  const lb = $('#lightbox');
  lb.hidden = false;
  document.body.style.overflow = 'hidden';
  renderLightboxItem();
  bumpHeat(5);
  resetLbZuza();
  recordSeen(currentLbItem());
  pulseCategoryForPost(currentLbItem());
  if (localStorage.getItem('tg_zuza_autocomment') === '1' || zuzaDirectorOn()) zuzaCommentForCurrent();
}
function currentLbItem() { return state.lb.items[state.lb.index] || null; }
function stepLightbox(d) {
  const n = state.lb.items.length;
  const next = state.lb.index + d;
  if (next < 0 || next >= n) return;
  state.lb.index = next;
  renderLightboxItem();
}

function closeLightbox() {
  const lb = $('#lightbox');
  if (!lb || lb.hidden) return;
  if (state.lbSlideshow) { clearInterval(state.lbSlideshow); state.lbSlideshow = null; $('#lb-slideshow')?.setAttribute('aria-pressed', 'false'); }
  stopSpacescan();
  stopVideoHapticsLoop();
  try { speechSynthesis.cancel(); } catch {}
  const media = $('#lb-media');
  media?.querySelectorAll('video').forEach((v) => { try { v.pause(); } catch {} });
  if (media) media.innerHTML = '';
  lb.hidden = true;
  lb.classList.remove('info-open');
  $('#lb-info-btn')?.setAttribute('aria-pressed', 'false');
  document.body.style.overflow = '';
}

let vh = { ctx: null, analyser: null, source: null, timer: null, video: null, envelope: [], intervals: [], lastBeatAt: 0, lastVocalAt: 0, silentTicks: 0 };
function syncRangeFill(el) {
  if (!el) return;
  const min = Number(el.min || 0), max = Number(el.max || 100), v = Number(el.value || min);
  const pct = max > min ? ((v - min) / (max - min)) * 100 : 0;
  el.style.setProperty('--p', `${pct}%`);
}
function vibrateDevice(pattern, strength = 0.6) {
  try { if (navigator.vibrate) { navigator.vibrate(pattern); return; } } catch {}
  const total = Array.isArray(pattern) ? pattern.reduce((a, b) => a + b, 0) : pattern;
  if (dsHid.device && total <= 140) {
    // Rytm przez WebHID: naprzemiennie trigger L/R + lekki silnik po tej stronie (efekt 3D).
    vhBeatSide = !vhBeatSide;
    const m = Math.round(strength * 130);
    dsHidApply({ lt: vhBeatSide ? strength : 0, rt: vhBeatSide ? 0 : strength, lm: vhBeatSide ? m : 0, rm: vhBeatSide ? 0 : m }, Math.max(60, total));
    return;
  }
  const gp = pickGamepad();
  if (gp && isDualSense(gp) && total <= 140) {
    // Krotki rytm: adaptacyjne triggery DualSense (odczuwalny opor pulsu), bez glownego rumble.
    rumblePad({ duration: Math.max(60, total), strong: strength * 0.35, left: strength, right: strength, triggerMs: Math.max(60, total) });
    return;
  }
  rumblePad({ duration: Math.max(60, total), strong: strength, weak: strength * 0.6 });
}
function stopVideoHapticsLoop() {
  if (vh.timer) { clearInterval(vh.timer); vh.timer = null; }
}
function pitchHz(data, sampleRate) {
  let best = -1, bestCorr = 0;
  const maxLag = Math.floor(data.length / 2);
  for (let lag = Math.floor(sampleRate / 400); lag <= Math.floor(sampleRate / 80); lag++) {
    let corr = 0;
    for (let i = 0; i < maxLag; i++) corr += data[i] * data[i + lag];
    if (corr > bestCorr) { bestCorr = corr; best = lag; }
  }
  return best > 0 ? sampleRate / best : 0;
}
const VH_BEAT_COLORS = [[255, 40, 120], [255, 120, 40], [170, 60, 255], [40, 180, 255]];
function vhLightbarBeat() {
  if (!dsHid.device) return;
  vh.beatColorIdx = ((vh.beatColorIdx || 0) + 1) % VH_BEAT_COLORS.length;
  dsHidApply({ lightbar: VH_BEAT_COLORS[vh.beatColorIdx] }, 0);
}
function vhLightbarVocal() {
  if (!dsHid.device) return;
  dsHidApply({ lightbar: [255, 230, 255] }, 0);
}
function attachVideoHaptics(video) {
  stopVideoHapticsLoop();
  if (!state.exp.videohaptics) return;
  try {
    vh.ctx = vh.ctx || new (window.AudioContext || window.webkitAudioContext)();
    const ctx = vh.ctx;
    if (ctx.state === 'suspended') ctx.resume().catch(() => {});
    if (vh.source) { try { vh.source.disconnect(); } catch {} }
    vh.source = ctx.createMediaElementSource(video);
    vh.analyser = ctx.createAnalyser();
    vh.analyser.fftSize = 2048;
    vh.source.connect(vh.analyser);
    vh.analyser.connect(ctx.destination);
    vh.video = video;
    vh.envelope = []; vh.intervals = []; vh.lastBeatAt = 0; vh.lastVocalAt = 0; vh.silentTicks = 0;
    const data = new Float32Array(vh.analyser.fftSize);
    vh.timer = setInterval(() => {
      if (!vh.analyser || !vh.video || vh.video.paused || vh.video.ended) return;
      vh.analyser.getFloatTimeDomainData(data);
      let rms = 0;
      for (const v of data) rms += v * v;
      rms = Math.sqrt(rms / data.length);
      if (rms < 0.0015) {
        vh.silentTicks++;
        if (vh.silentTicks === 30) toast('Wideo: analiza audio wyciszona (CORS albo brak dźwięku) — wibracje niedostępne dla tego pliku.', 'info');
        return;
      }
      vh.silentTicks = 0;
      vh.envelope.push(rms);
      if (vh.envelope.length > 40) vh.envelope.shift();
      const avg = vh.envelope.reduce((a, b) => a + b, 0) / vh.envelope.length;
      const now = performance.now();
      if (rms > Math.max(0.09, avg * 2.1) && now - vh.lastBeatAt > 180) {
        if (vh.lastBeatAt > 0) {
          const iv = now - vh.lastBeatAt;
          if (iv >= 250 && iv <= 2000) { vh.intervals.push(iv); if (vh.intervals.length > 6) vh.intervals.shift(); }
        }
        vh.lastBeatAt = now;
        const ivs = vh.intervals;
        if (ivs.length >= 3 && Math.max(...ivs) <= Math.min(...ivs) * 1.35) { vibrateDevice([70, 45], 0.85); vhLightbarBeat(); }
      } else if (vh.lastBeatAt > 0 && vh.intervals.length >= 3) {
        const period = vh.intervals.reduce((a, b) => a + b, 0) / vh.intervals.length;
        if (now - vh.lastBeatAt >= period - 30) { vibrateDevice([70, 45], 0.85); vh.lastBeatAt = now; vhLightbarBeat(); }
      }
      if (now - vh.lastVocalAt > 1400 && rms > 0.03) {
        const f = pitchHz(data, ctx.sampleRate);
        if (f >= 80 && f <= 400) { vh.lastVocalAt = now; vibrateDevice([190, 60, 190], 0.65); vhLightbarVocal(); }
      }
    }, 100);
  } catch {}
}

async function renderLightboxItem() {
  const p = currentLbItem();
  sonifyPost(p);
  asmrRead(p);
  ledForPost(p);
  gamepadHaptics(p);
  startSpacescan();
  const lb = $('#lightbox');
  const media = $('#lb-media');
  const info = $('#lb-info');
  if (!p || !media || !info) return;
  const isLib = state.lb.kind === 'library';
  media.classList.remove('zoomed');
  media.innerHTML = '<span class="lb-spinner"></span>';

  $('#lb-counter').textContent = `${state.lb.index + 1} / ${state.lb.items.length}`;
  $('#lb-prev').disabled = state.lb.index <= 0;
  $('#lb-next').disabled = state.lb.index >= state.lb.items.length - 1;
  $('#lb-fav').style.display = isLib ? 'none' : '';
  $('#lb-download').style.display = isLib ? 'none' : '';
  $('#lb-delete').hidden = !isLib;
  const ext = $('#lb-external');
  if (p.post_url) { ext.href = p.post_url; ext.style.display = ''; } else ext.style.display = 'none';

  renderLightboxInfo(p, isLib);
  updateLightboxFav();
  updateLightboxDownload();

  try {
    let src = isLib ? await blobUrl(p.filename) : p.file_url;
    if (!src && !isLib && p.source === 'pornhub' && p.post_url) {
      // Pornhub: plik bezposredni rozwiazywany leniwie (szybkie wyszukiwanie).
      const resolved = await apiJson('/api/posts/resolve', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ source: p.source, post_url: p.post_url }) });
      if (resolved.file_url) { p.file_url = resolved.file_url; src = resolved.file_url; }
    }
    if (!src) throw new Error('Brak adresu pliku.');
    if (currentLbItem() !== p) return; // navigated away meanwhile
    media.innerHTML = '';
    let el;
    if (p.media_type === 'video') {
      el = document.createElement('video');
      el.controls = true; el.autoplay = true; el.playsInline = true; el.preload = 'auto';
    } else {
      el = document.createElement('img');
      el.alt = `${p.source_label || p.source || ''} ${p.id || p.post_id || ''}`;
      if (state.lb.kind === 'search' || state.lb.kind === 'favorites') el.src = p.sample_url && p.media_type !== 'video' ? p.sample_url : src;
      el.addEventListener('click', () => media.classList.toggle('zoomed'));
    }
    el.src = isLib ? src : mediaUrl(src);
    el.addEventListener('error', () => showLbError(p, isLib), { once: true });
    media.appendChild(el);
    if (el.tagName === 'VIDEO') attachVideoHaptics(el);
  } catch {
    if (currentLbItem() === p) showLbError(p, isLib);
  }
}

function showLbError(p, isLib) {
  const media = $('#lb-media');
  if (!media) return;
  media.innerHTML = `<div class="lb-error">${icon('i-alert')}
    <div class="lb-error-title">Nie udało się wczytać pliku</div>
    <div class="lb-error-text">Serwer źródłowy mógł usunąć ten plik albo połączenie zostało przerwane.</div>
    <div class="lb-error-actions">
      ${p.post_url ? `<a class="btn" href="${esc(p.post_url)}" target="_blank" rel="noopener noreferrer">Otwórz w źródle</a>` : ''}
      ${!isLib && p.file_url ? `<a class="btn" href="${esc(p.file_url)}" target="_blank" rel="noopener noreferrer">Oryginalny plik</a>` : ''}
      <button type="button" class="btn" id="lb-retry">Spróbuj ponownie</button>
    </div></div>`;
  $('#lb-retry')?.addEventListener('click', renderLightboxItem);
}

function updateLightboxFav() {
  const p = currentLbItem();
  const btn = $('#lb-fav');
  if (!btn || !p) return;
  const fav = state.favorites.has(p.uid);
  btn.classList.toggle('is-fav', fav);
  btn.setAttribute('aria-pressed', String(fav));
  btn.setAttribute('aria-label', fav ? 'Usuń z ulubionych' : 'Dodaj do ulubionych');
  btn.innerHTML = icon(fav ? 'i-heart-fill' : 'i-heart');
}

function updateLightboxDownload() {
  const p = currentLbItem();
  const btn = $('#lb-download');
  const label = $('#lb-download-label');
  if (!btn || !p || state.lb.kind === 'library') return;
  const st = jobStateFor(p.uid);
  btn.classList.toggle('is-done', st === 'done');
  btn.classList.toggle('is-busy', st === 'active');
  if (label) label.textContent = st === 'done' ? 'W bibliotece' : st === 'active' ? 'Pobieranie…' : 'Pobierz';
}

function renderLightboxInfo(p, isLib) {
  const info = $('#lb-info');
  if (!info) return;
  const idLabel = p.id || p.post_id || '';
  const title = `${p.source_label || p.source || ''} #${idLabel}`.trim();
  const stats = [
    ['Rozdzielczość', p.width && p.height ? `${p.width}×${p.height}` : '—'],
    ['Typ', `${(p.media_type || '—')}${p.file_ext ? ' · ' + p.file_ext : ''}`],
    ['Ocena', RATING_LABELS[p.rating] || p.rating || '—'],
    ...(p.score != null ? [['Wynik', String(p.score)]] : []),
    ...(p.favorites_count != null ? [['Ulubione', String(p.favorites_count)]] : []),
    ...(p.file_size != null ? [['Rozmiar pliku', fmtBytes(p.file_size)]] : []),
    ...(p.bytes != null ? [['Rozmiar na dysku', fmtBytes(p.bytes)]] : []),
    ...(fmtDuration(p.duration_ms) ? [['Czas trwania', fmtDuration(p.duration_ms)]] : []),
    ...(fmtDate(p.created_at) ? [['Data publikacji', fmtDate(p.created_at)]] : []),
    ...(isLib && fmtDate(p.downloaded_at) ? [['Pobrano', fmtDate(p.downloaded_at)]] : []),
    ...(p.md5 ? [['MD5', p.md5]] : []),
  ];
  const KIND_ORDER = ['general', 'artist', 'character', 'copyright', 'species', 'meta', 'lore'];
  const byKind = new Map();
  for (const t of p.tags || []) {
    const k = t.kind || 'general';
    if (!byKind.has(k)) byKind.set(k, []);
    byKind.get(k).push(t.name);
  }
  const kindTitle = { general: 'Tagi', artist: 'Artyści', character: 'Postacie', copyright: 'Serie', species: 'Gatunki', meta: 'Meta', lore: 'Szczegóły' };
  const tagsHtml = KIND_ORDER.filter((k) => byKind.has(k)).map((k) => `
    <div class="info-section"><div class="info-section-title">${icon('i-search')} ${esc(kindTitle[k] || k)}</div>
    <div class="tag-chips">${byKind.get(k).map((n) => `<button type="button" class="tag-chip kind-${esc(k)}" data-info-tag="${esc(n)}"></button>`).join('')}</div></div>`).join('');
  const links = [];
  if (p.post_url) links.push(['i-external', 'Otwórz post w źródle', p.post_url]);
  if (!isLib && p.file_url) links.push(['i-download', 'Oryginalny plik', p.file_url]);
  if (p.source_url) links.push(['i-globe', 'Strona autora', p.source_url]);
  const linksHtml = links.length
    ? `<div class="info-section"><div class="info-section-title">${icon('i-external')} Linki</div><div class="info-links">${links.map(([ic, label, href]) => `<a class="info-link" href="${esc(href)}" target="_blank" rel="noopener noreferrer">${icon(ic)}<span>${esc(label)}</span><span class="ext">${icon('i-external')}</span></a>`).join('')}</div></div>`
    : '';

  info.innerHTML = `
    <div class="info-head"><span class="info-source"><i></i>${esc(p.source_label || p.source || 'nieznane')}</span>
      <button type="button" class="info-close" id="lb-info-close" aria-label="Zamknij informacje">${icon('i-x')}</button></div>
    <div class="info-title"></div>
    <div class="info-sub">${esc([RATING_LABELS[p.rating] || p.rating, p.file_ext, fmtDate(p.created_at)].filter(Boolean).join(' · ') || (isLib ? p.filename || '' : ''))}</div>
    <div class="info-stats">${stats.map(([k, v]) => `<div class="info-stat"><div class="info-stat-label">${esc(k)}</div><div class="info-stat-value"></div></div>`).join('')}</div>
    ${tagsHtml || '<div class="info-section"><div class="info-empty">Brak tagów.</div></div>'}
    ${linksHtml}
    ${isLib ? `<div class="info-section"><div class="info-links"><select id="lb-open-app" class="input input-sm" aria-label="Aplikacja do otwarcia pliku" style="max-width:150px"><option value="default">Domyślna</option><option value="mpv">mpv</option><option value="vlc">VLC</option><option value="gimp">GIMP</option><option value="krita">Krita</option><option value="eog">EOG</option></select><button type="button" class="info-link" id="lb-open-file">${icon('i-external')}<span>Otwórz w aplikacji</span></button></div></div>` : ''}
    ${!isLib ? `<div class="info-section"><div class="info-links"><button type="button" class="info-link" id="lb-copy-file">${icon('i-copy')}<span>Kopiuj adres pliku</span></button><select id="lb-copy-fmt" class="input input-sm" aria-label="Format kopiowanego linku" style="max-width:130px">${COPY_FMTS.map(([v, l]) => `<option value="${v}"${state.copyFmt === v ? ' selected' : ''}>${l}</option>`).join('')}</select>${p.sample_url ? `<button type="button" class="info-link" id="lb-sample-download">${icon('i-download')}<span>Pobierz podgląd (sample)</span></button>` : ''}</div></div>` : ''}
    ${isLib ? `<div class="info-section"><div class="info-links"><button type="button" class="info-link danger" id="lb-info-delete">${icon('i-trash')}<span>Usuń z biblioteki</span></button></div></div>` : ''}`;
  $('.info-title', info).textContent = title;
  $$('.info-stat-value', info).forEach((el, i) => { el.textContent = stats[i][1]; });
  $$('[data-info-tag]', info).forEach((b) => {
    b.textContent = b.dataset.infoTag;
    b.addEventListener('click', () => { closeLightbox(); submitQuery(b.dataset.infoTag); });
  });
  $('#lb-info-close')?.addEventListener('click', () => {
    $('#lightbox').classList.remove('info-open');
    $('#lb-info-btn')?.setAttribute('aria-pressed', 'false');
  });
  $('#lb-info-delete')?.addEventListener('click', () => deleteLibraryItem(p));
  $('#lb-copy-file')?.addEventListener('click', () => copyText(formatCopyLink(p.file_url || '', p)));
  $('#lb-copy-fmt')?.addEventListener('change', (e) => {
    state.copyFmt = e.target.value;
    try { localStorage.setItem('tg_copyfmt', state.copyFmt); } catch {}
    toast(`Format kopiowania: ${state.copyFmt}.`, 'info');
  });
  $('#lb-open-file')?.addEventListener('click', async () => {
    const app = $('#lb-open-app')?.value || 'default';
    try {
      await apiJson('/api/library/open', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ filename: p.filename, app }) });
      toast(`Otwarto w: ${app}.`, 'success');
    } catch (e) { toast(`Nie udało się otworzyć: ${e.message}`, 'error'); }
  });
  $('#lb-sample-download')?.addEventListener('click', () => downloadPost({ ...p, file_url: p.sample_url }));
  {
    const mediaEl = $('#lb-media');
    const inner = mediaEl?.querySelector('img, video');
    if (mediaEl && inner) {
      if (state.exp.pseudo3d) {
        mediaEl.onmousemove = (e) => {
          const r = mediaEl.getBoundingClientRect();
          const dx = (e.clientX - r.left) / Math.max(1, r.width) - 0.5;
          const dy = (e.clientY - r.top) / Math.max(1, r.height) - 0.5;
          inner.style.transform = `scale(1.18) translate(${-dx * 26}px, ${-dy * 26}px)`;
        };
        mediaEl.onmouseleave = () => { inner.style.transform = ''; };
      } else { mediaEl.onmousemove = null; mediaEl.onmouseleave = null; }
      if (state.exp.gestures) {
        let pts = null;
        mediaEl.onmousedown = (e) => { pts = [{ x: e.clientX, y: e.clientY }]; };
        mediaEl.onmousemove = (e) => { if (pts) pts.push({ x: e.clientX, y: e.clientY }); };
        mediaEl.onmouseup = (e) => {
          if (!pts) return;
          pts.push({ x: e.clientX, y: e.clientY });
          const g = classifyGesture(pts);
          pts = null;
          if (g === 'circle') toggleFavorite(p);
          else if (g === 'right') stepLightbox(1);
          else if (g === 'z') {
            const i = state.posts.indexOf(p);
            if (i >= 0) state.posts.splice(i, 1);
            markSeen(p.uid);
            toast('Ukryto z bieżących wyników.', 'info');
            closeLightbox();
            renderSearchResults();
          }
          if (g) e.preventDefault();
        };
      } else { mediaEl.onmousedown = null; mediaEl.onmouseup = null; }
    }
  }
}

/* =============================== filters ============================= */

let pendingFilters = null;

function activeFilterCount(f) {
  let n = 0;
  if (f.media !== 'all') n++;
  if (f.ratings.length !== 3) n++;
  if (f.sort !== 'relevance') n++;
  if (f.minWidth > 0 || f.minHeight > 0 || f.maxWidth > 0 || f.maxHeight > 0) n++;
  if (f.minDuration > 0 || f.maxDuration > 0) n++;
  if (f.minScore !== 0) n++;
  if (f.sources.length) n++;
  if (!f.smart) n++;
  if (f.ai && f.ai !== 'all') n++;
  if (f.createdAfter || f.createdBefore) n++;
  return n;
}

function updateFilterUI() {
  const n = activeFilterCount(state.filters);
  const badge = $('#filter-count');
  if (badge) { badge.hidden = n === 0; badge.textContent = n; }
  $('#filter-toggle')?.classList.toggle('has-filters', n > 0);
  const box = $('#active-filters');
  if (!box) return;
  const f = state.filters;
  const chips = [];
  if (f.media !== 'all') chips.push(MEDIA_LABELS[f.media]);
  if (f.ratings.length !== 3) chips.push(f.ratings.map((r) => RATING_LABELS[r] || r).join(', '));
  if (f.sort !== 'relevance') chips.push(SORT_LABELS[f.sort]);
  if (f.minWidth > 0) chips.push(`szer. ≥ ${f.minWidth}`);
  if (f.minHeight > 0) chips.push(`wys. ≥ ${f.minHeight}`);
  if (f.maxWidth > 0) chips.push(`szer. ≤ ${f.maxWidth}`);
  if (f.maxHeight > 0) chips.push(`wys. ≤ ${f.maxHeight}`);
  if (f.minDuration > 0) chips.push(`≥ ${f.minDuration}s`);
  if (f.maxDuration > 0) chips.push(`≤ ${f.maxDuration}s`);
  if (f.minScore !== 0) chips.push(`wynik ≥ ${f.minScore}`);
  if (f.sources.length) chips.push(f.sources.map(sourceLabel).join(', '));
  if (!f.smart) chips.push('bez tłumaczenia');
  if (f.ai && f.ai !== 'all') chips.push(AI_LABELS[f.ai] || f.ai);
  if (f.createdAfter || f.createdBefore) chips.push(`lata: ${f.createdAfter || '…'} – ${f.createdBefore || '…'}`);
  box.innerHTML = chips.map((c) => `<span class="filter-tag"></span>`).join('');
  $$('.filter-tag', box).forEach((el, i) => { el.textContent = chips[i]; });
}

function setupFiltersShell() {
  const layer = $('#filter-layer');
  $('#filter-toggle')?.addEventListener('click', () => {
    pendingFilters = JSON.parse(JSON.stringify(state.filters));
    renderFilterBody();
    layer.hidden = false;
  });
  $$('[data-filter-close]').forEach((el) => el.addEventListener('click', () => { layer.hidden = true; }));
  $('#filter-reset')?.addEventListener('click', () => {
    pendingFilters = DEFAULT_FILTERS();
    renderFilterBody();
  });
  $('#filter-apply')?.addEventListener('click', () => {
    if (pendingFilters) state.filters = pendingFilters;
    try { localStorage.setItem('tg_filters', JSON.stringify(state.filters)); } catch {}
    pendingFilters = null;
    layer.hidden = true;
    updateFilterUI();
    renderSidebarSources();
    if (state.query || state.browseAll) { state.page = 1; performSearch(false); }
    else if (state.route === 'library') renderLibraryGrid();
    else if (state.route === 'favorites') renderFavorites();
  });
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && layer && !layer.hidden) layer.hidden = true;
  });
}

function segHtml(name, options, current) {
  return `<div class="segmented" role="radiogroup" data-seg="${name}">${options.map(([v, label]) =>
    `<button type="button" class="seg" role="radio" aria-checked="${String(current === v)}" data-seg-val="${esc(v)}">${esc(label)}</button>`).join('')}</div>`;
}
function numField(label, key, val) {
  return `<label class="num-field"><span>${esc(label)}</span><input class="input input-sm" type="number" min="0" step="any" data-num="${key}" value="${esc(val || '')}" placeholder="—" inputmode="decimal"></label>`;
}

function renderFilterBody() {
  const body = $('#filter-body');
  if (!body || !pendingFilters) return;
  const f = pendingFilters;
  const ratingChecks = ['safe', 'questionable', 'explicit'].map((r) =>
    `<label class="check-chip"><input type="checkbox" data-rating="${r}" ${f.ratings.includes(r) ? 'checked' : ''}> ${esc(RATING_LABELS[r])}</label>`).join('');
  const sourceChecks = state.sourcesInfo.length
    ? state.sourcesInfo.map((s) => {
        const checked = f.sources.length === 0 || f.sources.includes(s.id);
        const note = !s.enabled ? ' (wyłączone)' : !s.configured && s.requires_auth ? ' (wymaga klucza)' : s.safe_only ? ' (tylko SFW)' : '';
        return `<label class="check-chip"><input type="checkbox" data-fsource="${esc(s.id)}" ${checked ? 'checked' : ''} ${s.enabled ? '' : 'disabled'}> ${esc(s.label)}${esc(note)}</label>`;
      }).join('')
    : '<span class="hint">Ładowanie źródeł…</span>';

  body.innerHTML = `
    <div class="filter-section">
      <div class="filter-title">${icon('i-image')} Typ multimediów</div>
      <div class="filter-card">${segHtml('media', Object.entries(MEDIA_LABELS), f.media)}</div>
    </div>
    <div class="filter-section">
      <div class="filter-title">${icon('i-shield')} Ocena treści</div>
      <div class="filter-card"><div class="checks-row">${ratingChecks}</div></div>
      <p class="filter-hint">Wyniki o nieznanej ocenie są zawsze odrzucane.</p>
    </div>
    <div class="filter-section">
      <div class="filter-title">${icon('i-sparkles')} Treści AI</div>
      <div class="filter-card">${segHtml('ai', Object.entries(AI_LABELS), f.ai || 'all')}</div>
      <p class="filter-hint">Rozpoznawane po tagach źródeł (<code>ai_generated</code>, <code>midjourney</code>, <code>stable_diffusion</code> itd.) — to filtr po tagach, nie analiza obrazu. Nietagowane treści AI mogą przejść.</p>
    </div>
    <div class="filter-section">
      <div class="filter-title">${icon('i-refresh')} Sortowanie</div>
      <div class="filter-card">${segHtml('sort', Object.entries(SORT_LABELS), f.sort)}</div>
    </div>
    <div class="filter-section">
      <div class="filter-title">${icon('i-grid')} Rozdzielczość <span class="optional">(px)</span></div>
      <div class="filter-card"><div class="form-stack"><div class="num-row">
        ${numField('Min. szerokość', 'minWidth', f.minWidth)}${numField('Min. wysokość', 'minHeight', f.minHeight)}
        ${numField('Maks. szerokość', 'maxWidth', f.maxWidth)}${numField('Maks. wysokość', 'maxHeight', f.maxHeight)}
      </div></div></div>
    </div>
    <div class="filter-section">
      <div class="filter-title">${icon('i-film')} Czas trwania <span class="optional">(sekundy, tylko wideo/GIF)</span></div>
      <div class="filter-card"><div class="form-stack"><div class="num-row">
        ${numField('Min. długość', 'minDuration', f.minDuration)}${numField('Maks. długość', 'maxDuration', f.maxDuration)}
      </div></div></div>
    </div>
    <div class="filter-section">
      <div class="filter-title">${icon('i-sparkles')} Wynik i tłumaczenie</div>
      <div class="filter-card">
        <div class="form-stack"><div class="num-row">${numField('Min. wynik (score)', 'minScore', f.minScore)}</div></div>
        <div class="smart-toggle">
          <div class="filter-row-text"><div class="filter-row-name">Tłumacz słowa na tagi</div>
          <div class="filter-row-desc">„czerwone włosy” → <code>red_hair</code>. Wyłącz, aby używać surowej składni booru.</div></div>
          <button type="button" class="switch" role="switch" aria-checked="${String(f.smart)}" id="f-smart" aria-label="Tłumacz słowa na tagi"></button>
        </div>
        <div style="padding:0 14px 12px"><label class="check-chip"><input type="checkbox" data-hide-dupes ${f.hideDupes ? 'checked' : ''}> Ukryj duplikaty (ten sam MD5)</label></div>
      </div>
    </div>
    <div class="filter-section">
      <div class="filter-title">${icon('i-globe')} Źródła</div>
      <div class="filter-card"><div class="checks-row">${sourceChecks}</div></div>
      <p class="filter-hint">Odznaczenie wszystkich źródeł oznacza „wszystkie dostępne”.</p>
    </div>`;

  // Segmented controls (media/sort) — single-select behaviour.
  $$('[data-seg]', body).forEach((grp) => {
    const name = grp.dataset.seg;
    $$('.seg', grp).forEach((btn) => btn.addEventListener('click', () => {
      pendingFilters[name] = btn.dataset.segVal;
      $$('.seg', grp).forEach((b) => b.setAttribute('aria-checked', String(b === btn)));
    }));
  });
  $$('[data-rating]', body).forEach((cb) => cb.addEventListener('change', () => {
    pendingFilters.ratings = $$('[data-rating]:checked', body).map((x) => x.dataset.rating);
  }));
  $$('[data-num]', body).forEach((inp) => inp.addEventListener('input', () => {
    const v = parseFloat(inp.value);
    pendingFilters[inp.dataset.num] = Number.isFinite(v) && v > 0 ? v : 0;
    if (inp.dataset.num === 'minScore') {
      const sv = parseInt(inp.value, 10);
      pendingFilters.minScore = Number.isFinite(sv) ? sv : 0;
    }
  }));
  $('#f-smart')?.addEventListener('click', (e) => {
    pendingFilters.smart = !pendingFilters.smart;
    e.currentTarget.setAttribute('aria-checked', String(pendingFilters.smart));
  });
  $('[data-hide-dupes]', body)?.addEventListener('change', (e) => { pendingFilters.hideDupes = e.currentTarget.checked; });
  // Sources: track explicit selection; all-checked => empty (= all).
  const syncSources = () => {
    const all = $$('[data-fsource]', body);
    const checked = all.filter((x) => x.checked).map((x) => x.dataset.fsource);
    pendingFilters.sources = checked.length === all.length ? [] : checked;
  };
  $$('[data-fsource]', body).forEach((cb) => cb.addEventListener('change', syncSources));
  syncSources();
}

/* ================================ settings =========================== */

async function loadSettings() {
  const box = $('#settings-content');
  if (!box) return;
  let settings = null;
  try { settings = await apiJson('/api/settings'); }
  catch {
    try { settings = { sources: state.sourcesInfo, downloads_dir: '', max_file_mb: null, default_limit: state.limit, version: '1.0.0', auth_required: state.authRequired }; }
    catch { settings = null; }
  }
  if (!settings) { box.innerHTML = stateBox('i-alert', 'Nie udało się wczytać ustawień', 'Serwer nie odpowiadał.'); return; }
  state.sourcesInfo = settings.sources || state.sourcesInfo;
  renderSidebarSources();
  let statsData = null;
  try { statsData = await apiJson('/api/stats'); } catch {}

  const theme = localStorage.getItem('tg_theme') || 'auto';
  const sourceRows = state.sourcesInfo.map((s) => {
    const pills = [
      `<span class="pill ${s.configured ? 'pill-ok' : s.requires_auth ? 'pill-warn' : 'pill-info'}">${s.configured ? 'skonfigurowane' : s.requires_auth ? 'wymaga klucza' : 'gotowe'}</span>`,
      s.enabled ? '<span class="pill pill-info">aktywne</span>' : '<span class="pill pill-off">wyłączone</span>',
      s.safe_only ? '<span class="pill pill-ok">tylko SFW</span>' : '',
      s.supports_video ? '<span class="pill pill-info">wideo</span>' : '',
    ].join('');
    const idLabel = s.auth_kind === 'login' ? 'Login' : s.auth_kind === 'client_id' ? 'Client ID' : 'User ID';
    const keyLabel = s.auth_kind === 'client_id' ? 'Client Secret' : 'Klucz API';
    const idHint = s.user_id_hint ? `<p class="hint">Aktualny ${esc(idLabel.toLowerCase())}: <code></code></p>` : '';
    const credForm = s.auth_kind ? `
      <details class="source-cred">
        <summary>${icon('i-chev-down')} Klucze API</summary>
        <form class="cred-form" data-cred-form="${esc(s.id)}" data-auth-kind="${esc(s.auth_kind)}">
          ${idHint}
          <div class="form-grid">
            <label class="field"><span class="field-label">${esc(idLabel)}</span><input class="input" name="user_id" autocomplete="off" spellcheck="false" placeholder="${s.user_id_hint ? 'zapisano' : 'puste = bez zmian'}"></label>
            <label class="field"><span class="field-label">${esc(keyLabel)}</span><input class="input" name="api_key" type="password" autocomplete="off" placeholder="${s.has_api_key ? '•••••• zapisano' : 'puste = bez zmian'}"></label>
          </div>
          <label class="check-inline"><input type="checkbox" name="enabled" ${s.enabled ? 'checked' : ''}> Źródło aktywne</label>
          <div class="btn-row">
            <button type="submit" class="btn btn-primary">Zapisz</button>
            <button type="button" class="btn btn-soft" data-cred-clear="${esc(s.id)}">Wyczyść klucze</button>
          </div>
          <p class="hint">Klucze trafiają do lokalnego <code>config.toml</code> (uprawnienia 0600) i nigdy nie są zwracane przez API. Źródła bez kluczy działają po-by-domyślnie, gdy API na to pozwala.</p>
        </form>
      </details>` : '';
    return `<div class="source-row">
      <div class="source-head"><span class="source-name">${esc(s.label)}</span>
        <a class="source-link" href="${esc(s.homepage)}" target="_blank" rel="noopener noreferrer" aria-label="Strona źródła">${icon('i-external')}</a>
        <span class="source-pills">${pills}</span></div>
      ${s.notes ? `<p class="source-notes"></p>` : ''}${credForm}</div>`;
  }).join('');

  box.innerHTML = `
    <div>
      <div class="settings-group-title">STATYSTYKI I PRYWATNOŚĆ</div>
      <div class="card">
        <div class="kv-row"><span class="kv-label">${icon('i-heart')} Ulubione</span><span class="kv-value">${statsData ? esc(statsData.favorites) : '—'}</span></div>
        <div class="kv-row"><span class="kv-label">${icon('i-folder')} Biblioteka</span><span class="kv-value">${statsData ? `${esc(statsData.library_items)} plików · ${fmtBytes(statsData.library_bytes)}` : '—'}</span></div>
        <div class="kv-row"><span class="kv-label">${icon('i-download')} Zadania pobierania</span><span class="kv-value">${statsData ? `ukończone: ${esc(statsData.jobs_done)} · błędne: ${esc(statsData.jobs_failed)} · anulowane: ${esc(statsData.jobs_canceled)}` : '—'}</span></div>
        <div class="kv-row"><span class="kv-label">${icon('i-shield')} Wbudowany bloker (proxy mediów)</span><span class="kv-value">${statsData ? `${esc(statsData.blocklist_size)} hostów trackerów/reklam` : '—'}</span></div>
        <div class="set-row">
          <span class="set-row-main"><span class="set-row-title">Proxy mediów z blokowaniem trackerów</span><span class="set-row-desc">Miniatury i podgląd przechodzą przez lokalny serwer: dozwolone tylko CDN-y booru, znane trackery reklamowe są blokowane. Przy aktywnym tokenie podgląd idzie bezpośrednio (proxy wymagałoby tokenu w adresie).</span></span>
          <button type="button" class="switch" role="switch" aria-checked="${String(state.proxyOn && !state.token)}" id="proxy-toggle" aria-label="Proxy mediów z blokowaniem trackerów"></button>
        </div>
        <div class="set-row">
          <span class="set-row-main"><span class="set-row-title">Oznaczenia obejrzanych</span><span class="set-row-desc">Obejrzane posty są przyciemniane na siatce (${state.seenIds.size} zapisanych).</span></span>
          <button type="button" class="btn btn-soft btn-sm" id="clear-seen">Wyczyść oznaczenia</button>
        </div>
      </div>
    </div>
    <div>
      <div class="settings-group-title">ŹRÓDŁA (${state.sourcesInfo.length})</div>
      <div class="card">${sourceRows || '<div class="set-row"><span class="hint">Brak źródeł.</span></div>'}</div>
    </div>
    <div>
      <div class="settings-group-title">POBIERANIE I WYSZUKIWANIE</div>
      <div class="card">
        <div class="kv-row"><span class="kv-label">${icon('i-folder')} Katalog pobierania</span><span class="kv-value"><span class="mono" id="set-downloads-dir"></span><button type="button" class="icon-btn copy-btn" id="copy-downloads" aria-label="Kopiuj ścieżkę">${icon('i-copy')}</button></span></div>
        <div class="kv-row"><span class="kv-label">${icon('i-image')} Maks. rozmiar pliku</span><span class="kv-value">${settings.max_file_mb != null ? settings.max_file_mb + ' MB' : '—'}</span></div>
        <div class="kv-row"><span class="kv-label">${icon('i-grid')} Domyślny limit wyników / źródło</span><span class="kv-value">${esc(settings.default_limit ?? state.limit)}</span></div>
        <div class="set-row">
          <span class="set-row-main"><span class="set-row-title">Watcher inboxu (PC)</span><span class="set-row-desc">Pliki wrzucane do <code>~/Pobrane/inbox</code> są automatycznie importowane do biblioteki (co minutę).</span></span>
          <button type="button" class="switch" role="switch" aria-checked="${String(!!settings.inbox_watch)}" id="feat-inbox" aria-label="Watcher inboxu"></button>
        </div>
        <div class="set-row">
          <span class="set-row-main"><span class="set-row-title">Auto-tapeta pulpitu (PC)</span><span class="set-row-desc">Co godzinę ustawia losowy plik z biblioteki jako tapetę (gsettings, GNOME/Budgie).</span></span>
          <button type="button" class="switch" role="switch" aria-checked="${String(!!settings.wallpaper)}" id="feat-wallpaper" aria-label="Auto-tapeta pulpitu"></button>
        </div>
        <div class="set-row">
          <span class="set-row-main"><span class="set-row-title">Lampa WLED (MUZ5)</span><span class="set-row-desc">Adres lampy (np. http://192.168.1.50). Kolor wg oceny otwartego posta, gdy przełącznik LED jest włączony.</span></span>
          <span style="display:flex;gap:6px;align-items:center"><input class="input input-sm" id="feat-led-url" placeholder="http://192.168.1.50" value="${esc(settings.led_url || '')}"><button type="button" class="btn btn-soft btn-sm" id="feat-led-url-save">Zapisz</button></span>
        </div>
        <div class="set-row">
          <span class="set-row-main"><span class="set-row-title">Bunkier duplikatów (AUTO1)</span><span class="set-row-desc">Grupuje pliki po hashu treści; kopie poza najlepszą lądują w kwarantannie (najpierw podgląd).</span></span>
          <button type="button" class="btn btn-soft btn-sm" id="feat-bunkier">Skanuj</button>
        </div>
        <div class="set-row">
          <span class="set-row-main"><span class="set-row-title">Samoczyszczący ogród (AUTO4)</span><span class="set-row-desc">Pliki nieotwierane od roku i nieulubione — najpierw raport, potem kwarantanna.</span></span>
          <button type="button" class="btn btn-soft btn-sm" id="feat-garden">Skanuj</button>
        </div>
        <div class="set-row">
          <span class="set-row-main"><span class="set-row-title">Oddychająca kolekcja (AUTO7)</span><span class="set-row-desc">Proponuje zapytanie z tagów ulubionych brakujących w bibliotece.</span></span>
          <button type="button" class="btn btn-soft btn-sm" id="feat-breath">Zaproponuj</button>
        </div>
      </div>
    </div>
    <div>
      <div class="settings-group-title">WYGLĄD</div>
      <div class="card"><div class="set-row">
        <span class="set-row-main"><span class="set-row-title">Motyw</span><span class="set-row-desc">Auto = zgodnie z systemem. Godzina = jasny 6:00–19:00 i ciemny nocą — przełącza się sam o właściwej porze.</span></span>
        <div class="theme-seg" role="radiogroup" aria-label="Motyw">
          ${[['auto', 'i-sun', 'Auto'], ['time', 'i-clock', 'Godzina'], ['light', 'i-sun', 'Jasny'], ['dark', 'i-moon', 'Ciemny']].map(([v, ic, label]) =>
            `<button type="button" class="seg" role="radio" aria-checked="${String(theme === v)}" data-theme-val="${v}">${icon(ic)} ${label}</button>`).join('')}
        </div></div></div>
    </div>
    <div>
      <div class="settings-group-title">FUNKCJE EKSPERYMENTALNE (chore)</div>
      <div class="card">
        ${EXP_DEFS.map(([key, title, desc]) => `<div class="set-row">
          <span class="set-row-main"><span class="set-row-title">${esc(title)}</span><span class="set-row-desc">${esc(desc)}</span></span>
          <button type="button" class="switch" role="switch" aria-checked="${String(!!state.exp[key])}" data-exp="${esc(key)}" aria-label="${esc(title)}"></button>
        </div>`).join('')}
        <div class="set-row"><span class="set-row-main"><span class="set-row-title">Pad / DualSense</span><span class="set-row-desc" id="pad-status">${esc(padStatusText())}</span></span><span style="display:flex;gap:6px;flex-wrap:wrap;justify-content:flex-end"><button type="button" class="btn btn-soft btn-sm" id="pad-test">Test wibracji</button><button type="button" class="btn btn-soft btn-sm" id="pad-hid">Połącz DualSense (WebHID)</button></span></div>
        <div class="set-row"><span class="set-row-main"><span class="set-row-title">Odznaki</span><span class="set-row-desc" id="achv-list">${esc(unlockedAchievements().map((id) => (ACHIEVEMENTS.find((a) => a[0] === id) || [])[1]).filter(Boolean).join(' · ') || 'Brak — wyszukuj, pobieraj, dodawaj ulubione.')}</span></span></div>
        <div class="set-row"><span class="set-row-main"><span class="set-row-title">Puls: <span id="hr-bpm-label">${Math.round(state.hrBpm || 72)}</span> BPM</span><span class="set-row-desc">Suwak symuluje puls; prawdziwy puls z Apple Watch wyślesz skrótem iOS (HTTP POST /api/settings/hr {"bpm": …}).</span></span><input type="range" id="hr-slider" min="40" max="180" step="1" value="${Math.round(state.hrBpm || 72)}" aria-label="Symulowany puls BPM"></div>
      </div>
    </div>
    <div>
      <div class="settings-group-title">DOSTĘP</div>
      <div class="card" style="padding:14px 16px">
        <p class="hint">${settings.auth_required ? 'Serwer wymaga tokenu dostępu. Token jest wymagany tylko w tej przeglądarce.' : 'Serwer działa bez tokenu (tryb lokalny). Jeśli wystawisz go w sieci LAN, uruchom z <code>--token</code>.'}</p>
        <div class="token-box">
          <input type="password" class="input" id="settings-token" placeholder="${state.token ? '•••••• zapisano w przeglądarce' : 'Token dostępu (opcjonalnie)'}" autocomplete="off">
          <button type="button" class="btn btn-primary" id="settings-token-save">Zapisz</button>
          ${state.token ? '<button type="button" class="btn btn-soft" id="settings-token-clear">Usuń</button>' : ''}
        </div>
      </div>
    </div>
    <div>
      <div class="settings-group-title">O APLIKACJI</div>
      <div class="card"><div class="about-card">
        <span class="brand-mark">${icon('i-logo')}</span>
        <div class="about-name">Tag Gallery</div>
        <div class="about-ver">wersja ${esc(settings.version || '')}</div>
        <p class="hint" id="device-profile-info">Profil urządzenia: …</p>
        <p class="about-desc">Lokalna, wieloźródłowa galeria booru z tłumaczem tagów. Treści pochodzą z zewnętrznych serwisów; aplikacja działa w pełni na Twoim komputerze.</p>
        <div class="note">${icon('i-shield')}<span>Filtr bezpieczeństwa blokuje tagi związane z osobami nieletnimi oraz treścią bez zgody — w zapytaniach i w wynikach. To zabezpieczenie best-effort: zawsze kieruj się prawem swojej jurysdykcji.</span></div>
      </div></div>
    </div>`;

  const dirEl = $('#set-downloads-dir');
  if (dirEl) dirEl.textContent = settings.downloads_dir || '—';
  state.sourcesInfo.forEach((s) => {
    if (!s.notes) return;
    const rows = $$('.source-row', box);
    const row = rows[state.sourcesInfo.indexOf(s)];
    const notesEl = row?.querySelector('.source-notes');
    if (notesEl) notesEl.textContent = s.notes;
  });
  $$('[data-cred-form]', box).forEach((form) => {
    const id = form.dataset.credForm;
    const hintCode = $('code', form);
    const src = state.sourcesInfo.find((x) => x.id === id);
    if (hintCode && src?.user_id_hint) hintCode.textContent = src.user_id_hint;
    form.addEventListener('submit', async (e) => {
      e.preventDefault();
      const fd = new FormData(form);
      const body = { enabled: !!fd.get('enabled') };
      const uid = String(fd.get('user_id') || '').trim();
      const key = String(fd.get('api_key') || '').trim();
      if (uid) body.user_id = uid;
      if (key) body.api_key = key;
      await saveCredentials(id, body);
    });
  });
  $$('[data-cred-clear]', box).forEach((b) => b.addEventListener('click', async () => {
    const id = b.dataset.credClear;
    if (!(await confirmDialog(`Wyczyścić klucze źródła ${sourceLabel(id)}?`, 'Wyczyść'))) return;
    const src = state.sourcesInfo.find((x) => x.id === id);
    await saveCredentials(id, { user_id: '', api_key: '', enabled: src ? !!src.enabled : true });
  }));
  $('#proxy-toggle')?.addEventListener('click', (e) => {
    state.proxyOn = !state.proxyOn;
    localStorage.setItem('tg_proxy', state.proxyOn ? '1' : '0');
    e.currentTarget.setAttribute('aria-checked', String(state.proxyOn && !state.token));
    if (state.token) toast('Przy aktywnym tokenie podgląd nadal idzie bezpośrednio.', 'info');
    else toast(state.proxyOn ? 'Proxy mediów z blokowaniem trackerów: włączone.' : 'Proxy mediów: wyłączone.', 'success');
    if (state.posts.length) renderSearchResults();
  });
  $$('[data-exp]', box).forEach((sw) => sw.addEventListener('click', () => {
    const key = sw.dataset.exp;
    state.exp[key] = !state.exp[key];
    try { localStorage.setItem('tg_exp', JSON.stringify(state.exp)); } catch {}
    sw.setAttribute('aria-checked', String(state.exp[key]));
    applyExp();
    if (key === 'whistle') { if (state.exp.whistle) startWhistle(); else stopWhistle(); }
    toast(`${(EXP_DEFS.find((d) => d[0] === key) || [])[1]}: ${state.exp[key] ? 'włączone' : 'wyłączone'}.`, state.exp[key] ? 'success' : 'info');
    loadSettings();
  }));
  const wireFeature = (id, key, label) => {
    const el = $(id);
    if (!el) return;
    el.addEventListener('click', async () => {
      const next = el.getAttribute('aria-checked') !== 'true';
      try {
        const data = await apiJson('/api/settings/features', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ [key]: next }) });
        el.setAttribute('aria-checked', String(!!data[key]));
        if (key === 'wallpaper') state.wallpaperOn = !!data.wallpaper;
        toast(`${label}: ${data[key] ? 'włączone' : 'wyłączone'}.`, 'success');
      } catch (e) { toast(`Nie udało się zapisać: ${e.message}`, 'error'); }
    });
  };
  wireFeature('#feat-inbox', 'inbox_watch', 'Watcher inboxu');
  wireFeature('#feat-wallpaper', 'wallpaper', 'Auto-tapeta');
  state.wallpaperOn = !!settings.wallpaper;
  {
    const slider = $('#hr-slider');
    let hrDebounce = null;
    syncRangeFill(slider);
    slider?.addEventListener('input', () => {
      syncRangeFill(slider);
      state.hrBpm = Number(slider.value);
      const lab = $('#hr-bpm-label');
      if (lab) lab.textContent = slider.value;
      clearTimeout(hrDebounce);
      hrDebounce = setTimeout(() => {
        apiJson('/api/settings/hr', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ bpm: state.hrBpm }) }).catch(() => {});
      }, 250);
    });
  }
  updatePadStatus(true);
  $('#pad-test')?.addEventListener('click', () => {
    const gp = pickGamepad();
    if (!gp && !dsHid.device) { toast('Brak pada — podłącz DualSense (USB-C/BT) i przyciśnij ✕ albo połącz WebHID obok.', 'error'); return; }
    updatePadStatus(true);
    rumblePad({ duration: 450, strong: 0.9, weak: 0.6, left: 0.9, right: 0.9, triggerMs: 450 });
    toast(`${gp ? padLabel(gp) : 'DualSense (WebHID)'}: test rumble + triggerów wykonany.`, 'success');
  });
  updatePadHidButton();
  $('#pad-hid')?.addEventListener('click', async () => {
    if (dsHid.device) { await dsHidDisconnect(); toast('DualSense (WebHID) rozłączony.', 'info'); return; }
    if (await dsHidConnect()) dsHidApply({ lm: 170, rm: 170, lt: 0.8, rt: 0.8 }, 450);
  });
  $$('input[type="range"]').forEach(syncRangeFill);
  if (state.exp.whistle) startWhistle();
  $('#feat-led-url-save')?.addEventListener('click', async () => {
    const v = $('#feat-led-url')?.value || '';
    try {
      const data = await apiJson('/api/settings/features', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ led_url: v }) });
      toast(data.led_url ? `Adres LED zapisany: ${data.led_url}` : 'Adres LED wyczyszczony.', 'success');
    } catch (e) { toast(`Nie udało się zapisać adresu LED: ${e.message}`, 'error'); }
  });
  $('#feat-bunkier')?.addEventListener('click', async () => {
    try {
      const dry = await apiJson('/api/library/bunkier', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ apply: false }) });
      const g = dry.groups || [];
      if (!g.length) { toast('Bunkier: brak duplikatów treści.', 'info'); return; }
      const total = g.reduce((n, x) => n + (x.duplicates?.length || 0), 0);
      if (!(await confirmDialog(`Znaleziono ${g.length} grup duplikatów (${total} kopii do wyrzucenia do kwarantanny). Przenieść je teraz?`, 'Przenieś do kwarantanny'))) return;
      const done = await apiJson('/api/library/bunkier', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ apply: true }) });
      toast(`Bunkier: przeniesiono ${done.moved} plików do kwarantanny.`, 'success');
      loadLibrary();
    } catch (e) { toast(`Bunkier nie powiódł się: ${e.message}`, 'error'); }
  });
  $('#feat-garden')?.addEventListener('click', async () => {
    try {
      const dry = await apiJson('/api/library/garden', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ apply: false, days: 365 }) });
      const c = dry.candidates || [];
      if (!c.length) { toast('Ogród: nic do wyplewienia (≥365 dni i nieulubione).', 'info'); return; }
      if (!(await confirmDialog(`Ogród: ${c.length} plików nieotwieranych od roku (poza ulubionymi). Przenieść do kwarantanny?`, 'Przenieś'))) return;
      const done = await apiJson('/api/library/garden', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ apply: true, days: 365 }) });
      toast(`Ogród: przeniesiono ${done.moved} plików.`, 'success');
      loadLibrary();
    } catch (e) { toast(`Ogród nie powiódł się: ${e.message}`, 'error'); }
  });
  $('#feat-breath')?.addEventListener('click', async () => {
    try {
      const b = await apiJson('/api/library/breath');
      if (!b.query) { toast('Oddychająca kolekcja: brak brakujących tagów z ulubionych w bibliotece.', 'info'); return; }
      if (await confirmDialog(`Sugerowane zapytanie do uzupełnienia kolekcji: „${b.query}”. Szukać teraz?`, 'Szukaj')) {
        window.location.hash = '#/search';
        submitQuery(b.query);
      }
    } catch (e) { toast(`Oddychająca kolekcja nie działa: ${e.message}`, 'error'); }
  });
  $('#clear-seen')?.addEventListener('click', () => {
    state.seenIds.clear();
    localStorage.removeItem('tg_seen');
    toast('Wyczyszczono oznaczenia obejrzanych.', 'success');
    if (state.posts.length) renderSearchResults();
    loadSettings();
  });
  $('#copy-downloads')?.addEventListener('click', async () => {
    try { await navigator.clipboard.writeText(settings.downloads_dir || ''); toast('Skopiowano ścieżkę.', 'success'); }
    catch { toast('Nie udało się skopiować (brak uprawnień schowka).', 'error'); }
  });
  $$('[data-theme-val]', box).forEach((b) => b.addEventListener('click', () => {
    applyTheme(b.dataset.themeVal);
    $$('[data-theme-val]', box).forEach((x) => x.setAttribute('aria-checked', String(x === b)));
  }));
  $('#settings-token-save')?.addEventListener('click', async () => {
    const v = ($('#settings-token')?.value || '').trim();
    if (!v) { toast('Wpisz token, aby go zapisać.', 'info'); return; }
    if (await verifyToken(v)) {
      state.token = v;
      localStorage.setItem('tg_token', v);
      toast('Token zapisano.', 'success');
      loadSettings();
    } else {
      toast('Serwer odrzucił ten token.', 'error');
    }
  });
  $('#settings-token-clear')?.addEventListener('click', () => {
    state.token = '';
    localStorage.removeItem('tg_token');
    toast('Usunięto token z przeglądarki.', 'info');
    loadSettings();
  });
}

async function saveCredentials(id, body) {
  try {
    const data = await apiJson(`/api/sources/${encodeURIComponent(id)}/credentials`, {
      method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
    });
    const info = data.source;
    state.sourcesInfo = state.sourcesInfo.map((s) => (s.id === id ? info : s));
    toast(`Zapisano ustawienia źródła ${sourceLabel(id)}.`, 'success');
    renderSidebarSources();
    loadSettings();
  } catch (e) {
    toast(`Nie udało się zapisać: ${e.message}`, 'error');
  }
}

let themeTimer = null;
// Motyw godzinowy: jasny 6:00-19:00, ciemny nocą.
function themeByHour() {
  const h = new Date().getHours();
  return (h >= 6 && h < 19) ? 'light' : 'dark';
}
function applyTheme(t) {
  localStorage.setItem('tg_theme', t);
  const root = document.documentElement;
  if (themeTimer) { clearTimeout(themeTimer); themeTimer = null; }
  if (t === 'time') {
    root.dataset.theme = themeByHour();
    const now = new Date();
    const next = new Date(now);
    next.setHours(6, 0, 0, 0);
    if (now >= next) next.setHours(19, 0, 0, 0);
    if (now >= next) { next.setDate(next.getDate() + 1); next.setHours(6, 0, 0, 0); }
    themeTimer = setTimeout(() => applyTheme('time'), Math.max(1000, next - now));
  }
  else if (t === 'dark') root.dataset.theme = 'dark';
  else if (t === 'light') root.dataset.theme = 'light';
  else delete root.dataset.theme; // auto: media query in CSS
}
document.addEventListener('visibilitychange', () => {
  if (!document.hidden && localStorage.getItem('tg_theme') === 'time') applyTheme('time');
});

/* ============================= token modal =========================== */

function setupTokenModal() {
  const form = $('#token-form');
  form?.addEventListener('submit', async (e) => {
    e.preventDefault();
    const input = $('#token-input');
    const err = $('#token-error');
    const v = (input?.value || '').trim();
    if (!v) return;
    err.hidden = true;
    if (!(await verifyToken(v))) {
      err.textContent = 'Serwer odrzucił ten token. Sprawdź, czy jest poprawny.';
      err.hidden = false;
      return;
    }
    state.token = v;
    localStorage.setItem('tg_token', v);
    $('#token-layer').hidden = true;
    $('#side-status').textContent = 'Połączono (token)';
    toast('Połączono z serwerem.', 'success');
    loadSources();
    if (state.route === 'library') loadLibrary();
    else if (state.route === 'favorites') loadFavorites();
    else if (state.route === 'settings') loadSettings();
    else if (state.query || state.browseAll) performSearch(false);
  });
  $('#token-backdrop')?.addEventListener('click', () => {
    // Keep the modal open: without a valid token the API is unusable.
    $('#token-input')?.focus();
  });
}

async function verifyToken(v) {
  try {
    const res = await apiFetch('/api/sources', { headers: { Authorization: `Bearer ${v}` } });
    return res.ok;
  } catch {
    return false;
  }
}

function showTokenModal(message) {
  const layer = $('#token-layer');
  if (!layer || !layer.hidden) return;
  if (message) {
    const err = $('#token-error');
    if (err) { err.textContent = message; err.hidden = false; }
  }
  layer.hidden = false;
  setTimeout(() => $('#token-input')?.focus(), 50);
}

/* ============================ confirm wiring ========================= */

function setupConfirm() {
  $('#confirm-ok')?.addEventListener('click', () => closeConfirm(true));
  $('#confirm-cancel')?.addEventListener('click', () => closeConfirm(false));
  $('#confirm-backdrop')?.addEventListener('click', () => closeConfirm(false));
}

/* ======================= feature pack: toolbar ======================= */

function loadPersistedFilters() {
  try {
    const saved = JSON.parse(localStorage.getItem('tg_filters') || 'null');
    if (saved && typeof saved === 'object') state.filters = { ...DEFAULT_FILTERS(), ...saved };
  } catch {}
}

function applyIncognito(on, rerun = true) {
  state.incognito = on;
  document.body.classList.toggle('incognito-on', on);
  localStorage.setItem('tg_incognito', on ? '1' : '0');
  if (on) {
    if (!state.ratingsBackup) state.ratingsBackup = [...state.filters.ratings];
    state.filters.ratings = ['safe'];
  } else if (state.ratingsBackup) {
    state.filters.ratings = state.ratingsBackup;
    state.ratingsBackup = null;
  }
  const btn = $('#incognito-toggle');
  if (btn) {
    btn.classList.toggle('incognito-on', on);
    btn.setAttribute('aria-pressed', String(on));
  }
  updateFilterUI();
  updateBadges();
  if (on) closeLightbox();
  if (rerun && state.route === 'search' && (state.query || state.browseAll)) { state.page = 1; performSearch(false); }
  else if (rerun && state.route === 'library') renderLibraryGrid();
  else if (rerun && state.route === 'favorites') renderFavorites();
  if (on) toast('Tryb incognito: tylko treści safe, bez zapisywania historii.', 'info');
}

function setupToolbar() {
  const incBtn = $('#incognito-toggle');
  incBtn?.addEventListener('click', () => applyIncognito(!state.incognito));
  if (state.incognito) applyIncognito(true, false);

  $('#download-page-btn')?.addEventListener('click', () => {
    if (!state.posts.length) { toast('Brak wyników do pobrania.', 'info'); return; }
    downloadBatch(state.posts.slice(0, 100));
  });

  const densityBtn = $('#density-btn');
  const densityLabel = $('#density-label');
  const paintDensity = () => { if (densityLabel) densityLabel.textContent = DENSITY_LABELS[state.density] || DENSITY_LABELS.md; };
  paintDensity();
  densityBtn?.addEventListener('click', () => {
    state.density = state.density === 'sm' ? 'md' : state.density === 'md' ? 'lg' : 'sm';
    localStorage.setItem('tg_density', state.density);
    paintDensity();
    if (state.posts.length) renderSearchResults();
    if (state.route === 'library') renderLibraryGrid();
    if (state.route === 'favorites') renderFavorites();
  });

  const viewBtn = $('#view-btn');
  const viewLabel = $('#view-label');
  const VIEW_LABELS = { grid: 'Lista', list: 'Masonry', masonry: 'Siatka' };
  const paintView = () => { if (viewLabel) viewLabel.textContent = VIEW_LABELS[state.viewMode] || 'Lista'; };
  paintView();
  viewBtn?.addEventListener('click', () => {
    state.viewMode = state.viewMode === 'grid' ? 'list' : state.viewMode === 'list' ? 'masonry' : 'grid';
    localStorage.setItem('tg_view', state.viewMode);
    paintView();
    if (state.posts.length) renderSearchResults();
    if (state.route === 'library') renderLibraryGrid();
    if (state.route === 'favorites') renderFavorites();
  });

  $('#theme-toggle')?.addEventListener('click', () => {
    const order = ['auto', 'time', 'dark', 'light'];
    const labels = { auto: 'automatyczny (system)', time: 'godzinowy (6:00–19:00 jasny)', dark: 'ciemny', light: 'jasny' };
    const cur = localStorage.getItem('tg_theme') || 'auto';
    const next = order[(order.indexOf(cur) + 1) % order.length] || 'auto';
    applyTheme(next);
    $$('[data-theme-val]').forEach((x) => x.setAttribute('aria-checked', String(x.dataset.themeVal === next)));
    toast(`Motyw: ${labels[next]}`, 'info');
  });

  $('#help-btn')?.addEventListener('click', () => { $('#help-layer').hidden = false; });
  $('#help-close')?.addEventListener('click', () => { $('#help-layer').hidden = true; });
  $$('[data-help-close]').forEach((el) => el.addEventListener('click', () => { $('#help-layer').hidden = true; }));

  $('#clear-recents')?.addEventListener('click', () => {
    localStorage.removeItem('tg_recent');
    renderRecents();
    toast('Wyczyszczono ostatnie wyszukiwania.', 'info');
  });
}

/* ==================== feature pack: shortcuts & palette ==================== */

const PALETTE_COMMANDS = [
  { label: 'Szukaj', hint: 'przejdź do wyszukiwania', run: () => { window.location.hash = '#/search'; $('#search-input')?.focus(); } },
  { label: 'Biblioteka', hint: 'pobrane pliki', run: () => { window.location.hash = '#/library'; } },
  { label: 'Ulubione', hint: 'zapisane posty', run: () => { window.location.hash = '#/favorites'; } },
  { label: 'Ustawienia', hint: 'źródła, klucze API, motyw', run: () => { window.location.hash = '#/settings'; } },
  { label: 'Przełącz tryb incognito', hint: 'tylko safe, bez historii', run: () => applyIncognito(!state.incognito) },
  { label: 'Przełącz motyw', hint: 'auto / ciemny / jasny', run: () => $('#theme-toggle')?.click() },
  { label: 'Pobierz stronę wyników', hint: 'pobieranie zbiorcze', run: () => $('#download-page-btn')?.click() },
  { label: 'Losowe wyniki', hint: 'sortowanie losowe dla bieżącego zapytania', run: () => { state.filters.sort = 'random'; updateFilterUI(); if (state.query || $('#search-input')?.value.trim()) submitQuery(state.query || $('#search-input').value); } },
  { label: 'Bingo tagowe', hint: 'karta 5x5 do odhaczania w sesji', run: () => openBingo() },
  { label: 'Skanuj kod QR kamerą', hint: 'tekst z kodu = zapytanie (TEL7)', run: () => openQrScan() },
  { label: 'Tryb testowy (telefon)', hint: 'bezruch+spokojny puls = zdjęcia; skok pulsu = znikają', run: () => startArousalTest() },
  { label: 'Wyczyść ostatnie wyszukiwania', hint: 'usuwa historię Szukaj', run: () => $('#clear-recents')?.click() },
  { label: 'Pokaż skróty i pomoc', hint: '?', run: () => { $('#help-layer').hidden = false; } },
  { label: 'Odśwież bibliotekę', hint: 'pobierz listę plików ponownie', run: () => loadLibrary() },
  { label: 'Eksportuj ulubione (JSON)', hint: 'plik z ulubionymi', run: () => exportJson('tag-gallery-favorites.json', { items: state.favoritesList }) },
];

function paletteMatches(q) {
  const ql = (q || '').toLowerCase();
  return PALETTE_COMMANDS.filter((c) => !ql || c.label.toLowerCase().includes(ql) || c.hint.toLowerCase().includes(ql));
}

function renderPalette(q) {
  const list = $('#palette-list');
  if (!list) return;
  const items = paletteMatches(q);
  state.palIndex = Math.max(0, Math.min(state.palIndex, Math.max(0, items.length - 1)));
  list.innerHTML = items.length
    ? items.map((c, i) => `<button type="button" class="suggest-item${i === state.palIndex ? ' active' : ''}" data-pal="${i}">${icon('i-chev-right')}<span class="suggest-name"></span><span class="suggest-count"></span></button>`).join('')
    : '<div class="suggest-empty">Brak komend pasujących do zapytania.</div>';
  items.forEach((c, i) => {
    const el = $(`[data-pal="${i}"]`, list);
    if (!el) return;
    el.querySelector('.suggest-name').textContent = c.label;
    el.querySelector('.suggest-count').textContent = c.hint;
    el.addEventListener('click', () => runPaletteItem(i));
  });
}

function runPaletteItem(i) {
  const items = paletteMatches($('#palette-input')?.value || '');
  const cmd = items[i];
  closePalette();
  cmd?.run();
}

function openPalette() {
  const layer = $('#palette-layer');
  if (!layer) return;
  layer.hidden = false;
  state.palIndex = 0;
  const input = $('#palette-input');
  if (input) { input.value = ''; input.focus(); }
  renderPalette('');
}
function closePalette() {
  const layer = $('#palette-layer');
  if (layer) layer.hidden = true;
}

function setupShortcuts() {
  const input = $('#palette-input');
  input?.addEventListener('input', () => { state.palIndex = 0; renderPalette(input.value); });
  input?.addEventListener('keydown', (e) => {
    const items = paletteMatches(input.value);
    if (e.key === 'ArrowDown') { e.preventDefault(); state.palIndex = Math.min(items.length - 1, state.palIndex + 1); renderPalette(input.value); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); state.palIndex = Math.max(0, state.palIndex - 1); renderPalette(input.value); }
    else if (e.key === 'Enter') { e.preventDefault(); runPaletteItem(state.palIndex); }
    else if (e.key === 'Escape') { closePalette(); }
  });
  $$('[data-pal-close]').forEach((el) => el.addEventListener('click', closePalette));

  document.addEventListener('keydown', (e) => {
    const pal = $('#palette-layer');
    if (pal && !pal.hidden) return; // palette input handles its own keys
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      openPalette();
      return;
    }
    const help = $('#help-layer');
    if (e.key === 'Escape' && help && !help.hidden) { help.hidden = true; return; }
    const t = e.target;
    const editable = t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable);
    if (editable) return;
    if (e.key === '/') {
      e.preventDefault();
      if (window.location.hash.split('?')[0] !== '#/search') window.location.hash = '#/search';
      setTimeout(() => $('#search-input')?.focus(), 30);
    } else if (e.key === '?') {
      e.preventDefault();
      if (help) help.hidden = false;
    } else if (e.key === '1') window.location.hash = '#/search';
    else if (e.key === '2') window.location.hash = '#/library';
    else if (e.key === '3') window.location.hash = '#/favorites';
    else if (e.key === '4') window.location.hash = '#/settings';
  });
}

/* ==================== feature pack: favorites & library tools ==================== */

function setupFavoritesTools() {
  $('#fav-query')?.addEventListener('input', (e) => { state.favQuery = e.target.value; renderFavorites(); });
  $('#fav-export')?.addEventListener('click', () => exportJson('tag-gallery-favorites.json', { items: state.favoritesList }));
  const fileInput = $('#fav-import-file');
  $('#fav-import')?.addEventListener('click', () => fileInput?.click());
  fileInput?.addEventListener('change', async () => {
    const file = fileInput.files?.[0];
    fileInput.value = '';
    if (!file) return;
    try {
      const parsed = JSON.parse(await file.text());
      const items = Array.isArray(parsed) ? parsed : parsed.items;
      if (!Array.isArray(items)) throw new Error('Plik nie zawiera listy ulubionych.');
      let ok = 0;
      for (const post of items.slice(0, 500)) {
        if (!post?.uid) continue;
        try {
          await apiJson(`/api/favorites/${encodeURIComponent(post.uid)}`, { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(post) });
          ok++;
        } catch {}
      }
      toast(`Zaimportowano ulubionych: ${ok}`, 'success');
      loadFavorites();
    } catch (e) {
      toast(`Import nieudany: ${e.message}`, 'error');
    }
  });
}

function setupLibraryTools() {
  $('#library-query')?.addEventListener('input', (e) => {
    clearTimeout(libSearchTimer);
    libSearchTimer = setTimeout(() => { state.libQuery = e.target.value; if (state.route === 'library') renderLibraryGrid(); }, 200);
  });
  $('#library-sort')?.addEventListener('change', (e) => { state.libSort = e.target.value; if (state.route === 'library') renderLibraryGrid(); });
  $('#library-export')?.addEventListener('click', () => exportJson('tag-gallery-library.json', { items: state.library }));
}
