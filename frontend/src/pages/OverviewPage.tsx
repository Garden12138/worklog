import React from "react";
import {
  Activity,
  Bot,
  CalendarDays,
  ChevronLeft,
  ChevronRight,
  Clock,
  Code2,
  FileText,
  Flame,
  FolderKanban,
  GitCommit,
  Plus,
  Radio,
  Target,
  TrendingUp
} from "lucide-react";

import { api } from "../api";
import { Button } from "../components/Button";
import { OnboardingBanner } from "../components/OnboardingBanner";
import type { DailyWorkStat, MonthWorkLogActivity, WorkReportSummary } from "../types";

interface CalendarCell {
  dateStr: string;
  dayNumber: number;
  isCurrentMonth: boolean;
  isToday: boolean;
}

function buildMonthGrid(year: number, month: number, todayStr: string): CalendarCell[] {
  const firstDay = new Date(year, month - 1, 1);
  const daysInMonth = new Date(year, month, 0).getDate();
  const startDow = (firstDay.getDay() + 6) % 7;
  const prevMonthDays = new Date(year, month - 1, 0).getDate();
  const cells: CalendarCell[] = [];

  for (let i = startDow - 1; i >= 0; i--) {
    const day = prevMonthDays - i;
    const pm = month === 1 ? 12 : month - 1;
    const py = month === 1 ? year - 1 : year;
    const dateStr = `${py}-${String(pm).padStart(2, "0")}-${String(day).padStart(2, "0")}`;
    cells.push({ dateStr, dayNumber: day, isCurrentMonth: false, isToday: dateStr === todayStr });
  }
  for (let day = 1; day <= daysInMonth; day++) {
    const dateStr = `${year}-${String(month).padStart(2, "0")}-${String(day).padStart(2, "0")}`;
    cells.push({ dateStr, dayNumber: day, isCurrentMonth: true, isToday: dateStr === todayStr });
  }
  const rem = (7 - (cells.length % 7)) % 7;
  for (let day = 1; day <= rem; day++) {
    const nm = month === 12 ? 1 : month + 1;
    const ny = month === 12 ? year + 1 : year;
    const dateStr = `${ny}-${String(nm).padStart(2, "0")}-${String(day).padStart(2, "0")}`;
    cells.push({ dateStr, dayNumber: day, isCurrentMonth: false, isToday: dateStr === todayStr });
  }
  return cells;
}

function heatLevel(hours: number): number {
  if (hours <= 0) return 0;
  if (hours < 4) return 1;
  if (hours < 6.5) return 2;
  if (hours < 8.5) return 3;
  return 4;
}

