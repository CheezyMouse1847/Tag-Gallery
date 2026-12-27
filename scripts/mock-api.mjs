import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';

const PORT = process.env.PORT || 3999;
const TOKEN = process.env.MOCK_TOKEN || '';

const server = http.createServer((req, res) => {
  const url = new URL(req.url, `http://${req.headers.host}`);
  
  if (TOKEN && req.headers['authorization'] !== `Bearer ${TOKEN}` && !url.pathname.startsWith('/api/health')) {
    res.writeHead(401, { 'Content-Type': 'application/json', 'WWW-Authenticate': 'Bearer' });
    res.end(JSON.stringify({ error: 'unauthorized' }));
    return;
  }

  if (url.pathname === '/api/health') {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({
      version: '1.0.0',
      auth_required: !!TOKEN,
      downloads_dir: '/home/user/Pobrane/Tag-Gallery',
      sources_configured: 7
    }));
    return;
  }

  if (url.pathname === '/api/sources') {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({
      sources: [
        { id: 'rule34', label: 'Rule34', homepage: 'https://rule34.xxx', requires_auth: true, configured: false, enabled: true, safe_only: false, supports_video: true, notes: '', auth_kind: 'user_id' },
        { id: 'gelbooru', label: 'Gelbooru', homepage: 'https://gelbooru.com', requires_auth: true, configured: false, enabled: true, safe_only: false, supports_video: true, notes: '', auth_kind: 'user_id' },
        { id: 'e621', label: 'e621', homepage: 'https://e621.net', requires_auth: false, configured: true, enabled: true, safe_only: false, supports_video: true, notes: '', auth_kind: 'login' },
        { id: 'danbooru', label: 'Danbooru', homepage: 'https://danbooru.donmai.us', requires_auth: false, configured: true, enabled: true, safe_only: false, supports_video: true, notes: '', auth_kind: 'login' },
        { id: 'safebooru', label: 'Safebooru', homepage: 'https://safebooru.org', requires_auth: false, configured: true, enabled: true, safe_only: true, supports_video: false, notes: '', auth_kind: '' },
        { id: 'konachan', label: 'Konachan', homepage: 'https://konachan.com', requires_auth: false, configured: true, enabled: true, safe_only: false, supports_video: false, notes: '', auth_kind: '' },
        { id: 'yandere', label: 'Yande.re', homepage: 'https://yande.re', requires_auth: false, configured: true, enabled: true, safe_only: false, supports_video: false, notes: '', auth_kind: '' }
      ]
    }));
    return;
  }

  if (url.pathname === '/api/search') {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({
      query: { raw: url.searchParams.get('q') || '', resolved: url.searchParams.get('q') || '', tags: [], exclude_tags: [], chunks: [], per_source: {}, notes: [] },
      items: [
        {
          uid: 'e621:12345',
          source: 'e621',
          source_label: 'e621',
          id: '12345',
          post_url: 'https://e621.net/posts/12345',
          file_url: 'https://static1.e621.net/data/sample/ab/cd/abcdef.jpg',
          preview_url: 'https://static1.e621.net/data/preview/ab/cd/abcdef.jpg',
          media_type: 'image',
          file_ext: 'jpg',
          width: 1920,
          height: 1080,
          rating: 'safe',
          score: 42,
          fav_count: 10,
          file_size: 1024000,
          tags: [{ name: '1girl', kind: 'general' }, { name: 'solo', kind: 'general' }, { name: 'smile', kind: 'general' }],
          created_at: '2026-12-26T12:00:00Z'
        }
      ],
      errors: [],
      page: 1,
      limit: 40,
      has_more: false,
      took_ms: 50,
      counts: { e621: 1 }
    }));
    return;
  }

  if (url.pathname.startsWith('/api/favorites')) {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ items: [], ok: true, favorite: req.method === 'PUT' }));
    return;
  }

  if (url.pathname.startsWith('/api/library')) {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ items: [], total_bytes: 0, ok: true }));
    return;
  }

  if (url.pathname.startsWith('/api/jobs')) {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ jobs: [], job: { id: 'job_mock', uid: 'e621:12345', source: 'e621', status: 'queued', bytes: 0, total_bytes: null, filename: null, error: null, created_at: '2026-12-26T12:00:00Z', finished_at: null, preview_url: null, media_type: 'image' } }));
    return;
  }

  if (url.pathname === '/api/settings') {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({
      version: '1.0.0', auth_required: !!TOKEN, age_gate: true,
      downloads_dir: '/home/user/Pobrane/Tag-Gallery', max_file_mb: 500, default_limit: 40,
      sources: [
        { id: 'rule34', label: 'Rule34', homepage: 'https://rule34.xxx', requires_auth: true, configured: false, enabled: true, safe_only: false, supports_video: true, notes: 'Wymaga konta i klucza API.', auth_kind: 'user_id', user_id_hint: '', has_api_key: false },
        { id: 'gelbooru', label: 'Gelbooru', homepage: 'https://gelbooru.com', requires_auth: true, configured: false, enabled: true, safe_only: false, supports_video: true, notes: '', auth_kind: 'user_id', user_id_hint: '', has_api_key: false },
        { id: 'e621', label: 'e621', homepage: 'https://e621.net', requires_auth: false, configured: true, enabled: true, safe_only: false, supports_video: true, notes: '', auth_kind: 'login', user_id_hint: '', has_api_key: false },
        { id: 'danbooru', label: 'Danbooru', homepage: 'https://danbooru.donmai.us', requires_auth: false, configured: true, enabled: true, safe_only: false, supports_video: true, notes: '', auth_kind: 'login', user_id_hint: '', has_api_key: false },
        { id: 'safebooru', label: 'Safebooru', homepage: 'https://safebooru.org', requires_auth: false, configured: true, enabled: true, safe_only: true, supports_video: false, notes: '', auth_kind: '', user_id_hint: '', has_api_key: false },
        { id: 'konachan', label: 'Konachan', homepage: 'https://konachan.com', requires_auth: false, configured: true, enabled: true, safe_only: false, supports_video: false, notes: '', auth_kind: '', user_id_hint: '', has_api_key: false },
        { id: 'yandere', label: 'Yande.re', homepage: 'https://yande.re', requires_auth: false, configured: true, enabled: true, safe_only: false, supports_video: false, notes: '', auth_kind: '', user_id_hint: '', has_api_key: false }
      ]
    }));
    return;
  }

  if (url.pathname.startsWith('/api/sources/') && url.pathname.endsWith('/credentials')) {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ source: { id: 'rule34', label: 'Rule34', homepage: 'https://rule34.xxx', requires_auth: true, configured: true, enabled: true, safe_only: false, supports_video: true, notes: '', auth_kind: 'user_id', user_id_hint: '12345', has_api_key: true } }));
    return;
  }

  if (url.pathname === '/api/tags/suggest') {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    const q = url.searchParams.get('q') || '';
    res.end(JSON.stringify({ suggestions: q ? [{ name: `${q}_hair`, post_count: 775073, kind: 'general', source: 'danbooru' }, { name: q, post_count: 100, kind: 'general', source: 'e621' }] : [] }));
    return;
  }

  if (url.pathname === '/api/tags/resolve') {
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ query: { raw: '', resolved: '', tags: [], exclude_tags: [], chunks: [], per_source: {}, notes: [] } }));
    return;
  }

  if (url.pathname.startsWith('/api/download')) {
    res.writeHead(202, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ job: { id: 'job_mock', uid: 'e621:12345', source: 'e621', status: 'queued', bytes: 0, total_bytes: null, filename: null, error: null, created_at: '2026-12-26T12:00:00Z', finished_at: null, preview_url: null, media_type: 'image' }, jobs: [] }));
    return;
  }

  if (url.pathname.startsWith('/api/files/')) {
    res.writeHead(404, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ error: 'not found' }));
    return;
  }

  res.writeHead(404, { 'Content-Type': 'application/json' });
  res.end(JSON.stringify({ error: 'not found' }));
});

server.listen(PORT, () => {
  console.log(`Mock Tag Gallery API running on http://127.0.0.1:${PORT} (token: ${TOKEN || 'none'})`);
});
