import React from "react";
import { Check, Copy } from "lucide-react";

function isMarkdownTableStart(lines: string[], index: number) {
  return isMarkdownTableRow(lines[index]) && isMarkdownTableDivider(lines[index + 1] ?? "");
}

function isMarkdownTableRow(line: string) {
  const trimmed = line.trim();
  return trimmed.includes("|") && splitMarkdownTableRow(trimmed).length >= 2;
}

function isMarkdownTableDivider(line: string) {
  const cells = splitMarkdownTableRow(line);
  return cells.length >= 2 && cells.every((cell) => /^:?-{1,}:?$/.test(cell.trim()));
}

function splitMarkdownTableRow(row: string): string[] {
  let trimmed = row.trim();
  if (trimmed.startsWith("|")) trimmed = trimmed.slice(1);
  if (trimmed.endsWith("|")) trimmed = trimmed.slice(0, -1);
  return trimmed.split("|").map((cell) => cell.trim());
}

function getElementFormattedText(node: Node): string {
  if (node.nodeType === Node.TEXT_NODE) return node.textContent || "";
  if (node.nodeType === Node.ELEMENT_NODE) {
    const el = node as HTMLElement;
    if (el.tagName.toLowerCase() === "br") return "\n";
    let res = "";
    for (const child of Array.from(el.childNodes)) {
      res += getElementFormattedText(child);
    }
    return res;
  }
  return "";
}

function formatTsvCell(text: string): string {
  const trimmed = text.trim();
  if (trimmed.includes("\t") || trimmed.includes("\n") || trimmed.includes('"')) {
    return `"${trimmed.replace(/"/g, '""')}"`;
  }
  return trimmed;
}

function buildTableHtml(table: HTMLTableElement): string {
  const clone = table.cloneNode(true) as HTMLTableElement;
  clone.querySelectorAll(".table-copy-button").forEach((el) => el.remove());
  clone.setAttribute("border", "1");
  clone.style.borderCollapse = "collapse";
  clone.style.width = "100%";
  clone.style.fontSize = "14px";
  clone.style.fontFamily = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif";
  clone.style.color = "#333333";

  clone.querySelectorAll<HTMLTableCellElement>("th").forEach((th) => {
    th.style.border = "1px solid #d0d7de";
    th.style.padding = "8px 12px";
    th.style.backgroundColor = "#f6f8fa";
    th.style.fontWeight = "bold";
    th.style.textAlign = "left";
    th.style.verticalAlign = "top";
  });

  clone.querySelectorAll<HTMLTableCellElement>("td").forEach((td) => {
    td.style.border = "1px solid #d0d7de";
    td.style.padding = "8px 12px";
    td.style.textAlign = "left";
    td.style.verticalAlign = "top";
  });

  return clone.outerHTML;
}

function buildTablePlainText(table: HTMLTableElement): string {
  const rows: string[] = [];
  table.querySelectorAll<HTMLTableRowElement>("tr").forEach((tr) => {
    const cells: string[] = [];
    tr.querySelectorAll<HTMLTableCellElement>("th, td").forEach((cell) => {
      cells.push(formatTsvCell(getElementFormattedText(cell)));
    });
    rows.push(cells.join("\t"));
  });
  return rows.join("\n");
}

