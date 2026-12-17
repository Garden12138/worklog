import React from "react";
import {
  Check,
  CheckCircle2,
  ChevronDown,
  Cpu,
  LoaderCircle,
  RefreshCw,
  Save,
  Search,
  X
} from "lucide-react";

import { api } from "../api";
import { providerDefaults, providerLabels } from "../constants";
import type { LlmSetting, Provider, ProviderModelOption } from "../types";
import { Select } from "./Select";

export function LlmSettingModal(props: {
  isOpen: boolean;
  onClose: () => void;
  setting: LlmSetting | null;
  onSave: (payload: LlmSetting) => Promise<void>;
  onCheckGateway?: (id?: number) => Promise<string>;
}) {
  if (!props.isOpen) return null;

  const isEditing = Boolean(props.setting?.id);
  const [form, setForm] = React.useState<LlmSetting>(() => {
    if (props.setting) {
      return { ...props.setting, api_key: "", note: props.setting.note ?? "" };
    }
    const defaultProvider: Provider = "xcli";
    return {
      provider: defaultProvider,
      base_url: providerDefaults[defaultProvider].base_url,
      model: providerDefaults[defaultProvider].model,
      api_key: "",
      extra_headers: {},
      timeout_seconds: providerDefaults[defaultProvider].timeout_seconds,
      note: ""
    };
  });

  const [headersText, setHeadersText] = React.useState(() =>
    JSON.stringify(props.setting?.extra_headers ?? {}, null, 2)
  );
  const [headersError, setHeadersError] = React.useState("");
  const [gatewayStatus, setGatewayStatus] = React.useState("");
  const [gatewayChecking, setGatewayChecking] = React.useState(false);
  const [isSaving, setIsSaving] = React.useState(false);
  const [error, setError] = React.useState("");
  const [modelOptions, setModelOptions] = React.useState<ProviderModelOption[]>([]);
  const [modelsLoading, setModelsLoading] = React.useState(false);
  const [modelsError, setModelsError] = React.useState("");
  const [modelDropdownOpen, setModelDropdownOpen] = React.useState(false);
  const [modelSearch, setModelSearch] = React.useState("");
  const [onlyFreeModels, setOnlyFreeModels] = React.useState(false);
  const modelPickerRef = React.useRef<HTMLDivElement>(null);
  const modelRequestSeq = React.useRef(0);

  const parseExtraHeaders = React.useCallback((): Record<string, string> => {
    if (!headersText.trim()) return {};
    try {
      const parsed: unknown = JSON.parse(headersText);
      if (
        parsed &&
        !Array.isArray(parsed) &&
        typeof parsed === "object" &&
        Object.values(parsed).every((v) => typeof v === "string")
      ) {
        return parsed as Record<string, string>;
      }
    } catch {
      // ignore invalid json while typing
    }
    return {};
  }, [headersText]);

  const fetchModels = React.useCallback(
    async (overrides?: {
      provider?: Provider;
      base_url?: string;
      api_key?: string;
      extra_headers?: Record<string, string>;
    }) => {
      const seq = ++modelRequestSeq.current;
      setModelsLoading(true);
      setModelsError("");
      try {
        const list = await api.listProviderModels({
          setting_id: props.setting?.id,
          provider: overrides?.provider ?? form.provider,
          base_url: overrides?.base_url ?? form.base_url,
          api_key: (overrides?.api_key ?? form.api_key ?? "") || undefined,
          extra_headers: overrides?.extra_headers ?? parseExtraHeaders()
        });
        if (seq === modelRequestSeq.current) setModelOptions(list);
      } catch (err) {
        if (seq === modelRequestSeq.current) {
          setModelOptions([]);
          setModelsError(err instanceof Error ? err.message : "获取模型列表失败");
        }
      } finally {
        if (seq === modelRequestSeq.current) setModelsLoading(false);
      }
    },
    [form.api_key, form.base_url, form.provider, parseExtraHeaders, props.setting?.id]
  );

  React.useEffect(() => {
    void fetchModels();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  React.useEffect(() => {
    function onOutside(e: MouseEvent) {
      if (modelPickerRef.current && !modelPickerRef.current.contains(e.target as Node)) {
        setModelDropdownOpen(false);
      }
    }
    document.addEventListener("mousedown", onOutside);
    return () => document.removeEventListener("mousedown", onOutside);
  }, []);

  const filteredModels = React.useMemo(() => {
    const tokens = modelSearch.trim().toLowerCase().split(/\s+/).filter(Boolean);
    return modelOptions.filter((item) => {
      const idLower = item.id.toLowerCase();
      if (onlyFreeModels && !item.is_free && !idLower.includes("free")) return false;
      if (tokens.length === 0) return true;
      return tokens.every((t) => idLower.includes(t) || item.tag.toLowerCase().includes(t));
    });
  }, [modelOptions, modelSearch, onlyFreeModels]);

  function handleProviderChange(nextProvider: Provider) {
    setGatewayStatus("");
    setError("");
    const nextUrl = providerDefaults[nextProvider].base_url;
    setForm((prev) => ({
      ...prev,
      provider: nextProvider,
      base_url: nextUrl,
      model: providerDefaults[nextProvider].model,
      api_key: "",
      extra_headers: {},
      timeout_seconds: providerDefaults[nextProvider].timeout_seconds
    }));
    setHeadersText("{}");
    setHeadersError("");
    setModelSearch("");
    setOnlyFreeModels(false);
    setModelDropdownOpen(true);
    void fetchModels({ provider: nextProvider, base_url: nextUrl, api_key: "", extra_headers: {} });
  }

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    setError("");
    setHeadersError("");
    let extra_headers: Record<string, string> = {};
    try {
      if (headersText.trim()) {
        const parsed: unknown = JSON.parse(headersText);
        if (
          !parsed ||
          Array.isArray(parsed) ||
          typeof parsed !== "object" ||
          Object.values(parsed).some((v) => typeof v !== "string")
        ) {
          throw new Error("扩展请求头必须为键值均为字符串的 JSON 对象");
        }
        extra_headers = parsed as Record<string, string>;
      }
    } catch (err) {
      setHeadersError(err instanceof Error ? err.message : "JSON 格式无效");
      return;
    }

    setIsSaving(true);
    try {
      await props.onSave({ ...form, extra_headers });
      props.onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : "保存配置失败");
    } finally {
      setIsSaving(false);
    }
  }

  async function handleCheckGateway() {
    if (!props.setting?.id || gatewayChecking) return;
    setGatewayChecking(true);
    setGatewayStatus("");
    try {
      const msg = props.onCheckGateway
        ? await props.onCheckGateway(props.setting.id)
        : (await api.testXcliConnection(props.setting.id)).summary;
      setGatewayStatus(msg || "xcli 本机环境检测正常");
    } catch (err) {
      setGatewayStatus(err instanceof Error ? err.message : String(err));
    } finally {
      setGatewayChecking(false);
    }
  }

  const apiKeyPlaceholder = props.setting?.api_key
    ? `已保存 (${props.setting.api_key})，留空则保持不变`
    : form.provider === "xcli"
    ? "xcli 本机交互无需 API Key"
    : "请输入 API Key（将安全加密保存至系统钥匙串）";

  return (
    <div className="modal-backdrop" onClick={props.onClose}>
      <form
        className="modal-dialog wide"
        role="dialog"
        aria-modal="true"
        aria-labelledby="llm-modal-title"
        onClick={(e) => e.stopPropagation()}
        onSubmit={(e) => void handleSubmit(e)}
      >
        <div className="modal-header">
          <div>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <Cpu size={17} style={{ color: "var(--accent)" }} />
              <h2 id="llm-modal-title">{isEditing ? "编辑 AI 模型配置" : "新增 AI 模型配置"}</h2>
            </div>
            <p>
              {isEditing
                ? `修改已保存的 ${providerLabels[form.provider]} 配置`
                : "接入 xcli v2 本机编排或 OpenAI / MiniMax / 阿里云百炼等主流云端接口"}
            </p>
          </div>
          <button type="button" className="btn-icon" aria-label="关闭" onClick={props.onClose}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          {error && <div className="preview-error-box" style={{ margin: 0 }}>{error}</div>}

          <div className="drawer-form-grid">
            <div className="field">
              <span className="field-label">服务商 (Provider)</span>
              <Select
                ariaLabel="服务商"
                value={form.provider}
                onChange={(val) => handleProviderChange(val as Provider)}
                options={[
                  { value: "xcli", label: "xcli v2 本机编排（推荐）" },
                  { value: "openai", label: "OpenAI" },
                  { value: "nvidia", label: "NVIDIA" },
                  { value: "openrouter", label: "OpenRouter" },
                  { value: "minimax", label: "MiniMax（国内）" },
                  { value: "bailian", label: "阿里云百炼（国内）" }
                ]}
              />
            </div>

            <div className="field">
              <span className="field-label">
                {form.provider === "xcli" ? "指定 Agent / 路由（留空自动择优）" : "模型名称 (Model)"}
              </span>
              <div className="ms-wrap" ref={modelPickerRef}>
                <div style={{ display: "flex", gap: 6 }}>
                  <input
                    className="input"
                    value={form.model}
                    placeholder={form.provider === "xcli" ? "留空自动择优" : "如 gpt-4.1-mini"}
                    onFocus={() => setModelDropdownOpen(true)}
                    onChange={(e) => setForm({ ...form, model: e.target.value })}
                  />
                  <button
                    type="button"
                    className="btn-icon bordered"
                    style={{ width: 36, height: 36 }}
                    title="刷新可用模型列表"
                    disabled={modelsLoading}
                    onClick={() => {
                      setModelDropdownOpen(true);
                      void fetchModels();
                    }}
                  >
                    <RefreshCw size={14} className={modelsLoading ? "spin" : undefined} />
                  </button>
                  <button
                    type="button"
                    className="btn-icon bordered"
                    style={{ width: 36, height: 36 }}
                    title="展开或收起模型列表"
                    onClick={() => setModelDropdownOpen((v) => !v)}
                  >
                    <ChevronDown size={14} />
                  </button>
                </div>

                {modelDropdownOpen && (
                  <div className="ms-popover">
                    <div
                      style={{
                        display: "flex",
                        gap: 6,
                        padding: 8,
                        borderBottom: "1px solid var(--border)"
                      }}
                    >
                      <div className="search-input-wrap" style={{ flex: 1 }}>
                        <Search size={13} />
                        <input
                          type="text"
                          className="input sm"
                          placeholder="搜索模型..."
                          value={modelSearch}
                          onChange={(e) => setModelSearch(e.target.value)}
                        />
                      </div>
                      <button
                        type="button"
                        className={`filter-pill ${onlyFreeModels ? "active" : ""}`}
                        style={{ height: 30 }}
                        onClick={() => setOnlyFreeModels((v) => !v)}
                      >
                        Free
                      </button>
                    </div>

                    <div className="ms-popover-list">
                      {modelsLoading ? (
                        <div style={{ padding: 14, textAlign: "center", color: "var(--text-muted)", fontSize: 12 }}>
                          <LoaderCircle className="spin" size={14} /> 正在拉取模型目录...
                        </div>
                      ) : modelsError ? (
                        <div style={{ padding: 12, fontSize: 12, color: "var(--danger)" }}>
                          {modelsError}（仍可直接手动输入）
                        </div>
                      ) : filteredModels.length === 0 ? (
                        <div style={{ padding: 12, fontSize: 12, color: "var(--text-muted)" }}>
                          无匹配模型，可直接手动输入
                        </div>
                      ) : (
                        filteredModels.map((item) => {
                          const isSel = form.model.trim() === item.id;
                          return (
                            <button
                              key={item.id}
                              type="button"
                              className="dropdown-item"
                              style={{ justifyContent: "space-between" }}
                              onClick={() => {
                                setForm((prev) => ({ ...prev, model: item.id }));
                                setModelDropdownOpen(false);
                              }}
                            >
                              <span
                                style={{
                                  display: "inline-flex",
                                  alignItems: "center",
                                  gap: 6,
                                  overflow: "hidden",
                                  textOverflow: "ellipsis",
                                  whiteSpace: "nowrap"
                                }}
                              >
                                {isSel && <Check size={13} style={{ color: "var(--accent)" }} />}
                                {item.id}
                              </span>
                              <span style={{ display: "inline-flex", gap: 4 }}>
                                {item.is_free && <span className="badge success">Free</span>}
                                <span className="badge">{item.tag}</span>
                              </span>
                            </button>
                          );
                        })
                      )}
                    </div>
                  </div>
                )}
              </div>
            </div>

            <label className="field full">
              <span className="field-label">
                {form.provider === "xcli" ? "xcli 可执行文件路径" : "接口地址 (Base URL)"}
              </span>
              {form.provider === "xcli" ? (
                <div style={{ display: "flex", gap: 8 }}>
                  <input
                    className="input"
                    value={form.base_url}
                    placeholder="xcli（自动从 PATH / ~/.local/bin 查找）"
                    onChange={(e) => setForm({ ...form, base_url: e.target.value })}
                  />
                  <button
                    type="button"
                    className="btn btn-secondary"
                    onClick={async () => {
                      const path = await api.chooseFile({ title: "选择 xcli 可执行文件" });
                      if (path) setForm((prev) => ({ ...prev, base_url: path }));
                    }}
                  >
                    选择文件
                  </button>
                </div>
              ) : (
                <input
                  className="input"
                  value={form.base_url}
                  placeholder="https://api.openai.com/v1"
                  onChange={(e) => setForm({ ...form, base_url: e.target.value })}
                />
              )}
            </label>

            <label className="field">
              <span className="field-label">请求超时（秒）</span>
              <input
                className="input tabular"
                type="number"
                min={5}
                max={600}
                step={5}
                required
                value={form.timeout_seconds}
                onChange={(e) => setForm({ ...form, timeout_seconds: Number(e.target.value) })}
              />
            </label>

            <label className="field">
              <span className="field-label">场景备注（可选）</span>
              <input
                className="input"
                maxLength={200}
                placeholder="例如：长文月报专用、快速对话"
                value={form.note ?? ""}
                onChange={(e) => setForm({ ...form, note: e.target.value })}
              />
            </label>

            <label className="field full">
              <span className="field-label">API Key</span>
              <input
                className="input"
                type="password"
                placeholder={apiKeyPlaceholder}
                value={form.api_key ?? ""}
                onChange={(e) => setForm({ ...form, api_key: e.target.value })}
              />
            </label>

            <label className="field full">
              <span className="field-label">自定义请求头 (Extra Headers JSON)</span>
              <textarea
                className="textarea"
                style={{ minHeight: 68, fontFamily: "var(--font-mono)", fontSize: 12 }}
                value={headersText}
                onChange={(e) => {
                  setHeadersText(e.target.value);
                  setHeadersError("");
                }}
              />
              {headersError && <span className="field-error">{headersError}</span>}
            </label>

            {form.provider === "xcli" && isEditing && (
              <div className="callout-box full" style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 10 }}>
                  <div>
                    <strong>xcli 本机环境检测</strong>
                    <div className="field-hint">探测已安装的本机 Agent 与路由状态，不发起推理调用。</div>
                  </div>
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    disabled={gatewayChecking}
                    onClick={() => void handleCheckGateway()}
                  >
                    {gatewayChecking ? <LoaderCircle className="spin" size={13} /> : <CheckCircle2 size={13} />}
                    {gatewayChecking ? "检测中..." : "检查环境"}
                  </button>
                </div>
                {gatewayStatus && <div style={{ fontSize: 12.5 }}>{gatewayStatus}</div>}
              </div>
            )}
          </div>
        </div>

        <div className="modal-footer">
          <button type="button" className="btn btn-secondary btn-sm" disabled={isSaving} onClick={props.onClose}>
            取消
          </button>
          <button type="submit" className="btn btn-primary btn-sm" disabled={isSaving}>
            {isSaving ? <LoaderCircle className="spin" size={14} /> : <Save size={14} />}
            {isSaving ? "保存中..." : isEditing ? "保存并应用" : "新增并应用"}
          </button>
        </div>
      </form>
    </div>
  );
}
