import { createApp } from "vue";
import ElementPlus, { ElMessage } from "element-plus";
import "element-plus/dist/index.css";
import App from "./App.vue";
import "./styles/global.css";

// 统一把消息提示的默认显示时长设为 2500ms（个别调用显式传入的 duration 仍优先）
const TOAST_DURATION = 2500;
type AnyFn = (...args: unknown[]) => unknown;

function withDuration(fn: AnyFn): AnyFn {
  return (...args: unknown[]) => {
    const [first, second] = args;
    if (first === undefined) {
      return fn({ duration: TOAST_DURATION });
    }
    if (typeof first === "string") {
      if (second && typeof second === "object") {
        return fn({ message: first, duration: TOAST_DURATION, ...(second as object) });
      }
      return fn({ message: first, duration: TOAST_DURATION });
    }
    if (first && typeof first === "object") {
      return fn({ duration: TOAST_DURATION, ...(first as object) });
    }
    return fn(...args);
  };
}

const message = ElMessage as unknown as Record<string, AnyFn>;
for (const method of ["success", "error", "warning", "info"] as const) {
  message[method] = withDuration(message[method]);
}

createApp(App).use(ElementPlus).mount("#app");
