import { useCallback, useEffect, useState } from 'react';
import {
  Check,
  CheckCircle2,
  Code2,
  Copy,
  Cpu,
  Download,
  FileCode2,
  Flame,
  Play,
  Settings2,
  Sparkles,
  Terminal,
  Upload,
  XCircle,
} from 'lucide-react';
import {
  CheckResult,
  HealthResponse,
  LanguageOption,
  LlmProvider,
  ProviderInfo,
  TranspileMode,
  TranspileResponse,
  checkRustCode,
  fetchHealth,
  fetchLanguages,
  fetchProviders,
  transpileCode,
} from './api';
import { SAMPLES } from './samples';

type RightTab = 'rust' | 'ir' | 'diagnostics';

const FALLBACK_LANGUAGES: LanguageOption[] = [
  { id: 'python', label: 'Python', extension: '.py', deterministic: true },
  { id: 'javascript', label: 'JavaScript', extension: '.js', deterministic: true },
  { id: 'typescript', label: 'TypeScript', extension: '.ts', deterministic: true },
  { id: 'c', label: 'C', extension: '.c', deterministic: true },
  { id: 'go', label: 'Go', extension: '.go', deterministic: true },
  { id: 'java', label: 'Java', extension: '.java', deterministic: true },
  { id: 'ruby', label: 'Ruby (LLM)', extension: '.rb', deterministic: false },
];

