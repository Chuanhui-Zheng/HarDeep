/* HarDeep website behaviour — original, no third-party libraries. */
(function () {
  'use strict';

  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

  // Header border + mobile navigation
  const header = $('.site-header');
  const onScroll = () => { if (header) header.classList.toggle('scrolled', window.scrollY > 8); };
  window.addEventListener('scroll', onScroll, { passive: true });
  onScroll();
  const navToggle = $('#navToggle');
  const navLinks = $('#navLinks');
  if (navToggle && navLinks) {
    navToggle.addEventListener('click', () => {
      const open = navLinks.classList.toggle('open');
      navToggle.setAttribute('aria-expanded', String(open));
    });
    navLinks.addEventListener('click', (event) => {
      if (event.target.closest('a')) { navLinks.classList.remove('open'); navToggle.setAttribute('aria-expanded', 'false'); }
    });
    document.addEventListener('keydown', (event) => { if (event.key === 'Escape') { navLinks.classList.remove('open'); navToggle.setAttribute('aria-expanded', 'false'); } });
  }

  // Copy buttons
  async function copyText(text) {
    try {
      if (navigator.clipboard && window.isSecureContext) { await navigator.clipboard.writeText(text); return true; }
    } catch (err) { /* fall through to legacy path */ }
    try {
      const area = document.createElement('textarea');
      area.value = text;
      area.setAttribute('readonly', '');
      area.style.position = 'fixed';
      area.style.opacity = '0';
      document.body.appendChild(area);
      area.select();
      const ok = document.execCommand('copy');
      document.body.removeChild(area);
      return ok;
    } catch (err) { return false; }
  }
  document.addEventListener('click', async (event) => {
    const button = event.target.closest('[data-copy]');
    if (!button) return;
    const target = $(button.getAttribute('data-copy'));
    if (!target) return;
    const ok = await copyText(target.textContent.trim());
    const old = button.textContent;
    button.textContent = ok ? 'copied' : 'press ⌘C';
    window.setTimeout(() => { button.textContent = old; }, 1400);
  });
  const copyInstall = $('#copyInstall');
  if (copyInstall) {
    copyInstall.addEventListener('click', async () => {
      const code = $('#installCode');
      if (!code) return;
      const ok = await copyText(code.textContent.trim());
      copyInstall.textContent = ok ? 'copied' : 'select & copy';
      window.setTimeout(() => { copyInstall.textContent = 'copy'; }, 1400);
    });
  }

  // Install tabs (v0.7.3)
  const INSTALL = {
    npm: {
      code: 'npm install -g github:Chuanhui-Zheng/HarDeep',
      note: 'The npm package is a thin installer and launcher: it shows a styled HarDeep installation panel, fetches or builds the native Rust binary for your platform, and links the <code>hardeep</code> and <code>hd</code> commands. HarDeep itself runs as a single Rust binary with no Node.js runtime dependency.',
    },
    cargo: {
      code: 'cargo install --git https://github.com/Chuanhui-Zheng/HarDeep --tag v0.7.3 --locked',
      note: 'Build and install the pure-Rust <code>hardeep</code> binary directly with Cargo. Requires Rust 1.85 or newer; the crate has no JS runtime and no vendored application code.',
    },
    shell: {
      code: 'curl -fsSL https://chuanhui-zheng.github.io/HarDeep/install.sh | sh',
      note: 'A readable POSIX shell installer that downloads the v0.7.3 release binary for your platform, or falls back to <code>cargo install --git</code>. Inspect <code>site/install.sh</code> before piping it.',
    },
    release: {
      code: 'npm install -g ./hardeep-0.7.3.tgz',
      note: 'Download <code>hardeep-0.7.3.tgz</code> from the <a href="https://github.com/Chuanhui-Zheng/HarDeep/releases/tag/v0.7.3" target="_blank" rel="noopener">v0.7.3 release</a> (attached together with <code>SHA256SUMS</code>), then install that local tarball. It includes the Rust source and npm installer.',
    },
  };
  const installTabs = $$('.install-tab');
  const installCode = $('#installCode');
  const installNote = $('#installNote');
  function selectInstall(key, focus = false) {
    const item = INSTALL[key];
    if (!item || !installCode) return;
    installTabs.forEach((tab) => tab.setAttribute('aria-selected', String(tab.dataset.install === key)));
    installCode.textContent = item.code;
    if (installNote) installNote.innerHTML = item.note;
    if (focus) { const active = installTabs.find((tab) => tab.dataset.install === key); if (active) active.focus(); }
  }
  installTabs.forEach((tab, index) => {
    tab.addEventListener('click', () => selectInstall(tab.dataset.install));
    tab.addEventListener('keydown', (event) => {
      if (event.key !== 'ArrowRight' && event.key !== 'ArrowLeft') return;
      event.preventDefault();
      const next = installTabs[(index + (event.key === 'ArrowRight' ? 1 : -1) + installTabs.length) % installTabs.length];
      selectInstall(next.dataset.install, true);
    });
  });
})();
