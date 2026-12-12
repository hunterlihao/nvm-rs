import { onActivated, onMounted } from "vue";
import { store } from "./store";

/**
 * 页面自带数据的加载时机：首次进入页面时加载；
 * 之后由于页面会被缓存，只有在全局状态发生过变化时，重新进入页面才会重新加载。
 * 页面自己修改了状态后，可以直接调用返回的 reload 立即刷新。
 */
export function usePageLoader(load: () => Promise<unknown>): { reload: () => Promise<void> } {
  let loadedRevision = -1;

  async function reload(): Promise<void> {
    loadedRevision = store.state.revision;
    await load();
  }

  onMounted(() => {
    void reload();
  });

  onActivated(() => {
    if (loadedRevision !== store.state.revision) {
      void reload();
    }
  });

  return { reload };
}