function buildPreviewHtml(element: HTMLElement): string {
  const clone = element.cloneNode(true) as HTMLElement;
  clone.querySelectorAll(".table-copy-button").forEach((el) => el.remove());

  clone.querySelectorAll<HTMLTableElement>("table").forEach((table) => {
    table.setAttribute("border", "1");
    table.style.borderCollapse = "collapse";
    table.style.width = "100%";
    table.style.margin = "12px 0";
    table.style.fontSize = "14px";
    table.style.fontFamily = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif";
    table.style.color = "#333333";
  });

  clone.querySelectorAll<HTMLTableCellElement>("th").forEach((th) => {
    th.style.border = "1px solid #d0d7de";
    th.style.padding = "8px 12px";
    th.style.backgroundColor = "#f6f8fa";
    th.style.fontWeight = "bold";
    th.style.textAlign = "left";
    th.style.verticalAlign = "top";
  });

  clone.querySelectorAll<HTMLTableCellElement>("td").forEach((td) => {
    td.style.border = "1px solid #d0d7de";
    td.style.padding = "8px 12px";
    td.style.textAlign = "left";
    td.style.verticalAlign = "top";
  });

  clone.querySelectorAll<HTMLHeadingElement>("h1").forEach((h1) => {
    h1.style.fontSize = "22px";
    h1.style.fontWeight = "bold";
    h1.style.margin = "16px 0 10px";
    h1.style.color = "#111827";
  });
  clone.querySelectorAll<HTMLHeadingElement>("h2").forEach((h2) => {
    h2.style.fontSize = "18px";
    h2.style.fontWeight = "bold";
    h2.style.margin = "20px 0 10px";
    h2.style.borderTop = "1px solid #edf1f5";
    h2.style.paddingTop = "14px";
    h2.style.color = "#111827";
  });
  clone.querySelectorAll<HTMLHeadingElement>("h3").forEach((h3) => {
    h3.style.fontSize = "16px";
    h3.style.fontWeight = "bold";
    h3.style.margin = "16px 0 8px";
    h3.style.color = "#111827";
  });
  clone.querySelectorAll<HTMLHeadingElement>("h4").forEach((h4) => {
    h4.style.fontSize = "14px";
    h4.style.fontWeight = "bold";
    h4.style.margin = "12px 0 6px";
    h4.style.color = "#374151";
  });
  clone.querySelectorAll<HTMLParagraphElement>("p").forEach((p) => {
    p.style.fontSize = "14px";
    p.style.lineHeight = "1.6";
    p.style.margin = "0 0 12px";
    p.style.color = "#374151";
  });
  clone.querySelectorAll<HTMLElement>("ul, ol").forEach((list) => {
    list.style.fontSize = "14px";
    list.style.lineHeight = "1.6";
    list.style.margin = "0 0 14px";
    list.style.paddingLeft = "24px";
    list.style.color = "#374151";
  });
  clone.querySelectorAll<HTMLLIElement>("li").forEach((li) => {
    li.style.marginBottom = "4px";
  });
  clone.querySelectorAll<HTMLElement>("code").forEach((code) => {
    if (code.parentElement?.tagName.toLowerCase() !== "pre") {
      code.style.backgroundColor = "#f0f2f5";
      code.style.borderRadius = "4px";
      code.style.padding = "2px 5px";
      code.style.fontFamily = "SFMono-Regular, Consolas, monospace";
      code.style.fontSize = "0.9em";
      code.style.color = "#244b9b";
    }
  });
  clone.querySelectorAll<HTMLPreElement>("pre").forEach((pre) => {
    pre.style.backgroundColor = "#f6f8fa";
    pre.style.border = "1px solid #e2e8f1";
    pre.style.borderRadius = "6px";
    pre.style.padding = "12px";
    pre.style.overflow = "auto";
  });

  return `<div style="font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif; font-size: 14px; line-height: 1.6; color: #333333;">${clone.innerHTML}</div>`;
}

function buildPreviewPlainText(element: HTMLElement): string {
  const clone = element.cloneNode(true) as HTMLElement;
  clone.querySelectorAll(".table-copy-button").forEach((el) => el.remove());

  const blocks: string[] = [];
  for (const child of Array.from(clone.children)) {
    const tagName = child.tagName.toLowerCase();
    if (child.classList.contains("markdown-table-wrap") || tagName === "table") {
      const table = tagName === "table" ? (child as HTMLTableElement) : child.querySelector("table");
      if (table) {
        blocks.push(buildTablePlainText(table));
        continue;
      }
    }
    if (/^h[1-6]$/.test(tagName)) {
      const text = getElementFormattedText(child).trim();
      if (text) {
        const level = parseInt(tagName.slice(1), 10);
        blocks.push(`${"#".repeat(level)} ${text}`);
      }
      continue;
    }
    if (tagName === "ul" || tagName === "ol") {
      const isOl = tagName === "ol";
      const lis = child.querySelectorAll("li");
      const listLines: string[] = [];
      lis.forEach((li, idx) => {
        const prefix = isOl ? `${idx + 1}. ` : "- ";
        listLines.push(`${prefix}${getElementFormattedText(li).trim()}`);
      });
      if (listLines.length) blocks.push(listLines.join("\n"));
      continue;
    }
    if (tagName === "pre") {
      blocks.push(child.textContent || "");
      continue;
    }
    const text = getElementFormattedText(child).trim();
    if (text) blocks.push(text);
  }
  if (blocks.length === 0) return (clone.textContent || "").trim();
  return blocks.join("\n\n");
}

