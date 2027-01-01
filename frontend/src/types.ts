export type ReportType = "daily_report" | "weekly_report" | "monthly_report" | "performance_review";
export type Priority = "low" | "medium" | "high" | "urgent";
export type Provider = "xcli" | "openai" | "nvidia" | "openrouter" | "minimax" | "bailian";
export type ActivitySourceType = "git" | "codex" | "cursor" | "antigravity";
export type EmailSecurity = "starttls" | "ssl";
export type EmailDeliveryStatus = "pending" | "sent" | "failed";
export type ScheduleWeekday = "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun";

export interface WorkLog {
  id: number;
  work_date: string;
  start_date: string;
  end_date: string;
  project: string;
  task: string;
  progress: string;
  result?: string | null;
  blockers?: string | null;
  hours?: number | null;
  priority: Priority;
  notes?: string | null;
  origin: "manual" | "auto";
  auto_capture_date?: string | null;
  manually_edited: boolean;
  git_commit_count: number;
  agent_session_count: number;
  pending_evidence_count: number;
  created_at: string;
  updated_at: string;
}

export interface PaginatedWorkLogs {
  items: WorkLog[];
  total: number;
  page: number;
  page_size: number;
  total_pages: number;
}

export interface ChatMessage {
  role: "user" | "assistant" | "system";
  content: string;
}

export interface FieldChange {
  field: string;
  label: string;
  old_value?: string | null;
  new_value?: string | null;
}

export interface WorkLogModificationAction {
  log_id: number;
  original: Partial<WorkLog>;
  updated: Partial<WorkLog>;
  changes_summary: FieldChange[];
}

export interface WorkLogDialogueResponse {
  reply: string;
  action?: WorkLogModificationAction | null;
  actions: WorkLogModificationAction[];
  used_llm: boolean;
}

export interface Template {
  id: number;
  name: string;
  template_type: ReportType;
  content: string;
  is_default: boolean;
  created_at: string;
  updated_at: string;
}

export interface TemplateImportExampleResponse {
  template_type: ReportType;
  content: string;
  used_llm: boolean;
}

export interface TemplateOptimizeResponse {
  template_type: ReportType;
  content: string;
  used_llm: boolean;
}

export interface ReportOptimizeResponse {
  report_id: number;
  content: string;
  used_llm: boolean;
}

export interface Report {
  id: number;
  report_type: ReportType;
  title: string;
  period_start: string;
  period_end: string;
  template_id?: number | null;
  content_markdown: string;
  status: string;
  source_log_ids: number[];
  generated_at?: string | null;
  edited_at?: string | null;
  created_at: string;
  updated_at: string;
}

export interface LlmSetting {
  id?: number;
  provider: Provider;
  base_url: string;
  model: string;
  api_key?: string | null;
  extra_headers: Record<string, string>;
  timeout_seconds: number;
  note?: string;
  is_active?: boolean;
  created_at?: string;
  updated_at?: string;
}

export interface ProviderModelOption {
  id: string;
  tag: string;
  is_free: boolean;
}

export type LlmFeatureKey =
  | "daily_capture"
  | "chat_modify_log"
  | "daily_report"
  | "weekly_report"
  | "monthly_report"
  | "performance_review"
  | "optimize_report"
  | "template_ai";

export interface LlmFeatureBinding {
  feature_key: LlmFeatureKey;
  llm_setting_id: number | null;
  updated_at: string;
}

export interface LlmModelBenchmarkItem {
  setting_id: number;
  provider: Provider;
  model: string;
  available: boolean;
  json_ok: boolean;
  json_latency_ms?: number | null;
  json_error?: string | null;
  report_ok: boolean;
  report_latency_ms?: number | null;
  report_error?: string | null;
  format_score: number;
  overall_score: number;
  summary: string;
}

export interface LlmBenchmarkRecommendationResponse {
  results: LlmModelBenchmarkItem[];
  bindings: LlmFeatureBinding[];
  tested_count: number;
  available_count: number;
}

export interface EmailSetting {
  host: string;
  port: number;
  security: EmailSecurity;
  username: string;
  password?: string | null;
  sender_address: string;
  sender_name?: string | null;
}

export interface Recipient {
  id: number;
  name: string;
  email: string;
  is_default: boolean;
  created_at: string;
  updated_at: string;
}

