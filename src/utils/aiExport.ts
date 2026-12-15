import { writeTextFile } from '@tauri-apps/plugin-fs';
import { isTauri } from '@tauri-apps/api/core';
import { isWebBuild, downloadInBrowser } from '../api/runtime';
import { CoolapkTauriAPI } from '../api/coolapk';

/** 把 Markdown/文本导出到用户明确选择的文件；移动端使用应用导出目录。 */
export async function exportTextFile(filename: string, content: string): Promise<string> {
  if (isWebBuild || !isTauri()) {
    const blob = new Blob([content], { type: 'text/markdown;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    downloadInBrowser(url, filename);
    setTimeout(() => URL.revokeObjectURL(url), 4000);
    return filename;
  }
  if (/android/i.test(navigator.userAgent)) {
    const path = await CoolapkTauriAPI.exportJsonFile(filename, content);
    return path;
  }
  const { save } = await import('@tauri-apps/plugin-dialog');
  const path = await save({ defaultPath: filename, filters: [{ name: 'Markdown', extensions: ['md'] }] });
  if (!path) return '';
  await writeTextFile(path, content);
  return path;
}

export async function copyText(text: string): Promise<void> {
  if (navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(text);
    return;
  }
  const textarea = document.createElement('textarea');
  textarea.value = text;
  textarea.style.position = 'fixed';
  textarea.style.opacity = '0';
  document.body.appendChild(textarea);
  textarea.select();
  document.execCommand('copy');
  textarea.remove();
}

export function formatAiTime(ms?: number | null): string {
  if (!ms) return '';
  const date = new Date(ms);
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, '0');
  const sameDay = date.toDateString() === now.toDateString();
  if (sameDay) return `${pad(date.getHours())}:${pad(date.getMinutes())}`;
  return `${date.getMonth() + 1}/${date.getDate()} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}
