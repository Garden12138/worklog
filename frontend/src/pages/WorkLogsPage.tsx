import React from "react";
import {
  ChevronDown,
  ChevronRight,
  ClipboardList,
  Clock,
  GitCommit,
  LoaderCircle,
  Pencil,
  Plus,
  Radio,
  RefreshCw,
  Save,
  Search,
  Sparkles,
  Trash2,
  X
} from "lucide-react";

import { api } from "../api";
import type { ConfirmRequest } from "../components/ConfirmDialog";
import { Select } from "../components/Select";
import { WorkLogAiDialogueDialog } from "../components/WorkLogAiDialogueDialog";
import { formatWeekdayZh, priorityLabels, todayShanghai } from "../constants";
import type { ActivityEvidence, Priority, WorkLog } from "../types";

export interface WorkLogFilters {
  search: string;
  project: string;
  origin: "all" | "auto" | "manual";
}

interface LogFormState {
  start_date: string;
  end_date: string;
  project: string;
  task: string;
  progress: string;
  result: string;
  blockers: string;
  hours: string;
  priority: Priority;
  notes: string;
}

function createEmptyForm(dateStr?: string): LogFormState {
  const d = dateStr || todayShanghai();
  return {
    start_date: d,
    end_date: d,
    project: "",
    task: "",
    progress: "",
    result: "",
    blockers: "",
    hours: "",
    priority: "medium",
    notes: ""
  };
}

function sourceTypeLabel(sourceType: string) {
  return { git: "Git 提交", codex: "Codex", cursor: "Cursor" }[sourceType] ?? sourceType;
}

