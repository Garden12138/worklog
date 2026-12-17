import React from "react";
import {
  CalendarDays,
  FileText,
  LayoutDashboard,
  LoaderCircle,
  Monitor,
  Moon,
  NotebookTabs,
  Search,
  Settings,
  Sun
} from "lucide-react";

import {
  APP_NAME_CN,
  APP_NAME_EN,
  APP_TAGLINE,
  isMacOS,
  providerLabels,
  type AppTab
} from "../constants";
import type { LlmSetting, ThemePreference } from "../types";
import { BrandMark } from "./BrandMark";

export interface SidebarProps {
  tab: AppTab;
  onSelectTab: (tab: AppTab) => void;
  appVersion: string;
  logCount: number;
  reportCount: number;
  templateCount: number;
  llmSetting: LlmSetting | null;
  activeAiTask: { type: string; title: string; tab: AppTab } | null;
  themePref: ThemePreference;
  onChangeTheme: (pref: ThemePreference) => void;
  onOpenCommandPalette: () => void;
  onOpenLlmSettings: () => void;
}

export function Sidebar(props: SidebarProps) {
  const mac = isMacOS();
  const cmdHint = mac ? "⌘K" : "Ctrl K";

  const navItems: Array<{
    id: AppTab;
    label: string;
    icon: React.ReactNode;
    count?: number;
  }> = [
    { id: "overview", label: "概览", icon: <LayoutDashboard size={16} /> },
    { id: "logs", label: "每日记录", icon: <CalendarDays size={16} />, count: props.logCount },
    { id: "reports", label: "报告草稿", icon: <FileText size={16} />, count: props.reportCount },
    { id: "templates", label: "模板管理", icon: <NotebookTabs size={16} />, count: props.templateCount },
    { id: "settings", label: "系统设置", icon: <Settings size={16} /> }
  ];

  return (
    <aside className="sidebar">
      <div className="sidebar-drag-spacer" data-tauri-drag-region />

      <div className="brand" data-tauri-drag-region>
        <BrandMark size={32} />
        <div className="brand-meta">
          <div className="brand-name-row">
            <span className="brand-cn">{APP_NAME_CN}</span>
            <span className="brand-en">{APP_NAME_EN}</span>
          </div>
          <div className="brand-sub-row">
            <span className="brand-tagline">{APP_TAGLINE}</span>
            <span className="brand-version">v{props.appVersion}</span>
          </div>
        </div>
      </div>

      <button
        type="button"
        className="sidebar-search-btn"
        onClick={props.onOpenCommandPalette}
        title="打开快捷命令面板"
      >
        <span className="sidebar-search-left">
          <Search size={13} />
          <span>快捷命令...</span>
        </span>
        <span className="kbd">{cmdHint}</span>
      </button>

      <nav className="sidebar-nav" aria-label="主导航">
        <div className="nav-group-label">工作空间</div>
        {navItems.slice(0, 4).map((item) => {
          const isRunning = props.activeAiTask?.tab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              className={`nav-item ${props.tab === item.id ? "active" : ""}`}
              aria-current={props.tab === item.id ? "page" : undefined}
              onClick={() => props.onSelectTab(item.id)}
            >
              {item.icon}
              <span className="nav-item-label">{item.label}</span>
              {isRunning ? (
                <span className="nav-item-badge is-running" title={props.activeAiTask?.title}>
                  <LoaderCircle className="spin" size={12} />
                </span>
              ) : item.count !== undefined && item.count > 0 ? (
                <span className="nav-item-badge">{item.count}</span>
              ) : null}
            </button>
          );
        })}

        <div className="nav-group-label">配置</div>
        {navItems.slice(4).map((item) => {
          const isRunning = props.activeAiTask?.tab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              className={`nav-item ${props.tab === item.id ? "active" : ""}`}
              aria-current={props.tab === item.id ? "page" : undefined}
              onClick={() => props.onSelectTab(item.id)}
            >
              {item.icon}
              <span className="nav-item-label">{item.label}</span>
              {isRunning && (
                <span className="nav-item-badge is-running" title={props.activeAiTask?.title}>
                  <LoaderCircle className="spin" size={12} />
                </span>
              )}
            </button>
          );
        })}
      </nav>

      {props.activeAiTask && (
        <button
          type="button"
          className="sidebar-task-card"
          onClick={() => props.onSelectTab(props.activeAiTask!.tab)}
          title={props.activeAiTask.title}
        >
          <LoaderCircle className="spin" size={14} />
          <span>{props.activeAiTask.title}</span>
        </button>
      )}

      <div className="sidebar-footer">
        <button
          type="button"
          className="sidebar-model-btn"
          onClick={props.onOpenLlmSettings}
          title={
            props.llmSetting
              ? `当前模型：${providerLabels[props.llmSetting.provider] || props.llmSetting.provider} / ${props.llmSetting.model || "自动路由"}`
              : "点击配置 AI 模型"
          }
        >
          <span className={`status-dot ${props.llmSetting ? "online" : "offline"}`} />
          <span className="sidebar-model-label">
            {props.llmSetting
              ? `${providerLabels[props.llmSetting.provider] || props.llmSetting.provider}${props.llmSetting.model ? ` · ${props.llmSetting.model}` : ""}`
              : "未配置 AI 模型"}
          </span>
        </button>

        <div className="sidebar-footer-row">
          <div className="theme-segmented" role="group" aria-label="外观主题">
            <button
              type="button"
              className={`theme-seg-btn ${props.themePref === "light" ? "active" : ""}`}
              onClick={() => props.onChangeTheme("light")}
              title="浅色外观"
            >
              <Sun size={13} />
            </button>
            <button
              type="button"
              className={`theme-seg-btn ${props.themePref === "system" ? "active" : ""}`}
              onClick={() => props.onChangeTheme("system")}
              title="跟随系统外观"
            >
              <Monitor size={13} />
            </button>
            <button
              type="button"
              className={`theme-seg-btn ${props.themePref === "dark" ? "active" : ""}`}
              onClick={() => props.onChangeTheme("dark")}
              title="深色外观"
            >
              <Moon size={13} />
            </button>
          </div>
        </div>
      </div>
    </aside>
  );
}
