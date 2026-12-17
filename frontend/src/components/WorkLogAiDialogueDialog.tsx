import React from "react";
import {
  Check,
  ChevronDown,
  LoaderCircle,
  Pencil,
  RotateCcw,
  Send,
  Settings,
  Sparkles,
  Square,
  X
} from "lucide-react";

import { api } from "../api";
import type { ChatMessage, WorkLog, WorkLogModificationAction } from "../types";

interface DialogueMessageItem {
  id: string;
  role: "user" | "assistant";
  content: string;
  actions?: WorkLogModificationAction[];
  appliedMap?: Record<number, boolean>;
  undoneMap?: Record<number, boolean>;
}

function buildWelcomeMessage(selectedIds: number[]): DialogueMessageItem {
  if (selectedIds.length > 0) {
    return {
      id: "welcome",
      role: "assistant",
      content: `已选中 ${selectedIds.length} 条目标记录，请直接告诉我如何调整（例如润色进展、修改工时、补充结果或清理阻塞）。`
    };
  }
  return {
    id: "welcome",
    role: "assistant",
    content: "你好！请描述想修改哪条工作记录以及具体调整要求，支持单条或批量修改。"
  };
}

export function WorkLogAiDialogueDialog(props: {
  isOpen: boolean;
  onClose: () => void;
  items: WorkLog[];
  initialSelectedIds?: number[];
  onApplyModification: (logId: number, payload: Partial<WorkLog>) => Promise<void>;
  onLoadIntoForm: (payload: Partial<WorkLog>, logId: number) => void;
  onOpenSettings?: () => void;
  onAiChatActiveChange?: (active: boolean) => void;
  onToast: (tone: "success" | "error" | "info", text: string) => void;
}) {
  const initialIds = React.useMemo(
    () => (props.initialSelectedIds ?? []).filter((id) => props.items.some((item) => item.id === id)),
    [props.initialSelectedIds, props.items]
  );

  const [selectedLogIds, setSelectedLogIds] = React.useState<number[]>(initialIds);
  const [selectorOpen, setSelectorOpen] = React.useState(false);
  const [autoApply, setAutoApply] = React.useState(false);
  const [messages, setMessages] = React.useState<DialogueMessageItem[]>(() => [
    buildWelcomeMessage(initialIds)
  ]);
  const [input, setInput] = React.useState("");
  const [loading, setLoading] = React.useState(false);
  const [actionLoading, setActionLoading] = React.useState(false);
  const [llmNotConfigured, setLlmNotConfigured] = React.useState(false);
  const endRef = React.useRef<HTMLDivElement>(null);
  const textareaRef = React.useRef<HTMLTextAreaElement>(null);
  const dropdownRef = React.useRef<HTMLDivElement>(null);
  const abortIdRef = React.useRef(0);

  React.useEffect(() => {
    props.onAiChatActiveChange?.(loading);
  }, [loading, props.onAiChatActiveChange]);

  React.useEffect(() => {
    return () => {
      props.onAiChatActiveChange?.(false);
    };
  }, [props.onAiChatActiveChange]);

  React.useEffect(() => {
    endRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [messages, loading]);

  React.useEffect(() => {
    function onOutside(e: MouseEvent) {
      if (dropdownRef.current && !dropdownRef.current.contains(e.target as Node)) {
        setSelectorOpen(false);
      }
    }
    document.addEventListener("mousedown", onOutside);
    return () => document.removeEventListener("mousedown", onOutside);
  }, []);

  function handleStop() {
    abortIdRef.current = 0;
    setLoading(false);
    setMessages((curr) => [
      ...curr,
      { id: `stopped-${Date.now()}`, role: "assistant", content: "（已停止本次生成，可继续输入调整要求）" }
    ]);
    setTimeout(() => textareaRef.current?.focus(), 40);
  }

  async function handleSend() {
    const text = input.trim();
    if (!text || loading) return;

    setInput("");
    const nextHistory: DialogueMessageItem[] = [
      ...messages,
      { id: `user-${Date.now()}`, role: "user", content: text }
    ];
    setMessages(nextHistory);
    setLoading(true);
    const reqId = ++abortIdRef.current;

    try {
      const apiMessages: ChatMessage[] = nextHistory
        .filter((m) => m.id !== "welcome" && !m.id.startsWith("error-") && !m.id.startsWith("stopped-"))
        .map((m) => {
          let content = m.content;
          if (m.role === "assistant" && m.actions?.length) {
            const summaries = m.actions
              .map((act) => {
                const diffStr = (act.changes_summary ?? [])
                  .map((d) => `${d.label || d.field}: ${d.old_value ?? "空"} -> ${d.new_value ?? "空"}`)
                  .join(", ");
                return `【已针对记录 #${act.log_id} 调整: ${diffStr}】`;
              })
              .join("; ");
            content = `${content}\n${summaries}`;
          }
          return { role: m.role, content };
        });

      const res = await api.chatModifyWorkLog({
        messages: apiMessages,
        current_editing_id: selectedLogIds.length === 1 ? selectedLogIds[0] : null,
        target_log_ids: selectedLogIds.length > 0 ? selectedLogIds : null
      });
      if (abortIdRef.current !== reqId) return;

      const actions = res.actions?.length ? res.actions : res.action ? [res.action] : [];
      const appliedMap: Record<number, boolean> = {};
      if (actions.length > 0 && autoApply) {
        try {
          await Promise.all(actions.map((act) => props.onApplyModification(act.log_id, act.updated)));
          for (const act of actions) appliedMap[act.log_id] = true;
        } catch {
          // keep manual apply available
        }
      }
      if (abortIdRef.current !== reqId) return;

      setMessages((curr) => [
        ...curr,
        {
          id: `assistant-${Date.now()}`,
          role: "assistant",
          content: actions.length > 0 && autoApply ? `${res.reply}\n\n（已自动保存修改）` : res.reply,
          actions,
          appliedMap
        }
      ]);
    } catch (err) {
      if (abortIdRef.current !== reqId) return;
      const errMsg = err instanceof Error ? err.message : String(err);
      const isNoLlm =
        errMsg.includes("llm_not_configured") || errMsg.includes("not configured") || errMsg.includes("未配置");
      if (isNoLlm) setLlmNotConfigured(true);
      setMessages((curr) => [
        ...curr,
        {
          id: `error-${Date.now()}`,
          role: "assistant",
          content: isNoLlm
            ? "尚未配置 AI 模型，请前往「系统设置 → AI 模型」添加配置后再试。"
            : `处理失败：${errMsg}`
        }
      ]);
    } finally {
      if (abortIdRef.current === reqId) setLoading(false);
    }
  }

  async function applyAction(msgId: string, action: WorkLogModificationAction, undo = false) {
    setActionLoading(true);
    try {
      await props.onApplyModification(action.log_id, undo ? action.original : action.updated);
      setMessages((curr) =>
        curr.map((m) =>
          m.id !== msgId
            ? m
            : {
                ...m,
                appliedMap: { ...(m.appliedMap ?? {}), [action.log_id]: !undo },
                undoneMap: { ...(m.undoneMap ?? {}), [action.log_id]: undo }
              }
        )
      );
    } catch (err) {
      props.onToast("error", err instanceof Error ? err.message : undo ? "撤销失败" : "应用修改失败");
    } finally {
      setActionLoading(false);
    }
  }

  async function applyAll(msgId: string, actions: WorkLogModificationAction[], undo = false) {
    setActionLoading(true);
    try {
      await Promise.all(actions.map((act) => props.onApplyModification(act.log_id, undo ? act.original : act.updated)));
      setMessages((curr) =>
        curr.map((m) => {
          if (m.id !== msgId) return m;
          const nextApplied = { ...(m.appliedMap ?? {}) };
          const nextUndone = { ...(m.undoneMap ?? {}) };
          for (const act of actions) {
            nextApplied[act.log_id] = !undo;
            nextUndone[act.log_id] = undo;
          }
          return { ...m, appliedMap: nextApplied, undoneMap: nextUndone };
        })
      );
    } catch (err) {
      props.onToast("error", err instanceof Error ? err.message : "批量处理失败");
    } finally {
      setActionLoading(false);
    }
  }

  if (!props.isOpen) return null;

  return (
    <div className="modal-backdrop" onClick={props.onClose}>
      <div
        className="modal-dialog wide"
        style={{ height: "min(82vh, 720px)" }}
        role="dialog"
        aria-modal="true"
        aria-labelledby="ai-dialogue-title"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div>
            <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
              <Sparkles size={16} style={{ color: "var(--accent)" }} />
              <h2 id="ai-dialogue-title">AI 对话修改记录</h2>
            </div>
            <p>用自然语言润色表达、调整工时或批量修改多条工作记录</p>
          </div>
          <button type="button" className="btn-icon" aria-label="关闭" onClick={props.onClose}>
            <X size={16} />
          </button>
        </div>

        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 10,
            padding: "10px 20px",
            borderBottom: "1px solid var(--border)",
            background: "var(--bg-subtle)",
            flexWrap: "wrap"
          }}
        >
          <div className="ms-wrap" ref={dropdownRef} style={{ minWidth: 240 }}>
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              onClick={() => setSelectorOpen((v) => !v)}
            >
              <span>
                目标记录：
                {selectedLogIds.length === 0 ? "AI 自动识别" : `已选 ${selectedLogIds.length} 条`}
              </span>
              <ChevronDown size={13} />
            </button>

            {selectorOpen && (
              <div className="ms-popover" style={{ width: 360 }}>
                <div
                  style={{
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "center",
                    padding: "8px 10px",
                    borderBottom: "1px solid var(--border)",
                    fontSize: 12
                  }}
                >
                  <span>选择目标记录</span>
                  <div style={{ display: "flex", gap: 6 }}>
                    <button
                      type="button"
                      className="btn btn-ghost btn-sm"
                      style={{ height: 22, padding: "0 6px" }}
                      onClick={() =>
                        setSelectedLogIds(
                          selectedLogIds.length === props.items.length ? [] : props.items.map((i) => i.id)
                        )
                      }
                    >
                      {selectedLogIds.length === props.items.length ? "取消全选" : "全选当前页"}
                    </button>
                  </div>
                </div>
                <div className="ms-popover-list">
                  {props.items.map((item) => {
                    const checked = selectedLogIds.includes(item.id);
                    return (
                      <label className="ms-option" key={item.id}>
                        <input
                          type="checkbox"
                          checked={checked}
                          onChange={(e) =>
                            setSelectedLogIds((curr) =>
                              e.target.checked ? [...curr, item.id] : curr.filter((id) => id !== item.id)
                            )
                          }
                          style={{ accentColor: "var(--accent)" }}
                        />
                        <div style={{ minWidth: 0 }}>
                          <div style={{ fontSize: 11.5, color: "var(--text-muted)" }}>
                            {item.start_date} · {item.project}
                          </div>
                          <div
                            style={{
                              fontWeight: 550,
                              color: "var(--text-primary)",
                              overflow: "hidden",
                              textOverflow: "ellipsis",
                              whiteSpace: "nowrap"
                            }}
                          >
                            {item.task}
                          </div>
                        </div>
                      </label>
                    );
                  })}
                </div>
              </div>
            )}
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
            <label className="toggle-row" style={{ fontSize: 12.5 }}>
              <input
                type="checkbox"
                checked={autoApply}
                onChange={(e) => setAutoApply(e.target.checked)}
              />
              <span>自动应用修改</span>
            </label>
            <button
              type="button"
              className="btn btn-ghost btn-sm"
              onClick={() => {
                setMessages([buildWelcomeMessage(selectedLogIds)]);
                setLlmNotConfigured(false);
              }}
            >
              <RotateCcw size={13} />
              清空对话
            </button>
          </div>
        </div>

        <div className="ai-chat-messages">
          {messages.map((msg) => (
            <div key={msg.id} className={`chat-bubble-row ${msg.role}`}>
              <div className="chat-bubble">{msg.content}</div>

              {msg.actions && msg.actions.length > 0 && (
                <div style={{ display: "flex", flexDirection: "column", gap: 8, width: "100%" }}>
                  {msg.actions.length > 1 && (
                    <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
                      <span className="badge accent">共 {msg.actions.length} 条记录待确认</span>
                      <div style={{ display: "flex", gap: 6 }}>
                        <button
                          type="button"
                          className="btn btn-primary btn-sm"
                          disabled={actionLoading}
                          onClick={() => void applyAll(msg.id, msg.actions!, false)}
                        >
                          <Check size={13} />
                          全部应用
                        </button>
                        <button
                          type="button"
                          className="btn btn-secondary btn-sm"
                          disabled={actionLoading}
                          onClick={() => void applyAll(msg.id, msg.actions!, true)}
                        >
                          全部撤销
                        </button>
                      </div>
                    </div>
                  )}

                  {msg.actions.map((act) => {
                    const targetLog = props.items.find((i) => i.id === act.log_id);
                    const applied = Boolean(msg.appliedMap?.[act.log_id]);
                    return (
                      <div className="chat-diff-card" key={act.log_id}>
                        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
                          <strong style={{ fontSize: 13 }}>
                            #{act.log_id} {targetLog?.task || act.updated.task || "工作记录"}
                          </strong>
                          {applied && <span className="badge success">已保存</span>}
                        </div>
                        {(act.changes_summary ?? []).map((change, idx) => (
                          <div className="chat-change-row" key={idx}>
                            <span style={{ fontWeight: 600, color: "var(--text-muted)" }}>
                              {change.label || change.field}
                            </span>
                            <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                              <span style={{ color: "var(--text-muted)", textDecoration: "line-through" }}>
                                {change.old_value ?? "（空）"}
                              </span>
                              <span style={{ color: "var(--text-primary)", fontWeight: 550 }}>
                                {change.new_value ?? "（清空）"}
                              </span>
                            </div>
                          </div>
                        ))}
                        <div style={{ display: "flex", justifyContent: "flex-end", gap: 6 }}>
                          <button
                            type="button"
                            className="btn btn-ghost btn-sm"
                            onClick={() => {
                              props.onLoadIntoForm(act.updated, act.log_id);
                              props.onClose();
                            }}
                          >
                            <Pencil size={13} />
                            载入抽屉微调
                          </button>
                          {applied ? (
                            <button
                              type="button"
                              className="btn btn-secondary btn-sm"
                              disabled={actionLoading}
                              onClick={() => void applyAction(msg.id, act, true)}
                            >
                              撤销
                            </button>
                          ) : (
                            <button
                              type="button"
                              className="btn btn-primary btn-sm"
                              disabled={actionLoading}
                              onClick={() => void applyAction(msg.id, act, false)}
                            >
                              <Check size={13} />
                              应用修改
                            </button>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          ))}

          {loading && (
            <div className="chat-bubble-row assistant">
              <div className="chat-bubble" style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
                <LoaderCircle className="spin" size={14} />
                <span>正在分析修改指令...</span>
              </div>
            </div>
          )}

          {llmNotConfigured && props.onOpenSettings && (
            <div>
              <button
                type="button"
                className="btn btn-primary btn-sm"
                onClick={() => {
                  props.onClose();
                  props.onOpenSettings?.();
                }}
              >
                <Settings size={14} />
                前往配置 AI 模型
              </button>
            </div>
          )}

          <div ref={endRef} />
        </div>

        <div className="chat-composer">
          <textarea
            ref={textareaRef}
            className="textarea"
            style={{ minHeight: 42, maxHeight: 110, resize: "none" }}
            rows={1}
            placeholder="例如：把今天记录的工时改成 7.5h，并把进展润色得更简洁专业...（Enter 发送，Shift+Enter 换行）"
            value={input}
            disabled={loading}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                void handleSend();
              }
            }}
          />
          {loading ? (
            <button type="button" className="btn btn-danger" onClick={handleStop}>
              <Square size={14} />
              停止
            </button>
          ) : (
            <button
              type="button"
              className="btn btn-primary"
              disabled={!input.trim()}
              onClick={() => void handleSend()}
            >
              <Send size={14} />
              发送
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