export function WorkLogsPage(props: {
  items: WorkLog[];
  meta: { total: number; page: number; page_size: number; total_pages: number };
  projects: string[];
  filters: WorkLogFilters;
  pageSize: number;
  todayStr: string;
  hasEnabledSources: boolean;
  isCapturing: boolean;
  focusQuickInputSeq: number;
  targetEditLog: WorkLog | null;
  targetCreateDate: string | null;
  onClearTargetEditLog: () => void;
  onClearTargetCreateDate: () => void;
  onFilterChange: (next: WorkLogFilters) => void;
  onCreate: (payload: Partial<WorkLog>) => Promise<void>;
  onUpdate: (id: number, payload: Partial<WorkLog>) => Promise<void>;
  onDelete: (id: number) => Promise<void>;
  onRunCapture: (date: string, forceOverwrite: boolean) => Promise<void>;
  onPageChange: (page: number) => void;
  onPageSizeChange: (pageSize: number) => void;
  onOpenSettings: () => void;
  onGoCaptureSettings: () => void;
  onAiChatActiveChange: (active: boolean) => void;
  onConfirm: (req: ConfirmRequest) => Promise<boolean>;
  onToast: (tone: "success" | "error" | "info", text: string) => void;
}) {
  // Quick Capture bar state
  const [quickProject, setQuickProject] = React.useState("");
  const [quickText, setQuickText] = React.useState("");
  const [quickHours, setQuickHours] = React.useState("");
  const [isQuickSaving, setIsQuickSaving] = React.useState(false);
  const quickInputRef = React.useRef<HTMLInputElement>(null);

  // Local search input with light debounce
  const [searchDraft, setSearchDraft] = React.useState(props.filters.search);
  React.useEffect(() => {
    setSearchDraft(props.filters.search);
  }, [props.filters.search]);

  React.useEffect(() => {
    if (searchDraft === props.filters.search) return;
    const t = setTimeout(() => {
      props.onFilterChange({ ...props.filters, search: searchDraft });
    }, 240);
    return () => clearTimeout(t);
  }, [searchDraft]);

  // Focus quick capture bar on shortcut / tray action
  React.useEffect(() => {
    if (props.focusQuickInputSeq > 0) {
      requestAnimationFrame(() => quickInputRef.current?.focus());
    }
  }, [props.focusQuickInputSeq]);

  // Slide-over Drawer state
  const [drawerOpen, setDrawerOpen] = React.useState(false);
  const [editingId, setEditingId] = React.useState<number | null>(null);
  const [form, setForm] = React.useState<LogFormState>(() => createEmptyForm(props.todayStr));
  const [isSavingForm, setIsSavingForm] = React.useState(false);

  // AI Dialogue dialog state
  const [aiDialogOpen, setAiDialogOpen] = React.useState(false);
  const [aiTargetIds, setAiTargetIds] = React.useState<number[]>([]);

  // Inline evidence inspection per auto-captured card
  const [expandedEvidence, setExpandedEvidence] = React.useState<Record<number, ActivityEvidence[] | "loading">>({});

  React.useEffect(() => {
    if (props.targetEditLog) {
      openEditDrawer(props.targetEditLog);
      props.onClearTargetEditLog();
    }
  }, [props.targetEditLog]);

  React.useEffect(() => {
    if (props.targetCreateDate) {
      setEditingId(null);
      setForm(createEmptyForm(props.targetCreateDate));
      setDrawerOpen(true);
      props.onClearTargetCreateDate();
    }
  }, [props.targetCreateDate]);

  React.useEffect(() => {
    if (!drawerOpen) return;
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") setDrawerOpen(false);
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [drawerOpen]);

  function openCreateDrawer() {
    setEditingId(null);
    setForm(createEmptyForm(props.todayStr));
    setDrawerOpen(true);
  }

  function openEditDrawer(item: WorkLog) {
    setEditingId(item.id);
    setForm({
      start_date: item.start_date,
      end_date: item.end_date,
      project: item.project,
      task: item.task,
      progress: item.progress,
      result: item.result ?? "",
      blockers: item.blockers ?? "",
      hours: item.hours != null ? String(item.hours) : "",
      priority: item.priority,
      notes: item.notes ?? ""
    });
    setDrawerOpen(true);
  }

  async function handleQuickCapture(e: React.FormEvent) {
    e.preventDefault();
    const raw = quickText.trim();
    if (!raw || isQuickSaving) return;

    // Support "事项：进展" or single-line quick note
    const sepMatch = raw.match(/^([^：:]{2,48})[：:]\s*(.+)$/);
    const task = sepMatch ? sepMatch[1].trim() : raw.slice(0, 60);
    const progress = sepMatch ? sepMatch[2].trim() : raw;
    const project = quickProject.trim() || props.filters.project || props.projects[0] || "日常工作";
    const parsedHours = quickHours.trim() ? Number(quickHours) : null;

    setIsQuickSaving(true);
    try {
      await props.onCreate({
        work_date: props.todayStr,
        start_date: props.todayStr,
        end_date: props.todayStr,
        project,
        task,
        progress,
        hours: parsedHours != null && !Number.isNaN(parsedHours) ? parsedHours : null,
        priority: "medium"
      });
      setQuickText("");
      setQuickHours("");
      quickInputRef.current?.focus();
    } finally {
      setIsQuickSaving(false);
    }
  }

  async function handleDrawerSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (isSavingForm) return;
    setIsSavingForm(true);
    try {
      const payload: Partial<WorkLog> = {
        ...form,
        work_date: form.start_date,
        hours: form.hours.trim() ? Number(form.hours) : null,
        result: form.result.trim() || null,
        blockers: form.blockers.trim() || null,
        notes: form.notes.trim() || null
      };
      if (editingId) {
        await props.onUpdate(editingId, payload);
      } else {
        await props.onCreate(payload);
      }
      setDrawerOpen(false);
      setEditingId(null);
    } finally {
      setIsSavingForm(false);
    }
  }

  async function handleDelete(item: WorkLog) {
    const ok = await props.onConfirm({
      title: "删除这条工作记录？",
      description: `「${item.task}」删除后将无法恢复。`,
      confirmLabel: "确认删除",
      tone: "danger"
    });
    if (ok) {
      await props.onDelete(item.id);
    }
  }

  async function toggleEvidence(item: WorkLog) {
    if (expandedEvidence[item.id]) {
      setExpandedEvidence((prev) => {
        const next = { ...prev };
        delete next[item.id];
        return next;
      });
      return;
    }
    const targetDate = item.auto_capture_date || item.start_date;
    setExpandedEvidence((prev) => ({ ...prev, [item.id]: "loading" }));
    try {
      const list = await api.listActivityEvidence(targetDate);
      setExpandedEvidence((prev) => ({ ...prev, [item.id]: list }));
    } catch {
      setExpandedEvidence((prev) => ({ ...prev, [item.id]: [] }));
    }
  }

  async function handleMergePending(item: WorkLog) {
    const date = item.auto_capture_date || item.start_date;
    const ok = await props.onConfirm({
      title: `合并 ${date} 的新增采集来源？`,
      description: `该日新增了 ${item.pending_evidence_count} 条 Git/Agent 活动。确认后将重新汇总当天自动记录并覆盖当前文案。`,
      confirmLabel: "覆盖并合并",
      tone: "primary"
    });
    if (ok) {
      await props.onRunCapture(date, true);
    }
  }

  // Group records by start_date preserving server order
  const groupedDays = React.useMemo(() => {
    const groups: Array<{ date: string; logs: WorkLog[]; totalHours: number }> = [];
    const byDate = new Map<string, { date: string; logs: WorkLog[]; totalHours: number }>();
    for (const item of props.items) {
      let g = byDate.get(item.start_date);
      if (!g) {
        g = { date: item.start_date, logs: [], totalHours: 0 };
        byDate.set(item.start_date, g);
        groups.push(g);
      }
      g.logs.push(item);
      g.totalHours += item.hours ?? 0;
    }
    return groups;
  }, [props.items]);

  const hasActiveFilter =
    Boolean(props.filters.search.trim()) ||
    Boolean(props.filters.project) ||
    props.filters.origin !== "all";

  return (
    <div className="logs-page">
      <datalist id="distill-project-suggestions">
        {props.projects.map((p) => (
          <option key={p} value={p} />
        ))}
      </datalist>

      {/* Quick Capture One-Line Bar */}
      <form className="surface-card quick-capture-card" onSubmit={(e) => void handleQuickCapture(e)}>
        <Plus size={16} style={{ color: "var(--accent)", flexShrink: 0 }} />
        <input
          ref={quickInputRef}
          className="quick-capture-input"
          placeholder="快速记一笔（支持「事项：进展」），回车直接保存..."
          value={quickText}
          onChange={(e) => setQuickText(e.target.value)}
        />
        <input
          className="input sm quick-capture-project"
          list="distill-project-suggestions"
          placeholder={props.filters.project || props.projects[0] || "项目名"}
          value={quickProject}
          onChange={(e) => setQuickProject(e.target.value)}
          aria-label="快速记录项目"
        />
        <input
          className="input sm quick-capture-hours tabular"
          type="number"
          min="0"
          max="24"
          step="0.25"
          placeholder="工时 h"
          value={quickHours}
          onChange={(e) => setQuickHours(e.target.value)}
          aria-label="工时"
        />
        <button
          type="submit"
          className="btn btn-primary btn-sm"
          disabled={!quickText.trim() || isQuickSaving}
        >
          {isQuickSaving ? <LoaderCircle className="spin" size={13} /> : <Plus size={13} />}
          记录
        </button>
        <button
          type="button"
          className="btn btn-secondary btn-sm"
          onClick={openCreateDrawer}
          title="展开完整表单填写结果、阻塞与备注"
        >
          详细表单
        </button>
      </form>

      {/* Search, Filter & One-Click Capture Toolbar */}
      <div className="logs-toolbar">
        <div className="logs-filters">
          <div className="search-input-wrap">
            <Search size={14} />
            <input
              type="text"
              className="input sm"
              placeholder="搜索事项、进展、成果..."
              value={searchDraft}
              onChange={(e) => setSearchDraft(e.target.value)}
            />
            {searchDraft && (
              <button
                type="button"
                className="search-clear-btn"
                aria-label="清空搜索"
                onClick={() => {
                  setSearchDraft("");
                  props.onFilterChange({ ...props.filters, search: "" });
                }}
              >
                <X size={12} />
              </button>
            )}
          </div>

          <Select
            size="sm"
            style={{ width: 140, flexShrink: 0 }}
            ariaLabel="按项目筛选"
            value={props.filters.project}
            onChange={(val) => props.onFilterChange({ ...props.filters, project: val })}
            options={[
              { value: "", label: "全部项目" },
              ...props.projects.map((p) => ({ value: p, label: p }))
            ]}
          />

          <div className="segmented" role="group" aria-label="来源筛选">
            {(
              [
                ["all", "全部"],
                ["auto", "自动"],
                ["manual", "手动"]
              ] as const
            ).map(([val, label]) => (
              <button
                key={val}
                type="button"
                className={`segmented-btn ${props.filters.origin === val ? "active" : ""}`}
                onClick={() => props.onFilterChange({ ...props.filters, origin: val })}
              >
                {label}
              </button>
            ))}
          </div>

          {hasActiveFilter && (
            <button
              type="button"
              className="btn btn-ghost btn-sm"
              onClick={() => {
                setSearchDraft("");
                props.onFilterChange({ search: "", project: "", origin: "all" });
              }}
            >
              重置
            </button>
          )}
        </div>

        <div className="logs-actions-right">
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            disabled={props.isCapturing}
            onClick={() => {
              if (props.hasEnabledSources) {
                void props.onRunCapture(props.todayStr, false);
              } else {
                props.onGoCaptureSettings();
              }
            }}
          >
            {props.isCapturing ? <LoaderCircle className="spin" size={14} /> : <Radio size={14} />}
            {props.isCapturing ? "采集中..." : "采集今日"}
          </button>

          <button
            type="button"
            className="btn btn-secondary btn-sm"
            onClick={() => {
              setAiTargetIds([]);
              setAiDialogOpen(true);
            }}
          >
            <Sparkles size={14} style={{ color: "var(--accent)" }} />
            AI 修改
          </button>
        </div>
      </div>

      {/* Day-Grouped Timeline */}
      <div className="timeline-scroll">
        {groupedDays.length === 0 ? (
          <div className="surface-card empty-block" style={{ marginTop: 12 }}>
            <div className="empty-block-icon">
              <ClipboardList size={22} />
            </div>
            <h3>{hasActiveFilter ? "没有符合筛选条件的工作记录" : "还没有工作记录"}</h3>
            <p>
              {hasActiveFilter
                ? "尝试调整关键字或切换项目、来源筛选条件。"
                : "在顶部输入一句话回车即可快记，或点击「采集今日动态」自动汇总 Git 与 Agent 轨迹。"}
            </p>
            {hasActiveFilter ? (
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                onClick={() => {
                  setSearchDraft("");
                  props.onFilterChange({ search: "", project: "", origin: "all" });
                }}
              >
                清空筛选条件
              </button>
            ) : (
              <button type="button" className="btn btn-primary btn-sm" onClick={openCreateDrawer}>
                <Plus size={14} />
                新建第一条记录
              </button>
            )}
          </div>
        ) : (
          groupedDays.map((group) => (
            <section className="day-group" key={group.date}>
              <div className="day-group-header">
                <div className="day-group-title">
                  <span className="day-group-date">{group.date}</span>
                  <span className="day-group-weekday">{formatWeekdayZh(group.date)}</span>
                  {group.date === props.todayStr && <span className="badge accent">今日</span>}
                </div>
                <span className="day-group-summary">
                  {group.logs.length} 条记录
                  {group.totalHours > 0 ? ` · ${group.totalHours.toFixed(1)}h` : ""}
                </span>
              </div>

              {group.logs.map((item) => {
                const ev = expandedEvidence[item.id];
                const isExpanded = Boolean(ev);
                const multiDay = item.start_date !== item.end_date;

                return (
                  <article className="surface-card log-card" key={item.id}>
                    <div className="log-card-top">
                      <div className="log-card-meta">
                        <span className="badge accent">{item.project}</span>
                        {multiDay && (
                          <span className="badge tabular">
                            {item.start_date} → {item.end_date}
                          </span>
                        )}
                        {item.origin === "auto" && <span className="badge purple">自动采集</span>}
                        <span
                          className={`badge ${
                            item.priority === "urgent"
                              ? "danger"
                              : item.priority === "high"
                              ? "warning"
                              : ""
                          }`}
                        >
                          {priorityLabels[item.priority]}
                        </span>
                        {item.hours != null && (
                          <span className="badge tabular">
                            <Clock size={11} />
                            {item.hours}h
                          </span>
                        )}
                        {item.origin === "auto" && (
                          <span className="badge tabular">
                            <GitCommit size={11} />
                            Git {item.git_commit_count} · Agent {item.agent_session_count}
                          </span>
                        )}
                        {item.pending_evidence_count > 0 && (
                          <span className="badge warning">
                            {item.pending_evidence_count} 条新动态待合并
                          </span>
                        )}
                      </div>

                      <div className="log-card-actions">
                        <button
                          type="button"
                          className="btn-icon"
                          title="用 AI 润色或修改此记录"
                          aria-label={`AI 润色：${item.task}`}
                          onClick={() => {
                            setAiTargetIds([item.id]);
                            setAiDialogOpen(true);
                          }}
                        >
                          <Sparkles size={15} />
                        </button>
                        <button
                          type="button"
                          className="btn-icon"
                          title="编辑记录"
                          aria-label={`编辑：${item.task}`}
                          onClick={() => openEditDrawer(item)}
                        >
                          <Pencil size={15} />
                        </button>
                        <button
                          type="button"
                          className="btn-icon danger"
                          title="删除记录"
                          aria-label={`删除：${item.task}`}
                          onClick={() => void handleDelete(item)}
                        >
                          <Trash2 size={15} />
                        </button>
                      </div>
                    </div>

                    <h3 className="log-card-title">{item.task}</h3>
                    <p className="log-card-progress">{item.progress}</p>

                    {(item.result || item.blockers || item.notes) && (
                      <div className="log-card-extras">
                        {item.result && (
                          <div className="log-extra-row">
                            <strong>成果：</strong>
                            {item.result}
                          </div>
                        )}
                        {item.blockers && (
                          <div className="log-extra-row warning">
                            <strong>阻塞：</strong>
                            {item.blockers}
                          </div>
                        )}
                        {item.notes && (
                          <div className="log-extra-row">
                            <strong>备注：</strong>
                            {item.notes}
                          </div>
                        )}
                      </div>
                    )}

                    {(item.origin === "auto" || item.pending_evidence_count > 0) && (
                      <div className="log-card-footer">
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm"
                          style={{ height: 26, padding: "0 8px" }}
                          onClick={() => void toggleEvidence(item)}
                        >
                          {isExpanded ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                          {isExpanded ? "收起原始采集证据" : "查看原始采集证据"}
                        </button>

                        {item.pending_evidence_count > 0 && (
                          <button
                            type="button"
                            className="btn btn-secondary btn-sm"
                            style={{ height: 26 }}
                            disabled={props.isCapturing}
                            onClick={() => void handleMergePending(item)}
                          >
                            <RefreshCw size={12} />
                            覆盖并合并 ({item.pending_evidence_count})
                          </button>
                        )}
                      </div>
                    )}

                    {isExpanded && (
                      <div className="evidence-box">
                        {ev === "loading" ? (
                          <span className="field-hint">正在读取当天来源摘要...</span>
                        ) : ev.length === 0 ? (
                          <span className="field-hint">当天没有保存原始采集证据摘要。</span>
                        ) : (
                          ev.map((entry) => (
                            <div className="evidence-item" key={entry.id}>
                              <span className="evidence-item-meta">
                                {sourceTypeLabel(entry.source_type)} · {entry.project}
                              </span>
                              <p>{entry.summary}</p>
                            </div>
                          ))
                        )}
                      </div>
                    )}
                  </article>
                );
              })}
            </section>
          ))
        )}
      </div>

      {/* Pagination Footer */}
      <div className="pagination-bar">
        <span className="tabular">
          共 {props.meta.total} 条记录 · 第 {props.meta.page} / {props.meta.total_pages} 页
        </span>
        <div className="pagination-controls">
          <Select
            size="sm"
            style={{ width: 108 }}
            ariaLabel="每页条数"
            value={String(props.pageSize)}
            onChange={(val) => props.onPageSizeChange(Number(val))}
            options={[
              { value: "10", label: "10 条/页" },
              { value: "20", label: "20 条/页" },
              { value: "50", label: "50 条/页" }
            ]}
          />
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            disabled={props.meta.page <= 1}
            onClick={() => props.onPageChange(props.meta.page - 1)}
          >
            上一页
          </button>
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            disabled={props.meta.page >= props.meta.total_pages}
            onClick={() => props.onPageChange(props.meta.page + 1)}
          >
            下一页
          </button>
        </div>
      </div>

      {/* Slide-over Editor Drawer */}
      {drawerOpen && (
        <div className="drawer-backdrop" onClick={() => setDrawerOpen(false)}>
          <form
            className="drawer-panel"
            onClick={(e) => e.stopPropagation()}
            onSubmit={(e) => void handleDrawerSubmit(e)}
          >
            <div className="modal-header">
              <div>
                <h2>{editingId ? "编辑工作记录" : "新建工作记录"}</h2>
                <p>支持跨日事项、工时与成果复盘，保存后自动同步周月报数据来源</p>
              </div>
              <button
                type="button"
                className="btn-icon"
                aria-label="关闭抽屉"
                onClick={() => setDrawerOpen(false)}
              >
                <X size={16} />
              </button>
            </div>

            <div className="modal-body">
              <div className="drawer-form-grid">
                <label className="field">
                  <span className="field-label">开始日期</span>
                  <input
                    className="input"
                    type="date"
                    value={form.start_date}
                    onChange={(e) =>
                      setForm((curr) => ({
                        ...curr,
                        start_date: e.target.value,
                        end_date: curr.end_date < e.target.value ? e.target.value : curr.end_date
                      }))
                    }
                  />
                </label>

                <label className="field">
                  <span className="field-label">结束日期</span>
                  <input
                    className="input"
                    type="date"
                    min={form.start_date}
                    value={form.end_date}
                    onChange={(e) => setForm((curr) => ({ ...curr, end_date: e.target.value }))}
                  />
                </label>

                <label className="field">
                  <span className="field-label">
                    项目 <em>*</em>
                  </span>
                  <input
                    className="input"
                    required
                    list="distill-project-suggestions"
                    placeholder="选择或输入项目名称"
                    value={form.project}
                    onChange={(e) => setForm((curr) => ({ ...curr, project: e.target.value }))}
                  />
                </label>

                <label className="field">
                  <span className="field-label">
                    事项标题 <em>*</em>
                  </span>
                  <input
                    className="input"
                    required
                    placeholder="简明概括今天推进的事项"
                    value={form.task}
                    onChange={(e) => setForm((curr) => ({ ...curr, task: e.target.value }))}
                  />
                </label>

                <div className="field">
                  <span className="field-label">优先级</span>
                  <Select
                    ariaLabel="优先级"
                    value={form.priority}
                    onChange={(val) => setForm((curr) => ({ ...curr, priority: val as Priority }))}
                    options={[
                      { value: "low", label: "低优" },
                      { value: "medium", label: "中优" },
                      { value: "high", label: "高优" },
                      { value: "urgent", label: "紧急" }
                    ]}
                  />
                </div>

                <label className="field">
                  <span className="field-label">工时（小时）</span>
                  <input
                    className="input tabular"
                    type="number"
                    min="0"
                    max="24"
                    step="0.25"
                    placeholder="如 2.5"
                    value={form.hours}
                    onChange={(e) => setForm((curr) => ({ ...curr, hours: e.target.value }))}
                  />
                </label>

                <label className="field full">
                  <span className="field-label">
                    进展详情 <em>*</em>
                  </span>
                  <textarea
                    className="textarea"
                    required
                    style={{ minHeight: 100 }}
                    placeholder="描述具体推进内容、完成的关键步骤..."
                    value={form.progress}
                    onChange={(e) => setForm((curr) => ({ ...curr, progress: e.target.value }))}
                  />
                </label>

                <div className="form-divider">复盘与补充（可选）</div>

                <label className="field full">
                  <span className="field-label">关键成果</span>
                  <textarea
                    className="textarea"
                    style={{ minHeight: 68 }}
                    placeholder="可量化指标、上线的模块或已解决的问题"
                    value={form.result}
                    onChange={(e) => setForm((curr) => ({ ...curr, result: e.target.value }))}
                  />
                </label>

                <label className="field full">
                  <span className="field-label">风险与阻塞</span>
                  <textarea
                    className="textarea"
                    style={{ minHeight: 64 }}
                    placeholder="等待外部依赖、待确认方案等"
                    value={form.blockers}
                    onChange={(e) => setForm((curr) => ({ ...curr, blockers: e.target.value }))}
                  />
                </label>

                <label className="field full">
                  <span className="field-label">备注</span>
                  <textarea
                    className="textarea"
                    style={{ minHeight: 60 }}
                    value={form.notes}
                    onChange={(e) => setForm((curr) => ({ ...curr, notes: e.target.value }))}
                  />
                </label>
              </div>
            </div>

            <div className="modal-footer">
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                onClick={() => setDrawerOpen(false)}
              >
                取消
              </button>
              <button type="submit" className="btn btn-primary btn-sm" disabled={isSavingForm}>
                {isSavingForm ? <LoaderCircle className="spin" size={14} /> : <Save size={14} />}
                {editingId ? "保存修改" : "保存记录"}
              </button>
            </div>
          </form>
        </div>
      )}

      {aiDialogOpen && (
        <WorkLogAiDialogueDialog
          isOpen={aiDialogOpen}
          onClose={() => setAiDialogOpen(false)}
          items={props.items}
          initialSelectedIds={aiTargetIds}
          onApplyModification={props.onUpdate}
          onLoadIntoForm={(payload, logId) => {
            setEditingId(logId);
            setForm({
              start_date: payload.start_date ?? props.todayStr,
              end_date: payload.end_date ?? props.todayStr,
              project: payload.project ?? "",
              task: payload.task ?? "",
              progress: payload.progress ?? "",
              result: payload.result ?? "",
              blockers: payload.blockers ?? "",
              hours: payload.hours != null ? String(payload.hours) : "",
              priority: (payload.priority as Priority) ?? "medium",
              notes: payload.notes ?? ""
            });
            setDrawerOpen(true);
          }}
          onOpenSettings={props.onOpenSettings}
          onAiChatActiveChange={props.onAiChatActiveChange}
          onToast={props.onToast}
        />
      )}
    </div>
  );
}
