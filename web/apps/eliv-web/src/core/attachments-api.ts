/* oxlint-disable prefer-readonly-parameter-types -- sends a live Blob through XMLHttpRequest */
import { parseErrorMessage, requestJson, requestVoid } from './api-transport';
import type { AttachPathsResult, DraftAttachment } from './draft-types';

/** An upload on its way: what it resolves to, and how to stop it. */
export interface UploadHandle {
  readonly done: Promise<DraftAttachment>;
  readonly abort: () => void;
}

const ABORTED = 'UploadAborted';

/** Whether an upload failed because it was stopped with `abort()`; callers say nothing about that. */
export function isUploadAborted(err: unknown): boolean {
  return err instanceof Error && err.name === ABORTED;
}

function draftPath(draftId: string): string {
  return `/api/drafts/${encodeURIComponent(draftId)}/attachments`;
}

/** Daemon endpoints for the files attached to a draft. */
export class AttachmentsApi {
  readonly #baseUrl: string;

  constructor(baseUrl: string) {
    this.#baseUrl = baseUrl;
  }

  /**
   * Sends one file's bytes to the draft's folder under `name` (the daemon makes it safe and unique). Uses
   * `XMLHttpRequest`, as `fetch` reports no upload progress; `onProgress` gets the share sent so far, 0 to 1.
   */
  upload(draftId: string, file: Blob, name: string, onProgress: (share: number) => void): UploadHandle {
    const xhr = new XMLHttpRequest();
    const done = new Promise<DraftAttachment>((resolve, reject) => {
      xhr.upload.addEventListener('progress', (event) => {
        if (event.lengthComputable && event.total > 0) onProgress(event.loaded / event.total);
      });
      xhr.addEventListener('load', () => {
        if (xhr.status < 200 || xhr.status >= 300) {
          reject(new Error(parseErrorMessage(xhr.status, xhr.responseText)));
          return;
        }
        /* oxlint-disable-next-line typescript/no-unsafe-type-assertion -- trusted local eliv-server JSON contract */
        resolve(JSON.parse(xhr.responseText) as DraftAttachment);
      });
      xhr.addEventListener('error', () => {
        reject(new Error('The upload failed. Is the daemon still running?'));
      });
      xhr.addEventListener('abort', () => {
        reject(Object.assign(new Error('The upload was cancelled'), { name: ABORTED }));
      });
    });
    xhr.open('POST', `${this.#baseUrl}${draftPath(draftId)}?name=${encodeURIComponent(name)}`);
    if (file.type !== '') xhr.setRequestHeader('content-type', file.type);
    xhr.send(file);
    return {
      done,
      abort: () => {
        xhr.abort();
      },
    };
  }

  /** Copies files from local paths (a desktop drop hands over paths, not contents). */
  attachPaths(draftId: string, paths: readonly string[]): Promise<AttachPathsResult> {
    return requestJson<AttachPathsResult>(this.#baseUrl, `${draftPath(draftId)}/from-paths`, {
      method: 'POST',
      body: JSON.stringify({ paths }),
    });
  }

  remove(draftId: string, attachmentId: string): Promise<void> {
    return requestVoid(this.#baseUrl, `${draftPath(draftId)}/${encodeURIComponent(attachmentId)}`, {
      method: 'DELETE',
    });
  }
}
