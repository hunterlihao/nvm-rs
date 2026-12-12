/** 与界面无关的通用工具函数 */

/** 取出可以展示给用户的错误信息 */
export function errorMessage(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === "string") return err;
  return String(err);
}

/** 路径过长时保留开头和结尾，中间用省略号代替 */
export function middleEllipsis(text: string, head = 18, tail = 26): string {
  if (text.length <= head + tail + 1) return text;
  return `${text.slice(0, head)}…${text.slice(text.length - tail)}`;
}

/** 拼接子路径，兼容根目录末尾已带分隔符的情况 */
export function joinPath(root: string, child: string): string {
  return /[\\/]$/.test(root) ? `${root}${child}` : `${root}\\${child}`;
}

/** 把文本复制到剪贴板；剪贴板接口不可用时退回到隐藏文本框的方式 */
export async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // 剪贴板接口被拒绝时继续尝试下面的方式
  }
  const textarea = document.createElement("textarea");
  textarea.value = text;
  textarea.setAttribute("readonly", "");
  textarea.style.position = "fixed";
  textarea.style.opacity = "0";
  document.body.appendChild(textarea);
  textarea.select();
  const ok = document.execCommand("copy");
  document.body.removeChild(textarea);
  return ok;
}
