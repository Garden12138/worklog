import React from "react";
import {
  Code2,
  Columns2,
  Eye,
  FileUp,
  LoaderCircle,
  Plus,
  Save,
  Sparkles,
  Trash2,
  X
} from "lucide-react";

import { api } from "../api";
import type { ConfirmRequest } from "../components/ConfirmDialog";
import { MarkdownPreview } from "../components/MarkdownPreview";
import { OptimizationDiffDialog } from "../components/OptimizationDiffDialog";
import { Select } from "../components/Select";
import { reportLabels, templateVariables } from "../constants";
import type { ReportType, Template } from "../types";

type TemplateViewMode = "code" | "split" | "preview";

function defaultTemplateDraft(reportType: ReportType = "weekly_report") {
  return {
    name: "自定义模板",
    template_type: reportType,
    content: "# {{ title }}\n\n周期：{{ period_start }} 至 {{ period_end }}\n\n{{ ai_content }}",
    is_default: false
  };
}

export function TemplatesPage(props: {
  templates: Template[];
  onCreate: (payload: Partial<Template>) => Promise<void>;
  onImportExample: (payload: { template_type: ReportType; example_content: string }) => Promise<string>;
  onOptimize: (payload: {
    template_type: ReportType;
    content: string;
    optimization_request: string;
  }) => Promise<string>;
  onSave: (id: number, payload: Partial<Template>) => Promise<void>;
  onDelete: (id: number) => Promise<void>;
  onConfirm: (req: ConfirmRequest) => Promise<boolean>;
  onToast: (tone: "success" | "error" | "info", text: string) => void;
}) {
  const [filterType, setFilterType] = React.useState<ReportType | "all">("all");
  const [selectedId, setSelectedId] = React.useState<number | "new">(() =>
    props.templates[0]?.id ?? "new"
  );
  const selected =
    selectedId === "new" ? null : props.templates.find((t) => t.id === selectedId) ?? null;

  const [form, setForm] = React.useState(() =>
    selected
      ? {
          name: selected.name,
          template_type: selected.template_type,
          content: selected.content,
          is_default: selected.is_default
        }
      : defaultTemplateDraft()
  );

  const [viewMode, setViewMode] = React.useState<TemplateViewMode>("split");
  const [previewMarkdown, setPreviewMarkdown] = React.useState("");
  const [previewError, setPreviewError] = React.useState("");
  const [previewLoading, setPreviewLoading] = React.useState(false);

  const [showImportModal, setShowImportModal] = React.useState(false);
  const [exampleContent, setExampleContent] = React.useState("");
  const [isImporting, setIsImporting] = React.useState(false);

  const [optRequest, setOptRequest] = React.useState("");
  const [isOptimizing, setIsOptimizing] = React.useState(false);
  const [optDiff, setOptDiff] = React.useState<{ original: string; optimized: string } | null>(null);
  const [isSaving, setIsSaving] = React.useState(false);
  const [showAllVars, setShowAllVars] = React.useState(false);

  const editorRef = React.useRef<HTMLTextAreaElement>(null);

  React.useEffect(() => {
    if (selectedId !== "new" && !selected && props.templates.length > 0) {
      setSelectedId(props.templates[0].id);
    }
  }, [selectedId, selected, props.templates]);

  React.useEffect(() => {
    if (selected) {
      setForm({
        name: selected.name,
        template_type: selected.template_type,
        content: selected.content,
        is_default: selected.is_default
      });
      setOptRequest("");
      setOptDiff(null);
    }
  }, [selected?.id, selected?.updated_at]);

  // Live Rust minijinja sample preview (debounced)
  React.useEffect(() => {
    if (viewMode === "code") return;
    if (!form.content.trim()) {
      setPreviewMarkdown("");
      setPreviewError("");
      return;
    }
    if (!("__TAURI_INTERNALS__" in window)) {
      const sample = form.content
        .replace(/\{\{\s*title\s*\}\}/g, "2026-12-14 至 2026-12-20 示例报告")
        .replace(/\{\{\s*period_start\s*\}\}/g, "2026-12-14")
        .replace(/\{\{\s*period_end\s*\}\}/g, "2026-12-20")
        .replace(/\{\{\s*generated_at\s*\}\}/g, "2026-12-17 18:00")
        .replace(/\{\{\s*(ai_content|summary|raw_llm_content)\s*\}\}/g, "## 核心进展\n\n- 示例工作事项与成果摘要（桌面端运行将由 Rust Jinja 引擎完整渲染）")
        .replace(/\{\{\s*work_items\s*\}\}/g, "- 2026-12-15 [核心工作台] 完成数据筛选优化")
        .replace(/\{\{\s*highlights\s*\}\}/g, "- 核心列表查询耗时下降 60%")
        .replace(/\{\{\s*blockers\s*\}\}/g, "- 暂无")
        .replace(/\{\{\s*next_steps\s*\}\}/g, "- 持续推进下阶段迭代");
      setPreviewMarkdown(sample);
      setPreviewError("");
      setPreviewLoading(false);
      return;
    }
    let cancelled = false;
    setPreviewLoading(true);
    const timer = setTimeout(async () => {
      try {
        const res = await api.previewTemplateSample({
          template_type: form.template_type,
          content: form.content
        });
        if (!cancelled) {
          setPreviewMarkdown(res.rendered_markdown);
          setPreviewError("");
        }
      } catch (err) {
        if (!cancelled) {
          setPreviewError(err instanceof Error ? err.message : "模板语法渲染失败");
        }
      } finally {
        if (!cancelled) setPreviewLoading(false);
      }
    }, 280);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [form.content, form.template_type, viewMode]);

  function startNewTemplate(openImport = false) {
    const nextType = filterType === "all" ? "weekly_report" : filterType;
    setSelectedId("new");
    setForm(defaultTemplateDraft(nextType));
    setOptRequest("");
    setOptDiff(null);
    if (openImport) {
      setExampleContent("");
      setShowImportModal(true);
    }
  }

  function insertVariable(snippet: string) {
    const el = editorRef.current;
    if (!el) {
      setForm((curr) => ({ ...curr, content: curr.content + snippet }));
      return;
    }
    const start = el.selectionStart;
    const end = el.selectionEnd;
    const next = form.content.slice(0, start) + snippet + form.content.slice(end);
    setForm((curr) => ({ ...curr, content: next }));
    requestAnimationFrame(() => {
      el.focus();
      const pos = start + snippet.length;
      el.setSelectionRange(pos, pos);
    });
  }

  async function handleImportExample() {
    if (exampleContent.trim().length < 20) {
      props.onToast("error", "请粘贴至少 20 个字符的现有周报/月报/绩效表示例");
      return;
    }
    setIsImporting(true);
    try {
      const content = await props.onImportExample({
        template_type: form.template_type,
        example_content: exampleContent.trim()
      });
      setForm((curr) => ({ ...curr, content }));
      setShowImportModal(false);
      setExampleContent("");
    } finally {
      setIsImporting(false);
    }
  }

  async function handleOptimize() {
    if (!form.content.trim() || optRequest.trim().length < 2) return;
    setIsOptimizing(true);
    try {
      const original = form.content;
      const optimized = await props.onOptimize({
        template_type: form.template_type,
        content: original,
        optimization_request: optRequest.trim()
      });
      setOptDiff({ original, optimized });
    } finally {
      setIsOptimizing(false);
    }
  }

  async function handleSave() {
    if (!form.name.trim() || !form.content.trim()) {
      props.onToast("error", "请填写模板名称和模板正文");
      return;
    }
    setIsSaving(true);
    try {
      if (selected) {
        await props.onSave(selected.id, form);
      } else {
        await props.onCreate(form);
      }
    } finally {
      setIsSaving(false);
    }
  }

  async function handleDelete() {
    if (!selected) return;
    const ok = await props.onConfirm({
      title: "删除模板？",
      description: `确认删除模板「${selected.name}」吗？使用该模板的定时任务将回退到默认模板。`,
      confirmLabel: "确认删除",
      tone: "danger"
    });
    if (ok) {
      await props.onDelete(selected.id);
      setSelectedId("new");
    }
  }

  const visibleTemplates = React.useMemo(
    () =>
      filterType === "all"
        ? props.templates
        : props.templates.filter((t) => t.template_type === filterType),
    [props.templates, filterType]
  );

  return (
    <div className="templates-page">
      {/* Left Templates List */}
      <section className="surface-card reports-sidebar-panel">
        <div className="panel-header">
          <h2>模板库</h2>
          <span className="badge tabular">{props.templates.length} 个</span>
        </div>

        <div className="template-cta-row">
          <button type="button" className="btn btn-primary btn-sm" onClick={() => startNewTemplate(false)}>
            <Plus size={14} />
            新建模板
          </button>
          <button type="button" className="btn btn-secondary btn-sm" onClick={() => startNewTemplate(true)}>
            <FileUp size={14} />
            示例提炼
          </button>
        </div>

        <div className="report-filter-bar">
          <div className="filter-pills">
            {(
              [
                ["all", "全部"],
                ["daily_report", "日报"],
                ["weekly_report", "周报"],
                ["monthly_report", "月报"],
                ["performance_review", "绩效"]
              ] as const
            ).map(([k, label]) => (
              <button
                key={k}
                type="button"
                className={`filter-pill ${filterType === k ? "active" : ""}`}
                onClick={() => setFilterType(k)}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="list-scroll">
          {visibleTemplates.map((item) => (
            <button
              key={item.id}
              type="button"
              className={`report-list-item ${selected?.id === item.id ? "active" : ""}`}
              onClick={() => setSelectedId(item.id)}
            >
              <strong>{item.name}</strong>
              <div className="report-list-meta">
                <span className="badge" style={{ height: 18, padding: "0 6px", fontSize: 10.5 }}>
                  {reportLabels[item.template_type]}
                </span>
                <span>{item.is_default ? "默认模板" : "自定义"}</span>
              </div>
            </button>
          ))}
        </div>
      </section>

      {/* Right Template Studio */}
      <section className="surface-card template-editor-shell">
        <div className="template-meta-bar">
          <input
            className="input sm"
            style={{ width: 210, fontWeight: 600 }}
            value={form.name}
            placeholder="模板名称"
            aria-label="模板名称"
            onChange={(e) => setForm((curr) => ({ ...curr, name: e.target.value }))}
          />
          <Select
            size="sm"
            style={{ width: 126 }}
            ariaLabel="模板类型"
            value={form.template_type}
            onChange={(val) => setForm((curr) => ({ ...curr, template_type: val as ReportType }))}
            options={Object.entries(reportLabels).map(([k, label]) => ({ value: k, label }))}
          />

          <label className="toggle-row" style={{ fontSize: 12.5 }}>
            <input
              type="checkbox"
              checked={form.is_default}
              disabled={Boolean(selected?.is_default)}
              onChange={(e) => setForm((curr) => ({ ...curr, is_default: e.target.checked }))}
            />
            <span>设为默认</span>
          </label>

          <div style={{ marginLeft: "auto", display: "flex", alignItems: "center", gap: 8 }}>
            <div className="segmented" role="group" aria-label="模板视图模式">
              <button
                type="button"
                className={`segmented-btn ${viewMode === "code" ? "active" : ""}`}
                onClick={() => setViewMode("code")}
              >
                <Code2 size={12} />
                模板
              </button>
              <button
                type="button"
                className={`segmented-btn ${viewMode === "split" ? "active" : ""}`}
                onClick={() => setViewMode("split")}
              >
                <Columns2 size={12} />
                对照预览
              </button>
              <button
                type="button"
                className={`segmented-btn ${viewMode === "preview" ? "active" : ""}`}
                onClick={() => setViewMode("preview")}
              >
                <Eye size={12} />
                效果预览
              </button>
            </div>
          </div>
        </div>

        {/* Click-to-Insert Jinja Variable Chips (top 6 inline + expandable more) */}
        <div className="variable-chip-bar" role="toolbar" aria-label="快速插入可用模板变量">
          <span className="variable-chip-label">变量：</span>
          {(showAllVars ? templateVariables : templateVariables.slice(0, 6)).map((v) => (
            <button
              key={v.token}
              type="button"
              className="variable-chip"
              title={`插入 ${v.insert}（${v.label}）`}
              onClick={() => insertVariable(v.insert)}
            >
              <span>{v.label}</span>
              <code>{v.token}</code>
            </button>
          ))}
          {templateVariables.length > 6 && (
            <button
              type="button"
              className="variable-chip"
              style={{ color: "var(--accent-text)", borderColor: "var(--accent-border)" }}
              onClick={() => setShowAllVars((v) => !v)}
            >
              {showAllVars ? "收起" : `+ 更多 (${templateVariables.length - 6})`}
            </button>
          )}
        </div>

        <div className={`editor-workspace ${viewMode === "split" ? "split" : ""}`}>
          {viewMode !== "preview" && (
            <div className="editor-pane">
              <textarea
                ref={editorRef}
                className="markdown-textarea"
                value={form.content}
                disabled={isOptimizing}
                onChange={(e) => setForm((curr) => ({ ...curr, content: e.target.value }))}
                placeholder="使用 Markdown + Jinja 变量（点击上方变量胶囊可快速插入）..."
              />
            </div>
          )}

          {viewMode !== "code" && (
            <div className="editor-pane">
              {previewError ? (
                <div className="preview-error-box">
                  <strong>模板语法校验未通过：</strong>
                  <div style={{ marginTop: 6 }}>{previewError}</div>
                </div>
              ) : previewLoading && !previewMarkdown ? (
                <div className="empty-block">
                  <LoaderCircle className="spin" size={20} />
                  <p>正在以示例数据渲染模板预览...</p>
                </div>
              ) : (
                <MarkdownPreview content={previewMarkdown} />
              )}
            </div>
          )}
        </div>

        {/* Inline AI Template Refinement */}
        <div className="template-optimize-bar">
          <Sparkles size={15} style={{ color: "var(--accent)", flexShrink: 0 }} />
          <input
            className="input sm"
            placeholder="输入 AI 模板优化需求，例如：改成 OKR 风格、补充风险与下周计划表格..."
            value={optRequest}
            disabled={isOptimizing}
            maxLength={1000}
            onChange={(e) => setOptRequest(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && optRequest.trim().length >= 2) {
                e.preventDefault();
                void handleOptimize();
              }
            }}
          />
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            disabled={isOptimizing || isImporting || !form.content.trim() || optRequest.trim().length < 2}
            onClick={() => void handleOptimize()}
          >
            {isOptimizing ? <LoaderCircle className="spin" size={13} /> : <Sparkles size={13} />}
            {isOptimizing ? "优化中..." : "AI 优化模板"}
          </button>
        </div>

        <div className="template-actions-footer">
          <span className="field-hint">
            {selected ? `正在编辑「${selected.name}」` : "正在创建新模板，保存后将加入左侧模板库"}
          </span>
          <div style={{ display: "flex", gap: 8 }}>
            {selected && !selected.is_default && (
              <button type="button" className="btn btn-danger btn-sm" onClick={() => void handleDelete()}>
                <Trash2 size={14} />
                删除
              </button>
            )}
            <button
              type="button"
              className="btn btn-primary btn-sm"
              disabled={isSaving || isOptimizing || isImporting}
              onClick={() => void handleSave()}
            >
              {isSaving ? <LoaderCircle className="spin" size={14} /> : <Save size={14} />}
              {selected ? "保存模板" : "创建模板"}
            </button>
          </div>
        </div>
      </section>

      {/* Import from Existing Example Modal */}
      {showImportModal && (
        <div className="modal-backdrop" onClick={() => !isImporting && setShowImportModal(false)}>
          <div className="modal-dialog wide" onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <div>
                <h2>从现有报告示例提炼模板</h2>
                <p>粘贴一份公司现有周报、月报或绩效考核表，AI 会自动抽象为可复用的 Markdown + Jinja 模板</p>
              </div>
              <button
                type="button"
                className="btn-icon"
                disabled={isImporting}
                aria-label="关闭"
                onClick={() => setShowImportModal(false)}
              >
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <div className="field">
                <span className="field-label">目标模板类型</span>
                <Select
                  ariaLabel="目标模板类型"
                  value={form.template_type}
                  onChange={(val) => setForm((curr) => ({ ...curr, template_type: val as ReportType }))}
                  options={Object.entries(reportLabels).map(([k, label]) => ({ value: k, label }))}
                />
              </div>
              <label className="field">
                <span className="field-label">粘贴完整报告示例</span>
                <textarea
                  className="textarea"
                  style={{ minHeight: 220 }}
                  autoFocus
                  disabled={isImporting}
                  value={exampleContent}
                  onChange={(e) => setExampleContent(e.target.value)}
                  placeholder="粘贴你平时写的周报、月报或绩效表全文..."
                />
              </label>
            </div>
            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                disabled={isImporting}
                onClick={() => setShowImportModal(false)}
              >
                取消
              </button>
              <button
                type="button"
                className="btn btn-primary btn-sm"
                disabled={isImporting || exampleContent.trim().length < 20}
                onClick={() => void handleImportExample()}
              >
                {isImporting ? <LoaderCircle className="spin" size={14} /> : <Sparkles size={14} />}
                {isImporting ? "正在提炼..." : "生成可复用模板"}
              </button>
            </div>
          </div>
        </div>
      )}

      {optDiff && (
        <OptimizationDiffDialog
          comparison={optDiff}
          title="对比模板 AI 优化结果"
          originalLabel="原模板"
          optimizedLabel="AI 优化建议"
          applyNote="应用后仅更新编辑器内容，请确认示例预览无误后点击「保存模板」。"
          onDiscard={() => setOptDiff(null)}
          onApply={() => {
            setForm((curr) => ({ ...curr, content: optDiff.optimized }));
            setOptDiff(null);
            setOptRequest("");
            props.onToast("success", "已应用优化后的模板内容");
          }}
        />
      )}
    </div>
  );
}
