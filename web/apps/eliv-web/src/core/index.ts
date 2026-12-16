export {
  ApiClient,
  type CreateCompanionTerminalInput,
  type CreateProfileInput,
  type CreateProjectInput,
  type CreateSessionInput,
  type ImportableSessionsQuery,
  type ImportBatchInput,
  type ImportBatchItemInput,
  type ImportSessionInput,
  type OpenInEditorInput,
  type OpenPreviewInput,
  type ProjectPatchInput,
  type RevealInExplorerInput,
  type RunProjectActionInput,
  type UpdateProfileInput,
  type UpdateSessionInput,
} from './api';
export {
  canPanImage,
  centerImageViewport,
  clampImagePan,
  clampImageZoom,
  computeFitScale,
  effectiveImageScale,
  FIT_VIEWPORT,
  formatZoomPercent,
  IMAGE_PIXELATED_THRESHOLD,
  isImageCentered,
  MAX_IMAGE_ZOOM,
  MIN_IMAGE_ZOOM,
  panImageBy,
  stepImageZoom,
  toggleDoubleClickZoom,
  wheelImageZoomFactor,
  zoomImageAround,
  type ImageViewport,
  type Point2D,
  type Size2D,
} from './image-viewport';
export {
  DEFAULT_COLLAPSED_SECTIONS,
  normalizeCollapsedSections,
  parseCollapsedSections,
  serializeCollapsedSections,
  setCollapsedSection,
  toggleCollapsedSection,
  type SidebarSectionId,
} from './sidebar-sections';
export { CompanionActionsStore, type ActionToastSink, type OpenSideTerminalOptions } from './companion-actions.svelte';
export {
  canRestoreDiscardedDraft,
  defaultProfileFor,
  discardDraftMessage,
  draftInputOf,
  draftLabel,
  draftTitle,
  EMPTY_WORKING,
  filterDrafts,
  initialWorking,
  LAUNCH_PROMPT_MAX_CHARS,
  pickDraftHeading,
  profileForProjectSwitch,
  removeDraft,
  UNTITLED_DRAFT,
  upsertDraft,
  withAttachment,
  withoutAttachment,
  workingOfDraft,
  type DraftHostData,
  type DraftWorking,
} from './draft-helpers';
export { DraftsStore, type AttachHold, type DraftHost } from './drafts.svelte';
export {
  ATTACHMENT_MAX_BYTES,
  attachmentExtension,
  attachmentProblem,
  attachmentsLabel,
  attachmentUsage,
  baseName,
  DRAFT_ATTACHMENTS_MAX_BYTES,
  DRAFT_ATTACHMENTS_MAX_COUNT,
  formatBytes,
  isImageAttachment,
  loadOf,
  pastedFileName,
  type AttachmentLoad,
} from './draft-attachments';
export { AttachmentsApi, isUploadAborted, type UploadHandle } from './attachments-api';
export {
  applyDesktopUpdate,
  checkDesktopUpdate,
  closeWindow,
  downloadDesktopUpdate,
  focusWindow,
  invokeDesktop,
  isDesktopHost,
  isWindowMaximized,
  minimizeWindow,
  parseDesktopUpdateProgress,
  requestNotificationPermission,
  sendDesktopNotification,
  startWindowDrag,
  toggleMaximizeWindow,
  type DesktopUpdateCheck,
  type DesktopUpdateDownload,
  type DesktopUpdateProgress,
} from './desktop';
export {
  attachDesktopFileDrop,
  attachDropLabel,
  attachTerminalFileDrop,
  DESKTOP_FILE_DROP_EVENT,
  dropIndicatorLabel,
  formatDroppedPath,
  formatDroppedPaths,
  installBrowserFileDropGuard,
  isElementDropTarget,
  parseDesktopFileDropEvent,
  pointInRect,
  toClientPoint,
  type DesktopFileDropEvent,
  type DropPoint,
  type DropRect,
  type DropTargetSurface,
  type TerminalFileDropOptions,
} from './file-drop';
export {
  classifyLiveSessions,
  extractReleaseHighlights,
  formatDownloadProgress,
  formatLastChecked,
  formatReleaseDate,
  formatUpdateBytes,
  type LiveSessionBreakdown,
} from './update-helpers';
export {
  desktopUpdates,
  DesktopUpdateStore,
  type DesktopUpdateTransport,
  type UpdatePollingOptions,
  type UpdateStatus,
} from './updates.svelte';
export {
  CacheWarningStore,
  evaluateExpiringSessions,
  formatCacheRemaining,
  resolveCacheWarningRule,
  type ExpiringSession,
  type HarnessCacheRules,
} from './cache-warnings.svelte';
export { folderKey, folderParent, folderSuggestions } from './folders';
export { contextSuggestions, contextError } from './codex-context';
export {
  appendArgsLine,
  appendFolderToken,
  envEntriesOf,
  firstShimUnsafeChar,
  flattenArgGroups,
  formatArgsLine,
  formatArgToken,
  groupArgTokens,
  initialLaunchHarness,
  isReservedEnvKey,
  LAUNCH_HARNESSES,
  launchShimConflict,
  MAX_ENV_VARS,
  MAX_LAUNCH_ARGS,
  moveArgGroup,
  parseArgsLine,
  parseEnvPaste,
  removeArgGroup,
  removeEnvEntry,
  replaceArgGroup,
  sameArgs,
  shimUnsafeChar,
  upsertEnvEntry,
  validateEnvEntry,
  withLaunchArgs,
  type ArgGroup,
  type EnvEntry,
  type EnvValidationOptions,
  type LaunchShimConflict,
} from './launch-args';
export {
  computeWorkbenchWidths,
  startDragWidth,
  type DragStart,
  type WorkbenchWidthsInput,
  type WorkbenchWidthsResult,
} from './layout';
export {
  computeWorkbenchLayout,
  defaultRailWidthForViewport,
  defaultSessionWidthForViewport,
  SOLO_TERMINAL_MAX_WIDTH,
  type PaneMode,
  type SheetPaneId,
  type WorkbenchLayoutInput,
  type WorkbenchLayoutResult,
} from './workbench-layout';
export { POINTER_HELD_ATTR, trackPointerHeld } from './pointer-guard';
export { PALETTE_SETTLED_LIMIT, sessionJumpEntries, type SessionJumpEntry } from './palette';
export { branchAddsInfo, groupByTask, repoDisplayName, type TaskGroup } from './changes';
export { basename } from './transcript-tool-format';
export {
  isPaletteChord,
  isStandaloneDisplayMode,
  resolveTerminalKeyOverride,
  shouldGuardStandaloneShortcut,
  type KeyShortcutLike,
  type TerminalKeyEventLike,
  type TerminalKeyOverride,
} from './shortcuts';
export { SessionActivityStore, type SessionActivityApi } from './session-activity.svelte';
export { nextUnreadOnUpsert, reconcileUnreadIds, UnreadDoneStore } from './unread-done.svelte';
export {
  classifyFileBadge,
  escapeHtmlAttr,
  formatPathBreadcrumb,
  formatTabLabels,
  pathBaseName,
  pathParentDir,
  projectRelativePath,
  splitDisplayPath,
  trailingDir,
  renderMarkdownLink,
  stripYamlFrontmatter,
  wrapMarkdownTable,
  type FileBadge,
  type FileBadgeTone,
} from './markdown-helpers';
export {
  EFFORT_CHOICES,
  effortChoicesFrom,
  modelChoicesForProfile,
  type EffortChoice,
  type ModelCatalog,
  type ModelChoice,
} from './model-catalog';
export {
  closeFileTabPatch,
  diffTabId,
  formatWorkspaceTabLabels,
  openDiffTabPatch,
  openFileTabPatch,
  openTerminalTabPatch,
  patchSessionUi,
  pinPreviewTabPatch,
  pruneDeadTerminalTabsPatch,
  resolveActiveTab,
  resolveOpenFiles,
  resolveOpenTabs,
  sessionUiFromServer,
  sessionUiPatchToServer,
  terminalTabId,
  type OpenDiffTabInput,
  type OpenTerminalTabInput,
  type SessionUiMap,
  type SessionUiPatch,
  type SessionUiState,
} from './session-state';
export { codexImageLinkAt } from './codex-image-link';
export { replyImage } from './reply-images';
export {
  findTerminalLinks,
  parseOsc8Link,
  splitFileAndLine,
  type MatchedTerminalLink,
  type TerminalLinkTarget,
} from './link-parser';
export {
  buildProfileBadges,
  filterByRailState,
  filterSessionsByQuery,
  firstStaleProjectId,
  groupIdleByProject,
  isCompacted,
  moveItem,
  normalizePathKey,
  projectMonogram,
  projectSessionCounts,
  projectsByRecentActivity,
  sessionCountLabel,
  type ProjectSessionCount,
  type RailStateFilter,
  projectTone,
  selectDelegatedSessions,
  selectFlatSessions,
  selectMountedTerminals,
  selectSettledSessions,
  selectWaitingSessions,
  touchRecent,
  upsertProfile,
} from './store-helpers';
export {
  isSearchable,
  SEARCH_KIND_LABEL,
  SEARCH_MAX_SESSIONS,
  SEARCH_MIN_CHARS,
  SearchStore,
  searchSummary,
  type AnchoredTranscript,
  type SearchHit,
  type SearchResponse,
  type SearchSessionResult,
  type TranscriptAnchor,
} from './search.svelte';
export {
  compactionLabel,
  groupTurnBlocks,
  type NoteWorkStep,
  type RenderSegment,
  type ThoughtWorkStep,
  type ToolCategory,
  type ToolDetailKind,
  type ToolDiffLine,
  type ToolInputField,
  type ToolWorkStep,
  type WorkStep,
} from './transcript-groups';
export { SyncOutputBuffer } from './sync-output';
export { SLOT_LINGER_MS, SLOT_REVEAL_TIMEOUT_MS, SlotPresence } from './slot-presence.svelte';
export {
  delegationStatePresentation,
  isDefaultReadySession,
  isRunningSession,
  isStoppedIdleSession,
  prChecksTone,
  primaryPullRequest,
  railQuickActionsFor,
  sessionErrorDetail,
  sessionStatusBadge,
  sessionWorkLabel,
  sessionWorkLine,
  isActiveChild,
  orderChildren,
  sessionStatusPresentation,
  settleActionFor,
  summarizeChildCounts,
  type RailQuickActions,
  type SessionStatusBadgeKind,
  type SessionStatusBadgeModel,
  type StatusPresentation,
} from './status';
export {
  buildSessionLifecycleMenuEntries,
  buildSessionOverflowEntries,
  runSessionCancel,
  runSessionReopen,
  runSessionResume,
  runSessionSettle,
  runSessionStop,
  type SessionActionStore,
  type SessionActionToaster,
  type SessionMenuAction,
} from './session-actions';
export { default as CompactedMark } from './CompactedMark.svelte';
export { default as HarnessMark } from './HarnessMark.svelte';
export { default as PathText } from './PathText.svelte';
export { default as ReleaseNotesView } from './ReleaseNotesView.svelte';
export { default as SessionStatusBadge } from './SessionStatusBadge.svelte';
export { default as UpdateSessionNotice } from './UpdateSessionNotice.svelte';
export {
  isOwnOpenPullRequest,
  prReviewBadge,
  selectSessionsWithOpenPrs,
  watchPrs,
  type PrReviewBadge,
  type SessionWithOpenPrs,
} from './session-prs';
export { provideWorkbench, useWorkbench } from './context';
export { WorkbenchStore } from './store.svelte';
export {
  TERMINAL_FONT_PRESETS,
  TERMINAL_LINE_HEIGHTS,
  terminalFontStack,
  TerminalPrefsStore,
} from './terminal-prefs.svelte';
export {
  applyProfileVersionUpdates,
  deduplicatedUpdatableBinaries,
  findRunningUpdateForProfile,
  formatUpdateDuration,
  profileUpdateStatus,
  harnessDisplayName,
  liveSessionsUsingBinary,
  normalizeBinaryKey,
  profilesSharingBinary,
  upsertProfileUpdate,
  type UpdatableBinaryGroup,
} from './profile-update-helpers';
export { ProfileUpdatesStore, type ProfileListHost, type ProfileUpdatesApiHost } from './profile-updates.svelte';
export { UsageApi } from './usage-api';
export * from './usage-chart-math';
export * from './usage-helpers';
export type * from './usage-types';
export type * from './types';
