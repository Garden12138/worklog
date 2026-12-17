import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";

import type {
  ActivityEvidence,
  ActivitySource,
  ActivitySourceCandidate,
  ActivitySourceType,
  DailyCaptureRun,
  DailyCaptureSettings,
  DesktopPreferences,
  EmailSetting,
  GenerateResponse,
  GenerationTaskStatus,
  LlmBenchmarkRecommendationResponse,
  LlmFeatureBinding,
  LlmFeatureKey,
  LlmSetting,
  MigrationResult,
  MonthWorkLogActivity,
  PaginatedWorkLogs,
  Provider,
  ProviderModelOption,
  Recipient,
  Report,
  ReportEmailDelivery,
  ReportOptimizeResponse,
  ReportSchedule,
  ReportType,
  Template,
  TemplateImportExampleResponse,
  TemplateOptimizeResponse,
  TemplatePreviewResponse,
  WorkLog,
  ChatMessage,
  WorkLogDialogueResponse,
  WorkReportSummary,
  XcliConnectionInfo
} from "./types";

function asError(error: unknown): Error {
  if (error instanceof Error) {
    return error;
  }
  if (typeof error === "object" && error && "message" in error) {
    return new Error(String((error as { message: unknown }).message));
  }
  return new Error(typeof error === "string" ? error : JSON.stringify(error));
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw asError(error);
  }
}

