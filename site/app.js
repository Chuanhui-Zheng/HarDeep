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