function fallbackCopyText(text: string): boolean {
  try {
    const textarea = document.createElement("textarea");
    textarea.value = text;
    textarea.style.position = "fixed";
    textarea.style.left = "-9999px";
    textarea.style.opacity = "0";
    document.body.appendChild(textarea);
    textarea.focus();
    textarea.select();
    const success = document.execCommand("copy");
    document.body.removeChild(textarea);
    return success;
  } catch {
    return false;
  }
}

async function writeClipboard(
  html: string,
  plainText: string,
  fallbackElement?: HTMLElement
): Promise<boolean> {
  if (navigator.clipboard && typeof ClipboardItem !== "undefined") {
    try {
      const record: Record<string, Blob> = {
        "text/plain": new Blob([plainText], { type: "text/plain" })
      };
      if (html) {
        record["text/html"] = new Blob([html], { type: "text/html" });
      }
      await navigator.clipboard.write([new ClipboardItem(record)]);
      return true;
    } catch {
      // fall through
    }
  }
  if (fallbackElement && html && document.body.contains(fallbackElement)) {
    try {
      const selection = window.getSelection();
      if (selection) {
        const originalRanges: Range[] = [];
        for (let i = 0; i < selection.rangeCount; i++) {
          originalRanges.push(selection.getRangeAt(i));
        }
        const range = document.createRange();
        range.selectNodeContents(fallbackElement);
        selection.removeAllRanges();
        selection.addRange(range);
        const ok = document.execCommand("copy");
        selection.removeAllRanges();
        for (const r of originalRanges) selection.addRange(r);
        if (ok) return true;
      }
    } catch {
      // fall through
    }
  }
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(plainText);
      return true;
    } catch {
      // fall through
    }
  }
  return fallbackCopyText(plainText);
}

export async function copyPlainText(text: string): Promise<boolean> {
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // fall through
    }
  }
  return fallbackCopyText(text);
}

export async function copyPreviewElement(
  targetElement: HTMLElement,
  fallbackElement?: HTMLElement
): Promise<boolean> {
  const html = buildPreviewHtml(targetElement);
  const text = buildPreviewPlainText(targetElement);
  return writeClipboard(html, text, fallbackElement ?? targetElement);
}

async function copyTableElement(table: HTMLTableElement): Promise<boolean> {
  const html = buildTableHtml(table);
  const text = buildTablePlainText(table);
  return writeClipboard(html, text, table);
}

