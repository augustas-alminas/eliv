(() => {
  const root = document.documentElement;
  const themeButtons = document.querySelectorAll('[data-theme-choice]');

  function applyTheme(choice) {
    if (choice === 'light' || choice === 'dark') {
      root.dataset.theme = choice;
    } else {
      delete root.dataset.theme;
      choice = 'auto';
    }
    for (const btn of themeButtons) {
      btn.setAttribute('aria-pressed', String(btn.dataset.themeChoice === choice));
    }
  }

  const initialParam = new URLSearchParams(window.location.search).get('theme');
  applyTheme(initialParam === 'light' || initialParam === 'dark' ? initialParam : 'auto');

  for (const btn of themeButtons) {
    btn.addEventListener('click', () => {
      applyTheme(btn.dataset.themeChoice || 'auto');
    });
  }

  // Interactive workbench preview controls
  const wb = document.getElementById('workbench-preview');
  if (wb) {
    for (const btn of wb.querySelectorAll('[data-pane]')) {
      btn.addEventListener('click', () => {
        const pane = btn.dataset.pane;
        if (!pane) return;
        const attr = `data-${pane}-closed`;
        const closed = wb.hasAttribute(attr);
        if (closed) {
          wb.removeAttribute(attr);
          btn.setAttribute('aria-pressed', 'true');
        } else {
          wb.setAttribute(attr, '');
          btn.setAttribute('aria-pressed', 'false');
        }
      });
    }

    const modeButtons = wb.querySelectorAll('[data-mode]');
    const terminalView = document.getElementById('wb-terminal-view');
    const transcriptView = document.getElementById('wb-transcript-view');
    for (const btn of modeButtons) {
      btn.addEventListener('click', () => {
        const mode = btn.dataset.mode;
        if (!mode || !terminalView || !transcriptView) return;
        const showTranscript = mode === 'transcript';
        terminalView.hidden = showTranscript;
        transcriptView.hidden = !showTranscript;
        for (const other of modeButtons) {
          other.setAttribute('aria-pressed', String(other.dataset.mode === mode));
        }
      });
    }

    const panelTabs = wb.querySelectorAll('[data-panel-tab]');
    const panelViews = wb.querySelectorAll('[data-panel-view]');
    for (const tab of panelTabs) {
      tab.addEventListener('click', () => {
        const target = tab.dataset.panelTab;
        if (!target) return;
        for (const other of panelTabs) {
          other.setAttribute('aria-selected', String(other.dataset.panelTab === target));
        }
        for (const view of panelViews) {
          view.hidden = view.dataset.panelView !== target;
        }
      });
    }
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
