import React from "react";
import ReactDOM from "react-dom/client";
import { getVersion } from "@tauri-apps/api/app";
import { listen } from "@tauri-apps/api/event";
import {
  CalendarDays,
  FileText,
  LayoutDashboard,
  Moon,
  NotebookTabs,
  Plus,
  Radio,
  RefreshCw,
  Settings,
  Sun
} from "lucide-react";

import { api } from "./api";
import { CommandPalette, type CommandItem } from "./components/CommandPalette";
import { ConfirmDialog, type ConfirmRequest } from "./components/ConfirmDialog";
import { DayDetailModal } from "./components/DayDetailModal";
import { Sidebar } from "./components/Sidebar";
import { ToastViewport, type ToastMessage, type ToastTone } from "./components/ToastProvider";
import { isMacOS, reportLabels, todayShanghai, type AppTab } from "./constants";
import { OverviewPage } from "./pages/OverviewPage";
import { ReportsPage } from "./pages/ReportsPage";
import { SettingsPage, type SettingsSubTab } from "./pages/SettingsPage";
import { TemplatesPage } from "./pages/TemplatesPage";
import { WorkLogsPage, type WorkLogFilters } from "./pages/WorkLogsPage";
import type {
  ActivitySource,
  ActivitySourceCandidate,
  DailyCaptureRun,
  DailyCaptureSettings,
  DesktopPreferences,
  EmailSetting,
  GenerationTaskStatus,
  LlmFeatureBinding,
  LlmSetting,
  MigrationResult,
  Recipient,
  Report,
  ReportSchedule,
  ReportType,
  Template,
  ThemePreference,
  WorkLog
} from "./types";
import "./styles.css";

const THEME_STORAGE_KEY = "distill.theme";
const GOAL_STORAGE_KEY = "distill.weekly_goal_hours";
const ONBOARDING_DISMISSED_KEY = "distill.onboarding_dismissed";

