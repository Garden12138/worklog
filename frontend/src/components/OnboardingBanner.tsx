import React from "react";
import { Check, X } from "lucide-react";
import { BrandMark } from "./BrandMark";

export function OnboardingBanner(props: {
  hasSources: boolean;
  hasLlm: boolean;
  hasLogs: boolean;
  onGoSources: () => void;
  onGoLlm: () => void;
  onGoQuickLog: () => void;
  onDismiss: () => void;
}) {
  const doneCount = [props.hasSources, props.hasLlm, props.hasLogs].filter(Boolean).length;
  if (doneCount === 3) return null;

  return (
    <section className="onboarding-card" aria-label="快速上手引导">
      <div className="onboarding-head">
        <div className="onboarding-head-left">
          <BrandMark size={28} />
          <div>
            <h3>欢迎使用 萃纪 · Distill（已完成 {doneCount} / 3）</h3>
            <p>只需简单 3 步，即可自动汇聚每日工作轨迹并一键生成周报与月报。</p>
          </div>
        </div>
        <button
          type="button"
          className="btn-icon"
          title="暂不显示"
          aria-label="收起新手引导"
          onClick={props.onDismiss}
        >
          <X size={16} />
        </button>
      </div>

      <div className="onboarding-steps">
        <button
          type="button"
          className={`onboarding-step ${props.hasSources ? "done" : ""}`}
          onClick={props.onGoSources}
        >
          <span className="onboarding-step-num">
            {props.hasSources ? <Check size={13} /> : "1"}
          </span>
          <div className="onboarding-step-copy">
            <strong>连接工作轨迹源</strong>
            <span>绑定 Git 仓库或确认本机 Codex / Cursor 目录，自动沉淀产出</span>
          </div>
        </button>

        <button
          type="button"
          className={`onboarding-step ${props.hasLlm ? "done" : ""}`}
          onClick={props.onGoLlm}
        >
          <span className="onboarding-step-num">
            {props.hasLlm ? <Check size={13} /> : "2"}
          </span>
          <div className="onboarding-step-copy">
            <strong>配置主力 AI 模型</strong>
            <span>支持 xcli 本机编排及 OpenAI、MiniMax、百炼等主流模型</span>
          </div>
        </button>

        <button
          type="button"
          className={`onboarding-step ${props.hasLogs ? "done" : ""}`}
          onClick={props.onGoQuickLog}
        >
          <span className="onboarding-step-num">
            {props.hasLogs ? <Check size={13} /> : "3"}
          </span>
          <div className="onboarding-step-copy">
            <strong>记下或采集第一条记录</strong>
            <span>随手快记一句话，或立即扫描今日提交，随时生成专业报告</span>
          </div>
        </button>
      </div>
    </section>
  );
}
