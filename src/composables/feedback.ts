/** 统一的用户反馈：错误提示、任务结果提示与二次确认 */

import { ElMessage, ElMessageBox, type ElMessageBoxOptions } from "element-plus";
import type { SwitchReport, TaskResult } from "../lib/types";
import { errorMessage } from "../utils";

/** 调用后端出错时提示错误信息；内容相同的提示会合并成一条 */
export function showError(err: unknown): void {
  ElMessage.error({ message: errorMessage(err), grouping: true });
}

/** 逐条展示后端返回的任务结果，失败的用红色提示 */
export function reportTaskResults(results: TaskResult[]): void {
  if (results.length === 0) {
    ElMessage.info("操作已完成，后端没有返回任何结果");
    return;
  }
  for (const result of results) {
    const message = result.version ? `${result.version}：${result.message}` : result.message;
    ElMessage({ message, type: result.ok ? "success" : "error", duration: 2500 });
  }
}

/** 展示切换类操作（切换版本、切换模式、启用或停用）的结果 */
export function reportSwitch(report: SwitchReport): void {
  ElMessage.success(report.message || "操作成功");
  if (report.warning) ElMessage.warning(report.warning);
}

type ConfirmOptions = Pick<ElMessageBoxOptions, "confirmButtonText" | "confirmButtonType" | "type">;

/** 二次确认。用户确认返回 true，取消或关闭对话框返回 false。 */
export async function confirmDialog(message: string, title: string, options: ConfirmOptions = {}): Promise<boolean> {
  try {
    await ElMessageBox.confirm(message, title, {
      confirmButtonText: "确定",
      cancelButtonText: "取消",
      type: "warning",
      ...options,
    });
    return true;
  } catch {
    // 用户取消或关闭对话框时 ElMessageBox 会抛出异常，这里统一按"未确认"处理
    return false;
  }
}
