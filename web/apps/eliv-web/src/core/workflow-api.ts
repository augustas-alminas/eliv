import { defaultBaseUrl, requestJson, requestVoid } from './api-transport';
import type {
  ApiBackendKind,
  ApiBackendRecord,
  CreatePresetInput,
  ModelPricing,
  ProjectWorkflowRecord,
  SecretMetadata,
  UploadedAttachment,
  ValidateGraphResponse,
  WorkflowApprovalRecord,
  WorkflowApprovalStatus,
  WorkflowCatalogSnapshot,
  WorkflowGraph,
  WorkflowPresetRecord,
  WorkflowRunDetail,
  WorkflowRunRecord,
  WorkflowStatusSummary,
  WorkflowTemplateRecord,
  WorkflowTriggerKind,
} from './workflow-types';

export interface CreateApiBackendInput {
  readonly name: string;
  readonly kind: ApiBackendKind;
  readonly base_url?: string | null;
  readonly secret_ref?: string | null;
  readonly default_model?: string | null;
  readonly models?: readonly string[];
  readonly max_concurrent?: number;
  readonly daily_spend_cap_cents?: number | null;
  readonly pricing?: Readonly<Record<string, ModelPricing>>;
  readonly provider_config?: Readonly<Record<string, unknown>>;
}

export interface UpdateApiBackendInput {
  readonly name?: string;
  readonly kind?: ApiBackendKind;
  readonly base_url?: string | null;
  readonly secret_ref?: string | null;
  readonly default_model?: string | null;
  readonly models?: readonly string[];
  readonly max_concurrent?: number;
  readonly daily_spend_cap_cents?: number | null;
  readonly provider_config?: Readonly<Record<string, unknown>>;
}

export interface CreateTemplateInput {
  readonly name: string;
  readonly slug?: string;
  readonly description?: string;
  readonly graph: WorkflowGraph;
}

export interface UpdateTemplateInput {
  readonly name?: string;
  readonly description?: string;
  readonly graph?: WorkflowGraph;
}

export interface CreateBindingInput {
  readonly project_id?: string | null;
  readonly template_id: string;
  readonly name: string;
  readonly enabled?: boolean;
  readonly pinned_action?: boolean;
  readonly agent_callable?: boolean;
  readonly params?: Readonly<Record<string, unknown>>;
  readonly autonomy?: Readonly<Record<string, unknown>>;
}

export interface UpdateBindingInput {
  readonly project_id?: string | null;
  readonly name?: string;
  readonly enabled?: boolean;
  readonly pinned_action?: boolean;
  readonly agent_callable?: boolean;
  readonly params?: Readonly<Record<string, unknown>>;
  readonly autonomy?: Readonly<Record<string, unknown>>;
}

export interface StartWorkflowRunInput {
  readonly template_id?: string;
  readonly binding_id?: string;
  readonly project_id?: string | null;
  readonly trigger_kind?: WorkflowTriggerKind;
  readonly trigger_summary?: string;
  readonly trigger_payload?: Readonly<Record<string, unknown>>;
  readonly attachments?: readonly string[];
  readonly dry_run?: boolean;
  readonly simulations?: Readonly<Record<string, unknown>>;
  readonly wait?: boolean;
}

export class WorkflowApi {
  readonly baseUrl: string;

  constructor(baseUrl: string = defaultBaseUrl()) {
    this.baseUrl = baseUrl.replace(/\/+$/u, '');
  }

  getStatus(): Promise<WorkflowStatusSummary> {
    return requestJson(this.baseUrl, '/api/workflows/status');
  }

  getCatalog(): Promise<WorkflowCatalogSnapshot> {
    return requestJson(this.baseUrl, '/api/workflows/catalog');
  }

  validateGraph(graph: WorkflowGraph): Promise<ValidateGraphResponse> {
    return requestJson(this.baseUrl, '/api/workflows/validate', {
      method: 'POST',
      body: JSON.stringify({ graph }),
    });
  }

  listSecrets(): Promise<readonly SecretMetadata[]> {
    return requestJson(this.baseUrl, '/api/secrets', { uiToken: true });
  }

  putSecret(name: string, value: string): Promise<SecretMetadata> {
    return requestJson(this.baseUrl, `/api/secrets/${encodeURIComponent(name)}`, {
      method: 'PUT',
      body: JSON.stringify({ value }),
      uiToken: true,
    });
  }

  deleteSecret(name: string): Promise<void> {
    return requestVoid(this.baseUrl, `/api/secrets/${encodeURIComponent(name)}`, {
      method: 'DELETE',
      uiToken: true,
    });
  }

  listApiBackends(): Promise<readonly ApiBackendRecord[]> {
    return requestJson(this.baseUrl, '/api/api-backends');
  }

  createApiBackend(input: CreateApiBackendInput): Promise<ApiBackendRecord> {
    return requestJson(this.baseUrl, '/api/api-backends', {
      method: 'POST',
      body: JSON.stringify(input),
      uiToken: true,
    });
  }