function renderInlineMarkdownTokens(text: string) {
  const parts: React.ReactNode[] = [];
  const matcher = /(\*\*[^*]+\*\*|`[^`]+`)/g;
  let cursor = 0;
  let match: RegExpExecArray | null;
  while ((match = matcher.exec(text)) !== null) {
    if (match.index > cursor) parts.push(text.slice(cursor, match.index));
    const token = match[0];
    if (token.startsWith("**")) {
      parts.push(<strong key={parts.length}>{token.slice(2, -2)}</strong>);
    } else {
      parts.push(<code key={parts.length}>{token.slice(1, -1)}</code>);
    }
    cursor = match.index + token.length;
  }
  if (cursor < text.length) parts.push(text.slice(cursor));
  return parts.length ? parts : text;
}

function renderInlineMarkdown(text: string) {
  const breakParts = text.split(/<br\s*\/?>/i);
  if (breakParts.length > 1) {
    return breakParts.flatMap((part, index) => {
      const rendered = renderInlineMarkdownTokens(part);
      return index === breakParts.length - 1 ? [rendered] : [rendered, <br key={`br-${index}`} />];
    });
  }
  return renderInlineMarkdownTokens(text);
}

function MarkdownTable(props: { rows: string[]; onNotice?: (msg: string) => void }) {
  const [copied, setCopied] = React.useState(false);
  const tableRef = React.useRef<HTMLTableElement>(null);
  const header = splitMarkdownTableRow(props.rows[0]);
  const body = props.rows.slice(1).map(splitMarkdownTableRow);

  async function handleCopyTable(event: React.MouseEvent) {
    event.stopPropagation();
    if (!tableRef.current) return;
    const success = await copyTableElement(tableRef.current);
    if (success) {
      setCopied(true);
      props.onNotice?.("已复制表格内容到剪贴板");
      setTimeout(() => setCopied(false), 2000);
    }
  }

  return (
    <div className="markdown-table-wrap">
      <button
        type="button"
        className={copied ? "table-copy-button copied" : "table-copy-button"}
        title={copied ? "已复制表格" : "复制此表格"}
        onClick={handleCopyTable}
      >
        {copied ? <Check size={12} /> : <Copy size={12} />}
        <span>{copied ? "已复制" : "复制表格"}</span>
      </button>
      <table ref={tableRef}>
        <thead>
          <tr>
            {header.map((cell, index) => (
              <th key={index}>{renderInlineMarkdown(cell)}</th>
            ))}
          </tr>
        </thead>
        <tbody>
          {body.map((row, rowIndex) => (
            <tr key={rowIndex}>
              {header.map((_, cellIndex) => (
                <td key={cellIndex}>{renderInlineMarkdown(row[cellIndex] ?? "")}</td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function MarkdownPreview(props: {
  content: string;
  previewRef?: React.RefObject<HTMLDivElement>;
  onNotice?: (msg: string) => void;
}) {
  const lines = props.content.split(/\r?\n/);
  const blocks: React.ReactNode[] = [];
  let listItems: string[] = [];
  let listType: "ul" | "ol" | null = null;
  let codeLines: string[] | null = null;

  function flushList() {
    if (!listType || listItems.length === 0) return;
    const items = listItems.map((item, idx) => <li key={idx}>{renderInlineMarkdown(item)}</li>);
    blocks.push(
      listType === "ul" ? <ul key={`ul-${blocks.length}`}>{items}</ul> : <ol key={`ol-${blocks.length}`}>{items}</ol>
    );
    listItems = [];
    listType = null;
  }

  function flushCode() {
    if (!codeLines) return;
    blocks.push(
      <pre key={`code-${blocks.length}`}>
        <code>{codeLines.join("\n")}</code>
      </pre>
    );
    codeLines = null;
  }

  let index = 0;
  while (index < lines.length) {
    const line = lines[index];
    const trimmed = line.trim();
    if (trimmed.startsWith("```")) {
      if (codeLines) flushCode();
      else {
        flushList();
        codeLines = [];
      }
      index += 1;
      continue;
    }
    if (codeLines) {
      codeLines.push(line);
      index += 1;
      continue;
    }
    if (!trimmed) {
      flushList();
      index += 1;
      continue;
    }
    if (isMarkdownTableStart(lines, index)) {
      flushList();
      const tableRows = [trimmed];
      index += 2;
      while (index < lines.length && isMarkdownTableRow(lines[index])) {
        tableRows.push(lines[index].trim());
        index += 1;
      }
      blocks.push(<MarkdownTable key={`table-${blocks.length}`} rows={tableRows} onNotice={props.onNotice} />);
      continue;
    }
    const heading = trimmed.match(/^(#{1,4})\s+(.+)$/);
    if (heading) {
      flushList();
      const level = heading[1].length;
      const text = renderInlineMarkdown(heading[2]);
      if (level === 1) blocks.push(<h1 key={`h-${blocks.length}`}>{text}</h1>);
      else if (level === 2) blocks.push(<h2 key={`h-${blocks.length}`}>{text}</h2>);
      else if (level === 3) blocks.push(<h3 key={`h-${blocks.length}`}>{text}</h3>);
      else blocks.push(<h4 key={`h-${blocks.length}`}>{text}</h4>);
      index += 1;
      continue;
    }
    const bullet = trimmed.match(/^[-*]\s+(.+)$/);
    if (bullet) {
      if (listType && listType !== "ul") flushList();
      listType = "ul";
      listItems.push(bullet[1]);
      index += 1;
      continue;
    }
    const numbered = trimmed.match(/^\d+\.\s+(.+)$/);
    if (numbered) {
      if (listType && listType !== "ol") flushList();
      listType = "ol";
      listItems.push(numbered[1]);
      index += 1;
      continue;
    }
    flushList();
    blocks.push(<p key={`p-${blocks.length}`}>{renderInlineMarkdown(trimmed)}</p>);
    index += 1;
  }

  flushList();
  flushCode();

  function handlePreviewCopy(event: React.ClipboardEvent<HTMLDivElement>) {
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed) return;
    const range = selection.getRangeAt(0);
    const container = document.createElement("div");
    container.appendChild(range.cloneContents());
    if (!container.textContent && !container.querySelector("table, img")) return;
    event.clipboardData.setData("text/html", buildPreviewHtml(container));
    event.clipboardData.setData("text/plain", buildPreviewPlainText(container));
    event.preventDefault();
    props.onNotice?.("已复制选中的预览内容");
  }

  return (
    <div ref={props.previewRef} className="markdown-preview" onCopy={handlePreviewCopy}>
      {blocks.length ? blocks : <p style={{ color: "var(--text-faint)" }}>暂无预览内容。</p>}
    </div>
  );
}
