/* oxlint-disable prefer-readonly-parameter-types -- operates on DOM HTMLElement, CSSStyleDeclaration, AbortSignal */
import DOMPurify from 'dompurify';

type MermaidModule = (typeof import('mermaid'))['default'];

let mermaidLoader: Promise<MermaidModule> | null = null;
let renderSeq = 0;

function loadMermaid(): Promise<MermaidModule> {
  mermaidLoader ??= import('mermaid').then((mod) => mod.default);
  return mermaidLoader;
}

function readVar(styles: CSSStyleDeclaration, name: string, fallback: string): string {
  const val = styles.getPropertyValue(name).trim();
  return val === '' ? fallback : val;
}

function mermaidThemeVariables(): Readonly<Record<string, string>> {
  const styles = globalThis.getComputedStyle(document.documentElement);
  const ground = readVar(styles, '--vl-ground', '#141317');
  const surface = readVar(styles, '--vl-surface', '#1d1c23');
  const ink = readVar(styles, '--vl-ink', '#eceaf4');
  const ink2 = readVar(styles, '--vl-ink-2', '#b8b4c4');
  const line = readVar(styles, '--vl-line-strong', '#43404f');
  const accent = readVar(styles, '--vl-accent-fill', '#c7b5f0');

  return {
    background: ground,
    primaryColor: surface,
    primaryTextColor: ink,
    primaryBorderColor: line,
    secondaryColor: ground,
    secondaryTextColor: ink2,
    secondaryBorderColor: line,
    tertiaryColor: surface,
    lineColor: ink2,
    textColor: ink,
    mainBkg: surface,
    nodeBorder: line,
    clusterBkg: ground,
    clusterBorder: line,
    edgeLabelBackground: surface,
    activeTaskBorderColor: accent,
    fontFamily: readVar(styles, '--vl-font-sans', 'system-ui, sans-serif'),
    fontSize: '13px',
  };
}

function isAborted(signal?: AbortSignal): boolean {
  return signal?.aborted === true;
}

/** Lazily loads Mermaid only when diagrams exist in `container` and renders them with live theme tokens. */
export async function renderMermaidBlocks(container: HTMLElement, signal?: AbortSignal): Promise<void> {
  const nodes = [...container.querySelectorAll<HTMLElement>('[data-mermaid]')];
  if (nodes.length === 0) return;

  const mermaid = await loadMermaid();
  if (isAborted(signal)) return;

  mermaid.initialize({
    startOnLoad: false,
    securityLevel: 'strict',
    theme: 'base',
    themeVariables: mermaidThemeVariables(),
  });

  await Promise.all(
    nodes.map(async (node) => {
      if (isAborted(signal)) return;
      const encoded = node.dataset['mermaid'];
      if (encoded === undefined) return;
      const source = decodeURIComponent(encoded);
      renderSeq += 1;
      const id = `eliv-mmd-${String(renderSeq)}`;
      try {
        const { svg } = await mermaid.render(id, source);
        if (isAborted(signal)) return;
        node.innerHTML = DOMPurify.sanitize(svg, {
          USE_PROFILES: { svg: true, svgFilters: true },
          ADD_TAGS: ['foreignObject'],
        });
        node.dataset['rendered'] = 'true';
      } catch (err) {
        const msg = err instanceof Error ? err.message : 'Diagram syntax error';
        node.dataset['error'] = msg;
      }
    }),
  );
}
