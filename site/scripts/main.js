(() => {
  const root = document.documentElement;
  const dropdown = document.querySelector('[data-theme-dropdown]');
  const trigger = document.getElementById('theme-trigger');
  const menu = document.getElementById('theme-menu');
  const themeItems = menu ? Array.from(menu.querySelectorAll('[data-theme-choice]')) : [];
  const triggerIcons = trigger ? Array.from(trigger.querySelectorAll('[data-theme-icon]')) : [];

  const THEME_LABEL = { auto: 'Auto', light: 'Light', dark: 'Dark' };

  function applyTheme(choice) {
    const normalized = choice === 'light' || choice === 'dark' ? choice : 'auto';
    if (normalized === 'auto') {
      delete root.dataset.theme;
    } else {
      root.dataset.theme = normalized;
    }
    if (trigger) {
      trigger.setAttribute('aria-label', `Theme: ${THEME_LABEL[normalized]}`);
    }
    for (const icon of triggerIcons) {
      icon.toggleAttribute('hidden', icon.dataset.themeIcon !== normalized);
    }
    for (const item of themeItems) {
      item.setAttribute('aria-checked', String(item.dataset.themeChoice === normalized));
    }
  }

  function setMenuOpen(open, returnFocus = false) {
    if (!trigger || !menu) return;
    menu.hidden = !open;
    trigger.setAttribute('aria-expanded', String(open));
    if (!open && returnFocus) trigger.focus();
  }

  const initialParam = new URLSearchParams(window.location.search).get('theme');
  applyTheme(initialParam === 'light' || initialParam === 'dark' ? initialParam : 'auto');

  if (trigger && menu) {
    trigger.addEventListener('click', (event) => {
      event.stopPropagation();
      const willOpen = menu.hidden;
      setMenuOpen(willOpen);
      if (willOpen) {
        const active = themeItems.find((item) => item.getAttribute('aria-checked') === 'true') || themeItems[0];
        if (active) active.focus();
      }
    });

    for (const item of themeItems) {
      item.addEventListener('click', () => {
        applyTheme(item.dataset.themeChoice || 'auto');
        setMenuOpen(false, true);
      });
    }

    menu.addEventListener('keydown', (event) => {
      const idx = themeItems.indexOf(document.activeElement);
      if (event.key === 'Escape') {
        event.preventDefault();
        setMenuOpen(false, true);
      } else if (event.key === 'ArrowDown') {
        event.preventDefault();
        const next = themeItems[(idx + 1) % themeItems.length];
        if (next) next.focus();
      } else if (event.key === 'ArrowUp') {
        event.preventDefault();
        const prev = themeItems[(idx - 1 + themeItems.length) % themeItems.length];
        if (prev) prev.focus();
      } else if (event.key === 'Tab') {
        setMenuOpen(false);
      }
    });

    document.addEventListener('click', (event) => {
      if (!menu.hidden && dropdown && !dropdown.contains(event.target)) {
        setMenuOpen(false);
      }
    });
  }

  // Copy CLI snippets
  for (const btn of document.querySelectorAll('[data-copy]')) {
    btn.addEventListener('click', async () => {
      const targetId = btn.dataset.copy;
      const source = targetId ? document.getElementById(targetId) : null;
      if (!source || !navigator.clipboard) return;
      const text = (source.dataset.copyText || source.textContent || '').trim();
      try {
        await navigator.clipboard.writeText(text);
        const prev = btn.textContent;
        btn.textContent = 'Copied';
        window.setTimeout(() => {
          btn.textContent = prev;
        }, 1600);
      } catch {
        // Ignore clipboard denial on non-secure contexts
      }
    });
  }
})();