export interface ReportSchedule {
  id: number;
  report_type: ReportType;
  enabled: boolean;
  weekday?: ScheduleWeekday | null;
  day_of_month?: number | null;
  template_id?: number | null;
  run_time: string;
  auto_send: boolean;
  recipient_ids: number[];
  next_run_at?: string | null;
  created_at: string;
  updated_at: string;
}

export interface DeliveryRecipient {
  name?: string | null;
  email: string;
}

export interface ReportEmailDelivery {
  id: number;
  report_id: number;
  subject: string;
  recipients: DeliveryRecipient[];
  status: EmailDeliveryStatus;
  error_message?: string | null;
  sent_at?: string | null;
  created_at: string;
  updated_at: string;
}

export interface GenerateResponse {
  report: Report;
  task_id: number;
  used_llm: boolean;
}

export interface GenerationTaskStatus {
  id: number;
  report_type: ReportType;
  period_start: string;
  period_end: string;
  status: string;
  message?: string | null;
  report_id?: number | null;
  xcli_task_id?: string | null;
  last_seq: number;
  step_progress?: string | null;
  title?: string | null;
}

export interface XcliAgentInfo {
  name: string;
  installed: boolean;
  path: string;
  version: string;
  auth: string;
  available: boolean;
  cooldown_until: string;
  strengths?: Record<string, number>;
}

export interface XcliConnectionInfo {
  model: string;
  inference_location: string;
  agents: XcliAgentInfo[];
  summary: string;
}

export interface DesktopPreferences {
  launch_at_login: boolean;
  database_path: string;
  legacy_database_path?: string | null;
  migrated_at?: string | null;
}

export interface MigrationResult {
  imported: boolean;
  source_path?: string | null;
  database_path: string;
  message: string;
}

export interface ActivitySource {
  id: number;
  source_type: ActivitySourceType;
  path: string;
  display_name: string;
  enabled: boolean;
  discovered: boolean;
  last_scanned_at?: string | null;
  last_error?: string | null;
  created_at: string;
  updated_at: string;
}

export interface ActivitySourceCandidate {
  source_type: ActivitySourceType;
  path: string;
  display_name: string;
}

export interface DailyCaptureSettings {
  enabled: boolean;
  run_time: string;
  timezone: string;
  lookback_days: number;
  last_success_at?: string | null;
  next_run_at?: string | null;
  created_at: string;
  updated_at: string;
}

export interface DailyCaptureRun {
  id: number;
  capture_date: string;
  status: "pending" | "success" | "partial" | "failed" | "skipped";
  work_log_id?: number | null;
  used_llm: boolean;
  source_count: number;
  failed_source_count: number;
  git_commit_count: number;
  agent_session_count: number;
  pending_evidence_count: number;
  message?: string | null;
  started_at: string;
  completed_at?: string | null;
  created_at: string;
  updated_at: string;
}

export interface ActivityEvidence {
  id: number;
  activity_date: string;
  source_id: number;
  source_type: ActivitySourceType;
  source_key: string;
  project: string;
  summary: string;
  occurred_at: string;
  metadata_json: string;
  created_at: string;
  updated_at: string;
}

export interface DailyWorkStat {
  date: string;
  day_name: string;
  total_hours: number;
  task_count: number;
  is_today: boolean;
}

export interface ProjectHourStat {
  project: string;
  hours: number;
  percentage: number;
  count: number;
}

export interface GitCommitBreakdown {
  total: number;
  features: number;
  fixes: number;
  optimizations: number;
  others: number;
}

export interface AgentSessionStat {
  agent: string;
  session_count: number;
  duration_hours: number;
  formatted_duration: string;
}

export interface WorkReportSummary {
  week_total_hours: number;
  week_avg_hours: number;
  active_days: number;
  total_tasks: number;
  daily_stats: DailyWorkStat[];
  top_projects: ProjectHourStat[];
  git_commits?: GitCommitBreakdown;
  agent_sessions?: number;
  agent_total_hours?: number;
  agent_stats?: AgentSessionStat[];
}

export interface MonthWorkLogActivity {
  date: string;
  count: number;
  total_hours: number;
}

export interface TemplatePreviewResponse {
  rendered_markdown: string;
}

export type ThemePreference = "system" | "light" | "dark";
export type ResolvedTheme = "light" | "dark";
