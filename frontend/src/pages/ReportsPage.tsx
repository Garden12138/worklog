import React from "react";
import {
  Check,
  Columns2,
  Copy,
  Download,
  Eye,
  FileText,
  LoaderCircle,
  Mail,
  MoreHorizontal,
  Pencil,
  Plus,
  Save,
  Search,
  Send,
  Sparkles,
  Trash2,
  X
} from "lucide-react";

import { Button } from "../components/Button";
import type { ConfirmRequest } from "../components/ConfirmDialog";
import { copyPlainText, copyPreviewElement, MarkdownPreview } from "../components/MarkdownPreview";
import { OptimizationDiffDialog } from "../components/OptimizationDiffDialog";
import { RecipientMultiSelect } from "../components/RecipientMultiSelect";
import { Select } from "../components/Select";
import { reportLabels, todayShanghai } from "../constants";
import type { Recipient, Report, ReportEmailDelivery, ReportType, Template } from "../types";

type EditorViewMode = "edit" | "split" | "preview";

export function ReportsPage(props: {
  reports: Report[];
  sentReportIds: Set<number>;
  templates: Template[];
  recipients: Recipient[];
  selectedId: number | null;
  onSelectId: (id: number | null) => void;
  openGenerateModalSeq: number;
  isGenerating: boolean;
  generatingTitle: string | null;
  stepProgress?: string | null;
  isCancelling: boolean;
  onCancelGeneration?: () => void;
  onGenerate: (payload: {
    report_type: ReportType;
    anchor_date?: string;
    template_id?: number;
  }) => Promise<void>;
  onOptimize: (id: number, payload: { content: string; optimization_request: string }) => Promise<string>;
  onSave: (id: number, payload: Partial<Report>, silent?: boolean) => Promise<void>;
  onDelete: (id: number) => Promise<void>;
  onExport: (id: number) => Promise<void>;
  onSendEmail: (
    id: number,
    payload: { recipient_ids: number[]; additional_recipients: string[]; subject: string }
  ) => Promise<void>;
  onListEmailDeliveries: (id: number) => Promise<ReportEmailDelivery[]>;
  onConfirm: (req: ConfirmRequest) => Promise<boolean>;
  onToast: (tone: "success" | "error" | "info", text: string) => void;
}) {
  // List filters
  const [filterType, setFilterType] = React.useState<ReportType | "all">("all");
  const [listSearch, setListSearch] = React.useState("");

  // Generate dialog
  const [showGenModal, setShowGenModal] = React.useState(false);
  const [genType, setGenType] = React.useState<ReportType>("weekly_report");
  const [genAnchor, setGenAnchor] = React.useState(todayShanghai);
  const [genTemplateId, setGenTemplateId] = React.useState<string>("");

  React.useEffect(() => {
    if (props.openGenerateModalSeq > 0) {
      setShowGenModal(true);
    }
  }, [props.openGenerateModalSeq]);

  React.useEffect(() => {
    setGenTemplateId("");
  }, [genType]);

  // Selection & Editor state
  const filteredReports = React.useMemo(() => {
    const q = listSearch.trim().toLowerCase();
    return props.reports.filter((item) => {
      if (filterType !== "all" && item.report_type !== filterType) return false;
      if (q && !item.title.toLowerCase().includes(q) && !item.period_start.includes(q)) return false;
      return true;
    });
  }, [props.reports, filterType, listSearch]);

  const selected = React.useMemo(
    () => props.reports.find((r) => r.id === props.selectedId) ?? filteredReports[0] ?? props.reports[0] ?? null,
    [props.reports, props.selectedId, filteredReports]
  );

  React.useEffect(() => {
    if (selected && props.selectedId !== selected.id) {
      props.onSelectId(selected.id);
    }
  }, [selected?.id]);

  const [draftTitle, setDraftTitle] = React.useState("");
  const [draftContent, setDraftContent] = React.useState("");
  const [viewMode, setViewMode] = React.useState<EditorViewMode>("split");
  const [saveState, setSaveState] = React.useState<"saved" | "dirty" | "saving">("saved");
  const [moreMenuOpen, setMoreMenuOpen] = React.useState(false);
  const [isExporting, setIsExporting] = React.useState(false);

  const lastSavedRef = React.useRef<{ id: number; title: string; content: string } | null>(null);
  const textareaRef = React.useRef<HTMLTextAreaElement>(null);
  const previewRef = React.useRef<HTMLDivElement>(null);
  const moreMenuRef = React.useRef<HTMLDivElement>(null);

  React.useEffect(() => {
    if (!selected) {
      setDraftTitle("");
      setDraftContent("");
      lastSavedRef.current = null;
      setSaveState("saved");
      return;
    }
    if (lastSavedRef.current?.id !== selected.id) {
      setDraftTitle(selected.title);
      setDraftContent(selected.content_markdown);
      lastSavedRef.current = {
        id: selected.id,
        title: selected.title,
        content: selected.content_markdown
      };
      setSaveState("saved");
    }
  }, [selected?.id, selected?.updated_at]);

  // Debounced auto-save
  React.useEffect(() => {
    if (!selected || !lastSavedRef.current || lastSavedRef.current.id !== selected.id) return;
    const isDirty =
      draftTitle !== lastSavedRef.current.title || draftContent !== lastSavedRef.current.content;
    if (!isDirty) {
      setSaveState("saved");
      return;
    }
    setSaveState("dirty");
    if (!draftTitle.trim() || !draftContent.trim()) return;

    const reportId = selected.id;
    const titleSnap = draftTitle;
    const contentSnap = draftContent;
    const timer = setTimeout(async () => {
      setSaveState("saving");
      try {
        await props.onSave(reportId, { title: titleSnap, content_markdown: contentSnap }, true);
        if (lastSavedRef.current?.id === reportId) {
          lastSavedRef.current = { id: reportId, title: titleSnap, content: contentSnap };
        }
        setSaveState("saved");
      } catch {
        setSaveState("dirty");
      }
    }, 1500);
    return () => clearTimeout(timer);
  }, [draftTitle, draftContent, selected?.id]);

  // ⌘S instant manual save
  React.useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
        if (!selected || !draftTitle.trim() || !draftContent.trim()) return;
        e.preventDefault();
        void handleManualSave();
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selected, draftTitle, draftContent]);

  React.useEffect(() => {
    if (!moreMenuOpen) return;
    function onOutside(e: MouseEvent) {
      if (moreMenuRef.current && !moreMenuRef.current.contains(e.target as Node)) {
        setMoreMenuOpen(false);
      }
    }
    document.addEventListener("mousedown", onOutside);
    return () => document.removeEventListener("mousedown", onOutside);
  }, [moreMenuOpen]);

  async function handleManualSave() {
    if (!selected || !draftTitle.trim() || !draftContent.trim()) return;
    setSaveState("saving");
    try {
      await props.onSave(selected.id, { title: draftTitle, content_markdown: draftContent }, false);
      lastSavedRef.current = { id: selected.id, title: draftTitle, content: draftContent };
      setSaveState("saved");
    } catch {
      setSaveState("dirty");
    }
  }

  // Markdown formatting insert helper
  function insertFormat(prefix: string, suffix = "", placeholder = "") {
    const el = textareaRef.current;
    if (!el) return;
    const start = el.selectionStart;
    const end = el.selectionEnd;
    const selectedText = draftContent.slice(start, end) || placeholder;
    const next =
      draftContent.slice(0, start) + prefix + selectedText + suffix + draftContent.slice(end);
    setDraftContent(next);
    requestAnimationFrame(() => {
      el.focus();
      const cursor = start + prefix.length + selectedText.length;
      el.setSelectionRange(cursor, cursor);
    });
  }

  // AI Optimize dialog
  const [showOptModal, setShowOptModal] = React.useState(false);
  const [optRequest, setOptRequest] = React.useState("");
  const [isOptimizing, setIsOptimizing] = React.useState(false);
  const [optDiff, setOptDiff] = React.useState<{ original: string; optimized: string } | null>(null);

  async function runOptimize() {
    if (!selected || optRequest.trim().length < 2) return;
    setIsOptimizing(true);
    try {
      const optimized = await props.onOptimize(selected.id, {
        content: draftContent,
        optimization_request: optRequest.trim()
      });
      setShowOptModal(false);
      setOptDiff({ original: draftContent, optimized });
    } finally {
      setIsOptimizing(false);
    }
  }

  // Email dialog
  const [showEmailModal, setShowEmailModal] = React.useState(false);
  const [emailSubject, setEmailSubject] = React.useState("");
  const [selectedRecipientIds, setSelectedRecipientIds] = React.useState<number[]>([]);
  const [extraEmails, setExtraEmails] = React.useState("");
  const [emailDeliveries, setEmailDeliveries] = React.useState<ReportEmailDelivery[]>([]);
  const [emailError, setEmailError] = React.useState("");
  const [isSendingEmail, setIsSendingEmail] = React.useState(false);

  async function openEmailModal() {
    if (!selected) return;
    setEmailSubject(draftTitle.trim() || selected.title);
    setSelectedRecipientIds(props.recipients.filter((r) => r.is_default).map((r) => r.id));
    setExtraEmails("");
    setEmailError("");
    setShowEmailModal(true);
    try {
      setEmailDeliveries(await props.onListEmailDeliveries(selected.id));
    } catch {
      setEmailDeliveries([]);
    }
  }

  async function handleSendEmail() {
    if (!selected) return;
    const transient = extraEmails
      .split(/[,;\n\r]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    if (selectedRecipientIds.length === 0 && transient.length === 0) {
      setEmailError("请至少选择一位通讯录收件人或输入临时邮箱");
      return;
    }
    setIsSendingEmail(true);
    setEmailError("");
    try {
      await props.onSave(selected.id, { title: draftTitle, content_markdown: draftContent }, true);
      lastSavedRef.current = { id: selected.id, title: draftTitle, content: draftContent };
      setSaveState("saved");
      await props.onSendEmail(selected.id, {
        recipient_ids: selectedRecipientIds,
        additional_recipients: transient,
        subject: emailSubject.trim() || draftTitle.trim()
      });
      setEmailDeliveries(await props.onListEmailDeliveries(selected.id));
      setShowEmailModal(false);
    } catch (err) {
      setEmailError(err instanceof Error ? err.message : "邮件发送失败");
    } finally {
      setIsSendingEmail(false);
    }
  }

  async function handleCopy(kind: "raw" | "preview") {
    if (!draftContent.trim()) return;
    const ok =
      kind === "preview" && previewRef.current
        ? await copyPreviewElement(previewRef.current)
        : await copyPlainText(draftContent);
    props.onToast(
      ok ? "success" : "error",
      ok ? (kind === "preview" ? "已复制富文本预览内容" : "已复制 Markdown 原文") : "复制失败"
    );
  }

  async function handleDelete() {
    if (!selected) return;
    const ok = await props.onConfirm({
      title: "删除这份报告草稿？",
      description: `「${selected.title}」删除后不可恢复，关联的原始工作记录不受影响。`,
      confirmLabel: "确认删除",
      tone: "danger"
    });
    if (ok) {
      await props.onDelete(selected.id);
    }
  }

  async function submitGenerate(e: React.FormEvent) {
    e.preventDefault();
    setShowGenModal(false);
    await props.onGenerate({
      report_type: genType,
      anchor_date: genAnchor,
      template_id: genTemplateId ? Number(genTemplateId) : undefined
    });
  }

  return (
    <div className="reports-page">
      {/* Left Report List Panel */}
      <section className="surface-card reports-sidebar-panel">
        <div className="panel-header">
          <h2>报告列表</h2>
          <Button
            variant="primary"
            size="sm"
            loading={props.isGenerating}
            loadingText="生成中..."
            icon={<Plus size={14} />}
            onClick={() => setShowGenModal(true)}
          >
            生成报告
          </Button>
        </div>

        <div className="report-filter-bar">
          <div className="search-input-wrap" style={{ width: "100%" }}>
            <Search size={13} />
            <input
              type="text"
              className="input sm"
              placeholder="搜索标题或日期..."
              value={listSearch}
              onChange={(e) => setListSearch(e.target.value)}
            />
          </div>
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

        {props.isGenerating && (
          <div className="generating-inline-banner">
            <div className="generating-inline-top">
              <LoaderCircle className="spin" size={14} />
              <span>正在生成 {props.generatingTitle || "报告草稿"}</span>
            </div>
            {props.stepProgress && <div className="generating-inline-step">{props.stepProgress}</div>}
            {props.onCancelGeneration && (
              <Button
                variant="danger"
                size="sm"
                style={{ alignSelf: "flex-start", height: 24 }}
                loading={props.isCancelling}
                loadingText="正在取消..."
                onClick={props.onCancelGeneration}
              >
                取消生成
              </Button>
            )}
          </div>
        )}

        <div className="list-scroll">
          {filteredReports.length === 0 ? (
            <div className="empty-block" style={{ padding: "28px 14px" }}>
              <FileText size={22} />
              <p>{props.reports.length === 0 ? "还没有报告草稿，点击上方「生成报告」开始。" : "没有匹配的报告"}</p>
            </div>
          ) : (
            filteredReports.map((item) => {
              const isSent = props.sentReportIds.has(item.id);
              return (
                <button
                  key={item.id}
                  type="button"
                  className={`report-list-item ${selected?.id === item.id ? "active" : ""}`}
                  onClick={() => props.onSelectId(item.id)}
                >
                  <strong>{item.title}</strong>
                  <div className="report-list-meta">
                    <span style={{ display: "inline-flex", alignItems: "center", gap: 5 }}>
                      <span className="badge" style={{ height: 18, padding: "0 6px", fontSize: 10.5 }}>
                        {reportLabels[item.report_type]}
                      </span>
                      {isSent && (
                        <span className="badge success" style={{ height: 18, padding: "0 6px", fontSize: 10.5 }}>
                          <Check size={10} />
                          已发
                        </span>
                      )}
                    </span>
                    <span>
                      {item.period_start.slice(5)} ~ {item.period_end.slice(5)}
                    </span>
                  </div>
                </button>
              );
            })
          )}
        </div>
      </section>

      {/* Right Focused Writing Workspace */}
      {selected ? (
        <section className="surface-card report-editor-panel">
          <div className="report-editor-header">
            <input
              className="report-title-input"
              value={draftTitle}
              onChange={(e) => setDraftTitle(e.target.value)}
              aria-label="报告标题"
            />

            <span className={`save-status-pill ${saveState}`}>
              {saveState === "saving" ? "保存中..." : saveState === "dirty" ? "有未保存更改" : "已自动保存"}
            </span>

            <div className="segmented" role="group" aria-label="编辑视图模式">
              <button
                type="button"
                className={`segmented-btn ${viewMode === "edit" ? "active" : ""}`}
                onClick={() => setViewMode("edit")}
              >
                <Pencil size={12} />
                编辑
              </button>
              <button
                type="button"
                className={`segmented-btn ${viewMode === "split" ? "active" : ""}`}
                onClick={() => setViewMode("split")}
              >
                <Columns2 size={12} />
                分屏
              </button>
              <button
                type="button"
                className={`segmented-btn ${viewMode === "preview" ? "active" : ""}`}
                onClick={() => setViewMode("preview")}
              >
                <Eye size={12} />
                预览
              </button>
            </div>

            <button
              type="button"
              className="btn btn-secondary btn-sm"
              disabled={isOptimizing || !draftContent.trim()}
              onClick={() => setShowOptModal(true)}
            >
              <Sparkles size={13} style={{ color: "var(--accent)" }} />
              AI 润色
            </button>

            <Button
              variant="secondary"
              size="sm"
              loading={isExporting}
              loadingText="导出中..."
              icon={<Download size={13} />}
              onClick={async () => {
                setIsExporting(true);
                try {
                  await props.onExport(selected.id);
                } finally {
                  setIsExporting(false);
                }
              }}
              title="导出 Word DOCX 文档"
            >
              DOCX
            </Button>

            <button
              type="button"
              className="btn btn-primary btn-sm"
              onClick={() => void openEmailModal()}
            >
              <Mail size={13} />
              发送
            </button>

            <div className="dropdown-anchor" ref={moreMenuRef}>
              <button
                type="button"
                className="btn-icon bordered"
                style={{ width: 32, height: 32 }}
                aria-label="更多操作"
                onClick={() => setMoreMenuOpen((v) => !v)}
              >
                <MoreHorizontal size={15} />
              </button>

              {moreMenuOpen && (
                <div className="dropdown-menu">
                  <button
                    type="button"
                    className="dropdown-item"
                    onClick={() => {
                      setMoreMenuOpen(false);
                      void handleManualSave();
                    }}
                  >
                    <Save size={14} />
                    立即保存 (⌘S)
                  </button>
                  <button
                    type="button"
                    className="dropdown-item"
                    onClick={() => {
                      setMoreMenuOpen(false);
                      void handleCopy("raw");
                    }}
                  >
                    <Copy size={14} />
                    复制 Markdown 原文
                  </button>
                  <button
                    type="button"
                    className="dropdown-item"
                    disabled={viewMode === "edit"}
                    onClick={() => {
                      setMoreMenuOpen(false);
                      void handleCopy("preview");
                    }}
                  >
                    <FileText size={14} />
                    复制富文本预览
                  </button>
                  <div className="dropdown-sep" />
                  <button
                    type="button"
                    className="dropdown-item danger"
                    onClick={() => {
                      setMoreMenuOpen(false);
                      void handleDelete();
                    }}
                  >
                    <Trash2 size={14} />
                    删除这份草稿
                  </button>
                </div>
              )}
            </div>
          </div>

          {viewMode !== "preview" && (
            <div className="md-format-bar" role="toolbar" aria-label="Markdown 格式工具">
              <button type="button" className="md-fmt-btn" onClick={() => insertFormat("## ", "", "章节标题")}>
                H2
              </button>
              <button type="button" className="md-fmt-btn" onClick={() => insertFormat("### ", "", "小节标题")}>
                H3
              </button>
              <button type="button" className="md-fmt-btn" onClick={() => insertFormat("**", "**", "重点成果")}>
                B
              </button>
              <button type="button" className="md-fmt-btn" onClick={() => insertFormat("- ", "", "工作事项")}>
                • 列表
              </button>
              <button
                type="button"
                className="md-fmt-btn"
                onClick={() =>
                  insertFormat("\n| 事项 | 进展 | 状态 |\n| --- | --- | --- |\n| ", " | 已完成 | 正常 |\n", "核心任务")
                }
              >
                表格
              </button>
              <button type="button" className="md-fmt-btn" onClick={() => insertFormat("\n---\n", "")}>
                分割线
              </button>
            </div>
          )}

          <div className={`editor-workspace ${viewMode === "split" ? "split" : ""}`}>
            {viewMode !== "preview" && (
              <div className="editor-pane">
                <textarea
                  ref={textareaRef}
                  className="markdown-textarea"
                  value={draftContent}
                  onChange={(e) => setDraftContent(e.target.value)}
                  placeholder="在这里编写或微调 Markdown 报告内容..."
                />
              </div>
            )}
            {viewMode !== "edit" && (
              <div className="editor-pane">
                <MarkdownPreview
                  content={draftContent}
                  previewRef={previewRef}
                  onNotice={(msg) => props.onToast("success", msg)}
                />
              </div>
            )}
          </div>
        </section>
      ) : (
        <section className="surface-card empty-block" style={{ height: "100%" }}>
          <div className="empty-block-icon">
            <FileText size={24} />
          </div>
          <h3>在这里撰写与打磨报告</h3>
          <p>选择左侧已有草稿，或点击下方按钮根据近期工作记录一键生成日报、周报、月报或绩效考核表。</p>
          <button
            type="button"
            className="btn btn-primary btn-sm"
            disabled={props.isGenerating}
            onClick={() => setShowGenModal(true)}
          >
            <Plus size={14} />
            生成第一份报告草稿
          </button>
        </section>
      )}

      {/* Generate New Report Modal */}
      {showGenModal && (
        <div className="modal-backdrop" onClick={() => setShowGenModal(false)}>
          <form
            className="modal-dialog sm"
            onClick={(e) => e.stopPropagation()}
            onSubmit={(e) => void submitGenerate(e)}
          >
            <div className="modal-header">
              <div>
                <h2>生成新报告草稿</h2>
                <p>自动汇总所选周期的工作记录并套用指定模板</p>
              </div>
              <button
                type="button"
                className="btn-icon"
                aria-label="关闭"
                onClick={() => setShowGenModal(false)}
              >
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <div className="field">
                <span className="field-label">报告类型</span>
                <Select
                  ariaLabel="报告类型"
                  value={genType}
                  onChange={(val) => setGenType(val as ReportType)}
                  options={Object.entries(reportLabels).map(([k, label]) => ({ value: k, label }))}
                />
              </div>

              <label className="field">
                <span className="field-label">参考日期</span>
                <input
                  className="input"
                  type="date"
                  value={genAnchor}
                  onChange={(e) => setGenAnchor(e.target.value)}
                />
                <span className="field-hint">系统将按该日期自动推算对应的自然日、自然周或自然月周期。</span>
              </label>

              <div className="field">
                <span className="field-label">使用模板</span>
                <Select
                  ariaLabel="使用模板"
                  value={genTemplateId}
                  onChange={setGenTemplateId}
                  options={[
                    { value: "", label: "默认模板" },
                    ...props.templates
                      .filter((t) => t.template_type === genType)
                      .map((t) => ({ value: String(t.id), label: t.name }))
                  ]}
                />
              </div>
            </div>
            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                onClick={() => setShowGenModal(false)}
              >
                取消
              </button>
              <button type="submit" className="btn btn-primary btn-sm">
                <Sparkles size={14} />
                开始生成
              </button>
            </div>
          </form>
        </div>
      )}

      {/* AI Optimize Request Modal */}
      {showOptModal && selected && (
        <div className="modal-backdrop" onClick={() => !isOptimizing && setShowOptModal(false)}>
          <div className="modal-dialog" onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <div>
                <h2>AI 润色与结构优化</h2>
                <p>描述期望的调整方向，AI 将生成候选版本供您逐行 Diff 对比确认</p>
              </div>
              <button
                type="button"
                className="btn-icon"
                disabled={isOptimizing}
                aria-label="关闭"
                onClick={() => setShowOptModal(false)}
              >
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <label className="field">
                <span className="field-label">优化指令</span>
                <textarea
                  className="textarea"
                  autoFocus
                  style={{ minHeight: 110 }}
                  disabled={isOptimizing}
                  maxLength={1000}
                  placeholder="例如：精简口语化重复表述，突出量化产出与上线成果，并补充下周优先级计划。"
                  value={optRequest}
                  onChange={(e) => setOptRequest(e.target.value)}
                />
              </label>
              <span className="field-hint">不会直接覆盖当前草稿，确认对比结果后才会应用。</span>
            </div>
            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                disabled={isOptimizing}
                onClick={() => setShowOptModal(false)}
              >
                取消
              </button>
              <Button
                variant="primary"
                size="sm"
                disabled={optRequest.trim().length < 2}
                loading={isOptimizing}
                loadingText="生成中..."
                icon={<Sparkles size={14} />}
                onClick={() => void runOptimize()}
              >
                生成对比版本
              </Button>
            </div>
          </div>
        </div>
      )}

      {optDiff && (
        <OptimizationDiffDialog
          comparison={optDiff}
          title="对比 AI 润色差异"
          originalLabel="当前草稿"
          optimizedLabel="AI 优化建议"
          applyNote="应用后将更新编辑器内容并触发自动保存。"
          onDiscard={() => setOptDiff(null)}
          onApply={() => {
            setDraftContent(optDiff.optimized);
            setOptDiff(null);
            setOptRequest("");
            props.onToast("success", "已应用 AI 润色版本");
          }}
        />
      )}

      {/* Email Send Modal */}
      {showEmailModal && selected && (
        <div className="modal-backdrop" onClick={() => !isSendingEmail && setShowEmailModal(false)}>
          <div className="modal-dialog" onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <div>
                <h2>发送报告邮件</h2>
                <p>将自动保存当前草稿，同时发送排版正文与 DOCX 附件</p>
              </div>
              <button
                type="button"
                className="btn-icon"
                disabled={isSendingEmail}
                aria-label="关闭"
                onClick={() => setShowEmailModal(false)}
              >
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <label className="field">
                <span className="field-label">邮件主题</span>
                <input
                  className="input"
                  disabled={isSendingEmail}
                  value={emailSubject}
                  onChange={(e) => setEmailSubject(e.target.value)}
                />
              </label>

              <div className="field">
                <span className="field-label">通讯录收件人（已选 {selectedRecipientIds.length} 位）</span>
                <RecipientMultiSelect
                  recipients={props.recipients}
                  selectedIds={selectedRecipientIds}
                  onChange={setSelectedRecipientIds}
                  disabled={isSendingEmail}
                />
              </div>

              <label className="field">
                <span className="field-label">临时收件邮箱（可选）</span>
                <textarea
                  className="textarea"
                  style={{ minHeight: 62 }}
                  disabled={isSendingEmail}
                  placeholder="多个邮箱用逗号、分号或换行分隔；不会自动存入通讯录"
                  value={extraEmails}
                  onChange={(e) => setExtraEmails(e.target.value)}
                />
              </label>

              {emailError && <div className="field-error">{emailError}</div>}

              <div className="field">
                <span className="field-label">最近投递记录</span>
                {emailDeliveries.length === 0 ? (
                  <span className="field-hint">这份报告尚未发送过邮件。</span>
                ) : (
                  <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                    {emailDeliveries.slice(0, 4).map((d) => (
                      <div className="delivery-item" key={d.id}>
                        <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                          <span
                            className={`badge ${
                              d.status === "sent" ? "success" : d.status === "failed" ? "danger" : ""
                            }`}
                          >
                            {d.status === "sent" ? "已发送" : d.status === "failed" ? "失败" : "发送中"}
                          </span>
                          <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                            {d.recipients.map((r) => r.email).join("、")}
                          </span>
                        </div>
                        <span className="tabular" style={{ color: "var(--text-muted)", flexShrink: 0 }}>
                          {new Date(d.sent_at ?? d.created_at).toLocaleString("zh-CN")}
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                disabled={isSendingEmail}
                onClick={() => setShowEmailModal(false)}
              >
                取消
              </button>
              <Button
                variant="primary"
                size="sm"
                loading={isSendingEmail}
                loadingText="发送中..."
                icon={<Send size={14} />}
                onClick={() => void handleSendEmail()}
              >
                保存并发送
              </Button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
