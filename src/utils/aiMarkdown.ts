import DOMPurify from 'dompurify';

function escapeHtml(input: string): string {
  return input
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

function isSafeUrl(url: string): boolean {
  return /^https?:\/\//i.test(url.trim());
}

function parseInline(raw: string): string {
  // 先保护行内代码，避免其中的 * _ [ ] 被当作 Markdown。
  const codeTokens: string[] = [];
  let text = raw.replace(/`([^`]+)`/g, (_m, code) => {
    const token = `\u0000CODE${codeTokens.length}\u0000`;
    codeTokens.push(`<code>${escapeHtml(String(code))}</code>`);
    return token;
  });
  // 先转义剩余 HTML
  text = escapeHtml(text);
  // Markdown 链接
  text = text.replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, (_m, label, url) => {
    const safeUrl = String(url).replace(/"/g, '%22');
    return `<a href="${safeUrl}" target="_blank" rel="noopener noreferrer">${label}</a>`;
  });
  // 非 http(s) 的 Markdown 链接只保留文本，避免把 javascript:/data: 等危险协议带入输出
  text = text.replace(/\[([^\]]+)\]\((?!https?:\/\/)[^)]*\)/g, '$1');
  // 裸链接
  text = text.replace(/(^|[\s(])(https?:\/\/[^\s<)]+)/g, (match, prefix, url) => {
    if (!isSafeUrl(String(url))) return match;
    const safeUrl = String(url).replace(/"/g, '%22');
    return `${prefix}<a href="${safeUrl}" target="_blank" rel="noopener noreferrer">${url}</a>`;
  });
  // 粗体/斜体
  text = text.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
  text = text.replace(/__([^_]+)__/g, '<strong>$1</strong>');
  text = text.replace(/(^|[\s(（])\*([^*\n]+)\*(?=[\s).,，。；;!?！？]|$)/g, '$1<em>$2</em>');
  // 引用标记 [K1]
  text = text.replace(/\[(K\d+)\]/g, '<span class="ai-citation">[$1]</span>');
  // 恢复行内代码
  text = text.replace(/\u0000CODE(\d+)\u0000/g, (_m, idx) => codeTokens[Number(idx)] || '');
  return text;
}

function isTableSeparator(line: string): boolean {
  return /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)+\|?\s*$/.test(line);
}

function splitTableRow(line: string): string[] {
  let trimmed = line.trim();
  if (trimmed.startsWith('|')) trimmed = trimmed.slice(1);
  if (trimmed.endsWith('|')) trimmed = trimmed.slice(0, -1);
  return trimmed.split('|').map((cell) => cell.trim());
}

/**
 * AI 结果专用 Markdown 渲染：标题、列表、表格、引用、代码块、链接、加粗/斜体/行内代码，
 * 所有输出经 DOMPurify 净化，不允许原始 HTML 注入。
 */
export function renderAiMarkdown(markdown: string): string {
  if (!markdown || !markdown.trim()) return '';
  const lines = markdown.replace(/\r\n/g, '\n').replace(/\r/g, '\n').split('\n');
  const html: string[] = [];
  let i = 0;
  let inList: 'ul' | 'ol' | null = null;
  let paragraph: string[] = [];

  const flushParagraph = () => {
    if (paragraph.length) {
      html.push(`<p>${paragraph.map(parseInline).join('<br />')}</p>`);
      paragraph = [];
    }
  };
  const closeList = () => {
    if (inList) {
      html.push(`</${inList}>`);
      inList = null;
    }
  };

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    // 代码块
    const fence = line.match(/^\s*```(\S*)\s*$/);
    if (fence) {
      flushParagraph();
      closeList();
      const lang = escapeHtml(fence[1] || 'text');
      const code: string[] = [];
      i += 1;
      while (i < lines.length && !/^\s*```\s*$/.test(lines[i])) {
        code.push(lines[i]);
        i += 1;
      }
      i += 1;
      html.push(`<pre class="ai-code-block" data-lang="${lang}"><code>${escapeHtml(code.join('\n'))}</code></pre>`);
      continue;
    }

    // 表格
    if (trimmed.includes('|') && i + 1 < lines.length && isTableSeparator(lines[i + 1])) {
      flushParagraph();
      closeList();
      const header = splitTableRow(line);
      const rows: string[][] = [];
      i += 2;
      while (i < lines.length && lines[i].trim().includes('|') && lines[i].trim() !== '') {
        rows.push(splitTableRow(lines[i]));
        i += 1;
      }
      html.push('<div class="ai-table-wrap"><table class="ai-markdown-table"><thead><tr>');
      for (const cell of header) html.push(`<th>${parseInline(cell)}</th>`);
      html.push('</tr></thead><tbody>');
      for (const row of rows) {
        html.push('<tr>');
        for (let c = 0; c < header.length; c += 1) html.push(`<td>${parseInline(row[c] ?? '')}</td>`);
        html.push('</tr>');
      }
      html.push('</tbody></table></div>');
      continue;
    }

    // 标题
    const heading = line.match(/^\s*(#{1,6})\s+(.*)$/);
    if (heading) {
      flushParagraph();
      closeList();
      const level = Math.min(6, heading[1].length + 1);
      html.push(`<h${level}>${parseInline(heading[2])}</h${level}>`);
      i += 1;
      continue;
    }

    // 水平线
    if (/^\s*([-*_]\s*){3,}$/.test(line)) {
      flushParagraph();
      closeList();
      html.push('<hr />');
      i += 1;
      continue;
    }

    // 引用块
    if (/^\s*>\s?/.test(line)) {
      flushParagraph();
      closeList();
      const quote: string[] = [];
      while (i < lines.length && /^\s*>\s?/.test(lines[i])) {
        quote.push(lines[i].replace(/^\s*>\s?/, ''));
        i += 1;
      }
      html.push(`<blockquote>${quote.map(parseInline).join('<br />')}</blockquote>`);
      continue;
    }

    // 列表
    const bullet = line.match(/^\s*[-*+]\s+(.*)$/);
    const ordered = line.match(/^\s*\d+[.)]\s+(.*)$/);
    if (bullet || ordered) {
      flushParagraph();
      const type: 'ul' | 'ol' = bullet ? 'ul' : 'ol';
      if (inList !== type) {
        closeList();
        html.push(`<${type}>`);
        inList = type;
      }
      html.push(`<li>${parseInline((bullet || ordered)![1])}</li>`);
      i += 1;
      continue;
    }

    if (!trimmed) {
      flushParagraph();
      closeList();
      i += 1;
      continue;
    }

    paragraph.push(trimmed);
    i += 1;
  }
  flushParagraph();
  closeList();
  const sanitized = DOMPurify.sanitize(html.join('\n'), {
    ALLOWED_TAGS: ['p', 'br', 'strong', 'em', 'code', 'pre', 'h2', 'h3', 'h4', 'h5', 'h6', 'ul', 'ol', 'li', 'blockquote', 'hr', 'table', 'thead', 'tbody', 'tr', 'th', 'td', 'div', 'span', 'a'],
    ALLOWED_ATTR: ['href', 'target', 'rel', 'class', 'data-lang'],
  });
  return sanitized;
}

export function stripMarkdownForTitle(markdown: string, maxChars = 28): string {
  const text = markdown
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/[#>*`_~|-]/g, ' ')
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/\s+/g, ' ')
    .trim();
  return text.length > maxChars ? `${text.slice(0, maxChars)}…` : text;
}
