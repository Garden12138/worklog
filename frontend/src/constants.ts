import type { LlmFeatureKey, Priority, Provider, ReportType, ScheduleWeekday } from "./types";

export type AppTab = "overview" | "logs" | "reports" | "templates" | "settings";

export const APP_NAME_CN = "萃纪";
export const APP_NAME_EN = "Distill";
export const APP_TAGLINE = "工作记忆与汇报";

export const reportLabels: Record<ReportType, string> = {
  daily_report: "日报",
  weekly_report: "周报",
  monthly_report: "月报",
  performance_review: "绩效考核表"
};

export const priorityLabels: Record<Priority, string> = {
  low: "低优",
  medium: "中优",
  high: "高优",
  urgent: "紧急"
};

export const weekdayLabels: Record<ScheduleWeekday, string> = {
  mon: "周一",
  tue: "周二",
  wed: "周三",
  thu: "周四",
  fri: "周五",
  sat: "周六",
  sun: "周日"
};

export const providerLabels: Record<Provider, string> = {
  xcli: "xcli v2 本机编排",
  openai: "OpenAI",
  nvidia: "NVIDIA",
  openrouter: "OpenRouter",
  minimax: "MiniMax",
  bailian: "阿里云百炼"
};

export const providerDefaults: Record<Provider, { base_url: string; model: string; timeout_seconds: number }> = {
  xcli: { base_url: "xcli", model: "", timeout_seconds: 180 },
  openai: { base_url: "https://api.openai.com/v1", model: "gpt-4.1-mini", timeout_seconds: 60 },
  nvidia: { base_url: "https://integrate.api.nvidia.com/v1", model: "meta/llama-3.1-70b-instruct", timeout_seconds: 180 },
  openrouter: { base_url: "https://openrouter.ai/api/v1", model: "openai/gpt-4.1-mini", timeout_seconds: 60 },
  minimax: { base_url: "https://api.minimax.cn/v1", model: "MiniMax-M3", timeout_seconds: 180 },
  bailian: { base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1", model: "qwen-plus", timeout_seconds: 60 }
};

export const llmFeatureMeta: Array<{
  key: LlmFeatureKey;
  label: string;
  shortLabel: string;
  description: string;
}> = [
  {
    key: "daily_capture",
    label: "每日活动自动汇总",
    shortLabel: "每日采集",
    description: "从 Git 提交与 Agent 会话提炼每日结构化工作记录"
  },
  {
    key: "chat_modify_log",
    label: "对话修改工作记录",
    shortLabel: "对话改记录",
    description: "高频实时对话解析修改指令，侧重低延迟与严谨 JSON"
  },
  {
    key: "daily_report",
    label: "日报生成",
    shortLabel: "日报",
    description: "汇总当日记录生成简洁中文日报，侧重响应速度"
  },
  {
    key: "weekly_report",
    label: "周报生成",
    shortLabel: "周报",
    description: "按模板拆解整周事项，侧重业务归纳与模板遵循"
  },
  {
    key: "monthly_report",
    label: "月报生成",
    shortLabel: "月报",
    description: "汇总整月工作记录，侧重长上下文与宏观提炼"
  },
  {
    key: "performance_review",
    label: "绩效考核表生成",
    shortLabel: "绩效考核",
    description: "整月指标拆解、考核标准与表格输出，侧重强推理与长文"
  },
  {
    key: "optimize_report",
    label: "报告 AI 优化",
    shortLabel: "报告优化",
    description: "对已有草稿进行汇报润色、扩写或精简"
  },
  {
    key: "template_ai",
    label: "模板导入与优化",
    shortLabel: "模板 AI",
    description: "从示例提取或修改 Markdown + Jinja 模板，侧重格式精准"
  }
];

export const templateVariables: Array<{ token: string; label: string; insert: string }> = [
  { token: "title", label: "报告标题", insert: "{{ title }}" },
  { token: "period_start", label: "开始日期", insert: "{{ period_start }}" },
  { token: "period_end", label: "结束日期", insert: "{{ period_end }}" },
  { token: "ai_content", label: "AI 汇总正文", insert: "{{ ai_content }}" },
  { token: "work_items", label: "工作条目列表", insert: "{{ work_items }}" },
  { token: "highlights", label: "核心成果", insert: "{{ highlights }}" },
  { token: "blockers", label: "风险与阻塞", insert: "{{ blockers }}" },
  { token: "next_steps", label: "下阶段计划", insert: "{{ next_steps }}" },
  { token: "generated_at", label: "生成时间", insert: "{{ generated_at }}" },
  { token: "summary", label: "总结别名", insert: "{{ summary }}" },
  { token: "report_type", label: "报告类型", insert: "{{ report_type }}" }
];

export function todayShanghai(): string {
  const parts = new Intl.DateTimeFormat("en-US", {
    timeZone: "Asia/Shanghai",
    year: "numeric",
    month: "2-digit",
    day: "2-digit"
  }).formatToParts(new Date());
  const value = Object.fromEntries(parts.map((part) => [part.type, part.value]));
  return `${value.year}-${value.month}-${value.day}`;
}

export function formatWeekdayZh(dateStr: string): string {
  const d = new Date(`${dateStr}T00:00:00`);
  if (Number.isNaN(d.getTime())) return "";
  return ["周日", "周一", "周二", "周三", "周四", "周五", "周六"][d.getDay()] ?? "";
}

export function isMacOS(): boolean {
  if (typeof navigator === "undefined") return false;
  return /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent);
}