export function OverviewPage(props: {
  todayStr: string;
  refreshSeq: number;
  weeklyGoalHours: number;
  hasSources: boolean;
  hasEnabledSources: boolean;
  hasLlm: boolean;
  hasLogs: boolean;
  showOnboarding: boolean;
  isCapturing: boolean;
  onDismissOnboarding: () => void;
  onSelectDate: (date: string) => void;
  onSelectProject: (project: string) => void;
  onQuickLog: () => void;
  onRunTodayCapture: () => void;
  onOpenGenerateReport: () => void;
  onGoSources: () => void;
  onGoLlm: () => void;
  onGoGeneralSettings: () => void;
}) {
  const [summary, setSummary] = React.useState<WorkReportSummary | null>(null);
  const [hoveredIdx, setHoveredIdx] = React.useState<number | null>(null);

  const [viewYear, setViewYear] = React.useState(() => Number(props.todayStr.split("-")[0]) || 2026);
  const [viewMonth, setViewMonth] = React.useState(() => Number(props.todayStr.split("-")[1]) || 1);
  const [monthActivity, setMonthActivity] = React.useState<Map<string, MonthWorkLogActivity>>(new Map());

  React.useEffect(() => {
    let cancelled = false;
    api
      .getWorkReportSummary(props.todayStr)
      .then((data) => {
        if (!cancelled) setSummary(data);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [props.todayStr, props.refreshSeq]);

  React.useEffect(() => {
    let cancelled = false;
    const monthStr = `${viewYear}-${String(viewMonth).padStart(2, "0")}`;
    api
      .getMonthWorkLogActivity(monthStr)
      .then((list) => {
        if (!cancelled) {
          setMonthActivity(new Map(list.map((item) => [item.date, item])));
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [viewYear, viewMonth, props.refreshSeq]);

  const todayParts = props.todayStr.split("-");
  const todayYear = Number(todayParts[0]) || 2026;
  const todayMonth = Number(todayParts[1]) || 1;
  const isOtherMonth = viewYear !== todayYear || viewMonth !== todayMonth;

  const calendarCells = React.useMemo(
    () => buildMonthGrid(viewYear, viewMonth, props.todayStr),
    [viewYear, viewMonth, props.todayStr]
  );

  const stats = summary?.daily_stats ?? [];
  const maxHours = Math.max(...stats.map((s) => s.total_hours), 8);
  const bestDay = React.useMemo(
    () =>
      stats.reduce<DailyWorkStat | null>((best, curr) => {
        if (curr.total_hours <= 0) return best;
        if (!best || curr.total_hours > best.total_hours) return curr;
        return best;
      }, null),
    [stats]
  );

  const goal = Math.max(props.weeklyGoalHours, 1);
  const weekTotal = summary?.week_total_hours ?? 0;
  const goalPct = Math.min(Math.round((weekTotal / goal) * 100), 100);

  // Smooth SVG spline chart
  const svgW = 560;
  const svgH = 160;
  const padX = 28;
  const padTop = 18;
  const padBottom = 16;
  const usableW = svgW - padX * 2;
  const usableH = svgH - padTop - padBottom;
  const baseY = svgH - padBottom;

  const points = stats.map((s, i) => ({
    x: padX + (stats.length > 1 ? (i * usableW) / (stats.length - 1) : usableW / 2),
    y: padTop + (1 - s.total_hours / maxHours) * usableH,
    stat: s
  }));

  const { linePath, areaPath } = React.useMemo(() => {
    if (points.length === 0) return { linePath: "", areaPath: "" };
    if (points.length === 1) {
      return {
        linePath: `M ${points[0].x} ${points[0].y}`,
        areaPath: `M ${points[0].x} ${points[0].y} L ${points[0].x} ${baseY} Z`
      };
    }
    let d = `M ${points[0].x.toFixed(1)} ${points[0].y.toFixed(1)}`;
    for (let i = 0; i < points.length - 1; i++) {
      const p0 = points[i === 0 ? 0 : i - 1];
      const p1 = points[i];
      const p2 = points[i + 1];
      const p3 = points[i + 2 >= points.length ? i + 1 : i + 2];
      const cp1x = p1.x + (p2.x - p0.x) / 6;
      const cp1y = Math.min(baseY, Math.max(padTop, p1.y + (p2.y - p0.y) / 6));
      const cp2x = p2.x - (p3.x - p1.x) / 6;
      const cp2y = Math.min(baseY, Math.max(padTop, p2.y - (p3.y - p1.y) / 6));
      d += ` C ${cp1x.toFixed(1)} ${cp1y.toFixed(1)}, ${cp2x.toFixed(1)} ${cp2y.toFixed(1)}, ${p2.x.toFixed(1)} ${p2.y.toFixed(1)}`;
    }
    const last = points[points.length - 1];
    const first = points[0];
    return {
      linePath: d,
      areaPath: `${d} L ${last.x.toFixed(1)} ${baseY} L ${first.x.toFixed(1)} ${baseY} Z`
    };
  }, [points, baseY]);

  const commits = summary?.git_commits;
  const commitTotal = commits?.total ?? 0;

  return (
    <div className="overview-scroll">
      {props.showOnboarding && (
        <OnboardingBanner
          hasSources={props.hasSources}
          hasLlm={props.hasLlm}
          hasLogs={props.hasLogs}
          onGoSources={props.onGoSources}
          onGoLlm={props.onGoLlm}
          onGoQuickLog={props.onQuickLog}
          onDismiss={props.onDismissOnboarding}
        />
      )}

      <section className="surface-card overview-hero">
        <div className="overview-hero-copy">
          <h2>本周工作全景</h2>
          <p>自动沉淀 Git 提交与 AI Agent 协作轨迹，随时凝练成清晰可交付的周月报。</p>
        </div>
        <div className="overview-hero-actions">
          <button type="button" className="btn btn-secondary btn-sm" onClick={props.onQuickLog}>
            <Plus size={14} />
            快速记一笔
          </button>
          <Button
            variant="secondary"
            size="sm"
            loading={props.isCapturing}
            loadingText="采集中..."
            icon={<Radio size={14} />}
            onClick={props.hasEnabledSources ? props.onRunTodayCapture : props.onGoSources}
            title={props.hasEnabledSources ? "立即扫描并汇总今日 Git 与 Agent 活动" : "前往配置自动采集目录"}
          >
            {props.hasEnabledSources ? "采集今日动态" : "配置自动采集"}
          </Button>
          <button type="button" className="btn btn-primary btn-sm" onClick={props.onOpenGenerateReport}>
            <FileText size={14} />
            生成报告草稿
          </button>
        </div>
      </section>

      <section className="kpi-grid" aria-label="本周核心指标">
        <div className="surface-card kpi-card">
          <div className="kpi-card-top">
            <span>本周工时</span>
            <button
              type="button"
              className="btn btn-ghost btn-sm"
              style={{ height: 22, padding: "0 6px", fontSize: 11.5 }}
              onClick={props.onGoGeneralSettings}
              title="点击修改每周目标工时"
            >
              <Target size={12} />
              目标 {goal}h
            </button>
          </div>
          <div className="kpi-value-row">
            <span className="kpi-value">{weekTotal.toFixed(1)}h</span>
            <span className={`badge ${goalPct >= 100 ? "success" : "accent"}`}>{goalPct}%</span>
          </div>
          <div className="goal-track">
            <div className={`goal-fill ${goalPct >= 100 ? "complete" : ""}`} style={{ width: `${goalPct}%` }} />
          </div>
        </div>

        <div className="surface-card kpi-card">
          <div className="kpi-card-top">
            <span>日均产出</span>
            <Flame size={14} />
          </div>
          <div className="kpi-value-row">
            <span className="kpi-value">{(summary?.week_avg_hours ?? 0).toFixed(1)}h</span>
            <span className="kpi-sub tabular">活跃 {summary?.active_days ?? 0} / 7 天</span>
          </div>
          <span className="kpi-sub">
            {bestDay ? `峰值：${bestDay.day_name} (${bestDay.total_hours}h)` : "记录后展示本周峰值"}
          </span>
        </div>

        <div className="surface-card kpi-card">
          <div className="kpi-card-top">
            <span>本周事项</span>
            <Activity size={14} />
          </div>
          <div className="kpi-value-row">
            <span className="kpi-value">{summary?.total_tasks ?? 0}</span>
            <span className="kpi-sub">条工作记录</span>
          </div>
          <span className="kpi-sub tabular">
            Git 提交 {commitTotal} 次
          </span>
        </div>

        <div className="surface-card kpi-card">
          <div className="kpi-card-top">
            <span>AI Agent 协作</span>
            <Bot size={14} style={{ color: "var(--purple)" }} />
          </div>
          <div className="kpi-value-row">
            <span className="kpi-value" style={{ color: "var(--purple)" }}>
              {(summary?.agent_total_hours ?? 0).toFixed(1)}h
            </span>
            <span className="kpi-sub tabular">{summary?.agent_sessions ?? 0} 次会话</span>
          </div>
          <span className="kpi-sub">
            {summary?.agent_stats?.length
              ? summary.agent_stats.map((a) => `${a.agent} ${a.formatted_duration}`).join(" · ")
              : "Codex / Cursor / Antigravity 会话自动统计"}
          </span>
        </div>
      </section>

      <section className="overview-bento">
        <div className="surface-card overview-card">
          <div className="card-head">
            <h3>
              <CalendarDays size={15} style={{ color: "var(--accent)" }} />
              月度工作热力日历
            </h3>
            <div className="cal-nav">
              {isOtherMonth && (
                <button
                  type="button"
                  className="btn btn-ghost btn-sm"
                  style={{ height: 26, padding: "0 8px" }}
                  onClick={() => {
                    setViewYear(todayYear);
                    setViewMonth(todayMonth);
                  }}
                >
                  回本月
                </button>
              )}
              <button
                type="button"
                className="btn-icon"
                style={{ width: 26, height: 26 }}
                aria-label="上个月"
                onClick={() => {
                  if (viewMonth === 1) {
                    setViewYear((y) => y - 1);
                    setViewMonth(12);
                  } else {
                    setViewMonth((m) => m - 1);
                  }
                }}
              >
                <ChevronLeft size={14} />
              </button>
              <span className="cal-month-label">
                {viewYear} 年 {viewMonth} 月
              </span>
              <button
                type="button"
                className="btn-icon"
                style={{ width: 26, height: 26 }}
                aria-label="下个月"
                onClick={() => {
                  if (viewMonth === 12) {
                    setViewYear((y) => y + 1);
                    setViewMonth(1);
                  } else {
                    setViewMonth((m) => m + 1);
                  }
                }}
              >
                <ChevronRight size={14} />
              </button>
            </div>
          </div>

          <div className="cal-weekdays">
            <span>一</span>
            <span>二</span>
            <span>三</span>
            <span>四</span>
            <span>五</span>
            <span>六</span>
            <span>日</span>
          </div>

          <div className="cal-grid">
            {calendarCells.map((cell) => {
              const info = monthActivity.get(cell.dateStr);
              const hrs = info?.total_hours ?? 0;
              const lvl = cell.isCurrentMonth ? heatLevel(hrs) : 0;
              return (
                <button
                  key={cell.dateStr}
                  type="button"
                  className={`cal-cell ${cell.isCurrentMonth ? "" : "out-month"} ${
                    lvl > 0 ? `heat-${lvl}` : ""
                  } ${cell.isToday ? "is-today" : ""}`}
                  onClick={() => props.onSelectDate(cell.dateStr)}
                  title={
                    info
                      ? `${cell.dateStr}：${info.count} 条记录 · ${info.total_hours.toFixed(1)}h（点击查看）`
                      : `${cell.dateStr}：点击查看或补记`
                  }
                >
                  <span className="cal-day-num">{cell.dayNumber}</span>
                  {cell.isCurrentMonth && hrs > 0 && (
                    <span className="cal-day-hours">{hrs.toFixed(hrs % 1 === 0 ? 0 : 1)}h</span>
                  )}
                </button>
              );
            })}
          </div>

          <div className="cal-legend">
            <span>点击任意日期查看当日详情或补记</span>
            <div className="cal-legend-swatches">
              <span>少</span>
              {[0, 1, 2, 3, 4].map((lv) => (
                <span key={lv} className="cal-swatch" style={{ background: `var(--heat-${lv})` }} />
              ))}
              <span>多</span>
            </div>
          </div>
        </div>

        <div className="surface-card overview-card">
          <div className="card-head">
            <h3>
              <TrendingUp size={15} style={{ color: "var(--accent)" }} />
              本周工时趋势
            </h3>
            <span className="card-head-sub tabular">
              {hoveredIdx !== null && stats[hoveredIdx]
                ? `${stats[hoveredIdx].day_name} (${stats[hoveredIdx].date}) · ${stats[hoveredIdx].total_hours}h · ${stats[hoveredIdx].task_count} 条`
                : "悬停或点击节点查看对应日期"}
            </span>
          </div>

          <div className="trend-chart-wrap">
            {stats.length === 0 || stats.every((s) => s.total_hours === 0) ? (
              <div className="trend-empty-overlay">
                记录或自动采集本周工作后，将在这里呈现每日工时趋势曲线
              </div>
            ) : null}
            <svg className="trend-svg" viewBox={`0 0 ${svgW} ${svgH}`} preserveAspectRatio="none">
              <defs>
                <linearGradient id="overviewTrendArea" x1="0" y1="0" x2="0" y2="1">
                  <stop offset="0%" stopColor="var(--accent)" stopOpacity="0.22" />
                  <stop offset="100%" stopColor="var(--accent)" stopOpacity="0" />
                </linearGradient>
              </defs>

              {[0.25, 0.5, 0.75, 1].map((ratio) => {
                const y = padTop + ratio * usableH;
                return (
                  <line
                    key={ratio}
                    x1={padX}
                    y1={y}
                    x2={svgW - padX}
                    y2={y}
                    stroke="var(--border)"
                    strokeWidth="1"
                    strokeDasharray={ratio === 1 ? undefined : "3 4"}
                  />
                );
              })}

              {areaPath && <path d={areaPath} fill="url(#overviewTrendArea)" />}
              {linePath && (
                <path
                  d={linePath}
                  fill="none"
                  stroke="var(--accent)"
                  strokeWidth="2.5"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              )}

              {points.map((p, idx) => {
                const isHover = hoveredIdx === idx;
                return (
                  <g
                    key={p.stat.date}
                    style={{ cursor: "pointer" }}
                    onMouseEnter={() => setHoveredIdx(idx)}
                    onMouseLeave={() => setHoveredIdx(null)}
                    onClick={() => props.onSelectDate(p.stat.date)}
                  >
                    <circle cx={p.x} cy={p.y} r="14" fill="transparent" />
                    <circle
                      cx={p.x}
                      cy={p.y}
                      r={isHover ? 5.5 : p.stat.is_today ? 4.5 : 3.5}
                      fill={isHover || p.stat.is_today ? "var(--accent)" : "var(--bg-surface)"}
                      stroke="var(--accent)"
                      strokeWidth="2.2"
                    />
                  </g>
                );
              })}
            </svg>
          </div>

          <div className="trend-days-row">
            {stats.map((s, idx) => (
              <button
                key={s.date}
                type="button"
                className={`trend-day-btn ${s.is_today ? "is-today" : ""} ${hoveredIdx === idx ? "hovered" : ""}`}
                onMouseEnter={() => setHoveredIdx(idx)}
                onMouseLeave={() => setHoveredIdx(null)}
                onClick={() => props.onSelectDate(s.date)}
              >
                <span>{s.day_name}</span>
                <span className="trend-day-hours">{s.total_hours > 0 ? `${s.total_hours}h` : "—"}</span>
              </button>
            ))}
          </div>
        </div>
      </section>

      <section className="overview-bottom-grid">
        <div className="surface-card overview-card">
          <div className="card-head">
            <h3>
              <FolderKanban size={15} style={{ color: "var(--accent)" }} />
              本周项目投入分布
            </h3>
            <span className="card-head-sub">点击项目可筛选对应工作记录</span>
          </div>

          {!summary?.top_projects?.length ? (
            <div className="empty-block" style={{ padding: "24px 12px" }}>
              <p>本周暂无项目工时统计，新增或采集工作记录后将自动聚合。</p>
            </div>
          ) : (
            <div className="project-list">
              {summary.top_projects.slice(0, 6).map((item) => (
                <button
                  key={item.project}
                  type="button"
                  className="project-row-btn"
                  onClick={() => props.onSelectProject(item.project)}
                >
                  <div className="project-row-head">
                    <span className="project-row-name">{item.project}</span>
                    <span className="project-row-val">
                      {item.hours.toFixed(1)}h · {item.percentage.toFixed(0)}%
                    </span>
                  </div>
                  <div className="project-bar-track">
                    <div
                      className="project-bar-fill"
                      style={{ width: `${Math.min(item.percentage, 100)}%` }}
                    />
                  </div>
                </button>
              ))}
            </div>
          )}
        </div>

        <div className="surface-card overview-card">
          <div className="card-head">
            <h3>
              <Code2 size={15} style={{ color: "var(--accent)" }} />
              研发提交与 AI 协作明细
            </h3>
            <div style={{ display: "flex", gap: 6 }}>
              <span className="badge">
                <GitCommit size={12} />
                {commitTotal} 次提交
              </span>
              <span className="badge purple">
                <Clock size={12} />
                {(summary?.agent_total_hours ?? 0).toFixed(1)}h AI
              </span>
            </div>
          </div>

          {commitTotal > 0 ? (
            <>
              <div className="commit-seg-bar" aria-label="提交类型占比">
                {(commits?.features ?? 0) > 0 && (
                  <div
                    className="commit-seg feat"
                    style={{ width: `${((commits!.features / commitTotal) * 100).toFixed(1)}%` }}
                  />
                )}
                {(commits?.fixes ?? 0) > 0 && (
                  <div
                    className="commit-seg fix"
                    style={{ width: `${((commits!.fixes / commitTotal) * 100).toFixed(1)}%` }}
                  />
                )}
                {(commits?.optimizations ?? 0) > 0 && (
                  <div
                    className="commit-seg opt"
                    style={{ width: `${((commits!.optimizations / commitTotal) * 100).toFixed(1)}%` }}
                  />
                )}
                {(commits?.others ?? 0) > 0 && (
                  <div
                    className="commit-seg other"
                    style={{ width: `${((commits!.others / commitTotal) * 100).toFixed(1)}%` }}
                  />
                )}
              </div>

              <div className="commit-grid">
                <div className="commit-chip">
                  <span className="commit-chip-left">
                    <span className="dot-sm feat" />
                    功能新增
                  </span>
                  <strong className="tabular">{commits?.features ?? 0}</strong>
                </div>
                <div className="commit-chip">
                  <span className="commit-chip-left">
                    <span className="dot-sm fix" />
                    缺陷修复
                  </span>
                  <strong className="tabular">{commits?.fixes ?? 0}</strong>
                </div>
                <div className="commit-chip">
                  <span className="commit-chip-left">
                    <span className="dot-sm opt" />
                    重构优化
                  </span>
                  <strong className="tabular">{commits?.optimizations ?? 0}</strong>
                </div>
                <div className="commit-chip">
                  <span className="commit-chip-left">
                    <span className="dot-sm other" />
                    其他提交
                  </span>
                  <strong className="tabular">{commits?.others ?? 0}</strong>
                </div>
              </div>
            </>
          ) : (
            <div className="callout-box">本周暂无自动采集的 Git 代码提交统计。</div>
          )}

          {summary?.agent_stats && summary.agent_stats.length > 0 && (
            <div className="agent-stat-list">
              {summary.agent_stats.map((s) => {
                const lower = s.agent.toLowerCase();
                const dotClass = lower.includes("cursor")
                  ? "cursor"
                  : lower.includes("codex")
                  ? "codex"
                  : lower.includes("antigravity")
                  ? "antigravity"
                  : "agent-default";
                return (
                  <div className="agent-stat-row" key={s.agent}>
                    <span className="agent-stat-left">
                      <span className={`dot-sm ${dotClass}`} />
                      {s.agent}
                    </span>
                    <span className="agent-stat-right">
                      <span className="agent-stat-dur">{s.formatted_duration || `${s.duration_hours}h`}</span>
                      <span className="agent-stat-sessions">{s.session_count} 次会话</span>
                    </span>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </section>
    </div>
  );
}
