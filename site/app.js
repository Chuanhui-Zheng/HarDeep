/* HarDeep website behaviour — original, no third-party libraries. */
(function () {
  'use strict';

  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));
  const reduceMotion = window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;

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

  // Reveal on scroll (docs/changelog pages and any marked elements)
  const revealEls = $$('[data-reveal]');
  if (reduceMotion || !('IntersectionObserver' in window)) {
    revealEls.forEach((el) => el.classList.add('is-in'));
  } else {
    const io = new IntersectionObserver((entries) => {
      entries.forEach((entry) => {
        if (entry.isIntersecting) { entry.target.classList.add('is-in'); io.unobserve(entry.target); }
      });
    }, { threshold: 0.12, rootMargin: '0px 0px -40px 0px' });
    revealEls.forEach((el) => io.observe(el));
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

  // Install tabs
  const INSTALL = {
    npm: {
      code: 'npm install -g github:Chuanhui-Zheng/HarDeep',
      note: 'The npm package is a thin installer and launcher: it shows a styled HarDeep installation panel, fetches or builds the native Rust binary for your platform, and links the <code>hardeep</code> and <code>hd</code> commands. HarDeep itself runs as a single Rust binary with no Node.js runtime dependency.',
    },
    shell: {
      code: 'curl -fsSL https://chuanhui-zheng.github.io/HarDeep/install.sh | sh',
      note: 'A readable POSIX shell installer that downloads the v0.7.6 release binary for your platform, or falls back to <code>cargo install --git</code>. Inspect <code>site/install.sh</code> before piping it.',
    },
    cargo: {
      code: 'cargo install --git https://github.com/Chuanhui-Zheng/HarDeep --tag v0.7.6 --locked',
      note: 'Build and install the pure-Rust <code>hardeep</code> binary directly with Cargo. Requires a Rust toolchain; the crate has no JS runtime and no vendored application code.',
    },
    release: {
      code: 'npm install -g ./hardeep-0.7.6.tgz',
      note: 'Download <code>hardeep-0.7.6.tgz</code> from the <a href="https://github.com/Chuanhui-Zheng/HarDeep/releases/tag/v0.7.6" target="_blank" rel="noopener">v0.7.6 release</a> (attached together with <code>SHA256SUMS</code>), then install that local tarball. It includes the Rust source and npm installer.',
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

  // Slide deck: one section per viewport, fixed header, wheel/touch/keyboard paging.
  const slides = $$('.deck > .slide');
  if (slides.length) {
    document.documentElement.classList.add('deck-mode');
    const rail = $('#deckRail');
    const dots = [];
    const clampIndex = (index) => Math.max(0, Math.min(slides.length - 1, index));
    let activeIndex = 0;
    let navLockedUntil = 0;
    let wheelAccum = 0;
    let wheelLastAt = 0;
    let wheelGesture = false;
    let wheelTimer = null;

    function setActive(index) {
      activeIndex = index;
      dots.forEach((dot, i) => {
        dot.classList.toggle('active', i === index);
        if (i === index) dot.setAttribute('aria-current', 'true'); else dot.removeAttribute('aria-current');
      });
    }

    function goTo(index, options = {}) {
      const next = clampIndex(index);
      const target = slides[next];
      if (!target) return;
      const top = target.getBoundingClientRect().top + window.scrollY;
      const behavior = options.instant || reduceMotion ? 'auto' : 'smooth';
      setActive(next);
      window.scrollTo({ top, behavior });
      if (history.replaceState) history.replaceState(null, '', `#${target.id}`);
      if (!options.noLock) navLockedUntil = performance.now() + 480;
    }

    if (rail) {
      slides.forEach((slide, index) => {
        const button = document.createElement('button');
        button.type = 'button';
        button.className = 'deck-dot';
        button.setAttribute('aria-label', `Go to ${slide.dataset.slide || slide.id}`);
        button.title = slide.dataset.slide || slide.id;
        button.addEventListener('click', () => goTo(index));
        rail.appendChild(button);
        dots.push(button);
      });
    }

    if ('IntersectionObserver' in window) {
      const slideObserver = new IntersectionObserver((entries) => {
        let best = null;
        entries.forEach((entry) => { if (entry.isIntersecting && (!best || entry.intersectionRatio > best.intersectionRatio)) best = entry; });
        if (best) setActive(slides.indexOf(best.target));
      }, { rootMargin: '-45% 0px -45% 0px', threshold: [0, 0.25, 0.5, 0.75, 1] });
      slides.forEach((slide) => slideObserver.observe(slide));
    }

    const hashIndex = slides.findIndex((slide) => `#${slide.id}` === window.location.hash);
    if (hashIndex >= 0) goTo(hashIndex, { instant: true, noLock: true });
    else setActive(0);

    document.addEventListener('keydown', (event) => {
      if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
      const tag = (event.target && event.target.tagName) || '';
      if (['INPUT', 'TEXTAREA', 'SELECT'].includes(tag)) return;
      if (event.key === 'ArrowDown' || event.key === 'PageDown' || (event.key === ' ' && !event.shiftKey)) {
        if (event.key === ' ' && tag === 'BUTTON') return;
        event.preventDefault();
        goTo(activeIndex + 1);
      } else if (event.key === 'ArrowUp' || event.key === 'PageUp' || (event.key === ' ' && event.shiftKey)) {
        event.preventDefault();
        goTo(activeIndex - 1);
      } else if (event.key === 'Home') { event.preventDefault(); goTo(0); }
      else if (event.key === 'End') { event.preventDefault(); goTo(slides.length - 1); }
    });

    // Wheel / trackpad paging: one slide per gesture, with momentum guard so a
    // single swipe cannot skip through the whole deck.
    const deckActive = () => document.documentElement.classList.contains('deck-mode') && window.matchMedia('(min-width: 1101px)').matches;
    window.addEventListener('wheel', (event) => {
      if (!deckActive() || event.ctrlKey || event.metaKey) return;
      if (event.deltaY === 0 || Math.abs(event.deltaY) < Math.abs(event.deltaX)) return;
      const direction = event.deltaY > 0 ? 1 : -1;
      const atEdge = (direction > 0 && activeIndex >= slides.length - 1) || (direction < 0 && activeIndex <= 0);
      if (atEdge && !wheelGesture) return;
      event.preventDefault();
      const now = performance.now();
      if (wheelGesture) {
        clearTimeout(wheelTimer);
        wheelTimer = window.setTimeout(() => { wheelGesture = false; wheelAccum = 0; }, 220);
        return;
      }
      if (now < navLockedUntil) return;
      if (now - wheelLastAt > 140) wheelAccum = 0;
      wheelLastAt = now;
      const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? window.innerHeight : 1;
      wheelAccum += event.deltaY * unit;
      if (Math.abs(wheelAccum) >= 24) {
        wheelAccum = 0;
        wheelGesture = true;
        clearTimeout(wheelTimer);
        wheelTimer = window.setTimeout(() => { wheelGesture = false; wheelAccum = 0; }, 220);
        goTo(activeIndex + direction);
      }
    }, { passive: false });
  }
})();
