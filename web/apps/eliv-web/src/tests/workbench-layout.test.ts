import { describe, expect, it } from 'vitest';
import { computeWorkbenchLayout, SOLO_TERMINAL_MAX_WIDTH, type WorkbenchLayoutInput } from '$core';

function layout(overrides: Partial<WorkbenchLayoutInput> & { readonly viewport: number }) {
  return computeWorkbenchLayout({
    railOpen: true,
    railWidth: 268,
    previewOpen: true,
    previewWidth: 520,
    previewWide: false,
    sessionOpen: true,
    ...overrides,
  });
}

describe('computeWorkbenchLayout — priority docking', () => {
  it('docks all four panes at 1440px and 1200px without shrinking terminal below 440px', () => {
    for (const viewport of [1440, 1200]) {
      const res = layout({ viewport, sessionWidth: 280 });
      expect([res.railMode, res.previewMode, res.sessionMode]).toEqual(['dock', 'dock', 'dock']);
      expect(viewport - res.left - res.right - res.session).toBeGreaterThanOrEqual(440);
    }
  });

  it('promotes Session at 1120px and Rail at 960px while Files stays docked with Terminal', () => {
    const at1120 = layout({ viewport: 1120, previewWidth: 480 });
    expect([at1120.previewMode, at1120.railMode, at1120.sessionMode]).toEqual(['dock', 'dock', 'closed']);
    expect(at1120.sessionCanDock).toBe(false);

    const at960 = layout({ viewport: 960, previewWidth: 440, activeSheet: 'rail' });
    expect([at960.previewMode, at960.railMode, at960.left, at960.railSheetWidth]).toEqual(['dock', 'sheet', 0, 268]);
  });

  it('tucks panes at 420px and shows a single full-width/86% edge sheet on demand', () => {
    const tucked = layout({ viewport: 420, activeSheet: null });
    expect([tucked.left, tucked.right, tucked.session]).toEqual([0, 0, 0]);
    expect([tucked.railMode, tucked.previewMode, tucked.sessionMode]).toEqual(['closed', 'closed', 'closed']);

    const withFiles = layout({ viewport: 420, activeSheet: 'preview' });
    expect([withFiles.previewMode, withFiles.previewSheetWidth, withFiles.railMode, withFiles.right]).toEqual([
      'sheet',
      420,
      'closed',
      0,
    ]);
  });
});

describe('computeWorkbenchLayout — super-ultrawide scaling', () => {
  it('scales Files proportionally and grows default Rail/Session on 5120x1440', () => {
    const res = layout({ viewport: 5120 });
    expect([res.left, res.session, res.centerSoloTerminal, res.terminalMaxWidth]).toEqual([340, 340, false, null]);
    expect(res.right).toBeGreaterThan(2000);
  });

  it('centers solo Terminal to a readable measure on 5120x1440 when Files is closed', () => {
    const res = layout({ viewport: 5120, previewOpen: false });
    expect(res.centerSoloTerminal).toBe(true);
    expect(res.terminalMaxWidth).toBe(SOLO_TERMINAL_MAX_WIDTH);
  });

  it('fills the stage instead when the user prefers that, and offers the choice only on a wide solo stage', () => {
    const filled = layout({ viewport: 5120, previewOpen: false, fillSoloTerminal: true });
    expect([filled.soloTerminalIsWide, filled.centerSoloTerminal, filled.terminalMaxWidth]).toEqual([
      true,
      false,
      null,
    ]);
    expect(layout({ viewport: 5120 }).soloTerminalIsWide).toBe(false);
    expect(layout({ viewport: 1920, previewOpen: false }).soloTerminalIsWide).toBe(false);
  });

  it('preserves user previewRatio across viewports and honors previewWide expansion', () => {
    const base = {
      viewport: 2560,
      railWidth: 280,
      railCustomized: true,
      previewRatio: 0.45,
      sessionWidth: 300,
      sessionCustomized: true,
    };
    const normal = layout({ ...base, previewWide: false });
    const wide = layout({ ...base, previewWide: true });
    expect(normal.right).toBe(Math.round((2560 - 280 - 300) * 0.45));
    expect(wide.right).toBeGreaterThan(normal.right + 170);
  });
});
