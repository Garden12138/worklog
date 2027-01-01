import React from "react";
import {
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Clock,
  Cpu,
  Download,
  FolderPlus,
  Mail,
  Monitor,
  Moon,
  Pencil,
  Play,
  Plus,
  Radio,
  Save,
  Settings,
  Sparkles,
  Sun,
  Trash2,
  Users,
  X
} from "lucide-react";

import { api } from "../api";
import { Button } from "../components/Button";
import type { ConfirmRequest } from "../components/ConfirmDialog";
import { LlmSettingModal } from "../components/LlmSettingModal";
import { RecipientMultiSelect } from "../components/RecipientMultiSelect";
import { Select } from "../components/Select";
import {
  llmFeatureMeta,
  providerLabels,
  reportLabels,
  todayShanghai,
  weekdayLabels
} from "../constants";
import type {
  ActivityEvidence,
  ActivitySource,
  ActivitySourceCandidate,
  ActivitySourceType,
  DailyCaptureRun,
  DailyCaptureSettings,
  DesktopPreferences,
  EmailSetting,
  LlmBenchmarkRecommendationResponse,
  LlmFeatureBinding,
  LlmFeatureKey,
  LlmSetting,
  MigrationResult,
  Provider,
  Recipient,
  ReportSchedule,
  ReportType,
  ScheduleWeekday,
  Template,
  ThemePreference
} from "../types";

export type SettingsSubTab = "llm" | "capture" | "mail" | "schedules" | "general";

function sourceLabel(t: ActivitySourceType) {
  return { git: "Git 仓库", codex: "Codex", cursor: "Cursor", antigravity: "Antigravity" }[t];
}

function captureStatusBadge(status: DailyCaptureRun["status"]) {
  switch (status) {
    case "success":
      return { cls: "success", label: "成功" };
    case "partial":
      return { cls: "warning", label: "部分成功" };
    case "failed":
      return { cls: "danger", label: "失败" };
    case "pending":
      return { cls: "accent", label: "执行中" };
    default:
      return { cls: "", label: "无事项" };
  }
}

function formatScheduleDate(value: string) {
  return new Intl.DateTimeFormat("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    weekday: "short",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false
  }).format(new Date(value));
}