function resolveTheme(pref: ThemePreference): "light" | "dark" {
  if (pref === "dark") return "dark";
  if (pref === "light") return "light";
  return window.matchMedia?.("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

function pageMeta(tab: AppTab): { title: string; subtitle: string } {
  switch (tab) {
    case "overview":
      return { title: "概览", subtitle: "本周节奏、月度热力与研发协作洞察" };
    case "logs":
      return { title: "每日记录", subtitle: "快记工作进展、自动采集 Git 与 AI Agent 轨迹" };
    case "reports":
      return { title: "报告草稿", subtitle: "一键凝练日报、周报、月报与绩效考核表" };
    case "templates":
      return { title: "模板管理", subtitle: "Markdown + Jinja 模板与实时示例渲染" };
    case "settings":
      return { title: "系统设置", subtitle: "AI 模型、自动采集、邮件服务与桌面偏好" };
  }
}

function App() {
  const mac = React.useMemo(() => isMacOS(), []);
  const [tab, setTab] = React.useState<AppTab>("overview");
  const [settingsSubTab, setSettingsSubTab] = React.useState<SettingsSubTab>("llm");
  const [appVersion, setAppVersion] = React.useState("2.1.0");
  const [todayStr, setTodayStr] = React.useState(todayShanghai);

  // Theme preference & live OS synchronization
  const [themePref, setThemePref] = React.useState<ThemePreference>(() => {
    const saved = localStorage.getItem(THEME_STORAGE_KEY);
    return saved === "light" || saved === "dark" || saved === "system" ? saved : "system";
  });

  React.useEffect(() => {
    localStorage.setItem(THEME_STORAGE_KEY, themePref);
    const apply = () => {
      document.documentElement.dataset.theme = resolveTheme(themePref);
      document.documentElement.dataset.themePref = themePref;
    };
    apply();
    if (themePref === "system" && window.matchMedia) {
      const mq = window.matchMedia("(prefers-color-scheme: dark)");
      mq.addEventListener("change", apply);
      return () => mq.removeEventListener("change", apply);
    }
  }, [themePref]);

  // Weekly goal hours & onboarding dismissed flags
  const [weeklyGoalHours, setWeeklyGoalHours] = React.useState<number>(() => {
    const raw = Number(localStorage.getItem(GOAL_STORAGE_KEY));
    return Number.isFinite(raw) && raw >= 1 && raw <= 100 ? raw : 40;
  });
  const [onboardingDismissed, setOnboardingDismissed] = React.useState<boolean>(
    () => localStorage.getItem(ONBOARDING_DISMISSED_KEY) === "1"
  );

  function updateWeeklyGoal(hours: number) {
    setWeeklyGoalHours(hours);
    localStorage.setItem(GOAL_STORAGE_KEY, String(hours));
  }

  // Dynamic app version from Tauri
  React.useEffect(() => {
    if ("__TAURI_INTERNALS__" in window) {
      getVersion()
        .then((v) => setAppVersion(v))
        .catch(() => {});
    }
  }, []);

  // Toast stack
  const [toasts, setToasts] = React.useState<ToastMessage[]>([]);
  const toastSeqRef = React.useRef(1);

  const pushToast = React.useCallback((tone: ToastTone, text: string) => {
    const id = toastSeqRef.current++;
    setToasts((curr) => [...curr.slice(-3), { id, tone, text }]);
    setTimeout(() => {
      setToasts((curr) => curr.filter((t) => t.id !== id));
    }, tone === "error" ? 5000 : 3400);
  }, []);

  // Custom Confirm Dialog promise bridge
  const [confirmRequest, setConfirmRequest] = React.useState<ConfirmRequest | null>(null);
  const confirmResolverRef = React.useRef<((val: boolean) => void) | null>(null);

  const confirmAction = React.useCallback((req: ConfirmRequest): Promise<boolean> => {
    return new Promise((resolve) => {
      confirmResolverRef.current = resolve;
      setConfirmRequest(req);
    });
  }, []);

  function settleConfirm(answer: boolean) {
    setConfirmRequest(null);
    confirmResolverRef.current?.(answer);
    confirmResolverRef.current = null;
  }

  // Core data states
  const [workLogs, setWorkLogs] = React.useState<WorkLog[]>([]);
  const [workLogPage, setWorkLogPage] = React.useState(1);
  const [workLogPageSize, setWorkLogPageSize] = React.useState(20);
  const [workLogFilters, setWorkLogFilters] = React.useState<WorkLogFilters>({
    search: "",
    project: "",
    origin: "all"
  });
  const [workLogMeta, setWorkLogMeta] = React.useState({
    total: 0,
    page: 1,
    page_size: 20,
    total_pages: 1
  });
  const [projects, setProjects] = React.useState<string[]>([]);
  const [reports, setReports] = React.useState<Report[]>([]);
  const [sentReportIds, setSentReportIds] = React.useState<Set<number>>(new Set());
  const [templates, setTemplates] = React.useState<Template[]>([]);
  const [llmSetting, setLlmSetting] = React.useState<LlmSetting | null>(null);
  const [llmSettings, setLlmSettings] = React.useState<LlmSetting[]>([]);
  const [llmFeatureBindings, setLlmFeatureBindings] = React.useState<LlmFeatureBinding[]>([]);
  const [emailSetting, setEmailSetting] = React.useState<EmailSetting | null>(null);
  const [recipients, setRecipients] = React.useState<Recipient[]>([]);
  const [reportSchedules, setReportSchedules] = React.useState<ReportSchedule[]>([]);
  const [desktopPreferences, setDesktopPreferences] = React.useState<DesktopPreferences | null>(null);
  const [migrationResult, setMigrationResult] = React.useState<MigrationResult | null>(null);
  const [activitySources, setActivitySources] = React.useState<ActivitySource[]>([]);
  const [activityCandidates, setActivityCandidates] = React.useState<ActivitySourceCandidate[]>([]);
  const [dailyCaptureSettings, setDailyCaptureSettings] = React.useState<DailyCaptureSettings | null>(null);
  const [dailyCaptureRuns, setDailyCaptureRuns] = React.useState<DailyCaptureRun[]>([]);

  // Cross-page coordination states
  const [inspectedDate, setInspectedDate] = React.useState<string | null>(null);
  const [targetEditLog, setTargetEditLog] = React.useState<WorkLog | null>(null);
  const [targetCreateDate, setTargetCreateDate] = React.useState<string | null>(null);
  const [focusQuickInputSeq, setFocusQuickInputSeq] = React.useState(0);
  const [openGenerateModalSeq, setOpenGenerateModalSeq] = React.useState(0);
  const [selectedReportId, setSelectedReportId] = React.useState<number | null>(null);
  const [cmdOpen, setCmdOpen] = React.useState(false);

  const [loading, setLoading] = React.useState(true);
  const [refreshSeq, setRefreshSeq] = React.useState(0);

  // Active AI task tracking
  const [activeAiTask, setActiveAiTask] = React.useState<{
    type:
      | "generate_report"
      | "optimize_report"
      | "optimize_template"
      | "import_template_example"
      | "daily_capture"
      | "chat_modify_log";
    title: string;
    tab: AppTab;
  } | null>(null);
  const [generatingReportTitle, setGeneratingReportTitle] = React.useState<string | null>(null);
  const [activeGenerationTask, setActiveGenerationTask] = React.useState<GenerationTaskStatus | null>(null);
  const [isCancellingGeneration, setIsCancellingGeneration] = React.useState(false);

  const isGeneratingReport = activeAiTask?.type === "generate_report";
  const isCapturing = activeAiTask?.type === "daily_capture";

  const refresh = React.useCallback(
    async (
      pageOverride = workLogPage,
      pageSizeOverride = workLogPageSize,
      filtersOverride = workLogFilters
    ) => {
      setLoading(true);
      try {
        const [
          logsPage,
          projectList,
          reportList,
          sentIds,
          templateList,
          setting,
          savedSettings,
          featureBindings,
          savedEmailSetting,
          recipientList,
          scheduleList,
          desktop,
          migration,
          sources,
          candidates,
          captureSettings,
          captureRuns
        ] = await Promise.all([
          api.listWorkLogs(pageOverride, pageSizeOverride, filtersOverride),
          api.listWorkLogProjects(),
          api.listReports(),
          api.listSentReportIds(),
          api.listTemplates(),
          api.getLlmSetting(),
          api.listLlmSettings(),
          api.listLlmFeatureBindings(),
          api.getEmailSetting(),
          api.listRecipients(),
          api.listReportSchedules(),
          api.getDesktopPreferences(),
          api.getStartupMigration(),
          api.listActivitySources(),
          api.discoverActivitySources(),
          api.getDailyCaptureSettings(),
          api.listDailyCaptureRuns()
        ]);
        setWorkLogs(logsPage.items);
        setWorkLogMeta(logsPage);
        setProjects(projectList);
        setReports(reportList);
        setSentReportIds(new Set(sentIds));
        setTemplates(templateList);
        setLlmSetting(setting);
        setLlmSettings(savedSettings);
        setLlmFeatureBindings(featureBindings);
        setEmailSetting(savedEmailSetting);
        setRecipients(recipientList);
        setReportSchedules(scheduleList);
        setDesktopPreferences(desktop);
        setMigrationResult(migration);
        setActivitySources(sources);
        setActivityCandidates(candidates);
        setDailyCaptureSettings(captureSettings);
        setDailyCaptureRuns(captureRuns);
      } catch (err) {
        if ("__TAURI_INTERNALS__" in window) {
          pushToast("error", err instanceof Error ? err.message : "加载本地数据失败");
        }
      } finally {
        setLoading(false);
        setRefreshSeq((s) => s + 1);
      }
    },
    [workLogPage, workLogPageSize, workLogFilters, pushToast]
  );

  React.useEffect(() => {
    void refresh();
  }, [refresh]);

  // Keep todayStr fresh and refresh on window focus
  React.useEffect(() => {
    const timer = setInterval(() => {
      const next = todayShanghai();
      setTodayStr((prev) => (prev !== next ? next : prev));
    }, 60000);
    const onFocus = () => {
      const next = todayShanghai();
      setTodayStr((prev) => (prev !== next ? next : prev));
    };
    window.addEventListener("focus", onFocus);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", onFocus);
    };
  }, []);

  async function runAction<T = void>(
    action: () => Promise<T>,
    successMsg?: string,
    options?: { workLogPage?: number }
  ): Promise<T> {
    try {
      const result = await action();
      if (successMsg) pushToast("success", successMsg);
      if (options?.workLogPage) setWorkLogPage(options.workLogPage);
      await refresh(options?.workLogPage ?? workLogPage, workLogPageSize, workLogFilters);
      return result;
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : "操作失败");
      throw err;
    }
  }

  const handleRunDailyCapture = React.useCallback(
    async (date: string, forceOverwrite = false) => {
      if (activeAiTask) {
        pushToast("info", `已有 AI 任务「${activeAiTask.title}」正在运行，请稍候`);
        throw new Error("当前已有 AI 任务在运行中");
      }
      setActiveAiTask({ type: "daily_capture", title: `采集并汇总 ${date}`, tab: "logs" });
      pushToast("info", `正在扫描 ${date} 的 Git 提交与 Agent 会话...`);
      try {
        const res = await api.runDailyCapture(date, forceOverwrite);
        setActiveAiTask(null);
        pushToast(
          res.status === "skipped" ? "info" : "success",
          res.status === "skipped" ? `${date} 暂未发现新的完成事项` : `已完成 ${date} 活动采集与汇总`
        );
        await refresh();
        return res;
      } catch (err) {
        setActiveAiTask(null);
        pushToast("error", err instanceof Error ? err.message : "自动采集失败");
        throw err;
      }
    },
    [activeAiTask, pushToast, refresh]
  );

  // Listen to Tauri events (xcli lifecycle + tray quick actions)
  React.useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    const unlisteners: Array<() => void> = [];

    const setup = async () => {
      unlisteners.push(
        await listen<{ step_progress?: string }>("xcli:progress", (event) => {
          if (event.payload?.step_progress) {
            setActiveGenerationTask((prev) =>
              prev ? { ...prev, step_progress: event.payload.step_progress ?? prev.step_progress } : prev
            );
          }
        })
      );
      unlisteners.push(
        await listen<{ report_id?: number; title?: string; report?: Report }>("xcli:completed", async (event) => {
          setActiveAiTask(null);
          setActiveGenerationTask(null);
          setIsCancellingGeneration(false);
          setGeneratingReportTitle(null);
          const id = event.payload.report_id ?? event.payload.report?.id;
          if (id) setSelectedReportId(id);
          pushToast("success", `报告草稿「${event.payload.title ?? event.payload.report?.title ?? "新报告"}」已生成`);
          await refresh();
        })
      );
      unlisteners.push(
        await listen("xcli:cancelled", async () => {
          setActiveAiTask(null);
          setActiveGenerationTask(null);
          setIsCancellingGeneration(false);
          setGeneratingReportTitle(null);
          pushToast("info", "已取消报告生成任务");
          await refresh();
        })
      );
      unlisteners.push(
        await listen<{ error?: string }>("xcli:failed", async (event) => {
          setActiveAiTask(null);
          setActiveGenerationTask(null);
          setIsCancellingGeneration(false);
          setGeneratingReportTitle(null);
          pushToast("error", event.payload.error || "报告生成失败");
          await refresh();
        })
      );
      unlisteners.push(
        await listen("tray:quick-capture", () => {
          setTab("logs");
          setFocusQuickInputSeq((s) => s + 1);
        })
      );
      unlisteners.push(
        await listen("tray:run-capture", () => {
          setTab("logs");
          void handleRunDailyCapture(todayShanghai(), false).catch(() => {});
        })
      );
    };

    void setup();
    return () => {
      unlisteners.forEach((fn) => fn());
    };
  }, [refresh, pushToast, handleRunDailyCapture]);

  // Recover active generation task on mount
  React.useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) return;
    api
      .getActiveGenerationTask()
      .then(async (task) => {
        if (task && (task.status === "running" || task.status === "queued" || task.status === "cancelling")) {
          setActiveGenerationTask(task);
          setIsCancellingGeneration(task.status === "cancelling");
          const title = task.title || `${reportLabels[task.report_type] || "报告"}草稿`;
          setActiveAiTask({ type: "generate_report", title: `生成 ${title}`, tab: "reports" });
          setGeneratingReportTitle(title);
          try {
            const recovered = await api.recoverGenerationTask(task.id);
            if (recovered.status === "completed" && recovered.report_id) {
              setActiveAiTask(null);
              setActiveGenerationTask(null);
              setGeneratingReportTitle(null);
              setSelectedReportId(recovered.report_id);
              pushToast("success", "后台生成任务已恢复并完成");
              await refresh();
            }
          } catch {
            // background streaming continues
          }
        }
      })
      .catch(() => {});
  }, [refresh, pushToast]);

  // Poll non-xcli report generations
  React.useEffect(() => {
    if (activeAiTask?.type !== "generate_report") return;
    let count = 0;
    const interval = setInterval(async () => {
      count += 1;
      try {
        if (activeGenerationTask && activeGenerationTask.id > 0) {
          const task = await api.getActiveGenerationTask();
          if (!task || task.status === "completed" || task.status === "failed" || task.status === "cancelled") {
            setActiveAiTask(null);
            setActiveGenerationTask(null);
            setIsCancellingGeneration(false);
            setGeneratingReportTitle(null);
            await refresh();
          }
        } else if (count >= 3) {
          const [task, actives] = await Promise.all([
            api.getActiveGenerationTask(),
            api.listActiveGenerations()
          ]);
          const running = Boolean(
            task && (task.status === "pending" || task.status === "running" || task.status === "cancelling")
          );
          if (!running && (!actives || actives.length === 0)) {
            setActiveAiTask(null);
            setActiveGenerationTask(null);
            setGeneratingReportTitle(null);
            await refresh();
          }
        }
      } catch {
        // ignore poll error
      }
    }, 2000);
    return () => clearInterval(interval);
  }, [activeAiTask?.type, activeGenerationTask, refresh]);

  // Global keyboard shortcuts (⌘K, ⌘1-5, ⌘N)
  React.useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (!(e.metaKey || e.ctrlKey)) return;
      const key = e.key.toLowerCase();
      if (key === "k") {
        e.preventDefault();
        setCmdOpen((v) => !v);
      } else if (key === "n") {
        e.preventDefault();
        setTab("logs");
        setFocusQuickInputSeq((s) => s + 1);
      } else if (key === "1") {
        e.preventDefault();
        setTab("overview");
      } else if (key === "2") {
        e.preventDefault();
        setTab("logs");
      } else if (key === "3") {
        e.preventDefault();
        setTab("reports");
      } else if (key === "4") {
        e.preventDefault();
        setTab("templates");
      } else if (key === "5") {
        e.preventDefault();
        setTab("settings");
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  async function handleGenerateReport(payload: {
    report_type: ReportType;
    anchor_date?: string;
    template_id?: number;
  }) {
    if (activeAiTask) {
      pushToast("info", `已有 AI 任务「${activeAiTask.title}」在后台运行，请稍候`);
      return;
    }
    const label = reportLabels[payload.report_type] || "报告";
    const preview = `${payload.anchor_date ? `${payload.anchor_date} ` : ""}${label}`;
    setActiveAiTask({ type: "generate_report", title: `生成 ${preview}`, tab: "reports" });
    setGeneratingReportTitle(preview);
    pushToast("info", `正在后台生成 ${label} 草稿，您可以继续切换页面操作`);
    try {
      const task = await api.startReportGeneration(payload);
      setActiveGenerationTask(task);
    } catch (err) {
      setActiveAiTask(null);
      setActiveGenerationTask(null);
      setGeneratingReportTitle(null);
      pushToast("error", err instanceof Error ? err.message : "启动报告生成失败");
    }
  }

  async function handleCancelGeneration() {
    if (!activeGenerationTask || isCancellingGeneration) return;
    setIsCancellingGeneration(true);
    try {
      await api.cancelGenerationTask(activeGenerationTask.id);
    } catch (err) {
      setIsCancellingGeneration(false);
      pushToast("error", err instanceof Error ? err.message : "取消任务失败");
    }
  }

  const hasEnabledSources = activitySources.some((s) => s.enabled);

  // Command Palette registry
  const commands: CommandItem[] = React.useMemo(
    () => [
      {
        id: "go-overview",
        group: "页面导航",
        label: "前往 概览",
        shortcut: mac ? "⌘1" : "Ctrl 1",
        icon: <LayoutDashboard size={15} />,
        action: () => setTab("overview")
      },
      {
        id: "go-logs",
        group: "页面导航",
        label: "前往 每日记录",
        shortcut: mac ? "⌘2" : "Ctrl 2",
        icon: <CalendarDays size={15} />,
        action: () => setTab("logs")
      },
      {
        id: "go-reports",
        group: "页面导航",
        label: "前往 报告草稿",
        shortcut: mac ? "⌘3" : "Ctrl 3",
        icon: <FileText size={15} />,
        action: () => setTab("reports")
      },
      {
        id: "go-templates",
        group: "页面导航",
        label: "前往 模板管理",
        shortcut: mac ? "⌘4" : "Ctrl 4",
        icon: <NotebookTabs size={15} />,
        action: () => setTab("templates")
      },
      {
        id: "go-settings",
        group: "页面导航",
        label: "前往 系统设置",
        shortcut: mac ? "⌘5" : "Ctrl 5",
        icon: <Settings size={15} />,
        action: () => setTab("settings")
      },
      {
        id: "act-quick-log",
        group: "快捷操作",
        label: "快速记一笔今日工作",
        shortcut: mac ? "⌘N" : "Ctrl N",
        icon: <Plus size={15} />,
        action: () => {
          setTab("logs");
          setFocusQuickInputSeq((s) => s + 1);
        }
      },
      {
        id: "act-capture-today",
        group: "快捷操作",
        label: "立即采集今日 Git / Agent 动态",
        icon: <Radio size={15} />,
        action: () => {
          if (hasEnabledSources) {
            void handleRunDailyCapture(todayStr, false).catch(() => {});
          } else {
            setTab("settings");
            setSettingsSubTab("capture");
          }
        }
      },
      {
        id: "act-generate-report",
        group: "快捷操作",
        label: "生成新报告草稿",
        icon: <FileText size={15} />,
        action: () => {
          setTab("reports");
          setOpenGenerateModalSeq((s) => s + 1);
        }
      },
      {
        id: "act-theme-toggle",
        group: "外观",
        label: themePref === "dark" ? "切换为浅色外观" : "切换为深色外观",
        icon: themePref === "dark" ? <Sun size={15} /> : <Moon size={15} />,
        action: () => setThemePref((curr) => (curr === "dark" ? "light" : "dark"))
      }
    ],
    [mac, hasEnabledSources, todayStr, themePref, handleRunDailyCapture]
  );

  const meta = pageMeta(tab);

  return (
    <main className={`app-shell ${mac ? "is-macos" : ""}`}>
      <Sidebar
        tab={tab}
        onSelectTab={setTab}
        appVersion={appVersion}
        logCount={workLogMeta.total}
        reportCount={reports.length}
        templateCount={templates.length}
        llmSetting={llmSetting}
        activeAiTask={activeAiTask}
        themePref={themePref}
        onChangeTheme={setThemePref}
        onOpenCommandPalette={() => setCmdOpen(true)}
        onOpenLlmSettings={() => {
          setTab("settings");
          setSettingsSubTab("llm");
        }}
      />

      <section className="workspace" aria-busy={loading || Boolean(activeAiTask)}>
        <header className="workspace-topbar" data-tauri-drag-region>
          <div className="topbar-title-group" data-tauri-drag-region>
            <h1>{meta.title}</h1>
            <span className="topbar-subtitle">{meta.subtitle}</span>
          </div>
          <div className="topbar-actions">
            <button
              type="button"
              className="btn-icon"
              title="刷新本地数据"
              aria-label="刷新本地数据"
              disabled={loading}
              onClick={() => void refresh()}
            >
              <RefreshCw size={15} className={loading ? "spin" : undefined} />
            </button>
          </div>
        </header>

        <div className="workspace-body">
          <div className={`tab-pane ${tab === "overview" ? "" : "is-hidden"}`}>
            <OverviewPage
              todayStr={todayStr}
              refreshSeq={refreshSeq}
              weeklyGoalHours={weeklyGoalHours}
              hasSources={activitySources.length > 0}
              hasEnabledSources={hasEnabledSources}
              hasLlm={Boolean(llmSetting)}
              hasLogs={workLogMeta.total > 0}
              showOnboarding={!onboardingDismissed}
              isCapturing={isCapturing}
              onDismissOnboarding={() => {
                setOnboardingDismissed(true);
                localStorage.setItem(ONBOARDING_DISMISSED_KEY, "1");
              }}
              onSelectDate={(d) => setInspectedDate(d)}
              onSelectProject={(project) => {
                setWorkLogFilters({ search: "", project, origin: "all" });
                setWorkLogPage(1);
                setTab("logs");
              }}
              onQuickLog={() => {
                setTab("logs");
                setFocusQuickInputSeq((s) => s + 1);
              }}
              onRunTodayCapture={() => {
                void handleRunDailyCapture(todayStr, false).catch(() => {});
              }}
              onOpenGenerateReport={() => {
                setTab("reports");
                setOpenGenerateModalSeq((s) => s + 1);
              }}
              onGoSources={() => {
                setTab("settings");
                setSettingsSubTab("capture");
              }}
              onGoLlm={() => {
                setTab("settings");
                setSettingsSubTab("llm");
              }}
              onGoGeneralSettings={() => {
                setTab("settings");
                setSettingsSubTab("general");
              }}
            />
          </div>

          <div className={`tab-pane ${tab === "logs" ? "" : "is-hidden"}`}>
            <WorkLogsPage
              items={workLogs}
              meta={workLogMeta}
              projects={projects}
              filters={workLogFilters}
              pageSize={workLogPageSize}
              todayStr={todayStr}
              hasEnabledSources={hasEnabledSources}
              isCapturing={isCapturing}
              focusQuickInputSeq={focusQuickInputSeq}
              targetEditLog={targetEditLog}
              targetCreateDate={targetCreateDate}
              onClearTargetEditLog={() => setTargetEditLog(null)}
              onClearTargetCreateDate={() => setTargetCreateDate(null)}
              onFilterChange={(next) => {
                setWorkLogFilters(next);
                setWorkLogPage(1);
              }}
              onCreate={(payload) =>
                runAction(() => api.createWorkLog(payload).then(() => undefined), "工作记录已保存", {
                  workLogPage: 1
                })
              }
              onUpdate={(id, payload) =>
                runAction(() => api.updateWorkLog(id, payload).then(() => undefined), "工作记录已更新")
              }
              onDelete={(id) => runAction(() => api.deleteWorkLog(id), "工作记录已删除")}
              onRunCapture={async (date, force) => {
                await handleRunDailyCapture(date, force);
              }}
              onPageChange={setWorkLogPage}
              onPageSizeChange={(next) => {
                setWorkLogPageSize(next);
                setWorkLogPage(1);
              }}
              onOpenSettings={() => {
                setTab("settings");
                setSettingsSubTab("llm");
              }}
              onGoCaptureSettings={() => {
                setTab("settings");
                setSettingsSubTab("capture");
              }}
              onAiChatActiveChange={(active) => {
                if (active) {
                  setActiveAiTask({ type: "chat_modify_log", title: "AI 对话分析记录", tab: "logs" });
                } else if (activeAiTask?.type === "chat_modify_log") {
                  setActiveAiTask(null);
                }
              }}
              onConfirm={confirmAction}
              onToast={pushToast}
            />
          </div>

          <div className={`tab-pane ${tab === "reports" ? "" : "is-hidden"}`}>
            <ReportsPage
              reports={reports}
              sentReportIds={sentReportIds}
              templates={templates}
              recipients={recipients}
              selectedId={selectedReportId}
              onSelectId={setSelectedReportId}
              openGenerateModalSeq={openGenerateModalSeq}
              isGenerating={isGeneratingReport}
              generatingTitle={generatingReportTitle}
              stepProgress={activeGenerationTask?.step_progress}
              isCancelling={isCancellingGeneration}
              onCancelGeneration={activeGenerationTask ? handleCancelGeneration : undefined}
              onGenerate={handleGenerateReport}
              onOptimize={async (id, payload) => {
                if (activeAiTask) {
                  pushToast("info", `已有 AI 任务「${activeAiTask.title}」在运行中`);
                  throw new Error("已有 AI 任务运行中");
                }
                setActiveAiTask({ type: "optimize_report", title: "AI 润色报告草稿", tab: "reports" });
                pushToast("info", "正在调用 AI 润色当前报告...");
                try {
                  const res = await api.optimizeReport(id, payload);
                  setActiveAiTask(null);
                  pushToast("success", "AI 润色完成，请在对比弹窗确认");
                  return res.content;
                } catch (err) {
                  setActiveAiTask(null);
                  pushToast("error", err instanceof Error ? err.message : "AI 润色失败");
                  throw err;
                }
              }}
              onSave={async (id, payload, silent) => {
                await api.updateReport(id, payload);
                if (!silent) {
                  pushToast("success", "报告草稿已保存");
                  await refresh();
                } else {
                  setReports((curr) =>
                    curr.map((r) =>
                      r.id === id
                        ? {
                            ...r,
                            title: payload.title ?? r.title,
                            content_markdown: payload.content_markdown ?? r.content_markdown
                          }
                        : r
                    )
                  );
                }
              }}
              onDelete={(id) => {
                if (selectedReportId === id) setSelectedReportId(null);
                return runAction(() => api.deleteReport(id), "报告草稿已删除");
              }}
              onExport={async (id) => {
                try {
                  const path = await api.exportReportDocx(id);
                  if (path) pushToast("success", `DOCX 已导出至 ${path}`);
                } catch (err) {
                  pushToast("error", err instanceof Error ? err.message : "导出 DOCX 失败");
                }
              }}
              onSendEmail={(id, payload) =>
                runAction(() => api.sendReportEmail(id, payload).then(() => undefined), "报告邮件已发送")
              }
              onListEmailDeliveries={(id) => api.listReportEmailDeliveries(id)}
              onConfirm={confirmAction}
              onToast={pushToast}
            />
          </div>

          <div className={`tab-pane ${tab === "templates" ? "" : "is-hidden"}`}>
            <TemplatesPage
              templates={templates}
              onCreate={(payload) =>
                runAction(() => api.createTemplate(payload).then(() => undefined), "新模板已创建")
              }
              onImportExample={async (payload) => {
                if (activeAiTask) {
                  pushToast("info", `已有 AI 任务「${activeAiTask.title}」在运行中`);
                  throw new Error("已有 AI 任务运行中");
                }
                setActiveAiTask({ type: "import_template_example", title: "从示例提炼模板", tab: "templates" });
                pushToast("info", "正在从示例文档提炼可复用模板...");
                try {
                  const res = await api.importTemplateExample(payload);
                  setActiveAiTask(null);
                  pushToast("success", "模板提炼完成，请确认预览后保存");
                  return res.content;
                } catch (err) {
                  setActiveAiTask(null);
                  pushToast("error", err instanceof Error ? err.message : "提炼模板失败");
                  throw err;
                }
              }}
              onOptimize={async (payload) => {
                if (activeAiTask) {
                  pushToast("info", `已有 AI 任务「${activeAiTask.title}」在运行中`);
                  throw new Error("已有 AI 任务运行中");
                }
                setActiveAiTask({ type: "optimize_template", title: "AI 优化模板", tab: "templates" });
                pushToast("info", "正在调用 AI 优化模板...");
                try {
                  const res = await api.optimizeTemplate(payload);
                  setActiveAiTask(null);
                  pushToast("success", "模板优化完成，请在对比弹窗确认");
                  return res.content;
                } catch (err) {
                  setActiveAiTask(null);
                  pushToast("error", err instanceof Error ? err.message : "优化模板失败");
                  throw err;
                }
              }}
              onSave={(id, payload) =>
                runAction(() => api.updateTemplate(id, payload).then(() => undefined), "模板已保存")
              }
              onDelete={(id) => runAction(() => api.deleteTemplate(id), "模板已删除")}
              onConfirm={confirmAction}
              onToast={pushToast}
            />
          </div>

          <div className={`tab-pane ${tab === "settings" ? "" : "is-hidden"}`}>
            <SettingsPage
              activeSubTab={settingsSubTab}
              onChangeSubTab={setSettingsSubTab}
              themePref={themePref}
              onChangeTheme={setThemePref}
              weeklyGoalHours={weeklyGoalHours}
              onChangeWeeklyGoalHours={updateWeeklyGoal}
              setting={llmSetting}
              settings={llmSettings}
              featureBindings={llmFeatureBindings}
              templates={templates}
              emailSetting={emailSetting}
              recipients={recipients}
              reportSchedules={reportSchedules}
              desktopPreferences={desktopPreferences}
              migrationResult={migrationResult}
              activitySources={activitySources}
              activityCandidates={activityCandidates}
              dailyCaptureSettings={dailyCaptureSettings}
              dailyCaptureRuns={dailyCaptureRuns}
              onSaveLlm={(payload) =>
                runAction(
                  () =>
                    (payload.id ? api.updateLlmSetting(payload.id, payload) : api.createLlmSetting(payload)).then(
                      () => undefined
                    ),
                  payload.id ? "AI 模型配置已更新" : "AI 模型配置已添加并生效"
                )
              }
              onApplyLlm={(id) =>
                runAction(() => api.applyLlmSetting(id).then(() => undefined), "已切换主力 AI 模型")
              }
              onDeleteLlm={(id) => runAction(() => api.deleteLlmSetting(id), "AI 模型配置已删除")}
              onUpdateFeatureBinding={(key, id) =>
                runAction(
                  () => api.updateLlmFeatureBinding({ feature_key: key, llm_setting_id: id }).then(() => undefined),
                  "功能专属模型已更新"
                )
              }
              onResetFeatureBindings={() =>
                runAction(() => api.resetLlmFeatureBindings().then(() => undefined), "已重置全部功能跟随主力模型")
              }
              onApplyRecommendedBindings={() =>
                runAction(
                  () => api.applyRecommendedLlmBindings().then(() => undefined),
                  "已按模型能力完成推荐分配"
                )
              }
              onBenchmarkAndRecommendBindings={async () => {
                pushToast("info", "正在并发实测所有已保存模型的连通性与速度...");
                try {
                  const res = await api.benchmarkAndRecommendLlmBindings();
                  setLlmFeatureBindings(res.bindings);
                  pushToast(
                    res.available_count > 0 ? "success" : "error",
                    res.available_count > 0
                      ? `实测完成：${res.available_count} / ${res.tested_count} 可用，已自动分配`
                      : `实测完成：全部 ${res.tested_count} 个模型暂不可用`
                  );
                  await refresh();
                  return res;
                } catch (err) {
                  pushToast("error", err instanceof Error ? err.message : "实测失败");
                  throw err;
                }
              }}
              onSaveReportSchedule={(reportType, payload) =>
                runAction(
                  () => api.updateReportSchedule(reportType, payload).then(() => undefined),
                  `${reportLabels[reportType]}定时计划已保存（${payload.enabled ? "已启用" : "已停用"}）`
                )
              }
              onSaveEmail={(payload) =>
                runAction(() => api.updateEmailSetting(payload).then(() => undefined), "SMTP 设置已保存")
              }
              onTestEmail={(addr) =>
                runAction(() => api.testEmailSetting(addr).then(() => undefined), "测试邮件已发送")
              }
              onCreateRecipient={(payload) =>
                runAction(() => api.createRecipient(payload).then(() => undefined), "收件人已添加")
              }
              onUpdateRecipient={(id, payload) =>
                runAction(() => api.updateRecipient(id, payload).then(() => undefined), "收件人已更新")
              }
              onDeleteRecipient={(id) => runAction(() => api.deleteRecipient(id), "收件人已删除")}
              onCreateActivitySource={(payload) =>
                runAction(() => api.createActivitySource(payload).then(() => undefined), "采集目录已添加")
              }
              onUpdateActivitySource={(id, payload) =>
                runAction(() => api.updateActivitySource(id, payload).then(() => undefined), "采集目录已更新")
              }
              onDeleteActivitySource={(id) => runAction(() => api.deleteActivitySource(id), "采集目录已移除")}
              onSaveDailyCaptureSettings={(payload) =>
                runAction(
                  () => api.updateDailyCaptureSettings(payload).then(() => undefined),
                  payload.enabled ? "每日自动采集已启用" : "每日采集计划已保存"
                )
              }
              onRunDailyCapture={handleRunDailyCapture}
              onSetLaunchAtLogin={async (enabled) => {
                try {
                  const next = await api.setLaunchAtLogin(enabled);
                  setDesktopPreferences(next);
                  pushToast("success", enabled ? "已开启开机自启动" : "已关闭开机自启动");
                } catch (err) {
                  pushToast("error", err instanceof Error ? err.message : "修改开机启动失败");
                }
              }}
              onImportLegacy={async () => {
                try {
                  const res = await api.importLegacyDatabase();
                  if (res) {
                    setMigrationResult(res);
                    pushToast("success", "历史数据库导入完成");
                    await refresh();
                  }
                } catch (err) {
                  pushToast("error", err instanceof Error ? err.message : "导入数据库失败");
                }
              }}
              onConfirm={confirmAction}
            />
          </div>
        </div>
      </section>

      <DayDetailModal
        date={inspectedDate}
        onClose={() => setInspectedDate(null)}
        onEditLog={(log) => {
          setTab("logs");
          setTargetEditLog(log);
          setInspectedDate(null);
        }}
        onCreateForDate={(date) => {
          setTab("logs");
          setTargetCreateDate(date);
          setInspectedDate(null);
        }}
      />

      <CommandPalette isOpen={cmdOpen} onClose={() => setCmdOpen(false)} commands={commands} />

      <ConfirmDialog
        request={confirmRequest}
        onConfirm={() => settleConfirm(true)}
        onCancel={() => settleConfirm(false)}
      />

      <ToastViewport
        toasts={toasts}
        onDismiss={(id) => setToasts((curr) => curr.filter((t) => t.id !== id))}
      />
    </main>
  );
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);
