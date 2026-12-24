export type TranspileMode = 'deterministic' | 'hybrid' | 'llm';
export type LlmProvider = 'ollama' | 'gemini' | 'openai' | 'anthropic';

export interface LanguageOption {
  id: string;
  label: string;
  extension: string;
  deterministic: boolean;
}

export interface ProviderInfo {
  id: LlmProvider;
  default_model: string;
  env_var: string | null;
  env_configured: boolean;
}

export interface HealthResponse {
  status: string;
  version: string;
  rustc_available: boolean;
  rustc_version: string | null;
}

export interface IrDiagnostic {
  level: 'info' | 'warning' | 'error';
  message: string;
  line: number | null;
  column: number | null;
}

export interface CompilerDiagnostic {
  level: string;
  message: string;
  code: string | null;
  line: number | null;
  column: number | null;
  rendered: string | null;
}

export interface CheckResult {
  success: boolean;
  rustc_available: boolean;
  diagnostics: CompilerDiagnostic[];
  raw_stderr: string;
  elapsed_ms: number;
}

export interface TranspileResponse {
  rust_code: string;
  language: string;
  engine_used: string;
  ir: unknown | null;
  diagnostics: IrDiagnostic[];
  check: CheckResult | null;
  elapsed_ms: number;
}

export interface TranspileRequest {
  source: string;
  language: string;
  mode: TranspileMode;
  provider?: LlmProvider;
  model?: string;
  api_key?: string;
  base_url?: string;
  auto_check?: boolean;
  max_repair_rounds?: number;
}

async function handleJson<T>(res: Response): Promise<T> {
  const data = await res.json();
  if (!res.ok) {
    throw new Error(data?.error || `Request failed (${res.status})`);
  }
  return data as T;
}

export async function fetchHealth(): Promise<HealthResponse> {
  return handleJson(await fetch('/api/health'));
}

export async function fetchLanguages(): Promise<LanguageOption[]> {
  const data = await handleJson<{ languages: LanguageOption[] }>(await fetch('/api/languages'));
  return data.languages;
}

export async function fetchProviders(): Promise<ProviderInfo[]> {
  const data = await handleJson<{ providers: ProviderInfo[] }>(await fetch('/api/providers'));
  return data.providers;
}

export async function transpileCode(req: TranspileRequest): Promise<TranspileResponse> {
  const res = await fetch('/api/transpile', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(req),
  });
  return handleJson(res);
}

export async function checkRustCode(rust_code: string): Promise<CheckResult> {
  const res = await fetch('/api/check', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ rust_code }),
  });
  return handleJson(res);
}
