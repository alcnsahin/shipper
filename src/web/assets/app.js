// shipper web UI — a small dependency-free single page app.
// Everything the `shipper` CLI can do is reachable from here; the server runs
// the real CLI for deploys, so both paths share exactly the same code.
'use strict';

(function () {
  // ─── i18n ──────────────────────────────────────────────────────────────────
  const STRINGS = {
    en: {
      nav_projects: 'Projects', nav_history: 'History', nav_settings: 'Global config',
      nav_keys: 'Keys', nav_doctor: 'Doctor',
      login_title: 'Sign in to shipper', login_body: 'Paste the access token printed by `shipper web` (or open the link it printed).',
      login_hint: 'The token is stored in ~/.shipper/web/token. Run `shipper web --new-token` to rotate it.',
      token: 'Access token', sign_in: 'Sign in', bad_token: 'That token was not accepted.',
      projects: 'Projects', add_project: 'Add project', project_folder: 'Project folder',
      browse: 'Browse…', add: 'Add', cancel: 'Cancel', save: 'Save', reload: 'Reload',
      remove: 'Remove', remove_confirm: 'Remove "{name}" from the list? Files on disk are not touched.',
      no_projects: 'No projects yet. Add the folder of a React Native / Expo / native app.',
      not_configured: 'No shipper.toml yet', missing_folder: 'Folder not found', config_error: 'shipper.toml has errors',
      last_run: 'Last run', never: 'never', running: 'running', locked_by: 'Locked by PID {pid}', stale_lock: 'Stale lock file',
      overview: 'Overview', deploy: 'Deploy', config: 'shipper.toml', setup: 'Setup (init)', history: 'History',
      platforms: 'Platform', version: 'Version', expo: 'Expo',
      validation: 'Validation', validate_again: 'Validate again', all_ok: 'No errors found.',
      has_errors: 'Fix the errors before deploying.',
      clear_lock: 'Clear stale lock', lock_cleared: 'Lock file removed.',
      deploy_title: 'Start a deploy', target: 'Target', t_ios: 'iOS (TestFlight)', t_android: 'Android (Play Store)', t_all: 'Both, in parallel',
      dry_run: 'Dry run (show what would happen, change nothing)', verbose: 'Verbose output',
      start: 'Start', starting: 'Starting…', deploy_running: 'A deploy is running for this project.', open_run: 'Open live log',
      deploy_hint: 'The deploy may ask questions (version bump, passwords). Answer them in the box under the log.',
      eas_hint: 'First Expo iOS setup runs `eas credentials`, which needs a real terminal. Run `shipper deploy ios` once in a terminal for that step.',
      need_config: 'This project has no shipper.toml yet. Use Setup first.',
      status: 'Status', started: 'Started', duration: 'Duration', source: 'Source', command: 'Command', results: 'Results',
      s_running: 'running', s_success: 'success', s_failed: 'failed', s_cancelled: 'cancelled', s_interrupted: 'interrupted',
      cancel_run: 'Cancel deploy', cancel_confirm: 'Stop this deploy? Uploads in progress are aborted.',
      input_label: 'Answer a prompt', send: 'Send', hide_input: 'Hide what I type (passwords)',
      waiting_input: 'The deploy is waiting for your answer.', sent_hidden: 'Sent (hidden).',
      follow: 'Follow output', delete_run: 'Delete', delete_run_confirm: 'Delete this run and its log?',
      no_runs: 'No deploys yet.', all_projects: 'All projects', from_web: 'web', from_cli: 'terminal',
      config_path: 'File', saved: 'Saved.', saved_backup: 'Saved. Previous version kept at {path}',
      unsaved: 'You have unsaved changes.', no_config_file: 'This file does not exist yet; saving creates it.',
      config_invalid: 'Not saved: {error}',
      global_title: 'Global config', global_body: 'Credentials and notifications shared by all projects (~/.shipper/config.toml).',
      telegram_test: 'Send Telegram test message', telegram_sent: 'Test message sent.',
      init_title: 'Set up shipper for this project', init_body: 'Values were detected from the project. Check them and save; this writes shipper.toml and, if needed, the credentials section of the global config.',
      init_all_done: 'iOS and Android are both configured. Edit shipper.toml to change them.',
      project_name: 'Project name', configure_ios: 'Configure iOS', configure_android: 'Configure Android',
      already_configured: 'already configured',
      workspace: 'Xcode workspace (optional for Expo)', scheme: 'Scheme', bundle_id: 'Bundle ID', asc_app_id: 'App Store Connect app ID (optional)',
      android_dir: 'Android project folder', package_name: 'Package name', track: 'Play track', build_type: 'Build type',
      keystore_path: 'Keystore path', keystore_alias: 'Key alias', keystore_password_path: 'Keystore password file',
      write_config: 'Write configuration', next_steps: 'Next steps',
      keys_title: 'Keys', keys_body: 'Signing keys and API keys under ~/.shipper. Contents are never shown; only names, sizes and permissions.',
      upload: 'Upload', file: 'File', folder: 'Folder', name: 'Name', size: 'Size', mode: 'Mode', modified: 'Modified',
      overwrite: 'Replace if it exists (the old file is kept as a backup)', uploaded: 'Uploaded to {path}',
      fix_perms: 'Make all keys private (chmod 600)', perms_fixed: '{n} file(s) fixed.', perms_ok: 'All key files were already private.',
      not_private: 'readable by others', empty_dir: 'empty', new_dir: 'or a new folder (e.g. myapp/ios/keys)',
      doctor_title: 'Doctor', doctor_body: 'Checks the tools a deploy needs on this machine.',
      tool: 'Tool', needed_for: 'Needed for', found: 'Found', missing: 'missing', not_on_os: 'not available on this OS',
      server: 'Server', service_mode: 'Running as a background service', foreground_mode: 'Running in a terminal',
      shipper_home: 'Data folder', yes: 'yes', no: 'no',
      error: 'Error', loading: 'Loading…',
      show_hidden: 'Show hidden folders', choose: 'Use this folder', up: 'Up', app_folder: 'app',
      log_truncated: 'Older output was skipped. Showing the end of the log.',
      connection_lost: 'Connection lost, reconnecting…',
    },
    tr: {
      nav_projects: 'Projeler', nav_history: 'Geçmiş', nav_settings: 'Genel ayarlar',
      nav_keys: 'Anahtarlar', nav_doctor: 'Sistem kontrolü',
      login_title: "shipper'a giriş", login_body: '`shipper web` komutunun yazdığı erişim anahtarını yapıştır (ya da yazdığı bağlantıyı aç).',
      login_hint: 'Anahtar ~/.shipper/web/token dosyasında. Yenilemek için `shipper web --new-token` çalıştır.',
      token: 'Erişim anahtarı', sign_in: 'Giriş yap', bad_token: 'Bu anahtar kabul edilmedi.',
      projects: 'Projeler', add_project: 'Proje ekle', project_folder: 'Proje klasörü',
      browse: 'Gözat…', add: 'Ekle', cancel: 'Vazgeç', save: 'Kaydet', reload: 'Yenile',
      remove: 'Kaldır', remove_confirm: '"{name}" listeden kaldırılsın mı? Diskteki dosyalara dokunulmaz.',
      no_projects: 'Henüz proje yok. Bir React Native / Expo / native uygulamanın klasörünü ekle.',
      not_configured: 'Henüz shipper.toml yok', missing_folder: 'Klasör bulunamadı', config_error: 'shipper.toml hatalı',
      last_run: 'Son çalışma', never: 'hiç', running: 'çalışıyor', locked_by: 'PID {pid} kilitli tutuyor', stale_lock: 'Eski kilit dosyası',
      overview: 'Genel bakış', deploy: 'Yayınla', config: 'shipper.toml', setup: 'Kurulum (init)', history: 'Geçmiş',
      platforms: 'Platform', version: 'Sürüm', expo: 'Expo',
      validation: 'Doğrulama', validate_again: 'Yeniden doğrula', all_ok: 'Hata bulunmadı.',
      has_errors: 'Yayınlamadan önce hataları düzelt.',
      clear_lock: 'Eski kilidi temizle', lock_cleared: 'Kilit dosyası silindi.',
      deploy_title: 'Yayın başlat', target: 'Hedef', t_ios: 'iOS (TestFlight)', t_android: 'Android (Play Store)', t_all: 'İkisi birden, paralel',
      dry_run: 'Deneme (ne olacağını göster, hiçbir şeyi değiştirme)', verbose: 'Ayrıntılı çıktı',
      start: 'Başlat', starting: 'Başlıyor…', deploy_running: 'Bu proje için bir yayın sürüyor.', open_run: 'Canlı kaydı aç',
      deploy_hint: 'Yayın sırasında soru sorulabilir (sürüm artırma, şifreler). Kaydın altındaki kutudan cevaplayabilirsin.',
      eas_hint: 'Expo iOS ilk kurulumu `eas credentials` çalıştırır ve gerçek bir terminal ister. O adım için bir kez terminalde `shipper deploy ios` çalıştır.',
      need_config: 'Bu projede henüz shipper.toml yok. Önce Kurulum sekmesini kullan.',
      status: 'Durum', started: 'Başlangıç', duration: 'Süre', source: 'Kaynak', command: 'Komut', results: 'Sonuçlar',
      s_running: 'çalışıyor', s_success: 'başarılı', s_failed: 'başarısız', s_cancelled: 'iptal edildi', s_interrupted: 'yarıda kaldı',
      cancel_run: 'Yayını durdur', cancel_confirm: 'Bu yayın durdurulsun mu? Süren yüklemeler kesilir.',
      input_label: 'Soruyu cevapla', send: 'Gönder', hide_input: 'Yazdığımı gizle (şifreler)',
      waiting_input: 'Yayın cevabını bekliyor.', sent_hidden: 'Gönderildi (gizli).',
      follow: 'Çıktıyı takip et', delete_run: 'Sil', delete_run_confirm: 'Bu çalışma ve kaydı silinsin mi?',
      no_runs: 'Henüz yayın yok.', all_projects: 'Tüm projeler', from_web: 'web', from_cli: 'terminal',
      config_path: 'Dosya', saved: 'Kaydedildi.', saved_backup: 'Kaydedildi. Önceki sürüm {path} olarak saklandı.',
      unsaved: 'Kaydedilmemiş değişiklikler var.', no_config_file: 'Bu dosya henüz yok; kaydedince oluşturulur.',
      config_invalid: 'Kaydedilmedi: {error}',
      global_title: 'Genel ayarlar', global_body: 'Tüm projelerin kullandığı kimlik bilgileri ve bildirimler (~/.shipper/config.toml).',
      telegram_test: 'Telegram deneme mesajı gönder', telegram_sent: 'Deneme mesajı gönderildi.',
      init_title: 'Bu proje için shipper kurulumu', init_body: 'Değerler projeden okundu. Kontrol edip kaydet; shipper.toml yazılır ve gerekirse genel ayarlara kimlik bilgisi bölümü eklenir.',
      init_all_done: 'iOS ve Android ikisi de ayarlı. Değiştirmek için shipper.toml sekmesini kullan.',
      project_name: 'Proje adı', configure_ios: 'iOS ayarla', configure_android: 'Android ayarla',
      already_configured: 'zaten ayarlı',
      workspace: 'Xcode workspace (Expo için isteğe bağlı)', scheme: 'Scheme', bundle_id: 'Bundle ID', asc_app_id: 'App Store Connect uygulama ID (isteğe bağlı)',
      android_dir: 'Android proje klasörü', package_name: 'Paket adı', track: 'Play kanalı', build_type: 'Build türü',
      keystore_path: 'Keystore yolu', keystore_alias: 'Anahtar adı (alias)', keystore_password_path: 'Keystore şifre dosyası',
      write_config: 'Ayarları yaz', next_steps: 'Sonraki adımlar',
      keys_title: 'Anahtarlar', keys_body: '~/.shipper altındaki imza ve API anahtarları. İçerikleri asla gösterilmez; sadece ad, boyut ve izinler.',
      upload: 'Yükle', file: 'Dosya', folder: 'Klasör', name: 'Ad', size: 'Boyut', mode: 'İzin', modified: 'Değişti',
      overwrite: 'Varsa değiştir (eski dosya yedek olarak saklanır)', uploaded: '{path} konumuna yüklendi',
      fix_perms: 'Tüm anahtarları gizli yap (chmod 600)', perms_fixed: '{n} dosya düzeltildi.', perms_ok: 'Tüm anahtar dosyaları zaten gizliydi.',
      not_private: 'başkaları okuyabiliyor', empty_dir: 'boş', new_dir: 'ya da yeni bir klasör (ör. myapp/ios/keys)',
      doctor_title: 'Sistem kontrolü', doctor_body: 'Bu bilgisayarda yayın için gereken araçları kontrol eder.',
      tool: 'Araç', needed_for: 'Gerekli olduğu yer', found: 'Bulundu', missing: 'yok', not_on_os: 'bu işletim sisteminde yok',
      server: 'Sunucu', service_mode: 'Arka plan servisi olarak çalışıyor', foreground_mode: 'Terminalde çalışıyor',
      shipper_home: 'Veri klasörü', yes: 'evet', no: 'hayır',
      error: 'Hata', loading: 'Yükleniyor…',
      show_hidden: 'Gizli klasörleri göster', choose: 'Bu klasörü kullan', up: 'Yukarı', app_folder: 'uygulama',
      log_truncated: 'Eski çıktı atlandı. Kaydın sonu gösteriliyor.',
      connection_lost: 'Bağlantı koptu, yeniden bağlanıyor…',
    },
  };

  let lang = localStorage.getItem('shipper.lang') ||
    ((navigator.language || '').toLowerCase().startsWith('tr') ? 'tr' : 'en');

  function t(key, vars) {
    let s = (STRINGS[lang] && STRINGS[lang][key]) || STRINGS.en[key] || key;
    if (vars) for (const k of Object.keys(vars)) s = s.split('{' + k + '}').join(String(vars[k]));
    return s;
  }

  // ─── DOM helpers ───────────────────────────────────────────────────────────
  // Build elements without innerHTML so nothing from the server is ever parsed as HTML.
  function h(tag, attrs, ...children) {
    const el = document.createElement(tag);
    if (attrs) {
      for (const [k, v] of Object.entries(attrs)) {
        if (v === undefined || v === null || v === false) continue;
        if (k === 'class') el.className = v;
        else if (k.startsWith('on') && typeof v === 'function') el.addEventListener(k.slice(2), v);
        else if (k === 'value') el.value = v;
        else if (k === 'checked') el.checked = !!v;
        else if (k === 'disabled') el.disabled = !!v;
        else el.setAttribute(k, v === true ? '' : v);
      }
    }
    append(el, children);
    return el;
  }
  function append(el, children) {
    for (const c of children) {
      if (c === null || c === undefined || c === false) continue;
      if (Array.isArray(c)) append(el, c);
      else if (c instanceof Node) el.appendChild(c);
      else el.appendChild(document.createTextNode(String(c)));
    }
  }
  const $main = () => document.getElementById('main');

  let toastTimer = null;
  function toast(msg, isError) {
    const el = document.getElementById('toast');
    el.textContent = msg;
    el.className = 'toast show' + (isError ? ' error' : '');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { el.className = 'toast'; }, isError ? 6000 : 3000);
  }

  function fmtTime(iso) {
    if (!iso) return '';
    const d = new Date(iso);
    if (isNaN(d)) return iso;
    return d.toLocaleString(lang === 'tr' ? 'tr-TR' : undefined, { dateStyle: 'medium', timeStyle: 'short' });
  }
  function fmtDuration(secs) {
    if (secs === null || secs === undefined || isNaN(secs)) return '';
    secs = Math.max(0, Math.round(secs));
    const m = Math.floor(secs / 60), s = secs % 60;
    if (m >= 60) return Math.floor(m / 60) + 'h ' + (m % 60) + 'm';
    return m ? m + 'm ' + s + 's' : s + 's';
  }
  function runDuration(run) {
    const a = Date.parse(run.started_at);
    const b = run.finished_at ? Date.parse(run.finished_at) : Date.now();
    return isNaN(a) || isNaN(b) ? '' : fmtDuration((b - a) / 1000);
  }
  function fmtSize(n) {
    if (n < 1024) return n + ' B';
    if (n < 1024 * 1024) return (n / 1024).toFixed(1) + ' KB';
    return (n / 1024 / 1024).toFixed(1) + ' MB';
  }
  function statusBadge(status) {
    return h('span', { class: 'badge ' + status }, t('s_' + status));
  }
  function platformName(p) { return p === 'ios' ? 'iOS' : 'Android'; }

  // ─── API ───────────────────────────────────────────────────────────────────
  let token = localStorage.getItem('shipper.token') || '';

  class HttpError extends Error {
    constructor(status, message) { super(message); this.status = status; }
  }

  async function api(method, path, body, opts) {
    const headers = { Authorization: 'Bearer ' + token };
    let payload;
    if (opts && opts.raw) {
      payload = body;
      headers['Content-Type'] = 'application/octet-stream';
    } else if (body !== undefined) {
      payload = JSON.stringify(body);
      headers['Content-Type'] = 'application/json';
    }
    const res = await fetch('/api' + path, { method, headers, body: payload, cache: 'no-store' });
    if (res.status === 401) {
      showLogin(true);
      throw new HttpError(401, t('bad_token'));
    }
    let data = null;
    const text = await res.text();
    if (text) { try { data = JSON.parse(text); } catch (_) { data = { error: text }; } }
    if (!res.ok) throw new HttpError(res.status, (data && data.error) || res.statusText);
    return data;
  }
  const GET = (p) => api('GET', p);
  const POST = (p, b) => api('POST', p, b === undefined ? {} : b);
  const PUT = (p, b) => api('PUT', p, b);
  const DEL = (p) => api('DELETE', p);

  // Run an async action from a button: disable it meanwhile and toast errors.
  async function busy(btn, fn) {
    if (btn) btn.disabled = true;
    try { return await fn(); }
    catch (e) { if (e.status !== 401) toast(e.message || String(e), true); }
    finally { if (btn) btn.disabled = false; }
  }

  // ─── Router ────────────────────────────────────────────────────────────────
  let cleanup = [];
  function onLeave(fn) { cleanup.push(fn); }

  function route() {
    for (const fn of cleanup) { try { fn(); } catch (_) { /* ignore */ } }
    cleanup = [];
    if (!token) { showLogin(false); return; }
    const hash = location.hash.replace(/^#\/?/, '');
    const parts = hash.split('/').filter(Boolean).map(decodeURIComponent);
    renderNav(parts[0] || 'projects');
    const main = $main();
    main.replaceChildren(h('p', { class: 'muted' }, t('loading')));
    const view = {
      '': viewProjects, projects: viewProjects, project: viewProject, run: viewRun,
      history: viewHistory, settings: viewSettings, keys: viewKeys, doctor: viewDoctor,
    }[parts[0] || ''] || viewProjects;
    Promise.resolve(view(parts.slice(1))).catch((e) => {
      if (e.status === 401) return;
      main.replaceChildren(h('div', { class: 'notice error' }, t('error') + ': ' + (e.message || e)));
    });
    main.focus({ preventScroll: true });
  }

  function renderNav(active) {
    if (active === 'project') active = 'projects';
    if (active === 'run') active = 'history';
    const items = [
      ['projects', '#/', '▦', t('nav_projects')],
      ['history', '#/history', '⟲', t('nav_history')],
      ['settings', '#/settings', '⚙', t('nav_settings')],
      ['keys', '#/keys', '⚿', t('nav_keys')],
      ['doctor', '#/doctor', '✚', t('nav_doctor')],
    ];
    document.getElementById('nav').replaceChildren(...items.map(([k, href, icon, label]) =>
      h('a', { href, class: k === active ? 'active' : '' }, h('span', { 'aria-hidden': 'true' }, icon), label)));
  }

  function pageHead(title, sub, actions) {
    return h('div', { class: 'page-head' },
      h('div', null, h('h1', null, title), sub ? h('div', { class: 'muted' }, sub) : null),
      actions ? h('div', { class: 'row' }, actions) : null);
  }

  // ─── Login ─────────────────────────────────────────────────────────────────
  function showLogin(failed) {
    for (const fn of cleanup) { try { fn(); } catch (_) { /* ignore */ } }
    cleanup = [];
    localStorage.removeItem('shipper.token');
    token = '';
    document.getElementById('nav').replaceChildren();
    const input = h('input', { type: 'password', class: 'wide mono', autocomplete: 'off', placeholder: t('token') });
    const form = h('form', {
      class: 'card login stack',
      onsubmit: async (e) => {
        e.preventDefault();
        token = input.value.trim();
        try {
          await GET('/info');
          localStorage.setItem('shipper.token', token);
          if (location.hash !== '#/') location.hash = '#/'; else route();
          loadInfo();
        } catch (_) { /* showLogin already re-rendered */ }
      },
    },
    h('h1', null, t('login_title')),
    failed ? h('div', { class: 'notice error' }, t('bad_token')) : null,
    h('p', null, t('login_body')),
    input,
    h('div', { class: 'row' }, h('button', { class: 'primary', type: 'submit' }, t('sign_in'))),
    h('p', { class: 'muted small' }, t('login_hint')));
    $main().replaceChildren(form);
    input.focus();
  }

  async function loadInfo() {
    try {
      const info = await GET('/info');
      document.getElementById('version').textContent = 'v' + info.version;
    } catch (_) { /* handled */ }
  }

  // ─── Folder picker ─────────────────────────────────────────────────────────
  function folderPicker(startPath, onPick) {
    const box = h('div', { class: 'card stack' });
    let hidden = false;
    async function load(path) {
      const q = new URLSearchParams();
      if (path) q.set('path', path);
      if (hidden) q.set('hidden', 'true');
      let data;
      try { data = await GET('/fs/list?' + q); } catch (e) {
        if (path) { load(''); return; }
        toast(e.message, true);
        return;
      }
      const list = h('div', { class: 'picker' },
        data.parent ? h('div', { onclick: () => load(data.parent) }, h('span', null, '⬑ ' + t('up'))) : null,
        data.entries.map((e) => h('div', { onclick: () => load(e.path), title: e.path },
          h('span', null, '📁 ' + e.name),
          h('span', { class: 'row' },
            e.has_shipper_toml ? h('span', { class: 'badge ok' }, 'shipper.toml') : null,
            e.is_app ? h('span', { class: 'badge' }, t('app_folder')) : null))));
      box.replaceChildren(
        h('div', { class: 'row spread' },
          h('code', null, data.path),
          h('label', { class: 'check small' },
            h('input', { type: 'checkbox', checked: hidden, onchange: (ev) => { hidden = ev.target.checked; load(data.path); } }),
            t('show_hidden'))),
        list,
        h('div', { class: 'row' },
          h('button', { type: 'button', class: 'primary', onclick: () => onPick(data.path) }, t('choose')),
          h('button', { type: 'button', onclick: () => onPick(null) }, t('cancel'))));
    }
    load(startPath);
    return box;
  }

  // ─── Projects ──────────────────────────────────────────────────────────────
  async function viewProjects() {
    const projects = await GET('/projects');
    const main = $main();
    const addArea = h('div');
    const addBtn = h('button', { class: 'primary', onclick: () => showAdd() }, '+ ' + t('add_project'));

    function showAdd() {
      const input = h('input', { type: 'text', class: 'wide mono', placeholder: '~/code/my-app' });
      const pickerArea = h('div');
      const submit = h('button', { class: 'primary', type: 'submit' }, t('add'));
      const form = h('form', {
        class: 'card stack',
        onsubmit: (e) => {
          e.preventDefault();
          busy(submit, async () => {
            const p = await POST('/projects', { path: input.value });
            location.hash = '#/project/' + encodeURIComponent(p.id) + (p.has_config ? '' : '/setup');
          });
        },
      },
      h('h2', null, t('add_project')),
      h('label', { class: 'field' }, h('span', null, t('project_folder')), input),
      h('div', { class: 'row' },
        submit,
        h('button', {
          type: 'button',
          onclick: () => pickerArea.replaceChildren(folderPicker(input.value, (p) => {
            pickerArea.replaceChildren();
            if (p) input.value = p;
          })),
        }, t('browse')),
        h('button', { type: 'button', onclick: () => addArea.replaceChildren() }, t('cancel'))),
      pickerArea);
      addArea.replaceChildren(form);
      input.focus();
    }

    const grid = h('div', { class: 'grid' }, projects.map(projectCard));
    main.replaceChildren(
      pageHead(t('projects'), null, [addBtn]),
      addArea,
      projects.length ? grid : h('div', { class: 'card empty' }, t('no_projects')));
    if (!projects.length) showAdd();

    // Keep running/last-run badges fresh while the list is open.
    let current = projects;
    const timer = setInterval(async () => {
      if (!current.some((p) => p.active_run || p.lock_pid)) return;
      try {
        current = await GET('/projects');
        grid.replaceChildren(...current.map(projectCard));
      } catch (_) { /* ignore */ }
    }, 5000);
    onLeave(() => clearInterval(timer));
  }

  function projectCard(p) {
    const title = p.name || p.path.split('/').filter(Boolean).pop();
    let state = null;
    if (!p.exists) state = h('span', { class: 'badge error' }, t('missing_folder'));
    else if (p.config_error) state = h('span', { class: 'badge error' }, t('config_error'));
    else if (!p.has_config) state = h('span', { class: 'badge warn' }, t('not_configured'));
    return h('div', {
      class: 'card project-card stack',
      onclick: () => { location.hash = '#/project/' + encodeURIComponent(p.id); },
    },
    h('div', { class: 'row spread' },
      h('h2', null, title),
      p.active_run ? h('span', { class: 'badge running' }, t('running')) : null),
    h('div', { class: 'path' }, p.path),
    h('div', { class: 'row' },
      state,
      p.ios ? h('span', { class: 'badge' }, 'iOS') : null,
      p.android ? h('span', { class: 'badge' }, 'Android') : null,
      p.is_expo ? h('span', { class: 'badge' }, 'Expo') : null,
      p.lock_pid && !p.active_run ? h('span', { class: 'badge warn' }, t('locked_by', { pid: p.lock_pid })) : null),
    p.versions.length ? h('div', { class: 'small' }, p.versions.map((v) => h('div', null,
      h('b', null, platformName(v.platform) + ' '),
      v.error ? h('span', { class: 'muted' }, v.error) : v.version + ' (' + v.build + ')'))) : null,
    h('div', { class: 'small muted' }, t('last_run') + ': ',
      p.last_run ? [fmtTime(p.last_run.started_at), ' ', statusBadge(p.last_run.status)] : t('never')));
  }

  // ─── Project detail ────────────────────────────────────────────────────────
  async function viewProject(parts) {
    const id = parts[0];
    const tab = parts[1] || 'overview';
    const data = await GET('/projects/' + encodeURIComponent(id));
    const p = data.project;
    const title = p.name || p.path.split('/').filter(Boolean).pop();
    const base = '#/project/' + encodeURIComponent(id);
    const tabs = [
      ['overview', t('overview')], ['deploy', t('deploy')], ['config', t('config')],
      ['setup', t('setup')], ['history', t('history')],
    ];
    const removeBtn = h('button', {
      class: 'danger',
      onclick: (e) => {
        if (!confirm(t('remove_confirm', { name: title }))) return;
        busy(e.currentTarget, async () => { await DEL('/projects/' + encodeURIComponent(id)); location.hash = '#/'; });
      },
    }, t('remove'));
    const body = h('div');
    $main().replaceChildren(
      pageHead(title, h('code', null, p.path), [removeBtn]),
      h('nav', { class: 'tabs' }, tabs.map(([k, label]) =>
        h('a', { href: base + '/' + k, class: k === tab ? 'active' : '' }, label))),
      body);
    const views = { overview: tabOverview, deploy: tabDeploy, config: tabConfig, setup: tabSetup, history: tabHistory };
    await (views[tab] || tabOverview)(body, id, data);
  }

  function validationCard(report, onRevalidate) {
    const marks = { ok: '✓', info: 'i', warn: '!', error: '✗' };
    return h('div', { class: 'card' },
      h('div', { class: 'row spread' },
        h('h2', null, t('validation')),
        onRevalidate ? h('button', { onclick: (e) => onRevalidate(e.currentTarget) }, t('validate_again')) : null),
      report.checks.some((c) => c.level === 'error')
        ? h('div', { class: 'notice error' }, t('has_errors'))
        : h('div', { class: 'notice ok' }, t('all_ok')),
      h('ul', { class: 'checks' }, report.checks.map((c) => h('li', null,
        h('span', { class: 'mark ' + c.level }, marks[c.level] || '·'), h('span', null, c.message)))));
  }

  async function tabOverview(body, id, data) {
    const p = data.project;
    const enc = encodeURIComponent(id);
    const parts = [];
    if (p.active_run) {
      parts.push(h('div', { class: 'notice row spread' },
        h('span', null, h('span', { class: 'badge running' }, t('running')), ' ', t('deploy_running')),
        h('a', { class: 'btn', href: '#/run/' + encodeURIComponent(p.active_run) }, t('open_run'))));
    } else if (p.lock_file_exists) {
      parts.push(h('div', { class: 'notice warn row spread' },
        h('span', null, p.lock_pid ? t('locked_by', { pid: p.lock_pid }) : t('stale_lock')),
        !p.lock_pid ? h('button', {
          onclick: (e) => busy(e.currentTarget, async () => {
            await DEL('/projects/' + enc + '/lock');
            toast(t('lock_cleared'));
            route();
          }),
        }, t('clear_lock')) : null));
    }

    parts.push(h('div', { class: 'card' }, h('div', { class: 'stats' },
      p.versions.map((v) => h('div', { class: 'stat' },
        h('span', { class: 'muted small' }, platformName(v.platform)),
        v.error ? h('span', { class: 'muted small' }, v.error) : h('b', null, v.version + ' (' + v.build + ')'))),
      h('div', { class: 'stat' }, h('span', { class: 'muted small' }, t('expo')), h('b', null, p.is_expo ? t('yes') : t('no'))),
      h('div', { class: 'stat' }, h('span', { class: 'muted small' }, t('last_run')),
        p.last_run ? h('a', { href: '#/run/' + encodeURIComponent(p.last_run.id) },
          fmtTime(p.last_run.started_at), ' ', statusBadge(p.last_run.status)) : h('b', null, t('never'))))));

    if (!p.exists) {
      parts.push(h('div', { class: 'notice error' }, t('missing_folder')));
    } else if (!p.has_config) {
      parts.push(h('div', { class: 'notice warn row spread' }, h('span', null, t('need_config')),
        h('a', { class: 'btn', href: '#/project/' + enc + '/setup' }, t('setup'))));
    } else if (data.validation) {
      let card;
      const revalidate = (btn) => busy(btn, async () => {
        const r = await GET('/projects/' + enc + '/validate');
        const next = validationCard(r, revalidate);
        card.replaceWith(next);
        card = next;
      });
      card = validationCard(data.validation, revalidate);
      parts.push(card);
    }
    body.replaceChildren(...parts);
  }

  async function tabDeploy(body, id, data) {
    const p = data.project;
    if (!p.has_config || p.config_error) {
      body.replaceChildren(h('div', { class: 'notice warn' }, p.config_error ? t('config_error') + ': ' + p.config_error : t('need_config')));
      return;
    }
    if (p.active_run) {
      body.replaceChildren(h('div', { class: 'notice row spread' }, t('deploy_running'),
        h('a', { class: 'btn primary', href: '#/run/' + encodeURIComponent(p.active_run) }, t('open_run'))));
      return;
    }
    const targets = [];
    if (p.ios) targets.push(['ios', t('t_ios')]);
    if (p.android) targets.push(['android', t('t_android')]);
    if (p.ios && p.android) targets.push(['all', t('t_all')]);
    const radios = targets.map(([v, label], i) => h('label', { class: 'check' },
      h('input', { type: 'radio', name: 'target', value: v, checked: i === 0 }), label));
    const dry = h('input', { type: 'checkbox' });
    const verbose = h('input', { type: 'checkbox' });
    const hasErrors = data.validation && data.validation.checks.some((c) => c.level === 'error');
    const startLabel = '🚀 ' + t('start');
    const startBtn = h('button', { class: 'primary', type: 'submit' }, startLabel);
    const form = h('form', {
      class: 'card stack',
      onsubmit: (e) => {
        e.preventDefault();
        const target = form.querySelector('input[name=target]:checked').value;
        busy(startBtn, async () => {
          startBtn.textContent = t('starting');
          try {
            const run = await POST('/projects/' + encodeURIComponent(id) + '/deploy',
              { target, dry_run: dry.checked, verbose: verbose.checked });
            location.hash = '#/run/' + encodeURIComponent(run.id);
          } finally { startBtn.textContent = startLabel; }
        });
      },
    },
    h('h2', null, t('deploy_title')),
    hasErrors ? h('div', { class: 'notice error' }, t('has_errors')) : null,
    h('fieldset', null, h('legend', null, t('target')), h('div', { class: 'stack' }, radios)),
    h('label', { class: 'check' }, dry, t('dry_run')),
    h('label', { class: 'check' }, verbose, t('verbose')),
    h('div', { class: 'row' }, startBtn),
    h('p', { class: 'muted small' }, t('deploy_hint')),
    p.is_expo && p.ios ? h('p', { class: 'muted small' }, t('eas_hint')) : null);
    body.replaceChildren(form);
  }

  // A plain textarea editor for TOML files. The server validates before saving.
  function tomlEditor(load, save) {
    const wrap = h('div', { class: 'card stack' });
    let original = '';
    const area = h('textarea', { class: 'code', spellcheck: 'false', autocapitalize: 'off', autocomplete: 'off' });
    const info = h('div', { class: 'small muted' });
    const msg = h('div');
    const saveBtn = h('button', { class: 'primary' }, t('save'));
    const reloadBtn = h('button', null, t('reload'));
    area.addEventListener('keydown', (e) => {
      if (e.key === 'Tab' && !e.shiftKey) {
        e.preventDefault();
        area.setRangeText('  ', area.selectionStart, area.selectionEnd, 'end');
      } else if ((e.metaKey || e.ctrlKey) && e.key === 's') {
        e.preventDefault();
        saveBtn.click();
      }
    });
    area.addEventListener('input', () => {
      info.textContent = area.value !== original ? t('unsaved') : '';
    });
    async function doLoad() {
      const d = await load();
      original = d.text || '';
      area.value = original;
      info.textContent = d.exists ? '' : t('no_config_file');
      msg.replaceChildren(d.error ? h('div', { class: 'notice error' }, d.error) : '');
      return d;
    }
    saveBtn.addEventListener('click', () => busy(saveBtn, async () => {
      try {
        const r = await save(area.value);
        original = area.value;
        info.textContent = '';
        msg.replaceChildren(h('div', { class: 'notice ok' }, r.backup ? t('saved_backup', { path: r.backup }) : t('saved')));
        if (r.validation) msg.appendChild(validationCard(r.validation));
      } catch (e) {
        if (e.status === 401) throw e;
        msg.replaceChildren(h('div', { class: 'notice error' }, t('config_invalid', { error: e.message })));
      }
    }));
    reloadBtn.addEventListener('click', () => busy(reloadBtn, doLoad));
    const beforeUnload = (e) => { if (area.value !== original) { e.preventDefault(); e.returnValue = ''; } };
    window.addEventListener('beforeunload', beforeUnload);
    onLeave(() => window.removeEventListener('beforeunload', beforeUnload));
    return { wrap, area, info, msg, saveBtn, reloadBtn, doLoad };
  }

  function editorLayout(ed, d) {
    ed.wrap.append(
      h('div', { class: 'row spread' }, h('span', { class: 'small' }, t('config_path') + ': ', h('code', null, d.path)), ed.info),
      ed.area,
      h('div', { class: 'row' }, ed.saveBtn, ed.reloadBtn),
      ed.msg);
    return ed.wrap;
  }

  async function tabConfig(body, id) {
    const enc = encodeURIComponent(id);
    const ed = tomlEditor(() => GET('/projects/' + enc + '/config'), (text) => PUT('/projects/' + enc + '/config', { text }));
    const d = await ed.doLoad();
    body.replaceChildren(editorLayout(ed, d));
  }

  async function tabSetup(body, id) {
    const enc = encodeURIComponent(id);
    const d = await GET('/projects/' + enc + '/init');
    if (d.existing_ios && d.existing_android) {
      body.replaceChildren(h('div', { class: 'notice ok' }, t('init_all_done')));
      return;
    }
    const field = (label, value, opts) => {
      const input = opts && opts.options
        ? h('select', null, opts.options.map((o) => h('option', { value: o, selected: o === value ? 'selected' : null }, o)))
        : h('input', { type: 'text', class: 'wide mono', value: value || '', placeholder: (opts && opts.placeholder) || '' });
      return { input, el: h('label', { class: 'field' }, h('span', null, label), input) };
    };
    const ios = d.ios || {};
    const and = d.android || {};
    const f = {
      name: field(t('project_name'), d.project_name || ''),
      workspace: field(t('workspace'), ios.workspace || ''),
      scheme: field(t('scheme'), ios.scheme || ''),
      bundle_id: field(t('bundle_id'), ios.bundle_id || '', { placeholder: 'com.example.app' }),
      asc_app_id: field(t('asc_app_id'), ios.asc_app_id || ''),
      project_dir: field(t('android_dir'), and.project_dir || 'android'),
      package_name: field(t('package_name'), and.package_name || '', { placeholder: 'com.example.app' }),
      track: field(t('track'), and.track || 'internal', { options: ['internal', 'alpha', 'beta', 'production'] }),
      build_type: field(t('build_type'), and.build_type === 'apk' ? 'apk' : 'bundle', { options: ['bundle', 'apk'] }),
      keystore_path: field(t('keystore_path'), and.keystore_path || ''),
      keystore_alias: field(t('keystore_alias'), and.keystore_alias || ''),
      keystore_password_path: field(t('keystore_password_path'), and.keystore_password_path || ''),
    };
    if (d.existing) f.name.input.disabled = true;
    const iosOn = h('input', { type: 'checkbox', checked: !d.existing_ios && (!!d.ios || !d.existing), disabled: d.existing_ios });
    const andOn = h('input', { type: 'checkbox', checked: !d.existing_android && (!!d.android || !d.existing), disabled: d.existing_android });
    const iosFields = h('div', { class: 'form-grid' }, f.workspace.el, f.scheme.el, f.bundle_id.el, f.asc_app_id.el);
    const andFields = h('div', { class: 'form-grid' }, f.project_dir.el, f.package_name.el, f.track.el, f.build_type.el,
      f.keystore_path.el, f.keystore_alias.el, f.keystore_password_path.el);
    const sync = () => {
      iosFields.classList.toggle('hidden', !iosOn.checked);
      andFields.classList.toggle('hidden', !andOn.checked);
    };
    iosOn.addEventListener('change', sync);
    andOn.addEventListener('change', sync);
    sync();
    const result = h('div');
    const submit = h('button', { class: 'primary', type: 'submit' }, t('write_config'));
    const v = (x) => x.input.value.trim();
    const opt = (x) => v(x) || null;
    const form = h('form', {
      class: 'card stack',
      onsubmit: (e) => {
        e.preventDefault();
        const req = {
          project_name: v(f.name),
          ios: iosOn.checked && !iosOn.disabled ? {
            workspace: opt(f.workspace), scheme: v(f.scheme), bundle_id: v(f.bundle_id), asc_app_id: opt(f.asc_app_id),
          } : null,
          android: andOn.checked && !andOn.disabled ? {
            project_dir: v(f.project_dir), package_name: v(f.package_name), track: v(f.track), build_type: v(f.build_type),
            keystore_path: v(f.keystore_path), keystore_alias: v(f.keystore_alias), keystore_password_path: v(f.keystore_password_path),
          } : null,
        };
        busy(submit, async () => {
          const out = await POST('/projects/' + enc + '/init', req);
          result.replaceChildren(h('div', { class: 'notice ok stack' },
            h('ul', null, out.messages.map((m) => h('li', null, m))),
            out.next_steps.length ? [h('b', null, t('next_steps')), h('ol', null, out.next_steps.map((m) => h('li', null, m)))] : null,
            h('a', { class: 'btn', href: '#/project/' + enc + '/overview' }, t('overview'))));
          form.querySelectorAll('input, select, button').forEach((el) => { el.disabled = true; });
        });
      },
    },
    h('h2', null, t('init_title')),
    h('p', { class: 'muted' }, t('init_body')),
    f.name.el,
    h('fieldset', null, h('legend', null, h('label', { class: 'check' }, iosOn, t('configure_ios'), ' ',
      d.existing_ios ? h('span', { class: 'badge ok' }, t('already_configured')) : null)), iosFields),
    h('fieldset', null, h('legend', null, h('label', { class: 'check' }, andOn, t('configure_android'), ' ',
      d.existing_android ? h('span', { class: 'badge ok' }, t('already_configured')) : null)), andFields),
    h('div', { class: 'row' }, submit));
    body.replaceChildren(form, result);
  }

  async function tabHistory(body, id) {
    const runs = await GET('/runs?project_id=' + encodeURIComponent(id));
    body.replaceChildren(runsTable(runs, false, () => tabHistory(body, id)));
  }

  function runsTable(runs, showProject, refresh) {
    if (!runs.length) return h('div', { class: 'card empty' }, t('no_runs'));
    return h('div', { class: 'card' }, h('table', null,
      h('thead', null, h('tr', null,
        h('th', null, t('started')),
        showProject ? h('th', null, t('nav_projects')) : null,
        h('th', null, t('command')), h('th', null, t('status')), h('th', null, t('duration')),
        h('th', null, t('source')), h('th', null, ''))),
      h('tbody', null, runs.map((r) => h('tr', {
        class: 'clickable',
        onclick: (e) => { if (!e.target.closest('button')) location.hash = '#/run/' + encodeURIComponent(r.id); },
      },
      h('td', null, fmtTime(r.started_at)),
      showProject ? h('td', null, r.project_name) : null,
      h('td', null, h('code', null, 'shipper ' + r.args.join(' '))),
      h('td', null, statusBadge(r.status)),
      h('td', null, runDuration(r)),
      h('td', { class: 'muted' }, r.source === 'web' ? t('from_web') : t('from_cli')),
      h('td', null, r.status !== 'running' ? h('button', {
        class: 'link danger',
        onclick: (e) => {
          if (!confirm(t('delete_run_confirm'))) return;
          busy(e.currentTarget, async () => { await DEL('/runs/' + encodeURIComponent(r.id)); refresh(); });
        },
      }, t('delete_run')) : null))))));
  }

  // ─── History ───────────────────────────────────────────────────────────────
  async function viewHistory() {
    const [runs, projects] = await Promise.all([GET('/runs?limit=300'), GET('/projects')]);
    const select = h('select', null, h('option', { value: '' }, t('all_projects')),
      projects.map((p) => h('option', { value: p.id }, p.name || p.path)));
    const area = h('div');
    const load = async () => {
      const q = select.value ? '&project_id=' + encodeURIComponent(select.value) : '';
      render(await GET('/runs?limit=300' + q));
    };
    const render = (list) => area.replaceChildren(runsTable(list, true, () => load().catch(() => {})));
    select.addEventListener('change', () => load().catch((e) => toast(e.message, true)));
    render(runs);
    $main().replaceChildren(pageHead(t('history'), null, [select]), area);
  }

  // ─── ANSI → DOM ────────────────────────────────────────────────────────────
  // Renders SGR colour codes as spans and drops every other control sequence.
  /* eslint-disable no-control-regex */
  const ANSI_COMPLETE = /^\x1b(\[[0-9;?]*[ -/]*[@-~]|\][^\x07\x1b]*(\x07|\x1b\\)|[@-Z\\-_])/;
  const ANSI_ANY = /\x1b\[([0-9;?]*)([ -/]*)([@-~])|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-Z\\-_]/g;
  const CONTROL = /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/g;
  /* eslint-enable no-control-regex */

  class AnsiRenderer {
    constructor(target) {
      this.target = target;
      this.pending = '';
      this.state = { b: false, d: false, i: false, u: false, fg: null };
      this.endsWithNewline = true;
    }
    write(chunk) {
      let s = this.pending + chunk;
      this.pending = '';
      // Keep an unfinished escape sequence for the next chunk.
      const lastEsc = s.lastIndexOf('\x1b');
      if (lastEsc !== -1 && s.length - lastEsc < 64 && !ANSI_COMPLETE.test(s.slice(lastEsc))) {
        this.pending = s.slice(lastEsc);
        s = s.slice(0, lastEsc);
      }
      s = s.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
      const frag = document.createDocumentFragment();
      ANSI_ANY.lastIndex = 0;
      let last = 0;
      let m;
      while ((m = ANSI_ANY.exec(s)) !== null) {
        if (m.index > last) this.emit(frag, s.slice(last, m.index));
        if (m[3] === 'm' && !m[2]) this.sgr(m[1]);
        last = ANSI_ANY.lastIndex;
      }
      if (last < s.length) this.emit(frag, s.slice(last));
      this.target.appendChild(frag);
      if (s.length) this.endsWithNewline = s.endsWith('\n');
    }
    emit(frag, text) {
      text = text.replace(CONTROL, '');
      if (!text) return;
      const st = this.state;
      const cls = [];
      if (st.b) cls.push('b');
      if (st.d) cls.push('d');
      if (st.i) cls.push('i');
      if (st.u) cls.push('u');
      if (st.fg) cls.push('c' + st.fg);
      if (!cls.length) { frag.appendChild(document.createTextNode(text)); return; }
      const span = document.createElement('span');
      span.className = cls.join(' ');
      span.textContent = text;
      frag.appendChild(span);
    }
    sgr(params) {
      const codes = params === '' ? [0] : params.split(';').map((x) => parseInt(x, 10) || 0);
      const st = this.state;
      for (let i = 0; i < codes.length; i++) {
        const c = codes[i];
        if (c === 0) Object.assign(st, { b: false, d: false, i: false, u: false, fg: null });
        else if (c === 1) st.b = true;
        else if (c === 2) st.d = true;
        else if (c === 3) st.i = true;
        else if (c === 4) st.u = true;
        else if (c === 22) { st.b = false; st.d = false; }
        else if (c === 23) st.i = false;
        else if (c === 24) st.u = false;
        else if ((c >= 30 && c <= 37) || (c >= 90 && c <= 97)) st.fg = c;
        else if (c === 39) st.fg = null;
        else if (c === 38 || c === 48) {
          // 256-colour / truecolour: map the basic 16 for the foreground, skip the rest.
          if (codes[i + 1] === 5) {
            if (c === 38) { const n = codes[i + 2]; st.fg = n < 8 ? 30 + n : n < 16 ? 82 + n : 37; }
            i += 2;
          } else if (codes[i + 1] === 2) { i += 4; }
        }
      }
    }
  }

  // ─── Run (live log) ────────────────────────────────────────────────────────
  async function viewRun(parts) {
    const id = parts[0];
    const enc = encodeURIComponent(id);
    let run = await GET('/runs/' + enc);
    const pre = h('pre', { class: 'log', tabindex: '0' });
    const renderer = new AnsiRenderer(pre);
    const headArea = h('div');
    const resultsArea = h('div');
    const notice = h('div');
    const follow = h('input', { type: 'checkbox', checked: true });
    let closed = false;
    let controller = null;
    onLeave(() => { closed = true; if (controller) controller.abort(); });

    // Answering prompts of the running deploy (version bump, passwords…).
    const answer = h('input', { type: 'text', class: 'wide mono', autocomplete: 'off', placeholder: '…' });
    const hide = h('input', { type: 'checkbox' });
    hide.addEventListener('change', () => { answer.type = hide.checked ? 'password' : 'text'; answer.focus(); });
    const sendBtn = h('button', { class: 'primary', type: 'submit' }, t('send'));
    const sendText = (text) => busy(sendBtn, async () => {
      await POST('/runs/' + enc + '/input', { text });
      if (hide.checked) toast(t('sent_hidden'));
      answer.value = '';
      promptBox.classList.remove('waiting');
      waitingText.textContent = '';
      answer.focus();
    });
    const waitingText = h('span', { class: 'small' });
    const promptBox = h('form', {
      class: 'card prompt-box stack',
      onsubmit: (e) => { e.preventDefault(); sendText(answer.value); },
    },
    h('div', { class: 'row spread' }, h('b', null, t('input_label')), waitingText),
    h('div', { class: 'row' }, answer, sendBtn,
      h('button', { type: 'button', onclick: () => sendText('y') }, 'y'),
      h('button', { type: 'button', onclick: () => sendText('n') }, 'n'),
      h('button', { type: 'button', title: 'Enter', onclick: () => sendText('') }, '↵')),
    h('label', { class: 'check small' }, hide, t('hide_input')));

    const cancelBtn = h('button', {
      class: 'danger',
      onclick: (e) => {
        if (!confirm(t('cancel_confirm'))) return;
        busy(e.currentTarget, () => POST('/runs/' + enc + '/cancel'));
      },
    }, '■ ' + t('cancel_run'));

    function renderHead() {
      headArea.replaceChildren(pageHead(
        h('span', null, run.project_name, ' ', statusBadge(run.status)),
        h('span', null, h('code', null, 'shipper ' + run.args.join(' ')), ' · ', fmtTime(run.started_at),
          ' · ', runDuration(run), ' · ', run.source === 'web' ? t('from_web') : t('from_cli')),
        run.status === 'running' && run.source === 'web' ? [cancelBtn] : null));
      promptBox.classList.toggle('hidden', run.status !== 'running' || run.source !== 'web');
      if (run.results && run.results.length) {
        resultsArea.replaceChildren(h('div', { class: 'card' }, h('h2', null, t('results')), h('table', null,
          h('thead', null, h('tr', null, h('th', null, t('platforms')), h('th', null, t('status')),
            h('th', null, t('version')), h('th', null, ''), h('th', null, t('duration')))),
          h('tbody', null, run.results.map((r) => h('tr', null,
            h('td', null, platformName(r.platform)),
            h('td', null, statusBadge(r.success ? 'success' : 'failed')),
            h('td', null, r.version ? r.version + ' (' + r.build_number + ')' : ''),
            h('td', { class: r.error ? '' : 'muted' }, r.error || r.destination),
            h('td', null, fmtDuration(r.elapsed_secs))))))));
      }
    }

    const scroll = () => { if (follow.checked) pre.scrollTop = pre.scrollHeight; };
    pre.addEventListener('scroll', () => {
      const atBottom = pre.scrollHeight - pre.scrollTop - pre.clientHeight < 40;
      if (run.status === 'running') follow.checked = atBottom;
    });

    let offset = 0;
    let idleTimer = null;
    // A prompt is output that does not end with a newline, after which output stops.
    function markWaiting(endsWithNewline) {
      clearTimeout(idleTimer);
      promptBox.classList.remove('waiting');
      waitingText.textContent = '';
      if (run.status === 'running' && run.source === 'web' && !endsWithNewline) {
        idleTimer = setTimeout(() => {
          promptBox.classList.add('waiting');
          waitingText.textContent = t('waiting_input');
          if (document.activeElement !== answer) answer.focus({ preventScroll: true });
        }, 400);
      }
    }
    onLeave(() => clearTimeout(idleTimer));

    async function stream() {
      let retries = 0;
      let first = true;
      while (!closed) {
        controller = new AbortController();
        try {
          const res = await fetch('/api/runs/' + enc + '/stream?offset=' + offset, {
            headers: { Authorization: 'Bearer ' + token }, signal: controller.signal, cache: 'no-store',
          });
          if (res.status === 401) { showLogin(true); return; }
          if (!res.ok) throw new Error(res.statusText);
          notice.replaceChildren();
          retries = 0;
          const reader = res.body.getReader();
          const dec = new TextDecoder();
          let buf = '';
          for (;;) {
            const { value, done } = await reader.read();
            if (done) break;
            buf += dec.decode(value, { stream: true });
            let nl;
            while ((nl = buf.indexOf('\n')) !== -1) {
              const line = buf.slice(0, nl);
              buf = buf.slice(nl + 1);
              if (!line) continue;
              let msg;
              try { msg = JSON.parse(line); } catch (_) { continue; }
              if (msg.t === 'log') {
                // The server caps one read at 1 MiB; a first chunk ending far beyond
                // its own length means the start of a huge log was skipped.
                if (first && offset === 0 && msg.o > new TextEncoder().encode(msg.d).length) {
                  notice.replaceChildren(h('div', { class: 'notice small' }, t('log_truncated')));
                }
                first = false;
                offset = msg.o;
                renderer.write(msg.d);
                scroll();
                markWaiting(renderer.endsWithNewline);
              } else if (msg.t === 'end') {
                if (msg.run) run = msg.run;
                renderHead();
                markWaiting(true);
                return;
              }
            }
          }
          // Stream closed without an "end" message: refresh the state and retry.
          run = await GET('/runs/' + enc);
          renderHead();
          if (run.status !== 'running') return;
        } catch (e) {
          if (closed || e.name === 'AbortError' || e.status === 401) return;
          notice.replaceChildren(h('div', { class: 'notice warn small' }, t('connection_lost')));
          retries++;
          await new Promise((r) => setTimeout(r, Math.min(10000, 500 * retries)));
        }
      }
    }

    renderHead();
    follow.addEventListener('change', scroll);
    $main().replaceChildren(headArea, notice, resultsArea, pre,
      h('div', { class: 'row' }, h('label', { class: 'check small' }, follow, t('follow'))),
      promptBox);
    // Keep the running duration fresh.
    const tick = setInterval(() => { if (run.status === 'running') renderHead(); }, 5000);
    onLeave(() => clearInterval(tick));
    stream();
  }

  // ─── Global config ─────────────────────────────────────────────────────────
  async function viewSettings() {
    const ed = tomlEditor(() => GET('/global-config'), (text) => PUT('/global-config', { text }));
    const d = await ed.doLoad();
    const testBtn = h('button', {
      onclick: () => busy(testBtn, async () => { await POST('/notify/test'); toast(t('telegram_sent')); }),
    }, '✈ ' + t('telegram_test'));
    $main().replaceChildren(pageHead(t('global_title'), t('global_body'), [testBtn]), editorLayout(ed, d));
  }

  // ─── Keys ──────────────────────────────────────────────────────────────────
  async function viewKeys() {
    const dirs = await GET('/keys');
    const fixBtn = h('button', {
      onclick: () => busy(fixBtn, async () => {
        const r = await POST('/keys/fix-permissions');
        toast(r.changed.length ? t('perms_fixed', { n: r.changed.length }) : t('perms_ok'));
        route();
      }),
    }, '🔒 ' + t('fix_perms'));

    const fileInput = h('input', { type: 'file' });
    const dirSelect = h('select', null, dirs.map((d) => h('option', { value: d.dir }, d.dir)));
    const dirCustom = h('input', { type: 'text', class: 'mono', placeholder: t('new_dir') });
    const nameInput = h('input', { type: 'text', class: 'mono', placeholder: 'AuthKey_XXXX.p8' });
    const overwrite = h('input', { type: 'checkbox' });
    fileInput.addEventListener('change', () => {
      if (fileInput.files[0]) nameInput.value = fileInput.files[0].name;
    });
    const uploadBtn = h('button', { class: 'primary', type: 'submit' }, t('upload'));
    const form = h('form', {
      class: 'card stack',
      onsubmit: (e) => {
        e.preventDefault();
        const file = fileInput.files[0];
        if (!file) { fileInput.focus(); return; }
        busy(uploadBtn, async () => {
          const q = new URLSearchParams({
            dir: dirCustom.value.trim() || dirSelect.value,
            name: nameInput.value.trim() || file.name,
          });
          if (overwrite.checked) q.set('overwrite', 'true');
          const r = await api('POST', '/keys/upload?' + q, await file.arrayBuffer(), { raw: true });
          toast(t('uploaded', { path: r.path }));
          route();
        });
      },
    },
    h('h2', null, t('upload')),
    h('div', { class: 'form-grid' },
      h('label', { class: 'field' }, h('span', null, t('file')), fileInput),
      h('label', { class: 'field' }, h('span', null, t('name')), nameInput),
      h('label', { class: 'field' }, h('span', null, t('folder')), dirSelect),
      h('label', { class: 'field' }, h('span', null, ' '), dirCustom)),
    h('label', { class: 'check' }, overwrite, t('overwrite')),
    h('div', { class: 'row' }, uploadBtn));

    const lists = dirs.map((d) => h('div', { class: 'card' },
      h('h2', null, h('code', null, '~/.shipper/' + d.dir)),
      d.files.length ? h('table', null,
        h('thead', null, h('tr', null, h('th', null, t('name')), h('th', null, t('size')),
          h('th', null, t('mode')), h('th', null, t('modified')))),
        h('tbody', null, d.files.map((f) => h('tr', null,
          h('td', null, h('code', null, f.name)),
          h('td', null, fmtSize(f.size)),
          h('td', null, f.mode || '', ' ', f.private ? null : h('span', { class: 'badge warn' }, t('not_private'))),
          h('td', { class: 'muted' }, fmtTime(f.modified))))))
        : h('p', { class: 'muted' }, t('empty_dir'))));
    $main().replaceChildren(pageHead(t('keys_title'), t('keys_body'), [fixBtn]), form, lists);
  }

  // ─── Doctor ────────────────────────────────────────────────────────────────
  async function viewDoctor() {
    const [d, info] = await Promise.all([GET('/doctor'), GET('/info')]);
    const rows = d.checks.map((c) => h('tr', null,
      h('td', null, h('code', null, c.name), h('div', { class: 'small muted' }, c.purpose)),
      h('td', null, c.needed_for),
      h('td', null, c.found
        ? [h('span', { class: 'badge ok' }, '✓'), ' ', h('span', { class: 'small' }, c.version || c.path || '')]
        : h('span', { class: 'badge ' + (c.unsupported_os ? '' : c.needed_for === 'optional' ? 'warn' : 'error') },
          c.unsupported_os ? t('not_on_os') : t('missing')))));
    const kv = (k, v) => h('tr', null, h('th', null, k), h('td', null, v || h('span', { class: 'muted' }, '—')));
    $main().replaceChildren(
      pageHead(t('doctor_title'), t('doctor_body'), [h('button', { onclick: () => route() }, t('reload'))]),
      h('div', { class: 'card' }, h('table', null, h('tbody', null,
        kv('shipper', 'v' + d.shipper_version + ' · ' + d.os + '/' + d.arch),
        kv(t('server'), [info.service ? t('service_mode') : t('foreground_mode'), ' · ', h('code', null, info.base_url)]),
        kv(t('shipper_home'), h('code', null, d.shipper_home)),
        kv('JAVA_HOME', d.java_home ? h('code', null, d.java_home + (d.java_major ? ' (JDK ' + d.java_major + ')' : '')) : null),
        kv('ANDROID_HOME', d.android_home ? h('code', null, d.android_home) : null)))),
      h('div', { class: 'card' }, h('table', null,
        h('thead', null, h('tr', null, h('th', null, t('tool')), h('th', null, t('needed_for')), h('th', null, t('found')))),
        h('tbody', null, rows))));
  }

  // ─── Boot ──────────────────────────────────────────────────────────────────
  function boot() {
    const langSel = document.getElementById('lang');
    langSel.value = lang;
    document.documentElement.lang = lang;
    langSel.addEventListener('change', () => {
      lang = langSel.value;
      localStorage.setItem('shipper.lang', lang);
      document.documentElement.lang = lang;
      route();
    });

    // `shipper web` opens /#token=…; move it into storage and out of the URL.
    const m = location.hash.match(/token=([0-9a-fA-F]+)/);
    if (m) {
      token = m[1];
      localStorage.setItem('shipper.token', token);
      history.replaceState(null, '', location.pathname + '#/');
    }
    window.addEventListener('hashchange', route);
    if (!token) { showLogin(false); return; }
    loadInfo();
    route();
  }

  boot();
})();