  updateApiBackend(id: string, patch: UpdateApiBackendInput): Promise<ApiBackendRecord> {
    return requestJson(this.baseUrl, `/api/api-backends/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
      uiToken: true,
    });
  }

  deleteApiBackend(id: string): Promise<void> {
    return requestVoid(this.baseUrl, `/api/api-backends/${encodeURIComponent(id)}`, {
      method: 'DELETE',
      uiToken: true,
    });
  }

  listTemplates(): Promise<readonly WorkflowTemplateRecord[]> {
    return requestJson(this.baseUrl, '/api/workflows/templates');
  }

  createTemplate(input: CreateTemplateInput): Promise<WorkflowTemplateRecord> {
    return requestJson(this.baseUrl, '/api/workflows/templates', {
      method: 'POST',
      body: JSON.stringify(input),
      uiToken: true,
    });
  }

  updateTemplate(id: string, patch: UpdateTemplateInput): Promise<WorkflowTemplateRecord> {
    return requestJson(this.baseUrl, `/api/workflows/templates/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
      uiToken: true,
    });
  }

  deleteTemplate(id: string): Promise<void> {
    return requestVoid(this.baseUrl, `/api/workflows/templates/${encodeURIComponent(id)}`, {
      method: 'DELETE',
      uiToken: true,
    });
  }

  listPresets(): Promise<readonly WorkflowPresetRecord[]> {
    return requestJson(this.baseUrl, '/api/workflows/presets');
  }

  createPreset(input: CreatePresetInput): Promise<WorkflowPresetRecord> {
    return requestJson(this.baseUrl, '/api/workflows/presets', {
      method: 'POST',
      body: JSON.stringify(input),
      uiToken: true,
    });
  }

  deletePreset(id: string): Promise<void> {
    return requestVoid(this.baseUrl, `/api/workflows/presets/${encodeURIComponent(id)}`, {
      method: 'DELETE',
      uiToken: true,
    });
  }

  listBindings(projectId?: string): Promise<readonly ProjectWorkflowRecord[]> {
    const q = projectId === undefined ? '' : `?project_id=${encodeURIComponent(projectId)}`;
    return requestJson(this.baseUrl, `/api/workflows/bindings${q}`);
  }

  createBinding(input: CreateBindingInput): Promise<ProjectWorkflowRecord> {
    return requestJson(this.baseUrl, '/api/workflows/bindings', {
      method: 'POST',
      body: JSON.stringify(input),
      uiToken: true,
    });
  }

  updateBinding(id: string, patch: UpdateBindingInput): Promise<ProjectWorkflowRecord> {
    return requestJson(this.baseUrl, `/api/workflows/bindings/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
      uiToken: true,
    });
  }

  deleteBinding(id: string): Promise<void> {
    return requestVoid(this.baseUrl, `/api/workflows/bindings/${encodeURIComponent(id)}`, {
      method: 'DELETE',
      uiToken: true,
    });
  }

  listRuns(limit = 50): Promise<readonly WorkflowRunRecord[]> {
    return requestJson(this.baseUrl, `/api/workflows/runs?limit=${String(limit)}`);
  }

  getRunDetail(id: string): Promise<WorkflowRunDetail> {
    return requestJson(this.baseUrl, `/api/workflows/runs/${encodeURIComponent(id)}`);
  }

  startRun(input: StartWorkflowRunInput): Promise<WorkflowRunRecord> {
    return requestJson(this.baseUrl, '/api/workflows/runs', {
      method: 'POST',
      body: JSON.stringify(input),
      uiToken: true,
    });
  }

  retryRun(id: string): Promise<WorkflowRunRecord> {
    return requestJson(this.baseUrl, `/api/workflows/runs/${encodeURIComponent(id)}/retry`, {
      method: 'POST',
      body: JSON.stringify({ wait: false }),
      uiToken: true,
    });
  }

  cancelRun(id: string): Promise<WorkflowRunRecord> {
    return requestJson(this.baseUrl, `/api/workflows/runs/${encodeURIComponent(id)}/cancel`, {
      method: 'POST',
      uiToken: true,
    });
  }

  listApprovals(status?: WorkflowApprovalStatus): Promise<readonly WorkflowApprovalRecord[]> {
    const q = status === undefined ? '' : `?status=${encodeURIComponent(status)}`;
    return requestJson(this.baseUrl, `/api/workflows/approvals${q}`);
  }

  decideApproval(
    id: string,
    status: 'approved' | 'rejected',
    editedPayload?: Readonly<Record<string, unknown>> | null,
  ): Promise<WorkflowApprovalRecord> {
    return requestJson(this.baseUrl, `/api/workflows/approvals/${encodeURIComponent(id)}/decide`, {
      method: 'POST',
      body: JSON.stringify({ status, edited_payload: editedPayload ?? null, wait: false }),
      uiToken: true,
    });
  }

  uploadAttachment(filename: string, contentBase64: string, mimeType?: string): Promise<UploadedAttachment> {
    return requestJson(this.baseUrl, '/api/workflows/attachments', {
      method: 'POST',
      body: JSON.stringify({ filename, content_base64: contentBase64, mime_type: mimeType ?? null }),
      uiToken: true,
    });
  }
}