export default function App() {
  const [health, setHealth] = useState<HealthResponse | null>(null);
  const [languages, setLanguages] = useState<LanguageOption[]>(FALLBACK_LANGUAGES);
  const [providers, setProviders] = useState<ProviderInfo[]>([]);

  const [language, setLanguage] = useState<string>('python');
  const [mode, setMode] = useState<TranspileMode>('deterministic');
  const [source, setSource] = useState<string>(SAMPLES.python);
  const [rustCode, setRustCode] = useState<string>('');
  const [result, setResult] = useState<TranspileResponse | null>(null);
  const [checkResult, setCheckResult] = useState<CheckResult | null>(null);

  const [rightTab, setRightTab] = useState<RightTab>('rust');
  const [loading, setLoading] = useState(false);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [showSettings, setShowSettings] = useState(false);

  // LLM Settings (kept in memory only)
  const [provider, setProvider] = useState<LlmProvider>('ollama');
  const [model, setModel] = useState<string>('');
  const [apiKey, setApiKey] = useState<string>('');
  const [baseUrl, setBaseUrl] = useState<string>('http://127.0.0.1:11434');

  const selectedLang = languages.find((l) => l.id === language) ?? languages[0];

  useEffect(() => {
    fetchHealth().then(setHealth).catch(() => setHealth(null));
    fetchLanguages().then(setLanguages).catch(() => {});
    fetchProviders().then(setProviders).catch(() => {});
  }, []);

  const handleTranspile = useCallback(
    async (autoCheck = true) => {
      setLoading(true);
      setError(null);
      try {
        const effectiveMode: TranspileMode =
          !selectedLang.deterministic && mode === 'deterministic' ? 'llm' : mode;
        const res = await transpileCode({
          source,
          language,
          mode: effectiveMode,
          provider: effectiveMode === 'deterministic' ? undefined : provider,
          model: model.trim() || undefined,
          api_key: apiKey.trim() || undefined,
          base_url: provider === 'ollama' ? baseUrl.trim() || undefined : undefined,
          auto_check: autoCheck,
        });
        setResult(res);
        setRustCode(res.rust_code);
        setCheckResult(res.check);
      } catch (err) {
        setError(err instanceof Error ? err.message : 'Transpilation failed');
      } finally {
        setLoading(false);
      }
    },
    [source, language, mode, provider, model, apiKey, baseUrl, selectedLang.deterministic]
  );

  // Run initial deterministic transpile on mount once API is reachable
  useEffect(() => {
    if (health?.status === 'ok' && !result && !loading) {
      handleTranspile(true);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [health]);

  // Ctrl+Enter shortcut
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
        e.preventDefault();
        handleTranspile(true);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [handleTranspile]);

  const handleLanguageChange = (nextLang: string) => {
    setLanguage(nextLang);
    if (SAMPLES[nextLang]) {
      setSource(SAMPLES[nextLang]);
    }
    const langMeta = languages.find((l) => l.id === nextLang);
    if (langMeta && !langMeta.deterministic && mode === 'deterministic') {
      setMode('llm');
    }
  };

  const handleRunCheck = async () => {
    if (!rustCode.trim()) return;
    setChecking(true);
    setError(null);
    try {
      const res = await checkRustCode(rustCode);
      setCheckResult(res);
      if (!res.success) {
        setRightTab('diagnostics');
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Compiler check failed');
    } finally {
      setChecking(false);
    }
  };

  const handleCopy = async () => {
    if (!rustCode) return;
    await navigator.clipboard.writeText(rustCode);
    setCopied(true);
    setTimeout(() => setCopied(false), 1800);
  };

  const handleDownload = () => {
    if (!rustCode) return;
    const blob = new Blob([rustCode], { type: 'text/plain;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = 'main.rs';
    a.click();
    URL.revokeObjectURL(url);
  };

  const handleFileUpload = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const ext = '.' + (file.name.split('.').pop()?.toLowerCase() ?? '');
    const matched = languages.find((l) => l.extension === ext);
    if (matched) setLanguage(matched.id);
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === 'string') {
        setSource(reader.result);
      }
    };
    reader.readAsText(file);
  };

  const lineCount = (text: string) => Math.max(1, text.split('\n').length);

  return (
    <div className="min-h-screen flex flex-col bg-[#0B0D10] text-[#E6E9EF]">
      {/* Top Bar */}
      <header className="h-14 border-b border-[#1E232B] bg-[#0F1216]/90 backdrop-blur px-4 lg:px-6 flex items-center justify-between gap-4 sticky top-0 z-20">
        <div className="flex items-center gap-3">
          <div className="w-8 h-8 rounded-lg bg-[#EA580C]/15 border border-[#EA580C]/40 flex items-center justify-center text-[#F97316]">
            <Flame className="w-4 h-4" />
          </div>
          <div className="flex items-baseline gap-2.5">
            <h1 className="text-sm font-semibold tracking-tight text-white">Oxidize</h1>
            <span className="hidden sm:inline text-xs text-[#7D8590]">
              Polyglot AST + LLM → Rust
            </span>
          </div>
          {health?.rustc_available ? (
            <span className="hidden md:inline-flex items-center gap-1.5 text-[11px] font-mono px-2 py-0.5 rounded-full bg-emerald-500/10 text-emerald-400 border border-emerald-500/20">
              <span className="w-1.5 h-1.5 rounded-full bg-emerald-400" />
              {health.rustc_version?.split(' ').slice(0, 2).join(' ')}
            </span>
          ) : (
            <span className="hidden md:inline-flex items-center gap-1.5 text-[11px] font-mono px-2 py-0.5 rounded-full bg-amber-500/10 text-amber-400 border border-amber-500/20">
              API offline
            </span>
          )}
        </div>

        {/* Mode Switcher */}
        <div className="flex items-center gap-2">
          <div className="hidden sm:flex items-center bg-[#14181F] border border-[#232933] rounded-lg p-0.5 text-xs">
            {(
              [
                { id: 'deterministic', label: 'AST Offline', icon: Cpu },
                { id: 'hybrid', label: 'Hybrid', icon: Sparkles },
                { id: 'llm', label: 'LLM Any', icon: Code2 },
              ] as const
            ).map(({ id, label, icon: Icon }) => (
              <button
                key={id}
                onClick={() => setMode(id)}
                className={`flex items-center gap-1.5 px-2.5 py-1 rounded-md font-medium transition-colors cursor-pointer ${
                  mode === id
                    ? 'bg-[#EA580C] text-white shadow-sm'
                    : 'text-[#9BA3B0] hover:text-white'
                }`}
              >
                <Icon className="w-3.5 h-3.5" />
                {label}
              </button>
            ))}
          </div>

          <button
            onClick={() => setShowSettings((s) => !s)}
            className={`p-2 rounded-lg border text-xs flex items-center gap-1.5 transition-colors cursor-pointer ${
              showSettings
                ? 'bg-[#1B2028] border-[#EA580C]/50 text-white'
                : 'bg-[#14181F] border-[#232933] text-[#9BA3B0] hover:text-white'
            }`}
            title="LLM Provider Settings"
          >
            <Settings2 className="w-4 h-4" />
            <span className="hidden lg:inline">Provider</span>
          </button>

          <button
            onClick={() => handleTranspile(true)}
            disabled={loading}
            className="px-3.5 py-1.5 rounded-lg bg-[#EA580C] hover:bg-[#DC4F06] active:scale-[0.98] disabled:opacity-50 text-white text-xs font-semibold flex items-center gap-1.5 transition cursor-pointer"
          >
            <Play className="w-3.5 h-3.5 fill-current" />
            {loading ? 'Transpiling...' : 'Transpile'}
          </button>
        </div>
      </header>

      {/* Collapsible LLM Provider Bar */}
      {showSettings && (
        <div className="border-b border-[#1E232B] bg-[#11151B] px-4 lg:px-6 py-3">
          <div className="max-w-7xl mx-auto grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3 text-xs">
            <label className="flex flex-col gap-1">
              <span className="text-[#8B949E] font-medium">LLM Provider (Hybrid / Any-Lang)</span>
              <select
                value={provider}
                onChange={(e) => setProvider(e.target.value as LlmProvider)}
                className="bg-[#0B0D10] border border-[#262C36] rounded-md px-2.5 py-1.5 text-white focus:outline-none focus:border-[#EA580C]"
              >
                <option value="ollama">Ollama (Local Offline)</option>
                <option value="gemini">Google Gemini</option>
                <option value="openai">OpenAI</option>
                <option value="anthropic">Anthropic Claude</option>
              </select>
            </label>

            <label className="flex flex-col gap-1">
              <span className="text-[#8B949E] font-medium">Model Override</span>
              <input
                type="text"
                value={model}
                onChange={(e) => setModel(e.target.value)}
                placeholder={
                  providers.find((p) => p.id === provider)?.default_model ?? 'default model'
                }
                className="bg-[#0B0D10] border border-[#262C36] rounded-md px-2.5 py-1.5 text-white placeholder-[#545D68] focus:outline-none focus:border-[#EA580C]"
              />
            </label>

            {provider === 'ollama' ? (
              <label className="flex flex-col gap-1 lg:col-span-2">
                <span className="text-[#8B949E] font-medium">Ollama Base URL</span>
                <input
                  type="text"
                  value={baseUrl}
                  onChange={(e) => setBaseUrl(e.target.value)}
                  placeholder="http://127.0.0.1:11434"
                  className="bg-[#0B0D10] border border-[#262C36] rounded-md px-2.5 py-1.5 text-white placeholder-[#545D68] focus:outline-none focus:border-[#EA580C]"
                />
              </label>
            ) : (
              <label className="flex flex-col gap-1 lg:col-span-2">
                <span className="text-[#8B949E] font-medium">
                  API Key (session-only, or set{' '}
                  <code className="text-[#F97316]">
                    {providers.find((p) => p.id === provider)?.env_var ?? 'ENV_VAR'}
                  </code>
                  )
                </span>
                <input
                  type="password"
                  value={apiKey}
                  onChange={(e) => setApiKey(e.target.value)}
                  placeholder={
                    providers.find((p) => p.id === provider)?.env_configured
                      ? 'Configured via environment variable'
                      : 'Paste key for this session...'
                  }
                  className="bg-[#0B0D10] border border-[#262C36] rounded-md px-2.5 py-1.5 text-white placeholder-[#545D68] focus:outline-none focus:border-[#EA580C]"
                />
              </label>
            )}
          </div>
        </div>
      )}

      {/* Error Banner */}
      {error && (
        <div className="bg-red-500/10 border-b border-red-500/30 px-4 lg:px-6 py-2 text-xs text-red-300 flex items-center justify-between">
          <span>{error}</span>
          <button
            onClick={() => setError(null)}
            className="text-red-300/80 hover:text-white underline cursor-pointer"
          >
            Dismiss
          </button>
        </div>
      )}

      {/* Main Split Workbench */}
      <main className="flex-1 grid grid-cols-1 lg:grid-cols-2 divide-y lg:divide-y-0 lg:divide-x divide-[#1E232B] min-h-0">
        {/* Left Pane: Source Editor */}
        <section className="flex flex-col min-h-[420px]">
          <div className="h-11 px-4 border-b border-[#1E232B] bg-[#0F1216] flex items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <FileCode2 className="w-4 h-4 text-[#7D8590]" />
              <select
                value={language}
                onChange={(e) => handleLanguageChange(e.target.value)}
                aria-label="Source language"
                className="bg-[#161B22] border border-[#262C36] rounded-md px-2.5 py-1 text-xs font-medium text-white focus:outline-none focus:border-[#EA580C] cursor-pointer"
              >
                {languages.map((l) => (
                  <option key={l.id} value={l.id}>
                    {l.label} ({l.extension})
                  </option>
                ))}
              </select>
              {selectedLang.deterministic ? (
                <span className="text-[10px] uppercase tracking-wider font-semibold px-1.5 py-0.5 rounded bg-emerald-500/10 text-emerald-400 border border-emerald-500/20">
                  AST
                </span>
              ) : (
                <span className="text-[10px] uppercase tracking-wider font-semibold px-1.5 py-0.5 rounded bg-violet-500/10 text-violet-300 border border-violet-500/20">
                  LLM
                </span>
              )}
            </div>

            <div className="flex items-center gap-2">
              <label className="text-xs text-[#8B949E] hover:text-white flex items-center gap-1 cursor-pointer px-2 py-1 rounded hover:bg-[#161B22]">
                <Upload className="w-3.5 h-3.5" />
                <span>Load file</span>
                <input type="file" onChange={handleFileUpload} className="hidden" />
              </label>
              <span className="text-[11px] font-mono text-[#545D68]">Ctrl+Enter</span>
            </div>
          </div>

          <div className="flex-1 flex bg-[#0B0D10] overflow-hidden">
            <div className="w-11 py-4 pr-2.5 text-right select-none font-mono text-xs leading-6 text-[#444C56] bg-[#0D1014] border-r border-[#181C22]">
              {Array.from({ length: lineCount(source) }, (_, i) => (
                <div key={i}>{i + 1}</div>
              ))}
            </div>
            <textarea
              value={source}
              onChange={(e) => setSource(e.target.value)}
              spellCheck={false}
              aria-label="Source code editor"
              className="code-editor flex-1 w-full bg-transparent p-4 text-[13px] leading-6 text-[#E6E9EF] resize-none focus:outline-none"
              placeholder="Paste source code in Python, JS, TS, C, Go, Java, or any other language..."
            />
          </div>
        </section>

        {/* Right Pane: Rust Output / IR / Diagnostics */}
        <section className="flex flex-col min-h-[420px]">
          <div className="h-11 px-4 border-b border-[#1E232B] bg-[#0F1216] flex items-center justify-between gap-2">
            <div className="flex items-center gap-1 text-xs">
              {(
                [
                  { id: 'rust', label: 'main.rs' },
                  { id: 'ir', label: 'IR Tree' },
                  { id: 'diagnostics', label: 'Compiler' },
                ] as const
              ).map((tab) => (
                <button
                  key={tab.id}
                  onClick={() => setRightTab(tab.id)}
                  className={`px-2.5 py-1 rounded-md font-medium transition-colors cursor-pointer ${
                    rightTab === tab.id
                      ? 'bg-[#1A2029] text-white border border-[#2A323F]'
                      : 'text-[#8B949E] hover:text-white'
                  }`}
                >
                  {tab.label}
                </button>
              ))}
            </div>

            <div className="flex items-center gap-1.5">
              <button
                onClick={handleRunCheck}
                disabled={checking || !rustCode.trim()}
                className="px-2.5 py-1 rounded-md bg-[#161B22] hover:bg-[#1E2530] border border-[#2A323F] text-xs font-medium text-[#E6E9EF] flex items-center gap-1.5 disabled:opacity-40 cursor-pointer"
              >
                <Terminal className="w-3.5 h-3.5 text-[#F97316]" />
                {checking ? 'Checking...' : 'Check rustc'}
              </button>
              <button
                onClick={handleCopy}
                disabled={!rustCode}
                className="p-1.5 rounded-md text-[#8B949E] hover:text-white hover:bg-[#161B22] disabled:opacity-40 cursor-pointer"
                title="Copy Rust code"
              >
                {copied ? <Check className="w-3.5 h-3.5 text-emerald-400" /> : <Copy className="w-3.5 h-3.5" />}
              </button>
              <button
                onClick={handleDownload}
                disabled={!rustCode}
                className="p-1.5 rounded-md text-[#8B949E] hover:text-white hover:bg-[#161B22] disabled:opacity-40 cursor-pointer"
                title="Download main.rs"
              >
                <Download className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>

          {/* Right Pane Content */}
          <div className="flex-1 flex flex-col bg-[#0B0D10] overflow-hidden">
            {rightTab === 'rust' && (
              <div className="flex-1 flex overflow-auto">
                <div className="w-11 py-4 pr-2.5 text-right select-none font-mono text-xs leading-6 text-[#444C56] bg-[#0D1014] border-r border-[#181C22]">
                  {Array.from({ length: lineCount(rustCode) }, (_, i) => (
                    <div key={i}>{i + 1}</div>
                  ))}
                </div>
                <textarea
                  value={rustCode}
                  onChange={(e) => setRustCode(e.target.value)}
                  spellCheck={false}
                  aria-label="Generated Rust output"
                  className="code-editor flex-1 w-full bg-transparent p-4 text-[13px] leading-6 text-[#F4EFEA] resize-none focus:outline-none"
                  placeholder="// Transpiled Rust output will appear here..."
                />
              </div>
            )}

            {rightTab === 'ir' && (
              <pre className="flex-1 p-4 text-xs leading-5 text-[#C9D1D9] overflow-auto">
                {result?.ir
                  ? JSON.stringify(result.ir, null, 2)
                  : '// IR tree is available in Deterministic and Hybrid AST modes.'}
              </pre>
            )}

            {rightTab === 'diagnostics' && (
              <div className="flex-1 p-4 overflow-auto space-y-4 text-xs">
                {checkResult ? (
                  <div className="space-y-3">
                    <div
                      className={`p-3 rounded-lg border flex items-center justify-between ${
                        checkResult.success
                          ? 'bg-emerald-500/10 border-emerald-500/30 text-emerald-300'
                          : 'bg-red-500/10 border-red-500/30 text-red-300'
                      }`}
                    >
                      <div className="flex items-center gap-2 font-medium">
                        {checkResult.success ? (
                          <CheckCircle2 className="w-4 h-4" />
                        ) : (
                          <XCircle className="w-4 h-4" />
                        )}
                        <span>
                          {checkResult.success
                            ? 'rustc check passed with 0 errors'
                            : `rustc reported ${checkResult.diagnostics.length} diagnostic(s)`}
                        </span>
                      </div>
                      <span className="font-mono text-[11px] opacity-80">
                        {checkResult.elapsed_ms} ms
                      </span>
                    </div>

                    {checkResult.diagnostics.map((d, idx) => (
                      <div
                        key={idx}
                        className="p-3 rounded-lg bg-[#11151B] border border-[#222832] space-y-1.5"
                      >
                        <div className="flex items-center gap-2 font-mono">
                          <span
                            className={`uppercase text-[10px] font-bold px-1.5 py-0.5 rounded ${
                              d.level === 'error'
                                ? 'bg-red-500/20 text-red-300'
                                : 'bg-amber-500/20 text-amber-300'
                            }`}
                          >
                            {d.level}
                          </span>
                          {d.code && <span className="text-[#7D8590]">{d.code}</span>}
                          {d.line && (
                            <span className="text-[#7D8590]">
                              line {d.line}
                              {d.column ? `:${d.column}` : ''}
                            </span>
                          )}
                        </div>
                        <p className="text-[#E6E9EF]">{d.message}</p>
                        {d.rendered && (
                          <pre className="mt-2 p-2.5 rounded bg-[#0B0D10] text-[11px] text-[#9BA3B0] overflow-x-auto">
                            {d.rendered}
                          </pre>
                        )}
                      </div>
                    ))}
                  </div>
                ) : (
                  <p className="text-[#7D8590]">Click “Check rustc” to run live compiler checks.</p>
                )}

                {result && result.diagnostics.length > 0 && (
                  <div className="space-y-2 pt-2 border-t border-[#1E232B]">
                    <h3 className="text-[11px] uppercase tracking-wider text-[#7D8590] font-semibold">
                      Lowering Notes
                    </h3>
                    {result.diagnostics.map((d, idx) => (
                      <div
                        key={idx}
                        className="p-2.5 rounded bg-[#11151B] border border-[#222832] text-[#C9D1D9]"
                      >
                        <span className="text-amber-400 font-mono mr-2">[{d.level}]</span>
                        {d.message}
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}
          </div>
        </section>
      </main>

      {/* Bottom Status Bar */}
      <footer className="h-9 border-t border-[#1E232B] bg-[#0F1216] px-4 lg:px-6 flex items-center justify-between text-[11px] text-[#7D8590] font-mono">
        <div className="flex items-center gap-4">
          <span>Engine: {result?.engine_used ?? 'ready'}</span>
          {result && <span>Transpile: {result.elapsed_ms} ms</span>}
        </div>
        <div className="flex items-center gap-3">
          {checkResult && (
            <span
              className={`flex items-center gap-1.5 ${
                checkResult.success ? 'text-emerald-400' : 'text-red-400'
              }`}
            >
              {checkResult.success ? (
                <CheckCircle2 className="w-3.5 h-3.5" />
              ) : (
                <XCircle className="w-3.5 h-3.5" />
              )}
              {checkResult.success ? 'rustc OK' : 'rustc errors'} ({checkResult.elapsed_ms} ms)
            </span>
          )}
        </div>
      </footer>
    </div>
  );
}
