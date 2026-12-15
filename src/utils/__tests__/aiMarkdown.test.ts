import { describe, expect, it } from 'vitest';
import { renderAiMarkdown, stripMarkdownForTitle } from '../aiMarkdown';

describe('AI Markdown 渲染', () => {
  it('支持标题、列表、表格、代码块与引用来源标记', () => {
    const html = renderAiMarkdown([
      '## 核心结论',
      '',
      '- 支持观点 A [K1]',
      '- 反对观点 B',
      '',
      '| 维度 | 观点 |',
      '| --- | --- |',
      '| 性能 | 流畅 |',
      '| 续航 | 一般 |',
      '',
      '```ts',
      'const a = 1 < 2;',
      '```',
      '',
      '> 引用说明',
    ].join('\n'));
    expect(html).toContain('<h3>核心结论</h3>');
    expect(html).toContain('<ul>');
    expect(html).toContain('<li>支持观点 A <span class="ai-citation">[K1]</span></li>');
    expect(html).toContain('<table class="ai-markdown-table">');
    expect(html).toContain('<th>维度</th>');
    expect(html).toContain('<td>流畅</td>');
    expect(html).toContain('class="ai-code-block"');
    expect(html).toContain('const a = 1 &lt; 2;');
    expect(html).toContain('<blockquote>引用说明</blockquote>');
  });

  it('只允许 http(s) 链接并净化危险 HTML', () => {
    const html = renderAiMarkdown('[安全](https://www.coolapk.com/feed/123) [危险](javascript:alert(1)) <script>alert(1)</script> <img src=x onerror=alert(1)>');
    expect(html).toContain('href="https://www.coolapk.com/feed/123"');
    expect(html).not.toContain('javascript:');
    expect(html).not.toContain('<script');
    expect(html).not.toContain('<img');
    expect(html).not.toContain('href="javascript');
  });

  it('粗体、斜体与行内代码', () => {
    const html = renderAiMarkdown('这是 **重点** 与 *斜体* 和 `code <tag>`');
    expect(html).toContain('<strong>重点</strong>');
    expect(html).toContain('<em>斜体</em>');
    expect(html).toContain('<code>code &lt;tag&gt;</code>');
  });

  it('标题提取去除 Markdown 标记', () => {
    expect(stripMarkdownForTitle('# 标题\n\n**正文** [链接](https://a.b)')).toBe('标题 正文 链接');
    expect(stripMarkdownForTitle('这是一段非常非常长的标题内容，用来确认超过二十八个字符之后会被截断并追加省略号显示')).toMatch(/…$/);
  });
});