export function SettingsPage(props: {
  activeSubTab: SettingsSubTab;
  onChangeSubTab: (tab: SettingsSubTab) => void;
  themePref: ThemePreference;
  onChangeTheme: (pref: ThemePreference) => void;
  weeklyGoalHours: number;
  onChangeWeeklyGoalHours: (hours: number) => void;
  setting: LlmSetting | null;
  settings: LlmSetting[];
  featureBindings: LlmFeatureBinding[];
  templates: Template[];
  emailSetting: EmailSetting | null;
  recipients: Recipient[];
  reportSchedules: ReportSchedule[];
  desktopPreferences: DesktopPreferences | null;
  migrationResult: MigrationResult | null;
  activitySources: ActivitySource[];
  activityCandidates: ActivitySourceCandidate[];
  dailyCaptureSettings: DailyCaptureSettings | null;
  dailyCaptureRuns: DailyCaptureRun[];
  onSaveLlm: (payload: LlmSetting) => Promise<void>;
  onApplyLlm: (id: number) => Promise<void>;
  onDeleteLlm: (id: number) => Promise<void>;
  onUpdateFeatureBinding: (key: LlmFeatureKey, id: number | null) => Promise<void>;
  onResetFeatureBindings: () => Promise<void>;
  onApplyRecommendedBindings: () => Promise<void>;
  onBenchmarkAndRecommendBindings: () => Promise<LlmBenchmarkRecommendationResponse>;
  onSaveReportSchedule: (
    reportType: ReportType,
    payload: Pick<
      ReportSchedule,
      "enabled" | "weekday" | "day_of_month" | "template_id" | "run_time" | "auto_send" | "recipient_ids"
    >
  ) => Promise<void>;
  onSaveEmail: (payload: EmailSetting) => Promise<void>;
  onTestEmail: (address: string) => Promise<void>;
  onCreateRecipient: (payload: Pick<Recipient, "name" | "email" | "is_default">) => Promise<void>;
  onUpdateRecipient: (id: number, payload: Partial<Pick<Recipient, "name" | "email" | "is_default">>) => Promise<void>;
  onDeleteRecipient: (id: number) => Promise<void>;
  onCreateActivitySource: (payload: {
    source_type: ActivitySourceType;
    path: string;
    display_name?: string;
    enabled: boolean;
    discovered: boolean;
  }) => Promise<void>;
  onUpdateActivitySource: (
    id: number,
    payload: {
      source_type: ActivitySourceType;
      path: string;
      display_name: string;
      enabled: boolean;
      discovered: boolean;
    }
  ) => Promise<void>;
  onDeleteActivitySource: (id: number) => Promise<void>;
  onSaveDailyCaptureSettings: (payload: { enabled: boolean; run_time: string }) => Promise<void>;
  onRunDailyCapture: (date: string, forceOverwrite: boolean) => Promise<DailyCaptureRun>;
  onSetLaunchAtLogin: (enabled: boolean) => Promise<void>;
  onImportLegacy: () => Promise<void>;
  onConfirm: (req: ConfirmRequest) => Promise<boolean>;
}) {
  // LLM state
  const [llmModalOpen, setLlmModalOpen] = React.useState(false);
  const [editingLlm, setEditingLlm] = React.useState<LlmSetting | null>(null);
  const [providerFilter, setProviderFilter] = React.useState<Provider | "all">("all");
  const [gatewayStatus, setGatewayStatus] = React.useState("");
  const [gatewayChecking, setGatewayChecking] = React.useState(false);
  const [advancedRoutingOpen, setAdvancedRoutingOpen] = React.useState(false);
  const [isBenchmarking, setIsBenchmarking] = React.useState(false);
  const [benchmarkReport, setBenchmarkReport] = React.useState<LlmBenchmarkRecommendationResponse | null>(null);

  const bindingByFeature = React.useMemo(
    () => new Map(props.featureBindings.map((b) => [b.feature_key, b.llm_setting_id])),
    [props.featureBindings]
  );
  const customRoutingCount = React.useMemo(
    () => props.featureBindings.filter((b) => b.llm_setting_id != null).length,
    [props.featureBindings]
  );

  const providerGroups = React.useMemo(() => {
    const order: Provider[] = ["xcli", "openai", "minimax", "bailian", "openrouter", "nvidia"];
    return order
      .map((p) => {
        const items = props.settings.filter((s) => s.provider === p);
        return { provider: p, label: providerLabels[p], count: items.length, items };
      })
      .filter((g) => g.count > 0);
  }, [props.settings]);

  const visibleSettings = React.useMemo(
    () =>
      providerFilter === "all"
        ? props.settings
        : props.settings.filter((s) => s.provider === providerFilter),
    [props.settings, providerFilter]
  );

  async function checkGateway(id?: number): Promise<string> {
    const targetId = id ?? props.setting?.id;
    if (!targetId || gatewayChecking) return "";
    setGatewayChecking(true);
    setGatewayStatus("");
    try {
      const res = await api.testXcliConnection(targetId);
      const msg = res.agents?.length
        ? `xcli 环境正常 · 可用 Agent：${res.agents.map((a) => `${a.name} (${a.auth})`).join("，")} · 当前路由：${res.model || "自动择优"}`
        : `连接正常：${res.model || "默认路由"}（${res.inference_location}）`;
      setGatewayStatus(msg);
      return msg;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setGatewayStatus(msg);
      return msg;
    } finally {
      setGatewayChecking(false);
    }
  }

  async function removeLlm(item: LlmSetting) {
    if (!item.id || item.is_active) return;
    const ok = await props.onConfirm({
      title: "删除这条 AI 模型配置？",
      description: `确认删除「${providerLabels[item.provider]} / ${item.model || "默认"}」吗？`,
      confirmLabel: "确认删除",
      tone: "danger"
    });
    if (ok) await props.onDeleteLlm(item.id);
  }

  return (
    <div className="settings-page">
      <div className="settings-tabs" role="tablist" aria-label="系统设置分组">
        {(
          [
            ["llm", "AI 模型", <Cpu size={14} key="i" />],
            ["capture", "自动采集", <Radio size={14} key="i" />],
            ["mail", "邮件服务", <Mail size={14} key="i" />],
            ["schedules", "定时报告", <Clock size={14} key="i" />],
            ["general", "通用与数据", <Settings size={14} key="i" />]
          ] as const
        ).map(([id, label, icon]) => (
          <button
            key={id}
            type="button"
            role="tab"
            aria-selected={props.activeSubTab === id}
            className={`settings-tab-btn ${props.activeSubTab === id ? "active" : ""}`}
            onClick={() => props.onChangeSubTab(id)}
          >
            {icon}
            <span>{label}</span>
          </button>
        ))}
      </div>

      <div className="settings-viewport">
        {/* 1. AI Models */}
        {props.activeSubTab === "llm" && (
          <>
            <section className="surface-card settings-section-card">
              <div className="settings-section-head">
                <div>
                  <h2>AI 模型与编排</h2>
                  <p>用于每日轨迹汇总、自然语言改记录、报告生成润色与模板提炼。</p>
                </div>
                <button
                  type="button"
                  className="btn btn-primary btn-sm"
                  onClick={() => {
                    setEditingLlm(null);
                    setLlmModalOpen(true);
                  }}
                >
                  <Plus size={14} />
                  新增模型配置
                </button>
              </div>

              {props.setting ? (
                <div className="llm-hero-box">
                  <div className="llm-hero-top">
                    <div>
                      <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                        <span className="badge accent">
                          {providerLabels[props.setting.provider] || props.setting.provider}
                        </span>
                        <span className="badge success">当前主力生效</span>
                      </div>
                      <h3 className="llm-hero-title">
                        {props.setting.provider === "xcli"
                          ? props.setting.model
                            ? `指定 Agent: ${props.setting.model}`
                            : "xcli v2 自动择优路由"
                          : props.setting.model || "默认模型"}
                      </h3>
                    </div>

                    <div style={{ display: "flex", gap: 8 }}>
                      {props.setting.provider === "xcli" && (
                        <Button
                          variant="secondary"
                          size="sm"
                          loading={gatewayChecking}
                          loadingText="检查中..."
                          icon={<CheckCircle2 size={13} />}
                          onClick={() => void checkGateway(props.setting?.id)}
                        >
                          检查环境
                        </Button>
                      )}
                      <button
                        type="button"
                        className="btn btn-secondary btn-sm"
                        onClick={() => {
                          setEditingLlm(props.setting);
                          setLlmModalOpen(true);
                        }}
                      >
                        <Pencil size={13} />
                        编辑配置
                      </button>
                    </div>
                  </div>

                  <div className="llm-hero-meta">
                    <span>
                      <strong>{props.setting.provider === "xcli" ? "路径：" : "接口："}</strong>
                      <code>{props.setting.base_url}</code>
                    </span>
                    <span className="tabular">
                      <strong>超时：</strong>
                      {props.setting.timeout_seconds}s
                    </span>
                    <span>
                      <strong>密钥：</strong>
                      {props.setting.provider === "xcli"
                        ? "本机免密钥"
                        : props.setting.api_key
                        ? `已加密 (${props.setting.api_key})`
                        : "未配置"}
                    </span>
                  </div>

                  {gatewayStatus && <div className="callout-box">{gatewayStatus}</div>}
                </div>
              ) : (
                <div className="callout-box">
                  尚未配置 AI 模型。点击右上角「新增模型配置」添加本机 xcli 或云端 API Key。
                </div>
              )}

              {/* Saved Configs */}
              {props.settings.length > 0 && (
                <>
                  <div className="filter-pills">
                    <button
                      type="button"
                      className={`filter-pill ${providerFilter === "all" ? "active" : ""}`}
                      onClick={() => setProviderFilter("all")}
                    >
                      全部 ({props.settings.length})
                    </button>
                    {providerGroups.map((g) => (
                      <button
                        key={g.provider}
                        type="button"
                        className={`filter-pill ${providerFilter === g.provider ? "active" : ""}`}
                        onClick={() => setProviderFilter(g.provider)}
                      >
                        {g.label} ({g.count})
                      </button>
                    ))}
                  </div>

                  <div className="cards-grid-3">
                    {visibleSettings.map((item) => (
                      <div key={item.id} className={`item-card ${item.is_active ? "active" : ""}`}>
                        <div className="item-card-top">
                          <span className="badge">{providerLabels[item.provider]}</span>
                          {item.is_active && <span className="badge success">使用中</span>}
                        </div>
                        <strong style={{ fontSize: 13.5 }}>
                          {item.model || (item.provider === "xcli" ? "自动路由" : "默认模型")}
                        </strong>
                        <span className="path-mono">{item.base_url}</span>
                        {item.note && <span className="field-hint">{item.note}</span>}
                        <div className="item-card-actions">
                          {!item.is_active && item.id != null && (
                            <button
                              type="button"
                              className="btn btn-primary btn-sm"
                              onClick={() => void props.onApplyLlm(item.id!)}
                            >
                              设为默认
                            </button>
                          )}
                          <button
                            type="button"
                            className="btn btn-secondary btn-sm"
                            onClick={() => {
                              setEditingLlm(item);
                              setLlmModalOpen(true);
                            }}
                          >
                            编辑
                          </button>
                          {!item.is_active && (
                            <button
                              type="button"
                              className="btn-icon danger"
                              title="删除配置"
                              onClick={() => void removeLlm(item)}
                            >
                              <Trash2 size={14} />
                            </button>
                          )}
                        </div>
                      </div>
                    ))}
                  </div>
                </>
              )}

              {/* Progressive Disclosure: Advanced Per-Feature Model Routing */}
              {props.settings.length > 0 && (
                <div>
                  <button
                    type="button"
                    className="accordion-trigger"
                    aria-expanded={advancedRoutingOpen}
                    onClick={() => setAdvancedRoutingOpen((v) => !v)}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: 8, marginTop: "auto" }}>
                      {advancedRoutingOpen ? <ChevronDown size={15} /> : <ChevronRight size={15} />}
                      <strong>高级：按 AI 功能分流专属模型</strong>
                      <span className="badge">
                        {customRoutingCount > 0 ? `已自定义 ${customRoutingCount} 项` : "全部跟随主力模型"}
                      </span>
                    </div>
                    <span className="field-hint">适合需要区分快模型与强推理模型的高阶用户</span>
                  </button>

                  {advancedRoutingOpen && (
                    <div className="accordion-body">
                      <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                        <button
                          type="button"
                          className="btn btn-secondary btn-sm"
                          disabled={isBenchmarking}
                          onClick={() => void props.onApplyRecommendedBindings()}
                        >
                          <Sparkles size={13} />
                          按能力智能推荐
                        </button>
                        <Button
                          variant="secondary"
                          size="sm"
                          loading={isBenchmarking}
                          loadingText="并发实测中..."
                          icon={<Play size={13} />}
                          onClick={async () => {
                            setIsBenchmarking(true);
                            try {
                              setBenchmarkReport(await props.onBenchmarkAndRecommendBindings());
                            } finally {
                              setIsBenchmarking(false);
                            }
                          }}
                        >
                          实测连通与速度并分配
                        </Button>
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm"
                          disabled={isBenchmarking}
                          onClick={() => void props.onResetFeatureBindings()}
                        >
                          全部重置跟随默认
                        </button>
                      </div>

                      {benchmarkReport && (
                        <div className="benchmark-panel">
                          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                            <strong>
                              实测结果：{benchmarkReport.available_count} / {benchmarkReport.tested_count} 可用
                            </strong>
                            <button
                              type="button"
                              className="btn-icon"
                              onClick={() => setBenchmarkReport(null)}
                            >
                              <X size={14} />
                            </button>
                          </div>
                          {benchmarkReport.results.map((r) => (
                            <div className="benchmark-row" key={r.setting_id}>
                              <div style={{ display: "flex", alignItems: "center", gap: 8, marginTop: "auto" }}>
                                <span className={`badge ${r.available ? "success" : "danger"}`}>
                                  {r.available ? "可用" : "不可用"}
                                </span>
                                <span>{providerLabels[r.provider]}</span>
                                <strong>{r.model}</strong>
                              </div>
                              <div style={{ display: "flex", alignItems: "center", gap: 8, marginTop: "auto" }}>
                                <span className="field-hint">{r.summary}</span>
                                {r.available && <span className="badge accent">{r.overall_score} 分</span>}
                              </div>
                            </div>
                          ))}
                        </div>
                      )}

                      <div className="routing-grid">
                        {llmFeatureMeta.map((feature) => {
                          const boundId = bindingByFeature.get(feature.key) ?? null;
                          const bound =
                            boundId != null ? props.settings.find((s) => s.id === boundId) : null;
                          return (
                            <div className={`routing-card ${bound ? "custom" : ""}`} key={feature.key}>
                              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                                <strong style={{ fontSize: 13 }}>{feature.label}</strong>
                                <span className={`badge ${bound ? "accent" : ""}`}>
                                  {bound ? "专属" : "跟随默认"}
                                </span>
                              </div>
                              <p>{feature.description}</p>
                              <Select
                                size="sm"
                                ariaLabel={`${feature.label} 使用的模型`}
                                value={bound?.id ? String(bound.id) : ""}
                                onChange={(val) =>
                                  void props.onUpdateFeatureBinding(feature.key, val ? Number(val) : null)
                                }
                                options={[{ value: "", label: "跟随主力模型" }]}
                                groups={providerGroups.map((g) => ({
                                  label: g.label,
                                  options: g.items.map((item) => ({
                                    value: String(item.id),
                                    label: `${item.model || "自动路由"}${item.note ? ` — ${item.note}` : ""}`
                                  }))
                                }))}
                              />
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  )}
                </div>
              )}
            </section>

            <LlmSettingModal
              isOpen={llmModalOpen}
              onClose={() => setLlmModalOpen(false)}
              setting={editingLlm}
              onSave={props.onSaveLlm}
              onCheckGateway={checkGateway}
            />
          </>
        )}

        {/* 2. Daily Capture */}
        {props.activeSubTab === "capture" && (
          <DailyCaptureSection
            sources={props.activitySources}
            candidates={props.activityCandidates}
            settings={props.dailyCaptureSettings}
            runs={props.dailyCaptureRuns}
            onCreateSource={props.onCreateActivitySource}
            onUpdateSource={props.onUpdateActivitySource}
            onDeleteSource={props.onDeleteActivitySource}
            onSaveSettings={props.onSaveDailyCaptureSettings}
            onRunCapture={props.onRunDailyCapture}
            onConfirm={props.onConfirm}
          />
        )}

        {/* 3. Mail Service (SMTP + Recipients Unified) */}
        {props.activeSubTab === "mail" && (
          <>
            <EmailSettingsSection
              setting={props.emailSetting}
              onSave={props.onSaveEmail}
              onTest={props.onTestEmail}
            />
            <RecipientsSection
              recipients={props.recipients}
              onCreate={props.onCreateRecipient}
              onUpdate={props.onUpdateRecipient}
              onDelete={props.onDeleteRecipient}
              onConfirm={props.onConfirm}
            />
          </>
        )}

        {/* 4. Report Schedules */}
        {props.activeSubTab === "schedules" && (
          <section className="surface-card settings-section-card">
            <div className="settings-section-head">
              <div>
                <h2>定时报告计划</h2>
                <p>按日报、周报、月报与绩效考核表独立配置定时汇总；错过执行时间时启动后只补生成草稿，不会自动补发邮件。</p>
              </div>
            </div>
            <div className="schedule-grid">
              {props.reportSchedules.map((sch) => (
                <ScheduleCard
                  key={sch.report_type}
                  schedule={sch}
                  templates={props.templates.filter((t) => t.template_type === sch.report_type)}
                  emailSetting={props.emailSetting}
                  recipients={props.recipients}
                  onSave={props.onSaveReportSchedule}
                />
              ))}
            </div>
          </section>
        )}

        {/* 5. General & Data */}
        {props.activeSubTab === "general" && (
          <>
            <section className="surface-card settings-section-card">
              <div className="settings-section-head">
                <div>
                  <h2>外观与工作节奏</h2>
                  <p>自定义桌面端主题外观及概览页每周工时目标。</p>
                </div>
              </div>

              <div className="cards-grid-2">
                <div className="item-card">
                  <strong>外观主题</strong>
                  <span className="field-hint">支持跟随系统自动切换浅色与深色模式，长时间面对屏幕更舒适。</span>
                  <div className="segmented" style={{ alignSelf: "flex-start", marginTop: "auto" }}>
                    {(
                      [
                        ["light", "浅色", <Sun size={13} key="i" />],
                        ["system", "跟随系统", <Monitor size={13} key="i" />],
                        ["dark", "深色", <Moon size={13} key="i" />]
                      ] as const
                    ).map(([val, label, icon]) => (
                      <button
                        key={val}
                        type="button"
                        className={`segmented-btn ${props.themePref === val ? "active" : ""}`}
                        onClick={() => props.onChangeTheme(val)}
                      >
                        {icon}
                        {label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="item-card">
                  <strong>每周工时目标（小时）</strong>
                  <span className="field-hint">用于计算「概览」页本周目标达成率，默认 40 小时。</span>
                  <div style={{ display: "flex", alignItems: "center", gap: 8, marginTop: "auto" }}>
                    <input
                      className="input sm tabular"
                      style={{ width: 100 }}
                      type="number"
                      min={1}
                      max={100}
                      step={1}
                      value={props.weeklyGoalHours}
                      onChange={(e) => {
                        const n = Number(e.target.value);
                        if (n >= 1 && n <= 100) props.onChangeWeeklyGoalHours(n);
                      }}
                    />
                    <span className="field-hint">小时 / 周</span>
                  </div>
                </div>
              </div>
            </section>

            <section className="surface-card settings-section-card">
              <div className="settings-section-head">
                <div>
                  <h2>桌面运行与本地数据</h2>
                  <p>关闭主窗口后 萃纪 · Distill 会驻留系统托盘继续执行定时采集与报告计划。</p>
                </div>
              </div>

              <div className="callout-box">
                <div style={{ fontSize: 12, color: "var(--text-muted)", marginBottom: 4 }}>本地 SQLite 数据库路径</div>
                <div className="path-mono">{props.desktopPreferences?.database_path ?? "正在读取..."}</div>
                {props.migrationResult?.imported && (
                  <div className="field-hint" style={{ marginTop: 4 }}>
                    已从 {props.migrationResult.source_path ?? "旧版本"} 自动完成数据迁移。
                  </div>
                )}
              </div>

              <div className="cards-grid-2">
                <div className="item-card">
                  <strong>开机自启动</strong>
                  <span className="field-hint">登录电脑后自动在后台就绪，保障 18:00 自动采集与定时周报正常触发。</span>
                  <label className="toggle-row" style={{ marginTop: "auto" }}>
                    <input
                      type="checkbox"
                      checked={Boolean(props.desktopPreferences?.launch_at_login)}
                      onChange={(e) => void props.onSetLaunchAtLogin(e.target.checked)}
                    />
                    <span>登录电脑后自动启动 萃纪 · Distill</span>
                  </label>
                </div>

                <div className="item-card">
                  <strong>导入旧版数据库</strong>
                  <span className="field-hint">
                    升级自旧版 Worklog 时会自动继承本地数据库；若需手动导入其他历史 worklog.db 可在此选择。
                  </span>
                  <div style={{ marginTop: "auto" }}>
                    <button
                      type="button"
                      className="btn btn-secondary btn-sm"
                      onClick={() => void props.onImportLegacy()}
                    >
                      <Download size={14} />
                      选择旧版数据库导入
                    </button>
                  </div>
                </div>
              </div>
            </section>
          </>
        )}
      </div>
    </div>
  );
}

/* --- Sub-components inside SettingsPage --- */

function DailyCaptureSection(props: {
  sources: ActivitySource[];
  candidates: ActivitySourceCandidate[];
  settings: DailyCaptureSettings | null;
  runs: DailyCaptureRun[];
  onCreateSource: (payload: {
    source_type: ActivitySourceType;
    path: string;
    display_name?: string;
    enabled: boolean;
    discovered: boolean;
  }) => Promise<void>;
  onUpdateSource: (
    id: number,
    payload: {
      source_type: ActivitySourceType;
      path: string;
      display_name: string;
      enabled: boolean;
      discovered: boolean;
    }
  ) => Promise<void>;
  onDeleteSource: (id: number) => Promise<void>;
  onSaveSettings: (payload: { enabled: boolean; run_time: string }) => Promise<void>;
  onRunCapture: (date: string, forceOverwrite: boolean) => Promise<DailyCaptureRun>;
  onConfirm: (req: ConfirmRequest) => Promise<boolean>;
}) {
  const [form, setForm] = React.useState({
    enabled: props.settings?.enabled ?? false,
    run_time: props.settings?.run_time?.slice(0, 5) ?? "18:00"
  });
  const [scanDate, setScanDate] = React.useState(todayShanghai);
  const [isAdding, setIsAdding] = React.useState<ActivitySourceType | null>(null);
  const [enablingKey, setEnablingKey] = React.useState<string | null>(null);
  const [isSavingPlan, setIsSavingPlan] = React.useState(false);
  const [isScanning, setIsScanning] = React.useState(false);
  const [evidence, setEvidence] = React.useState<ActivityEvidence[]>([]);

  React.useEffect(() => {
    if (props.settings) {
      setForm({ enabled: props.settings.enabled, run_time: props.settings.run_time.slice(0, 5) });
    }
  }, [props.settings?.updated_at]);

  React.useEffect(() => {
    let cancelled = false;
    api
      .listActivityEvidence(scanDate)
      .then((list) => {
        if (!cancelled) setEvidence(list);
      })
      .catch(() => {
        if (!cancelled) setEvidence([]);
      });
    return () => {
      cancelled = true;
    };
  }, [scanDate, props.runs]);

  const unconfigured = props.candidates.filter(
    (c) => !props.sources.some((s) => s.source_type === c.source_type && s.path === c.path)
  );
  const selectedRun = props.runs.find((r) => r.capture_date === scanDate) ?? null;

  async function addDirectories(sourceType: ActivitySourceType) {
    setIsAdding(sourceType);
    try {
      const dirs = await api.chooseActivityDirectories();
      for (const path of dirs) {
        await props.onCreateSource({ source_type: sourceType, path, enabled: true, discovered: false });
      }
    } finally {
      setIsAdding(null);
    }
  }

  async function removeSource(source: ActivitySource) {
    const ok = await props.onConfirm({
      title: "移除采集目录？",
      description: `确认移除「${source.display_name}」吗？此前已生成的工作记录会被保留。`,
      confirmLabel: "移除",
      tone: "danger"
    });
    if (ok) await props.onDeleteSource(source.id);
  }

  async function triggerScan(forceOverwrite: boolean) {
    setIsScanning(true);
    try {
      await props.onRunCapture(scanDate, forceOverwrite);
    } finally {
      setIsScanning(false);
    }
  }

  return (
    <>
      <section className="surface-card settings-section-card">
        <div className="settings-section-head">
          <div>
            <h2>自动采集目录</h2>
            <p>仅读取本人 Git 提交与已完成的 Codex / Cursor / Antigravity 会话摘要，不上传提示词或完整对话（单日证据上限 64 KiB）。</p>
          </div>
          <span className="badge tabular">{props.sources.length} 个来源</span>
        </div>

        {unconfigured.length > 0 && (
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            {unconfigured.map((c) => (
              <div className="source-row" key={`${c.source_type}-${c.path}`}>
                <div className="source-info">
                  <strong>发现本机 {sourceLabel(c.source_type)} 目录</strong>
                  <span className="path-mono">{c.path}</span>
                </div>
                <Button
                  variant="primary"
                  size="sm"
                  loading={enablingKey === `${c.source_type}-${c.path}`}
                  loadingText="启用中..."
                  disabled={enablingKey !== null}
                  onClick={async () => {
                    const key = `${c.source_type}-${c.path}`;
                    setEnablingKey(key);
                    try {
                      await props.onCreateSource({ ...c, enabled: true, discovered: true });
                    } finally {
                      setEnablingKey(null);
                    }
                  }}
                >
                  确认启用
                </Button>
              </div>
            ))}
          </div>
        )}

        {props.sources.length === 0 ? (
          <div className="callout-box">尚未添加采集目录，请先绑定至少一个 Git 仓库或 Agent 目录。</div>
        ) : (
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            {props.sources.map((s) => (
              <div className={`source-row ${s.enabled ? "enabled" : ""}`} key={s.id}>
                <label className="toggle-row">
                  <input
                    type="checkbox"
                    checked={s.enabled}
                    onChange={(e) =>
                      void props.onUpdateSource(s.id, {
                        source_type: s.source_type,
                        path: s.path,
                        display_name: s.display_name,
                        enabled: e.target.checked,
                        discovered: s.discovered
                      })
                    }
                  />
                  <span className="badge">{sourceLabel(s.source_type)}</span>
                </label>
                <div className="source-info">
                  <strong>{s.display_name}</strong>
                  <span className="path-mono">{s.path}</span>
                  {s.last_error && <span className="field-error">{s.last_error}</span>}
                </div>
                <button
                  type="button"
                  className="btn-icon danger"
                  title="移除目录"
                  onClick={() => void removeSource(s)}
                >
                  <Trash2 size={14} />
                </button>
              </div>
            ))}
          </div>
        )}

        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          {(["git", "codex", "cursor", "antigravity"] as ActivitySourceType[]).map((t) => (
            <Button
              key={t}
              variant="secondary"
              size="sm"
              loading={isAdding === t}
              loadingText="添加中..."
              disabled={isAdding !== null}
              icon={<FolderPlus size={14} />}
              onClick={() => void addDirectories(t)}
            >
              {`添加 ${sourceLabel(t)}`}
            </Button>
          ))}
        </div>
      </section>

      <section className="surface-card settings-section-card">
        <div className="settings-section-head">
          <div>
            <h3>每日定时汇总与手动补扫</h3>
            <p>默认北京时间 18:00 汇总当天；下次启动自动补齐近 7 个漏跑日，也可随时指定日期重扫。</p>
          </div>
        </div>

        <form
          style={{ display: "flex", alignItems: "flex-end", gap: 12, flexWrap: "wrap" }}
          onSubmit={async (e) => {
            e.preventDefault();
            setIsSavingPlan(true);
            try {
              await props.onSaveSettings(form);
            } finally {
              setIsSavingPlan(false);
            }
          }}
        >
          <label className="toggle-row" style={{ height: 36 }}>
            <input
              type="checkbox"
              checked={form.enabled}
              onChange={(e) => setForm({ ...form, enabled: e.target.checked })}
            />
            <span>启用每日自动采集</span>
          </label>
          <label className="field" style={{ width: 140 }}>
            <span className="field-label">每日执行时间</span>
            <input
              className="input"
              type="time"
              required
              value={form.run_time}
              onChange={(e) => setForm({ ...form, run_time: e.target.value })}
            />
          </label>
          <Button
            type="submit"
            variant="primary"
            size="sm"
            style={{ height: 36 }}
            loading={isSavingPlan}
            loadingText="保存中..."
            icon={<Save size={14} />}
            disabled={form.enabled && props.sources.every((s) => !s.enabled)}
          >
            保存计划
          </Button>
        </form>

        <span className="field-hint">
          下次执行：{props.settings?.next_run_at ? formatScheduleDate(props.settings.next_run_at) : "未安排"}
          {props.settings?.last_success_at
            ? ` · 最近成功：${new Date(props.settings.last_success_at).toLocaleString("zh-CN")}`
            : ""}
        </span>

        <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap", paddingTop: 6 }}>
          <input
            className="input sm"
            style={{ width: 155 }}
            type="date"
            value={scanDate}
            onChange={(e) => setScanDate(e.target.value)}
          />
          <Button
            variant="secondary"
            size="sm"
            loading={isScanning}
            loadingText="扫描中..."
            icon={<Play size={13} />}
            disabled={props.sources.every((s) => !s.enabled)}
            onClick={() => void triggerScan(false)}
          >
            立即扫描该日
          </Button>
          {selectedRun && selectedRun.pending_evidence_count > 0 && (
            <Button
              variant="danger"
              size="sm"
              loading={isScanning}
              loadingText="合并中..."
              onClick={() => void triggerScan(true)}
            >
              覆盖并合并待处理来源 ({selectedRun.pending_evidence_count})
            </Button>
          )}
        </div>

        {props.runs.length > 0 && (
          <div className="run-chips-grid">
            {props.runs.slice(0, 7).map((run) => {
              const badge = captureStatusBadge(run.status);
              return (
                <button
                  key={run.id}
                  type="button"
                  className={`run-chip-btn ${run.capture_date === scanDate ? "active" : ""}`}
                  onClick={() => setScanDate(run.capture_date)}
                >
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", width: "100%" }}>
                    <strong className="tabular" style={{ fontSize: 12.5 }}>{run.capture_date}</strong>
                    <span className={`badge ${badge.cls}`}>{badge.label}</span>
                  </div>
                  <span className="field-hint tabular">
                    Git {run.git_commit_count} · Agent {run.agent_session_count}
                  </span>
                </button>
              );
            })}
          </div>
        )}

        {selectedRun?.message && (
          <div className={selectedRun.status === "failed" ? "field-error" : "field-hint"}>
            {selectedRun.message}
          </div>
        )}

        {evidence.length > 0 && (
          <div className="evidence-box">
            <strong style={{ fontSize: 12.5 }}>
              {scanDate} 已采集证据摘要（{evidence.length} 条）
            </strong>
            {evidence.map((ev) => (
              <div className="evidence-item" key={ev.id}>
                <span className="evidence-item-meta">
                  {sourceLabel(ev.source_type)} · {ev.project}
                </span>
                <p>{ev.summary}</p>
              </div>
            ))}
          </div>
        )}
      </section>
    </>
  );
}

function EmailSettingsSection(props: {
  setting: EmailSetting | null;
  onSave: (payload: EmailSetting) => Promise<void>;
  onTest: (address: string) => Promise<void>;
}) {
  const [form, setForm] = React.useState<EmailSetting>({
    host: "",
    port: 587,
    security: "starttls",
    username: "",
    password: "",
    sender_address: "",
    sender_name: ""
  });
  const [testAddress, setTestAddress] = React.useState("");
  const [isSavingSmtp, setIsSavingSmtp] = React.useState(false);
  const [isTestingEmail, setIsTestingEmail] = React.useState(false);

  React.useEffect(() => {
    if (props.setting) {
      setForm({ ...props.setting, password: "" });
      setTestAddress(props.setting.sender_address);
    }
  }, [props.setting?.host, props.setting?.port, props.setting?.username, props.setting?.sender_address]);

  return (
    <form
      className="surface-card settings-section-card"
      onSubmit={async (e) => {
        e.preventDefault();
        setIsSavingSmtp(true);
        try {
          await props.onSave({ ...form, sender_name: form.sender_name?.trim() || null });
        } finally {
          setIsSavingSmtp(false);
        }
      }}
    >
      <div className="settings-section-head">
        <div>
          <h2>SMTP 发件邮箱配置</h2>
          <p>密码安全存储在系统钥匙串中，读取仅显示脱敏占位；留空即可保留现有密码。</p>
        </div>
        <Button
          type="submit"
          variant="primary"
          size="sm"
          loading={isSavingSmtp}
          loadingText="保存中..."
          icon={<Save size={14} />}
        >
          保存 SMTP
        </Button>
      </div>

      <div className="drawer-form-grid">
        <label className="field">
          <span className="field-label">SMTP 主机</span>
          <input
            className="input"
            required
            placeholder="smtp.example.com"
            value={form.host}
            onChange={(e) => setForm({ ...form, host: e.target.value })}
          />
        </label>
        <div className="field">
          <span className="field-label">端口与加密</span>
          <div style={{ display: "flex", gap: 8 }}>
            <input
              className="input tabular"
              style={{ width: 96 }}
              required
              type="number"
              min={1}
              max={65535}
              value={form.port}
              onChange={(e) => setForm({ ...form, port: Number(e.target.value) })}
            />
            <Select
              ariaLabel="SMTP 加密方式"
              value={form.security}
              onChange={(val) => setForm({ ...form, security: val as EmailSetting["security"] })}
              options={[
                { value: "starttls", label: "STARTTLS (587)" },
                { value: "ssl", label: "SSL/TLS (465)" }
              ]}
            />
          </div>
        </div>
        <label className="field">
          <span className="field-label">SMTP 用户名</span>
          <input
            className="input"
            required
            value={form.username}
            onChange={(e) => setForm({ ...form, username: e.target.value })}
          />
        </label>
        <label className="field">
          <span className="field-label">应用专用密码</span>
          <input
            className="input"
            type="password"
            placeholder={props.setting?.password ? `已保存 (${props.setting.password})` : "首次保存时必填"}
            value={form.password ?? ""}
            onChange={(e) => setForm({ ...form, password: e.target.value })}
          />
        </label>
        <label className="field">
          <span className="field-label">发件人邮箱</span>
          <input
            className="input"
            required
            type="email"
            value={form.sender_address}
            onChange={(e) => setForm({ ...form, sender_address: e.target.value })}
          />
        </label>
        <label className="field">
          <span className="field-label">发件人显示名（可选）</span>
          <input
            className="input"
            value={form.sender_name ?? ""}
            onChange={(e) => setForm({ ...form, sender_name: e.target.value })}
          />
        </label>
      </div>

      <div style={{ display: "flex", alignItems: "center", gap: 8, paddingTop: 6, borderTop: "1px solid var(--border)" }}>
        <input
          className="input sm"
          style={{ maxWidth: 280 }}
          type="email"
          placeholder="测试收件人邮箱..."
          value={testAddress}
          onChange={(e) => setTestAddress(e.target.value)}
        />
        <Button
          variant="secondary"
          size="sm"
          disabled={!testAddress.trim()}
          loading={isTestingEmail}
          loadingText="发送中..."
          icon={<Mail size={13} />}
          onClick={async () => {
            setIsTestingEmail(true);
            try {
              await props.onTest(testAddress.trim());
            } finally {
              setIsTestingEmail(false);
            }
          }}
        >
          发送测试邮件
        </Button>
      </div>
    </form>
  );
}

function RecipientsSection(props: {
  recipients: Recipient[];
  onCreate: (payload: Pick<Recipient, "name" | "email" | "is_default">) => Promise<void>;
  onUpdate: (id: number, payload: Partial<Pick<Recipient, "name" | "email" | "is_default">>) => Promise<void>;
  onDelete: (id: number) => Promise<void>;
  onConfirm: (req: ConfirmRequest) => Promise<boolean>;
}) {
  const [modalOpen, setModalOpen] = React.useState(false);
  const [editing, setEditing] = React.useState<Recipient | null>(null);
  const [name, setName] = React.useState("");
  const [email, setEmail] = React.useState("");
  const [isDefault, setIsDefault] = React.useState(false);

  function openModal(r: Recipient | null) {
    setEditing(r);
    setName(r?.name ?? "");
    setEmail(r?.email ?? "");
    setIsDefault(r?.is_default ?? false);
    setModalOpen(true);
  }

  async function saveRecipient(e: React.FormEvent) {
    e.preventDefault();
    if (!name.trim() || !email.includes("@")) return;
    if (editing) {
      await props.onUpdate(editing.id, { name: name.trim(), email: email.trim(), is_default: isDefault });
    } else {
      await props.onCreate({ name: name.trim(), email: email.trim(), is_default: isDefault });
    }
    setModalOpen(false);
  }

  return (
    <section className="surface-card settings-section-card">
      <div className="settings-section-head">
        <div>
          <h3>常用收件人通讯录</h3>
          <p>设为默认收件人后，在发送报告或配置定时投递时可一键选中。</p>
        </div>
        <button type="button" className="btn btn-secondary btn-sm" onClick={() => openModal(null)}>
          <Plus size={14} />
          添加收件人
        </button>
      </div>

      {props.recipients.length === 0 ? (
        <div className="callout-box">通讯录为空，点击右上角添加上级或团队成员邮箱。</div>
      ) : (
        <div className="cards-grid-2">
          {props.recipients.map((r) => (
            <div className="recipient-card" key={r.id}>
              <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
                <span className="recipient-avatar">{r.name.slice(0, 1).toUpperCase()}</span>
                <div style={{ minWidth: 0 }}>
                  <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                    <strong>{r.name}</strong>
                    {r.is_default && <span className="badge accent">默认</span>}
                  </div>
                  <div className="field-hint" style={{ overflow: "hidden", textOverflow: "ellipsis" }}>
                    {r.email}
                  </div>
                </div>
              </div>
              <div style={{ display: "flex", alignItems: "center", gap: 4 }}>
                <button
                  type="button"
                  className="btn btn-ghost btn-sm"
                  onClick={() => void props.onUpdate(r.id, { is_default: !r.is_default })}
                >
                  {r.is_default ? "取消默认" : "设为默认"}
                </button>
                <button type="button" className="btn-icon" title="编辑" onClick={() => openModal(r)}>
                  <Pencil size={14} />
                </button>
                <button
                  type="button"
                  className="btn-icon danger"
                  title="删除"
                  onClick={async () => {
                    const ok = await props.onConfirm({
                      title: "删除收件人？",
                      description: `确认从通讯录移除「${r.name} (${r.email})」？`,
                      confirmLabel: "删除",
                      tone: "danger"
                    });
                    if (ok) await props.onDelete(r.id);
                  }}
                >
                  <Trash2 size={14} />
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      {modalOpen && (
        <div className="modal-backdrop" onClick={() => setModalOpen(false)}>
          <form
            className="modal-dialog sm"
            onClick={(e) => e.stopPropagation()}
            onSubmit={(e) => void saveRecipient(e)}
          >
            <div className="modal-header">
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <Users size={16} style={{ color: "var(--accent)" }} />
                <h2>{editing ? "编辑收件人" : "添加收件人"}</h2>
              </div>
              <button type="button" className="btn-icon" onClick={() => setModalOpen(false)}>
                <X size={16} />
              </button>
            </div>
            <div className="modal-body">
              <label className="field">
                <span className="field-label">姓名 / 称呼</span>
                <input
                  className="input"
                  required
                  autoFocus
                  placeholder="例如：张主管"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
              </label>
              <label className="field">
                <span className="field-label">电子邮箱</span>
                <input
                  className="input"
                  required
                  type="email"
                  placeholder="name@example.com"
                  value={email}
                  onChange={(e) => setEmail(e.target.value)}
                />
              </label>
              <label className="toggle-row">
                <input
                  type="checkbox"
                  checked={isDefault}
                  onChange={(e) => setIsDefault(e.target.checked)}
                />
                <span>设为默认收件人</span>
              </label>
            </div>
            <div className="modal-footer">
              <button type="button" className="btn btn-secondary btn-sm" onClick={() => setModalOpen(false)}>
                取消
              </button>
              <button type="submit" className="btn btn-primary btn-sm">
                <Save size={14} />
                保存
              </button>
            </div>
          </form>
        </div>
      )}
    </section>
  );
}

function ScheduleCard(props: {
  schedule: ReportSchedule;
  templates: Template[];
  emailSetting: EmailSetting | null;
  recipients: Recipient[];
  onSave: (
    reportType: ReportType,
    payload: Pick<
      ReportSchedule,
      "enabled" | "weekday" | "day_of_month" | "template_id" | "run_time" | "auto_send" | "recipient_ids"
    >
  ) => Promise<void>;
}) {
  const toForm = React.useCallback(
    (s: ReportSchedule) => ({
      weekday: (s.weekday ?? "fri") as ScheduleWeekday,
      day_of_month: s.day_of_month ?? null,
      template_id: s.template_id ?? null,
      run_time: s.run_time.slice(0, 5),
      auto_send: s.auto_send,
      recipient_ids: [...s.recipient_ids]
    }),
    []
  );
  const [form, setForm] = React.useState(() => toForm(props.schedule));
  const [isToggling, setIsToggling] = React.useState(false);
  const [isSavingSchedule, setIsSavingSchedule] = React.useState(false);

  React.useEffect(() => {
    setForm(toForm(props.schedule));
  }, [props.schedule.updated_at, toForm]);

  const isDaily = props.schedule.report_type === "daily_report";
  const isWeekly = props.schedule.report_type === "weekly_report";
  const isMonthly = !isDaily && !isWeekly;
  const missingSmtp = form.auto_send && !props.emailSetting;
  const missingRecipients = form.auto_send && form.recipient_ids.length === 0;
  const invalid = missingSmtp || missingRecipients;

  function buildPayload(enabled: boolean) {
    return {
      enabled,
      weekday: isWeekly ? form.weekday : null,
      day_of_month: isMonthly ? form.day_of_month : null,
      template_id: form.template_id,
      run_time: form.run_time,
      auto_send: form.auto_send,
      recipient_ids: form.recipient_ids
    };
  }

  return (
    <form
      className={`schedule-card ${props.schedule.enabled ? "enabled" : ""}`}
      onSubmit={async (e) => {
        e.preventDefault();
        if (invalid) return;
        setIsSavingSchedule(true);
        try {
          await props.onSave(props.schedule.report_type, buildPayload(props.schedule.enabled));
        } finally {
          setIsSavingSchedule(false);
        }
      }}
    >
      <div className="schedule-card-head">
        <h3>{reportLabels[props.schedule.report_type]}</h3>
        <Button
          variant={props.schedule.enabled ? "primary" : "secondary"}
          size="sm"
          disabled={invalid || !form.run_time || isSavingSchedule}
          loading={isToggling}
          loadingText="保存中..."
          onClick={async () => {
            setIsToggling(true);
            try {
              await props.onSave(props.schedule.report_type, buildPayload(!props.schedule.enabled));
            } finally {
              setIsToggling(false);
            }
          }}
        >
          {props.schedule.enabled ? "已启用" : "已停用"}
        </Button>
      </div>

      <div className="drawer-form-grid">
        {isDaily ? (
          <div className="field">
            <span className="field-label">频次</span>
            <Select
              size="sm"
              disabled
              ariaLabel="频次"
              value="daily"
              onChange={() => {}}
              options={[{ value: "daily", label: "每日" }]}
            />
          </div>
        ) : isMonthly ? (
          <div className="field">
            <span className="field-label">每月日期</span>
            <Select
              size="sm"
              ariaLabel="每月执行日期"
              value={form.day_of_month != null ? String(form.day_of_month) : "last"}
              onChange={(val) =>
                setForm({
                  ...form,
                  day_of_month: val === "last" ? null : Number(val)
                })
              }
              options={[
                { value: "last", label: "每月最后一天" },
                ...Array.from({ length: 28 }, (_, i) => ({
                  value: String(i + 1),
                  label: `每月 ${i + 1} 日`
                }))
              ]}
            />
          </div>
        ) : (
          <div className="field">
            <span className="field-label">每周日期</span>
            <Select
              size="sm"
              ariaLabel="每周执行日期"
              value={form.weekday}
              onChange={(val) => setForm({ ...form, weekday: val as ScheduleWeekday })}
              options={(Object.keys(weekdayLabels) as ScheduleWeekday[]).map((w) => ({
                value: w,
                label: weekdayLabels[w]
              }))}
            />
          </div>
        )}

        <label className="field">
          <span className="field-label">执行时间</span>
          <input
            className="input sm"
            type="time"
            required
            value={form.run_time}
            onChange={(e) => setForm({ ...form, run_time: e.target.value })}
          />
        </label>
      </div>

      <div className="field">
        <span className="field-label">报告模板</span>
        <Select
          size="sm"
          ariaLabel="报告模板"
          value={form.template_id != null ? String(form.template_id) : ""}
          onChange={(val) => setForm({ ...form, template_id: val ? Number(val) : null })}
          options={[
            { value: "", label: "跟随默认模板" },
            ...props.templates.map((t) => ({ value: String(t.id), label: t.name }))
          ]}
        />
      </div>

      <label className="toggle-row" style={{ fontSize: 12.5 }}>
        <input
          type="checkbox"
          checked={form.auto_send}
          onChange={(e) => setForm({ ...form, auto_send: e.target.checked })}
        />
        <span>生成后自动发送邮件</span>
      </label>

      {form.auto_send && (
        <RecipientMultiSelect
          recipients={props.recipients}
          selectedIds={form.recipient_ids}
          onChange={(ids) => setForm((prev) => ({ ...prev, recipient_ids: ids }))}
          placeholder="选择自动投递收件人..."
        />
      )}

      {missingSmtp && <span className="field-error">请先在「邮件服务」中保存 SMTP 配置。</span>}
      {missingRecipients && <span className="field-error">自动发送至少需要选择一位收件人。</span>}

      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", paddingTop: 6, borderTop: "1px solid var(--border-subtle)" }}>
        <span className="field-hint tabular">
          下次：{props.schedule.enabled && props.schedule.next_run_at ? formatScheduleDate(props.schedule.next_run_at) : "未安排"}
        </span>
        <Button
          type="submit"
          variant="secondary"
          size="sm"
          disabled={invalid || !form.run_time || isToggling}
          loading={isSavingSchedule}
          loadingText="保存中..."
          icon={<Save size={13} />}
        >
          保存
        </Button>
      </div>
    </form>
  );
}