export const api = {
  listWorkLogs: (
    page = 1,
    pageSize = 20,
    filters?: { search?: string; project?: string; origin?: string }
  ) =>
    call<PaginatedWorkLogs>("list_work_logs", {
      page,
      pageSize,
      search: filters?.search?.trim() || null,
      project: filters?.project?.trim() || null,
      origin: filters?.origin && filters.origin !== "all" ? filters.origin : null
    }),
  listWorkLogProjects: () => call<string[]>("list_work_log_projects"),
  listWorkLogsByDate: (date: string) =>
    call<WorkLog[]>("list_work_logs_by_date", { date }),
  getMonthWorkLogDates: (month: string) =>
    call<string[]>("get_month_work_log_dates", { month }),
  getMonthWorkLogActivity: (month: string) =>
    call<MonthWorkLogActivity[]>("get_month_work_log_activity", { month }),
  getWorkReportSummary: (anchorDate?: string) =>
    call<WorkReportSummary>("get_work_report_summary", { anchorDate: anchorDate ?? null }),
  createWorkLog: (payload: Partial<WorkLog>) =>
    call<WorkLog>("create_work_log", { payload }),
  updateWorkLog: (id: number, payload: Partial<WorkLog>) =>
    call<WorkLog>("update_work_log", { id, payload }),
  deleteWorkLog: (id: number) => call<void>("delete_work_log", { id }),
  chatModifyWorkLog: (payload: {
    messages: ChatMessage[];
    current_editing_id?: number | null;
    target_log_id?: number | null;
    target_log_ids?: number[] | null;
  }) => call<WorkLogDialogueResponse>("chat_modify_work_log", { payload }),

  listTemplates: (templateType?: ReportType) =>
    call<Template[]>("list_templates", { templateType: templateType ?? null }),
  createTemplate: (payload: Partial<Template>) =>
    call<Template>("create_template", { payload }),
  importTemplateExample: (payload: { template_type: ReportType; example_content: string }) =>
    call<TemplateImportExampleResponse>("import_template_example", { payload }),
  optimizeTemplate: (payload: { template_type: ReportType; content: string; optimization_request: string }) =>
    call<TemplateOptimizeResponse>("optimize_template", { payload }),
  previewTemplateSample: (payload: { template_type: ReportType; content: string }) =>
    call<TemplatePreviewResponse>("preview_template_sample", { payload }),
  updateTemplate: (id: number, payload: Partial<Template>) =>
    call<Template>("update_template", { id, payload }),
  deleteTemplate: (id: number) => call<void>("delete_template", { id }),

  listReports: () => call<Report[]>("list_reports"),
  listSentReportIds: () => call<number[]>("list_sent_report_ids"),
  listActiveGenerations: () => call<string[]>("list_active_generations"),
  updateReport: (id: number, payload: Partial<Report>) =>
    call<Report>("update_report", { id, payload }),
  optimizeReport: (id: number, payload: { content: string; optimization_request: string }) =>
    call<ReportOptimizeResponse>("optimize_report", { id, payload }),
  deleteReport: (id: number) => call<void>("delete_report", { id }),
  generateReport: (payload: {
    report_type: ReportType;
    anchor_date?: string;
    period_start?: string;
    period_end?: string;
    template_id?: number;
    overwrite?: boolean;
  }) => call<GenerateResponse>("generate_report", { payload }),
  startReportGeneration: (payload: {
    report_type: ReportType;
    anchor_date?: string;
    period_start?: string;
    period_end?: string;
    template_id?: number;
    overwrite?: boolean;
  }) => call<GenerationTaskStatus>("start_report_generation", { payload }),
  getActiveGenerationTask: () => call<GenerationTaskStatus | null>("get_active_generation_task"),
  cancelGenerationTask: (taskId: number) => call<void>("cancel_generation_task", { taskId }),
  recoverGenerationTask: (taskId: number) => call<GenerationTaskStatus>("recover_generation_task", { taskId }),
  exportReportDocx: async (reportId: number) => {
    const path = await save({
      defaultPath: `distill-report-${reportId}.docx`,
      filters: [{ name: "Word Document", extensions: ["docx"] }]
    });
    if (!path) {
      return null;
    }
    return call<string>("export_report_docx", { reportId, path });
  },
  listReportEmailDeliveries: (reportId: number) =>
    call<ReportEmailDelivery[]>("list_report_email_deliveries", { reportId }),
  sendReportEmail: (reportId: number, payload: {
    recipient_ids: number[];
    additional_recipients: string[];
    subject: string;
  }) => call<ReportEmailDelivery>("send_report_email", { reportId, payload }),

  listReportSchedules: () => call<ReportSchedule[]>("list_report_schedules"),
  updateReportSchedule: (
    reportType: ReportType,
    payload: Pick<ReportSchedule, "enabled" | "weekday" | "day_of_month" | "template_id" | "run_time" | "auto_send" | "recipient_ids">
  ) => call<ReportSchedule>("update_report_schedule", { reportType, payload }),

  getLlmSetting: () => call<LlmSetting | null>("get_llm_setting"),
  listLlmSettings: () => call<LlmSetting[]>("list_llm_settings"),
  listLlmFeatureBindings: () => call<LlmFeatureBinding[]>("list_llm_feature_bindings"),
  updateLlmFeatureBinding: (payload: { feature_key: LlmFeatureKey; llm_setting_id: number | null }) =>
    call<LlmFeatureBinding>("update_llm_feature_binding", { payload }),
  resetLlmFeatureBindings: () => call<LlmFeatureBinding[]>("reset_llm_feature_bindings"),
  applyRecommendedLlmBindings: () => call<LlmFeatureBinding[]>("apply_recommended_llm_bindings"),
  benchmarkAndRecommendLlmBindings: () =>
    call<LlmBenchmarkRecommendationResponse>("benchmark_and_recommend_llm_bindings"),
  listProviderModels: (payload: {
    setting_id?: number;
    provider: Provider;
    base_url?: string;
    api_key?: string;
    extra_headers?: Record<string, string>;
  }) => call<ProviderModelOption[]>("list_provider_models", { payload }),
  testXcliConnection: (id: number) => call<XcliConnectionInfo>("test_xcli_connection", { id }),
  createLlmSetting: (payload: LlmSetting) =>
    call<LlmSetting>("create_llm_setting", { payload }),
  updateLlmSetting: (id: number, payload: LlmSetting) =>
    call<LlmSetting>("update_llm_setting", { id, payload }),
  applyLlmSetting: (id: number) => call<LlmSetting>("apply_llm_setting", { id }),
  deleteLlmSetting: (id: number) => call<void>("delete_llm_setting", { id }),

  getEmailSetting: () => call<EmailSetting | null>("get_email_setting"),
  updateEmailSetting: (payload: EmailSetting) =>
    call<EmailSetting>("update_email_setting", { payload }),
  testEmailSetting: async (recipientEmail: string) => ({
    sent: await call<boolean>("send_email_test", { recipientEmail })
  }),

  listRecipients: () => call<Recipient[]>("list_recipients"),
  createRecipient: (payload: Pick<Recipient, "name" | "email" | "is_default">) =>
    call<Recipient>("create_recipient", { payload }),
  updateRecipient: (id: number, payload: Partial<Pick<Recipient, "name" | "email" | "is_default">>) =>
    call<Recipient>("update_recipient", { id, payload }),
  deleteRecipient: (id: number) => call<void>("delete_recipient", { id }),

  listActivitySources: () => call<ActivitySource[]>("list_activity_sources"),
  discoverActivitySources: () => call<ActivitySourceCandidate[]>("discover_activity_sources"),
  createActivitySource: (payload: {
    source_type: ActivitySourceType;
    path: string;
    display_name?: string;
    enabled: boolean;
    discovered: boolean;
  }) => call<ActivitySource>("create_activity_source", { payload }),
  updateActivitySource: (id: number, payload: {
    source_type: ActivitySourceType;
    path: string;
    display_name: string;
    enabled: boolean;
    discovered: boolean;
  }) => call<ActivitySource>("update_activity_source", { id, payload }),
  deleteActivitySource: (id: number) => call<void>("delete_activity_source", { id }),
  getDailyCaptureSettings: () => call<DailyCaptureSettings>("get_daily_capture_settings"),
  updateDailyCaptureSettings: (payload: { enabled: boolean; run_time: string }) =>
    call<DailyCaptureSettings>("update_daily_capture_settings", { payload }),
  listDailyCaptureRuns: (limit = 14) =>
    call<DailyCaptureRun[]>("list_daily_capture_runs", { limit }),
  listActivityEvidence: (date: string) =>
    call<ActivityEvidence[]>("list_activity_evidence", { date }),
  runDailyCapture: (date: string, forceOverwrite = false) =>
    call<DailyCaptureRun>("run_daily_capture", { date, forceOverwrite }),
  chooseActivityDirectories: async () => {
    const selected = await open({ multiple: true, directory: true });
    if (!selected) {
      return [];
    }
    return Array.isArray(selected) ? selected : [selected];
  },

  chooseFile: async (options?: { title?: string }) => {
    const selected = await open({
      multiple: false,
      directory: false,
      title: options?.title
    });
    return typeof selected === "string" ? selected : null;
  },

  getDesktopPreferences: () => call<DesktopPreferences>("get_desktop_preferences"),
  setLaunchAtLogin: (enabled: boolean) =>
    call<DesktopPreferences>("set_launch_at_login", { enabled }),
  getStartupMigration: () => call<MigrationResult>("get_startup_migration"),
  importLegacyDatabase: async () => {
    const path = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "SQLite Database", extensions: ["db", "sqlite", "sqlite3"] }]
    });
    if (!path) {
      return null;
    }
    return call<MigrationResult>("import_legacy_database", { path });
  }
};
