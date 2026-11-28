/* oxlint-disable prefer-readonly-parameter-types -- live rune controller for PreviewPane state */
import { copyText, type Toaster } from 'veil-ui';
import {
  centerImageViewport,
  clampImagePan,
  effectiveImageScale,
  FIT_VIEWPORT,
  isImageCentered,
  panImageBy,
  stepImageZoom,
  toggleDoubleClickZoom,
  wheelImageZoomFactor,
  zoomImageAround,
  type ImageViewport,
  type Point2D,
  type PreviewFileResponse,
  type Size2D,
  type WorkbenchStore,
} from '$core';

export class PreviewControl {
  file = $state.raw<PreviewFileResponse | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  showSource = $state(false);
  codeWrap = $state(false);
  viewport = $state.raw<ImageViewport>(FIT_VIEWPORT);
  stageSize = $state.raw<Size2D>({ w: 0, h: 0 });
  imageDims = $state.raw<Size2D | null>(null);
  reloadedAt = $state(0);
  iframeKey = $state(0);

  #loadSeq = 0;
  #lastPath: string | null = null;

  readonly displayScale = $derived(effectiveImageScale(this.viewport, this.stageSize, this.imageDims));
  readonly isFit = $derived(this.viewport.mode === 'fit');
  readonly isActual = $derived(this.viewport.mode === 'custom' && Math.abs(this.displayScale - 1) < 0.015);
  readonly isCentered = $derived(isImageCentered(this.viewport));

  async load(
    store: WorkbenchStore,
    path: string,
    sessionId: string | undefined,
    isReload: boolean,
    baseFile?: string | null,
  ): Promise<void> {
    const seq = ++this.#loadSeq;
    const pathChanged = this.#lastPath !== path;
    this.#lastPath = path;

    if (pathChanged) {
      this.loading = true;
      this.showSource = false;
      this.viewport = FIT_VIEWPORT;
      this.imageDims = null;
    }
    this.error = null;

    try {
      const loaded = await store.api.getPreviewFile(path, sessionId, baseFile);
      if (seq !== this.#loadSeq) return;
      this.file = loaded;
      if (isReload) {
        this.reloadedAt = Date.now();
        this.iframeKey += 1;
      }
    } catch (err) {
      if (seq !== this.#loadSeq) return;
      this.error = err instanceof Error ? err.message : 'Failed to load file preview';
      if (pathChanged) this.file = null;
    } finally {
      if (seq === this.#loadSeq) this.loading = false;
    }
  }

  clear(): void {
    this.#loadSeq += 1;
    this.#lastPath = null;
    this.file = null;
    this.loading = false;
    this.error = null;
    this.showSource = false;
    this.viewport = FIT_VIEWPORT;
    this.imageDims = null;
  }

  toggleSource(): void {
    this.showSource = !this.showSource;
  }

  toggleCodeWrap(): void {
    this.codeWrap = !this.codeWrap;
  }

  setImageDims(dims: Size2D | null): void {
    this.imageDims = dims;
    if (this.viewport.mode === 'custom') {
      const clamped = clampImagePan(this.viewport.tx, this.viewport.ty, this.viewport.scale, this.stageSize, dims);
      this.viewport = { ...this.viewport, ...clamped };
    }
  }

  setStageSize(size: Size2D): void {
    if (size.w === this.stageSize.w && size.h === this.stageSize.h) return;
    this.stageSize = size;
    if (this.viewport.mode === 'custom') {
      const clamped = clampImagePan(this.viewport.tx, this.viewport.ty, this.viewport.scale, size, this.imageDims);
      this.viewport = { ...this.viewport, ...clamped };
    }
  }

  reloadIframe(): void {
    this.iframeKey += 1;
  }

  zoomIn(): void {
    const next = stepImageZoom(this.displayScale, 1);
    this.viewport = zoomImageAround(this.viewport, this.stageSize, this.imageDims, next);
  }

  zoomOut(): void {
    const next = stepImageZoom(this.displayScale, -1);
    this.viewport = zoomImageAround(this.viewport, this.stageSize, this.imageDims, next);
  }

  zoomFit(): void {
    this.viewport = FIT_VIEWPORT;
  }

  zoomActual(): void {
    this.viewport = zoomImageAround(this.viewport, this.stageSize, this.imageDims, 1);
  }

  centerImage(): void {
    this.viewport = centerImageViewport(this.viewport, this.stageSize, this.imageDims);
  }

  zoomByWheel(deltaY: number, deltaMode: number, ctrlKey: boolean, pointerOffset: Point2D): void {
    const factor = wheelImageZoomFactor(deltaY, deltaMode, ctrlKey);
    const next = this.displayScale * factor;
    this.viewport = zoomImageAround(this.viewport, this.stageSize, this.imageDims, next, pointerOffset);
  }

  panBy(dx: number, dy: number): void {
    this.viewport = panImageBy(this.viewport, this.stageSize, this.imageDims, dx, dy);
  }

  doubleClickAt(pointerOffset: Point2D): void {
    this.viewport = toggleDoubleClickZoom(this.viewport, this.stageSize, this.imageDims, pointerOffset);
  }

  async openInEditor(store: WorkbenchStore, toaster: Toaster, line: number | null): Promise<void> {
    const current = this.file;
    if (current === null) return;
    try {
      await store.api.openInEditor({
        path: current.path,
        line,
        ...(store.selectedSessionId === null ? {} : { session_id: store.selectedSessionId }),
      });
      toaster.show(`Opened ${current.name} in editor`);
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to launch editor');
    }
  }

  async revealInExplorer(store: WorkbenchStore, toaster: Toaster): Promise<void> {
    const current = this.file;
    if (current === null) return;
    try {
      await store.api.revealInExplorer({
        path: current.path,
        ...(store.selectedSessionId === null ? {} : { session_id: store.selectedSessionId }),
      });
    } catch (err) {
      toaster.show(err instanceof Error ? err.message : 'Failed to reveal in Explorer');
    }
  }

  async copyPath(toaster: Toaster): Promise<void> {
    const current = this.file;
    if (current === null) return;
    try {
      await copyText(current.path);
      toaster.show('Copied file path');
    } catch {
      toaster.show('Could not copy path');
    }
  }
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${String(bytes)} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}
