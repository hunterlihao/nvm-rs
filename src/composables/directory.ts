/** 与目录相关的常用操作 */

import * as api from "../lib/api";
import { showError } from "./feedback";

/** 用系统文件管理器打开目录，失败时提示错误 */
export async function openDirectory(path: string): Promise<void> {
  try {
    await api.openPath(path);
  } catch (err) {
    showError(err);
  }
}

/** 弹出系统的文件夹选择框；用户取消或出错时返回 null */
export async function pickDirectory(): Promise<string | null> {
  try {
    return await api.pickDirectory();
  } catch (err) {
    showError(err);
    return null;
  }
}
